use crate::artwork::{
    ArtworkCache, CachedArtwork, fetch_and_decode, placeholder_accent_for,
};
use crate::audio::{AudioEngine, AudioEvent};
use crate::browser_session::{self, ImportedSession};
use crate::config::{config_path, load_config, save_config};
use crate::models::{
    AppConfig, AuthMode, AuthStatus, NavTab, PagedResult, PlaybackStatus, PlayerSnapshot, Playlist,
    Track, WaveformData, format_seconds,
};
use crate::oauth::{self, OAuthTokenSet, SOUNDCLOUD_APPS_URL, SOUNDCLOUD_SIGNIN_URL};
use crate::soundcloud::{SoundCloudClient, demo_playlists, demo_tracks, fetch_waveform};
use crate::theme::Theme;
use crate::ui::components::{
    SeekCallback, brand_mark, cover_art, eq_bars, hairline_h, hairline_v, mirrored_waveform,
    obsidian_btn, obsidian_icon_btn, obsidian_prism, obsidian_slab, obsidian_switch,
    obsidian_well, play_orb, primary_cta_btn, specular_meniscus,
};
use gpui::{
    App, ClipboardItem, Context, Div, FocusHandle, Focusable, FontWeight, Hsla, IntoElement,
    KeyDownEvent, MouseButton, ParentElement, Render, SharedString, Styled, Window, div,
    linear_color_stop, linear_gradient, prelude::*, px,
};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use tokio::runtime::Runtime;
use tokio::sync::oneshot;

const WAVEFORM_BARS: usize = 64;
const STREAM_WAVE_BARS: usize = 44;
const DOCK_WAVE_BARS: usize = 56;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveInput {
    None,
    Search,
    ClientId,
    OAuthToken,
    OAuthClientId,
    OAuthClientSecret,
    OAuthRedirectUri,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiscoverTab {
    Stream,
    Charts,
    Sets,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InspectorTab {
    Queue,
    TrackInfo,
}

enum AppMessage {
    ChartsLoaded(Result<Vec<Track>, String>, Option<String>),
    StreamLoaded(Result<Vec<Track>, String>),
    AuthUpdated(AuthStatus),
    TokensRefreshed(OAuthTokenSet),
    OAuthLoginFinished(Result<OAuthTokenSet, String>),
    BrowserSessionImported(Result<ImportedSession, String>),
    CredentialsSaved,
    SearchLoaded(String, Result<Vec<Track>, String>),
    LikesLoaded {
        append: bool,
        result: Result<PagedResult<Track>, String>,
    },
    PlaylistsLoaded {
        append: bool,
        result: Result<PagedResult<Playlist>, String>,
    },
    PlaylistHydrated(Result<Playlist, String>),
    LikeSynced {
        track: Track,
        desired_liked: bool,
        result: Result<(), String>,
    },
    ClientIdDiscovered(Result<String, String>),
    ArtworkLoaded(String, Option<CachedArtwork>),
    WaveformLoaded(u64, WaveformData),
    StreamResolved {
        track_id: u64,
        title: String,
        duration_sec: f64,
        result: Result<String, String>,
    },
    Audio(AudioEvent),
}

struct Toast {
    text: String,
    is_error: bool,
}

pub struct SoundrustApp {
    rt: Arc<Runtime>,
    client: SoundCloudClient,
    audio: AudioEngine,
    config: AppConfig,
    msg_tx: flume::Sender<AppMessage>,

    focus_handle: FocusHandle,
    active_tab: NavTab,
    discover_tab: DiscoverTab,
    inspector_open: bool,
    inspector_tab: InspectorTab,
    nav_history: Vec<(NavTab, Option<u64>)>,
    nav_history_idx: usize,
    active_input: ActiveInput,

    search_query: String,
    client_id_input: String,
    oauth_token_input: String,
    oauth_client_id_input: String,
    oauth_client_secret_input: String,
    oauth_redirect_uri_input: String,
    input_select_all: bool,
    show_token: bool,
    oauth_in_progress: bool,
    oauth_cancel_tx: Option<oneshot::Sender<()>>,
    importing_browser: bool,

    auth: AuthStatus,
    using_demo: bool,
    loading_discover: bool,
    loading_search: bool,
    loading_likes: bool,
    loading_more_likes: bool,
    loading_playlists: bool,
    loading_more_playlists: bool,
    loading_playlist_detail: bool,
    discovering_cid: bool,

    discover_tracks: Vec<Track>,
    stream_tracks: Vec<Track>,
    search_results: Vec<Track>,
    likes: Vec<Track>,
    likes_next_href: Option<String>,
    liked_ids: HashSet<u64>,
    playlists: Vec<Playlist>,
    playlists_next_href: Option<String>,
    selected_playlist: Option<Playlist>,

    queue: Vec<Track>,
    current_index: Option<usize>,
    current_track: Option<Track>,
    player: PlayerSnapshot,
    shuffle: bool,
    repeat: bool,

    artwork_cache: ArtworkCache,
    waveforms: HashMap<u64, WaveformData>,
    ambient_accent: Hsla,
    toast: Option<Toast>,
}

impl Focusable for SoundrustApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl SoundrustApp {
    pub fn new(rt: Arc<Runtime>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let config = load_config();
        let client = SoundCloudClient::new(
            config.client_id.clone(),
            config.oauth_token.clone(),
            config.auth_mode,
            config.oauth_client_id.clone(),
            config.oauth_client_secret.clone(),
            config.oauth_refresh_token.clone(),
            config.oauth_expires_at,
        );
        let audio = {
            let _guard = rt.enter();
            AudioEngine::spawn(config.volume)
        };
        let (msg_tx, msg_rx) = flume::unbounded();

        let audio_rx = audio.event_rx.clone();
        let audio_tx = msg_tx.clone();
        rt.spawn(async move {
            while let Ok(evt) = audio_rx.recv_async().await {
                if audio_tx.send(AppMessage::Audio(evt)).is_err() {
                    break;
                }
            }
        });

        cx.spawn(async move |this, cx| {
            while let Ok(msg) = msg_rx.recv_async().await {
                let alive = this.update(cx, |view, cx| {
                    view.handle_message(msg, cx);
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        let initial_tracks = demo_tracks();
        let initial_playlists = demo_playlists(&initial_tracks);
        let initial_accent = initial_tracks
            .first()
            .map(|t| placeholder_accent_for(t.id))
            .unwrap_or_else(Theme::sc_orange);
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        let mut view = Self {
            rt,
            client,
            audio,
            client_id_input: config.client_id.clone().unwrap_or_default(),
            oauth_token_input: config.oauth_token.clone().unwrap_or_default(),
            oauth_client_id_input: config.oauth_client_id.clone().unwrap_or_default(),
            oauth_client_secret_input: config.oauth_client_secret.clone().unwrap_or_default(),
            oauth_redirect_uri_input: config.oauth_redirect_uri.clone(),
            input_select_all: false,
            player: PlayerSnapshot {
                volume: config.volume,
                ..Default::default()
            },
            config,
            msg_tx,
            focus_handle,
            active_tab: NavTab::Discover,
            discover_tab: DiscoverTab::Stream,
            inspector_open: true,
            inspector_tab: InspectorTab::Queue,
            nav_history: vec![(NavTab::Discover, None)],
            nav_history_idx: 0,
            active_input: ActiveInput::None,
            search_query: String::new(),
            show_token: false,
            oauth_in_progress: false,
            oauth_cancel_tx: None,
            importing_browser: false,
            auth: AuthStatus {
                client_id_ready: false,
                authenticated: false,
                auth_mode: AuthMode::None,
                user_id: None,
                username: None,
                mode_label: "Connecting...".to_string(),
            },
            using_demo: true,
            loading_discover: true,
            loading_search: false,
            loading_likes: false,
            loading_more_likes: false,
            loading_playlists: false,
            loading_more_playlists: false,
            loading_playlist_detail: false,
            discovering_cid: false,
            discover_tracks: initial_tracks.clone(),
            stream_tracks: initial_tracks.clone(),
            search_results: Vec::new(),
            likes: Vec::new(),
            likes_next_href: None,
            liked_ids: HashSet::new(),
            playlists: initial_playlists,
            playlists_next_href: None,
            selected_playlist: None,
            queue: initial_tracks,
            current_index: None,
            current_track: None,
            shuffle: false,
            repeat: false,
            artwork_cache: ArtworkCache::new(),
            waveforms: HashMap::new(),
            ambient_accent: initial_accent,
            toast: None,
        };

        view.bootstrap_sync();
        view
    }

    fn effective_rim_accent(&self) -> Hsla {
        if self.config.dynamic_rim {
            self.ambient_accent
        } else {
            Theme::sc_orange()
        }
    }

    fn navigate_to(&mut self, tab: NavTab, playlist_id: Option<u64>, push_history: bool) {
        self.active_tab = tab;
        if tab == NavTab::Playlists {
            self.selected_playlist =
                playlist_id.and_then(|id| self.playlists.iter().find(|p| p.id == id).cloned());
            if let Some(pl) = self.selected_playlist.clone()
                && pl.needs_hydration
            {
                self.hydrate_playlist(pl);
            }
        } else {
            self.selected_playlist = None;
            self.loading_playlist_detail = false;
        }
        if push_history {
            self.nav_history.truncate(self.nav_history_idx + 1);
            self.nav_history.push((tab, playlist_id));
            self.nav_history_idx = self.nav_history.len() - 1;
        }
    }

    fn navigate_back(&mut self) {
        if self.nav_history_idx > 0 {
            self.nav_history_idx -= 1;
            let (tab, pl_id) = self.nav_history[self.nav_history_idx];
            self.navigate_to(tab, pl_id, false);
        }
    }

    fn navigate_forward(&mut self) {
        if self.nav_history_idx + 1 < self.nav_history.len() {
            self.nav_history_idx += 1;
            let (tab, pl_id) = self.nav_history[self.nav_history_idx];
            self.navigate_to(tab, pl_id, false);
        }
    }

    fn bootstrap_sync(&mut self) {
        self.loading_discover = true;
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let status = client.auth_status().await;
            if let Some(tokens) = client.take_refreshed_tokens().await {
                let _ = tx.send(AppMessage::TokensRefreshed(tokens));
            }
            let _ = tx.send(AppMessage::AuthUpdated(status.clone()));
            let res = client.fetch_charts(20).await.map_err(|e| e.to_string());
            let cid = client.current_client_id().await;
            let _ = tx.send(AppMessage::ChartsLoaded(res, cid));
            if status.authenticated {
                let stream_res = client.fetch_stream(24).await.map_err(|e| e.to_string());
                if let Some(tokens) = client.take_refreshed_tokens().await {
                    let _ = tx.send(AppMessage::TokensRefreshed(tokens));
                }
                let _ = tx.send(AppMessage::StreamLoaded(stream_res));
            }
        });
    }

    fn hydrate_playlist(&mut self, playlist: Playlist) {
        self.loading_playlist_detail = true;
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let res = client.hydrate_playlist(&playlist).await.map_err(|e| e.to_string());
            if let Some(tokens) = client.take_refreshed_tokens().await {
                let _ = tx.send(AppMessage::TokensRefreshed(tokens));
            }
            let _ = tx.send(AppMessage::PlaylistHydrated(res));
        });
    }

    fn handle_message(&mut self, msg: AppMessage, _cx: &mut Context<Self>) {
        match msg {
            AppMessage::ChartsLoaded(res, cid) => {
                self.loading_discover = false;
                if let Some(cid) = cid
                    && self.config.client_id.as_deref() != Some(cid.as_str())
                {
                    self.config.client_id = Some(cid.clone());
                    self.client_id_input = cid;
                    let _ = save_config(&self.config);
                }
                match res {
                    Ok(tracks) if !tracks.is_empty() => {
                        self.using_demo = false;
                        for track in &tracks {
                            self.request_artwork(track);
                        }
                        if self.current_track.is_none() {
                            self.queue = tracks.clone();
                        }
                        if !self.auth.authenticated || self.stream_tracks.iter().all(|t| t.is_demo) {
                            self.stream_tracks = tracks.clone();
                        }
                        self.discover_tracks = tracks;
                        self.auth.client_id_ready = true;
                        if !self.auth.authenticated {
                            self.auth.mode_label = "Guest · Live API".to_string();
                        }
                    }
                    Ok(_) => {
                        self.auth.mode_label = "Preview mode".to_string();
                    }
                    Err(err) => {
                        self.using_demo = true;
                        if !self.auth.authenticated {
                            self.auth.mode_label = "Preview (offline)".to_string();
                        }
                        self.show_toast(format!("Showing preview catalog: {err}"), false);
                    }
                }
            }
            AppMessage::StreamLoaded(res) => {
                if let Ok(tracks) = res
                    && !tracks.is_empty()
                {
                    self.using_demo = false;
                    for track in &tracks {
                        self.request_artwork(track);
                    }
                    self.stream_tracks = tracks;
                }
            }
            AppMessage::TokensRefreshed(tokens) => {
                self.config.oauth_token = Some(tokens.access_token.clone());
                self.oauth_token_input = tokens.access_token;
                if let Some(refresh) = tokens.refresh_token {
                    self.config.oauth_refresh_token = Some(refresh);
                }
                if let Some(exp) = tokens.expires_at {
                    self.config.oauth_expires_at = Some(exp);
                }
                let _ = save_config(&self.config);
            }
            AppMessage::OAuthLoginFinished(res) => {
                self.oauth_in_progress = false;
                self.oauth_cancel_tx = None;
                match res {
                    Ok(tokens) => {
                        self.config.auth_mode = AuthMode::OfficialOAuth21;
                        self.config.oauth_token = Some(tokens.access_token.clone());
                        self.oauth_token_input = tokens.access_token;
                        self.config.oauth_client_id =
                            Some(self.oauth_client_id_input.trim().to_string())
                                .filter(|s| !s.is_empty());
                        self.config.oauth_client_secret =
                            Some(self.oauth_client_secret_input.trim().to_string())
                                .filter(|s| !s.is_empty());
                        self.config.oauth_redirect_uri =
                            self.oauth_redirect_uri_input.trim().to_string();
                        self.config.oauth_refresh_token = tokens.refresh_token;
                        self.config.oauth_expires_at = tokens.expires_at;
                        if let Err(err) = save_config(&self.config) {
                            self.show_toast(format!("Signed in, failed to save config: {err}"), true);
                        } else {
                            self.show_toast("Signed in with SoundCloud OAuth 2.1", false);
                        }
                        self.bootstrap_sync();
                    }
                    Err(err) => {
                        self.show_toast(err, true);
                    }
                }
            }
            AppMessage::BrowserSessionImported(res) => {
                self.importing_browser = false;
                match res {
                    Ok(session) => {
                        self.oauth_token_input = session.token;
                        self.save_credentials();
                        self.show_toast(
                            format!("Imported SoundCloud session from {} — connecting...", session.source),
                            false,
                        );
                    }
                    Err(err) => {
                        self.show_toast(err, true);
                    }
                }
            }
            AppMessage::CredentialsSaved => {
                self.bootstrap_sync();
            }
            AppMessage::AuthUpdated(status) => {
                let authed = status.authenticated;
                self.auth = status;
                if authed {
                    self.refresh_likes();
                    self.refresh_playlists();
                } else {
                    self.likes_next_href = None;
                    self.playlists_next_href = None;
                }
            }
            AppMessage::SearchLoaded(query, res) => {
                if self.search_query.trim() != query.trim() && !self.search_results.is_empty() {
                    self.loading_search = false;
                    return;
                }
                self.loading_search = false;
                match res {
                    Ok(tracks) => {
                        for track in &tracks {
                            self.request_artwork(track);
                        }
                        self.search_results = tracks;
                    }
                    Err(err) => {
                        let q_lower = query.to_lowercase();
                        let fallback: Vec<Track> = self
                            .discover_tracks
                            .iter()
                            .filter(|t| {
                                t.title.to_lowercase().contains(&q_lower)
                                    || t.user.username.to_lowercase().contains(&q_lower)
                            })
                            .cloned()
                            .collect();
                        self.search_results = fallback;
                        self.show_toast(format!("Search error: {err}"), true);
                    }
                }
            }
            AppMessage::LikesLoaded { append, result } => {
                self.loading_likes = false;
                self.loading_more_likes = false;
                match result {
                    Ok(page) => {
                        for track in &page.items {
                            self.request_artwork(track);
                            self.liked_ids.insert(track.id);
                        }
                        if append {
                            let existing: HashSet<u64> = self.likes.iter().map(|t| t.id).collect();
                            for t in page.items {
                                if !existing.contains(&t.id) {
                                    self.likes.push(t);
                                }
                            }
                        } else {
                            self.liked_ids = page.items.iter().map(|t| t.id).collect();
                            self.likes = page.items;
                        }
                        self.likes_next_href = page.next_href;
                    }
                    Err(err) => self.show_toast(err, true),
                }
            }
            AppMessage::PlaylistsLoaded { append, result } => {
                self.loading_playlists = false;
                self.loading_more_playlists = false;
                match result {
                    Ok(page) => {
                        for pl in &page.items {
                            if let Some(url) = pl.display_artwork() {
                                self.request_artwork_url(url);
                            }
                        }
                        if append {
                            let existing: HashSet<u64> =
                                self.playlists.iter().map(|p| p.id).collect();
                            for pl in page.items {
                                if !existing.contains(&pl.id) {
                                    self.playlists.push(pl);
                                }
                            }
                        } else {
                            self.playlists = page.items;
                        }
                        if let Some(sel) = &self.selected_playlist
                            && let Some(fresh) = self.playlists.iter().find(|p| p.id == sel.id)
                            && (!fresh.needs_hydration || sel.tracks.is_empty())
                        {
                            self.selected_playlist = Some(fresh.clone());
                        }
                        self.playlists_next_href = page.next_href;
                    }
                    Err(err) => self.show_toast(err, true),
                }
            }
            AppMessage::PlaylistHydrated(res) => {
                self.loading_playlist_detail = false;
                match res {
                    Ok(pl) => {
                        for t in &pl.tracks {
                            self.request_artwork(t);
                        }
                        if let Some(slot) = self.playlists.iter_mut().find(|p| p.id == pl.id) {
                            *slot = pl.clone();
                        }
                        if self.selected_playlist.as_ref().map(|p| p.id) == Some(pl.id) {
                            self.selected_playlist = Some(pl);
                        }
                    }
                    Err(err) => self.show_toast(format!("Failed to load full playlist: {err}"), true),
                }
            }
            AppMessage::LikeSynced {
                track,
                desired_liked,
                result,
            } => {
                if let Err(err) = result {
                    if desired_liked {
                        self.liked_ids.remove(&track.id);
                        self.likes.retain(|t| t.id != track.id);
                    } else {
                        self.liked_ids.insert(track.id);
                        if !self.likes.iter().any(|t| t.id == track.id) {
                            self.likes.insert(0, track);
                        }
                    }
                    self.show_toast(format!("Could not sync like: {err}"), true);
                }
            }
            AppMessage::ClientIdDiscovered(res) => {
                self.discovering_cid = false;
                match res {
                    Ok(cid) => {
                        self.client_id_input = cid.clone();
                        self.config.client_id = Some(cid);
                        let _ = save_config(&self.config);
                        self.show_toast("Discovered fresh client_id and saved", false);
                        self.bootstrap_sync();
                    }
                    Err(err) => self.show_toast(format!("Discovery failed: {err}"), true),
                }
            }
            AppMessage::ArtworkLoaded(url, art) => {
                let accent = art.as_ref().map(|a| a.accent);
                self.artwork_cache.finish_fetch(url.clone(), art);
                if let Some(current) = &self.current_track
                    && current.display_artwork().as_deref() == Some(url.as_str())
                    && let Some(new_accent) = accent
                {
                    self.ambient_accent = new_accent;
                }
            }
            AppMessage::WaveformLoaded(track_id, wf) => {
                self.waveforms.insert(track_id, wf);
            }
            AppMessage::StreamResolved {
                track_id,
                title,
                duration_sec,
                result,
            } => {
                let is_current = self.current_track.as_ref().map(|t| t.id) == Some(track_id);
                if !is_current {
                    return;
                }
                match result {
                    Ok(url) => {
                        self.audio.load(url, title, duration_sec);
                    }
                    Err(err) => {
                        self.player.status = PlaybackStatus::Stopped;
                        self.player.error = Some(err.clone());
                        self.show_toast(err, true);
                    }
                }
            }
            AppMessage::Audio(event) => match event {
                AudioEvent::Snapshot(snap) => {
                    if let Some(err) = &snap.error
                        && self.player.error.as_deref() != Some(err.as_str())
                    {
                        self.show_toast(err.clone(), true);
                    }
                    self.player = snap;
                }
                AudioEvent::TrackEnded => {
                    self.play_next();
                }
            },
        }
    }

    fn show_toast(&mut self, text: impl Into<String>, is_error: bool) {
        self.toast = Some(Toast {
            text: text.into(),
            is_error,
        });
    }

    fn request_artwork(&mut self, track: &Track) {
        if let Some(url) = track.display_artwork() {
            self.request_artwork_url(url);
        }
    }

    fn request_artwork_url(&mut self, url: String) {
        if !self.artwork_cache.begin_fetch(&url) {
            return;
        }
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let decoded = fetch_and_decode(&url).await;
            let _ = tx.send(AppMessage::ArtworkLoaded(url, decoded));
        });
    }

    fn ensure_waveform(&mut self, track: &Track) {
        if self.waveforms.contains_key(&track.id) {
            return;
        }
        let fallback = WaveformData::synthetic(track.id, WAVEFORM_BARS);
        self.waveforms.insert(track.id, fallback);
        let Some(url) = track.waveform_url.clone() else {
            return;
        };
        let track_id = track.id;
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let wf = fetch_waveform(&url, track_id, WAVEFORM_BARS).await;
            let _ = tx.send(AppMessage::WaveformLoaded(track_id, wf));
        });
    }

    fn waveform_samples(&self, track_id: u64, bars: usize) -> Vec<f32> {
        if let Some(wf) = self.waveforms.get(&track_id)
            && !wf.samples.is_empty()
        {
            if wf.samples.len() == bars {
                return wf.samples.clone();
            }
            return WaveformData::from_raw_samples(&wf.samples, bars).samples;
        }
        WaveformData::synthetic(track_id, bars).samples
    }

    fn artwork_for(&mut self, track: &Track) -> Option<CachedArtwork> {
        let url = track.display_artwork()?;
        self.artwork_cache.get(&url)
    }

    fn artwork_by_url(&mut self, url: Option<String>) -> Option<CachedArtwork> {
        let u = url?;
        self.artwork_cache.get(&u)
    }

    fn play_track_from_list(&mut self, list: Vec<Track>, index: usize) {
        if index >= list.len() {
            return;
        }
        self.queue = list;
        self.play_queue_index(index);
    }

    fn seek_track(&mut self, track: Track, list: Vec<Track>, index: usize, ratio: f32) {
        let clamped = ratio.clamp(0.0, 1.0);
        let is_current = self.current_track.as_ref().map(|t| t.id) == Some(track.id);
        let duration = (track.duration_ms / 1000) as f64;
        if is_current {
            let target = clamped as f64 * self.player.duration_sec.max(duration);
            if track.is_demo {
                self.player.position_sec = target;
                self.player.duration_sec = self.player.duration_sec.max(duration);
                self.player.status = PlaybackStatus::Playing;
            } else {
                self.audio.seek_to(target);
            }
        } else {
            self.play_track_from_list(list, index);
            if track.is_demo {
                self.player.position_sec = clamped as f64 * duration;
                self.player.status = PlaybackStatus::Playing;
            } else if duration > 0.0 {
                self.audio.seek_to(clamped as f64 * duration);
            }
        }
    }

    fn seek_callback(
        &self,
        cx: &mut Context<Self>,
        track: Track,
        list: Vec<Track>,
        index: usize,
    ) -> SeekCallback {
        let weak = cx.entity().downgrade();
        Rc::new(move |ratio, _window, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.seek_track(track.clone(), list.clone(), index, ratio);
                cx.notify();
            });
        })
    }

    fn play_queue_index(&mut self, index: usize) {
        let Some(track) = self.queue.get(index).cloned() else {
            return;
        };
        self.current_index = Some(index);
        self.current_track = Some(track.clone());
        self.request_artwork(&track);
        self.ensure_waveform(&track);

        if let Some(art) = self.artwork_for(&track) {
            self.ambient_accent = art.accent;
        } else {
            self.ambient_accent = placeholder_accent_for(track.id);
        }

        if track.is_demo {
            self.player.status = PlaybackStatus::Paused;
            self.player.position_sec = 42.0;
            self.player.duration_sec = (track.duration_ms / 1000) as f64;
            self.player.error = None;
            self.show_toast(
                "Preview track selected: connect SoundCloud to stream audio",
                false,
            );
            return;
        }

        self.player.status = PlaybackStatus::Loading;
        self.player.position_sec = 0.0;
        self.player.duration_sec = (track.duration_ms / 1000) as f64;
        self.player.error = None;

        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        let track_id = track.id;
        let title = format!("{} - {}", track.user.username, track.title);
        let duration_sec = (track.duration_ms / 1000) as f64;
        self.rt.spawn(async move {
            let result = client
                .resolve_stream_url(&track)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::StreamResolved {
                track_id,
                title,
                duration_sec,
                result,
            });
        });
    }

    fn toggle_play_pause(&mut self) {
        let Some(track) = self.current_track.clone() else {
            if !self.queue.is_empty() {
                self.play_queue_index(0);
            } else if !self.discover_tracks.is_empty() {
                self.play_track_from_list(self.discover_tracks.clone(), 0);
            }
            return;
        };
        if track.is_demo {
            self.player.status = if self.player.status == PlaybackStatus::Playing {
                PlaybackStatus::Paused
            } else {
                PlaybackStatus::Playing
            };
            self.show_toast(
                "Audio playback requires live SoundCloud tracks & mpv",
                false,
            );
            return;
        }
        if self.player.status == PlaybackStatus::Stopped {
            if let Some(idx) = self.current_index {
                self.play_queue_index(idx);
            }
            return;
        }
        self.audio.toggle_pause();
    }

    fn play_next(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        if self.repeat
            && let Some(idx) = self.current_index
        {
            if self.current_track.as_ref().map(|t| t.is_demo).unwrap_or(false) {
                self.player.position_sec = 0.0;
                self.player.status = PlaybackStatus::Playing;
            } else {
                self.play_queue_index(idx);
            }
            return;
        }
        if self.shuffle && self.queue.len() > 1 {
            let cur = self.current_index.unwrap_or(0);
            let seed = self
                .current_track
                .as_ref()
                .map(|t| t.id)
                .unwrap_or(1)
                .wrapping_add(self.player.position_sec.to_bits());
            let mut next = (seed as usize) % self.queue.len();
            if next == cur {
                next = (cur + 1) % self.queue.len();
            }
            self.play_queue_index(next);
            return;
        }
        let next = self
            .current_index
            .map(|i| (i + 1) % self.queue.len())
            .unwrap_or(0);
        self.play_queue_index(next);
    }

    fn play_prev(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        if self.player.position_sec > 4.0 {
            if self.current_track.as_ref().map(|t| t.is_demo).unwrap_or(false) {
                self.player.position_sec = 0.0;
            } else {
                self.audio.seek_to(0.0);
            }
            return;
        }
        let prev = self
            .current_index
            .map(|i| if i == 0 { self.queue.len() - 1 } else { i - 1 })
            .unwrap_or(0);
        self.play_queue_index(prev);
    }

    fn toggle_like(&mut self, track: &Track) {
        let was_liked = self.liked_ids.contains(&track.id);
        let desired_liked = !was_liked;
        if was_liked {
            self.liked_ids.remove(&track.id);
            self.likes.retain(|t| t.id != track.id);
            self.show_toast(format!("Removed \"{}\" from likes", track.title), false);
        } else {
            self.liked_ids.insert(track.id);
            if !self.likes.iter().any(|t| t.id == track.id) {
                self.likes.insert(0, track.clone());
            }
            self.show_toast(format!("Saved \"{}\" to likes", track.title), false);
        }

        if self.auth.authenticated && !track.is_demo {
            let client = self.client.clone();
            let tx = self.msg_tx.clone();
            let user_id = self.auth.user_id;
            let track_clone = track.clone();
            self.rt.spawn(async move {
                let result = client
                    .set_track_liked(user_id, track_clone.id, desired_liked)
                    .await
                    .map_err(|e| e.to_string());
                if let Some(tokens) = client.take_refreshed_tokens().await {
                    let _ = tx.send(AppMessage::TokensRefreshed(tokens));
                }
                let _ = tx.send(AppMessage::LikeSynced {
                    track: track_clone,
                    desired_liked,
                    result,
                });
            });
        }
    }

    fn add_to_queue(&mut self, track: Track) {
        if !self.queue.iter().any(|t| t.id == track.id) {
            self.queue.push(track.clone());
        }
        self.show_toast(format!("Queued \"{}\"", track.title), false);
    }

    fn run_search(&mut self) {
        let query = self.search_query.trim().to_string();
        if query.is_empty() {
            return;
        }
        self.navigate_to(NavTab::Search, None, true);
        self.loading_search = true;
        self.config.recent_searches.retain(|q| q != &query);
        self.config.recent_searches.insert(0, query.clone());
        self.config.recent_searches.truncate(6);
        let _ = save_config(&self.config);

        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let res = client
                .search_tracks(&query, 24)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::SearchLoaded(query, res));
        });
    }

    fn refresh_likes(&mut self) {
        if !self.auth.authenticated && self.config.oauth_token.is_none() {
            return;
        }
        self.loading_likes = true;
        self.likes_next_href = None;
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let result = client.fetch_likes_page(None, 50).await.map_err(|e| e.to_string());
            if let Some(tokens) = client.take_refreshed_tokens().await {
                let _ = tx.send(AppMessage::TokensRefreshed(tokens));
            }
            let _ = tx.send(AppMessage::LikesLoaded {
                append: false,
                result,
            });
        });
    }

    fn load_more_likes(&mut self) {
        let Some(next) = self.likes_next_href.clone() else {
            return;
        };
        if self.loading_more_likes {
            return;
        }
        self.loading_more_likes = true;
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let result = client
                .fetch_likes_page(Some(&next), 50)
                .await
                .map_err(|e| e.to_string());
            if let Some(tokens) = client.take_refreshed_tokens().await {
                let _ = tx.send(AppMessage::TokensRefreshed(tokens));
            }
            let _ = tx.send(AppMessage::LikesLoaded {
                append: true,
                result,
            });
        });
    }

    fn refresh_playlists(&mut self) {
        if !self.auth.authenticated && self.config.oauth_token.is_none() {
            return;
        }
        self.loading_playlists = true;
        self.playlists_next_href = None;
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let result = client
                .fetch_playlists_page(None, 30)
                .await
                .map_err(|e| e.to_string());
            if let Some(tokens) = client.take_refreshed_tokens().await {
                let _ = tx.send(AppMessage::TokensRefreshed(tokens));
            }
            let _ = tx.send(AppMessage::PlaylistsLoaded {
                append: false,
                result,
            });
        });
    }

    fn load_more_playlists(&mut self) {
        let Some(next) = self.playlists_next_href.clone() else {
            return;
        };
        if self.loading_more_playlists {
            return;
        }
        self.loading_more_playlists = true;
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let result = client
                .fetch_playlists_page(Some(&next), 30)
                .await
                .map_err(|e| e.to_string());
            if let Some(tokens) = client.take_refreshed_tokens().await {
                let _ = tx.send(AppMessage::TokensRefreshed(tokens));
            }
            let _ = tx.send(AppMessage::PlaylistsLoaded {
                append: true,
                result,
            });
        });
    }

    fn save_credentials(&mut self) {
        let cid = Some(self.client_id_input.trim().to_string()).filter(|s| !s.is_empty());
        let raw_tok = self.oauth_token_input.trim();
        let tok = if raw_tok.is_empty() {
            None
        } else {
            let cleaned = browser_session::clean_oauth_token(raw_tok)
                .unwrap_or_else(|| raw_tok.to_string());
            self.oauth_token_input = cleaned.clone();
            Some(cleaned)
        };
        let mode = if tok.is_some() {
            AuthMode::ApiV2Token
        } else {
            AuthMode::None
        };
        self.config.client_id = cid.clone();
        self.config.oauth_token = tok.clone();
        self.config.auth_mode = mode;
        self.config.oauth_refresh_token = None;
        self.config.oauth_expires_at = None;
        if let Err(err) = save_config(&self.config) {
            self.show_toast(format!("Failed to save config: {err}"), true);
            return;
        }
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        let oauth_cid = self.config.oauth_client_id.clone();
        let oauth_sec = self.config.oauth_client_secret.clone();
        self.rt.spawn(async move {
            client
                .update_credentials(cid, tok, mode, oauth_cid, oauth_sec, None, None)
                .await;
            let _ = tx.send(AppMessage::CredentialsSaved);
        });
        self.show_toast("Credentials saved and refreshing session", false);
    }

    fn import_browser_session(&mut self) {
        if self.importing_browser {
            return;
        }
        self.importing_browser = true;
        self.show_toast("Scanning local browsers for soundcloud.com session...", false);
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let res = tokio::task::spawn_blocking(browser_session::import_from_browsers)
                .await
                .map_err(|e| e.to_string())
                .and_then(|inner| inner.map_err(|e| e.to_string()));
            let _ = tx.send(AppMessage::BrowserSessionImported(res));
        });
    }

    fn paste_and_connect(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            self.show_toast("Clipboard is empty", true);
            return;
        };
        let Some(token) = browser_session::clean_oauth_token(&text) else {
            self.show_toast(
                "Clipboard does not contain a valid oauth_token cookie value",
                true,
            );
            return;
        };
        self.oauth_token_input = token;
        self.save_credentials();
    }

    fn start_oauth_login(&mut self) {
        if self.oauth_in_progress {
            return;
        }
        let oauth_cid = self.oauth_client_id_input.trim().to_string();
        if oauth_cid.is_empty() {
            self.show_toast("Enter your SoundCloud OAuth Client ID first", true);
            return;
        }
        let oauth_secret = Some(self.oauth_client_secret_input.trim().to_string())
            .filter(|s| !s.is_empty());
        let redirect_uri = {
            let trimmed = self.oauth_redirect_uri_input.trim();
            if trimmed.is_empty() {
                "http://127.0.0.1:42069/callback".to_string()
            } else {
                trimmed.to_string()
            }
        };
        self.config.oauth_client_id = Some(oauth_cid.clone());
        self.config.oauth_client_secret = oauth_secret.clone();
        self.config.oauth_redirect_uri = redirect_uri.clone();
        let _ = save_config(&self.config);

        let (cancel_tx, cancel_rx) = oneshot::channel();
        self.oauth_cancel_tx = Some(cancel_tx);
        self.oauth_in_progress = true;
        self.show_toast("Opening browser for SoundCloud / Google sign-in...", false);

        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let res = client
                .run_oauth_pkce_login(&oauth_cid, oauth_secret.as_deref(), &redirect_uri, cancel_rx)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::OAuthLoginFinished(res));
        });
    }

    fn cancel_oauth_login(&mut self) {
        if let Some(tx) = self.oauth_cancel_tx.take() {
            let _ = tx.send(());
        }
        self.oauth_in_progress = false;
        self.show_toast("Sign-in cancelled", false);
    }

    fn sign_out(&mut self) {
        self.oauth_token_input.clear();
        self.config.oauth_token = None;
        self.config.auth_mode = AuthMode::None;
        self.config.oauth_refresh_token = None;
        self.config.oauth_expires_at = None;
        let _ = save_config(&self.config);
        self.likes.clear();
        self.liked_ids.clear();
        self.likes_next_href = None;
        self.playlists_next_href = None;
        self.stream_tracks = self.discover_tracks.clone();

        let cid = self.config.client_id.clone();
        let oauth_cid = self.config.oauth_client_id.clone();
        let oauth_sec = self.config.oauth_client_secret.clone();
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            client
                .update_credentials(cid, None, AuthMode::None, oauth_cid, oauth_sec, None, None)
                .await;
            let _ = tx.send(AppMessage::CredentialsSaved);
        });
        self.show_toast("Signed out", false);
    }

    fn discover_client_id(&mut self) {
        self.discovering_cid = true;
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let res = client.discover_client_id().await.map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::ClientIdDiscovered(res));
        });
    }

    fn set_volume(&mut self, value: f32) {
        let vol = value.clamp(0.0, 1.0);
        self.player.volume = vol;
        self.player.muted = false;
        self.config.volume = vol;
        self.audio.set_volume(vol);
        let _ = save_config(&self.config);
    }

    fn toggle_dynamic_rim(&mut self) {
        self.config.dynamic_rim = !self.config.dynamic_rim;
        let _ = save_config(&self.config);
        self.show_toast(
            if self.config.dynamic_rim {
                "Dynamic artwork rim enabled"
            } else {
                "Locked to SoundCloud orange rim"
            },
            false,
        );
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let mods = &event.keystroke.modifiers;

        if mods.control && key.eq_ignore_ascii_case("k") {
            self.navigate_to(NavTab::Search, None, true);
            self.active_input = ActiveInput::Search;
            self.input_select_all = false;
            self.focus_handle.focus(window, cx);
            cx.notify();
            return;
        }

        if mods.control && key.eq_ignore_ascii_case("a") && self.active_input != ActiveInput::None {
            self.input_select_all = true;
            cx.notify();
            return;
        }

        if mods.control && key.eq_ignore_ascii_case("c") && self.active_input != ActiveInput::None {
            let text = self.active_input_mut().clone();
            if !text.is_empty() {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            return;
        }

        if mods.control && key.eq_ignore_ascii_case("v") && self.active_input != ActiveInput::None {
            if let Some(item) = cx.read_from_clipboard()
                && let Some(text) = item.text()
            {
                let cleaned = text.replace(['\r', '\n'], "");
                if self.input_select_all {
                    self.active_input_mut().clear();
                    self.input_select_all = false;
                }
                self.active_input_mut().push_str(&cleaned);
                cx.notify();
            }
            return;
        }

        if self.active_input != ActiveInput::None {
            match key {
                "escape" => {
                    self.active_input = ActiveInput::None;
                    self.input_select_all = false;
                }
                "enter" => {
                    self.input_select_all = false;
                    match self.active_input {
                        ActiveInput::Search => self.run_search(),
                        ActiveInput::ClientId | ActiveInput::OAuthToken => self.save_credentials(),
                        ActiveInput::OAuthClientId
                        | ActiveInput::OAuthClientSecret
                        | ActiveInput::OAuthRedirectUri => self.start_oauth_login(),
                        ActiveInput::None => {}
                    }
                }
                "backspace" => {
                    if self.input_select_all {
                        self.active_input_mut().clear();
                        self.input_select_all = false;
                    } else if mods.control {
                        let s = self.active_input_mut();
                        while s.ends_with(' ') {
                            s.pop();
                        }
                        while let Some(c) = s.chars().last() {
                            if c == ' ' || c == '/' || c == ':' || c == '-' {
                                break;
                            }
                            s.pop();
                        }
                    } else {
                        self.active_input_mut().pop();
                    }
                }
                "space" => {
                    if self.input_select_all {
                        self.active_input_mut().clear();
                        self.input_select_all = false;
                    }
                    self.active_input_mut().push(' ');
                }
                _ => {
                    if !mods.control && !mods.alt {
                        let ch_opt = event
                            .keystroke
                            .key_char
                            .as_deref()
                            .or_else(|| (key.chars().count() == 1).then_some(key));
                        if let Some(ch) = ch_opt {
                            if self.input_select_all {
                                self.active_input_mut().clear();
                                self.input_select_all = false;
                            }
                            self.active_input_mut().push_str(ch);
                        }
                    }
                }
            }
            cx.notify();
            return;
        }

        match key {
            "space" => {
                self.toggle_play_pause();
                cx.notify();
            }
            "right" => {
                if let Some(track) = &self.current_track {
                    let target = (self.player.position_sec + 5.0).min(self.player.duration_sec);
                    if track.is_demo {
                        self.player.position_sec = target;
                    } else {
                        self.audio.seek_to(target);
                    }
                    cx.notify();
                }
            }
            "left" => {
                if let Some(track) = &self.current_track {
                    let target = (self.player.position_sec - 5.0).max(0.0);
                    if track.is_demo {
                        self.player.position_sec = target;
                    } else {
                        self.audio.seek_to(target);
                    }
                    cx.notify();
                }
            }
            "up" => {
                self.set_volume(self.player.volume + 0.05);
                cx.notify();
            }
            "down" => {
                self.set_volume(self.player.volume - 0.05);
                cx.notify();
            }
            "/" => {
                self.navigate_to(NavTab::Search, None, true);
                self.active_input = ActiveInput::Search;
                self.input_select_all = false;
                cx.notify();
            }
            "q" | "Q" => {
                self.inspector_open = !self.inspector_open;
                cx.notify();
            }
            "l" | "L" => {
                if let Some(track) = self.current_track.clone() {
                    self.toggle_like(&track);
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    fn active_input_mut(&mut self) -> &mut String {
        match self.active_input {
            ActiveInput::Search => &mut self.search_query,
            ActiveInput::ClientId => &mut self.client_id_input,
            ActiveInput::OAuthToken => &mut self.oauth_token_input,
            ActiveInput::OAuthClientId => &mut self.oauth_client_id_input,
            ActiveInput::OAuthClientSecret => &mut self.oauth_client_secret_input,
            ActiveInput::OAuthRedirectUri => &mut self.oauth_redirect_uri_input,
            ActiveInput::None => &mut self.search_query,
        }
    }

    fn render_segmented_tab(
        id: impl Into<SharedString>,
        label: &'static str,
        active: bool,
    ) -> gpui::Stateful<Div> {
        let base = div()
            .id(id.into())
            .px(px(12.0))
            .py(px(5.0))
            .rounded(px(7.0))
            .text_size(px(12.5))
            .font_weight(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(if active {
                Theme::text_primary()
            } else {
                Theme::text_secondary()
            })
            .border_1()
            .cursor_pointer();

        if active {
            base.bg(linear_gradient(
                180.0,
                linear_color_stop(Theme::bg_prism_top(), 0.0),
                linear_color_stop(Theme::bg_slab_top(), 1.0),
            ))
            .border_color(Theme::hairline_strong())
        } else {
            base.border_color(Theme::with_alpha(Theme::text_primary(), 0.0))
                .hover(|s| s.text_color(Theme::text_primary()))
        }
        .child(label)
    }

    fn render_sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let nav_items = [
            (NavTab::Discover, "◈", "Discover"),
            (NavTab::Playlists, "☰", "Playlists"),
            (NavTab::Likes, "♥", "Likes"),
            (NavTab::Search, "⌕", "Search"),
            (NavTab::Settings, "⚙", "Settings"),
        ];
        let active_tab = self.active_tab;
        let playlists = self.playlists.clone();
        let selected_pl_id = self.selected_playlist.as_ref().map(|p| p.id);
        let account_name = self
            .auth
            .username
            .clone()
            .unwrap_or_else(|| "Guest session".to_string());
        let account_initial = account_name
            .chars()
            .next()
            .map(|c| c.to_ascii_uppercase().to_string())
            .unwrap_or_else(|| "G".to_string());
        let account_sub = if self.auth.authenticated {
            match self.auth.auth_mode {
                AuthMode::OfficialOAuth21 => "OAuth 2.1 · Connected".to_string(),
                AuthMode::ApiV2Token => "api-v2 · Connected".to_string(),
                AuthMode::None => self.auth.mode_label.clone(),
            }
        } else {
            self.auth.mode_label.clone()
        };

        div()
            .w(px(252.0))
            .flex_shrink_0()
            .h_full()
            .bg(Theme::bg_rail())
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(56.0))
                    .flex_shrink_0()
                    .px(px(18.0))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .id("brand-home")
                            .flex()
                            .items_center()
                            .gap(px(11.0))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.navigate_to(NavTab::Discover, None, true);
                                cx.notify();
                            }))
                            .child(brand_mark())
                            .child(
                                div()
                                    .text_size(px(17.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(Theme::text_primary())
                                    .child("Soundrust"),
                            ),
                    ),
            )
            .child(hairline_h())
            .child(
                div()
                    .id("sidebar-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(12.0))
                    .pt(px(16.0))
                    .pb(px(112.0))
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .child(
                        obsidian_well()
                            .id("quick-search-btn")
                            .h(px(38.0))
                            .px(px(12.0))
                            .rounded(px(10.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .cursor_pointer()
                            .hover(|s| s.border_color(Theme::hairline_strong()))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.navigate_to(NavTab::Search, None, true);
                                this.active_input = ActiveInput::Search;
                                this.focus_handle.focus(window, cx);
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .text_size(px(13.0))
                                    .text_color(Theme::text_secondary())
                                    .child("⌕")
                                    .child("Quick search"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(Theme::text_muted())
                                    .child("Ctrl+K"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .children(nav_items.into_iter().map(|(tab, icon, label)| {
                                let is_active = active_tab == tab;
                                let count = match tab {
                                    NavTab::Playlists if !self.playlists.is_empty() => {
                                        Some(self.playlists.len().to_string())
                                    }
                                    NavTab::Likes if !self.likes.is_empty() => {
                                        Some(self.likes.len().to_string())
                                    }
                                    _ => None,
                                };

                                div()
                                    .id(SharedString::from(format!("nav-{label}")))
                                    .relative()
                                    .h(px(38.0))
                                    .px(px(12.0))
                                    .rounded(px(10.0))
                                    .overflow_hidden()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .border_1()
                                    .cursor_pointer()
                                    .when(is_active, |el| {
                                        el.bg(linear_gradient(
                                            180.0,
                                            linear_color_stop(Theme::bg_row_active_top(), 0.0),
                                            linear_color_stop(Theme::bg_row_active_bot(), 1.0),
                                        ))
                                        .border_color(Theme::hairline_strong())
                                    })
                                    .when(!is_active, |el| {
                                        el.border_color(Theme::with_alpha(
                                            Theme::text_primary(),
                                            0.0,
                                        ))
                                        .hover(|s| s.bg(Theme::bg_hover()))
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.navigate_to(tab, None, true);
                                        cx.notify();
                                    }))
                                    .when(is_active, |el| {
                                        el.child(
                                            div()
                                                .absolute()
                                                .left_0()
                                                .top(px(8.0))
                                                .bottom(px(8.0))
                                                .w(px(2.5))
                                                .rounded_r(px(3.0))
                                                .bg(Theme::sc_orange()),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(11.0))
                                            .child(
                                                div()
                                                    .w(px(18.0))
                                                    .flex()
                                                    .justify_center()
                                                    .text_size(px(14.0))
                                                    .text_color(if is_active {
                                                        Theme::sc_orange()
                                                    } else {
                                                        Theme::text_secondary()
                                                    })
                                                    .child(icon),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(14.0))
                                                    .font_weight(if is_active {
                                                        FontWeight::SEMIBOLD
                                                    } else {
                                                        FontWeight::MEDIUM
                                                    })
                                                    .text_color(if is_active {
                                                        Theme::text_primary()
                                                    } else {
                                                        Theme::text_secondary()
                                                    })
                                                    .child(label),
                                            ),
                                    )
                                    .when_some(count, |el, c| {
                                        el.child(
                                            div()
                                                .text_size(px(12.5))
                                                .text_color(Theme::text_muted())
                                                .child(c),
                                        )
                                    })
                            })),
                    )
                    .child(hairline_h())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .px(px(8.0))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Theme::text_secondary())
                                            .child("Your sets"),
                                    )
                                    .child(
                                        obsidian_icon_btn("sidebar-refresh-pl", "↻", false)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.refresh_playlists();
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .children(playlists.into_iter().map(|pl| {
                                        let is_active = active_tab == NavTab::Playlists
                                            && selected_pl_id == Some(pl.id);
                                        let art = self
                                            .artwork_by_url(pl.display_artwork())
                                            .map(|a| a.image);
                                        let pl_id = pl.id;
                                        let meta = format!(
                                            "{} tracks · {}",
                                            pl.track_count,
                                            pl.format_total_duration()
                                        );

                                        div()
                                            .id(SharedString::from(format!("rail-pl-{pl_id}")))
                                            .px(px(8.0))
                                            .py(px(7.0))
                                            .rounded(px(10.0))
                                            .border_1()
                                            .flex()
                                            .items_center()
                                            .gap(px(10.0))
                                            .cursor_pointer()
                                            .when(is_active, |el| {
                                                el.bg(linear_gradient(
                                                    180.0,
                                                    linear_color_stop(
                                                        Theme::bg_row_active_top(),
                                                        0.0,
                                                    ),
                                                    linear_color_stop(
                                                        Theme::bg_row_active_bot(),
                                                        1.0,
                                                    ),
                                                ))
                                                .border_color(Theme::hairline_strong())
                                            })
                                            .when(!is_active, |el| {
                                                el.border_color(Theme::with_alpha(
                                                    Theme::text_primary(),
                                                    0.0,
                                                ))
                                                .hover(|s| s.bg(Theme::bg_hover()))
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.navigate_to(
                                                    NavTab::Playlists,
                                                    Some(pl_id),
                                                    true,
                                                );
                                                cx.notify();
                                            }))
                                            .child(cover_art(art, pl_id, 30.0, 7.0))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .flex()
                                                    .flex_col()
                                                    .child(
                                                        div()
                                                            .text_size(px(13.0))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(Theme::text_primary())
                                                            .truncate()
                                                            .child(pl.title),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(11.5))
                                                            .text_color(Theme::text_muted())
                                                            .truncate()
                                                            .child(meta),
                                                    ),
                                            )
                                    })),
                            ),
                    ),
            )
            .child(hairline_h())
            .child(
                div()
                    .id("sidebar-account")
                    .px(px(14.0))
                    .py(px(12.0))
                    .bg(Theme::bg_rail())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(Theme::bg_hover()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.navigate_to(NavTab::Settings, None, true);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .min_w_0()
                            .child(
                                div()
                                    .w(px(32.0))
                                    .h(px(32.0))
                                    .flex_shrink_0()
                                    .rounded_full()
                                    .bg(linear_gradient(
                                        135.0,
                                        linear_color_stop(Theme::bg_prism_top(), 0.0),
                                        linear_color_stop(Theme::bg_slab_bot(), 1.0),
                                    ))
                                    .border_1()
                                    .border_color(Theme::hairline_strong())
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(Theme::text_primary())
                                    .child(account_initial),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Theme::text_primary())
                                            .truncate()
                                            .child(account_name),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(Theme::text_muted())
                                            .truncate()
                                            .child(account_sub),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(14.0))
                            .text_color(Theme::text_muted())
                            .child("⋯"),
                    ),
            )
    }

    fn render_top_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let can_back = self.nav_history_idx > 0;
        let can_fwd = self.nav_history_idx + 1 < self.nav_history.len();

        let breadcrumb = match self.active_tab {
            NavTab::Discover => div()
                .text_size(px(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(Theme::text_primary())
                .child("Discover")
                .into_any_element(),
            NavTab::Playlists => {
                if let Some(pl) = &self.selected_playlist {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("bc-playlists-link")
                                .text_size(px(13.5))
                                .text_color(Theme::text_secondary())
                                .cursor_pointer()
                                .hover(|s| s.text_color(Theme::text_primary()))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.navigate_to(NavTab::Playlists, None, true);
                                    cx.notify();
                                }))
                                .child("Playlists"),
                        )
                        .child(
                            div()
                                .text_size(px(13.5))
                                .text_color(Theme::text_muted())
                                .child("/"),
                        )
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(Theme::text_primary())
                                .truncate()
                                .child(pl.title.clone()),
                        )
                        .into_any_element()
                } else {
                    div()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Theme::text_primary())
                        .child("Playlists")
                        .into_any_element()
                }
            }
            NavTab::Likes => div()
                .text_size(px(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(Theme::text_primary())
                .child("Likes")
                .into_any_element(),
            NavTab::Search => div()
                .text_size(px(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(Theme::text_primary())
                .child("Search")
                .into_any_element(),
            NavTab::Queue => div()
                .text_size(px(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(Theme::text_primary())
                .child("Queue")
                .into_any_element(),
            NavTab::Settings => div()
                .text_size(px(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(Theme::text_primary())
                .child("Settings")
                .into_any_element(),
        };

        let center_control = if self.active_tab == NavTab::Discover {
            let dt = self.discover_tab;
            Some(
                obsidian_well()
                    .p(px(3.0))
                    .rounded(px(10.0))
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .child(
                        Self::render_segmented_tab("dtab-stream", "Stream", dt == DiscoverTab::Stream)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.discover_tab = DiscoverTab::Stream;
                                cx.notify();
                            })),
                    )
                    .child(
                        Self::render_segmented_tab("dtab-charts", "Charts", dt == DiscoverTab::Charts)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.discover_tab = DiscoverTab::Charts;
                                cx.notify();
                            })),
                    )
                    .child(
                        Self::render_segmented_tab("dtab-sets", "Sets", dt == DiscoverTab::Sets)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.discover_tab = DiscoverTab::Sets;
                                cx.notify();
                            })),
                    ),
            )
        } else {
            None
        };

        div()
            .h(px(56.0))
            .flex_shrink_0()
            .px(px(24.0))
            .bg(Theme::bg_canvas())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                obsidian_icon_btn("nav-back", "‹", false)
                                    .when(!can_back, |el| el.opacity(0.45))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.navigate_back();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                obsidian_icon_btn("nav-fwd", "›", false)
                                    .when(!can_fwd, |el| el.opacity(0.45))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.navigate_forward();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(breadcrumb),
            )
            .when_some(center_control, |el, ctrl| el.child(ctrl))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .flex_shrink_0()
                    .child(
                        obsidian_icon_btn("topbar-sync", "↻", self.loading_discover).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.bootstrap_sync();
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        div()
                            .id("topbar-queue-toggle")
                            .h(px(32.0))
                            .px(px(12.0))
                            .rounded(px(8.0))
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .border_1()
                            .cursor_pointer()
                            .when(self.inspector_open, |el| {
                                el.bg(linear_gradient(
                                    180.0,
                                    linear_color_stop(Theme::bg_prism_top(), 0.0),
                                    linear_color_stop(Theme::bg_slab_bot(), 1.0),
                                ))
                                .border_color(Theme::hairline_strong())
                                .text_color(Theme::text_primary())
                            })
                            .when(!self.inspector_open, |el| {
                                el.bg(Theme::bg_slab_bot())
                                    .border_color(Theme::hairline())
                                    .text_color(Theme::text_secondary())
                                    .hover(|s| {
                                        s.border_color(Theme::hairline_strong())
                                            .text_color(Theme::text_primary())
                                    })
                            })
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.inspector_open = !this.inspector_open;
                                cx.notify();
                            }))
                            .child("≡")
                            .child("Queue")
                            .child(
                                div()
                                    .text_color(Theme::text_muted())
                                    .child(self.queue.len().to_string()),
                            ),
                    ),
            )
    }

    fn render_content(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        match self.active_tab {
            NavTab::Discover => self.render_discover(cx).into_any_element(),
            NavTab::Search => self.render_search(cx).into_any_element(),
            NavTab::Likes => self.render_likes(cx).into_any_element(),
            NavTab::Playlists => self.render_playlists(cx).into_any_element(),
            NavTab::Queue => self.render_queue(cx).into_any_element(),
            NavTab::Settings => self.render_settings(cx).into_any_element(),
        }
    }

    fn render_playlist_grid(&mut self, playlists: &[Playlist], cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_wrap()
            .gap(px(16.0))
            .children(playlists.iter().map(|pl| {
                let art = self.artwork_by_url(pl.display_artwork()).map(|a| a.image);
                let pl_id = pl.id;
                let pl_meta = format!("{} · {} tracks", pl.user.username, pl.track_count);

                obsidian_slab()
                    .id(SharedString::from(format!("pl-card-{pl_id}")))
                    .w(px(196.0))
                    .p(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .cursor_pointer()
                    .hover(|s| s.border_color(Theme::hairline_prism()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.navigate_to(NavTab::Playlists, Some(pl_id), true);
                        cx.notify();
                    }))
                    .child(cover_art(art, pl_id, 170.0, 12.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(14.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_primary())
                                    .truncate()
                                    .child(pl.title.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(Theme::text_secondary())
                                    .truncate()
                                    .child(pl_meta),
                            ),
                    )
            }))
    }

    fn render_stream_rows(
        &mut self,
        prefix: &'static str,
        tracks: &[Track],
        cx: &mut Context<Self>,
    ) -> Div {
        let current_id = self.current_track.as_ref().map(|t| t.id);
        let is_playing_now = self.player.status == PlaybackStatus::Playing;
        let full_list = tracks.to_vec();

        div()
            .flex()
            .flex_col()
            .child(hairline_h())
            .children(tracks.iter().enumerate().map(|(idx, track)| {
                let is_active = current_id == Some(track.id);
                let is_liked = self.liked_ids.contains(&track.id);
                let art = self.artwork_for(track).map(|a| a.image);
                let samples = self.waveform_samples(track.id, STREAM_WAVE_BARS);
                let progress = if is_active && self.player.duration_sec > 0.0 {
                    (self.player.position_sec / self.player.duration_sec) as f32
                } else {
                    0.0
                };
                let seek_cb = self.seek_callback(cx, track.clone(), full_list.clone(), idx);
                let list_clone = full_list.clone();
                let list_clone_title = full_list.clone();
                let track_like = track.clone();
                let track_queue = track.clone();
                let genre = track
                    .genre
                    .clone()
                    .unwrap_or_else(|| "Electronic".to_string());
                let stats = format!("{} plays · {} likes", track.format_plays(), track.format_likes());

                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id(SharedString::from(format!("{prefix}-srow-{}-{idx}", track.id)))
                            .px(px(10.0))
                            .py(px(13.0))
                            .rounded(px(10.0))
                            .flex()
                            .items_center()
                            .gap(px(16.0))
                            .when(is_active, |el| {
                                el.bg(linear_gradient(
                                    180.0,
                                    linear_color_stop(Theme::bg_row_active_top(), 0.0),
                                    linear_color_stop(Theme::bg_row_active_bot(), 1.0),
                                ))
                            })
                            .when(!is_active, |el| el.hover(|s| s.bg(Theme::bg_hover())))
                            .child(
                                div()
                                    .id(SharedString::from(format!("{prefix}-art-{}-{idx}", track.id)))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if current_id == Some(list_clone[idx].id) {
                                            this.toggle_play_pause();
                                        } else {
                                            this.play_track_from_list(list_clone.clone(), idx);
                                        }
                                        cx.notify();
                                    }))
                                    .child(cover_art(art, track.id, 56.0, 10.0)),
                            )
                            .child(
                                div()
                                    .w(px(210.0))
                                    .flex_shrink_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .min_w_0()
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "{prefix}-title-{}-{idx}",
                                                track.id
                                            )))
                                            .text_size(px(14.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if is_active {
                                                Theme::sc_orange_bright()
                                            } else {
                                                Theme::text_primary()
                                            })
                                            .truncate()
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if current_id == Some(list_clone_title[idx].id) {
                                                    this.toggle_play_pause();
                                                } else {
                                                    this.play_track_from_list(
                                                        list_clone_title.clone(),
                                                        idx,
                                                    );
                                                }
                                                cx.notify();
                                            }))
                                            .child(track.title.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(Theme::text_secondary())
                                            .truncate()
                                            .child(format!("{} · {}", track.user.username, genre)),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(Theme::text_muted())
                                            .truncate()
                                            .child(if is_active && is_playing_now {
                                                format!("Playing · {}", stats)
                                            } else {
                                                stats
                                            }),
                                    ),
                            )
                            .child(
                                div().flex_1().min_w_0().child(mirrored_waveform(
                                    format!("{prefix}-wf-{}-{idx}", track.id),
                                    &samples,
                                    progress,
                                    38.0,
                                    1.5,
                                    Some(seek_cb),
                                )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .flex_shrink_0()
                                    .child(
                                        div()
                                            .w(px(42.0))
                                            .flex()
                                            .justify_end()
                                            .text_size(px(12.5))
                                            .text_color(Theme::text_secondary())
                                            .child(track.format_duration()),
                                    )
                                    .child(
                                        obsidian_icon_btn(
                                            SharedString::from(format!(
                                                "{prefix}-like-{}-{idx}",
                                                track.id
                                            )),
                                            if is_liked { "♥" } else { "♡" },
                                            is_liked,
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_like(&track_like);
                                            cx.notify();
                                        })),
                                    )
                                    .child(
                                        obsidian_icon_btn(
                                            SharedString::from(format!(
                                                "{prefix}-q-{}-{idx}",
                                                track.id
                                            )),
                                            "+",
                                            false,
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.add_to_queue(track_queue.clone());
                                            cx.notify();
                                        })),
                                    ),
                            ),
                    )
                    .child(hairline_h())
            }))
    }

    fn render_discover(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let rim = self.effective_rim_accent();
        let all_tracks = self.discover_tracks.clone();
        let featured = self
            .current_track
            .clone()
            .or_else(|| all_tracks.first().cloned());
        let stream_tracks = match self.discover_tab {
            DiscoverTab::Charts => {
                let mut sorted = all_tracks.clone();
                sorted.sort_by(|a, b| b.playback_count.cmp(&a.playback_count));
                sorted
            }
            _ => {
                if !self.stream_tracks.is_empty() {
                    self.stream_tracks.clone()
                } else {
                    all_tracks.clone()
                }
            }
        };
        let playlists = self.playlists.clone();
        let show_sets = self.discover_tab != DiscoverTab::Charts;
        let show_stream = self.discover_tab != DiscoverTab::Sets;

        div()
            .flex()
            .flex_col()
            .gap(px(28.0))
            .when_some(featured, |el, track| {
                let is_active = self.current_track.as_ref().map(|t| t.id) == Some(track.id);
                let is_playing = is_active && self.player.status == PlaybackStatus::Playing;
                let is_liked = self.liked_ids.contains(&track.id);
                let art = self.artwork_for(&track).map(|a| a.image);
                let samples = self.waveform_samples(track.id, WAVEFORM_BARS);
                let dur = if is_active {
                    self.player.duration_sec.max((track.duration_ms / 1000) as f64)
                } else {
                    (track.duration_ms / 1000) as f64
                };
                let pos = if is_active {
                    self.player.position_sec.clamp(0.0, dur.max(1.0))
                } else {
                    0.0
                };
                let progress = if dur > 0.0 {
                    (pos / dur).clamp(0.0, 1.0) as f32
                } else {
                    0.0
                };
                let featured_idx = all_tracks
                    .iter()
                    .position(|t| t.id == track.id)
                    .unwrap_or(0);
                let seek_cb =
                    self.seek_callback(cx, track.clone(), all_tracks.clone(), featured_idx);
                let list_for_play = all_tracks.clone();
                let track_like = track.clone();
                let track_queue = track.clone();
                let genre = track
                    .genre
                    .clone()
                    .unwrap_or_else(|| "Electronic".to_string());
                let meta = format!(
                    "{} · {} plays · {} likes",
                    genre,
                    track.format_plays(),
                    track.format_likes()
                );

                el.child(
                    obsidian_slab()
                        .flex()
                        .flex_col()
                        .child(specular_meniscus(rim, 18.0))
                        .child(
                            div()
                                .p(px(22.0))
                                .flex()
                                .items_stretch()
                                .gap(px(24.0))
                                .child(cover_art(art, track.id, 164.0, 14.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .justify_between()
                                        .gap(px(14.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_start()
                                                .justify_between()
                                                .gap(px(16.0))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(14.0))
                                                        .min_w_0()
                                                        .child(
                                                            play_orb(
                                                                "spotlight-play",
                                                                is_playing,
                                                                46.0,
                                                            )
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    if this
                                                                        .current_track
                                                                        .as_ref()
                                                                        .map(|t| t.id)
                                                                        == Some(
                                                                            list_for_play[featured_idx]
                                                                                .id,
                                                                        )
                                                                    {
                                                                        this.toggle_play_pause();
                                                                    } else {
                                                                        this.play_track_from_list(
                                                                            list_for_play.clone(),
                                                                            featured_idx,
                                                                        );
                                                                    }
                                                                    cx.notify();
                                                                },
                                                            )),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .flex()
                                                                .flex_col()
                                                                .gap(px(1.0))
                                                                .child(
                                                                    div()
                                                                        .text_size(px(13.0))
                                                                        .text_color(
                                                                            Theme::text_secondary(),
                                                                        )
                                                                        .truncate()
                                                                        .child(
                                                                            track
                                                                                .user
                                                                                .username
                                                                                .clone(),
                                                                        ),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .text_size(px(22.0))
                                                                        .font_weight(
                                                                            FontWeight::BOLD,
                                                                        )
                                                                        .text_color(
                                                                            Theme::text_primary(),
                                                                        )
                                                                        .truncate()
                                                                        .child(track.title.clone()),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .text_size(px(12.5))
                                                                        .text_color(
                                                                            Theme::text_muted(),
                                                                        )
                                                                        .truncate()
                                                                        .child(meta),
                                                                ),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(6.0))
                                                        .flex_shrink_0()
                                                        .child(
                                                            obsidian_icon_btn(
                                                                "spotlight-like",
                                                                if is_liked { "♥" } else { "♡" },
                                                                is_liked,
                                                            )
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.toggle_like(&track_like);
                                                                    cx.notify();
                                                                },
                                                            )),
                                                        )
                                                        .child(
                                                            obsidian_icon_btn(
                                                                "spotlight-add-q",
                                                                "+",
                                                                false,
                                                            )
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.add_to_queue(
                                                                        track_queue.clone(),
                                                                    );
                                                                    cx.notify();
                                                                },
                                                            )),
                                                        ),
                                                ),
                                        )
                                        .child(mirrored_waveform(
                                            "spotlight-wf",
                                            &samples,
                                            progress,
                                            64.0,
                                            2.0,
                                            Some(seek_cb),
                                        ))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(10.0))
                                                .child(hairline_h())
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .justify_between()
                                                        .text_size(px(12.5))
                                                        .child(
                                                            div()
                                                                .text_color(Theme::text_secondary())
                                                                .child(if track.is_demo {
                                                                    "Click anywhere along the waveform to scrub"
                                                                } else {
                                                                    "Live SoundCloud HLS waveform scrubbing"
                                                                }),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_color(Theme::text_muted())
                                                                .child(format!(
                                                                    "{} / {}",
                                                                    format_seconds(pos),
                                                                    format_seconds(dur)
                                                                )),
                                                        ),
                                                ),
                                        ),
                                ),
                        ),
                )
            })
            .when(show_sets && !playlists.is_empty(), |el| {
                let heading = if self.discover_tab == DiscoverTab::Sets {
                    "All SoundCloud sets"
                } else {
                    "Curated sets"
                };
                let slice = if self.discover_tab == DiscoverTab::Sets {
                    playlists.clone()
                } else {
                    playlists.iter().take(4).cloned().collect()
                };
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(14.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(20.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(Theme::text_primary())
                                        .child(heading),
                                )
                                .when(self.discover_tab != DiscoverTab::Sets, |h| {
                                    h.child(
                                        div()
                                            .id("view-all-sets")
                                            .text_size(px(13.0))
                                            .text_color(Theme::text_secondary())
                                            .cursor_pointer()
                                            .hover(|s| s.text_color(Theme::text_primary()))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.navigate_to(NavTab::Playlists, None, true);
                                                cx.notify();
                                            }))
                                            .child("View all sets"),
                                    )
                                }),
                        )
                        .child(self.render_playlist_grid(&slice, cx)),
                )
            })
            .when(show_stream, |el| {
                let heading = match self.discover_tab {
                    DiscoverTab::Charts => "Top trending tracks",
                    _ => {
                        if self.using_demo {
                            "Preview stream"
                        } else {
                            "Fresh in your stream"
                        }
                    }
                };
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(20.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(Theme::text_primary())
                                        .child(heading),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(Theme::text_muted())
                                        .child(format!("{} tracks", stream_tracks.len())),
                                ),
                        )
                        .child(self.render_stream_rows("discover", &stream_tracks, cx)),
                )
            })
    }

    fn render_playlists(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(pl) = self.selected_playlist.clone() {
            let rim = self.effective_rim_accent();
            let art = self.artwork_by_url(pl.display_artwork()).map(|a| a.image);
            let tracks = pl.tracks.clone();
            let current_id = self.current_track.as_ref().map(|t| t.id);
            let is_playing_set = self.player.status == PlaybackStatus::Playing
                && current_id
                    .map(|cid| tracks.iter().any(|t| t.id == cid))
                    .unwrap_or(false);
            let tracks_for_play = tracks.clone();
            let tracks_for_shuffle = tracks.clone();

            return div()
                .flex()
                .flex_col()
                .gap(px(26.0))
                .child(
                    obsidian_slab()
                        .flex()
                        .flex_col()
                        .child(specular_meniscus(rim, 18.0))
                        .child(
                            div()
                                .p(px(26.0))
                                .flex()
                                .items_end()
                                .gap(px(26.0))
                                .child(cover_art(art, pl.id, 176.0, 14.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .text_size(px(28.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(Theme::text_primary())
                                                .truncate()
                                                .child(pl.title.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(13.5))
                                                .text_color(Theme::text_secondary())
                                                .child(if self.loading_playlist_detail {
                                                    format!(
                                                        "Curated by {} · Loading full tracklist ({}/{})...",
                                                        pl.user.username,
                                                        tracks.len(),
                                                        pl.track_count
                                                    )
                                                } else {
                                                    format!(
                                                        "Curated by {} · {} tracks · {}",
                                                        pl.user.username,
                                                        pl.track_count.max(tracks.len()),
                                                        pl.format_total_duration()
                                                    )
                                                }),
                                        )
                                        .child(
                                            div()
                                                .pt(px(6.0))
                                                .flex()
                                                .items_center()
                                                .gap(px(10.0))
                                                .child(
                                                    primary_cta_btn(
                                                        "play-set-btn",
                                                        if is_playing_set {
                                                            "❚❚  Pause set"
                                                        } else {
                                                            "▶  Play set"
                                                        },
                                                    )
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            if tracks_for_play.is_empty() {
                                                                return;
                                                            }
                                                            if this
                                                                .current_track
                                                                .as_ref()
                                                                .map(|t| {
                                                                    tracks_for_play
                                                                        .iter()
                                                                        .any(|x| x.id == t.id)
                                                                })
                                                                .unwrap_or(false)
                                                            {
                                                                this.toggle_play_pause();
                                                            } else {
                                                                this.play_track_from_list(
                                                                    tracks_for_play.clone(),
                                                                    0,
                                                                );
                                                            }
                                                            cx.notify();
                                                        },
                                                    )),
                                                )
                                                .child(
                                                    obsidian_icon_btn("shuffle-set-btn", "⇄", self.shuffle)
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                if tracks_for_shuffle.is_empty() {
                                                                    return;
                                                                }
                                                                this.shuffle = true;
                                                                let mut shuffled =
                                                                    tracks_for_shuffle.clone();
                                                                let mut seed = uuid::Uuid::new_v4().as_u128() as u64;
                                                                for i in (1..shuffled.len()).rev() {
                                                                    seed = seed
                                                                        .wrapping_mul(6364136223846793005)
                                                                        .wrapping_add(1442695040888963407);
                                                                    let j = (seed as usize) % (i + 1);
                                                                    shuffled.swap(i, j);
                                                                }
                                                                this.play_track_from_list(
                                                                    shuffled, 0,
                                                                );
                                                                this.show_toast(
                                                                    "Shuffling set",
                                                                    false,
                                                                );
                                                                cx.notify();
                                                            },
                                                        )),
                                                ),
                                        ),
                                ),
                        ),
                )
                .child(self.render_track_table("pl-table", &tracks, cx))
                .into_any_element();
        }

        let playlists = self.playlists.clone();
        let authed = self.auth.authenticated;
        let has_more_pl = self.playlists_next_href.is_some();
        let loading_more_pl = self.loading_more_playlists;

        div()
            .flex()
            .flex_col()
            .gap(px(22.0))
            .child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .gap(px(16.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(30.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(Theme::text_primary())
                                    .child("Playlists and sets"),
                            )
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .text_color(Theme::text_secondary())
                                    .child("Your SoundCloud sets and saved collections ready for instant playback."),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .when(authed, |el| {
                                el.child(
                                    obsidian_btn("refresh-pl", "↻ Refresh").on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.refresh_playlists();
                                            cx.notify();
                                        },
                                    )),
                                )
                            })
                            .when(!authed, |el| {
                                el.child(
                                    primary_cta_btn("pl-signin-btn", "Sign in").on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.navigate_to(NavTab::Settings, None, true);
                                            cx.notify();
                                        }),
                                    ),
                                )
                            }),
                    ),
            )
            .child(if self.loading_playlists && playlists.is_empty() {
                self.render_empty_card("Loading playlists...", "Syncing your SoundCloud library.")
                    .into_any_element()
            } else if playlists.is_empty() {
                self.render_empty_card(
                    "No playlists loaded",
                    "Sign in via your browser (Settings → Import from browser) or paste an OAuth token.",
                )
                .into_any_element()
            } else {
                self.render_playlist_grid(&playlists, cx).into_any_element()
            })
            .when(has_more_pl, |el| {
                el.child(
                    div()
                        .flex()
                        .justify_center()
                        .child(
                            obsidian_btn(
                                "load-more-pl",
                                if loading_more_pl {
                                    "Loading..."
                                } else {
                                    "Load more playlists"
                                },
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.load_more_playlists();
                                cx.notify();
                            })),
                        ),
                )
            })
            .into_any_element()
    }

    fn render_track_table(
        &mut self,
        prefix: &'static str,
        tracks: &[Track],
        cx: &mut Context<Self>,
    ) -> Div {
        let current_id = self.current_track.as_ref().map(|t| t.id);
        let is_playing_now = self.player.status == PlaybackStatus::Playing;
        let full_list = tracks.to_vec();

        div()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(12.0))
                    .pb(px(10.0))
                    .flex()
                    .items_center()
                    .gap(px(14.0))
                    .text_size(px(12.5))
                    .text_color(Theme::text_muted())
                    .child(div().w(px(36.0)).flex().justify_center().child("#"))
                    .child(div().flex_1().min_w_0().child("Track"))
                    .child(div().w(px(140.0)).child("Genre"))
                    .child(div().w(px(90.0)).flex().justify_end().child("Plays"))
                    .child(div().w(px(56.0)).flex().justify_end().child("Time"))
                    .child(div().w(px(72.0))),
            )
            .child(hairline_h())
            .children(tracks.iter().enumerate().map(|(idx, track)| {
                let is_active = current_id == Some(track.id);
                let is_liked = self.liked_ids.contains(&track.id);
                let art = self.artwork_for(track).map(|a| a.image);
                let list_clone = full_list.clone();
                let track_like = track.clone();
                let track_queue = track.clone();
                let genre = track
                    .genre
                    .clone()
                    .unwrap_or_else(|| "Electronic".to_string());

                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id(SharedString::from(format!("{prefix}-row-{}-{idx}", track.id)))
                            .px(px(12.0))
                            .py(px(10.0))
                            .rounded(px(10.0))
                            .flex()
                            .items_center()
                            .gap(px(14.0))
                            .cursor_pointer()
                            .when(is_active, |el| {
                                el.bg(linear_gradient(
                                    180.0,
                                    linear_color_stop(Theme::bg_row_active_top(), 0.0),
                                    linear_color_stop(Theme::bg_row_active_bot(), 1.0),
                                ))
                            })
                            .when(!is_active, |el| el.hover(|s| s.bg(Theme::bg_hover())))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if current_id == Some(list_clone[idx].id) {
                                    this.toggle_play_pause();
                                } else {
                                    this.play_track_from_list(list_clone.clone(), idx);
                                }
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .w(px(36.0))
                                    .flex()
                                    .justify_center()
                                    .text_size(px(12.5))
                                    .text_color(Theme::text_muted())
                                    .child(if is_active {
                                        eq_bars(is_playing_now).into_any_element()
                                    } else {
                                        div().child(format!("{}", idx + 1)).into_any_element()
                                    }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(12.0))
                                    .child(cover_art(art, track.id, 40.0, 8.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_size(px(14.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(if is_active {
                                                        Theme::sc_orange_bright()
                                                    } else {
                                                        Theme::text_primary()
                                                    })
                                                    .truncate()
                                                    .child(track.title.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.5))
                                                    .text_color(Theme::text_secondary())
                                                    .truncate()
                                                    .child(track.user.username.clone()),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .w(px(140.0))
                                    .text_size(px(12.5))
                                    .text_color(Theme::text_secondary())
                                    .truncate()
                                    .child(genre),
                            )
                            .child(
                                div()
                                    .w(px(90.0))
                                    .flex()
                                    .justify_end()
                                    .text_size(px(12.5))
                                    .text_color(Theme::text_secondary())
                                    .child(track.format_plays()),
                            )
                            .child(
                                div()
                                    .w(px(56.0))
                                    .flex()
                                    .justify_end()
                                    .text_size(px(12.5))
                                    .text_color(Theme::text_secondary())
                                    .child(track.format_duration()),
                            )
                            .child(
                                div()
                                    .w(px(72.0))
                                    .flex()
                                    .justify_end()
                                    .gap(px(4.0))
                                    .child(
                                        obsidian_icon_btn(
                                            SharedString::from(format!(
                                                "{prefix}-like-{}-{idx}",
                                                track.id
                                            )),
                                            if is_liked { "♥" } else { "♡" },
                                            is_liked,
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_like(&track_like);
                                            cx.stop_propagation();
                                            cx.notify();
                                        })),
                                    )
                                    .child(
                                        obsidian_icon_btn(
                                            SharedString::from(format!(
                                                "{prefix}-q-{}-{idx}",
                                                track.id
                                            )),
                                            "+",
                                            false,
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.add_to_queue(track_queue.clone());
                                            cx.stop_propagation();
                                            cx.notify();
                                        })),
                                    ),
                            ),
                    )
                    .child(hairline_h())
            }))
    }

    fn render_likes(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let likes = self.likes.clone();
        let authed = self.auth.authenticated;
        let loading = self.loading_likes;
        let has_more_likes = self.likes_next_href.is_some();
        let loading_more_likes = self.loading_more_likes;
        let likes_for_play = likes.clone();

        div()
            .flex()
            .flex_col()
            .gap(px(22.0))
            .child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .gap(px(16.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(30.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(Theme::text_primary())
                                    .child("Liked tracks"),
                            )
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .text_color(Theme::text_secondary())
                                    .child(format!("{} saved tracks ready for instant playback.", likes.len())),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .when(authed, |el| {
                                el.child(obsidian_btn("refresh-likes", "↻ Refresh").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.refresh_likes();
                                        cx.notify();
                                    }),
                                ))
                            })
                            .when(!authed, |el| {
                                el.child(primary_cta_btn("likes-signin-btn", "Sign in").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.navigate_to(NavTab::Settings, None, true);
                                        cx.notify();
                                    }),
                                ))
                            })
                            .when(!likes.is_empty(), |el| {
                                el.child(primary_cta_btn("play-likes", "▶  Play likes").on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.play_track_from_list(likes_for_play.clone(), 0);
                                        cx.notify();
                                    }),
                                ))
                            }),
                    ),
            )
            .child(if loading {
                self.render_empty_card("Loading likes...", "Syncing your SoundCloud library.")
                    .into_any_element()
            } else if likes.is_empty() {
                self.render_empty_card(
                    if authed {
                        "No liked tracks yet"
                    } else {
                        "Connect your account for synced likes"
                    },
                    if authed {
                        "Tracks you like on SoundCloud will appear here."
                    } else {
                        "Sign in via your browser (Settings → Import from browser) or paste an OAuth token."
                    },
                )
                .into_any_element()
            } else {
                self.render_stream_rows("likes", &likes, cx)
                    .into_any_element()
            })
            .when(has_more_likes, |el| {
                el.child(
                    div()
                        .flex()
                        .justify_center()
                        .child(
                            obsidian_btn(
                                "load-more-likes",
                                if loading_more_likes {
                                    "Loading..."
                                } else {
                                    "Load more likes"
                                },
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.load_more_likes();
                                cx.notify();
                            })),
                        ),
                )
            })
    }

    fn render_search(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let search_focused = self.active_input == ActiveInput::Search;
        let query_empty = self.search_query.is_empty();
        let display_query = if query_empty {
            "Search tracks, artists, or genres...".to_string()
        } else if search_focused {
            format!("{}|", self.search_query)
        } else {
            self.search_query.clone()
        };
        let recent = self.config.recent_searches.clone();
        let results = self.search_results.clone();
        let loading = self.loading_search;

        div()
            .flex()
            .flex_col()
            .gap(px(22.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(
                        div()
                            .text_size(px(30.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(Theme::text_primary())
                            .child("Search SoundCloud"),
                    )
                    .child(
                        obsidian_well()
                            .id("search-bar-input")
                            .max_w(px(640.0))
                            .h(px(46.0))
                            .px(px(16.0))
                            .rounded(px(12.0))
                            .border_color(if search_focused {
                                Theme::sc_orange()
                            } else {
                                Theme::hairline()
                            })
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .cursor_text()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.active_input = ActiveInput::Search;
                                this.focus_handle.focus(window, cx);
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_size(px(16.0))
                                    .text_color(if search_focused {
                                        Theme::sc_orange()
                                    } else {
                                        Theme::text_secondary()
                                    })
                                    .child("⌕"),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(14.0))
                                    .text_color(if query_empty {
                                        Theme::text_muted()
                                    } else {
                                        Theme::text_primary()
                                    })
                                    .truncate()
                                    .child(display_query),
                            )
                            .when(!query_empty, |el| {
                                el.child(obsidian_icon_btn("clear-search-btn", "×", false).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.search_query.clear();
                                        cx.notify();
                                    }),
                                ))
                            }),
                    )
                    .when(!recent.is_empty(), |el| {
                        el.child(
                            div()
                                .flex()
                                .items_center()
                                .flex_wrap()
                                .gap(px(12.0))
                                .text_size(px(12.5))
                                .child(div().text_color(Theme::text_muted()).child("Recent:"))
                                .children(recent.into_iter().enumerate().map(|(i, q)| {
                                    let q_click = q.clone();
                                    div()
                                        .id(SharedString::from(format!("recent-q-{i}")))
                                        .text_color(Theme::text_secondary())
                                        .cursor_pointer()
                                        .hover(|s| s.text_color(Theme::sc_orange_bright()))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.search_query = q_click.clone();
                                            this.run_search();
                                            cx.notify();
                                        }))
                                        .child(q)
                                })),
                        )
                    }),
            )
            .child(if loading {
                self.render_empty_card(
                    "Searching SoundCloud...",
                    "Fetching matching tracks from api-v2.",
                )
                .into_any_element()
            } else if results.is_empty() {
                self.render_empty_card(
                    "Find your next track",
                    "Type an artist, track title, or mood in the search bar above and press Enter.",
                )
                .into_any_element()
            } else {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(20.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_primary())
                                    .child("Tracks"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(Theme::text_muted())
                                    .child(format!("{} results", results.len())),
                            ),
                    )
                    .child(self.render_stream_rows("search", &results, cx))
                    .into_any_element()
            })
    }

    fn render_queue(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let queue = self.queue.clone();

        div()
            .flex()
            .flex_col()
            .gap(px(22.0))
            .child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(30.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(Theme::text_primary())
                                    .child("Up next"),
                            )
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .text_color(Theme::text_secondary())
                                    .child(format!("{} tracks in queue.", queue.len())),
                            ),
                    )
                    .when(!queue.is_empty(), |el| {
                        el.child(obsidian_btn("clear-queue-main", "Clear queue").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.queue.clear();
                                this.current_index = None;
                                cx.notify();
                            }),
                        ))
                    }),
            )
            .child(if queue.is_empty() {
                self.render_empty_card(
                    "Your queue is empty",
                    "Click any track to start playing or use + to line up tracks.",
                )
                .into_any_element()
            } else {
                self.render_track_table("queue-view", &queue, cx)
                    .into_any_element()
            })
    }

    fn render_settings(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let rim = self.effective_rim_accent();
        let cid_focused = self.active_input == ActiveInput::ClientId;
        let tok_focused = self.active_input == ActiveInput::OAuthToken;
        let ocid_focused = self.active_input == ActiveInput::OAuthClientId;
        let osec_focused = self.active_input == ActiveInput::OAuthClientSecret;
        let ored_focused = self.active_input == ActiveInput::OAuthRedirectUri;

        let cid_display = if self.client_id_input.is_empty() {
            "Auto-discovered from SoundCloud web assets".to_string()
        } else if cid_focused {
            format!("{}|", self.client_id_input)
        } else {
            self.client_id_input.clone()
        };

        let tok_display = if self.oauth_token_input.is_empty() {
            "Optional: paste OAuth token for likes and playlists".to_string()
        } else {
            let value = if self.show_token {
                self.oauth_token_input.clone()
            } else {
                "•".repeat(self.oauth_token_input.chars().count().min(36))
            };
            if tok_focused {
                format!("{value}|")
            } else {
                value
            }
        };

        let ocid_display = if self.oauth_client_id_input.is_empty() {
            "From soundcloud.com/you/apps".to_string()
        } else if ocid_focused {
            format!("{}|", self.oauth_client_id_input)
        } else {
            self.oauth_client_id_input.clone()
        };

        let osec_display = if self.oauth_client_secret_input.is_empty() {
            "App client_secret (if required by your app)".to_string()
        } else {
            let value = if self.show_token {
                self.oauth_client_secret_input.clone()
            } else {
                "•".repeat(self.oauth_client_secret_input.chars().count().min(36))
            };
            if osec_focused {
                format!("{value}|")
            } else {
                value
            }
        };

        let ored_display = if self.oauth_redirect_uri_input.is_empty() {
            "http://127.0.0.1:42069/callback".to_string()
        } else if ored_focused {
            format!("{}|", self.oauth_redirect_uri_input)
        } else {
            self.oauth_redirect_uri_input.clone()
        };

        let auth_badge = if self.auth.authenticated {
            format!(
                "{} · {}",
                self.auth.username.as_deref().unwrap_or("Account"),
                self.auth.mode_label
            )
        } else {
            self.auth.mode_label.clone()
        };
        let authed = self.auth.authenticated;
        let oauth_busy = self.oauth_in_progress;
        let importing = self.importing_browser;

        let cfg_path = config_path()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "Not available".to_string());
        let mpv_label = if self.player.mpv_available {
            "Ready"
        } else {
            "Not found on PATH"
        };
        let mpv_color = if self.player.mpv_available {
            Theme::success()
        } else {
            Theme::danger()
        };
        let dynamic_rim = self.config.dynamic_rim;

        div()
            .flex()
            .flex_col()
            .gap(px(24.0))
            .child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .gap(px(16.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(30.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(Theme::text_primary())
                                    .child("Settings"),
                            )
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .text_color(Theme::text_secondary())
                                    .child("Sign in on soundcloud.com with SoundCloud, Google, or Apple and import your session — no Artist Pro subscription required."),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .h(px(32.0))
                                    .px(px(12.0))
                                    .rounded_full()
                                    .bg(Theme::bg_well())
                                    .border_1()
                                    .border_color(if authed {
                                        Theme::success()
                                    } else {
                                        Theme::hairline_strong()
                                    })
                                    .flex()
                                    .items_center()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if authed {
                                        Theme::success()
                                    } else {
                                        Theme::text_secondary()
                                    })
                                    .child(auth_badge),
                            )
                            .when(authed, |el| {
                                el.child(obsidian_btn("sign-out-btn", "Sign out").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.sign_out();
                                        cx.notify();
                                    }),
                                ))
                            }),
                    ),
            )
            .child(
                obsidian_slab()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(specular_meniscus(rim, 18.0))
                    .child(
                        div()
                            .p(px(22.0))
                            .flex()
                            .flex_col()
                            .gap(px(16.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(12.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.0))
                                            .child(
                                                div()
                                                    .text_size(px(18.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(Theme::text_primary())
                                                    .child("SoundCloud Account (Free · SoundCloud / Google / Apple)"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.5))
                                                    .text_color(Theme::text_muted())
                                                    .child("Step 1: Sign in in your normal browser. Step 2: Click 'Import from browser' to load your likes, playlists, and stream automatically."),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(
                                        obsidian_btn("open-sc-signin", "1. Open sign-in ↗")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                match oauth::open_in_browser(SOUNDCLOUD_SIGNIN_URL) {
                                                    Ok(()) => this.show_toast(
                                                        "Finish signing in on soundcloud.com, then click '2. Import from browser'",
                                                        false,
                                                    ),
                                                    Err(err) => {
                                                        this.show_toast(err.to_string(), true)
                                                    }
                                                }
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        primary_cta_btn(
                                            "import-browser-btn",
                                            if importing {
                                                "Scanning browsers..."
                                            } else {
                                                "2. Import from browser"
                                            },
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.import_browser_session();
                                            cx.notify();
                                        })),
                                    )
                                    .child(
                                        obsidian_btn("paste-connect-btn", "Paste & connect")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.paste_and_connect(cx);
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(hairline_h())
                            .child(
                                div()
                                    .flex()
                                    .gap(px(14.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .text_size(px(12.5))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(Theme::text_secondary())
                                                    .child("API v2 client ID"),
                                            )
                                            .child(
                                                obsidian_well()
                                                    .id("input-client-id")
                                                    .h(px(40.0))
                                                    .px(px(14.0))
                                                    .rounded(px(10.0))
                                                    .border_color(if cid_focused {
                                                        Theme::sc_orange()
                                                    } else {
                                                        Theme::hairline()
                                                    })
                                                    .flex()
                                                    .items_center()
                                                    .cursor_text()
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.active_input = ActiveInput::ClientId;
                                                        this.input_select_all = false;
                                                        this.focus_handle.focus(window, cx);
                                                        cx.notify();
                                                    }))
                                                    .text_size(px(12.5))
                                                    .text_color(if self.client_id_input.is_empty() {
                                                        Theme::text_muted()
                                                    } else {
                                                        Theme::text_primary()
                                                    })
                                                    .truncate()
                                                    .child(cid_display),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(
                                                        div()
                                                            .text_size(px(12.5))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(Theme::text_secondary())
                                                            .child("OAuth token (Ctrl+V to paste)"),
                                                    )
                                                    .child(
                                                        div()
                                                            .id("toggle-token-vis")
                                                            .text_size(px(12.0))
                                                            .text_color(Theme::sc_orange())
                                                            .cursor_pointer()
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.show_token =
                                                                        !this.show_token;
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child(if self.show_token {
                                                                "Hide"
                                                            } else {
                                                                "Show"
                                                            }),
                                                    ),
                                            )
                                            .child(
                                                obsidian_well()
                                                    .id("input-oauth-token")
                                                    .h(px(40.0))
                                                    .px(px(14.0))
                                                    .rounded(px(10.0))
                                                    .border_color(if tok_focused {
                                                        Theme::sc_orange()
                                                    } else {
                                                        Theme::hairline()
                                                    })
                                                    .flex()
                                                    .items_center()
                                                    .cursor_text()
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.active_input = ActiveInput::OAuthToken;
                                                        this.input_select_all = false;
                                                        this.focus_handle.focus(window, cx);
                                                        cx.notify();
                                                    }))
                                                    .text_size(px(12.5))
                                                    .text_color(
                                                        if self.oauth_token_input.is_empty() {
                                                            Theme::text_muted()
                                                        } else {
                                                            Theme::text_primary()
                                                        },
                                                    )
                                                    .truncate()
                                                    .child(tok_display),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(12.0))
                                    .child(
                                        div()
                                            .id("discover-cid-link")
                                            .text_size(px(12.5))
                                            .text_color(Theme::text_secondary())
                                            .cursor_pointer()
                                            .hover(|s| s.text_color(Theme::text_primary()))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.discover_client_id();
                                                cx.notify();
                                            }))
                                            .child(if self.discovering_cid {
                                                "Discovering..."
                                            } else {
                                                "Auto-discover client ID"
                                            }),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                obsidian_btn("clear-creds", "Clear").on_click(
                                                    cx.listener(|this, _, _, cx| {
                                                        this.client_id_input.clear();
                                                        this.oauth_token_input.clear();
                                                        this.save_credentials();
                                                        cx.notify();
                                                    }),
                                                ),
                                            )
                                            .child(
                                                primary_cta_btn("save-creds", "Save and connect")
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.save_credentials();
                                                        cx.notify();
                                                    })),
                                            ),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(20.0))
                    .items_stretch()
                    .child(
                        obsidian_slab()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(specular_meniscus(rim, 18.0))
                            .child(
                                div()
                                    .p(px(22.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(12.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(12.0))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(2.0))
                                                    .child(
                                                        div()
                                                            .text_size(px(18.0))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(Theme::text_primary())
                                                            .child("Official OAuth 2.1 (Artist Pro)"),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(12.5))
                                                            .text_color(Theme::text_muted())
                                                            .child("SoundCloud requires an active Artist Pro subscription to register apps at soundcloud.com/you/apps."),
                                                    ),
                                            )
                                            .child(
                                                obsidian_btn("open-sc-apps", "Apps ↗").on_click(
                                                    cx.listener(|this, _, _, cx| {
                                                        if let Err(err) =
                                                            oauth::open_in_browser(SOUNDCLOUD_APPS_URL)
                                                        {
                                                            this.show_toast(err.to_string(), true);
                                                        }
                                                        cx.notify();
                                                    }),
                                                ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(Theme::text_secondary())
                                                    .child("OAuth Client ID"),
                                            )
                                            .child(
                                                obsidian_well()
                                                    .id("input-oauth-client-id")
                                                    .h(px(36.0))
                                                    .px(px(12.0))
                                                    .rounded(px(10.0))
                                                    .border_color(if ocid_focused {
                                                        Theme::sc_orange()
                                                    } else {
                                                        Theme::hairline()
                                                    })
                                                    .flex()
                                                    .items_center()
                                                    .cursor_text()
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.active_input =
                                                            ActiveInput::OAuthClientId;
                                                        this.input_select_all = false;
                                                        this.focus_handle.focus(window, cx);
                                                        cx.notify();
                                                    }))
                                                    .text_size(px(12.5))
                                                    .text_color(
                                                        if self.oauth_client_id_input.is_empty() {
                                                            Theme::text_muted()
                                                        } else {
                                                            Theme::text_primary()
                                                        },
                                                    )
                                                    .truncate()
                                                    .child(ocid_display),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(Theme::text_secondary())
                                                    .child("OAuth Client Secret"),
                                            )
                                            .child(
                                                obsidian_well()
                                                    .id("input-oauth-client-secret")
                                                    .h(px(36.0))
                                                    .px(px(12.0))
                                                    .rounded(px(10.0))
                                                    .border_color(if osec_focused {
                                                        Theme::sc_orange()
                                                    } else {
                                                        Theme::hairline()
                                                    })
                                                    .flex()
                                                    .items_center()
                                                    .cursor_text()
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.active_input =
                                                            ActiveInput::OAuthClientSecret;
                                                        this.input_select_all = false;
                                                        this.focus_handle.focus(window, cx);
                                                        cx.notify();
                                                    }))
                                                    .text_size(px(12.5))
                                                    .text_color(
                                                        if self.oauth_client_secret_input.is_empty()
                                                        {
                                                            Theme::text_muted()
                                                        } else {
                                                            Theme::text_primary()
                                                        },
                                                    )
                                                    .truncate()
                                                    .child(osec_display),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(Theme::text_secondary())
                                                    .child("Callback Redirect URI"),
                                            )
                                            .child(
                                                obsidian_well()
                                                    .id("input-oauth-redirect")
                                                    .h(px(36.0))
                                                    .px(px(12.0))
                                                    .rounded(px(10.0))
                                                    .border_color(if ored_focused {
                                                        Theme::sc_orange()
                                                    } else {
                                                        Theme::hairline()
                                                    })
                                                    .flex()
                                                    .items_center()
                                                    .cursor_text()
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.active_input =
                                                            ActiveInput::OAuthRedirectUri;
                                                        this.input_select_all = false;
                                                        this.focus_handle.focus(window, cx);
                                                        cx.notify();
                                                    }))
                                                    .text_size(px(12.5))
                                                    .text_color(
                                                        if self.oauth_redirect_uri_input.is_empty()
                                                        {
                                                            Theme::text_muted()
                                                        } else {
                                                            Theme::text_primary()
                                                        },
                                                    )
                                                    .truncate()
                                                    .child(ored_display),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .pt(px(2.0))
                                            .flex()
                                            .items_center()
                                            .justify_end()
                                            .gap(px(8.0))
                                            .when(oauth_busy, |el| {
                                                el.child(
                                                    obsidian_btn("cancel-oauth-btn", "Cancel")
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.cancel_oauth_login();
                                                            cx.notify();
                                                        })),
                                                )
                                            })
                                            .child(
                                                obsidian_btn(
                                                    "oauth-signin-btn",
                                                    if oauth_busy {
                                                        "Waiting..."
                                                    } else {
                                                        "Sign in with OAuth 2.1"
                                                    },
                                                )
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.start_oauth_login();
                                                    cx.notify();
                                                })),
                                            ),
                                    ),
                            ),
                    )
                    .child(
                        obsidian_slab()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(specular_meniscus(rim, 18.0))
                            .child(
                                div()
                                    .p(px(22.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(16.0))
                                    .child(
                                        div()
                                            .text_size(px(18.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Theme::text_primary())
                                            .child("Obsidian surface optics"),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(16.0))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(2.0))
                                                    .child(
                                                        div()
                                                            .text_size(px(14.0))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(Theme::text_primary())
                                                            .child("Dynamic artwork specular rim"),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(12.5))
                                                            .text_color(Theme::text_muted())
                                                            .child("Tint the obsidian meniscus and caustic glow from active cover art."),
                                                    ),
                                            )
                                            .child(
                                                obsidian_switch("toggle-dynamic-rim", dynamic_rim)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.toggle_dynamic_rim();
                                                        cx.notify();
                                                    })),
                                            ),
                                    )
                                    .child(hairline_h())
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .text_size(px(13.0))
                                                    .child(
                                                        div()
                                                            .text_color(Theme::text_muted())
                                                            .child("mpv IPC engine"),
                                                    )
                                                    .child(
                                                        div()
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(mpv_color)
                                                            .child(mpv_label),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap(px(12.0))
                                                    .text_size(px(12.5))
                                                    .child(
                                                        div()
                                                            .text_color(Theme::text_muted())
                                                            .flex_shrink_0()
                                                            .child("Config file"),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_color(Theme::text_secondary())
                                                            .truncate()
                                                            .child(cfg_path),
                                                    ),
                                            ),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(20.0))
                    .items_stretch()
                    .child(
                        obsidian_slab()
                            .flex_1()
                            .min_w_0()
                            .p(px(22.0))
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_primary())
                                    .child("Keyboard shortcuts"),
                            )
                            .child(Self::render_kv_row("Play or pause", "Space"))
                            .child(hairline_h())
                            .child(Self::render_kv_row("Seek backward or forward 5s", "Left / Right"))
                            .child(hairline_h())
                            .child(Self::render_kv_row("Adjust volume 5%", "Up / Down"))
                            .child(hairline_h())
                            .child(Self::render_kv_row("Focus live search", "Ctrl+K or /"))
                            .child(hairline_h())
                            .child(Self::render_kv_row("Toggle queue inspector", "Q"))
                            .child(hairline_h())
                            .child(Self::render_kv_row("Like active track", "L")),
                    )
                    .child(
                        obsidian_slab()
                            .flex_1()
                            .min_w_0()
                            .p(px(22.0))
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_primary())
                                    .child("Setup notes"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(Theme::text_secondary())
                                    .child("1. Install mpv on Linux or Windows to enable headless HLS AAC streaming over JSON IPC."),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(Theme::text_secondary())
                                    .child("2. Free sign-in (works with Google, Apple & email): click '1. Open sign-in', log in on soundcloud.com, then click '2. Import from browser' (supports Firefox/Zen/LibreWolf/Chrome/Brave/Chromium/Edge)."),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(Theme::text_secondary())
                                    .child("3. Manual fallback: copy oauth_token from DevTools cookies and click 'Paste & connect'. Official OAuth 2.1 app registration on SoundCloud requires Artist Pro."),
                            ),
                    ),
            )
    }

    fn render_kv_row(label: &'static str, value: impl Into<SharedString>) -> Div {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .text_size(px(13.0))
            .child(div().text_color(Theme::text_muted()).child(label))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(Theme::text_primary())
                    .child(value.into()),
            )
    }

    fn render_empty_card(&self, title: &'static str, body: &'static str) -> Div {
        obsidian_slab()
            .p(px(28.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Theme::text_primary())
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(Theme::text_secondary())
                    .max_w(px(460.0))
                    .child(body),
            )
    }

    fn render_inspector(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.inspector_tab;
        let current = self
            .current_track
            .clone()
            .or_else(|| self.discover_tracks.first().cloned());
        let is_playing = self.player.status == PlaybackStatus::Playing;
        let queue_list = self.queue.clone();
        let cur_idx = self.current_index;
        let upcoming: Vec<(usize, Track)> = if let Some(idx) = cur_idx {
            queue_list
                .iter()
                .enumerate()
                .skip(idx + 1)
                .map(|(i, t)| (i, t.clone()))
                .collect()
        } else {
            queue_list
                .iter()
                .enumerate()
                .map(|(i, t)| (i, t.clone()))
                .collect()
        };

        div()
            .w(px(304.0))
            .flex_shrink_0()
            .h_full()
            .bg(Theme::bg_rail())
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(56.0))
                    .flex_shrink_0()
                    .px(px(14.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        obsidian_well()
                            .p(px(3.0))
                            .rounded(px(10.0))
                            .flex()
                            .items_center()
                            .gap(px(2.0))
                            .child(
                                Self::render_segmented_tab(
                                    "insp-queue",
                                    "Up next",
                                    tab == InspectorTab::Queue,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.inspector_tab = InspectorTab::Queue;
                                    cx.notify();
                                })),
                            )
                            .child(
                                Self::render_segmented_tab(
                                    "insp-info",
                                    "Track info",
                                    tab == InspectorTab::TrackInfo,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.inspector_tab = InspectorTab::TrackInfo;
                                    cx.notify();
                                })),
                            ),
                    )
                    .child(obsidian_icon_btn("close-inspector", "×", false).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.inspector_open = false;
                            cx.notify();
                        }),
                    )),
            )
            .child(hairline_h())
            .child(
                div()
                    .id("inspector-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(16.0))
                    .pt(px(16.0))
                    .pb(px(116.0))
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .child(if tab == InspectorTab::Queue {
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(18.0))
                            .when_some(current.clone(), |el, active| {
                                let art = self.artwork_for(&active).map(|a| a.image);
                                el.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_size(px(12.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(Theme::text_secondary())
                                                .child("Now playing"),
                                        )
                                        .child(
                                            div()
                                                .id("insp-now-playing")
                                                .p(px(8.0))
                                                .rounded(px(10.0))
                                                .bg(linear_gradient(
                                                    180.0,
                                                    linear_color_stop(
                                                        Theme::bg_row_active_top(),
                                                        0.0,
                                                    ),
                                                    linear_color_stop(
                                                        Theme::bg_row_active_bot(),
                                                        1.0,
                                                    ),
                                                ))
                                                .border_1()
                                                .border_color(Theme::hairline_strong())
                                                .flex()
                                                .items_center()
                                                .gap(px(10.0))
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.toggle_play_pause();
                                                    cx.notify();
                                                }))
                                                .child(cover_art(art, active.id, 38.0, 7.0))
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .flex()
                                                        .flex_col()
                                                        .child(
                                                            div()
                                                                .text_size(px(13.0))
                                                                .font_weight(FontWeight::SEMIBOLD)
                                                                .text_color(
                                                                    Theme::sc_orange_bright(),
                                                                )
                                                                .truncate()
                                                                .child(active.title),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(12.0))
                                                                .text_color(Theme::text_muted())
                                                                .truncate()
                                                                .child(active.user.username),
                                                        ),
                                                )
                                                .child(eq_bars(is_playing)),
                                        ),
                                )
                            })
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                div()
                                                    .text_size(px(12.5))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(Theme::text_secondary())
                                                    .child(format!(
                                                        "Next in queue ({})",
                                                        upcoming.len()
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(10.0))
                                                    .child(
                                                        div()
                                                            .id("insp-open-queue")
                                                            .text_size(px(12.0))
                                                            .text_color(Theme::text_secondary())
                                                            .cursor_pointer()
                                                            .hover(|s| {
                                                                s.text_color(Theme::text_primary())
                                                            })
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.navigate_to(
                                                                        NavTab::Queue,
                                                                        None,
                                                                        true,
                                                                    );
                                                                    cx.notify();
                                                                },
                                                            ))
                                                            .child("Open"),
                                                    )
                                                    .when(!upcoming.is_empty(), |h| {
                                                        h.child(
                                                            div()
                                                                .id("insp-clear-queue")
                                                                .text_size(px(12.0))
                                                                .text_color(Theme::text_secondary())
                                                                .cursor_pointer()
                                                                .hover(|s| {
                                                                    s.text_color(
                                                                        Theme::text_primary(),
                                                                    )
                                                                })
                                                                .on_click(cx.listener(
                                                                    |this, _, _, cx| {
                                                                        if let Some(cur) = this
                                                                            .current_track
                                                                            .clone()
                                                                        {
                                                                            this.queue = vec![cur];
                                                                            this.current_index =
                                                                                Some(0);
                                                                        } else {
                                                                            this.queue.clear();
                                                                            this.current_index =
                                                                                None;
                                                                        }
                                                                        this.show_toast(
                                                                            "Cleared upcoming queue",
                                                                            false,
                                                                        );
                                                                        cx.notify();
                                                                    },
                                                                ))
                                                                .child("Clear"),
                                                        )
                                                    }),
                                            )
                                    )
                                    .child(if upcoming.is_empty() {
                                        div()
                                            .py(px(8.0))
                                            .text_size(px(12.5))
                                            .text_color(Theme::text_muted())
                                            .child("End of queue. Play any set or track to refill.")
                                            .into_any_element()
                                    } else {
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(3.0))
                                            .children(upcoming.into_iter().map(|(q_idx, t)| {
                                                let art = self.artwork_for(&t).map(|a| a.image);
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "insp-q-{}-{}",
                                                        t.id, q_idx
                                                    )))
                                                    .p(px(7.0))
                                                    .rounded(px(9.0))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(10.0))
                                                    .cursor_pointer()
                                                    .hover(|s| s.bg(Theme::bg_hover()))
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            this.play_queue_index(q_idx);
                                                            cx.notify();
                                                        },
                                                    ))
                                                    .child(cover_art(art, t.id, 36.0, 7.0))
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .flex()
                                                            .flex_col()
                                                            .child(
                                                                div()
                                                                    .text_size(px(13.0))
                                                                    .font_weight(
                                                                        FontWeight::MEDIUM,
                                                                    )
                                                                    .text_color(
                                                                        Theme::text_primary(),
                                                                    )
                                                                    .truncate()
                                                                    .child(t.title.clone()),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_size(px(12.0))
                                                                    .text_color(Theme::text_muted())
                                                                    .truncate()
                                                                    .child(t.user.username.clone()),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(12.0))
                                                            .text_color(Theme::text_muted())
                                                            .child(t.format_duration()),
                                                    )
                                            }))
                                            .into_any_element()
                                    }),
                            )
                            .into_any_element()
                    } else if let Some(active) = current {
                        let art = self.artwork_for(&active).map(|a| a.image);
                        let is_liked = self.liked_ids.contains(&active.id);
                        let track_like = active.clone();
                        let track_queue = active.clone();
                        let genre = active
                            .genre
                            .clone()
                            .unwrap_or_else(|| "Electronic".to_string());
                        let stream_state = if active.is_demo {
                            "Preview catalog"
                        } else if active.is_preview_only {
                            "30s preview"
                        } else {
                            "HLS stream ready"
                        };

                        div()
                            .flex()
                            .flex_col()
                            .gap(px(16.0))
                            .child(
                                div()
                                    .flex()
                                    .justify_center()
                                    .child(cover_art(art, active.id, 260.0, 14.0)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_size(px(16.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(Theme::text_primary())
                                            .child(active.title.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .text_color(Theme::text_secondary())
                                            .child(active.user.username.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        obsidian_btn(
                                            "insp-like-btn",
                                            if is_liked { "♥ Liked" } else { "♡ Like" },
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_like(&track_like);
                                            cx.notify();
                                        })),
                                    )
                                    .child(
                                        obsidian_btn("insp-queue-btn", "+ Queue").on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.add_to_queue(track_queue.clone());
                                                cx.notify();
                                            }),
                                        ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.0))
                                    .child(hairline_h())
                                    .child(Self::render_kv_row("Genre", genre))
                                    .child(hairline_h())
                                    .child(Self::render_kv_row("Plays", active.format_plays()))
                                    .child(hairline_h())
                                    .child(Self::render_kv_row("Likes", active.format_likes()))
                                    .child(hairline_h())
                                    .child(Self::render_kv_row(
                                        "Duration",
                                        active.format_duration(),
                                    ))
                                    .child(hairline_h())
                                    .child(Self::render_kv_row("Stream status", stream_state)),
                            )
                            .into_any_element()
                    } else {
                        div()
                            .text_size(px(13.0))
                            .text_color(Theme::text_muted())
                            .child("Select a track to inspect metadata.")
                            .into_any_element()
                    }),
            )
    }

    fn render_player_dock(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let rim = self.effective_rim_accent();
        let track = self.current_track.clone();
        let is_playing = self.player.status == PlaybackStatus::Playing;
        let is_loading = self.player.status == PlaybackStatus::Loading;
        let dur = self.player.duration_sec.max(0.0);
        let pos = self.player.position_sec.clamp(0.0, dur.max(1.0));
        let progress = if dur > 0.0 {
            (pos / dur).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let wf_seed = track.as_ref().map(|t| t.id).unwrap_or(9001);
        let samples = self.waveform_samples(wf_seed, DOCK_WAVE_BARS);
        let art = track
            .as_ref()
            .and_then(|t| self.artwork_for(t))
            .map(|a| a.image);
        let is_liked = track
            .as_ref()
            .map(|t| self.liked_ids.contains(&t.id))
            .unwrap_or(false);
        let effective_vol = if self.player.muted {
            0.0
        } else {
            self.player.volume
        };
        let dock_seek_cb = track.as_ref().map(|t| {
            let idx = self.current_index.unwrap_or(0);
            self.seek_callback(cx, t.clone(), self.queue.clone(), idx)
        });

        obsidian_prism()
            .w_full()
            .h(px(82.0))
            .flex()
            .flex_col()
            .child(specular_meniscus(rim, 28.0))
            .child(
                div()
                    .flex_1()
                    .px(px(18.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(20.0))
                    .child(
                        div()
                            .w(px(260.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .child(cover_art(art, wf_seed, 48.0, 10.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Theme::text_primary())
                                            .truncate()
                                            .child(
                                                track
                                                    .as_ref()
                                                    .map(|t| t.title.clone())
                                                    .unwrap_or_else(|| "Nothing playing".to_string()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(Theme::text_secondary())
                                            .truncate()
                                            .child(if is_loading {
                                                "Buffering stream...".to_string()
                                            } else {
                                                track
                                                    .as_ref()
                                                    .map(|t| t.user.username.clone())
                                                    .unwrap_or_else(|| {
                                                        "Select a track to start".to_string()
                                                    })
                                            }),
                                    ),
                            )
                            .when_some(track.clone(), |el, t| {
                                el.child(
                                    obsidian_icon_btn(
                                        "dock-like-btn",
                                        if is_liked { "♥" } else { "♡" },
                                        is_liked,
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_like(&t);
                                        cx.notify();
                                    })),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(
                                        obsidian_icon_btn("dock-shuffle", "⇄", self.shuffle)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.shuffle = !this.shuffle;
                                                this.show_toast(
                                                    if this.shuffle {
                                                        "Shuffle enabled"
                                                    } else {
                                                        "Shuffle disabled"
                                                    },
                                                    false,
                                                );
                                                cx.notify();
                                            })),
                                    )
                                    .child(obsidian_icon_btn("dock-prev", "⏮", false).on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.play_prev();
                                            cx.notify();
                                        }),
                                    ))
                                    .child(play_orb("dock-play", is_playing, 40.0).on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.toggle_play_pause();
                                            cx.notify();
                                        }),
                                    ))
                                    .child(obsidian_icon_btn("dock-next", "⏭", false).on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.play_next();
                                            cx.notify();
                                        }),
                                    ))
                                    .child(
                                        obsidian_icon_btn("dock-repeat", "↻", self.repeat)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.repeat = !this.repeat;
                                                this.show_toast(
                                                    if this.repeat {
                                                        "Repeat track enabled"
                                                    } else {
                                                        "Repeat disabled"
                                                    },
                                                    false,
                                                );
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .w(px(36.0))
                                            .text_size(px(11.5))
                                            .text_color(Theme::text_muted())
                                            .child(format_seconds(pos)),
                                    )
                                    .child(
                                        div().flex_1().min_w_0().child(mirrored_waveform(
                                            "dock-wf",
                                            &samples,
                                            progress,
                                            24.0,
                                            1.5,
                                            dock_seek_cb,
                                        )),
                                    )
                                    .child(
                                        div()
                                            .w(px(36.0))
                                            .flex()
                                            .justify_end()
                                            .text_size(px(11.5))
                                            .text_color(Theme::text_muted())
                                            .child(format_seconds(dur)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .w(px(196.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(8.0))
                            .child(
                                obsidian_icon_btn(
                                    "dock-mute",
                                    if self.player.muted || effective_vol <= 0.01 {
                                        "×"
                                    } else {
                                        "♪"
                                    },
                                    self.player.muted,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.player.muted = !this.player.muted;
                                    this.audio.set_muted(this.player.muted);
                                    cx.notify();
                                })),
                            )
                            .child(
                                div()
                                    .w(px(100.0))
                                    .h(px(20.0))
                                    .flex()
                                    .items_center()
                                    .children((0..20).map(|i| {
                                        let ratio = (i as f32 + 1.0) / 20.0;
                                        let filled = ratio <= effective_vol + 0.025;
                                        div()
                                            .id(SharedString::from(format!("vol-slice-{i}")))
                                            .flex_1()
                                            .h_full()
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |this, _, _, cx| {
                                                    this.set_volume(ratio);
                                                    cx.notify();
                                                }),
                                            )
                                            .child(
                                                div()
                                                    .w_full()
                                                    .h(px(5.0))
                                                    .when(i == 0, |el| el.rounded_l_full())
                                                    .when(i == 19, |el| el.rounded_r_full())
                                                    .bg(if filled {
                                                        Theme::sc_orange()
                                                    } else {
                                                        Theme::bg_well()
                                                    }),
                                            )
                                    })),
                            )
                            .child(
                                obsidian_icon_btn("dock-queue-btn", "≡", self.inspector_open)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.inspector_open = !this.inspector_open;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
    }

    fn render_toast(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let toast = self.toast.as_ref()?;
        let rim = if toast.is_error {
            Theme::danger()
        } else {
            self.effective_rim_accent()
        };

        Some(
            div()
                .absolute()
                .right(px(24.0))
                .bottom(px(110.0))
                .max_w(px(520.0))
                .child(
                    obsidian_prism()
                        .rounded(px(12.0))
                        .flex()
                        .flex_col()
                        .child(specular_meniscus(rim, 14.0))
                        .child(
                            div()
                                .id("toast-pill")
                                .px(px(16.0))
                                .py(px(10.0))
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toast = None;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .w(px(7.0))
                                        .h(px(7.0))
                                        .flex_shrink_0()
                                        .rounded_full()
                                        .bg(rim),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(Theme::text_primary())
                                        .child(toast.text.clone()),
                                ),
                        ),
                ),
        )
    }
}

impl Render for SoundrustApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rim = self.effective_rim_accent();
        let inspector_open = self.inspector_open;

        div()
            .id("soundrust-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(Theme::bg_void())
            .text_color(Theme::text_primary())
            .child(
                div()
                    .size_full()
                    .flex()
                    .child(self.render_sidebar(cx))
                    .child(hairline_v())
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .bg(Theme::bg_canvas())
                            .overflow_hidden()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .right_0()
                                    .h(px(240.0))
                                    .bg(linear_gradient(
                                        180.0,
                                        linear_color_stop(Theme::with_alpha(rim, 0.13), 0.0),
                                        linear_color_stop(Theme::with_alpha(rim, 0.0), 0.72),
                                    )),
                            )
                            .child(self.render_top_bar(cx))
                            .child(hairline_h())
                            .child(
                                div()
                                    .id("content-scroll")
                                    .relative()
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .px(px(28.0))
                                    .pt(px(24.0))
                                    .pb(px(124.0))
                                    .child(
                                        div()
                                            .w_full()
                                            .max_w(px(1100.0))
                                            .mx_auto()
                                            .child(self.render_content(cx)),
                                    ),
                            ),
                    )
                    .when(inspector_open, |el| {
                        el.child(hairline_v()).child(self.render_inspector(cx))
                    }),
            )
            .child(
                div()
                    .absolute()
                    .left(px(16.0))
                    .right(px(16.0))
                    .bottom(px(14.0))
                    .child(self.render_player_dock(cx)),
            )
            .when_some(self.render_toast(cx), |el, toast| el.child(toast))
    }
}
