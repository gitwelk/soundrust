use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NavTab {
    #[default]
    Discover,
    Search,
    Likes,
    Playlists,
    Queue,
    Settings,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserSummary {
    pub id: u64,
    pub username: String,
    pub avatar_url: Option<String>,
    pub permalink_url: Option<String>,
    pub verified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Track {
    pub id: u64,
    pub title: String,
    pub user: UserSummary,
    pub duration_ms: u64,
    pub artwork_url: Option<String>,
    pub waveform_url: Option<String>,
    pub permalink_url: Option<String>,
    pub genre: Option<String>,
    pub playback_count: u64,
    pub likes_count: u64,
    pub transcodings: Vec<Transcoding>,
    #[serde(default)]
    pub track_authorization: Option<String>,
    #[serde(default)]
    pub official_stream_url: Option<String>,
    pub streamable: bool,
    pub is_preview_only: bool,
    pub is_demo: bool,
}

impl Track {
    pub fn display_artwork(&self) -> Option<String> {
        self.artwork_url
            .as_deref()
            .or(self.user.avatar_url.as_deref())
            .map(|url| url.replace("-large.", "-t500x500."))
    }

    pub fn format_duration(&self) -> String {
        format_seconds((self.duration_ms / 1000) as f64)
    }

    pub fn format_plays(&self) -> String {
        format_compact_number(self.playback_count)
    }

    pub fn format_likes(&self) -> String {
        format_compact_number(self.likes_count)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Transcoding {
    pub url: String,
    pub preset: Option<String>,
    pub protocol: String,
    pub mime_type: String,
    pub quality: Option<String>,
    pub snipped: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Playlist {
    pub id: u64,
    pub title: String,
    pub user: UserSummary,
    pub artwork_url: Option<String>,
    pub track_count: usize,
    pub duration_ms: u64,
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub track_ids: Vec<u64>,
    #[serde(default)]
    pub needs_hydration: bool,
}

impl Playlist {
    pub fn display_artwork(&self) -> Option<String> {
        self.artwork_url
            .as_deref()
            .or_else(|| self.tracks.first().and_then(|t| t.artwork_url.as_deref()))
            .map(|url| url.replace("-large.", "-t500x500."))
    }

    pub fn format_total_duration(&self) -> String {
        let mins = ((self.duration_ms / 1000) + 30) / 60;
        if mins == 0 {
            "0 min".to_string()
        } else {
            format!("{mins} min")
        }
    }
}

#[derive(Debug, Clone)]
pub struct WaveformData {
    pub samples: Vec<f32>,
}

impl WaveformData {
    pub fn from_raw_samples(raw: &[f32], target_bars: usize) -> Self {
        if raw.is_empty() || target_bars == 0 {
            return Self { samples: Vec::new() };
        }
        let max_val = raw.iter().copied().fold(0.0f32, f32::max).max(1.0);
        let chunk = (raw.len() as f32 / target_bars as f32).max(1.0);
        let mut samples = Vec::with_capacity(target_bars);
        for i in 0..target_bars {
            let start = (i as f32 * chunk) as usize;
            let end = (((i + 1) as f32 * chunk) as usize).min(raw.len()).max(start + 1);
            let sum: f32 = raw[start..end].iter().sum();
            let avg = (sum / (end - start) as f32) / max_val;
            samples.push(avg.clamp(0.12, 1.0));
        }
        Self { samples }
    }

    pub fn synthetic(seed: u64, bars: usize) -> Self {
        let mut state = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let mut samples = Vec::with_capacity(bars);
        for i in 0..bars {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let noise = ((state >> 33) as f32) / (u32::MAX as f32);
            let t = i as f32 / bars.max(1) as f32;
            let envelope = 0.35 + 0.55 * (t * std::f32::consts::PI).sin().powf(0.75);
            let swell = 0.25 * (t * 17.0 + (seed % 7) as f32).sin().abs();
            samples.push((envelope * (0.45 + 0.55 * noise) + swell * 0.25).clamp(0.12, 1.0));
        }
        Self { samples }
    }
}

fn default_dynamic_rim() -> bool {
    true
}

fn default_redirect_uri() -> String {
    "http://127.0.0.1:42069/callback".to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AuthMode {
    #[default]
    None,
    ApiV2Token,
    OfficialOAuth21,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub client_id: Option<String>,
    pub oauth_token: Option<String>,
    #[serde(default)]
    pub auth_mode: AuthMode,
    #[serde(default)]
    pub oauth_client_id: Option<String>,
    #[serde(default)]
    pub oauth_client_secret: Option<String>,
    #[serde(default = "default_redirect_uri")]
    pub oauth_redirect_uri: String,
    #[serde(default)]
    pub oauth_refresh_token: Option<String>,
    #[serde(default)]
    pub oauth_expires_at: Option<u64>,
    pub volume: f32,
    pub recent_searches: Vec<String>,
    #[serde(default = "default_dynamic_rim")]
    pub dynamic_rim: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            client_id: None,
            oauth_token: None,
            auth_mode: AuthMode::None,
            oauth_client_id: None,
            oauth_client_secret: None,
            oauth_redirect_uri: default_redirect_uri(),
            oauth_refresh_token: None,
            oauth_expires_at: None,
            volume: 0.78,
            recent_searches: Vec::new(),
            dynamic_rim: true,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct AuthStatus {
    pub client_id_ready: bool,
    pub authenticated: bool,
    pub auth_mode: AuthMode,
    pub user_id: Option<u64>,
    pub username: Option<String>,
    pub mode_label: String,
}

#[derive(Debug, Clone)]
pub struct PagedResult<T> {
    pub items: Vec<T>,
    pub next_href: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackStatus {
    Stopped,
    Loading,
    Playing,
    Paused,
}

#[derive(Debug, Clone)]
pub struct PlayerSnapshot {
    pub status: PlaybackStatus,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub volume: f32,
    pub muted: bool,
    pub mpv_available: bool,
    pub error: Option<String>,
}

impl Default for PlayerSnapshot {
    fn default() -> Self {
        Self {
            status: PlaybackStatus::Stopped,
            position_sec: 0.0,
            duration_sec: 0.0,
            volume: 0.78,
            muted: false,
            mpv_available: true,
            error: None,
        }
    }
}

pub fn format_seconds(total: f64) -> String {
    if !total.is_finite() || total <= 0.0 {
        return "0:00".to_string();
    }
    let secs = total.floor() as u64;
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub fn format_compact_number(value: u64) -> String {
    if value >= 1_000_000 {
        format!("{:.1}M", value as f64 / 1_000_000.0)
    } else if value >= 1_000 {
        format!("{:.1}K", value as f64 / 1_000.0)
    } else {
        value.to_string()
    }
}
