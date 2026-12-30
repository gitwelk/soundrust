use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NavTab {
    #[default]
    Discover,
    Search,
    Artist,
    Track,
    Likes,
    Following,
    History,
    Playlists,
    Queue,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    Auth,
    Equalizer,
    App,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavRoute {
    Discover,
    Search,
    Artist(u64),
    Track(u64),
    Likes,
    Following,
    History,
    Playlists,
    PlaylistDetail(u64),
    Queue,
    Settings,
    SettingsSection(SettingsSection),
}

impl NavRoute {
    pub fn tab(&self) -> NavTab {
        match self {
            Self::Discover => NavTab::Discover,
            Self::Search => NavTab::Search,
            Self::Artist(_) => NavTab::Artist,
            Self::Track(_) => NavTab::Track,
            Self::Likes => NavTab::Likes,
            Self::Following => NavTab::Following,
            Self::History => NavTab::History,
            Self::Playlists | Self::PlaylistDetail(_) => NavTab::Playlists,
            Self::Queue => NavTab::Queue,
            Self::Settings | Self::SettingsSection(_) => NavTab::Settings,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchTab {
    #[default]
    All,
    Tracks,
    Artists,
    Playlists,
    Albums,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ArtistTab {
    #[default]
    Tracks,
    Popular,
    Albums,
    Playlists,
    Likes,
    Reposts,
    Following,
    Followers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LikesTab {
    #[default]
    Tracks,
    Sets,
    Reposts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChartKind {
    #[default]
    Top,
    Trending,
}

impl ChartKind {
    pub fn api_value(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Trending => "trending",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CommentSort {
    #[default]
    Newest,
    Timestamp,
}

#[derive(Debug, Clone, Copy)]
pub struct GenreOption {
    pub label: &'static str,
    pub urn: &'static str,
}

pub const CHART_GENRES: &[GenreOption] = &[
    GenreOption { label: "All music", urn: "soundcloud:genres:all-music" },
    GenreOption { label: "Electronic", urn: "soundcloud:genres:electronic" },
    GenreOption { label: "Hip-hop & Rap", urn: "soundcloud:genres:hiphoprap" },
    GenreOption { label: "House", urn: "soundcloud:genres:house" },
    GenreOption { label: "Techno", urn: "soundcloud:genres:techno" },
    GenreOption { label: "Ambient", urn: "soundcloud:genres:ambient" },
    GenreOption { label: "Drum & Bass", urn: "soundcloud:genres:drumbass" },
    GenreOption { label: "Dubstep", urn: "soundcloud:genres:dubstep" },
    GenreOption { label: "Trap", urn: "soundcloud:genres:trap" },
    GenreOption { label: "Indie", urn: "soundcloud:genres:indie" },
    GenreOption { label: "Pop", urn: "soundcloud:genres:pop" },
    GenreOption { label: "Rock", urn: "soundcloud:genres:rock" },
    GenreOption { label: "R&B & Soul", urn: "soundcloud:genres:rbsoul" },
    GenreOption { label: "Dance & EDM", urn: "soundcloud:genres:danceedm" },
    GenreOption { label: "Lo-Fi", urn: "soundcloud:genres:deephouse" },
    GenreOption { label: "Jazz & Blues", urn: "soundcloud:genres:jazzblues" },
    GenreOption { label: "Classical", urn: "soundcloud:genres:classical" },
    GenreOption { label: "Soundtrack", urn: "soundcloud:genres:soundtrack" },
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserSummary {
    pub id: u64,
    pub username: String,
    #[serde(default)]
    pub full_name: Option<String>,
    pub avatar_url: Option<String>,
    pub permalink_url: Option<String>,
    pub verified: bool,
    #[serde(default)]
    pub followers_count: u64,
    #[serde(default)]
    pub track_count: u64,
    #[serde(default)]
    pub city: Option<String>,
    #[serde(default)]
    pub country_code: Option<String>,
}

impl UserSummary {
    pub fn display_avatar(&self) -> Option<String> {
        self.avatar_url
            .as_deref()
            .map(|url| url.replace("-large.", "-t500x500."))
    }

    pub fn location(&self) -> Option<String> {
        let city = self.city.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let country = self
            .country_code
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        match (city, country) {
            (Some(c), Some(co)) => Some(format!("{c}, {co}")),
            (Some(c), None) => Some(c.to_string()),
            (None, Some(co)) => Some(co.to_string()),
            (None, None) => None,
        }
    }

    pub fn format_followers(&self) -> String {
        format_compact_number(self.followers_count)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserProfile {
    pub id: u64,
    pub username: String,
    pub full_name: Option<String>,
    pub avatar_url: Option<String>,
    pub banner_url: Option<String>,
    pub permalink_url: Option<String>,
    pub verified: bool,
    pub description: Option<String>,
    pub city: Option<String>,
    pub country_code: Option<String>,
    pub followers_count: u64,
    pub followings_count: u64,
    pub track_count: u64,
    pub playlist_count: u64,
    pub likes_count: u64,
    pub reposts_count: u64,
}

impl UserProfile {
    pub fn display_avatar(&self) -> Option<String> {
        self.avatar_url
            .as_deref()
            .map(|url| url.replace("-large.", "-t500x500."))
    }

    pub fn location(&self) -> Option<String> {
        let city = self.city.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let country = self
            .country_code
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        match (city, country) {
            (Some(c), Some(co)) => Some(format!("{c}, {co}")),
            (Some(c), None) => Some(c.to_string()),
            (None, Some(co)) => Some(co.to_string()),
            (None, None) => None,
        }
    }

    pub fn to_summary(&self) -> UserSummary {
        UserSummary {
            id: self.id,
            username: self.username.clone(),
            full_name: self.full_name.clone(),
            avatar_url: self.avatar_url.clone(),
            permalink_url: self.permalink_url.clone(),
            verified: self.verified,
            followers_count: self.followers_count,
            track_count: self.track_count,
            city: self.city.clone(),
            country_code: self.country_code.clone(),
        }
    }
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
    #[serde(default)]
    pub comment_count: u64,
    #[serde(default)]
    pub reposts_count: u64,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub tag_list: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub reposted_by: Option<String>,
    pub transcodings: Vec<Transcoding>,
    #[serde(default)]
    pub track_authorization: Option<String>,
    #[serde(default)]
    pub official_stream_url: Option<String>,
    pub streamable: bool,
    pub is_preview_only: bool,
}

impl Track {
    pub fn has_drm_transcoding(&self) -> bool {
        self.transcodings.iter().any(Transcoding::is_drm_protected)
    }

    pub fn has_full_non_drm_transcoding(&self) -> bool {
        self.transcodings
            .iter()
            .any(|t| !t.is_drm_protected() && !t.snipped)
    }

    pub fn is_drm_only(&self) -> bool {
        !self.transcodings.is_empty() && !self.transcodings.iter().any(|t| !t.is_drm_protected())
    }

    pub fn is_drm_restricted(&self) -> bool {
        self.has_drm_transcoding() && !self.has_full_non_drm_transcoding()
    }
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

    pub fn format_reposts(&self) -> String {
        format_compact_number(self.reposts_count)
    }

    pub fn format_comments(&self) -> String {
        format_compact_number(self.comment_count)
    }

    pub fn format_date(&self) -> Option<String> {
        format_iso_date(self.created_at.as_deref()?)
    }

    pub fn parsed_tags(&self) -> Vec<String> {
        let Some(raw) = self.tag_list.as_deref() else {
            return Vec::new();
        };
        let mut tags = Vec::new();
        let mut chars = raw.chars().peekable();
        while let Some(c) = chars.next() {
            if c.is_whitespace() {
                continue;
            }
            if c == '"' {
                let mut buf = String::new();
                for inner in chars.by_ref() {
                    if inner == '"' {
                        break;
                    }
                    buf.push(inner);
                }
                let t = buf.trim();
                if !t.is_empty() {
                    tags.push(t.to_string());
                }
            } else {
                let mut buf = String::from(c);
                while let Some(&next) = chars.peek() {
                    if next.is_whitespace() {
                        break;
                    }
                    buf.push(chars.next().unwrap());
                }
                if !buf.is_empty() {
                    tags.push(buf);
                }
            }
            if tags.len() >= 12 {
                break;
            }
        }
        tags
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

impl Transcoding {
    pub fn is_drm_protected(&self) -> bool {
        let proto = self.protocol.to_ascii_lowercase();
        proto.contains("encrypted") || proto.contains("drm")
    }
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
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub is_album: bool,
    #[serde(default = "default_true")]
    pub is_public: bool,
    #[serde(default)]
    pub likes_count: u64,
    #[serde(default)]
    pub reposts_count: u64,
    #[serde(default)]
    pub permalink_url: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub genre: Option<String>,
    #[serde(default)]
    pub reposted_by: Option<String>,
}

fn default_true() -> bool {
    true
}

impl Playlist {
    pub fn display_artwork(&self) -> Option<String> {
        self.artwork_url
            .as_deref()
            .or_else(|| self.tracks.first().and_then(|t| t.artwork_url.as_deref()))
            .or(self.user.avatar_url.as_deref())
            .map(|url| url.replace("-large.", "-t500x500."))
    }

    pub fn format_total_duration(&self) -> String {
        let mins = ((self.duration_ms / 1000) + 30) / 60;
        if mins == 0 {
            "0 min".to_string()
        } else if mins >= 60 {
            format!("{}h {}m", mins / 60, mins % 60)
        } else {
            format!("{mins} min")
        }
    }

    pub fn kind_label(&self) -> &'static str {
        if self.is_album { "Album" } else { "Playlist" }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Comment {
    pub id: u64,
    pub body: String,
    pub timestamp_ms: u64,
    pub created_at: Option<String>,
    pub user: UserSummary,
    pub track_id: u64,
}

impl Comment {
    pub fn format_timestamp(&self) -> String {
        format_seconds((self.timestamp_ms / 1000) as f64)
    }

    pub fn format_date(&self) -> Option<String> {
        format_iso_date(self.created_at.as_deref()?)
    }
}

#[derive(Debug, Clone)]
pub enum ResolvedResource {
    Track(Track),
    Playlist(Playlist),
    User(UserProfile),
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
        let mut samples = Vec::with_capacity(target_bars);
        if raw.len() >= target_bars {
            let chunk = raw.len() as f64 / target_bars as f64;
            for i in 0..target_bars {
                let start = ((i as f64 * chunk) as usize).min(raw.len() - 1);
                let end = (((i + 1) as f64 * chunk) as usize)
                    .max(start + 1)
                    .min(raw.len());
                let sum: f32 = raw[start..end].iter().sum();
                let avg = (sum / (end - start) as f32) / max_val;
                samples.push(avg.clamp(0.12, 1.0));
            }
        } else {
            let last = raw.len() - 1;
            let denom = (target_bars - 1) as f32;
            for i in 0..target_bars {
                let pos = i as f32 * last as f32 / denom;
                let lo = (pos.floor() as usize).min(last);
                let hi = (lo + 1).min(last);
                let frac = pos - lo as f32;
                let val = raw[lo] * (1.0 - frac) + raw[hi] * frac;
                samples.push((val / max_val).clamp(0.12, 1.0));
            }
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

pub const EQ_BAND_COUNT: usize = 10;
pub const EQ_FREQUENCIES: [u32; EQ_BAND_COUNT] = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
pub const EQ_FREQ_LABELS: [&str; EQ_BAND_COUNT] = [
    "32", "64", "125", "250", "500", "1k", "2k", "4k", "8k", "16k",
];
pub const EQ_MIN_DB: f32 = -12.0;
pub const EQ_MAX_DB: f32 = 12.0;
pub const EQ_PREAMP_MIN_DB: f32 = -12.0;
pub const EQ_PREAMP_MAX_DB: f32 = 6.0;

#[derive(Debug, Clone, Copy)]
pub struct EqualizerPreset {
    pub id: &'static str,
    pub label: &'static str,
    pub preamp_db: f32,
    pub gains: [f32; EQ_BAND_COUNT],
}

pub const EQ_PRESETS: &[EqualizerPreset] = &[
    EqualizerPreset {
        id: "flat",
        label: "Flat",
        preamp_db: 0.0,
        gains: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    },
    EqualizerPreset {
        id: "bass_boost",
        label: "Bass Boost",
        preamp_db: -2.5,
        gains: [5.5, 4.5, 3.0, 1.5, 0.0, 0.0, 0.0, 0.5, 1.0, 1.0],
    },
    EqualizerPreset {
        id: "electronic",
        label: "Electronic",
        preamp_db: -2.0,
        gains: [4.5, 3.5, 1.5, -1.0, -2.0, 0.5, 1.5, 3.0, 4.0, 3.5],
    },
    EqualizerPreset {
        id: "hip_hop",
        label: "Hip-Hop",
        preamp_db: -2.5,
        gains: [5.0, 4.0, 2.0, 1.5, -1.0, -1.0, 1.0, 0.5, 2.0, 2.5],
    },
    EqualizerPreset {
        id: "vocal",
        label: "Vocal",
        preamp_db: -1.5,
        gains: [-2.0, -1.5, -0.5, 1.0, 3.0, 3.5, 3.0, 1.5, 0.5, 0.0],
    },
    EqualizerPreset {
        id: "rock",
        label: "Rock",
        preamp_db: -2.0,
        gains: [4.0, 3.0, 1.5, -1.5, -2.0, 0.5, 2.5, 3.5, 3.5, 2.5],
    },
    EqualizerPreset {
        id: "acoustic",
        label: "Acoustic",
        preamp_db: -1.5,
        gains: [2.5, 2.0, 1.5, 0.5, 1.5, 1.5, 2.0, 2.5, 2.0, 1.0],
    },
    EqualizerPreset {
        id: "late_night",
        label: "Late Night",
        preamp_db: -1.0,
        gains: [2.5, 2.0, 0.5, -0.5, 0.0, 0.5, 1.0, -1.0, -2.5, -4.0],
    },
    EqualizerPreset {
        id: "bright",
        label: "Bright",
        preamp_db: -2.0,
        gains: [-1.0, -0.5, 0.0, 0.0, 0.5, 1.5, 3.0, 4.0, 4.5, 4.0],
    },
    EqualizerPreset {
        id: "club",
        label: "Club",
        preamp_db: -2.5,
        gains: [3.5, 4.5, 3.0, 0.5, -1.5, 1.0, 2.5, 3.5, 2.5, 1.5],
    },
];

fn default_eq_gains() -> [f32; EQ_BAND_COUNT] {
    [0.0; EQ_BAND_COUNT]
}

fn default_eq_preset() -> String {
    "flat".to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EqualizerConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub preamp_db: f32,
    #[serde(default = "default_eq_gains")]
    pub gains: [f32; EQ_BAND_COUNT],
    #[serde(default = "default_eq_preset")]
    pub preset_id: String,
}

impl Default for EqualizerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            preamp_db: 0.0,
            gains: default_eq_gains(),
            preset_id: default_eq_preset(),
        }
    }
}

impl EqualizerConfig {
    pub fn clamped(&self) -> Self {
        let mut gains = self.gains;
        for g in &mut gains {
            *g = if g.is_finite() {
                (*g * 2.0).round() * 0.5
            } else {
                0.0
            }
            .clamp(EQ_MIN_DB, EQ_MAX_DB);
        }
        let preamp_db = if self.preamp_db.is_finite() {
            (self.preamp_db * 2.0).round() * 0.5
        } else {
            0.0
        }
        .clamp(EQ_PREAMP_MIN_DB, EQ_PREAMP_MAX_DB);
        Self {
            enabled: self.enabled,
            preamp_db,
            gains,
            preset_id: self.preset_id.clone(),
        }
    }

    pub fn is_flat(&self) -> bool {
        self.preamp_db.abs() < 0.05 && self.gains.iter().all(|g| g.abs() < 0.05)
    }

    pub fn has_boost(&self) -> bool {
        self.preamp_db > 0.05 || self.gains.iter().any(|&g| g > 0.05)
    }

    pub fn recommended_preamp(&self) -> f32 {
        let max_gain = self.gains.iter().copied().fold(0.0f32, f32::max);
        let raw = -(max_gain * 0.55).min(EQ_PREAMP_MIN_DB.abs());
        (raw * 2.0).round() * 0.5
    }

    pub fn matching_preset(&self) -> Option<&'static EqualizerPreset> {
        EQ_PRESETS.iter().find(|p| {
            (p.preamp_db - self.preamp_db).abs() < 0.05
                && p.gains
                    .iter()
                    .zip(self.gains.iter())
                    .all(|(a, b)| (a - b).abs() < 0.05)
        })
    }

    pub fn sync_preset_id(&mut self) {
        self.preset_id = self
            .matching_preset()
            .map(|p| p.id.to_string())
            .unwrap_or_else(|| "custom".to_string());
    }

    pub fn apply_preset(&mut self, preset: &EqualizerPreset) {
        self.preamp_db = preset.preamp_db;
        self.gains = preset.gains;
        self.preset_id = preset.id.to_string();
    }

    pub fn reset(&mut self) {
        if let Some(flat) = EQ_PRESETS.first() {
            self.apply_preset(flat);
        } else {
            self.preamp_db = 0.0;
            self.gains = default_eq_gains();
            self.preset_id = default_eq_preset();
        }
    }

    pub fn active_preset_label(&self) -> &'static str {
        self.matching_preset()
            .map(|p| p.label)
            .unwrap_or("Custom")
    }

    pub fn status_summary(&self) -> String {
        if !self.enabled {
            "Off".to_string()
        } else {
            format!("On · {}", self.active_preset_label())
        }
    }
}

pub fn format_db(db: f32) -> String {
    let rounded = if db.abs() < 0.05 { 0.0 } else { db };
    if rounded > 0.0 {
        format!("+{rounded:.1}")
    } else {
        format!("{rounded:.1}")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AuthMode {
    #[default]
    None,
    ApiV2Token,
    OfficialOAuth21,
}

pub const MAX_RECENT_SEARCHES: usize = 25;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecentSearchItem {
    Artist { user: UserSummary },
    Playlist { playlist: Playlist },
    Track { track: Track },
}

impl RecentSearchItem {
    pub fn matches(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Artist { user: a }, Self::Artist { user: b }) => a.id == b.id,
            (Self::Playlist { playlist: a }, Self::Playlist { playlist: b }) => a.id == b.id,
            (Self::Track { track: a }, Self::Track { track: b }) => a.id == b.id,
            _ => false,
        }
    }
}

pub fn compact_playlist_for_recent(playlist: &Playlist) -> Playlist {
    let mut compact = playlist.clone();
    if compact.artwork_url.is_none() {
        compact.artwork_url = compact.tracks.first().and_then(|t| t.artwork_url.clone());
    }
    compact.track_count = compact.track_count.max(compact.tracks.len());
    compact.tracks.clear();
    compact.track_ids.clear();
    compact.needs_hydration = true;
    compact
}

pub fn push_recent_query(queries: &mut Vec<String>, query: String) {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return;
    }
    queries.retain(|q| !q.eq_ignore_ascii_case(trimmed));
    queries.insert(0, trimmed.to_string());
    queries.truncate(MAX_RECENT_SEARCHES);
}

pub fn push_recent_search_item(items: &mut Vec<RecentSearchItem>, item: RecentSearchItem) {
    items.retain(|existing| !existing.matches(&item));
    items.insert(0, item);
    items.truncate(MAX_RECENT_SEARCHES);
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
    #[serde(default)]
    pub recent_search_items: Vec<RecentSearchItem>,
    #[serde(default = "default_dynamic_rim")]
    pub dynamic_rim: bool,
    #[serde(default)]
    pub equalizer: EqualizerConfig,
    #[serde(default)]
    pub local_history: Vec<Track>,
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
    #[serde(default)]
    pub collapse_queue_on_start: bool,
    #[serde(default = "default_true")]
    pub find_non_drm_alternative: bool,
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
            recent_search_items: Vec::new(),
            dynamic_rim: true,
            equalizer: EqualizerConfig::default(),
            local_history: Vec::new(),
            close_to_tray: true,
            collapse_queue_on_start: false,
            find_non_drm_alternative: true,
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
    pub avatar_url: Option<String>,
    pub mode_label: String,
}

#[derive(Debug, Clone)]
pub struct PagedResult<T> {
    pub items: Vec<T>,
    pub next_href: Option<String>,
}

impl<T> Default for PagedResult<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            next_href: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct LibrarySnapshot {
    pub liked_track_ids: Vec<u64>,
    pub liked_playlist_ids: Vec<u64>,
    pub following_ids: Vec<u64>,
    pub reposted_track_ids: Vec<u64>,
    pub reposted_playlist_ids: Vec<u64>,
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

pub fn format_iso_date(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.len() >= 10 && trimmed.as_bytes().get(4) == Some(&b'-') {
        Some(trimmed[..10].to_string())
    } else if trimmed.len() >= 10 && trimmed.as_bytes().get(4) == Some(&b'/') {
        Some(trimmed[..10].replace('/', "-"))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waveform_from_raw_samples_upsamples_without_panicking() {
        let raw: Vec<f32> = (0..64).map(|i| 0.2 + (i as f32 / 63.0) * 0.8).collect();
        let wf = WaveformData::from_raw_samples(&raw, 96);
        assert_eq!(wf.samples.len(), 96);
        assert!(wf.samples.iter().all(|v| (0.12..=1.0).contains(v)));
        assert!((wf.samples[0] - raw[0]).abs() < 1e-5);
        assert!((wf.samples[95] - raw[63]).abs() < 1e-5);
    }

    #[test]
    fn waveform_from_raw_samples_handles_downsampling_and_edge_cases() {
        let raw: Vec<f32> = (0..180).map(|i| (i % 100) as f32).collect();
        let wf = WaveformData::from_raw_samples(&raw, 64);
        assert_eq!(wf.samples.len(), 64);
        assert!(wf.samples.iter().all(|v| (0.12..=1.0).contains(v)));

        let single = WaveformData::from_raw_samples(&[0.5], 5);
        assert_eq!(single.samples.len(), 5);
        assert!(single.samples.iter().all(|&v| (v - 0.5).abs() < 1e-5));

        assert!(WaveformData::from_raw_samples(&[], 64).samples.is_empty());
        assert!(WaveformData::from_raw_samples(&[0.5], 0).samples.is_empty());
    }

    fn test_user(id: u64, name: &str) -> UserSummary {
        UserSummary {
            id,
            username: name.to_string(),
            full_name: None,
            avatar_url: None,
            permalink_url: None,
            verified: false,
            followers_count: 0,
            track_count: 0,
            city: None,
            country_code: None,
        }
    }

    fn test_track(id: u64, title: &str) -> Track {
        Track {
            id,
            title: title.to_string(),
            user: test_user(id + 100, "Artist"),
            duration_ms: 120_000,
            artwork_url: Some(format!("https://example.com/{id}.jpg")),
            waveform_url: None,
            permalink_url: None,
            genre: None,
            playback_count: 0,
            likes_count: 0,
            comment_count: 0,
            reposts_count: 0,
            description: None,
            tag_list: None,
            created_at: None,
            license: None,
            reposted_by: None,
            transcodings: Vec::new(),
            track_authorization: None,
            official_stream_url: None,
            streamable: true,
            is_preview_only: false,
        }
    }

    fn test_playlist(id: u64, title: &str, tracks: Vec<Track>) -> Playlist {
        let track_ids = tracks.iter().map(|t| t.id).collect();
        let track_count = tracks.len();
        Playlist {
            id,
            title: title.to_string(),
            user: test_user(id + 200, "Curator"),
            artwork_url: None,
            track_count,
            duration_ms: 0,
            tracks,
            track_ids,
            needs_hydration: false,
            description: None,
            is_album: false,
            is_public: true,
            likes_count: 0,
            reposts_count: 0,
            permalink_url: None,
            created_at: None,
            genre: None,
            reposted_by: None,
        }
    }

    #[test]
    fn push_recent_query_dedups_and_caps() {
        let mut queries = Vec::new();
        for i in 0..(MAX_RECENT_SEARCHES + 5) {
            push_recent_query(&mut queries, format!("  Query {i}  "));
        }
        assert_eq!(queries.len(), MAX_RECENT_SEARCHES);
        assert_eq!(queries[0], format!("Query {}", MAX_RECENT_SEARCHES + 4));
        assert_eq!(queries.last().unwrap(), "Query 5");

        push_recent_query(&mut queries, "query 5".to_string());
        assert_eq!(queries.len(), MAX_RECENT_SEARCHES);
        assert_eq!(queries[0], "query 5");
        assert_eq!(
            queries.iter().filter(|q| q.eq_ignore_ascii_case("query 5")).count(),
            1
        );

        push_recent_query(&mut queries, "   ".to_string());
        assert_eq!(queries.len(), MAX_RECENT_SEARCHES);
    }

    #[test]
    fn push_recent_search_item_dedups_by_kind_and_id_and_caps() {
        let mut items = Vec::new();
        push_recent_search_item(
            &mut items,
            RecentSearchItem::Artist {
                user: test_user(1, "One"),
            },
        );
        push_recent_search_item(
            &mut items,
            RecentSearchItem::Track {
                track: test_track(1, "One Track"),
            },
        );
        assert_eq!(items.len(), 2);

        push_recent_search_item(
            &mut items,
            RecentSearchItem::Artist {
                user: test_user(1, "One Updated"),
            },
        );
        assert_eq!(items.len(), 2);
        assert!(matches!(
            &items[0],
            RecentSearchItem::Artist { user } if user.username == "One Updated"
        ));

        for i in 2..(MAX_RECENT_SEARCHES as u64 + 6) {
            push_recent_search_item(
                &mut items,
                RecentSearchItem::Track {
                    track: test_track(i, &format!("Track {i}")),
                },
            );
        }
        assert_eq!(items.len(), MAX_RECENT_SEARCHES);
        assert!(matches!(
            &items[0],
            RecentSearchItem::Track { track } if track.id == MAX_RECENT_SEARCHES as u64 + 5
        ));
    }

    #[test]
    fn compact_playlist_strips_tracks_and_keeps_artwork() {
        let pl = test_playlist(42, "Mix", vec![test_track(7, "First")]);
        let compact = compact_playlist_for_recent(&pl);
        assert!(compact.tracks.is_empty());
        assert!(compact.track_ids.is_empty());
        assert!(compact.needs_hydration);
        assert_eq!(compact.track_count, 1);
        assert_eq!(
            compact.artwork_url.as_deref(),
            Some("https://example.com/7.jpg")
        );
    }

    #[test]
    fn app_config_recent_search_items_serde_round_trip_and_default() {
        let legacy = r#"{"client_id":null,"oauth_token":null,"volume":0.5,"recent_searches":["old"]}"#;
        let parsed: AppConfig = serde_json::from_str(legacy).unwrap();
        assert_eq!(parsed.recent_searches, vec!["old"]);
        assert!(parsed.recent_search_items.is_empty());

        let mut cfg = parsed;
        push_recent_search_item(
            &mut cfg.recent_search_items,
            RecentSearchItem::Playlist {
                playlist: compact_playlist_for_recent(&test_playlist(9, "Set", vec![])),
            },
        );
        let json = serde_json::to_string(&cfg).unwrap();
        let reloaded: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(reloaded.recent_search_items.len(), 1);
        assert!(matches!(
            &reloaded.recent_search_items[0],
            RecentSearchItem::Playlist { playlist } if playlist.id == 9 && playlist.needs_hydration
        ));
    }

    #[test]
    fn equalizer_preset_matching_and_config_default() {
        let legacy = r#"{"client_id":null,"oauth_token":null,"volume":0.7,"recent_searches":[]}"#;
        let parsed: AppConfig = serde_json::from_str(legacy).unwrap();
        assert!(!parsed.equalizer.enabled);
        assert!(parsed.equalizer.is_flat());
        assert_eq!(parsed.equalizer.active_preset_label(), "Flat");

        let mut eq = parsed.equalizer;
        eq.enabled = true;
        eq.apply_preset(&EQ_PRESETS[1]);
        assert_eq!(eq.active_preset_label(), "Bass Boost");
        assert_eq!(eq.status_summary(), "On · Bass Boost");

        eq.gains[0] = 7.0;
        eq.sync_preset_id();
        assert_eq!(eq.preset_id, "custom");
        assert_eq!(eq.active_preset_label(), "Custom");

        eq.reset();
        assert!(eq.enabled);
        assert!(eq.is_flat());
        assert_eq!(eq.active_preset_label(), "Flat");
    }

    #[test]
    fn format_db_avoids_negative_zero() {
        assert_eq!(format_db(-0.0), "0.0");
        assert_eq!(format_db(0.02), "0.0");
        assert_eq!(format_db(4.5), "+4.5");
        assert_eq!(format_db(-3.0), "-3.0");
    }

    #[test]
    fn app_config_close_to_tray_defaults_true_and_round_trips() {
        let legacy = r#"{"client_id":null,"oauth_token":null,"volume":0.7,"recent_searches":[]}"#;
        let mut parsed: AppConfig = serde_json::from_str(legacy).unwrap();
        assert!(parsed.close_to_tray);
        assert!(AppConfig::default().close_to_tray);

        parsed.close_to_tray = false;
        let json = serde_json::to_string(&parsed).unwrap();
        let reloaded: AppConfig = serde_json::from_str(&json).unwrap();
        assert!(!reloaded.close_to_tray);
    }

    #[test]
    fn app_config_collapse_queue_on_start_defaults_false_and_round_trips() {
        let legacy = r#"{"client_id":null,"oauth_token":null,"volume":0.7,"recent_searches":[]}"#;
        let mut parsed: AppConfig = serde_json::from_str(legacy).unwrap();
        assert!(!parsed.collapse_queue_on_start);
        assert!(!AppConfig::default().collapse_queue_on_start);

        parsed.collapse_queue_on_start = true;
        let json = serde_json::to_string(&parsed).unwrap();
        let reloaded: AppConfig = serde_json::from_str(&json).unwrap();
        assert!(reloaded.collapse_queue_on_start);
    }

    #[test]
    fn app_config_find_non_drm_alternative_defaults_true_and_round_trips() {
        let legacy = r#"{"client_id":null,"oauth_token":null,"volume":0.7,"recent_searches":[]}"#;
        let mut parsed: AppConfig = serde_json::from_str(legacy).unwrap();
        assert!(parsed.find_non_drm_alternative);
        assert!(AppConfig::default().find_non_drm_alternative);

        parsed.find_non_drm_alternative = false;
        let json = serde_json::to_string(&parsed).unwrap();
        let reloaded: AppConfig = serde_json::from_str(&json).unwrap();
        assert!(!reloaded.find_non_drm_alternative);
    }
}
