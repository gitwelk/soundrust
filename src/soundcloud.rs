use crate::models::{AuthStatus, Playlist, Track, Transcoding, UserSummary, WaveformData};
use anyhow::{Context, Result, anyhow};
use regex::Regex;
use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderMap, HeaderValue, USER_AGENT};
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::RwLock;

const API_V2: &str = "https://api-v2.soundcloud.com";
const DEFAULT_UA: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Clone)]
pub struct SoundCloudClient {
    http: reqwest::Client,
    state: Arc<RwLock<ClientState>>,
}

struct ClientState {
    client_id: Option<String>,
    oauth_token: Option<String>,
}

impl SoundCloudClient {
    pub fn new(client_id: Option<String>, oauth_token: Option<String>) -> Self {
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static(DEFAULT_UA));
        headers.insert(ACCEPT, HeaderValue::from_static("application/json, text/plain, */*"));

        let http = reqwest::Client::builder()
            .default_headers(headers)
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        let clean_cid = client_id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let clean_tok = oauth_token.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());

        Self {
            http,
            state: Arc::new(RwLock::new(ClientState {
                client_id: clean_cid,
                oauth_token: clean_tok,
            })),
        }
    }

    pub async fn update_credentials(&self, client_id: Option<String>, oauth_token: Option<String>) {
        let mut state = self.state.write().await;
        state.client_id = client_id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        state.oauth_token = oauth_token.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    }

    pub async fn current_client_id(&self) -> Option<String> {
        self.state.read().await.client_id.clone()
    }

    pub async fn ensure_client_id(&self) -> Result<String> {
        if let Some(cid) = self.state.read().await.client_id.clone() {
            return Ok(cid);
        }
        let discovered = self.discover_client_id().await?;
        self.state.write().await.client_id = Some(discovered.clone());
        Ok(discovered)
    }

    pub async fn discover_client_id(&self) -> Result<String> {
        let html = self
            .http
            .get("https://soundcloud.com")
            .send()
            .await
            .context("Failed to reach soundcloud.com")?
            .error_for_status()
            .context("soundcloud.com returned an error")?
            .text()
            .await?;

        let script_re =
            Regex::new(r#"https://a-v2\.sndcdn\.com/assets/[^"'\s>]+\.js"#).expect("valid regex");
        let cid_re =
            Regex::new(r#"client_id\s*[:=]\s*["']([a-zA-Z0-9]{24,40})["']"#).expect("valid regex");

        let mut scripts: Vec<String> = script_re
            .find_iter(&html)
            .map(|m| m.as_str().to_string())
            .collect();
        scripts.reverse();

        for script_url in scripts.into_iter().take(12) {
            let Ok(resp) = self.http.get(&script_url).send().await else {
                continue;
            };
            if !resp.status().is_success() {
                continue;
            }
            let Ok(body) = resp.text().await else {
                continue;
            };
            if let Some(cap) = cid_re.captures(&body) {
                return Ok(cap[1].to_string());
            }
        }

        Err(anyhow!("Could not extract client_id from SoundCloud web assets"))
    }

    async fn get_json(&self, url: &str) -> Result<Value> {
        let token = self.state.read().await.oauth_token.clone();
        let mut req = self.http.get(url);
        if let Some(tok) = token {
            let auth_val = format!("OAuth {tok}");
            req = req.header(AUTHORIZATION, auth_val);
        }
        let resp = req.send().await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(anyhow!("SoundCloud API HTTP {status}"));
        }
        Ok(resp.json::<Value>().await?)
    }

    pub async fn auth_status(&self) -> AuthStatus {
        let (has_cid, has_token) = {
            let st = self.state.read().await;
            (st.client_id.is_some(), st.oauth_token.is_some())
        };

        if !has_token {
            return AuthStatus {
                client_id_ready: has_cid,
                authenticated: false,
                username: None,
                mode_label: if has_cid {
                    "Guest · API ready".to_string()
                } else {
                    "Preview mode".to_string()
                },
            };
        }

        let cid = match self.ensure_client_id().await {
            Ok(c) => c,
            Err(_) => {
                return AuthStatus {
                    client_id_ready: false,
                    authenticated: false,
                    username: None,
                    mode_label: "Offline · Token saved".to_string(),
                };
            }
        };

        let url = format!("{API_V2}/me?client_id={}", urlencoding::encode(&cid));
        match self.get_json(&url).await {
            Ok(json) => AuthStatus {
                client_id_ready: true,
                authenticated: true,
                username: json.get("username").and_then(Value::as_str).map(String::from),
                mode_label: "Connected".to_string(),
            },
            Err(_) => AuthStatus {
                client_id_ready: true,
                authenticated: false,
                username: None,
                mode_label: "Token rejected".to_string(),
            },
        }
    }

    pub async fn fetch_charts(&self, limit: usize) -> Result<Vec<Track>> {
        let cid = self.ensure_client_id().await?;
        let url = format!(
            "{API_V2}/charts?kind=top&genre=soundcloud%3Agenres%3Aall-music&limit={limit}&client_id={}",
            urlencoding::encode(&cid)
        );
        let json = self.get_json(&url).await?;
        let Some(collection) = json.get("collection").and_then(Value::as_array) else {
            return Ok(Vec::new());
        };
        let tracks = collection
            .iter()
            .filter_map(|item| item.get("track").and_then(parse_track))
            .collect();
        Ok(tracks)
    }

    pub async fn search_tracks(&self, query: &str, limit: usize) -> Result<Vec<Track>> {
        let cid = self.ensure_client_id().await?;
        let url = format!(
            "{API_V2}/search/tracks?q={}&limit={limit}&client_id={}",
            urlencoding::encode(query.trim()),
            urlencoding::encode(&cid)
        );
        let json = self.get_json(&url).await?;
        let Some(collection) = json.get("collection").and_then(Value::as_array) else {
            return Ok(Vec::new());
        };
        Ok(collection.iter().filter_map(parse_track).collect())
    }

    pub async fn fetch_likes(&self, limit: usize) -> Result<Vec<Track>> {
        let cid = self.ensure_client_id().await?;
        let token = self
            .state
            .read()
            .await
            .oauth_token
            .clone()
            .ok_or_else(|| anyhow!("OAuth token required for Likes"))?;
        let _ = token;
        let url = format!(
            "{API_V2}/me/likes/tracks?limit={limit}&client_id={}",
            urlencoding::encode(&cid)
        );
        let json = self.get_json(&url).await?;
        let Some(collection) = json.get("collection").and_then(Value::as_array) else {
            return Ok(Vec::new());
        };
        let tracks = collection
            .iter()
            .filter_map(|item| item.get("track").or(Some(item)).and_then(parse_track))
            .collect();
        Ok(tracks)
    }

    pub async fn fetch_playlists(&self, limit: usize) -> Result<Vec<Playlist>> {
        let cid = self.ensure_client_id().await?;
        if self.state.read().await.oauth_token.is_none() {
            return Err(anyhow!("OAuth token required for Playlists"));
        }
        let url = format!(
            "{API_V2}/me/library/all?limit={limit}&client_id={}",
            urlencoding::encode(&cid)
        );
        let json = self.get_json(&url).await?;
        let Some(collection) = json.get("collection").and_then(Value::as_array) else {
            return Ok(Vec::new());
        };
        let playlists = collection
            .iter()
            .filter_map(|item| {
                let target = item.get("playlist").or_else(|| item.get("system_playlist"))?;
                parse_playlist(target)
            })
            .collect();
        Ok(playlists)
    }

    pub async fn resolve_stream_url(&self, track: &Track) -> Result<String> {
        if track.is_demo {
            return Err(anyhow!(
                "Demo preview track — connect to SoundCloud to stream live audio"
            ));
        }
        let cid = self.ensure_client_id().await?;
        let chosen = pick_best_transcoding(&track.transcodings)
            .ok_or_else(|| anyhow!("No playable stream transcoding found for this track"))?;

        let sep = if chosen.url.contains('?') { '&' } else { '?' };
        let url = format!(
            "{}{sep}client_id={}",
            chosen.url,
            urlencoding::encode(&cid)
        );
        let json = self.get_json(&url).await?;
        json.get("url")
            .and_then(Value::as_str)
            .map(String::from)
            .ok_or_else(|| anyhow!("Stream endpoint did not return a playable URL"))
    }

    pub async fn fetch_waveform(&self, waveform_url: &str, seed: u64, bars: usize) -> WaveformData {
        if !waveform_url.ends_with(".json") {
            return WaveformData::synthetic(seed, bars);
        }
        let Ok(resp) = self.http.get(waveform_url).send().await else {
            return WaveformData::synthetic(seed, bars);
        };
        if !resp.status().is_success() {
            return WaveformData::synthetic(seed, bars);
        }
        let Ok(json) = resp.json::<Value>().await else {
            return WaveformData::synthetic(seed, bars);
        };
        let Some(samples) = json.get("samples").and_then(Value::as_array) else {
            return WaveformData::synthetic(seed, bars);
        };
        let raw: Vec<f32> = samples
            .iter()
            .filter_map(Value::as_f64)
            .map(|v| v as f32)
            .collect();
        if raw.is_empty() {
            WaveformData::synthetic(seed, bars)
        } else {
            WaveformData::from_raw_samples(&raw, bars)
        }
    }
}

fn pick_best_transcoding(transcodings: &[Transcoding]) -> Option<&Transcoding> {
    let score = |t: &Transcoding| -> i32 {
        let mut s = 0;
        if !t.snipped {
            s += 100;
        }
        let proto = t.protocol.to_ascii_lowercase();
        let mime = t.mime_type.to_ascii_lowercase();
        let preset = t.preset.as_deref().unwrap_or("").to_ascii_lowercase();
        if proto.contains("hls") && mime.contains("mp4") {
            s += 40;
            if preset.contains("160") {
                s += 20;
            } else if preset.contains("96") {
                s += 10;
            }
        } else if proto.contains("progressive") {
            s += 30;
        } else if proto.contains("hls") && mime.contains("mpeg") {
            s += 20;
        } else if proto.contains("hls") {
            s += 15;
        }
        if t.quality.as_deref() == Some("hq") {
            s += 50;
        }
        s
    };

    transcodings.iter().max_by_key(|t| score(t))
}

fn parse_user(v: &Value) -> UserSummary {
    UserSummary {
        id: v.get("id").and_then(Value::as_u64).unwrap_or(0),
        username: v
            .get("username")
            .and_then(Value::as_str)
            .unwrap_or("Unknown Artist")
            .to_string(),
        avatar_url: v.get("avatar_url").and_then(Value::as_str).map(String::from),
        permalink_url: v.get("permalink_url").and_then(Value::as_str).map(String::from),
        verified: v.get("verified").and_then(Value::as_bool).unwrap_or(false),
    }
}

fn parse_track(v: &Value) -> Option<Track> {
    let id = v.get("id").and_then(Value::as_u64)?;
    let title = v.get("title").and_then(Value::as_str)?.to_string();
    let user = v.get("user").map(parse_user).unwrap_or(UserSummary {
        id: 0,
        username: "Unknown Artist".to_string(),
        avatar_url: None,
        permalink_url: None,
        verified: false,
    });

    let transcodings = v
        .get("media")
        .and_then(|m| m.get("transcodings"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let url = item.get("url").and_then(Value::as_str)?.to_string();
                    let fmt = item.get("format");
                    Some(Transcoding {
                        url,
                        preset: item.get("preset").and_then(Value::as_str).map(String::from),
                        protocol: fmt
                            .and_then(|f| f.get("protocol"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        mime_type: fmt
                            .and_then(|f| f.get("mime_type"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        quality: item.get("quality").and_then(Value::as_str).map(String::from),
                        snipped: item.get("snipped").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let all_snipped = !transcodings.is_empty() && transcodings.iter().all(|t| t.snipped);

    Some(Track {
        id,
        title,
        user,
        duration_ms: v.get("duration").and_then(Value::as_u64).unwrap_or(0),
        artwork_url: v.get("artwork_url").and_then(Value::as_str).map(String::from),
        waveform_url: v.get("waveform_url").and_then(Value::as_str).map(String::from),
        permalink_url: v.get("permalink_url").and_then(Value::as_str).map(String::from),
        genre: v
            .get("genre")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(String::from),
        playback_count: v.get("playback_count").and_then(Value::as_u64).unwrap_or(0),
        likes_count: v.get("likes_count").and_then(Value::as_u64).unwrap_or(0),
        transcodings,
        streamable: v.get("streamable").and_then(Value::as_bool).unwrap_or(true),
        is_preview_only: all_snipped,
        is_demo: false,
    })
}

fn parse_playlist(v: &Value) -> Option<Playlist> {
    let id = v.get("id").and_then(Value::as_u64)?;
    let title = v.get("title").and_then(Value::as_str)?.to_string();
    let user = v.get("user").map(parse_user).unwrap_or(UserSummary {
        id: 0,
        username: "SoundCloud".to_string(),
        avatar_url: None,
        permalink_url: None,
        verified: false,
    });
    let tracks: Vec<Track> = v
        .get("tracks")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(parse_track).collect())
        .unwrap_or_default();
    let track_count = v
        .get("track_count")
        .and_then(Value::as_u64)
        .map(|n| n as usize)
        .unwrap_or(tracks.len());

    Some(Playlist {
        id,
        title,
        user,
        artwork_url: v.get("artwork_url").and_then(Value::as_str).map(String::from),
        track_count,
        duration_ms: v.get("duration").and_then(Value::as_u64).unwrap_or(0),
        tracks,
    })
}

pub fn demo_tracks() -> Vec<Track> {
    let entries = [
        (9001u64, "Glass Horizon", "kairo.wav", "Electronic", 224_000, 184_200, 9_410),
        (9002, "Midnight Transit", "nora & lin", "Ambient", 268_000, 92_450, 4_830),
        (9003, "Amber Pulse (Club Edit)", "soren", "House", 197_000, 412_800, 22_900),
        (9004, "Rain on Acrylic", "milo static", "Lo-Fi", 183_000, 65_100, 3_620),
        (9005, "Subzero Drift", "vekta", "Synthwave", 251_000, 309_000, 15_700),
        (9006, "Velvet Echoes", "tessa north", "Indie Electronic", 214_000, 128_500, 7_190),
        (9007, "Chrome Lullaby", "atelier 09", "Garage", 205_000, 241_300, 11_800),
        (9008, "Solar Flare 2AM", "dusk fm", "Breakbeat", 242_000, 518_400, 29_300),
    ];

    entries
        .into_iter()
        .map(|(id, title, artist, genre, duration_ms, plays, likes)| Track {
            id,
            title: title.to_string(),
            user: UserSummary {
                id: id + 1000,
                username: artist.to_string(),
                avatar_url: None,
                permalink_url: None,
                verified: id % 2 == 1,
            },
            duration_ms,
            artwork_url: None,
            waveform_url: None,
            permalink_url: None,
            genre: Some(genre.to_string()),
            playback_count: plays,
            likes_count: likes,
            transcodings: Vec::new(),
            streamable: false,
            is_preview_only: false,
            is_demo: true,
        })
        .collect()
}

pub fn demo_playlists(tracks: &[Track]) -> Vec<Playlist> {
    let pick = |ids: &[u64]| -> Vec<Track> {
        ids.iter()
            .filter_map(|id| tracks.iter().find(|t| t.id == *id).cloned())
            .collect()
    };
    let make = |id: u64, title: &str, curator: &str, ids: &[u64]| {
        let items = pick(ids);
        let duration_ms = items.iter().map(|t| t.duration_ms).sum();
        Playlist {
            id,
            title: title.to_string(),
            user: UserSummary {
                id: id + 50,
                username: curator.to_string(),
                avatar_url: None,
                permalink_url: None,
                verified: false,
            },
            artwork_url: None,
            track_count: items.len(),
            duration_ms,
            tracks: items,
        }
    };

    vec![
        make(7001, "Late Night Obsidian", "Soundrust Preview", &[9003, 9001, 9002, 9005, 9007]),
        make(7002, "Club Pulse 2AM", "SoundCloud Selects", &[9008, 9003, 9007, 9005]),
        make(7003, "Tokyo Rain Transit", "nora & lin", &[9002, 9004, 9001, 9006]),
        make(7004, "Faceted Synth Archive", "Soundrust Preview", &[9005, 9006, 9001, 9008]),
    ]
}
