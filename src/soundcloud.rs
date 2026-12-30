use crate::models::{
    AuthMode, AuthStatus, Comment, LibrarySnapshot, PagedResult, Playlist, ResolvedResource, Track,
    Transcoding, UserProfile, UserSummary, WaveformData,
};
use crate::oauth::{self, OAuthTokenSet};
use anyhow::{Context, Result, anyhow};
use regex::Regex;
use reqwest::Method;
use reqwest::header::{
    ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue, ORIGIN, REFERER, USER_AGENT,
};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tokio::sync::{RwLock, oneshot};

const API_V2: &str = "https://api-v2.soundcloud.com";
const API_OFFICIAL: &str = "https://api.soundcloud.com";
const DEFAULT_UA: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone)]
pub enum StreamResolution {
    Direct { url: String },
    Alternative { url: String, track: Track },
}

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

pub fn looks_like_soundcloud_url(input: &str) -> bool {
    let s = input.trim().to_ascii_lowercase();
    s.starts_with("https://soundcloud.com/")
        || s.starts_with("http://soundcloud.com/")
        || s.starts_with("https://www.soundcloud.com/")
        || s.starts_with("https://m.soundcloud.com/")
        || s.starts_with("https://on.soundcloud.com/")
        || s.starts_with("soundcloud.com/")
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

    async fn send_request(
        &self,
        method: Method,
        url: &str,
        send_auth: bool,
        body: Option<&Value>,
    ) -> Result<reqwest::Response> {
        if send_auth {
            self.maybe_refresh_before_request().await;
        }
        let token = if send_auth {
            self.state.read().await.oauth_token.clone()
        } else {
            None
        };
        let mut req = self.http.request(method, url);
        if url.starts_with(API_V2) {
            req = req
                .header(ORIGIN, "https://soundcloud.com")
                .header(REFERER, "https://soundcloud.com/");
        }
        if let Some(tok) = token {
            req = req.header(AUTHORIZATION, format!("OAuth {tok}"));
        }
        if let Some(json_body) = body {
            req = req
                .header(CONTENT_TYPE, "application/json")
                .body(serde_json::to_vec(json_body)?);
        }
        Ok(req.send().await?)
    }

    async fn request_with_retry(
        &self,
        method: Method,
        url: &str,
        is_v2: bool,
        send_auth: bool,
        body: Option<&Value>,
    ) -> Result<reqwest::Response> {
        let resp = self
            .send_request(method.clone(), url, send_auth, body)
            .await?;
        let status = resp.status();
        if status.is_success() {
            return Ok(resp);
        }

        if status.as_u16() == 401
            && !is_v2
            && send_auth
            && self.try_refresh_official_token().await.is_ok()
        {
            let retry = self.send_request(method, url, true, body).await?;
            if retry.status().is_success() {
                return Ok(retry);
            }
            return Err(format_api_error(retry).await);
        }

        let is_bot_blocked = resp.headers().contains_key("x-dd-b");
        if is_v2
            && !is_bot_blocked
            && matches!(status.as_u16(), 401 | 403)
            && url.contains("client_id=")
            && let Ok(new_cid) = self.refresh_client_id().await
        {
            let updated_url = replace_query_param(url, "client_id", &new_cid);
            let retry = self
                .send_request(method, &updated_url, send_auth, body)
                .await?;
            if retry.status().is_success() {
                return Ok(retry);
            }
            return Err(format_api_error(retry).await);
        }

        Err(format_api_error(resp).await)
    }

    async fn get_json_with_retry(&self, url: &str, is_v2: bool, send_auth: bool) -> Result<Value> {
        let resp = self
            .request_with_retry(Method::GET, url, is_v2, send_auth, None)
            .await?;
        Ok(resp.json::<Value>().await?)
    }

    async fn send_json_with_retry(
        &self,
        method: Method,
        url: &str,
        is_v2: bool,
        send_auth: bool,
        body: Option<&Value>,
    ) -> Result<Value> {
        let resp = self
            .request_with_retry(method, url, is_v2, send_auth, body)
            .await?;
        let text = resp.text().await.unwrap_or_default();
        if text.trim().is_empty() {
            return Ok(Value::Null);
        }
        Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    async fn resolve_v2_me_id(&self, user_id: Option<u64>) -> Result<u64> {
        if let Some(uid) = user_id {
            return Ok(uid);
        }
        let cid = self.ensure_client_id().await?;
        let url = format!("{API_V2}/me?client_id={}", urlencoding::encode(&cid));
        let json = self.get_json_with_retry(&url, true, true).await?;
        json.get("id")
            .and_then(Value::as_u64)
            .ok_or_else(|| anyhow!("Could not determine SoundCloud user ID"))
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
                avatar_url: None,
                mode_label: if has_cid {
                    "Guest · API ready".to_string()
                } else {
                    "Connecting...".to_string()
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
                    avatar_url: json.get("avatar_url").and_then(Value::as_str).map(String::from),
                    mode_label: "OAuth 2.1".to_string(),
                },
                Err(err) => AuthStatus {
                    client_id_ready: has_cid,
                    authenticated: false,
                    auth_mode: AuthMode::OfficialOAuth21,
                    user_id: None,
                    username: None,
                    avatar_url: None,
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
                    avatar_url: None,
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
                avatar_url: json.get("avatar_url").and_then(Value::as_str).map(String::from),
                mode_label: "Connected".to_string(),
            },
            Err(_) => AuthStatus {
                client_id_ready: true,
                authenticated: false,
                auth_mode: AuthMode::ApiV2Token,
                user_id: None,
                username: None,
                avatar_url: None,
                mode_label: "Token rejected".to_string(),
            },
        }
    }

    pub async fn fetch_library_snapshot(&self, user_id: Option<u64>) -> LibrarySnapshot {
        let mode = self.auth_mode().await;
        if mode == AuthMode::None {
            return LibrarySnapshot::default();
        }
        let mut snap = LibrarySnapshot::default();
        if mode == AuthMode::ApiV2Token {
            let Ok(cid) = self.ensure_client_id().await else {
                return snap;
            };
            let enc = urlencoding::encode(&cid);
            snap.liked_track_ids = self
                .fetch_id_list(&format!("{API_V2}/me/track_likes/ids?limit=5000&client_id={enc}"), true)
                .await;
            snap.liked_playlist_ids = self
                .fetch_id_list(&format!("{API_V2}/me/playlist_likes/ids?limit=2000&client_id={enc}"), true)
                .await;
            snap.following_ids = self
                .fetch_id_list(&format!("{API_V2}/me/followings/ids?limit=5000&client_id={enc}"), true)
                .await;
            snap.reposted_track_ids = self
                .fetch_id_list(&format!("{API_V2}/me/track_reposts/ids?limit=5000&client_id={enc}"), true)
                .await;
            snap.reposted_playlist_ids = self
                .fetch_id_list(&format!("{API_V2}/me/playlist_reposts/ids?limit=2000&client_id={enc}"), true)
                .await;
            if snap.liked_track_ids.is_empty()
                && let Ok(uid) = self.resolve_v2_me_id(user_id).await
                && let Ok(page) = self.fetch_likes_page(Some(uid), None, 200).await
            {
                snap.liked_track_ids = page.items.into_iter().map(|t| t.id).collect();
            }
        } else {
            if let Ok(json) = self
                .get_json_with_retry(&format!("{API_OFFICIAL}/me/likes/tracks?limit=200&linked_partitioning=true"), false, true)
                .await
            {
                snap.liked_track_ids = extract_track_collection(&json).into_iter().map(|t| t.id).collect();
            }
            if let Ok(json) = self
                .get_json_with_retry(&format!("{API_OFFICIAL}/me/likes/playlists?limit=200&linked_partitioning=true"), false, true)
                .await
            {
                snap.liked_playlist_ids = extract_playlist_collection(&json).into_iter().map(|p| p.id).collect();
            }
            if let Ok(json) = self
                .get_json_with_retry(&format!("{API_OFFICIAL}/me/followings?limit=200&linked_partitioning=true"), false, true)
                .await
            {
                snap.following_ids = extract_user_collection(&json).into_iter().map(|u| u.id).collect();
            }
        }
        snap
    }

    async fn fetch_id_list(&self, first_url: &str, is_v2: bool) -> Vec<u64> {
        let mut ids = Vec::new();
        let mut next = Some(first_url.to_string());
        let mut pages = 0;
        while let Some(url) = next.take() {
            if pages >= 6 {
                break;
            }
            pages += 1;
            let url_with_cid = if is_v2 {
                match self.state.read().await.client_id.clone() {
                    Some(cid) => ensure_query_param(&url, "client_id", &cid),
                    None => url,
                }
            } else {
                url
            };
            let Ok(json) = self.get_json_with_retry(&url_with_cid, is_v2, true).await else {
                break;
            };
            if let Some(arr) = json.get("collection").and_then(Value::as_array) {
                ids.extend(arr.iter().filter_map(Value::as_u64));
            } else if let Some(arr) = json.as_array() {
                ids.extend(arr.iter().filter_map(Value::as_u64));
                break;
            }
            next = json.get("next_href").and_then(Value::as_str).map(String::from);
        }
        ids
    }

    pub async fn fetch_charts_page(
        &self,
        genre_urn: &str,
        kind: &str,
        next_href: Option<&str>,
        limit: usize,
    ) -> Result<PagedResult<Track>> {
        if self.auth_mode().await == AuthMode::OfficialOAuth21 && next_href.is_none() {
            let url = format!("{API_OFFICIAL}/tracks?limit={limit}&linked_partitioning=true");
            if let Ok(json) = self.get_json_with_retry(&url, false, true).await {
                let items = extract_track_collection(&json);
                if !items.is_empty() {
                    return Ok(PagedResult {
                        items,
                        next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
                    });
                }
            }
        }

        let cid = self.ensure_client_id().await?;
        let url = match next_href {
            Some(next) => ensure_query_param(next, "client_id", &cid),
            None => format!(
                "{API_V2}/charts?kind={}&genre={}&limit={limit}&client_id={}",
                urlencoding::encode(kind),
                urlencoding::encode(genre_urn),
                urlencoding::encode(&cid)
            ),
        };
        let send_auth = self.auth_mode().await == AuthMode::ApiV2Token;
        match self.get_json_with_retry(&url, true, send_auth).await {
            Ok(json) => {
                let items = extract_track_collection(&json);
                if !items.is_empty() || next_href.is_some() {
                    return Ok(PagedResult {
                        items,
                        next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
                    });
                }
            }
            Err(_) if next_href.is_none() => {}
            Err(e) => return Err(e),
        }

        let fallback_q = genre_urn
            .rsplit(':')
            .next()
            .filter(|g| *g != "all-music")
            .unwrap_or("electronic");
        self.search_tracks_page(fallback_q, None, limit).await
    }

    pub async fn fetch_stream_page(
        &self,
        next_href: Option<&str>,
        limit: usize,
    ) -> Result<PagedResult<Track>> {
        let mode = self.auth_mode().await;
        match mode {
            AuthMode::OfficialOAuth21 => {
                let candidates = match next_href {
                    Some(next) => vec![next.to_string()],
                    None => vec![
                        format!("{API_OFFICIAL}/me/feed/tracks?limit={limit}&linked_partitioning=true"),
                        format!("{API_OFFICIAL}/me/activities/tracks?limit={limit}&linked_partitioning=true"),
                    ],
                };
                for url in candidates {
                    if let Ok(json) = self.get_json_with_retry(&url, false, true).await {
                        let items = extract_stream_tracks(&json);
                        if !items.is_empty() || next_href.is_some() {
                            return Ok(PagedResult {
                                items,
                                next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
                            });
                        }
                    }
                }
                self.fetch_charts_page("soundcloud:genres:all-music", "top", None, limit)
                    .await
            }
            AuthMode::ApiV2Token => {
                let cid = self.ensure_client_id().await?;
                let url = match next_href {
                    Some(next) => ensure_query_param(next, "client_id", &cid),
                    None => format!(
                        "{API_V2}/stream?limit={limit}&client_id={}",
                        urlencoding::encode(&cid)
                    ),
                };
                let json = self.get_json_with_retry(&url, true, true).await?;
                Ok(PagedResult {
                    items: extract_stream_tracks(&json),
                    next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
                })
            }
            AuthMode::None => {
                self.fetch_charts_page("soundcloud:genres:all-music", "top", next_href, limit)
                    .await
            }
        }
    }

    pub async fn fetch_play_history(&self, limit: usize) -> Result<Vec<Track>> {
        let mode = self.auth_mode().await;
        if mode != AuthMode::ApiV2Token {
            return Err(anyhow!("SoundCloud play history requires browser session sign-in"));
        }
        let cid = self.ensure_client_id().await?;
        let url = format!(
            "{API_V2}/me/play-history/tracks?limit={limit}&client_id={}",
            urlencoding::encode(&cid)
        );
        let json = self.get_json_with_retry(&url, true, true).await?;
        Ok(extract_track_collection(&json))
    }

    pub async fn search_tracks_page(
        &self,
        query: &str,
        next_href: Option<&str>,
        limit: usize,
    ) -> Result<PagedResult<Track>> {
        let trimmed = query.trim();
        if trimmed.is_empty() && next_href.is_none() {
            return Ok(PagedResult::default());
        }

        if self.auth_mode().await == AuthMode::OfficialOAuth21 {
            let url = match next_href {
                Some(next) => next.to_string(),
                None => format!(
                    "{API_OFFICIAL}/tracks?q={}&limit={limit}&linked_partitioning=true",
                    urlencoding::encode(trimmed)
                ),
            };
            let json = self.get_json_with_retry(&url, false, true).await?;
            return Ok(PagedResult {
                items: extract_track_collection(&json),
                next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
            });
        }

        let cid = self.ensure_client_id().await?;
        let url = match next_href {
            Some(next) => ensure_query_param(next, "client_id", &cid),
            None => format!(
                "{API_V2}/search/tracks?q={}&limit={limit}&client_id={}",
                urlencoding::encode(trimmed),
                urlencoding::encode(&cid)
            ),
        };
        let send_auth = self.auth_mode().await == AuthMode::ApiV2Token;
        let json = self.get_json_with_retry(&url, true, send_auth).await?;
        Ok(PagedResult {
            items: extract_track_collection(&json),
            next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
        })
    }

    pub async fn search_users_page(
        &self,
        query: &str,
        next_href: Option<&str>,
        limit: usize,
    ) -> Result<PagedResult<UserSummary>> {
        let trimmed = query.trim();
        if trimmed.is_empty() && next_href.is_none() {
            return Ok(PagedResult::default());
        }

        if self.auth_mode().await == AuthMode::OfficialOAuth21 {
            let url = match next_href {
                Some(next) => next.to_string(),
                None => format!(
                    "{API_OFFICIAL}/users?q={}&limit={limit}&linked_partitioning=true",
                    urlencoding::encode(trimmed)
                ),
            };
            let json = self.get_json_with_retry(&url, false, true).await?;
            return Ok(PagedResult {
                items: extract_user_collection(&json),
                next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
            });
        }

        let cid = self.ensure_client_id().await?;
        let url = match next_href {
            Some(next) => ensure_query_param(next, "client_id", &cid),
            None => format!(
                "{API_V2}/search/users?q={}&limit={limit}&client_id={}",
                urlencoding::encode(trimmed),
                urlencoding::encode(&cid)
            ),
        };
        let send_auth = self.auth_mode().await == AuthMode::ApiV2Token;
        let json = self.get_json_with_retry(&url, true, send_auth).await?;
        Ok(PagedResult {
            items: extract_user_collection(&json),
            next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
        })
    }

    pub async fn search_playlists_page(
        &self,
        query: &str,
        next_href: Option<&str>,
        limit: usize,
    ) -> Result<PagedResult<Playlist>> {
        let trimmed = query.trim();
        if trimmed.is_empty() && next_href.is_none() {
            return Ok(PagedResult::default());
        }

        if self.auth_mode().await == AuthMode::OfficialOAuth21 {
            let url = match next_href {
                Some(next) => next.to_string(),
                None => format!(
                    "{API_OFFICIAL}/playlists?q={}&limit={limit}&linked_partitioning=true",
                    urlencoding::encode(trimmed)
                ),
            };
            let json = self.get_json_with_retry(&url, false, true).await?;
            return Ok(PagedResult {
                items: extract_playlist_collection(&json),
                next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
            });
        }

        let cid = self.ensure_client_id().await?;
        let url = match next_href {
            Some(next) => ensure_query_param(next, "client_id", &cid),
            None => format!(
                "{API_V2}/search/playlists_without_albums?q={}&limit={limit}&client_id={}",
                urlencoding::encode(trimmed),
                urlencoding::encode(&cid)
            ),
        };
        let send_auth = self.auth_mode().await == AuthMode::ApiV2Token;
        let json = self.get_json_with_retry(&url, true, send_auth).await?;
        Ok(PagedResult {
            items: extract_playlist_collection(&json),
            next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
        })
    }

    pub async fn search_albums_page(
        &self,
        query: &str,
        next_href: Option<&str>,
        limit: usize,
    ) -> Result<PagedResult<Playlist>> {
        let trimmed = query.trim();
        if trimmed.is_empty() && next_href.is_none() {
            return Ok(PagedResult::default());
        }

        if self.auth_mode().await == AuthMode::OfficialOAuth21 {
            let mut page = self.search_playlists_page(trimmed, next_href, limit).await?;
            page.items.retain(|p| p.is_album);
            return Ok(page);
        }

        let cid = self.ensure_client_id().await?;
        let url = match next_href {
            Some(next) => ensure_query_param(next, "client_id", &cid),
            None => format!(
                "{API_V2}/search/albums?q={}&limit={limit}&client_id={}",
                urlencoding::encode(trimmed),
                urlencoding::encode(&cid)
            ),
        };
        let send_auth = self.auth_mode().await == AuthMode::ApiV2Token;
        let json = self.get_json_with_retry(&url, true, send_auth).await?;
        Ok(PagedResult {
            items: extract_playlist_collection(&json),
            next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
        })
    }

    pub async fn resolve_url(&self, raw_url: &str) -> Result<ResolvedResource> {
        let trimmed = raw_url.trim();
        let full_url = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            trimmed.to_string()
        } else {
            format!("https://{trimmed}")
        };

        let mode = self.auth_mode().await;
        let json = if mode == AuthMode::OfficialOAuth21 {
            let url = format!(
                "{API_OFFICIAL}/resolve?url={}",
                urlencoding::encode(&full_url)
            );
            self.get_json_with_retry(&url, false, true).await?
        } else {
            let cid = self.ensure_client_id().await?;
            let url = format!(
                "{API_V2}/resolve?url={}&client_id={}",
                urlencoding::encode(&full_url),
                urlencoding::encode(&cid)
            );
            let send_auth = mode == AuthMode::ApiV2Token;
            self.get_json_with_retry(&url, true, send_auth).await?
        };

        let kind = json.get("kind").and_then(Value::as_str).unwrap_or("");
        match kind {
            "user" => Ok(ResolvedResource::User(parse_user_profile(&json))),
            "playlist" => parse_playlist(&json)
                .map(ResolvedResource::Playlist)
                .ok_or_else(|| anyhow!("Could not parse playlist from URL")),
            "track" => parse_track(&json)
                .map(ResolvedResource::Track)
                .ok_or_else(|| anyhow!("Could not parse track from URL")),
            _ => {
                if let Some(tr) = parse_track(&json) {
                    Ok(ResolvedResource::Track(tr))
                } else if let Some(pl) = parse_playlist(&json) {
                    Ok(ResolvedResource::Playlist(pl))
                } else if json.get("username").is_some() {
                    Ok(ResolvedResource::User(parse_user_profile(&json)))
                } else {
                    Err(anyhow!("Unsupported SoundCloud URL"))
                }
            }
        }
    }

    pub async fn fetch_user_profile(&self, user_id: u64) -> Result<UserProfile> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::OfficialOAuth21 {
            let url = format!("{API_OFFICIAL}/users/{user_id}");
            let json = self.get_json_with_retry(&url, false, true).await?;
            return Ok(parse_user_profile(&json));
        }

        let cid = self.ensure_client_id().await?;
        let url = format!(
            "{API_V2}/users/{user_id}?client_id={}",
            urlencoding::encode(&cid)
        );
        let send_auth = mode == AuthMode::ApiV2Token;
        let json = self.get_json_with_retry(&url, true, send_auth).await?;
        Ok(parse_user_profile(&json))
    }

    pub async fn fetch_user_tracks_page(
        &self,
        user_id: u64,
        next_href: Option<&str>,
        limit: usize,
    ) -> Result<PagedResult<Track>> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::OfficialOAuth21 {
            let url = match next_href {
                Some(next) => next.to_string(),
                None => format!(
                    "{API_OFFICIAL}/users/{user_id}/tracks?limit={limit}&linked_partitioning=true"
                ),
            };
            let json = self.get_json_with_retry(&url, false, true).await?;
            return Ok(PagedResult {
                items: extract_track_collection(&json),
                next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
            });
        }

        let cid = self.ensure_client_id().await?;
        let url = match next_href {
            Some(next) => ensure_query_param(next, "client_id", &cid),
            None => format!(
                "{API_V2}/users/{user_id}/tracks?limit={limit}&client_id={}",
                urlencoding::encode(&cid)
            ),
        };
        let send_auth = mode == AuthMode::ApiV2Token;
        let json = self.get_json_with_retry(&url, true, send_auth).await?;
        Ok(PagedResult {
            items: extract_track_collection(&json),
            next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
        })
    }

    pub async fn fetch_user_top_tracks_page(
        &self,
        user_id: u64,
        next_href: Option<&str>,
        limit: usize,
    ) -> Result<PagedResult<Track>> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::OfficialOAuth21 {
            let mut page = self
                .fetch_user_tracks_page(user_id, next_href, limit)
                .await?;
            page.items.sort_by(|a, b| b.playback_count.cmp(&a.playback_count));
            return Ok(page);
        }

        let cid = self.ensure_client_id().await?;
        let url = match next_href {
            Some(next) => ensure_query_param(next, "client_id", &cid),
            None => format!(
                "{API_V2}/users/{user_id}/toptracks?limit={limit}&client_id={}",
                urlencoding::encode(&cid)
            ),
        };
        let send_auth = mode == AuthMode::ApiV2Token;
        match self.get_json_with_retry(&url, true, send_auth).await {
            Ok(json) => Ok(PagedResult {
                items: extract_track_collection(&json),
                next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
            }),
            Err(_) if next_href.is_none() => {
                let mut page = self.fetch_user_tracks_page(user_id, None, limit).await?;
                page.items.sort_by(|a, b| b.playback_count.cmp(&a.playback_count));
                Ok(page)
            }
            Err(e) => Err(e),
        }
    }

    pub async fn fetch_user_playlists_page(
        &self,
        user_id: u64,
        next_href: Option<&str>,
        limit: usize,
    ) -> Result<PagedResult<Playlist>> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::OfficialOAuth21 {
            let url = match next_href {
                Some(next) => next.to_string(),
                None => format!(
                    "{API_OFFICIAL}/users/{user_id}/playlists?limit={limit}&linked_partitioning=true"
                ),
            };
            let json = self.get_json_with_retry(&url, false, true).await?;
            return Ok(PagedResult {
                items: extract_playlist_collection(&json),
                next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
            });
        }

        let cid = self.ensure_client_id().await?;
        let send_auth = mode == AuthMode::ApiV2Token;
        if let Some(next) = next_href {
            let url = ensure_query_param(next, "client_id", &cid);
            let json = self.get_json_with_retry(&url, true, send_auth).await?;
            return Ok(PagedResult {
                items: extract_playlist_collection(&json),
                next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
            });
        }

        let candidates = [
            format!(
                "{API_V2}/users/{user_id}/playlists_without_albums?limit={limit}&client_id={}",
                urlencoding::encode(&cid)
            ),
            format!(
                "{API_V2}/users/{user_id}/playlists?limit={limit}&client_id={}",
                urlencoding::encode(&cid)
            ),
        ];
        let mut last_err = None;
        for url in candidates {
            match self.get_json_with_retry(&url, true, send_auth).await {
                Ok(json) => {
                    return Ok(PagedResult {
                        items: extract_playlist_collection(&json),
                        next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
                    });
                }
                Err(e) => last_err = Some(e),
            }
        }
        Err(last_err.unwrap_or_else(|| anyhow!("Failed to load artist playlists")))
    }

    pub async fn fetch_user_albums_page(
        &self,
        user_id: u64,
        next_href: Option<&str>,
        limit: usize,
    ) -> Result<PagedResult<Playlist>> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::OfficialOAuth21 {
            let mut page = self
                .fetch_user_playlists_page(user_id, next_href, limit)
                .await?;
            page.items.retain(|p| p.is_album);
            return Ok(page);
        }

        let cid = self.ensure_client_id().await?;
        let send_auth = mode == AuthMode::ApiV2Token;
        let url = match next_href {
            Some(next) => ensure_query_param(next, "client_id", &cid),
            None => format!(
                "{API_V2}/users/{user_id}/albums?limit={limit}&client_id={}",
                urlencoding::encode(&cid)
            ),
        };
        let json = self.get_json_with_retry(&url, true, send_auth).await?;
        Ok(PagedResult {
            items: extract_playlist_collection(&json),
            next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
        })
    }

    pub async fn fetch_user_reposts_page(
        &self,
        user_id: u64,
        next_href: Option<&str>,
        limit: usize,
    ) -> Result<PagedResult<Track>> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::OfficialOAuth21 {
            return Ok(PagedResult::default());
        }

        let cid = self.ensure_client_id().await?;
        let send_auth = mode == AuthMode::ApiV2Token;
        if let Some(next) = next_href {
            let url = ensure_query_param(next, "client_id", &cid);
            let json = self.get_json_with_retry(&url, true, send_auth).await?;
            return Ok(PagedResult {
                items: extract_stream_tracks(&json),
                next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
            });
        }

        let candidates = [
            format!(
                "{API_V2}/stream/users/{user_id}/reposts?limit={limit}&client_id={}",
                urlencoding::encode(&cid)
            ),
            format!(
                "{API_V2}/users/{user_id}/track_reposts?limit={limit}&client_id={}",
                urlencoding::encode(&cid)
            ),
            format!(
                "{API_V2}/stream/users/{user_id}?limit={limit}&client_id={}",
                urlencoding::encode(&cid)
            ),
        ];
        let mut last_err = None;
        for url in candidates {
            match self.get_json_with_retry(&url, true, send_auth).await {
                Ok(json) => {
                    return Ok(PagedResult {
                        items: extract_stream_tracks(&json),
                        next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
                    });
                }
                Err(e) => last_err = Some(e),
            }
        }
        Err(last_err.unwrap_or_else(|| anyhow!("Failed to load reposts")))
    }

    pub async fn fetch_user_followings_page(
        &self,
        user_id: u64,
        next_href: Option<&str>,
        limit: usize,
    ) -> Result<PagedResult<UserSummary>> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::OfficialOAuth21 {
            let url = match next_href {
                Some(next) => next.to_string(),
                None => format!(
                    "{API_OFFICIAL}/users/{user_id}/followings?limit={limit}&linked_partitioning=true"
                ),
            };
            let json = self.get_json_with_retry(&url, false, true).await?;
            return Ok(PagedResult {
                items: extract_user_collection(&json),
                next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
            });
        }

        let cid = self.ensure_client_id().await?;
        let url = match next_href {
            Some(next) => ensure_query_param(next, "client_id", &cid),
            None => format!(
                "{API_V2}/users/{user_id}/followings?limit={limit}&client_id={}",
                urlencoding::encode(&cid)
            ),
        };
        let send_auth = mode == AuthMode::ApiV2Token;
        let json = self.get_json_with_retry(&url, true, send_auth).await?;
        Ok(PagedResult {
            items: extract_user_collection(&json),
            next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
        })
    }

    pub async fn fetch_user_followers_page(
        &self,
        user_id: u64,
        next_href: Option<&str>,
        limit: usize,
    ) -> Result<PagedResult<UserSummary>> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::OfficialOAuth21 {
            let url = match next_href {
                Some(next) => next.to_string(),
                None => format!(
                    "{API_OFFICIAL}/users/{user_id}/followers?limit={limit}&linked_partitioning=true"
                ),
            };
            let json = self.get_json_with_retry(&url, false, true).await?;
            return Ok(PagedResult {
                items: extract_user_collection(&json),
                next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
            });
        }

        let cid = self.ensure_client_id().await?;
        let url = match next_href {
            Some(next) => ensure_query_param(next, "client_id", &cid),
            None => format!(
                "{API_V2}/users/{user_id}/followers?limit={limit}&client_id={}",
                urlencoding::encode(&cid)
            ),
        };
        let send_auth = mode == AuthMode::ApiV2Token;
        let json = self.get_json_with_retry(&url, true, send_auth).await?;
        Ok(PagedResult {
            items: extract_user_collection(&json),
            next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
        })
    }

    pub async fn fetch_likes_page(
        &self,
        user_id: Option<u64>,
        next_href: Option<&str>,
        limit: usize,
    ) -> Result<PagedResult<Track>> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::None {
            if let Some(uid) = user_id {
                return self.fetch_user_likes_page(uid, next_href, limit).await;
            }
            return Err(anyhow!("Sign in to load your Likes"));
        }

        if mode == AuthMode::OfficialOAuth21 {
            let url = match next_href {
                Some(next) => next.to_string(),
                None => match user_id {
                    Some(uid) => format!(
                        "{API_OFFICIAL}/users/{uid}/likes/tracks?limit={limit}&linked_partitioning=true"
                    ),
                    None => format!(
                        "{API_OFFICIAL}/me/likes/tracks?limit={limit}&linked_partitioning=true"
                    ),
                },
            };
            let json = self.get_json_with_retry(&url, false, true).await?;
            return Ok(PagedResult {
                items: extract_track_collection(&json),
                next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
            });
        }

        let cid = self.ensure_client_id().await?;
        if let Some(next) = next_href {
            let url = ensure_query_param(next, "client_id", &cid);
            let json = self.get_json_with_retry(&url, true, true).await?;
            return Ok(PagedResult {
                items: extract_track_collection(&json),
                next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
            });
        }

        let uid = self.resolve_v2_me_id(user_id).await.ok();
        let mut candidates = Vec::new();
        if let Some(id) = uid {
            candidates.push(format!(
                "{API_V2}/users/{id}/track_likes?limit={limit}&client_id={}",
                urlencoding::encode(&cid)
            ));
            candidates.push(format!(
                "{API_V2}/users/{id}/likes?limit={limit}&client_id={}",
                urlencoding::encode(&cid)
            ));
        }
        candidates.push(format!(
            "{API_V2}/me/likes/tracks?limit={limit}&client_id={}",
            urlencoding::encode(&cid)
        ));

        let mut last_err = None;
        for url in candidates {
            match self.get_json_with_retry(&url, true, true).await {
                Ok(json) => {
                    let items = extract_track_collection(&json);
                    let next = json.get("next_href").and_then(Value::as_str).map(String::from);
                    if !items.is_empty() || next.is_none() {
                        return Ok(PagedResult { items, next_href: next });
                    }
                    return Ok(PagedResult { items, next_href: next });
                }
                Err(e) => last_err = Some(e),
            }
        }
        Err(last_err.unwrap_or_else(|| anyhow!("Failed to load liked tracks")))
    }

    pub async fn fetch_user_likes_page(
        &self,
        user_id: u64,
        next_href: Option<&str>,
        limit: usize,
    ) -> Result<PagedResult<Track>> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::OfficialOAuth21 {
            let url = match next_href {
                Some(next) => next.to_string(),
                None => format!(
                    "{API_OFFICIAL}/users/{user_id}/likes/tracks?limit={limit}&linked_partitioning=true"
                ),
            };
            let json = self.get_json_with_retry(&url, false, true).await?;
            return Ok(PagedResult {
                items: extract_track_collection(&json),
                next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
            });
        }

        let cid = self.ensure_client_id().await?;
        let send_auth = mode == AuthMode::ApiV2Token;
        if let Some(next) = next_href {
            let url = ensure_query_param(next, "client_id", &cid);
            let json = self.get_json_with_retry(&url, true, send_auth).await?;
            return Ok(PagedResult {
                items: extract_track_collection(&json),
                next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
            });
        }

        let candidates = [
            format!(
                "{API_V2}/users/{user_id}/track_likes?limit={limit}&client_id={}",
                urlencoding::encode(&cid)
            ),
            format!(
                "{API_V2}/users/{user_id}/likes?limit={limit}&client_id={}",
                urlencoding::encode(&cid)
            ),
        ];
        let mut last_err = None;
        for url in candidates {
            match self.get_json_with_retry(&url, true, send_auth).await {
                Ok(json) => {
                    return Ok(PagedResult {
                        items: extract_track_collection(&json),
                        next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
                    });
                }
                Err(e) => last_err = Some(e),
            }
        }
        Err(last_err.unwrap_or_else(|| anyhow!("Failed to load user likes")))
    }

    pub async fn fetch_liked_playlists_page(
        &self,
        user_id: Option<u64>,
        next_href: Option<&str>,
        limit: usize,
    ) -> Result<PagedResult<Playlist>> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::None {
            return Err(anyhow!("Sign in to load liked sets"));
        }
        if mode == AuthMode::OfficialOAuth21 {
            let url = match next_href {
                Some(next) => next.to_string(),
                None => format!(
                    "{API_OFFICIAL}/me/likes/playlists?limit={limit}&linked_partitioning=true"
                ),
            };
            let json = self.get_json_with_retry(&url, false, true).await?;
            return Ok(PagedResult {
                items: extract_playlist_collection(&json),
                next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
            });
        }

        let cid = self.ensure_client_id().await?;
        if let Some(next) = next_href {
            let url = ensure_query_param(next, "client_id", &cid);
            let json = self.get_json_with_retry(&url, true, true).await?;
            return Ok(PagedResult {
                items: extract_playlist_collection(&json),
                next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
            });
        }

        let uid = self.resolve_v2_me_id(user_id).await.ok();
        let mut candidates = Vec::new();
        if let Some(id) = uid {
            candidates.push(format!(
                "{API_V2}/users/{id}/playlist_likes?limit={limit}&client_id={}",
                urlencoding::encode(&cid)
            ));
            candidates.push(format!(
                "{API_V2}/users/{id}/likes?limit={limit}&client_id={}",
                urlencoding::encode(&cid)
            ));
        }
        candidates.push(format!(
            "{API_V2}/me/library/all?limit={limit}&client_id={}",
            urlencoding::encode(&cid)
        ));

        let mut last_err = None;
        for url in candidates {
            match self.get_json_with_retry(&url, true, true).await {
                Ok(json) => {
                    return Ok(PagedResult {
                        items: extract_playlist_collection(&json),
                        next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
                    });
                }
                Err(e) => last_err = Some(e),
            }
        }
        Err(last_err.unwrap_or_else(|| anyhow!("Failed to load liked sets")))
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
            for pl in extract_playlist_collection(&json) {
                if seen.insert(pl.id) {
                    items.push(pl);
                }
            }
            if next_href.is_none() {
                let liked_url = format!("{API_OFFICIAL}/me/likes/playlists?limit={limit}&linked_partitioning=true");
                if let Ok(liked_json) = self.get_json_with_retry(&liked_url, false, true).await {
                    for pl in extract_playlist_collection(&liked_json) {
                        if seen.insert(pl.id) {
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
        let items = extract_playlist_collection(&json);
        Ok(PagedResult { items, next_href: next })
    }

    pub async fn fetch_playlist_detail(&self, playlist_id: u64) -> Result<Playlist> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::OfficialOAuth21 {
            let url = format!("{API_OFFICIAL}/playlists/{playlist_id}?show_tracks=true");
            let json = self.get_json_with_retry(&url, false, true).await?;
            let pl = parse_playlist(&json).ok_or_else(|| anyhow!("Could not parse playlist"))?;
            return self.hydrate_playlist(&pl).await;
        }
        let cid = self.ensure_client_id().await?;
        let send_auth = mode == AuthMode::ApiV2Token;
        let url = format!(
            "{API_V2}/playlists/{playlist_id}?representation=full&client_id={}",
            urlencoding::encode(&cid)
        );
        let json = self.get_json_with_retry(&url, true, send_auth).await?;
        let pl = parse_playlist(&json).ok_or_else(|| anyhow!("Could not parse playlist"))?;
        self.hydrate_playlist(&pl).await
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
                tracks.extend(extract_track_collection(&json));
                next = json.get("next_href").and_then(Value::as_str).map(String::from);
            }
            let mut updated = playlist.clone();
            if !tracks.is_empty() {
                updated.duration_ms = tracks.iter().map(|t| t.duration_ms).sum();
                updated.track_count = updated.track_count.max(tracks.len());
                updated.track_ids = tracks.iter().map(|t| t.id).collect();
                updated.tracks = tracks;
            }
            updated.needs_hydration = false;
            return Ok(updated);
        }

        let cid = self.ensure_client_id().await?;
        let send_auth = mode == AuthMode::ApiV2Token;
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
            if let Ok(detail) = self.get_json_with_retry(&detail_url, true, send_auth).await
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
            if let Ok(json) = self.get_json_with_retry(&url, true, send_auth).await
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

    pub async fn create_playlist(
        &self,
        title: &str,
        is_public: bool,
        first_track_id: Option<u64>,
    ) -> Result<Playlist> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::None {
            return Err(anyhow!("Sign in to create playlists"));
        }
        let sharing = if is_public { "public" } else { "private" };
        let tracks_val = match first_track_id {
            Some(tid) if mode == AuthMode::OfficialOAuth21 => json!([{ "id": tid }]),
            Some(tid) => json!([tid]),
            None => json!([]),
        };
        let body = json!({
            "playlist": {
                "title": title.trim(),
                "sharing": sharing,
                "tracks": tracks_val,
            }
        });
        let (url, is_v2) = if mode == AuthMode::OfficialOAuth21 {
            (format!("{API_OFFICIAL}/playlists"), false)
        } else {
            let cid = self.ensure_client_id().await?;
            (
                format!("{API_V2}/playlists?client_id={}", urlencoding::encode(&cid)),
                true,
            )
        };
        let json = self
            .send_json_with_retry(Method::POST, &url, is_v2, true, Some(&body))
            .await?;
        parse_playlist(&json).ok_or_else(|| anyhow!("Playlist created, but response could not be parsed"))
    }

    pub async fn update_playlist(
        &self,
        playlist_id: u64,
        title: Option<&str>,
        description: Option<&str>,
        is_public: Option<bool>,
        track_ids: Option<&[u64]>,
    ) -> Result<Playlist> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::None {
            return Err(anyhow!("Sign in to edit playlists"));
        }
        let mut inner = serde_json::Map::new();
        if let Some(t) = title {
            inner.insert("title".to_string(), json!(t.trim()));
        }
        if let Some(d) = description {
            inner.insert("description".to_string(), json!(d));
        }
        if let Some(pub_flag) = is_public {
            inner.insert(
                "sharing".to_string(),
                json!(if pub_flag { "public" } else { "private" }),
            );
        }
        if let Some(ids) = track_ids {
            if mode == AuthMode::OfficialOAuth21 {
                let objs: Vec<Value> = ids.iter().map(|id| json!({ "id": id })).collect();
                inner.insert("tracks".to_string(), Value::Array(objs));
            } else {
                inner.insert("tracks".to_string(), json!(ids));
            }
        }
        let body = json!({ "playlist": Value::Object(inner) });
        let (url, is_v2) = if mode == AuthMode::OfficialOAuth21 {
            (format!("{API_OFFICIAL}/playlists/{playlist_id}"), false)
        } else {
            let cid = self.ensure_client_id().await?;
            (
                format!(
                    "{API_V2}/playlists/{playlist_id}?client_id={}",
                    urlencoding::encode(&cid)
                ),
                true,
            )
        };
        let json = self
            .send_json_with_retry(Method::PUT, &url, is_v2, true, Some(&body))
            .await?;
        parse_playlist(&json).ok_or_else(|| anyhow!("Failed to parse updated playlist"))
    }

    pub async fn delete_playlist(&self, playlist_id: u64) -> Result<()> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::None {
            return Err(anyhow!("Sign in to delete playlists"));
        }
        let (url, is_v2) = if mode == AuthMode::OfficialOAuth21 {
            (format!("{API_OFFICIAL}/playlists/{playlist_id}"), false)
        } else {
            let cid = self.ensure_client_id().await?;
            (
                format!(
                    "{API_V2}/playlists/{playlist_id}?client_id={}",
                    urlencoding::encode(&cid)
                ),
                true,
            )
        };
        self.request_with_retry(Method::DELETE, &url, is_v2, true, None)
            .await?;
        Ok(())
    }

    pub async fn fetch_track_detail(&self, track_id: u64) -> Result<Track> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::OfficialOAuth21 {
            let url = format!("{API_OFFICIAL}/tracks/{track_id}");
            let json = self.get_json_with_retry(&url, false, true).await?;
            return parse_track(&json).ok_or_else(|| anyhow!("Could not parse track"));
        }
        let cid = self.ensure_client_id().await?;
        let send_auth = mode == AuthMode::ApiV2Token;
        let url = format!(
            "{API_V2}/tracks/{track_id}?client_id={}",
            urlencoding::encode(&cid)
        );
        let json = self.get_json_with_retry(&url, true, send_auth).await?;
        parse_track(&json).ok_or_else(|| anyhow!("Could not parse track"))
    }

    pub async fn fetch_track_comments_page(
        &self,
        track_id: u64,
        next_href: Option<&str>,
        limit: usize,
    ) -> Result<PagedResult<Comment>> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::OfficialOAuth21 {
            let url = match next_href {
                Some(next) => next.to_string(),
                None => format!(
                    "{API_OFFICIAL}/tracks/{track_id}/comments?limit={limit}&linked_partitioning=true"
                ),
            };
            let json = self.get_json_with_retry(&url, false, true).await?;
            return Ok(PagedResult {
                items: extract_comment_collection(&json, track_id),
                next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
            });
        }

        let cid = self.ensure_client_id().await?;
        let send_auth = mode == AuthMode::ApiV2Token;
        let url = match next_href {
            Some(next) => ensure_query_param(next, "client_id", &cid),
            None => format!(
                "{API_V2}/tracks/{track_id}/comments?threaded=0&filter_replies=0&limit={limit}&client_id={}",
                urlencoding::encode(&cid)
            ),
        };
        let json = self.get_json_with_retry(&url, true, send_auth).await?;
        Ok(PagedResult {
            items: extract_comment_collection(&json, track_id),
            next_href: json.get("next_href").and_then(Value::as_str).map(String::from),
        })
    }

    pub async fn post_track_comment(
        &self,
        track_id: u64,
        body_text: &str,
        timestamp_ms: u64,
    ) -> Result<Comment> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::None {
            return Err(anyhow!("Sign in to post comments"));
        }
        let body = json!({
            "comment": {
                "body": body_text.trim(),
                "timestamp": timestamp_ms,
            }
        });
        let (url, is_v2) = if mode == AuthMode::OfficialOAuth21 {
            (format!("{API_OFFICIAL}/tracks/{track_id}/comments"), false)
        } else {
            let cid = self.ensure_client_id().await?;
            (
                format!(
                    "{API_V2}/tracks/{track_id}/comments?client_id={}",
                    urlencoding::encode(&cid)
                ),
                true,
            )
        };
        let json = self
            .send_json_with_retry(Method::POST, &url, is_v2, true, Some(&body))
            .await?;
        parse_comment(&json, track_id).ok_or_else(|| anyhow!("Comment posted, could not parse response"))
    }

    pub async fn delete_comment(&self, comment_id: u64) -> Result<()> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::None {
            return Err(anyhow!("Sign in to delete comments"));
        }
        let (url, is_v2) = if mode == AuthMode::OfficialOAuth21 {
            (format!("{API_OFFICIAL}/comments/{comment_id}"), false)
        } else {
            let cid = self.ensure_client_id().await?;
            (
                format!(
                    "{API_V2}/comments/{comment_id}?client_id={}",
                    urlencoding::encode(&cid)
                ),
                true,
            )
        };
        self.request_with_retry(Method::DELETE, &url, is_v2, true, None)
            .await?;
        Ok(())
    }

    pub async fn fetch_related_tracks(&self, track_id: u64, limit: usize) -> Result<Vec<Track>> {
        let mode = self.auth_mode().await;
        if mode == AuthMode::OfficialOAuth21 {
            let url = format!(
                "{API_OFFICIAL}/tracks/{track_id}/related?limit={limit}&linked_partitioning=true"
            );
            let json = self.get_json_with_retry(&url, false, true).await?;
            return Ok(extract_track_collection(&json));
        }

        let cid = self.ensure_client_id().await?;
        let send_auth = mode == AuthMode::ApiV2Token;
        let url = format!(
            "{API_V2}/tracks/{track_id}/related?limit={limit}&client_id={}",
            urlencoding::encode(&cid)
        );
        let json = self.get_json_with_retry(&url, true, send_auth).await?;
        Ok(extract_track_collection(&json))
    }

    pub async fn set_track_liked(
        &self,
        user_id: Option<u64>,
        track_id: u64,
        liked: bool,
    ) -> Result<()> {
        let mode = self.auth_mode().await;
        match mode {
            AuthMode::OfficialOAuth21 => {
                let method = if liked { Method::POST } else { Method::DELETE };
                let url = format!("{API_OFFICIAL}/likes/tracks/{track_id}");
                self.request_with_retry(method, &url, false, true, None)
                    .await?;
                Ok(())
            }
            AuthMode::ApiV2Token => {
                let uid = self.resolve_v2_me_id(user_id).await?;
                let cid = self.ensure_client_id().await?;
                let method = if liked { Method::PUT } else { Method::DELETE };
                let url = format!(
                    "{API_V2}/users/{uid}/track_likes/{track_id}?client_id={}",
                    urlencoding::encode(&cid)
                );
                self.request_with_retry(method, &url, true, true, None)
                    .await?;
                Ok(())
            }
            AuthMode::None => Ok(()),
        }
    }

    pub async fn set_playlist_liked(
        &self,
        user_id: Option<u64>,
        playlist_id: u64,
        liked: bool,
    ) -> Result<()> {
        let mode = self.auth_mode().await;
        match mode {
            AuthMode::OfficialOAuth21 => {
                let method = if liked { Method::POST } else { Method::DELETE };
                let url = format!("{API_OFFICIAL}/likes/playlists/{playlist_id}");
                self.request_with_retry(method, &url, false, true, None)
                    .await?;
                Ok(())
            }
            AuthMode::ApiV2Token => {
                let uid = self.resolve_v2_me_id(user_id).await?;
                let cid = self.ensure_client_id().await?;
                let method = if liked { Method::PUT } else { Method::DELETE };
                let url = format!(
                    "{API_V2}/users/{uid}/playlist_likes/{playlist_id}?client_id={}",
                    urlencoding::encode(&cid)
                );
                self.request_with_retry(method, &url, true, true, None)
                    .await?;
                Ok(())
            }
            AuthMode::None => Ok(()),
        }
    }

    pub async fn set_user_followed(&self, target_user_id: u64, followed: bool) -> Result<()> {
        let mode = self.auth_mode().await;
        match mode {
            AuthMode::OfficialOAuth21 => {
                let method = if followed { Method::PUT } else { Method::DELETE };
                let url = format!("{API_OFFICIAL}/me/followings/{target_user_id}");
                self.request_with_retry(method, &url, false, true, None)
                    .await?;
                Ok(())
            }
            AuthMode::ApiV2Token => {
                let cid = self.ensure_client_id().await?;
                let method = if followed { Method::PUT } else { Method::DELETE };
                let url = format!(
                    "{API_V2}/me/followings/{target_user_id}?client_id={}",
                    urlencoding::encode(&cid)
                );
                self.request_with_retry(method, &url, true, true, None)
                    .await?;
                Ok(())
            }
            AuthMode::None => Err(anyhow!("Sign in to follow artists")),
        }
    }

    pub async fn set_track_reposted(
        &self,
        user_id: Option<u64>,
        track_id: u64,
        reposted: bool,
    ) -> Result<()> {
        let mode = self.auth_mode().await;
        match mode {
            AuthMode::OfficialOAuth21 => {
                let method = if reposted { Method::POST } else { Method::DELETE };
                let url = format!("{API_OFFICIAL}/reposts/tracks/{track_id}");
                self.request_with_retry(method, &url, false, true, None)
                    .await?;
                Ok(())
            }
            AuthMode::ApiV2Token => {
                let cid = self.ensure_client_id().await?;
                let method = if reposted { Method::PUT } else { Method::DELETE };
                let primary = format!(
                    "{API_V2}/me/track_reposts/{track_id}?client_id={}",
                    urlencoding::encode(&cid)
                );
                if self
                    .request_with_retry(method.clone(), &primary, true, true, None)
                    .await
                    .is_ok()
                {
                    return Ok(());
                }
                let uid = self.resolve_v2_me_id(user_id).await?;
                let fallback = format!(
                    "{API_V2}/users/{uid}/track_reposts/{track_id}?client_id={}",
                    urlencoding::encode(&cid)
                );
                self.request_with_retry(method, &fallback, true, true, None)
                    .await?;
                Ok(())
            }
            AuthMode::None => Err(anyhow!("Sign in to repost tracks")),
        }
    }

    pub async fn set_playlist_reposted(
        &self,
        user_id: Option<u64>,
        playlist_id: u64,
        reposted: bool,
    ) -> Result<()> {
        let mode = self.auth_mode().await;
        match mode {
            AuthMode::OfficialOAuth21 => {
                let method = if reposted { Method::POST } else { Method::DELETE };
                let url = format!("{API_OFFICIAL}/reposts/playlists/{playlist_id}");
                self.request_with_retry(method, &url, false, true, None)
                    .await?;
                Ok(())
            }
            AuthMode::ApiV2Token => {
                let cid = self.ensure_client_id().await?;
                let method = if reposted { Method::PUT } else { Method::DELETE };
                let primary = format!(
                    "{API_V2}/me/playlist_reposts/{playlist_id}?client_id={}",
                    urlencoding::encode(&cid)
                );
                if self
                    .request_with_retry(method.clone(), &primary, true, true, None)
                    .await
                    .is_ok()
                {
                    return Ok(());
                }
                let uid = self.resolve_v2_me_id(user_id).await?;
                let fallback = format!(
                    "{API_V2}/users/{uid}/playlist_reposts/{playlist_id}?client_id={}",
                    urlencoding::encode(&cid)
                );
                self.request_with_retry(method, &fallback, true, true, None)
                    .await?;
                Ok(())
            }
            AuthMode::None => Err(anyhow!("Sign in to repost playlists")),
        }
    }

    pub async fn resolve_stream_url(&self, track: &Track) -> Result<String> {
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
        let chosen = pick_best_transcoding(&track.transcodings).ok_or_else(|| {
            if track.is_drm_only() {
                anyhow!("This track is DRM-protected and cannot be played directly")
            } else {
                anyhow!("No playable stream transcoding found for this track")
            }
        })?;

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

    pub async fn resolve_playable_stream(
        &self,
        track: &Track,
        allow_non_drm_fallback: bool,
    ) -> Result<StreamResolution> {
        if allow_non_drm_fallback
            && track.is_drm_restricted()
            && let Ok(Some((alt_track, alt_url))) = self.find_non_drm_alternative(track).await
        {
            return Ok(StreamResolution::Alternative {
                url: alt_url,
                track: alt_track,
            });
        }

        match self.resolve_stream_url(track).await {
            Ok(url) => Ok(StreamResolution::Direct { url }),
            Err(err) => {
                if allow_non_drm_fallback
                    && track.is_drm_only()
                {
                    Err(anyhow!(
                        "This track is DRM-protected and no non-DRM version was found"
                    ))
                } else {
                    Err(err)
                }
            }
        }
    }

    async fn find_non_drm_alternative(&self, track: &Track) -> Result<Option<(Track, String)>> {
        let queries = build_alt_search_queries(track);
        if queries.is_empty() {
            return Ok(None);
        }

        let mut seen = HashSet::new();
        let mut candidates: Vec<(i32, Track)> = Vec::new();
        for query in queries {
            let Ok(page) = self.search_tracks_page(&query, None, 20).await else {
                continue;
            };
            for candidate in page.items {
                if !seen.insert(candidate.id) {
                    continue;
                }
                if let Some(score) = score_non_drm_candidate(track, &candidate) {
                    candidates.push((score, candidate));
                }
            }
            if candidates.iter().any(|(score, _)| *score >= 160) {
                break;
            }
        }

        candidates.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.playback_count.cmp(&a.1.playback_count))
        });

        for (_, candidate) in candidates.into_iter().take(5) {
            if let Ok(url) = self.resolve_stream_url(&candidate).await {
                return Ok(Some((candidate, url)));
            }
        }

        Ok(None)
    }
}

fn strip_title_noise(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut bracket_depth = 0usize;
    let mut paren_buf = String::new();
    let mut opener = '\0';

    for ch in title.chars() {
        if bracket_depth == 0 && (ch == '(' || ch == '[') {
            bracket_depth = 1;
            opener = ch;
            paren_buf.clear();
            continue;
        }
        if bracket_depth > 0 {
            if ch == opener {
                bracket_depth += 1;
                paren_buf.push(ch);
            } else if (opener == '(' && ch == ')') || (opener == '[' && ch == ']') {
                bracket_depth -= 1;
                if bracket_depth == 0 {
                    let inner = paren_buf.to_ascii_lowercase();
                    let is_noise = [
                        "official",
                        "audio",
                        "video",
                        "lyric",
                        "visualizer",
                        "hq",
                        "hd",
                        "4k",
                        "mv",
                        "clean",
                        "explicit",
                        "free download",
                        "download",
                        "out now",
                    ]
                    .iter()
                    .any(|kw| inner.contains(kw));
                    if !is_noise {
                        out.push(' ');
                        out.push(opener);
                        out.push_str(&paren_buf);
                        out.push(ch);
                        out.push(' ');
                    }
                    paren_buf.clear();
                } else {
                    paren_buf.push(ch);
                }
            } else {
                paren_buf.push(ch);
            }
            continue;
        }
        out.push(ch);
    }

    if bracket_depth > 0 {
        out.push(opener);
        out.push_str(&paren_buf);
    }

    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn normalize_match_text(input: &str) -> String {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for ch in input.chars().flat_map(char::to_lowercase) {
        if ch.is_alphanumeric() {
            current.push(ch);
        } else if !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens.retain(|t| !matches!(t.as_str(), "feat" | "ft" | "official" | "audio" | "video" | "lyrics" | "lyric" | "visualizer" | "hq" | "hd" | "the"));
    tokens.join(" ")
}

fn token_set(normalized: &str) -> HashSet<&str> {
    normalized.split_whitespace().collect()
}

fn build_alt_search_queries(track: &Track) -> Vec<String> {
    let cleaned_title = strip_title_noise(&track.title);
    let title = if cleaned_title.is_empty() {
        track.title.trim().to_string()
    } else {
        cleaned_title
    };
    let artist = track.user.username.trim();
    if title.is_empty() {
        return Vec::new();
    }

    let norm_title = normalize_match_text(&title);
    let norm_artist = normalize_match_text(artist);
    let title_has_artist = !norm_artist.is_empty() && norm_title.contains(&norm_artist);

    let mut queries = Vec::new();
    if !artist.is_empty() && !title_has_artist {
        queries.push(format!("{artist} {title}"));
    }
    queries.push(title);
    queries.dedup();
    queries
}

fn is_candidate_non_drm_playable(candidate: &Track) -> bool {
    if !candidate.streamable || candidate.is_preview_only {
        return false;
    }
    if candidate.transcodings.is_empty() {
        return candidate.official_stream_url.is_some();
    }
    candidate.has_full_non_drm_transcoding()
}

fn score_non_drm_candidate(target: &Track, candidate: &Track) -> Option<i32> {
    if candidate.id == target.id || !is_candidate_non_drm_playable(candidate) {
        return None;
    }

    let target_title = normalize_match_text(&strip_title_noise(&target.title));
    let cand_title = normalize_match_text(&strip_title_noise(&candidate.title));
    if target_title.is_empty() || cand_title.is_empty() {
        return None;
    }

    let target_tokens = token_set(&target_title);
    let cand_tokens = token_set(&cand_title);
    if target_tokens.is_empty() || cand_tokens.is_empty() {
        return None;
    }

    let target_artist = normalize_match_text(&target.user.username);
    let cand_artist = normalize_match_text(&candidate.user.username);
    let artist_matches_user = !target_artist.is_empty()
        && !cand_artist.is_empty()
        && (cand_artist == target_artist
            || cand_artist.contains(&target_artist)
            || target_artist.contains(&cand_artist));
    let artist_in_cand_title = !target_artist.is_empty() && cand_title.contains(&target_artist);
    let artist_matched = artist_matches_user || artist_in_cand_title;

    let overlap = target_tokens.intersection(&cand_tokens).count();
    let target_coverage = overlap as f32 / target_tokens.len() as f32;
    if target_coverage < 0.5 {
        return None;
    }

    if target.duration_ms > 0 && candidate.duration_ms > 0 {
        let diff_ms = target.duration_ms.abs_diff(candidate.duration_ms);
        let max_allowed_diff = (target.duration_ms / 3).max(45_000);
        if diff_ms > max_allowed_diff {
            return None;
        }
    }

    let mut score = (target_coverage * 80.0) as i32;
    let union = target_tokens.union(&cand_tokens).count().max(1);
    let jaccard = overlap as f32 / union as f32;
    score += (jaccard * 40.0) as i32;

    if cand_title == target_title {
        score += 50;
    } else if cand_title.contains(&target_title) {
        score += 25;
    }

    if artist_matches_user {
        score += 45;
    } else if artist_in_cand_title {
        score += 35;
    }

    let modifier_penalties = [
        "slowed",
        "reverb",
        "sped",
        "speed up",
        "nightcore",
        "8d",
        "remix",
        "cover",
        "karaoke",
        "instrumental",
        "live",
        "mashup",
        "acapella",
        "acoustic",
        "pitch",
    ];
    let target_raw_title = target.title.to_lowercase();
    let cand_raw_title = candidate.title.to_lowercase();
    for kw in modifier_penalties {
        if cand_raw_title.contains(kw) && !target_raw_title.contains(kw) {
            score -= 55;
        }
    }

    if target.duration_ms > 0 && candidate.duration_ms > 0 {
        let diff_ms = target.duration_ms.abs_diff(candidate.duration_ms);
        if diff_ms <= 5_000 {
            score += 40;
        } else if diff_ms <= 15_000 {
            score += 20;
        } else if diff_ms <= 25_000 {
            score += 5;
        } else {
            score -= 20;
        }
    }

    if !artist_matched && score < 120 {
        return None;
    }

    if score >= 90 {
        Some(score)
    } else {
        None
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

    transcodings
        .iter()
        .filter(|t| !t.is_drm_protected())
        .max_by_key(|t| score(t))
}

fn extract_track_collection(json: &Value) -> Vec<Track> {
    let arr = json
        .get("collection")
        .and_then(Value::as_array)
        .or_else(|| json.as_array());
    let Some(items) = arr else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let candidate = item
            .get("track")
            .or_else(|| item.get("origin"))
            .unwrap_or(item);
        if let Some(track) = parse_track(candidate)
            && seen.insert(track.id)
        {
            out.push(track);
        }
    }
    out
}

fn extract_stream_tracks(json: &Value) -> Vec<Track> {
    let arr = json
        .get("collection")
        .and_then(Value::as_array)
        .or_else(|| json.as_array());
    let Some(items) = arr else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let is_repost = item
            .get("type")
            .and_then(Value::as_str)
            .map(|t| t.contains("repost"))
            .unwrap_or(false);
        let reposter = if is_repost {
            item.get("user")
                .and_then(|u| u.get("username"))
                .and_then(Value::as_str)
                .map(String::from)
        } else {
            None
        };
        let candidate = item
            .get("track")
            .or_else(|| item.get("origin"))
            .unwrap_or(item);
        if let Some(mut track) = parse_track(candidate)
            && seen.insert(track.id)
        {
            if reposter.is_some() {
                track.reposted_by = reposter;
            }
            out.push(track);
        }
    }
    out
}

fn extract_playlist_collection(json: &Value) -> Vec<Playlist> {
    let arr = json
        .get("collection")
        .and_then(Value::as_array)
        .or_else(|| json.as_array());
    let Some(items) = arr else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let target = if let Some(pl) = item.get("playlist") {
            pl
        } else if let Some(spl) = item.get("system_playlist") {
            spl
        } else if item.get("kind").and_then(Value::as_str) == Some("playlist")
            || item.get("tracks").is_some()
            || item.get("track_count").is_some()
        {
            item
        } else {
            continue;
        };
        if let Some(pl) = parse_playlist(target)
            && seen.insert(pl.id)
        {
            out.push(pl);
        }
    }
    out
}

fn extract_user_collection(json: &Value) -> Vec<UserSummary> {
    let arr = json
        .get("collection")
        .and_then(Value::as_array)
        .or_else(|| json.as_array());
    let Some(items) = arr else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let target = item.get("user").unwrap_or(item);
        let user = parse_user(target);
        if user.id != 0 && seen.insert(user.id) {
            out.push(user);
        }
    }
    out
}

fn extract_comment_collection(json: &Value, fallback_track_id: u64) -> Vec<Comment> {
    let arr = json
        .get("collection")
        .and_then(Value::as_array)
        .or_else(|| json.as_array());
    let Some(items) = arr else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| parse_comment(item, fallback_track_id))
        .collect()
}

fn parse_user(v: &Value) -> UserSummary {
    UserSummary {
        id: v.get("id").and_then(Value::as_u64).unwrap_or(0),
        username: v
            .get("username")
            .and_then(Value::as_str)
            .unwrap_or("Unknown Artist")
            .to_string(),
        full_name: v
            .get("full_name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from),
        avatar_url: v.get("avatar_url").and_then(Value::as_str).map(String::from),
        permalink_url: v.get("permalink_url").and_then(Value::as_str).map(String::from),
        verified: v.get("verified").and_then(Value::as_bool).unwrap_or(false),
        followers_count: v.get("followers_count").and_then(Value::as_u64).unwrap_or(0),
        track_count: v.get("track_count").and_then(Value::as_u64).unwrap_or(0),
        city: v
            .get("city")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(String::from),
        country_code: v
            .get("country_code")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(String::from),
    }
}

fn parse_user_profile(v: &Value) -> UserProfile {
    let banner_url = v
        .get("visuals")
        .and_then(|vis| vis.get("visuals"))
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|item| item.get("visual_url"))
        .and_then(Value::as_str)
        .map(String::from);

    UserProfile {
        id: v.get("id").and_then(Value::as_u64).unwrap_or(0),
        username: v
            .get("username")
            .and_then(Value::as_str)
            .unwrap_or("Unknown Artist")
            .to_string(),
        full_name: v
            .get("full_name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from),
        avatar_url: v.get("avatar_url").and_then(Value::as_str).map(String::from),
        banner_url,
        permalink_url: v.get("permalink_url").and_then(Value::as_str).map(String::from),
        verified: v.get("verified").and_then(Value::as_bool).unwrap_or(false),
        description: v
            .get("description")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(String::from),
        city: v
            .get("city")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(String::from),
        country_code: v
            .get("country_code")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(String::from),
        followers_count: v.get("followers_count").and_then(Value::as_u64).unwrap_or(0),
        followings_count: v.get("followings_count").and_then(Value::as_u64).unwrap_or(0),
        track_count: v.get("track_count").and_then(Value::as_u64).unwrap_or(0),
        playlist_count: v.get("playlist_count").and_then(Value::as_u64).unwrap_or(0),
        likes_count: v
            .get("likes_count")
            .or_else(|| v.get("public_favorites_count"))
            .and_then(Value::as_u64)
            .unwrap_or(0),
        reposts_count: v.get("reposts_count").and_then(Value::as_u64).unwrap_or(0),
    }
}

fn parse_track(v: &Value) -> Option<Track> {
    let id = v.get("id").and_then(Value::as_u64)?;
    let title = v.get("title").and_then(Value::as_str)?.to_string();
    let user = v.get("user").map(parse_user).unwrap_or(UserSummary {
        id: 0,
        username: "Unknown Artist".to_string(),
        full_name: None,
        avatar_url: None,
        permalink_url: None,
        verified: false,
        followers_count: 0,
        track_count: 0,
        city: None,
        country_code: None,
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
        comment_count: v.get("comment_count").and_then(Value::as_u64).unwrap_or(0),
        reposts_count: v.get("reposts_count").and_then(Value::as_u64).unwrap_or(0),
        description: v
            .get("description")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(String::from),
        tag_list: v
            .get("tag_list")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(String::from),
        created_at: v
            .get("display_date")
            .or_else(|| v.get("release_date"))
            .or_else(|| v.get("created_at"))
            .and_then(Value::as_str)
            .map(String::from),
        license: v
            .get("license")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(String::from),
        reposted_by: None,
        transcodings,
        track_authorization: v
            .get("track_authorization")
            .and_then(Value::as_str)
            .map(String::from),
        official_stream_url: v.get("stream_url").and_then(Value::as_str).map(String::from),
        streamable: v.get("streamable").and_then(Value::as_bool).unwrap_or(true),
        is_preview_only: all_snipped,
    })
}

fn parse_playlist(v: &Value) -> Option<Playlist> {
    let id = v.get("id").and_then(Value::as_u64)?;
    let title = v.get("title").and_then(Value::as_str)?.to_string();
    let user = v.get("user").map(parse_user).unwrap_or(UserSummary {
        id: 0,
        username: "SoundCloud".to_string(),
        full_name: None,
        avatar_url: None,
        permalink_url: None,
        verified: false,
        followers_count: 0,
        track_count: 0,
        city: None,
        country_code: None,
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
    let is_album = v.get("is_album").and_then(Value::as_bool).unwrap_or(false)
        || v.get("set_type").and_then(Value::as_str) == Some("album");
    let is_public = v
        .get("sharing")
        .and_then(Value::as_str)
        .map(|s| s != "private")
        .unwrap_or(true);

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
        description: v
            .get("description")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(String::from),
        is_album,
        is_public,
        likes_count: v.get("likes_count").and_then(Value::as_u64).unwrap_or(0),
        reposts_count: v.get("reposts_count").and_then(Value::as_u64).unwrap_or(0),
        permalink_url: v.get("permalink_url").and_then(Value::as_str).map(String::from),
        created_at: v
            .get("display_date")
            .or_else(|| v.get("created_at"))
            .and_then(Value::as_str)
            .map(String::from),
        genre: v
            .get("genre")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(String::from),
        reposted_by: None,
    })
}

fn parse_comment(v: &Value, fallback_track_id: u64) -> Option<Comment> {
    let id = v.get("id").and_then(Value::as_u64)?;
    let body = v.get("body").and_then(Value::as_str)?.trim().to_string();
    if body.is_empty() {
        return None;
    }
    let user = v.get("user").map(parse_user).unwrap_or(UserSummary {
        id: v.get("user_id").and_then(Value::as_u64).unwrap_or(0),
        username: "SoundCloud User".to_string(),
        full_name: None,
        avatar_url: None,
        permalink_url: None,
        verified: false,
        followers_count: 0,
        track_count: 0,
        city: None,
        country_code: None,
    });
    Some(Comment {
        id,
        body,
        timestamp_ms: v.get("timestamp").and_then(Value::as_u64).unwrap_or(0),
        created_at: v.get("created_at").and_then(Value::as_str).map(String::from),
        user,
        track_id: v.get("track_id").and_then(Value::as_u64).unwrap_or(fallback_track_id),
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

fn extract_error_detail(has_dd_block_header: bool, body: &str) -> Option<String> {
    let trimmed = body.trim();
    let lower = trimmed.to_ascii_lowercase();
    if has_dd_block_header || lower.contains("captcha-delivery.com") {
        return Some("blocked by DataDome anti-bot check".to_string());
    }
    if lower.contains("cloudfront") && lower.contains("request could not be satisfied")
        || lower.contains("request blocked")
    {
        return Some("blocked by CloudFront WAF".to_string());
    }
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        let msg = val
            .get("error_message")
            .and_then(Value::as_str)
            .or_else(|| val.get("error").and_then(Value::as_str))
            .or_else(|| val.get("message").and_then(Value::as_str))
            .or_else(|| {
                val.get("errors")
                    .and_then(Value::as_array)
                    .and_then(|arr| arr.first())
                    .and_then(|e| {
                        e.get("error_message")
                            .and_then(Value::as_str)
                            .or_else(|| e.get("message").and_then(Value::as_str))
                    })
            });
        if let Some(m) = msg.map(str::trim).filter(|s| !s.is_empty()) {
            return Some(truncate_error_text(m, 140));
        }
    }
    if lower.starts_with("<!doctype") || lower.starts_with("<html") {
        return None;
    }
    Some(truncate_error_text(trimmed, 140))
}

fn truncate_error_text(text: &str, max_chars: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let shortened: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{shortened}...")
    } else {
        shortened
    }
}

async fn format_api_error(resp: reqwest::Response) -> anyhow::Error {
    let status = resp.status();
    let has_dd_block = resp.headers().contains_key("x-dd-b");
    let body = resp.text().await.unwrap_or_default();
    match extract_error_detail(has_dd_block, &body) {
        Some(detail) => anyhow!("SoundCloud API HTTP {status}: {detail}"),
        None => anyhow!("SoundCloud API HTTP {status}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_playlist_detects_stub_tracks_and_album() {
        let raw = json!({
            "id": 42,
            "title": "My Album",
            "is_album": true,
            "sharing": "private",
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
        assert!(pl.is_album);
        assert!(!pl.is_public);
    }

    #[test]
    fn parse_user_profile_extracts_banner_and_stats() {
        let raw = json!({
            "id": 101,
            "username": "kairo",
            "verified": true,
            "followers_count": 4200,
            "followings_count": 88,
            "track_count": 19,
            "playlist_count": 4,
            "likes_count": 350,
            "city": "Berlin",
            "country_code": "DE",
            "visuals": {
                "visuals": [{ "visual_url": "https://i1.sndcdn.com/visuals-test.jpg" }]
            }
        });
        let profile = parse_user_profile(&raw);
        assert_eq!(profile.id, 101);
        assert!(profile.verified);
        assert_eq!(profile.followers_count, 4200);
        assert_eq!(profile.banner_url.as_deref(), Some("https://i1.sndcdn.com/visuals-test.jpg"));
        assert_eq!(profile.location().as_deref(), Some("Berlin, DE"));
    }

    #[test]
    fn extract_likes_handles_nested_and_flat_tracks() {
        let raw = json!({
            "collection": [
                { "track": { "id": 10, "title": "First", "likes_count": 55 } },
                { "id": 20, "title": "Second", "favoritings_count": 12 }
            ]
        });
        let tracks = extract_track_collection(&raw);
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].likes_count, 55);
        assert_eq!(tracks[1].likes_count, 12);
    }

    #[test]
    fn soundcloud_url_detection() {
        assert!(looks_like_soundcloud_url("https://soundcloud.com/artist/track"));
        assert!(looks_like_soundcloud_url("on.soundcloud.com/abc") == false);
        assert!(looks_like_soundcloud_url("https://on.soundcloud.com/abc"));
        assert!(!looks_like_soundcloud_url("ambient electronic"));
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

    #[test]
    fn extract_error_detail_identifies_common_403_causes() {
        assert_eq!(
            extract_error_detail(true, ""),
            Some("blocked by DataDome anti-bot check".to_string())
        );
        assert_eq!(
            extract_error_detail(
                false,
                r#"{"url":"https://geo.captcha-delivery.com/captcha/"}"#
            ),
            Some("blocked by DataDome anti-bot check".to_string())
        );
        assert_eq!(
            extract_error_detail(
                false,
                "<html><title>ERROR: The request could not be satisfied</title>Generated by cloudfront</html>"
            ),
            Some("blocked by CloudFront WAF".to_string())
        );
        assert_eq!(
            extract_error_detail(
                false,
                r#"{"errors":[{"error_message":"403 - Forbidden"}]}"#
            ),
            Some("403 - Forbidden".to_string())
        );
        assert_eq!(
            extract_error_detail(false, r#"{"message":"insufficient scope"}"#),
            Some("insufficient scope".to_string())
        );
        assert_eq!(extract_error_detail(false, "   "), None);
    }

    fn make_test_transcoding(protocol: &str, mime_type: &str, snipped: bool) -> Transcoding {
        Transcoding {
            url: format!("https://api-v2.soundcloud.com/media/{protocol}"),
            preset: None,
            protocol: protocol.to_string(),
            mime_type: mime_type.to_string(),
            quality: Some("sq".to_string()),
            snipped,
        }
    }

    fn make_test_track(id: u64, title: &str, artist: &str, duration_ms: u64, transcodings: Vec<Transcoding>) -> Track {
        let is_preview_only = !transcodings.is_empty() && transcodings.iter().all(|t| t.snipped);
        Track {
            id,
            title: title.to_string(),
            user: UserSummary {
                id: id + 1000,
                username: artist.to_string(),
                full_name: None,
                avatar_url: None,
                permalink_url: None,
                verified: false,
                followers_count: 0,
                track_count: 0,
                city: None,
                country_code: None,
            },
            duration_ms,
            artwork_url: None,
            waveform_url: None,
            permalink_url: None,
            genre: None,
            playback_count: 1000,
            likes_count: 10,
            comment_count: 0,
            reposts_count: 0,
            description: None,
            tag_list: None,
            created_at: None,
            license: None,
            reposted_by: None,
            transcodings,
            track_authorization: None,
            official_stream_url: None,
            streamable: true,
            is_preview_only,
        }
    }

    #[test]
    fn pick_best_transcoding_skips_drm_protocols() {
        let drm_ctr = make_test_transcoding("ctr-encrypted-hls", "audio/mp4", false);
        let drm_cbc = make_test_transcoding("cbc-encrypted-hls", "audio/mpeg", false);
        let plain_hls = make_test_transcoding("hls", "audio/mpeg", true);

        let only_drm = vec![drm_ctr.clone(), drm_cbc.clone()];
        assert!(pick_best_transcoding(&only_drm).is_none());

        let mixed = vec![drm_ctr, drm_cbc, plain_hls];
        let picked = pick_best_transcoding(&mixed).expect("should fall back to non-DRM stream");
        assert_eq!(picked.protocol, "hls");
    }

    #[test]
    fn drm_track_predicates_detect_only_and_preview_restricted_tracks() {
        let drm_only = make_test_track(
            1,
            "Song",
            "Artist",
            180_000,
            vec![make_test_transcoding("ctr-encrypted-hls", "audio/mp4", false)],
        );
        assert!(drm_only.is_drm_only());
        assert!(drm_only.is_drm_restricted());

        let drm_with_preview = make_test_track(
            2,
            "Song",
            "Artist",
            180_000,
            vec![
                make_test_transcoding("ctr-encrypted-hls", "audio/mp4", false),
                make_test_transcoding("hls", "audio/mpeg", true),
            ],
        );
        assert!(!drm_with_preview.is_drm_only());
        assert!(drm_with_preview.is_drm_restricted());

        let plain = make_test_track(
            3,
            "Song",
            "Artist",
            180_000,
            vec![make_test_transcoding("hls", "audio/mp4", false)],
        );
        assert!(!plain.is_drm_only());
        assert!(!plain.is_drm_restricted());
    }

    #[test]
    fn score_non_drm_candidate_prefers_matching_non_drm_reupload() {
        let target = make_test_track(
            10,
            "Midnight Drive (Official Audio)",
            "Synthwave",
            200_000,
            vec![make_test_transcoding("ctr-encrypted-hls", "audio/mp4", false)],
        );
        let good_reupload = make_test_track(
            11,
            "Synthwave - Midnight Drive",
            "RandomUploader",
            201_000,
            vec![make_test_transcoding("hls", "audio/mp4", false)],
        );
        let slowed = make_test_track(
            12,
            "Midnight Drive (Slowed + Reverb)",
            "Synthwave",
            240_000,
            vec![make_test_transcoding("hls", "audio/mp4", false)],
        );
        let drm_cand = make_test_track(
            13,
            "Midnight Drive",
            "Synthwave",
            200_000,
            vec![make_test_transcoding("cbc-encrypted-hls", "audio/mpeg", false)],
        );
        let preview_cand = make_test_track(
            14,
            "Midnight Drive",
            "Synthwave",
            200_000,
            vec![make_test_transcoding("hls", "audio/mpeg", true)],
        );
        let wrong_song = make_test_track(
            15,
            "Morning Coffee Jazz",
            "Cafe",
            200_000,
            vec![make_test_transcoding("hls", "audio/mp4", false)],
        );

        let good_score = score_non_drm_candidate(&target, &good_reupload)
            .expect("matching non-DRM reupload should be accepted");
        if let Some(slowed_score) = score_non_drm_candidate(&target, &slowed) {
            assert!(good_score > slowed_score);
        }
        assert!(score_non_drm_candidate(&target, &drm_cand).is_none());
        assert!(score_non_drm_candidate(&target, &preview_cand).is_none());
        assert!(score_non_drm_candidate(&target, &wrong_song).is_none());
    }

    #[test]
    fn build_alt_search_queries_avoids_duplicate_artist_name() {
        let track = make_test_track(
            20,
            "Daft Punk - One More Time (Official Video)",
            "Daft Punk",
            320_000,
            vec![],
        );
        assert_eq!(
            build_alt_search_queries(&track),
            vec!["Daft Punk - One More Time".to_string()]
        );

        let plain = make_test_track(21, "One More Time (Official Audio)", "Daft Punk", 320_000, vec![]);
        assert_eq!(
            build_alt_search_queries(&plain),
            vec![
                "Daft Punk One More Time".to_string(),
                "One More Time".to_string()
            ]
        );
    }
}
