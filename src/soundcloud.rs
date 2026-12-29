use crate::models::{
    AuthMode, AuthStatus, PagedResult, Playlist, Track, Transcoding, UserSummary, WaveformData,
};
use crate::oauth::{self, OAuthTokenSet};
use anyhow::{Context, Result, anyhow};
use regex::Regex;
use reqwest::Method;
use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderMap, HeaderValue, USER_AGENT};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tokio::sync::{RwLock, oneshot};

const API_V2: &str = "https://api-v2.soundcloud.com";
const API_OFFICIAL: &str = "https://api.soundcloud.com";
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
    auth_mode: AuthMode,
    oauth_client_id: Option<String>,
    oauth_client_secret: Option<String>,
    oauth_refresh_token: Option<String>,
    oauth_expires_at: Option<u64>,
    tokens_dirty: bool,
}

fn clean_opt(val: Option<String>) -> Option<String> {
    val.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

impl SoundCloudClient {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        client_id: Option<String>,
        oauth_token: Option<String>,
        auth_mode: AuthMode,
        oauth_client_id: Option<String>,
        oauth_client_secret: Option<String>,
        oauth_refresh_token: Option<String>,
        oauth_expires_at: Option<u64>,
    ) -> Self {
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static(DEFAULT_UA));
        headers.insert(ACCEPT, HeaderValue::from_static("application/json, text/plain, */*"));

        let http = reqwest::Client::builder()
            .default_headers(headers)
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        let clean_tok = clean_opt(oauth_token);
        let resolved_mode = match (auth_mode, clean_tok.is_some()) {
            (AuthMode::OfficialOAuth21, true) => AuthMode::OfficialOAuth21,
            (AuthMode::ApiV2Token, true) => AuthMode::ApiV2Token,
            (AuthMode::None, true) => AuthMode::ApiV2Token,
            _ => AuthMode::None,
        };

        Self {
            http,
            state: Arc::new(RwLock::new(ClientState {
                client_id: clean_opt(client_id),
                oauth_token: clean_tok,
                auth_mode: resolved_mode,
                oauth_client_id: clean_opt(oauth_client_id),
                oauth_client_secret: clean_opt(oauth_client_secret),
                oauth_refresh_token: clean_opt(oauth_refresh_token),
                oauth_expires_at,
                tokens_dirty: false,
            })),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update_credentials(
        &self,
        client_id: Option<String>,
        oauth_token: Option<String>,
        auth_mode: AuthMode,
        oauth_client_id: Option<String>,
        oauth_client_secret: Option<String>,
        oauth_refresh_token: Option<String>,
        oauth_expires_at: Option<u64>,
    ) {
        let mut state = self.state.write().await;
        state.client_id = clean_opt(client_id);
        state.oauth_token = clean_opt(oauth_token);
        state.auth_mode = match (auth_mode, state.oauth_token.is_some()) {
            (AuthMode::OfficialOAuth21, true) => AuthMode::OfficialOAuth21,
            (AuthMode::ApiV2Token, true) => AuthMode::ApiV2Token,
            (AuthMode::None, true) => AuthMode::ApiV2Token,
            _ => AuthMode::None,
        };
        state.oauth_client_id = clean_opt(oauth_client_id);
        state.oauth_client_secret = clean_opt(oauth_client_secret);
        state.oauth_refresh_token = clean_opt(oauth_refresh_token);
        state.oauth_expires_at = oauth_expires_at;
        state.tokens_dirty = false;
    }

    pub async fn take_refreshed_tokens(&self) -> Option<OAuthTokenSet> {
        let mut state = self.state.write().await;
        if !state.tokens_dirty {
            return None;
        }
        state.tokens_dirty = false;
        let token = state.oauth_token.clone()?;
        Some(OAuthTokenSet {
            access_token: token,
            refresh_token: state.oauth_refresh_token.clone(),
            expires_at: state.oauth_expires_at,
        })
    }

    pub async fn current_client_id(&self) -> Option<String> {
        self.state.read().await.client_id.clone()
    }

    pub async fn run_oauth_pkce_login(
        &self,
        oauth_client_id: &str,
        oauth_client_secret: Option<&str>,
        redirect_uri: &str,
        cancel_rx: oneshot::Receiver<()>,
    ) -> Result<OAuthTokenSet> {
        let tokens = oauth::run_pkce_login(
            &self.http,
            oauth_client_id,
            oauth_client_secret,
            redirect_uri,
            cancel_rx,
        )
        .await?;

        let mut state = self.state.write().await;
        state.oauth_token = Some(tokens.access_token.clone());
        state.auth_mode = AuthMode::OfficialOAuth21;
        state.oauth_client_id = clean_opt(Some(oauth_client_id.to_string()));
        state.oauth_client_secret = clean_opt(oauth_client_secret.map(String::from));
        state.oauth_refresh_token = tokens.refresh_token.clone();
        state.oauth_expires_at = tokens.expires_at;
        state.tokens_dirty = false;
        Ok(tokens)
    }

    async fn try_refresh_official_token(&self) -> Result<()> {
        let (cid, secret, refresh) = {
            let st = self.state.read().await;
            if st.auth_mode != AuthMode::OfficialOAuth21 {
                return Err(anyhow!("Not using official OAuth 2.1"));
            }
            let cid = st
                .oauth_client_id
                .clone()
                .ok_or_else(|| anyhow!("Missing OAuth Client ID for refresh"))?;
            let refresh = st
                .oauth_refresh_token
                .clone()
                .ok_or_else(|| anyhow!("Session expired; please sign in again"))?;
            (cid, st.oauth_client_secret.clone(), refresh)
        };

        let new_tokens = oauth::refresh_oauth_token(&self.http, &cid, secret.as_deref(), &refresh).await?;
        let mut st = self.state.write().await;
        st.oauth_token = Some(new_tokens.access_token);
        st.oauth_refresh_token = new_tokens.refresh_token.or(st.oauth_refresh_token.clone());
        st.oauth_expires_at = new_tokens.expires_at;
        st.tokens_dirty = true;
        Ok(())
    }

    async fn maybe_refresh_before_request(&self) {
        let needs_refresh = {
            let st = self.state.read().await;
            st.auth_mode == AuthMode::OfficialOAuth21
                && st.oauth_refresh_token.is_some()
                && st
                    .oauth_expires_at
                    .map(|exp| oauth::unix_now_secs().saturating_add(60) >= exp)
                    .unwrap_or(false)
        };
        if needs_refresh {
            let _ = self.try_refresh_official_token().await;
        }
    }

    async fn auth_mode(&self) -> AuthMode {
        self.state.read().await.auth_mode
    }

    pub async fn ensure_client_id(&self) -> Result<String> {
        if let Some(cid) = self.state.read().await.client_id.clone() {
            return Ok(cid);
        }
        let discovered = self.discover_client_id().await?;
        self.state.write().await.client_id = Some(discovered.clone());
        Ok(discovered)
    }

    async fn refresh_client_id(&self) -> Result<String> {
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

        for script_url in scripts.into_iter().take(16) {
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

    async fn send_request(&self, method: Method, url: &str, send_auth: bool) -> Result<reqwest::Response> {
        if send_auth {
            self.maybe_refresh_before_request().await;
        }
        let token = if send_auth {
            self.state.read().await.oauth_token.clone()
        } else {
            None
        };
        let mut req = self.http.request(method, url);
        if let Some(tok) = token {
            req = req.header(AUTHORIZATION, format!("OAuth {tok}"));
        }
        Ok(req.send().await?)
    }

    async fn get_json_with_retry(&self, url: &str, is_v2: bool, send_auth: bool) -> Result<Value> {
        let resp = self.send_request(Method::GET, url, send_auth).await?;
        let status = resp.status();
        if status.is_success() {
            return Ok(resp.json::<Value>().await?);
        }

        if status.as_u16() == 401 && !is_v2 && send_auth && self.try_refresh_official_token().await.is_ok() {
            let retry = self.send_request(Method::GET, url, true).await?;
            let rstatus = retry.status();
            if rstatus.is_success() {
                return Ok(retry.json::<Value>().await?);
            }
            return Err(anyhow!("SoundCloud API HTTP {rstatus}"));
        }

        if is_v2 && matches!(status.as_u16(), 401 | 403) && url.contains("client_id=") {
            if let Ok(new_cid) = self.refresh_client_id().await {
                let updated_url = replace_query_param(url, "client_id", &new_cid);
                let retry = self.send_request(Method::GET, &updated_url, send_auth).await?;
                let rstatus = retry.status();
                if rstatus.is_success() {
                    return Ok(retry.json::<Value>().await?);
                }
                return Err(anyhow!("SoundCloud API HTTP {rstatus}"));
            }
        }

        Err(anyhow!("SoundCloud API HTTP {status}"))
    }

    pub async fn auth_status(&self) -> AuthStatus {
        let (has_cid, has_token, mode) = {
            let st = self.state.read().await;
            (st.client_id.is_some(), st.oauth_token.is_some(), st.auth_mode)
        };

        if !has_token || mode == AuthMode::None {
            return AuthStatus {
                client_id_ready: has_cid,
                authenticated: false,
                auth_mode: AuthMode::None,
                user_id: None,
                username: None,
                mode_label: if has_cid {
                    "Guest · API ready".to_string()
                } else {
                    "Preview mode".to_string()
                },
            };
        }

        if mode == AuthMode::OfficialOAuth21 {
            let url = format!("{API_OFFICIAL}/me");
            return match self.get_json_with_retry(&url, false, true).await {
                Ok(json) => AuthStatus {
                    client_id_ready: has_cid,
                    authenticated: true,
                    auth_mode: AuthMode::OfficialOAuth21,
                    user_id: json.get("id").and_then(Value::as_u64),
                    username: json.get("username").and_then(Value::as_str).map(String::from),
                    mode_label: "OAuth 2.1".to_string(),
                },
                Err(err) => AuthStatus {
                    client_id_ready: has_cid,
                    authenticated: false,
                    auth_mode: AuthMode::OfficialOAuth21,
                    user_id: None,
                    username: None,
                    mode_label: format!("OAuth error: {err}"),
                },
            };
        }

        let cid = match self.ensure_client_id().await {
            Ok(c) => c,
            Err(_) => {
                return AuthStatus {
                    client_id_ready: false,
                    authenticated: false,
                    auth_mode: AuthMode::ApiV2Token,
                    user_id: None,
                    username: None,
                    mode_label: "Offline · Token saved".to_string(),
                };
            }
        };

        let url = format!("{API_V2}/me?client_id={}", urlencoding::encode(&cid));
        match self.get_json_with_retry(&url, true, true).await {
            Ok(json) => AuthStatus {
                client_id_ready: true,
                authenticated: true,
                auth_mode: AuthMode::ApiV2Token,
                user_id: json.get("id").and_then(Value::as_u64),
                username: json.get("username").and_then(Value::as_str).map(String::from),
                mode_label: "Connected".to_string(),
            },
            Err(_) => AuthStatus {
                client_id_ready: true,
                authenticated: false,
                auth_mode: AuthMode::ApiV2Token,
                user_id: None,
                username: None,
                mode_label: "Token rejected".to_string(),
            },
        }
    }

    pub async fn fetch_charts(&self, limit: usize) -> Result<Vec<Track>> {
        if self.auth_mode().await == AuthMode::OfficialOAuth21 {
            let url = format!("{API_OFFICIAL}/tracks?limit={limit}&linked_partitioning=true");
            if let Ok(json) = self.get_json_with_retry(&url, false, true).await {
                if let Some(collection) = json.get("collection").and_then(Value::as_array) {
                    let tracks: Vec<Track> = collection.iter().filter_map(parse_track).collect();
                    if !tracks.is_empty() {
                        return Ok(tracks);
                    }
                }
            }
        }

        let cid = self.ensure_client_id().await?;
        let url = format!(
            "{API_V2}/charts?kind=top&genre=soundcloud%3Agenres%3Aall-music&limit={limit}&client_id={}",
            urlencoding::encode(&cid)
        );
        match self.get_json_with_retry(&url, true, false).await {
            Ok(json) => {
                let tracks: Vec<Track> = json
                    .get("collection")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|item| item.get("track").or(Some(item)).and_then(parse_track))
                            .collect()
                    })
                    .unwrap_or_default();
                if !tracks.is_empty() {
                    return Ok(tracks);
                }
            }
            Err(_) => {}
        }

        self.search_tracks("electronic", limit).await
    }

    pub async fn fetch_stream(&self, limit: usize) -> Result<Vec<Track>> {
        let mode = self.auth_mode().await;
        match mode {
            AuthMode::OfficialOAuth21 => {
                let candidates = [
                    format!("{API_OFFICIAL}/me/feed/tracks?limit={limit}&linked_partitioning=true"),
                    format!("{API_OFFICIAL}/me/activities/tracks?limit={limit}&linked_partitioning=true"),
                ];
                for url in candidates {
                    if let Ok(json) = self.get_json_with_retry(&url, false, true).await {
                        if let Some(arr) = json.get("collection").and_then(Value::as_array) {
                            let tracks: Vec<Track> = arr
                                .iter()
                                .filter_map(|item| {
                                    item.get("origin")
                                        .or_else(|| item.get("track"))
                                        .or(Some(item))
                                        .and_then(parse_track)
                                })
                                .collect();
                            if !tracks.is_empty() {
                                return Ok(tracks);
                            }
                        }
                    }
                }
                self.fetch_charts(limit).await
            }
            AuthMode::ApiV2Token => {
                let cid = self.ensure_client_id().await?;
                let url = format!("{API_V2}/stream?limit={limit}&client_id={}", urlencoding::encode(&cid));
                let json = self.get_json_with_retry(&url, true, true).await?;
                let tracks = json
                    .get("collection")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|item| item.get("track").and_then(parse_track))
                            .collect()
                    })
                    .unwrap_or_default();
                Ok(tracks)
            }
            AuthMode::None => self.fetch_charts(limit).await,
        }
    }

    pub async fn search_tracks(&self, query: &str, limit: usize) -> Result<Vec<Track>> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }

        if self.auth_mode().await == AuthMode::OfficialOAuth21 {
            let url = format!(
                "{API_OFFICIAL}/tracks?q={}&limit={limit}&linked_partitioning=true",
                urlencoding::encode(trimmed)
            );
            let json = self.get_json_with_retry(&url, false, true).await?;
            let items = json
                .get("collection")
                .and_then(Value::as_array)
                .or_else(|| json.as_array());
            return Ok(items
                .map(|arr| arr.iter().filter_map(parse_track).collect())
                .unwrap_or_default());
        }

        let cid = self.ensure_client_id().await?;
        let url = format!(
            "{API_V2}/search/tracks?q={}&limit={limit}&client_id={}",
            urlencoding::encode(trimmed),
            urlencoding::encode(&cid)
        );
        let json = self.get_json_with_retry(&url, true, false).await?;
        let Some(collection) = json.get("collection").and_then(Value::as_array) else {
            return Ok(Vec::new());
        };
        Ok(collection.iter().filter_map(parse_track).collect())
    }

    pub async fn fetch_likes_page(
        &self,
        next_href: Option<&str>,
        limit: usize,
    ) -> Result<PagedResult<Track>> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::None {
            return Err(anyhow!("Sign in to load your Likes"));
        }

        let (url, is_v2) = if mode == AuthMode::OfficialOAuth21 {
            let u = match next_href {
                Some(next) => next.to_string(),
                None => format!("{API_OFFICIAL}/me/likes/tracks?limit={limit}&linked_partitioning=true"),
            };
            (u, false)
        } else {
            let cid = self.ensure_client_id().await?;
            let u = match next_href {
                Some(next) => ensure_query_param(next, "client_id", &cid),
                None => format!(
                    "{API_V2}/me/likes/tracks?limit={limit}&client_id={}",
                    urlencoding::encode(&cid)
                ),
            };
            (u, true)
        };

        let json = self.get_json_with_retry(&url, is_v2, true).await?;
        let next = json.get("next_href").and_then(Value::as_str).map(String::from);
        let items = json
            .get("collection")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| item.get("track").or(Some(item)).and_then(parse_track))
                    .collect()
            })
            .unwrap_or_default();

        Ok(PagedResult { items, next_href: next })
    }

    pub async fn fetch_playlists_page(
        &self,
        next_href: Option<&str>,
        limit: usize,
    ) -> Result<PagedResult<Playlist>> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::None {
            return Err(anyhow!("Sign in to load your Playlists"));
        }

        if mode == AuthMode::OfficialOAuth21 {
            let mut items = Vec::new();
            let mut seen = HashSet::new();
            let url = match next_href {
                Some(next) => next.to_string(),
                None => format!("{API_OFFICIAL}/me/playlists?limit={limit}&linked_partitioning=true"),
            };
            let json = self.get_json_with_retry(&url, false, true).await?;
            let next = json.get("next_href").and_then(Value::as_str).map(String::from);
            if let Some(arr) = json.get("collection").and_then(Value::as_array) {
                for raw in arr {
                    if let Some(pl) = parse_playlist(raw)
                        && seen.insert(pl.id)
                    {
                        items.push(pl);
                    }
                }
            }
            if next_href.is_none() {
                let liked_url = format!("{API_OFFICIAL}/me/likes/playlists?limit={limit}&linked_partitioning=true");
                if let Ok(liked_json) = self.get_json_with_retry(&liked_url, false, true).await
                    && let Some(arr) = liked_json.get("collection").and_then(Value::as_array)
                {
                    for raw in arr {
                        let target = raw.get("playlist").unwrap_or(raw);
                        if let Some(pl) = parse_playlist(target)
                            && seen.insert(pl.id)
                        {
                            items.push(pl);
                        }
                    }
                }
            }
            return Ok(PagedResult { items, next_href: next });
        }

        let cid = self.ensure_client_id().await?;
        let url = match next_href {
            Some(next) => ensure_query_param(next, "client_id", &cid),
            None => format!(
                "{API_V2}/me/library/all?limit={limit}&client_id={}",
                urlencoding::encode(&cid)
            ),
        };
        let json = self.get_json_with_retry(&url, true, true).await?;
        let next = json.get("next_href").and_then(Value::as_str).map(String::from);
        let mut seen = HashSet::new();
        let mut items = Vec::new();
        if let Some(collection) = json.get("collection").and_then(Value::as_array) {
            for item in collection {
                let Some(target) = item.get("playlist").or_else(|| item.get("system_playlist")) else {
                    continue;
                };
                if let Some(pl) = parse_playlist(target)
                    && seen.insert(pl.id)
                {
                    items.push(pl);
                }
            }
        }
        Ok(PagedResult { items, next_href: next })
    }

    pub async fn hydrate_playlist(&self, playlist: &Playlist) -> Result<Playlist> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::OfficialOAuth21 {
            let mut tracks = Vec::new();
            let mut next = Some(format!(
                "{API_OFFICIAL}/playlists/{}/tracks?limit=200&linked_partitioning=true",
                playlist.id
            ));
            let mut pages = 0;
            while let Some(url) = next.take() {
                if pages >= 5 {
                    break;
                }
                pages += 1;
                let json = self.get_json_with_retry(&url, false, true).await?;
                if let Some(arr) = json.get("collection").and_then(Value::as_array) {
                    tracks.extend(arr.iter().filter_map(parse_track));
                } else if let Some(arr) = json.as_array() {
                    tracks.extend(arr.iter().filter_map(parse_track));
                    break;
                }
                next = json.get("next_href").and_then(Value::as_str).map(String::from);
            }
            let mut updated = playlist.clone();
            if !tracks.is_empty() {
                updated.duration_ms = tracks.iter().map(|t| t.duration_ms).sum();
                updated.track_count = updated.track_count.max(tracks.len());
                updated.tracks = tracks;
            }
            updated.needs_hydration = false;
            return Ok(updated);
        }

        let cid = self.ensure_client_id().await?;
        let mut by_id: HashMap<u64, Track> = playlist
            .tracks
            .iter()
            .cloned()
            .map(|t| (t.id, t))
            .collect();

        let ordered_ids = if !playlist.track_ids.is_empty() {
            playlist.track_ids.clone()
        } else {
            let detail_url = format!(
                "{API_V2}/playlists/{}?representation=full&client_id={}",
                playlist.id,
                urlencoding::encode(&cid)
            );
            if let Ok(detail) = self.get_json_with_retry(&detail_url, true, true).await
                && let Some(pl) = parse_playlist(&detail)
            {
                for t in pl.tracks {
                    by_id.entry(t.id).or_insert(t);
                }
                pl.track_ids
            } else {
                Vec::new()
            }
        };

        let missing: Vec<u64> = ordered_ids
            .iter()
            .copied()
            .filter(|id| !by_id.contains_key(id))
            .collect();

        for chunk in missing.chunks(50) {
            let ids_param = chunk
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(",");
            let url = format!(
                "{API_V2}/tracks?ids={}&client_id={}",
                urlencoding::encode(&ids_param),
                urlencoding::encode(&cid)
            );
            if let Ok(json) = self.get_json_with_retry(&url, true, true).await
                && let Some(arr) = json.as_array()
            {
                for raw in arr {
                    if let Some(track) = parse_track(raw) {
                        by_id.insert(track.id, track);
                    }
                }
            }
        }

        let mut updated = playlist.clone();
        if !ordered_ids.is_empty() {
            updated.tracks = ordered_ids.iter().filter_map(|id| by_id.remove(id)).collect();
            updated.track_ids = ordered_ids;
        }
        updated.duration_ms = updated.tracks.iter().map(|t| t.duration_ms).sum();
        updated.track_count = updated.track_count.max(updated.tracks.len());
        updated.needs_hydration = false;
        Ok(updated)
    }

    pub async fn set_track_liked(&self, user_id: Option<u64>, track_id: u64, liked: bool) -> Result<()> {
        let mode = self.auth_mode().await;
        match mode {
            AuthMode::OfficialOAuth21 => {
                let method = if liked { Method::POST } else { Method::DELETE };
                let url = format!("{API_OFFICIAL}/likes/tracks/{track_id}");
                let resp = self.send_request(method.clone(), &url, true).await?;
                if resp.status().is_success() {
                    return Ok(());
                }
                if resp.status().as_u16() == 401 && self.try_refresh_official_token().await.is_ok() {
                    let retry = self.send_request(method, &url, true).await?;
                    if retry.status().is_success() {
                        return Ok(());
                    }
                    return Err(anyhow!("Like sync failed: HTTP {}", retry.status()));
                }
                Err(anyhow!("Like sync failed: HTTP {}", resp.status()))
            }
            AuthMode::ApiV2Token => {
                let uid = user_id.ok_or_else(|| anyhow!("Missing SoundCloud user ID"))?;
                let cid = self.ensure_client_id().await?;
                let method = if liked { Method::PUT } else { Method::DELETE };
                let url = format!(
                    "{API_V2}/users/{uid}/track_likes/{track_id}?client_id={}",
                    urlencoding::encode(&cid)
                );
                let resp = self.send_request(method.clone(), &url, true).await?;
                if resp.status().is_success() {
                    return Ok(());
                }
                if matches!(resp.status().as_u16(), 401 | 403)
                    && let Ok(new_cid) = self.refresh_client_id().await
                {
                    let updated_url = replace_query_param(&url, "client_id", &new_cid);
                    let retry = self.send_request(method, &updated_url, true).await?;
                    if retry.status().is_success() {
                        return Ok(());
                    }
                    return Err(anyhow!("Like sync failed: HTTP {}", retry.status()));
                }
                Err(anyhow!("Like sync failed: HTTP {}", resp.status()))
            }
            AuthMode::None => Ok(()),
        }
    }

    pub async fn resolve_stream_url(&self, track: &Track) -> Result<String> {
        if track.is_demo {
            return Err(anyhow!(
                "Demo preview track — connect to SoundCloud to stream live audio"
            ));
        }

        let mode = self.auth_mode().await;
        if mode == AuthMode::OfficialOAuth21 {
            let streams_url = format!("{API_OFFICIAL}/tracks/{}/streams", track.id);
            if let Ok(json) = self.get_json_with_retry(&streams_url, false, true).await {
                for key in [
                    "hls_aac_160_url",
                    "hls_mp3_128_url",
                    "http_mp3_128_url",
                    "hls_aac_96_url",
                    "preview_mp3_128_url",
                ] {
                    if let Some(url) = json.get(key).and_then(Value::as_str) {
                        return Ok(url.to_string());
                    }
                }
            }
            if let Some(stream_url) = track.official_stream_url.as_deref() {
                let no_redirect = reqwest::Client::builder()
                    .redirect(reqwest::redirect::Policy::none())
                    .timeout(std::time::Duration::from_secs(10))
                    .build()
                    .unwrap_or_else(|_| self.http.clone());
                self.maybe_refresh_before_request().await;
                let token = self.state.read().await.oauth_token.clone();
                let mut req = no_redirect.get(stream_url);
                if let Some(tok) = token {
                    req = req.header(AUTHORIZATION, format!("OAuth {tok}"));
                }
                if let Ok(resp) = req.send().await {
                    if let Some(loc) = resp.headers().get("location").and_then(|v| v.to_str().ok()) {
                        return Ok(loc.to_string());
                    }
                    if resp.status().is_success() {
                        return Ok(stream_url.to_string());
                    }
                }
            }
        }

        let cid = self.ensure_client_id().await?;
        let chosen = pick_best_transcoding(&track.transcodings)
            .ok_or_else(|| anyhow!("No playable stream transcoding found for this track"))?;

        let mut url = ensure_query_param(&chosen.url, "client_id", &cid);
        if let Some(auth) = track.track_authorization.as_deref() {
            url = ensure_query_param(&url, "track_authorization", auth);
        }
        let send_auth = mode != AuthMode::None;
        let json = self.get_json_with_retry(&url, true, send_auth).await?;
        json.get("url")
            .and_then(Value::as_str)
            .map(String::from)
            .ok_or_else(|| anyhow!("Stream endpoint did not return a playable URL"))
    }
}

fn replace_query_param(url: &str, key: &str, value: &str) -> String {
    let encoded_val = urlencoding::encode(value);
    let Some((base, query)) = url.split_once('?') else {
        return format!("{url}?{key}={encoded_val}");
    };
    let mut found = false;
    let params: Vec<String> = query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|pair| {
            let k = pair.split_once('=').map(|(k, _)| k).unwrap_or(pair);
            if k == key {
                found = true;
                format!("{key}={encoded_val}")
            } else {
                pair.to_string()
            }
        })
        .collect();
    if found {
        format!("{base}?{}", params.join("&"))
    } else if params.is_empty() {
        format!("{base}?{key}={encoded_val}")
    } else {
        format!("{base}?{}&{key}={encoded_val}", params.join("&"))
    }
}

fn ensure_query_param(url: &str, key: &str, value: &str) -> String {
    if let Some((_, query)) = url.split_once('?')
        && query
            .split('&')
            .any(|p| p.split_once('=').map(|(k, _)| k).unwrap_or(p) == key)
    {
        return url.to_string();
    }
    let sep = if url.contains('?') { '&' } else { '?' };
    format!("{url}{sep}{key}={}", urlencoding::encode(value))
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

    let access_preview = v.get("access").and_then(Value::as_str) == Some("preview");
    let all_snipped = access_preview
        || (!transcodings.is_empty() && transcodings.iter().all(|t| t.snipped));
    let likes_count = v
        .get("likes_count")
        .or_else(|| v.get("favoritings_count"))
        .and_then(Value::as_u64)
        .unwrap_or(0);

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
        likes_count,
        transcodings,
        track_authorization: v
            .get("track_authorization")
            .and_then(Value::as_str)
            .map(String::from),
        official_stream_url: v.get("stream_url").and_then(Value::as_str).map(String::from),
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

    let mut tracks = Vec::new();
    let mut track_ids = Vec::new();
    if let Some(arr) = v.get("tracks").and_then(Value::as_array) {
        for item in arr {
            if let Some(tid) = item.get("id").and_then(Value::as_u64) {
                track_ids.push(tid);
            }
            if let Some(track) = parse_track(item) {
                tracks.push(track);
            }
        }
    }

    let track_count = v
        .get("track_count")
        .and_then(Value::as_u64)
        .map(|n| n as usize)
        .unwrap_or_else(|| track_ids.len().max(tracks.len()));

    let needs_hydration = tracks.len() < track_ids.len() || tracks.len() < track_count;

    Some(Playlist {
        id,
        title,
        user,
        artwork_url: v.get("artwork_url").and_then(Value::as_str).map(String::from),
        track_count,
        duration_ms: v.get("duration").and_then(Value::as_u64).unwrap_or(0),
        tracks,
        track_ids,
        needs_hydration,
    })
}

pub async fn fetch_waveform(waveform_url: &str, seed: u64, bars: usize) -> WaveformData {
    if !waveform_url.ends_with(".json") {
        return WaveformData::synthetic(seed, bars);
    }
    let Ok(client) = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
    else {
        return WaveformData::synthetic(seed, bars);
    };
    let Ok(resp) = client.get(waveform_url).send().await else {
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
            track_authorization: None,
            official_stream_url: None,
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
        let track_ids = items.iter().map(|t| t.id).collect();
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
            track_ids,
            needs_hydration: false,
        }
    };

    vec![
        make(7001, "Late Night Obsidian", "Soundrust Preview", &[9003, 9001, 9002, 9005, 9007]),
        make(7002, "Club Pulse 2AM", "SoundCloud Selects", &[9008, 9003, 9007, 9005]),
        make(7003, "Tokyo Rain Transit", "nora & lin", &[9002, 9004, 9001, 9006]),
        make(7004, "Faceted Synth Archive", "Soundrust Preview", &[9005, 9006, 9001, 9008]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_playlist_detects_stub_tracks() {
        let raw = serde_json::json!({
            "id": 42,
            "title": "My Set",
            "track_count": 3,
            "tracks": [
                { "id": 1, "title": "Track 1", "duration": 1000, "user": { "id": 9, "username": "a" } },
                { "id": 2 },
                { "id": 3 }
            ]
        });
        let pl = parse_playlist(&raw).unwrap();
        assert_eq!(pl.tracks.len(), 1);
        assert_eq!(pl.track_ids, vec![1, 2, 3]);
        assert!(pl.needs_hydration);
    }

    #[test]
    fn replace_and_ensure_query_param_work() {
        let url = "https://api-v2.soundcloud.com/me?limit=20&client_id=old";
        assert_eq!(
            replace_query_param(url, "client_id", "new"),
            "https://api-v2.soundcloud.com/me?limit=20&client_id=new"
        );
        assert_eq!(
            ensure_query_param("https://api-v2.soundcloud.com/me?limit=20", "client_id", "abc"),
            "https://api-v2.soundcloud.com/me?limit=20&client_id=abc"
        );
        assert_eq!(ensure_query_param(url, "client_id", "abc"), url);
    }
}
