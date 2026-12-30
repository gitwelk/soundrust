use crate::artwork::{
    ArtworkCache, CachedArtwork, HeroArtwork, derive_palette_from_accent, fetch_and_decode,
    fetch_hero_artwork, lerp_hsla, placeholder_accent_for,
};
use crate::audio::{AudioEngine, AudioEvent};
use crate::browser_session::{self, ImportedSession};
use crate::config::{load_config, save_config};
use crate::lyrics::{self, LyricsState};
use crate::media_controls::MediaControlsService;
use crate::models::{
    AppConfig, ArtistTab, AuthMode, AuthStatus, CHART_GENRES, ChartKind, Comment, CommentSort,
    LibrarySnapshot, LikesTab, NavRoute, NavTab, PagedResult, PlaybackStatus, PlayerSnapshot,
    Playlist, RecentSearchItem, RepeatMode, ResolvedResource, SearchTab, SettingsSection, Track,
    UserProfile, UserSummary, WaveformData, compact_playlist_for_recent, format_seconds,
    push_recent_query, push_recent_search_item,
};
use crate::oauth::{self, OAuthTokenSet};
use crate::soundcloud::{
    SoundCloudClient, StreamResolution, fetch_waveform, looks_like_soundcloud_url,
};
use crate::theme::Theme;
use crate::tray::{TrayEvent, TrayService, TrayState};
use crate::ui::components::{
    ICON_DISCOVER, ICON_EXPAND, ICON_FOLLOWING, ICON_HISTORY, ICON_LIKES, ICON_LYRICS, ICON_NEXT,
    ICON_PLAYLISTS, ICON_PREV, ICON_REPEAT, ICON_REPEAT_ONE, ICON_SEARCH, ICON_SETTINGS,
    ICON_SHUFFLE, SeekCallback, WaveformVisualOptions, artist_avatar, brand_mark, cover_art,
    eq_bars_animated, filter_pill, hairline_h, hairline_v, mirrored_waveform,
    mirrored_waveform_enhanced, obsidian_btn, obsidian_icon_btn, obsidian_prism, obsidian_slab,
    obsidian_svg_btn, obsidian_well, play_orb, primary_cta_btn, skeleton_card_grid,
    skeleton_stream_rows, specular_meniscus, spotlight_card, toggle_action_btn, verified_mark,
};
use crate::ui::equalizer_view::EqDragTarget;
use crate::ui::settings_view::AuthMethodTab;
use crate::ui::window_chrome::{
    apply_window_drag, block_window_drag, client_tiling, configure_window_chrome,
    render_window_controls,
};
#[cfg(target_os = "linux")]
use crate::ui::window_chrome::wrap_with_window_frame;
use gpui::{
    Animation, AnimationExt, AnyWindowHandle, App, Bounds, ClipboardItem, Context, Div,
    FocusHandle, Focusable, FontWeight, Hsla, Interpolate, IntoElement, KeyDownEvent, MouseButton,
    MouseMoveEvent, ParentElement, Pixels, Point, Render, RenderImage, ScrollHandle, SharedString,
    SpringAnimation, SpringConfig, Styled, Window, WindowBounds, div, ease_out_quint,
    linear_color_stop, linear_gradient, prelude::*, px, svg,
};
use souvlaki::{MediaControlEvent, SeekDirection};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use tokio::runtime::Runtime;
use tokio::sync::oneshot;

pub(crate) const WAVEFORM_BARS: usize = 64;
pub(crate) const STREAM_WAVE_BARS: usize = 44;
pub(crate) const DOCK_WAVE_BARS: usize = 56;
pub(crate) const TRACK_WAVE_BARS: usize = 96;

pub(crate) const SETTINGS_TRANSITION_DURATION: Duration = Duration::from_millis(280);
const DISCOVER_TRANSITION_DURATION: Duration = Duration::from_millis(220);

#[derive(Debug, Clone)]
pub(crate) struct SettingsTransition {
    pub(crate) from: Option<SettingsSection>,
    pub(crate) started_at: std::time::Instant,
    pub(crate) dir: f32,
    pub(crate) generation: u64,
}

#[derive(Debug, Clone, Copy)]
struct DiscoverTransition {
    started_at: std::time::Instant,
    dir: f32,
    generation: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ActiveInput {
    None,
    Search,
    ClientId,
    OAuthToken,
    OAuthClientId,
    OAuthClientSecret,
    OAuthRedirectUri,
    Comment,
    PlaylistTitle,
    PlaylistDescription,
    LyricsSearch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiscoverTab {
    Stream,
    Charts,
    Sets,
}

impl DiscoverTab {
    fn index(self) -> usize {
        match self {
            DiscoverTab::Stream => 0,
            DiscoverTab::Charts => 1,
            DiscoverTab::Sets => 2,
        }
    }
}

pub(crate) struct WaveformSeekTarget {
    pub(crate) track: Track,
    pub(crate) list: Rc<[Track]>,
    pub(crate) index: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InspectorTab {
    Queue,
    Lyrics,
    TrackInfo,
    Comments,
    Related,
}

#[derive(Debug, Clone)]
pub(crate) enum ModalState {
    CreatePlaylist { track_to_add: Option<Track> },
    EditPlaylist { playlist_id: u64 },
    AddToPlaylist { track: Track },
}

enum AppMessage {
    ChartsLoaded {
        genre_urn: String,
        kind: ChartKind,
        append: bool,
        result: Result<PagedResult<Track>, String>,
        client_id: Option<String>,
    },
    StreamLoaded {
        append: bool,
        result: Result<PagedResult<Track>, String>,
    },
    AuthUpdated(AuthStatus),
    LibrarySnapshotLoaded(LibrarySnapshot),
    TokensRefreshed(OAuthTokenSet),
    OAuthLoginFinished(Result<OAuthTokenSet, String>),
    BrowserSessionImported(Result<ImportedSession, String>),
    CredentialsSaved,
    SearchTracksLoaded {
        query: String,
        append: bool,
        result: Result<PagedResult<Track>, String>,
    },
    SearchUsersLoaded {
        query: String,
        append: bool,
        result: Result<PagedResult<UserSummary>, String>,
    },
    SearchPlaylistsLoaded {
        query: String,
        append: bool,
        is_album: bool,
        result: Result<PagedResult<Playlist>, String>,
    },
    UrlResolved(Result<ResolvedResource, String>),
    ArtistProfileLoaded(u64, Result<UserProfile, String>),
    ArtistTracksLoaded {
        user_id: u64,
        tab: ArtistTab,
        append: bool,
        result: Result<PagedResult<Track>, String>,
    },
    ArtistPlaylistsLoaded {
        user_id: u64,
        tab: ArtistTab,
        append: bool,
        result: Result<PagedResult<Playlist>, String>,
    },
    ArtistUsersLoaded {
        user_id: u64,
        tab: ArtistTab,
        append: bool,
        result: Result<PagedResult<UserSummary>, String>,
    },
    TrackDetailLoaded(u64, Result<Track, String>),
    TrackCommentsLoaded {
        track_id: u64,
        append: bool,
        result: Result<PagedResult<Comment>, String>,
    },
    TrackRelatedLoaded(u64, Result<Vec<Track>, String>),
    CommentPosted(u64, Result<Comment, String>),
    CommentDeleted(u64, u64, Result<(), String>),
    LikesLoaded {
        append: bool,
        result: Result<PagedResult<Track>, String>,
    },
    LikedSetsLoaded {
        append: bool,
        result: Result<PagedResult<Playlist>, String>,
    },
    FollowingLoaded {
        append: bool,
        result: Result<PagedResult<UserSummary>, String>,
    },
    MyRepostsLoaded {
        append: bool,
        result: Result<PagedResult<Track>, String>,
    },
    HistoryLoaded(Result<Vec<Track>, String>),
    PlaylistsLoaded {
        append: bool,
        result: Result<PagedResult<Playlist>, String>,
    },
    PlaylistDetailLoaded(Result<Playlist, String>),
    PlaylistHydrated(Result<Playlist, String>),
    PlaylistCreated {
        track_to_add: Option<Box<Track>>,
        result: Result<Playlist, String>,
    },
    PlaylistUpdated(Result<Playlist, String>),
    PlaylistDeleted(u64, Result<(), String>),
    LikeSynced {
        track: Track,
        desired_liked: bool,
        result: Result<(), String>,
    },
    PlaylistLikeSynced {
        playlist_id: u64,
        desired_liked: bool,
        result: Result<(), String>,
    },
    FollowSynced {
        user: UserSummary,
        desired_followed: bool,
        result: Result<(), String>,
    },
    RepostTrackSynced {
        track: Track,
        desired_reposted: bool,
        result: Result<(), String>,
    },
    RepostPlaylistSynced {
        playlist_id: u64,
        desired_reposted: bool,
        result: Result<(), String>,
    },
    ClientIdDiscovered(Result<String, String>),
    ArtworkLoaded(String, Option<CachedArtwork>),
    HeroArtworkLoaded(String, Option<HeroArtwork>),
    LyricsLoaded(u64, LyricsState),
    WaveformLoaded(u64, WaveformData),
    StreamResolved {
        track_id: u64,
        title: String,
        duration_sec: f64,
        result: Result<StreamResolution, String>,
    },
    Audio(AudioEvent),
    MediaControl(MediaControlEvent),
    Tray(TrayEvent),
}

struct Toast {
    text: String,
    is_error: bool,
}

pub struct SoundrustApp {
    rt: Arc<Runtime>,
    client: SoundCloudClient,
    pub(crate) audio: AudioEngine,
    media_controls: Option<MediaControlsService>,
    tray: TrayService,
    pub(crate) window_handle: AnyWindowHandle,
    pub(crate) saved_window_bounds: Option<WindowBounds>,
    window_visible: bool,
    pub(crate) config: AppConfig,
    msg_tx: flume::Sender<AppMessage>,

    pub(crate) focus_handle: FocusHandle,
    pub(crate) active_tab: NavTab,
    discover_tab: DiscoverTab,
    discover_transition: Option<DiscoverTransition>,
    discover_transition_gen: u64,
    discover_tab_rects: Rc<Cell<Option<[(f32, f32); 3]>>>,
    likes_tab: LikesTab,
    search_tab: SearchTab,
    inspector_open: bool,
    inspector_mounted: Rc<Cell<bool>>,
    inspector_tab: InspectorTab,
    nav_history: Vec<NavRoute>,
    nav_history_idx: usize,
    nav_transition_gen: u64,
    nav_transition_dir: f32,
    pub(crate) settings_transition: Option<SettingsTransition>,
    settings_transition_gen: u64,
    breadcrumb_transition_gen: u64,
    breadcrumb_transition_dir: f32,
    breadcrumb_transition_horizontal: bool,
    last_sidebar_tab_idx: usize,
    pub(crate) active_input: ActiveInput,

    pub(crate) search_query: String,
    pub(crate) client_id_input: String,
    pub(crate) oauth_token_input: String,
    pub(crate) oauth_client_id_input: String,
    pub(crate) oauth_client_secret_input: String,
    pub(crate) oauth_redirect_uri_input: String,
    pub(crate) comment_input: String,
    pub(crate) modal_title_input: String,
    pub(crate) modal_desc_input: String,
    pub(crate) modal_is_public: bool,
    pub(crate) modal: Option<ModalState>,
    pub(crate) input_select_all: bool,
    pub(crate) show_token: bool,
    pub(crate) oauth_in_progress: bool,
    oauth_cancel_tx: Option<oneshot::Sender<()>>,
    pub(crate) importing_browser: bool,
    pub(crate) settings_section: Option<SettingsSection>,
    pub(crate) auth_method_tab: AuthMethodTab,
    pub(crate) settings_pointer_pos: Option<Point<Pixels>>,
    pub(crate) eq_drag: Option<EqDragTarget>,
    pub(crate) eq_canvas_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub(crate) eq_preamp_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub(crate) eq_last_ipc_send: std::time::Instant,

    pub(crate) auth: AuthStatus,
    loading_discover: bool,
    loading_more_discover: bool,
    loading_search: bool,
    loading_more_search: bool,
    loading_likes: bool,
    loading_more_likes: bool,
    likes_error: Option<String>,
    loading_liked_sets: bool,
    loading_following: bool,
    loading_history: bool,
    loading_playlists: bool,
    loading_more_playlists: bool,
    loading_playlist_detail: bool,
    pub(crate) discovering_cid: bool,

    chart_genre_idx: usize,
    chart_kind: ChartKind,
    discover_tracks: Vec<Track>,
    discover_next_href: Option<String>,
    stream_tracks: Vec<Track>,
    stream_next_href: Option<String>,

    search_tracks: Vec<Track>,
    search_tracks_next: Option<String>,
    search_users: Vec<UserSummary>,
    search_users_next: Option<String>,
    search_playlists: Vec<Playlist>,
    search_playlists_next: Option<String>,
    search_albums: Vec<Playlist>,
    search_albums_next: Option<String>,

    pub(crate) artist_profile: Option<UserProfile>,
    pub(crate) artist_tab: ArtistTab,
    pub(crate) loading_artist: bool,
    pub(crate) loading_artist_tab: bool,
    pub(crate) loading_artist_more: bool,
    pub(crate) artist_error: Option<String>,
    pub(crate) artist_tracks: Vec<Track>,
    pub(crate) artist_tracks_next: Option<String>,
    pub(crate) artist_top_tracks: Vec<Track>,
    pub(crate) artist_top_tracks_next: Option<String>,
    pub(crate) artist_albums: Vec<Playlist>,
    pub(crate) artist_albums_next: Option<String>,
    pub(crate) artist_playlists: Vec<Playlist>,
    pub(crate) artist_playlists_next: Option<String>,
    pub(crate) artist_likes: Vec<Track>,
    pub(crate) artist_likes_next: Option<String>,
    pub(crate) artist_reposts: Vec<Track>,
    pub(crate) artist_reposts_next: Option<String>,
    pub(crate) artist_followings: Vec<UserSummary>,
    pub(crate) artist_followings_next: Option<String>,
    pub(crate) artist_followers: Vec<UserSummary>,
    pub(crate) artist_followers_next: Option<String>,

    pub(crate) track_detail: Option<Track>,
    pub(crate) loading_track_detail: bool,
    pub(crate) track_comments: Vec<Comment>,
    pub(crate) track_comments_next: Option<String>,
    pub(crate) loading_track_comments: bool,
    pub(crate) posting_comment: bool,
    pub(crate) comment_sort: CommentSort,
    pub(crate) track_related: Vec<Track>,

    likes: Vec<Track>,
    likes_next_href: Option<String>,
    liked_sets: Vec<Playlist>,
    liked_sets_next_href: Option<String>,
    my_reposts: Vec<Track>,
    my_reposts_next_href: Option<String>,
    pub(crate) liked_ids: HashSet<u64>,
    pub(crate) liked_playlist_ids: HashSet<u64>,
    pub(crate) following_ids: HashSet<u64>,
    pub(crate) reposted_track_ids: HashSet<u64>,
    pub(crate) reposted_playlist_ids: HashSet<u64>,
    following_users: Vec<UserSummary>,
    following_next_href: Option<String>,
    history_tracks: Vec<Track>,

    pub(crate) playlists: Vec<Playlist>,
    playlists_next_href: Option<String>,
    selected_playlist: Option<Playlist>,

    pub(crate) queue: Vec<Track>,
    pub(crate) current_index: Option<usize>,
    pub(crate) current_track: Option<Track>,
    pub(crate) player: PlayerSnapshot,
    player_pos_anchor: Option<(f64, std::time::Instant)>,
    playback_tick_task: Option<gpui::Task<()>>,
    pub(crate) shuffle: bool,
    pub(crate) repeat_mode: RepeatMode,

    artwork_cache: ArtworkCache,
    waveforms: HashMap<u64, WaveformData>,
    waveform_samples_cache: HashMap<(u64, usize), Arc<[f32]>>,
    ambient_accent: Hsla,
    pub(crate) now_playing_open: bool,
    pub(crate) now_playing_open_gen: u64,
    pub(crate) now_playing_opened_at: std::time::Instant,
    pub(crate) now_playing_last_frame_at: Option<std::time::Instant>,
    pub(crate) hero_artwork_url: Option<String>,
    pub(crate) hero_artwork_image: Option<Arc<RenderImage>>,
    pub(crate) ambient_palette: [Hsla; 3],
    pub(crate) ambient_glow_key: Option<[u32; 3]>,
    pub(crate) ambient_glow_textures: Option<[Arc<RenderImage>; 3]>,
    pub(crate) visual_phase_started_at: std::time::Instant,
    pub(crate) display_accent: Hsla,
    pub(crate) display_palette: [Hsla; 3],
    palette_fade_from_accent: Hsla,
    palette_fade_from_palette: [Hsla; 3],
    palette_fade_started_at: Option<std::time::Instant>,
    pub(crate) waveform_hover: Option<(SharedString, f32)>,
    waveform_drag: Option<(SharedString, Bounds<Pixels>, f32, WaveformSeekTarget)>,
    hero_pointer_pos: Option<Point<Pixels>>,
    playlist_pointer_pos: Option<Point<Pixels>>,
    pub(crate) lyrics_cache: HashMap<u64, LyricsState>,
    pub(crate) lyrics_search_input: String,
    pub(crate) lyrics_search_open: bool,
    pub(crate) lyrics_scroll_handle: ScrollHandle,
    pub(crate) lyrics_last_active_idx: Option<usize>,
    pub(crate) lyrics_auto_scroll_paused_until: Option<std::time::Instant>,
    pub(crate) lyrics_current_scroll_y: f32,
    pub(crate) lyrics_scroll_velocity: f32,
    pub(crate) lyrics_visual_alphas: Vec<f32>,
    pub(crate) lyrics_visual_track_id: Option<u64>,
    pub(crate) lyrics_offset_ms: HashMap<u64, i64>,
    active_drm_substitute: Option<Track>,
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
            AudioEngine::spawn(config.volume, config.equalizer.clone())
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

        let focus_handle = cx.focus_handle();
        let window_handle = window.window_handle();
        let media_tx = msg_tx.clone();
        let media_controls = MediaControlsService::new(window, move |evt| {
            let _ = media_tx.send(AppMessage::MediaControl(evt));
        });
        let (tray_tx, tray_rx) = flume::unbounded();
        let tray_msg_tx = msg_tx.clone();
        rt.spawn(async move {
            while let Ok(evt) = tray_rx.recv_async().await {
                if tray_msg_tx.send(AppMessage::Tray(evt)).is_err() {
                    break;
                }
            }
        });
        let tray = TrayService::new(rt.clone(), TrayState::default(), tray_tx);
        let local_history = config.local_history.clone();
        let queue_open_on_start = !config.collapse_queue_on_start;

        let mut view = Self {
            rt,
            client,
            audio,
            media_controls,
            tray,
            window_handle,
            saved_window_bounds: Some(window.window_bounds()),
            window_visible: true,
            client_id_input: config.client_id.clone().unwrap_or_default(),
            oauth_token_input: config.oauth_token.clone().unwrap_or_default(),
            oauth_client_id_input: config.oauth_client_id.clone().unwrap_or_default(),
            oauth_client_secret_input: config.oauth_client_secret.clone().unwrap_or_default(),
            oauth_redirect_uri_input: config.oauth_redirect_uri.clone(),
            comment_input: String::new(),
            modal_title_input: String::new(),
            modal_desc_input: String::new(),
            modal_is_public: true,
            modal: None,
            input_select_all: false,
            player: PlayerSnapshot {
                volume: config.volume,
                ..Default::default()
            },
            player_pos_anchor: None,
            playback_tick_task: None,
            config,
            msg_tx,
            focus_handle,
            active_tab: NavTab::Discover,
            discover_tab: DiscoverTab::Stream,
            discover_transition: None,
            discover_transition_gen: 0,
            discover_tab_rects: Rc::new(Cell::new(None)),
            likes_tab: LikesTab::Tracks,
            search_tab: SearchTab::All,
            inspector_open: queue_open_on_start,
            inspector_mounted: Rc::new(Cell::new(queue_open_on_start)),
            inspector_tab: InspectorTab::Queue,
            nav_history: vec![NavRoute::Discover],
            nav_history_idx: 0,
            nav_transition_gen: 0,
            nav_transition_dir: 1.0,
            settings_transition: None,
            settings_transition_gen: 0,
            breadcrumb_transition_gen: 0,
            breadcrumb_transition_dir: 1.0,
            breadcrumb_transition_horizontal: false,
            last_sidebar_tab_idx: 0,
            active_input: ActiveInput::None,
            search_query: String::new(),
            show_token: false,
            oauth_in_progress: false,
            oauth_cancel_tx: None,
            importing_browser: false,
            settings_section: None,
            auth_method_tab: AuthMethodTab::Browser,
            settings_pointer_pos: None,
            eq_drag: None,
            eq_canvas_bounds: Rc::new(Cell::new(Bounds::default())),
            eq_preamp_bounds: Rc::new(Cell::new(Bounds::default())),
            eq_last_ipc_send: std::time::Instant::now(),
            auth: AuthStatus {
                client_id_ready: false,
                authenticated: false,
                auth_mode: AuthMode::None,
                user_id: None,
                username: None,
                avatar_url: None,
                mode_label: "Connecting...".to_string(),
            },
            loading_discover: true,
            loading_more_discover: false,
            loading_search: false,
            loading_more_search: false,
            loading_likes: false,
            loading_more_likes: false,
            likes_error: None,
            loading_liked_sets: false,
            loading_following: false,
            loading_history: false,
            loading_playlists: false,
            loading_more_playlists: false,
            loading_playlist_detail: false,
            discovering_cid: false,
            chart_genre_idx: 0,
            chart_kind: ChartKind::Top,
            discover_tracks: Vec::new(),
            discover_next_href: None,
            stream_tracks: Vec::new(),
            stream_next_href: None,
            search_tracks: Vec::new(),
            search_tracks_next: None,
            search_users: Vec::new(),
            search_users_next: None,
            search_playlists: Vec::new(),
            search_playlists_next: None,
            search_albums: Vec::new(),
            search_albums_next: None,
            artist_profile: None,
            artist_tab: ArtistTab::Tracks,
            loading_artist: false,
            loading_artist_tab: false,
            loading_artist_more: false,
            artist_error: None,
            artist_tracks: Vec::new(),
            artist_tracks_next: None,
            artist_top_tracks: Vec::new(),
            artist_top_tracks_next: None,
            artist_albums: Vec::new(),
            artist_albums_next: None,
            artist_playlists: Vec::new(),
            artist_playlists_next: None,
            artist_likes: Vec::new(),
            artist_likes_next: None,
            artist_reposts: Vec::new(),
            artist_reposts_next: None,
            artist_followings: Vec::new(),
            artist_followings_next: None,
            artist_followers: Vec::new(),
            artist_followers_next: None,
            track_detail: None,
            loading_track_detail: false,
            track_comments: Vec::new(),
            track_comments_next: None,
            loading_track_comments: false,
            posting_comment: false,
            comment_sort: CommentSort::Newest,
            track_related: Vec::new(),
            likes: Vec::new(),
            likes_next_href: None,
            liked_sets: Vec::new(),
            liked_sets_next_href: None,
            my_reposts: Vec::new(),
            my_reposts_next_href: None,
            liked_ids: HashSet::new(),
            liked_playlist_ids: HashSet::new(),
            following_ids: HashSet::new(),
            reposted_track_ids: HashSet::new(),
            reposted_playlist_ids: HashSet::new(),
            following_users: Vec::new(),
            following_next_href: None,
            history_tracks: local_history,
            playlists: Vec::new(),
            playlists_next_href: None,
            selected_playlist: None,
            queue: Vec::new(),
            current_index: None,
            current_track: None,
            shuffle: false,
            repeat_mode: RepeatMode::Off,
            artwork_cache: ArtworkCache::new(),
            waveforms: HashMap::new(),
            waveform_samples_cache: HashMap::new(),
            ambient_accent: Theme::sc_orange(),
            now_playing_open: false,
            now_playing_open_gen: 0,
            now_playing_opened_at: std::time::Instant::now(),
            now_playing_last_frame_at: None,
            hero_artwork_url: None,
            hero_artwork_image: None,
            ambient_palette: derive_palette_from_accent(Theme::sc_orange()),
            ambient_glow_key: None,
            ambient_glow_textures: None,
            visual_phase_started_at: std::time::Instant::now(),
            display_accent: Theme::sc_orange(),
            display_palette: derive_palette_from_accent(Theme::sc_orange()),
            palette_fade_from_accent: Theme::sc_orange(),
            palette_fade_from_palette: derive_palette_from_accent(Theme::sc_orange()),
            palette_fade_started_at: None,
            waveform_hover: None,
            waveform_drag: None,
            hero_pointer_pos: None,
            playlist_pointer_pos: None,
            lyrics_cache: HashMap::new(),
            lyrics_search_input: String::new(),
            lyrics_search_open: false,
            lyrics_scroll_handle: ScrollHandle::new(),
            lyrics_last_active_idx: None,
            lyrics_auto_scroll_paused_until: None,
            lyrics_current_scroll_y: 0.0,
            lyrics_scroll_velocity: 0.0,
            lyrics_visual_alphas: Vec::new(),
            lyrics_visual_track_id: None,
            lyrics_offset_ms: HashMap::new(),
            active_drm_substitute: None,
            toast: None,
        };

        view.bootstrap_sync();
        view.sync_media_controls(true);
        view
    }

    pub(crate) fn effective_rim_accent(&self) -> Hsla {
        if self.config.dynamic_rim {
            self.display_accent
        } else {
            Theme::sc_orange()
        }
    }

    pub(crate) fn visual_phase(&self) -> f32 {
        self.visual_phase_started_at.elapsed().as_secs_f32()
    }

    pub(crate) fn set_ambient_target(
        &mut self,
        accent: Option<Hsla>,
        palette: Option<[Hsla; 3]>,
    ) {
        if let Some(a) = accent {
            self.ambient_accent = a;
        }
        if let Some(p) = palette {
            self.ambient_palette = p;
        }
        self.palette_fade_from_accent = self.display_accent;
        self.palette_fade_from_palette = self.display_palette;
        self.palette_fade_started_at = Some(std::time::Instant::now());
    }

    fn tick_palette_fade(&mut self, window: &mut Window, cx: &Context<Self>) {
        if cx.reduce_motion() {
            self.display_accent = self.ambient_accent;
            self.display_palette = self.ambient_palette;
            self.palette_fade_started_at = None;
            return;
        }
        let Some(started) = self.palette_fade_started_at else {
            self.display_accent = self.ambient_accent;
            self.display_palette = self.ambient_palette;
            return;
        };
        let duration = 0.42_f32;
        let raw_t = (started.elapsed().as_secs_f32() / duration).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - raw_t).powi(3);
        self.display_accent = lerp_hsla(self.palette_fade_from_accent, self.ambient_accent, eased);
        for i in 0..3 {
            self.display_palette[i] =
                lerp_hsla(self.palette_fade_from_palette[i], self.ambient_palette[i], eased);
        }
        if raw_t >= 1.0 {
            self.display_accent = self.ambient_accent;
            self.display_palette = self.ambient_palette;
            self.palette_fade_started_at = None;
        } else {
            window.request_animation_frame();
        }
    }

    pub(crate) fn current_synced_lyric_line(&self, track_id: u64) -> Option<String> {
        let state = self.lyrics_cache.get(&track_id)?;
        let LyricsState::Loaded(data) = state else {
            return None;
        };
        if !data.is_synced() || data.instrumental {
            return None;
        }
        let offset_sec = self.lyrics_offset_for(track_id) as f64 / 1000.0;
        let pos = (self.smooth_position_sec() + offset_sec).max(0.0);
        let idx = data.active_line_index(pos)?;
        let text = data.synced.get(idx)?.text.trim();
        if text.is_empty() {
            None
        } else {
            Some(text.to_string())
        }
    }

    pub(crate) fn waveform_opts(
        &self,
        id: &'static str,
        duration_sec: f64,
        is_loading: bool,
        show_tooltip: bool,
        drag_target: Option<WaveformSeekTarget>,
        cx: &mut Context<Self>,
    ) -> WaveformVisualOptions {
        let key = SharedString::from(id);
        let loading_phase = is_loading.then(|| self.visual_phase());
        let hover_ratio = self
            .waveform_hover
            .as_ref()
            .filter(|(h_id, _)| h_id == &key)
            .map(|(_, r)| *r);
        let drag_ratio = self
            .waveform_drag
            .as_ref()
            .filter(|(d_id, _, _, _)| d_id == &key)
            .map(|(_, _, r, _)| *r);
        let on_hover: Option<crate::ui::components::HoverCallback> = {
            let hover_key = key.clone();
            let entity = cx.entity().downgrade();
            Some(Rc::new(move |ratio, _window, cx| {
                let _ = entity.update(cx, |this, cx| {
                    match ratio {
                        Some(r) => this.waveform_hover = Some((hover_key.clone(), r)),
                        None => {
                            if this
                                .waveform_hover
                                .as_ref()
                                .is_some_and(|(id, _)| id == &hover_key)
                            {
                                this.waveform_hover = None;
                            }
                        }
                    }
                    cx.notify();
                });
            }))
        };
        let on_drag_start: Option<crate::ui::components::DragStartCallback> =
            drag_target.map(|target| {
                let drag_key = key;
                let entity = cx.entity().downgrade();
                let cb: crate::ui::components::DragStartCallback = Rc::new(
                    move |bounds: Bounds<Pixels>, ratio: f32, _window: &mut Window, cx: &mut App| {
                        let target = WaveformSeekTarget {
                            track: target.track.clone(),
                            list: target.list.clone(),
                            index: target.index,
                        };
                        let _ = entity.update(cx, |this, cx| {
                            this.waveform_drag = Some((drag_key.clone(), bounds, ratio, target));
                            this.waveform_hover = Some((drag_key.clone(), ratio));
                            cx.notify();
                        });
                    },
                );
                cb
            });
        WaveformVisualOptions {
            hover_ratio,
            drag_ratio,
            loading_phase,
            duration_sec,
            show_tooltip,
            on_hover,
            on_drag_start,
        }
    }

    fn handle_waveform_drag_move(&mut self, pos: Point<Pixels>) -> bool {
        let Some((id, bounds, ratio, _)) = self.waveform_drag.as_mut() else {
            return false;
        };
        let w = f32::from(bounds.size.width);
        if w <= 0.0 {
            return false;
        }
        let next = ((f32::from(pos.x) - f32::from(bounds.origin.x)) / w).clamp(0.0, 1.0);
        if (*ratio - next).abs() < 0.001 {
            return false;
        }
        *ratio = next;
        self.waveform_hover = Some((id.clone(), next));
        true
    }

    fn finish_waveform_drag(&mut self) -> bool {
        let Some((_, _, ratio, target)) = self.waveform_drag.take() else {
            return false;
        };
        if self.active_tab == NavTab::Search {
            self.record_recent_track(&target.track);
        }
        self.seek_track(target.track, target.list.to_vec(), target.index, ratio);
        true
    }

    pub(crate) fn render_ambient_wash(
        &self,
        alpha_primary: f32,
        alpha_secondary: f32,
        radius_px: f32,
    ) -> Div {
        let c0 = Theme::with_alpha(self.display_palette[0], alpha_primary);
        let c1 = Theme::with_alpha(self.display_palette[1], alpha_secondary);
        let zero0 = Theme::with_alpha(self.display_palette[0], 0.0);
        let zero1 = Theme::with_alpha(self.display_palette[1], 0.0);
        div()
            .absolute()
            .inset_0()
            .rounded(px(radius_px))
            .bg(linear_gradient(
                115.0,
                linear_color_stop(c0, 0.0),
                linear_color_stop(zero0, 0.56),
            ))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(radius_px))
                    .bg(linear_gradient(
                        245.0,
                        linear_color_stop(c1, 0.0),
                        linear_color_stop(zero1, 0.52),
                    )),
            )
    }

    fn sidebar_tab_index(tab: NavTab) -> Option<usize> {
        match tab {
            NavTab::Discover => Some(0),
            NavTab::Playlists => Some(1),
            NavTab::Likes => Some(2),
            NavTab::Following => Some(3),
            NavTab::History => Some(4),
            NavTab::Search => Some(5),
            NavTab::Settings => Some(6),
            NavTab::Artist | NavTab::Track | NavTab::Queue => None,
        }
    }

    fn record_nav_transition(&mut self, from_tab: NavTab, to_tab: NavTab) {
        if from_tab == to_tab {
            return;
        }
        self.nav_transition_dir =
            match (Self::sidebar_tab_index(from_tab), Self::sidebar_tab_index(to_tab)) {
                (Some(from), Some(to)) => {
                    if to > from {
                        1.0
                    } else {
                        -1.0
                    }
                }
                _ => 1.0,
            };
        if let Some(idx) = Self::sidebar_tab_index(to_tab) {
            self.last_sidebar_tab_idx = idx;
        }
        self.settings_transition = None;
        self.discover_transition = None;
        self.nav_transition_gen = self.nav_transition_gen.wrapping_add(1).max(1);
        self.breadcrumb_transition_gen = self.breadcrumb_transition_gen.wrapping_add(1).max(1);
        self.breadcrumb_transition_dir = self.nav_transition_dir;
        self.breadcrumb_transition_horizontal = false;
    }

    fn set_discover_tab(&mut self, next: DiscoverTab) {
        let prev = self.discover_tab;
        if prev == next {
            return;
        }
        let dir = if next.index() > prev.index() { 1.0 } else { -1.0 };
        self.discover_tab = next;
        self.discover_transition_gen = self.discover_transition_gen.wrapping_add(1).max(1);
        self.discover_transition = Some(DiscoverTransition {
            started_at: std::time::Instant::now(),
            dir,
            generation: self.discover_transition_gen,
        });
    }

    fn record_settings_transition(&mut self, from: Option<SettingsSection>, dir: f32) {
        self.settings_transition_gen = self.settings_transition_gen.wrapping_add(1).max(1);
        self.settings_transition = Some(SettingsTransition {
            from,
            started_at: std::time::Instant::now(),
            dir,
            generation: self.settings_transition_gen,
        });
        self.breadcrumb_transition_gen = self.breadcrumb_transition_gen.wrapping_add(1).max(1);
        self.breadcrumb_transition_dir = dir;
        self.breadcrumb_transition_horizontal = true;
    }

    fn navigate_route(&mut self, route: NavRoute, push_history: bool) {
        self.navigate_route_with_dir(route, push_history, None);
    }

    fn navigate_route_with_dir(
        &mut self,
        route: NavRoute,
        push_history: bool,
        history_dir: Option<f32>,
    ) {
        let prev_tab = self.active_tab;
        let next_tab = route.tab();
        let prev_settings_section = self.settings_section;
        self.record_nav_transition(prev_tab, next_tab);
        self.active_tab = next_tab;
        match &route {
            NavRoute::PlaylistDetail(id) => {
                let pl_id = *id;
                if let Some(pl) = self.playlists.iter().find(|p| p.id == pl_id).cloned() {
                    self.selected_playlist = Some(pl.clone());
                    if pl.needs_hydration {
                        self.hydrate_playlist(pl);
                    }
                } else if let Some(pl) = self
                    .search_playlists
                    .iter()
                    .chain(self.search_albums.iter())
                    .chain(self.artist_playlists.iter())
                    .chain(self.artist_albums.iter())
                    .chain(self.liked_sets.iter())
                    .find(|p| p.id == pl_id)
                    .cloned()
                {
                    self.selected_playlist = Some(pl.clone());
                    if pl.needs_hydration {
                        self.hydrate_playlist(pl);
                    }
                } else {
                    self.selected_playlist = None;
                    self.fetch_playlist_detail(pl_id);
                }
            }
            NavRoute::Playlists => {
                self.selected_playlist = None;
                self.loading_playlist_detail = false;
            }
            NavRoute::Artist(uid) => {
                if self.artist_profile.as_ref().map(|p| p.id) != Some(*uid) {
                    self.load_artist(*uid);
                }
            }
            NavRoute::Track(tid) => {
                if self.track_detail.as_ref().map(|t| t.id) != Some(*tid) {
                    self.load_track_page(*tid);
                }
            }
            NavRoute::Following => {
                if self.following_users.is_empty() && self.auth.authenticated {
                    self.refresh_following();
                }
            }
            NavRoute::History => {
                if self.auth.authenticated && self.auth.auth_mode == AuthMode::ApiV2Token {
                    self.refresh_history();
                }
            }
            NavRoute::Likes => {
                if self.likes.is_empty() && self.auth.authenticated && !self.loading_likes {
                    self.refresh_likes();
                }
            }
            NavRoute::Settings => {
                self.settings_section = None;
                self.settings_pointer_pos = None;
            }
            NavRoute::SettingsSection(section) => {
                self.settings_section = Some(*section);
                self.settings_pointer_pos = None;
            }
            _ => {}
        }
        if prev_tab == NavTab::Settings && next_tab == NavTab::Settings {
            if prev_settings_section != self.settings_section {
                let dir = history_dir.unwrap_or(match (prev_settings_section, self.settings_section)
                {
                    (None, Some(_)) => 1.0,
                    (Some(_), None) => -1.0,
                    _ => 1.0,
                });
                self.record_settings_transition(prev_settings_section, dir);
            }
        } else {
            self.settings_transition = None;
        }
        if push_history {
            self.nav_history.truncate(self.nav_history_idx + 1);
            if self.nav_history.last() != Some(&route) {
                self.nav_history.push(route);
                self.nav_history_idx = self.nav_history.len() - 1;
            }
        }
    }

    pub(crate) fn navigate_to(&mut self, tab: NavTab, playlist_id: Option<u64>, push_history: bool) {
        let route = match (tab, playlist_id) {
            (NavTab::Playlists, Some(id)) => NavRoute::PlaylistDetail(id),
            (NavTab::Discover, _) => NavRoute::Discover,
            (NavTab::Search, _) => NavRoute::Search,
            (NavTab::Likes, _) => NavRoute::Likes,
            (NavTab::Following, _) => NavRoute::Following,
            (NavTab::History, _) => NavRoute::History,
            (NavTab::Playlists, None) => NavRoute::Playlists,
            (NavTab::Queue, _) => NavRoute::Queue,
            (NavTab::Settings, _) => NavRoute::Settings,
            (NavTab::Artist, _) => {
                if let Some(p) = &self.artist_profile {
                    NavRoute::Artist(p.id)
                } else {
                    NavRoute::Discover
                }
            }
            (NavTab::Track, _) => {
                if let Some(t) = &self.track_detail {
                    NavRoute::Track(t.id)
                } else {
                    NavRoute::Discover
                }
            }
        };
        self.navigate_route(route, push_history);
    }

    pub(crate) fn open_settings_section(&mut self, section: SettingsSection) {
        self.navigate_route(NavRoute::SettingsSection(section), true);
    }

    pub(crate) fn open_artist(&mut self, user_id: u64) {
        if user_id == 0 {
            return;
        }
        self.load_artist(user_id);
        self.navigate_route(NavRoute::Artist(user_id), true);
    }

    pub(crate) fn open_track_page(&mut self, track: Track) {
        let tid = track.id;
        self.request_artwork(&track);
        self.ensure_waveform(&track);
        self.track_detail = Some(track);
        self.track_comments.clear();
        self.track_comments_next = None;
        self.track_related.clear();
        self.refresh_track_extras(tid);
        self.navigate_route(NavRoute::Track(tid), true);
    }

    fn open_playlist(&mut self, pl: Playlist) {
        let pl_id = pl.id;
        let needs_full_fetch = pl.tracks.is_empty() && pl.track_ids.is_empty();
        let needs_hydration = pl.needs_hydration;
        self.record_nav_transition(self.active_tab, NavTab::Playlists);
        self.active_tab = NavTab::Playlists;
        self.selected_playlist = Some(pl.clone());
        if needs_full_fetch {
            self.fetch_playlist_detail(pl_id);
        } else if needs_hydration {
            self.hydrate_playlist(pl);
        }
        let route = NavRoute::PlaylistDetail(pl_id);
        self.nav_history.truncate(self.nav_history_idx + 1);
        if self.nav_history.last() != Some(&route) {
            self.nav_history.push(route);
            self.nav_history_idx = self.nav_history.len() - 1;
        }
    }

    fn navigate_back(&mut self) {
        if self.nav_history_idx > 0 {
            self.nav_history_idx -= 1;
            let route = self.nav_history[self.nav_history_idx].clone();
            self.navigate_route_with_dir(route, false, Some(-1.0));
        }
    }

    fn navigate_forward(&mut self) {
        if self.nav_history_idx + 1 < self.nav_history.len() {
            self.nav_history_idx += 1;
            let route = self.nav_history[self.nav_history_idx].clone();
            self.navigate_route_with_dir(route, false, Some(1.0));
        }
    }

    fn bootstrap_sync(&mut self) {
        self.loading_discover = true;
        let genre_urn = CHART_GENRES[self.chart_genre_idx].urn.to_string();
        let kind = self.chart_kind;
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let status = client.auth_status().await;
            if let Some(tokens) = client.take_refreshed_tokens().await {
                let _ = tx.send(AppMessage::TokensRefreshed(tokens));
            }
            let _ = tx.send(AppMessage::AuthUpdated(status.clone()));
            let charts_res = client
                .fetch_charts_page(&genre_urn, kind.api_value(), None, 25)
                .await
                .map_err(|e| e.to_string());
            let cid = client.current_client_id().await;
            let _ = tx.send(AppMessage::ChartsLoaded {
                genre_urn,
                kind,
                append: false,
                result: charts_res,
                client_id: cid,
            });
            if status.authenticated {
                let snap = client.fetch_library_snapshot(status.user_id).await;
                let _ = tx.send(AppMessage::LibrarySnapshotLoaded(snap));
                let stream_res = client
                    .fetch_stream_page(None, 25)
                    .await
                    .map_err(|e| e.to_string());
                if let Some(tokens) = client.take_refreshed_tokens().await {
                    let _ = tx.send(AppMessage::TokensRefreshed(tokens));
                }
                let _ = tx.send(AppMessage::StreamLoaded {
                    append: false,
                    result: stream_res,
                });
            }
        });
    }

    fn refresh_charts(&mut self, append: bool) {
        let genre_urn = CHART_GENRES[self.chart_genre_idx].urn.to_string();
        let kind = self.chart_kind;
        let next = if append {
            self.discover_next_href.clone()
        } else {
            None
        };
        if append {
            if next.is_none() || self.loading_more_discover {
                return;
            }
            self.loading_more_discover = true;
        } else {
            self.loading_discover = true;
        }
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let result = client
                .fetch_charts_page(&genre_urn, kind.api_value(), next.as_deref(), 25)
                .await
                .map_err(|e| e.to_string());
            let cid = client.current_client_id().await;
            let _ = tx.send(AppMessage::ChartsLoaded {
                genre_urn,
                kind,
                append,
                result,
                client_id: cid,
            });
        });
    }

    fn load_more_stream(&mut self) {
        let Some(next) = self.stream_next_href.clone() else {
            return;
        };
        if self.loading_more_discover {
            return;
        }
        self.loading_more_discover = true;
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let result = client
                .fetch_stream_page(Some(&next), 25)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::StreamLoaded {
                append: true,
                result,
            });
        });
    }

    fn load_artist(&mut self, user_id: u64) {
        self.artist_profile = None;
        self.artist_error = None;
        self.artist_tab = ArtistTab::Tracks;
        self.loading_artist = true;
        self.loading_artist_tab = true;
        self.artist_tracks.clear();
        self.artist_tracks_next = None;
        self.artist_top_tracks.clear();
        self.artist_top_tracks_next = None;
        self.artist_albums.clear();
        self.artist_albums_next = None;
        self.artist_playlists.clear();
        self.artist_playlists_next = None;
        self.artist_likes.clear();
        self.artist_likes_next = None;
        self.artist_reposts.clear();
        self.artist_reposts_next = None;
        self.artist_followings.clear();
        self.artist_followings_next = None;
        self.artist_followers.clear();
        self.artist_followers_next = None;

        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let prof = client
                .fetch_user_profile(user_id)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::ArtistProfileLoaded(user_id, prof));
            let tr = client
                .fetch_user_tracks_page(user_id, None, 25)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::ArtistTracksLoaded {
                user_id,
                tab: ArtistTab::Tracks,
                append: false,
                result: tr,
            });
        });
    }

    pub(crate) fn select_artist_tab(&mut self, tab: ArtistTab) {
        self.artist_tab = tab;
        let Some(uid) = self.artist_profile.as_ref().map(|p| p.id) else {
            return;
        };
        let needs_load = match tab {
            ArtistTab::Tracks => self.artist_tracks.is_empty(),
            ArtistTab::Popular => self.artist_top_tracks.is_empty(),
            ArtistTab::Albums => self.artist_albums.is_empty(),
            ArtistTab::Playlists => self.artist_playlists.is_empty(),
            ArtistTab::Likes => self.artist_likes.is_empty(),
            ArtistTab::Reposts => self.artist_reposts.is_empty(),
            ArtistTab::Following => self.artist_followings.is_empty(),
            ArtistTab::Followers => self.artist_followers.is_empty(),
        };
        if needs_load {
            self.fetch_artist_tab(uid, tab, None);
        }
    }

    pub(crate) fn load_more_artist_tab(&mut self) {
        if self.loading_artist_more {
            return;
        }
        let Some(uid) = self.artist_profile.as_ref().map(|p| p.id) else {
            return;
        };
        let next = match self.artist_tab {
            ArtistTab::Tracks => self.artist_tracks_next.clone(),
            ArtistTab::Popular => self.artist_top_tracks_next.clone(),
            ArtistTab::Albums => self.artist_albums_next.clone(),
            ArtistTab::Playlists => self.artist_playlists_next.clone(),
            ArtistTab::Likes => self.artist_likes_next.clone(),
            ArtistTab::Reposts => self.artist_reposts_next.clone(),
            ArtistTab::Following => self.artist_followings_next.clone(),
            ArtistTab::Followers => self.artist_followers_next.clone(),
        };
        if let Some(href) = next {
            self.loading_artist_more = true;
            self.fetch_artist_tab(uid, self.artist_tab, Some(href));
        }
    }

    fn fetch_artist_tab(&mut self, user_id: u64, tab: ArtistTab, next_href: Option<String>) {
        let append = next_href.is_some();
        if !append {
            self.loading_artist_tab = true;
        }
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let next = next_href.as_deref();
            match tab {
                ArtistTab::Tracks => {
                    let result = client
                        .fetch_user_tracks_page(user_id, next, 25)
                        .await
                        .map_err(|e| e.to_string());
                    let _ = tx.send(AppMessage::ArtistTracksLoaded {
                        user_id,
                        tab,
                        append,
                        result,
                    });
                }
                ArtistTab::Popular => {
                    let result = client
                        .fetch_user_top_tracks_page(user_id, next, 25)
                        .await
                        .map_err(|e| e.to_string());
                    let _ = tx.send(AppMessage::ArtistTracksLoaded {
                        user_id,
                        tab,
                        append,
                        result,
                    });
                }
                ArtistTab::Likes => {
                    let result = client
                        .fetch_user_likes_page(user_id, next, 25)
                        .await
                        .map_err(|e| e.to_string());
                    let _ = tx.send(AppMessage::ArtistTracksLoaded {
                        user_id,
                        tab,
                        append,
                        result,
                    });
                }
                ArtistTab::Reposts => {
                    let result = client
                        .fetch_user_reposts_page(user_id, next, 25)
                        .await
                        .map_err(|e| e.to_string());
                    let _ = tx.send(AppMessage::ArtistTracksLoaded {
                        user_id,
                        tab,
                        append,
                        result,
                    });
                }
                ArtistTab::Albums => {
                    let result = client
                        .fetch_user_albums_page(user_id, next, 24)
                        .await
                        .map_err(|e| e.to_string());
                    let _ = tx.send(AppMessage::ArtistPlaylistsLoaded {
                        user_id,
                        tab,
                        append,
                        result,
                    });
                }
                ArtistTab::Playlists => {
                    let result = client
                        .fetch_user_playlists_page(user_id, next, 24)
                        .await
                        .map_err(|e| e.to_string());
                    let _ = tx.send(AppMessage::ArtistPlaylistsLoaded {
                        user_id,
                        tab,
                        append,
                        result,
                    });
                }
                ArtistTab::Following => {
                    let result = client
                        .fetch_user_followings_page(user_id, next, 24)
                        .await
                        .map_err(|e| e.to_string());
                    let _ = tx.send(AppMessage::ArtistUsersLoaded {
                        user_id,
                        tab,
                        append,
                        result,
                    });
                }
                ArtistTab::Followers => {
                    let result = client
                        .fetch_user_followers_page(user_id, next, 24)
                        .await
                        .map_err(|e| e.to_string());
                    let _ = tx.send(AppMessage::ArtistUsersLoaded {
                        user_id,
                        tab,
                        append,
                        result,
                    });
                }
            }
        });
    }

    fn load_track_page(&mut self, track_id: u64) {
        self.loading_track_detail = true;
        self.track_detail = None;
        self.track_comments.clear();
        self.track_comments_next = None;
        self.track_related.clear();
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let detail = client
                .fetch_track_detail(track_id)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::TrackDetailLoaded(track_id, detail));
        });
        self.refresh_track_extras(track_id);
    }

    pub(crate) fn refresh_track_extras(&mut self, track_id: u64) {
        self.loading_track_comments = true;
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let comments = client
                .fetch_track_comments_page(track_id, None, 50)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::TrackCommentsLoaded {
                track_id,
                append: false,
                result: comments,
            });
            let related = client
                .fetch_related_tracks(track_id, 20)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::TrackRelatedLoaded(track_id, related));
        });
    }

    pub(crate) fn load_more_track_comments(&mut self) {
        let Some(track_id) = self.track_detail.as_ref().map(|t| t.id) else {
            return;
        };
        let Some(next) = self.track_comments_next.clone() else {
            return;
        };
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let result = client
                .fetch_track_comments_page(track_id, Some(&next), 50)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::TrackCommentsLoaded {
                track_id,
                append: true,
                result,
            });
        });
    }

    pub(crate) fn submit_comment(&mut self) {
        let body = self.comment_input.trim().to_string();
        if body.is_empty() {
            return;
        }
        if !self.auth.authenticated {
            self.show_toast("Sign in to post comments", true);
            return;
        }
        let Some(track) = self.track_detail.clone().or_else(|| self.current_track.clone()) else {
            return;
        };
        let ts_ms = if self.current_track.as_ref().map(|t| t.id) == Some(track.id) {
            (self.player.position_sec.max(0.0) * 1000.0) as u64
        } else {
            0
        };
        self.posting_comment = true;
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let result = client
                .post_track_comment(track.id, &body, ts_ms)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::CommentPosted(track.id, result));
        });
    }

    pub(crate) fn delete_comment(&mut self, comment_id: u64) {
        let Some(track_id) = self.track_detail.as_ref().map(|t| t.id) else {
            return;
        };
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let result = client
                .delete_comment(comment_id)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::CommentDeleted(track_id, comment_id, result));
        });
    }

    fn fetch_playlist_detail(&mut self, playlist_id: u64) {
        self.loading_playlist_detail = true;
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let res = client
                .fetch_playlist_detail(playlist_id)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::PlaylistDetailLoaded(res));
        });
    }

    fn hydrate_playlist(&mut self, playlist: Playlist) {
        self.loading_playlist_detail = true;
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let res = client
                .hydrate_playlist(&playlist)
                .await
                .map_err(|e| e.to_string());
            if let Some(tokens) = client.take_refreshed_tokens().await {
                let _ = tx.send(AppMessage::TokensRefreshed(tokens));
            }
            let _ = tx.send(AppMessage::PlaylistHydrated(res));
        });
    }

    pub(crate) fn open_create_playlist_modal(
        &mut self,
        track_to_add: Option<Track>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.auth.authenticated {
            self.show_toast("Sign in to create playlists", true);
            return;
        }
        self.modal_title_input.clear();
        self.modal_desc_input.clear();
        self.modal_is_public = true;
        self.modal = Some(ModalState::CreatePlaylist { track_to_add });
        self.active_input = ActiveInput::PlaylistTitle;
        self.input_select_all = false;
        self.focus_handle.focus(window, cx);
    }

    fn open_edit_playlist_modal(
        &mut self,
        playlist: &Playlist,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.modal_title_input = playlist.title.clone();
        self.modal_desc_input = playlist.description.clone().unwrap_or_default();
        self.modal_is_public = playlist.is_public;
        self.modal = Some(ModalState::EditPlaylist {
            playlist_id: playlist.id,
        });
        self.active_input = ActiveInput::PlaylistTitle;
        self.input_select_all = false;
        self.focus_handle.focus(window, cx);
    }

    pub(crate) fn open_add_to_playlist_modal(&mut self, track: Track) {
        if !self.auth.authenticated {
            self.show_toast("Sign in to add tracks to playlists", true);
            return;
        }
        self.modal = Some(ModalState::AddToPlaylist { track });
        self.active_input = ActiveInput::None;
    }

    pub(crate) fn close_modal(&mut self) {
        self.modal = None;
        if matches!(
            self.active_input,
            ActiveInput::PlaylistTitle | ActiveInput::PlaylistDescription
        ) {
            self.active_input = ActiveInput::None;
        }
        self.input_select_all = false;
    }

    pub(crate) fn submit_create_playlist(&mut self) {
        let title = self.modal_title_input.trim().to_string();
        if title.is_empty() {
            self.show_toast("Enter a playlist title", true);
            return;
        }
        let is_public = self.modal_is_public;
        let track_to_add = match &self.modal {
            Some(ModalState::CreatePlaylist { track_to_add }) => track_to_add.clone(),
            _ => None,
        };
        let first_tid = track_to_add.as_ref().map(|t| t.id);
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.close_modal();
        self.rt.spawn(async move {
            let result = client
                .create_playlist(&title, is_public, first_tid)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::PlaylistCreated {
                track_to_add: track_to_add.map(Box::new),
                result,
            });
        });
    }

    pub(crate) fn submit_edit_playlist(&mut self, playlist_id: u64) {
        let title = self.modal_title_input.trim().to_string();
        if title.is_empty() {
            self.show_toast("Playlist title cannot be empty", true);
            return;
        }
        let desc = self.modal_desc_input.clone();
        let is_public = self.modal_is_public;
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.close_modal();
        self.rt.spawn(async move {
            let result = client
                .update_playlist(playlist_id, Some(&title), Some(&desc), Some(is_public), None)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::PlaylistUpdated(result));
        });
    }

    pub(crate) fn delete_playlist(&mut self, playlist_id: u64) {
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.close_modal();
        self.rt.spawn(async move {
            let result = client
                .delete_playlist(playlist_id)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::PlaylistDeleted(playlist_id, result));
        });
    }

    pub(crate) fn add_track_to_playlist(&mut self, playlist: Playlist, track_id: u64) {
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.close_modal();
        self.rt.spawn(async move {
            let hydrated = if playlist.track_ids.len() < playlist.track_count {
                client.hydrate_playlist(&playlist).await.unwrap_or(playlist)
            } else {
                playlist
            };
            let mut ids = hydrated.track_ids.clone();
            if ids.is_empty() {
                ids = hydrated.tracks.iter().map(|t| t.id).collect();
            }
            if ids.contains(&track_id) {
                let _ = tx.send(AppMessage::PlaylistUpdated(Ok(hydrated)));
                return;
            }
            ids.push(track_id);
            let result = client
                .update_playlist(hydrated.id, None, None, None, Some(&ids))
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::PlaylistUpdated(result));
        });
        self.show_toast("Adding track to playlist...", false);
    }

    fn remove_track_from_playlist(&mut self, playlist: Playlist, track_id: u64) {
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let mut ids = playlist.track_ids.clone();
            if ids.is_empty() {
                ids = playlist.tracks.iter().map(|t| t.id).collect();
            }
            ids.retain(|id| *id != track_id);
            let result = client
                .update_playlist(playlist.id, None, None, None, Some(&ids))
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::PlaylistUpdated(result));
        });
    }

    fn handle_message(&mut self, msg: AppMessage, cx: &mut Context<Self>) {
        match msg {
            AppMessage::ChartsLoaded {
                genre_urn,
                kind,
                append,
                result,
                client_id,
            } => {
                self.loading_discover = false;
                self.loading_more_discover = false;
                if let Some(cid) = client_id
                    && self.config.client_id.as_deref() != Some(cid.as_str())
                {
                    self.config.client_id = Some(cid.clone());
                    self.client_id_input = cid;
                    let _ = save_config(&self.config);
                }
                if genre_urn != CHART_GENRES[self.chart_genre_idx].urn || kind != self.chart_kind {
                    return;
                }
                match result {
                    Ok(page) => {
                        for track in &page.items {
                            self.request_artwork(track);
                        }
                        if append {
                            let existing: HashSet<u64> =
                                self.discover_tracks.iter().map(|t| t.id).collect();
                            for t in page.items {
                                if !existing.contains(&t.id) {
                                    self.discover_tracks.push(t);
                                }
                            }
                        } else {
                            if self.current_track.is_none() && self.queue.is_empty() {
                                self.queue = page.items.clone();
                            }
                            if !self.auth.authenticated && self.stream_tracks.is_empty() {
                                self.stream_tracks = page.items.clone();
                            }
                            self.discover_tracks = page.items;
                        }
                        self.discover_next_href = page.next_href;
                        self.auth.client_id_ready = true;
                        if !self.auth.authenticated {
                            self.auth.mode_label = "Guest · Live API".to_string();
                        }
                    }
                    Err(err) => {
                        if !self.auth.authenticated {
                            self.auth.mode_label = "Offline".to_string();
                        }
                        self.show_toast(format!("Failed to load charts: {err}"), true);
                    }
                }
            }
            AppMessage::StreamLoaded { append, result } => {
                self.loading_discover = false;
                self.loading_more_discover = false;
                match result {
                    Ok(page) => {
                        for track in &page.items {
                            self.request_artwork(track);
                        }
                        if append {
                            let existing: HashSet<u64> =
                                self.stream_tracks.iter().map(|t| t.id).collect();
                            for t in page.items {
                                if !existing.contains(&t.id) {
                                    self.stream_tracks.push(t);
                                }
                            }
                        } else if !page.items.is_empty() {
                            self.stream_tracks = page.items;
                        }
                        self.stream_next_href = page.next_href;
                    }
                    Err(err) => {
                        if append {
                            self.show_toast(format!("Stream load error: {err}"), true);
                        }
                    }
                }
            }
            AppMessage::LibrarySnapshotLoaded(snap) => {
                self.liked_ids.extend(snap.liked_track_ids);
                self.liked_playlist_ids.extend(snap.liked_playlist_ids);
                self.following_ids.extend(snap.following_ids);
                self.reposted_track_ids.extend(snap.reposted_track_ids);
                self.reposted_playlist_ids
                    .extend(snap.reposted_playlist_ids);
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
                            self.show_toast(
                                format!("Signed in, failed to save config: {err}"),
                                true,
                            );
                        } else {
                            self.show_toast("Signed in with SoundCloud OAuth 2.1", false);
                        }
                        self.bootstrap_sync();
                    }
                    Err(err) => self.show_toast(err, true),
                }
            }
            AppMessage::BrowserSessionImported(res) => {
                self.importing_browser = false;
                match res {
                    Ok(session) => {
                        self.oauth_token_input = session.token;
                        self.save_credentials();
                        self.show_toast(
                            format!(
                                "Imported SoundCloud session from {} — connecting...",
                                session.source
                            ),
                            false,
                        );
                    }
                    Err(err) => self.show_toast(err, true),
                }
            }
            AppMessage::CredentialsSaved => {
                self.bootstrap_sync();
            }
            AppMessage::AuthUpdated(status) => {
                let authed = status.authenticated;
                if let Some(av) = status.avatar_url.clone() {
                    self.request_artwork_url(av.replace("-large.", "-t500x500."));
                }
                self.auth = status;
                if authed {
                    self.refresh_likes();
                    self.refresh_liked_sets();
                    self.refresh_playlists();
                    self.refresh_following();
                    if self.auth.auth_mode == AuthMode::ApiV2Token {
                        self.refresh_my_reposts();
                    }
                } else {
                    self.likes_next_href = None;
                    self.playlists_next_href = None;
                }
            }
            AppMessage::SearchTracksLoaded {
                query,
                append,
                result,
            } => {
                self.loading_search = false;
                self.loading_more_search = false;
                if !append && self.search_query.trim() != query.trim() {
                    return;
                }
                match result {
                    Ok(page) => {
                        for t in &page.items {
                            self.request_artwork(t);
                        }
                        if append {
                            let existing: HashSet<u64> =
                                self.search_tracks.iter().map(|t| t.id).collect();
                            for t in page.items {
                                if !existing.contains(&t.id) {
                                    self.search_tracks.push(t);
                                }
                            }
                        } else {
                            self.search_tracks = page.items;
                        }
                        self.search_tracks_next = page.next_href;
                    }
                    Err(err) => self.show_toast(format!("Track search error: {err}"), true),
                }
            }
            AppMessage::SearchUsersLoaded {
                query,
                append,
                result,
            } => {
                self.loading_search = false;
                self.loading_more_search = false;
                if !append && self.search_query.trim() != query.trim() {
                    return;
                }
                match result {
                    Ok(page) => {
                        for u in &page.items {
                            if let Some(url) = u.display_avatar() {
                                self.request_artwork_url(url);
                            }
                        }
                        if append {
                            let existing: HashSet<u64> =
                                self.search_users.iter().map(|u| u.id).collect();
                            for u in page.items {
                                if !existing.contains(&u.id) {
                                    self.search_users.push(u);
                                }
                            }
                        } else {
                            self.search_users = page.items;
                        }
                        self.search_users_next = page.next_href;
                    }
                    Err(err) => self.show_toast(format!("Artist search error: {err}"), true),
                }
            }
            AppMessage::SearchPlaylistsLoaded {
                query,
                append,
                is_album,
                result,
            } => {
                self.loading_search = false;
                self.loading_more_search = false;
                if !append && self.search_query.trim() != query.trim() {
                    return;
                }
                match result {
                    Ok(page) => {
                        for pl in &page.items {
                            if let Some(url) = pl.display_artwork() {
                                self.request_artwork_url(url);
                            }
                        }
                        let (target, next_slot) = if is_album {
                            (&mut self.search_albums, &mut self.search_albums_next)
                        } else {
                            (&mut self.search_playlists, &mut self.search_playlists_next)
                        };
                        if append {
                            let existing: HashSet<u64> = target.iter().map(|p| p.id).collect();
                            for p in page.items {
                                if !existing.contains(&p.id) {
                                    target.push(p);
                                }
                            }
                        } else {
                            *target = page.items;
                        }
                        *next_slot = page.next_href;
                    }
                    Err(err) => self.show_toast(format!("Set search error: {err}"), true),
                }
            }
            AppMessage::UrlResolved(res) => {
                self.loading_search = false;
                match res {
                    Ok(ResolvedResource::Track(track)) => {
                        self.record_recent_track(&track);
                        self.open_track_page(track);
                    }
                    Ok(ResolvedResource::Playlist(pl)) => {
                        self.record_recent_playlist(&pl);
                        if let Some(url) = pl.display_artwork() {
                            self.request_artwork_url(url);
                        }
                        self.open_playlist(pl);
                    }
                    Ok(ResolvedResource::User(profile)) => {
                        self.record_recent_artist(&profile.to_summary());
                        if let Some(url) = profile.display_avatar() {
                            self.request_artwork_url(url);
                        }
                        let uid = profile.id;
                        self.artist_profile = Some(profile);
                        self.navigate_route(NavRoute::Artist(uid), true);
                        self.fetch_artist_tab(uid, ArtistTab::Tracks, None);
                    }
                    Err(err) => self.show_toast(format!("Could not open URL: {err}"), true),
                }
            }
            AppMessage::ArtistProfileLoaded(user_id, res) => {
                self.loading_artist = false;
                match res {
                    Ok(profile) => {
                        if let Some(url) = profile.display_avatar() {
                            self.request_artwork_url(url);
                        }
                        if let Some(banner) = profile.banner_url.clone() {
                            self.request_artwork_url(banner);
                        }
                        if self.active_tab == NavTab::Artist
                            || self.nav_history.get(self.nav_history_idx)
                                == Some(&NavRoute::Artist(user_id))
                        {
                            self.artist_profile = Some(profile);
                        }
                    }
                    Err(err) => {
                        self.artist_error = Some(err.clone());
                        self.show_toast(format!("Artist error: {err}"), true);
                    }
                }
            }
            AppMessage::ArtistTracksLoaded {
                user_id,
                tab,
                append,
                result,
            } => {
                if self.artist_profile.as_ref().map(|p| p.id) != Some(user_id)
                    && self.nav_history.get(self.nav_history_idx)
                        != Some(&NavRoute::Artist(user_id))
                {
                    return;
                }
                self.loading_artist_tab = false;
                self.loading_artist_more = false;
                match result {
                    Ok(page) => {
                        for t in &page.items {
                            self.request_artwork(t);
                        }
                        let (list, next) = match tab {
                            ArtistTab::Popular => {
                                (&mut self.artist_top_tracks, &mut self.artist_top_tracks_next)
                            }
                            ArtistTab::Likes => {
                                (&mut self.artist_likes, &mut self.artist_likes_next)
                            }
                            ArtistTab::Reposts => {
                                (&mut self.artist_reposts, &mut self.artist_reposts_next)
                            }
                            _ => (&mut self.artist_tracks, &mut self.artist_tracks_next),
                        };
                        if append {
                            let existing: HashSet<u64> = list.iter().map(|t| t.id).collect();
                            for t in page.items {
                                if !existing.contains(&t.id) {
                                    list.push(t);
                                }
                            }
                        } else {
                            *list = page.items;
                        }
                        *next = page.next_href;
                    }
                    Err(err) => self.show_toast(format!("Failed to load tracks: {err}"), true),
                }
            }
            AppMessage::ArtistPlaylistsLoaded {
                user_id,
                tab,
                append,
                result,
            } => {
                if self.artist_profile.as_ref().map(|p| p.id) != Some(user_id)
                    && self.nav_history.get(self.nav_history_idx)
                        != Some(&NavRoute::Artist(user_id))
                {
                    return;
                }
                self.loading_artist_tab = false;
                self.loading_artist_more = false;
                match result {
                    Ok(page) => {
                        for p in &page.items {
                            if let Some(url) = p.display_artwork() {
                                self.request_artwork_url(url);
                            }
                        }
                        let (list, next) = if tab == ArtistTab::Albums {
                            (&mut self.artist_albums, &mut self.artist_albums_next)
                        } else {
                            (&mut self.artist_playlists, &mut self.artist_playlists_next)
                        };
                        if append {
                            let existing: HashSet<u64> = list.iter().map(|p| p.id).collect();
                            for p in page.items {
                                if !existing.contains(&p.id) {
                                    list.push(p);
                                }
                            }
                        } else {
                            *list = page.items;
                        }
                        *next = page.next_href;
                    }
                    Err(err) => self.show_toast(format!("Failed to load sets: {err}"), true),
                }
            }
            AppMessage::ArtistUsersLoaded {
                user_id,
                tab,
                append,
                result,
            } => {
                if self.artist_profile.as_ref().map(|p| p.id) != Some(user_id)
                    && self.nav_history.get(self.nav_history_idx)
                        != Some(&NavRoute::Artist(user_id))
                {
                    return;
                }
                self.loading_artist_tab = false;
                self.loading_artist_more = false;
                match result {
                    Ok(page) => {
                        for u in &page.items {
                            if let Some(url) = u.display_avatar() {
                                self.request_artwork_url(url);
                            }
                        }
                        let (list, next) = if tab == ArtistTab::Following {
                            (
                                &mut self.artist_followings,
                                &mut self.artist_followings_next,
                            )
                        } else {
                            (&mut self.artist_followers, &mut self.artist_followers_next)
                        };
                        if append {
                            let existing: HashSet<u64> = list.iter().map(|u| u.id).collect();
                            for u in page.items {
                                if !existing.contains(&u.id) {
                                    list.push(u);
                                }
                            }
                        } else {
                            *list = page.items;
                        }
                        *next = page.next_href;
                    }
                    Err(err) => self.show_toast(format!("Failed to load users: {err}"), true),
                }
            }
            AppMessage::TrackDetailLoaded(track_id, res) => {
                self.loading_track_detail = false;
                match res {
                    Ok(track) => {
                        self.request_artwork(&track);
                        self.ensure_waveform(&track);
                        if self.nav_history.get(self.nav_history_idx)
                            == Some(&NavRoute::Track(track_id))
                            || self.track_detail.as_ref().map(|t| t.id) == Some(track_id)
                        {
                            self.track_detail = Some(track);
                        }
                    }
                    Err(err) => self.show_toast(format!("Track error: {err}"), true),
                }
            }
            AppMessage::TrackCommentsLoaded {
                track_id,
                append,
                result,
            } => {
                self.loading_track_comments = false;
                let active_id = self
                    .track_detail
                    .as_ref()
                    .or(self.current_track.as_ref())
                    .map(|t| t.id);
                if active_id != Some(track_id) {
                    return;
                }
                if let Ok(page) = result {
                    for c in &page.items {
                        if let Some(url) = c.user.display_avatar() {
                            self.request_artwork_url(url);
                        }
                    }
                    if append {
                        let existing: HashSet<u64> =
                            self.track_comments.iter().map(|c| c.id).collect();
                        for c in page.items {
                            if !existing.contains(&c.id) {
                                self.track_comments.push(c);
                            }
                        }
                    } else {
                        self.track_comments = page.items;
                    }
                    self.track_comments_next = page.next_href;
                }
            }
            AppMessage::TrackRelatedLoaded(track_id, result) => {
                let active_id = self
                    .track_detail
                    .as_ref()
                    .or(self.current_track.as_ref())
                    .map(|t| t.id);
                if active_id != Some(track_id) {
                    return;
                }
                if let Ok(tracks) = result {
                    for t in &tracks {
                        self.request_artwork(t);
                    }
                    self.track_related = tracks;
                }
            }
            AppMessage::CommentPosted(track_id, result) => {
                self.posting_comment = false;
                match result {
                    Ok(comment) => {
                        self.comment_input.clear();
                        if self.track_detail.as_ref().map(|t| t.id) == Some(track_id) {
                            self.track_comments.insert(0, comment);
                        }
                        self.show_toast("Comment posted", false);
                    }
                    Err(err) => self.show_toast(format!("Failed to post comment: {err}"), true),
                }
            }
            AppMessage::CommentDeleted(track_id, comment_id, result) => match result {
                Ok(()) => {
                    if self.track_detail.as_ref().map(|t| t.id) == Some(track_id) {
                        self.track_comments.retain(|c| c.id != comment_id);
                    }
                    self.show_toast("Comment deleted", false);
                }
                Err(err) => self.show_toast(format!("Failed to delete comment: {err}"), true),
            },
            AppMessage::LikesLoaded { append, result } => {
                self.loading_likes = false;
                self.loading_more_likes = false;
                match result {
                    Ok(page) => {
                        self.likes_error = None;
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
                            self.likes = page.items;
                        }
                        self.likes_next_href = page.next_href;
                    }
                    Err(err) => {
                        self.likes_error = Some(err.clone());
                        self.show_toast(format!("Likes error: {err}"), true);
                    }
                }
            }
            AppMessage::LikedSetsLoaded { append, result } => {
                self.loading_liked_sets = false;
                if let Ok(page) = result {
                    for pl in &page.items {
                        if let Some(url) = pl.display_artwork() {
                            self.request_artwork_url(url);
                        }
                        self.liked_playlist_ids.insert(pl.id);
                    }
                    if append {
                        let existing: HashSet<u64> =
                            self.liked_sets.iter().map(|p| p.id).collect();
                        for p in page.items {
                            if !existing.contains(&p.id) {
                                self.liked_sets.push(p);
                            }
                        }
                    } else {
                        self.liked_sets = page.items;
                    }
                    self.liked_sets_next_href = page.next_href;
                }
            }
            AppMessage::FollowingLoaded { append, result } => {
                self.loading_following = false;
                if let Ok(page) = result {
                    for u in &page.items {
                        if let Some(url) = u.display_avatar() {
                            self.request_artwork_url(url);
                        }
                        self.following_ids.insert(u.id);
                    }
                    if append {
                        let existing: HashSet<u64> =
                            self.following_users.iter().map(|u| u.id).collect();
                        for u in page.items {
                            if !existing.contains(&u.id) {
                                self.following_users.push(u);
                            }
                        }
                    } else {
                        self.following_users = page.items;
                    }
                    self.following_next_href = page.next_href;
                }
            }
            AppMessage::MyRepostsLoaded { append, result } => {
                if let Ok(page) = result {
                    for t in &page.items {
                        self.request_artwork(t);
                        self.reposted_track_ids.insert(t.id);
                    }
                    if append {
                        let existing: HashSet<u64> =
                            self.my_reposts.iter().map(|t| t.id).collect();
                        for t in page.items {
                            if !existing.contains(&t.id) {
                                self.my_reposts.push(t);
                            }
                        }
                    } else {
                        self.my_reposts = page.items;
                    }
                    self.my_reposts_next_href = page.next_href;
                }
            }
            AppMessage::HistoryLoaded(result) => {
                self.loading_history = false;
                if let Ok(tracks) = result
                    && !tracks.is_empty()
                {
                    for t in &tracks {
                        self.request_artwork(t);
                    }
                    self.history_tracks = tracks;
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
            AppMessage::PlaylistDetailLoaded(res) | AppMessage::PlaylistHydrated(res) => {
                self.loading_playlist_detail = false;
                match res {
                    Ok(pl) => {
                        for t in &pl.tracks {
                            self.request_artwork(t);
                        }
                        if let Some(slot) = self.playlists.iter_mut().find(|p| p.id == pl.id) {
                            *slot = pl.clone();
                        }
                        if self.selected_playlist.as_ref().map(|p| p.id) == Some(pl.id)
                            || self.selected_playlist.is_none()
                                && self.active_tab == NavTab::Playlists
                        {
                            self.selected_playlist = Some(pl);
                        }
                    }
                    Err(err) => {
                        self.show_toast(format!("Failed to load full playlist: {err}"), true)
                    }
                }
            }
            AppMessage::PlaylistCreated {
                track_to_add,
                result,
            } => match result {
                Ok(pl) => {
                    let msg = if let Some(t) = track_to_add {
                        format!("Created \"{}\" with \"{}\"", pl.title, t.title)
                    } else {
                        format!("Created playlist \"{}\"", pl.title)
                    };
                    self.playlists.insert(0, pl.clone());
                    self.selected_playlist = Some(pl.clone());
                    self.navigate_route(NavRoute::PlaylistDetail(pl.id), true);
                    self.show_toast(msg, false);
                }
                Err(err) => self.show_toast(format!("Create playlist failed: {err}"), true),
            },
            AppMessage::PlaylistUpdated(result) => match result {
                Ok(pl) => {
                    if let Some(slot) = self.playlists.iter_mut().find(|p| p.id == pl.id) {
                        *slot = pl.clone();
                    }
                    if self.selected_playlist.as_ref().map(|p| p.id) == Some(pl.id) {
                        self.selected_playlist = Some(pl.clone());
                    }
                    self.show_toast(format!("Updated \"{}\"", pl.title), false);
                }
                Err(err) => self.show_toast(format!("Update playlist failed: {err}"), true),
            },
            AppMessage::PlaylistDeleted(playlist_id, result) => match result {
                Ok(()) => {
                    self.playlists.retain(|p| p.id != playlist_id);
                    if self.selected_playlist.as_ref().map(|p| p.id) == Some(playlist_id) {
                        self.navigate_route(NavRoute::Playlists, true);
                    }
                    self.show_toast("Playlist deleted", false);
                }
                Err(err) => self.show_toast(format!("Delete playlist failed: {err}"), true),
            },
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
            AppMessage::PlaylistLikeSynced {
                playlist_id,
                desired_liked,
                result,
            } => {
                if let Err(err) = result {
                    if desired_liked {
                        self.liked_playlist_ids.remove(&playlist_id);
                    } else {
                        self.liked_playlist_ids.insert(playlist_id);
                    }
                    self.show_toast(format!("Could not sync playlist like: {err}"), true);
                }
            }
            AppMessage::FollowSynced {
                user,
                desired_followed,
                result,
            } => {
                if let Err(err) = result {
                    if desired_followed {
                        self.following_ids.remove(&user.id);
                        self.following_users.retain(|u| u.id != user.id);
                    } else {
                        self.following_ids.insert(user.id);
                        if !self.following_users.iter().any(|u| u.id == user.id) {
                            self.following_users.insert(0, user);
                        }
                    }
                    self.show_toast(format!("Could not sync follow: {err}"), true);
                }
            }
            AppMessage::RepostTrackSynced {
                track,
                desired_reposted,
                result,
            } => {
                if let Err(err) = result {
                    if desired_reposted {
                        self.reposted_track_ids.remove(&track.id);
                        self.my_reposts.retain(|t| t.id != track.id);
                    } else {
                        self.reposted_track_ids.insert(track.id);
                        if !self.my_reposts.iter().any(|t| t.id == track.id) {
                            self.my_reposts.insert(0, track);
                        }
                    }
                    self.show_toast(format!("Could not sync repost: {err}"), true);
                }
            }
            AppMessage::RepostPlaylistSynced {
                playlist_id,
                desired_reposted,
                result,
            } => {
                if let Err(err) = result {
                    if desired_reposted {
                        self.reposted_playlist_ids.remove(&playlist_id);
                    } else {
                        self.reposted_playlist_ids.insert(playlist_id);
                    }
                    self.show_toast(format!("Could not sync repost: {err}"), true);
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
                    let pal = (self.hero_artwork_url.as_deref() != Some(url.as_str())
                        || self.hero_artwork_image.is_none())
                    .then(|| derive_palette_from_accent(new_accent));
                    self.set_ambient_target(Some(new_accent), pal);
                }
            }
            AppMessage::HeroArtworkLoaded(url, hero) => {
                if self.hero_artwork_url.as_deref() != Some(url.as_str()) {
                    return;
                }
                if let Some(h) = hero {
                    self.set_ambient_target(None, Some(h.palette));
                    self.hero_artwork_image = Some(h.image);
                }
            }
            AppMessage::LyricsLoaded(track_id, state) => {
                self.lyrics_cache.insert(track_id, state);
                if self.current_track.as_ref().map(|t| t.id) == Some(track_id) {
                    self.lyrics_last_active_idx = None;
                    self.lyrics_current_scroll_y = 0.0;
                    self.lyrics_scroll_velocity = 0.0;
                    self.lyrics_visual_alphas.clear();
                    self.lyrics_visual_track_id = None;
                    self.lyrics_scroll_handle
                        .set_offset(gpui::point(px(0.0), px(0.0)));
                }
            }
            AppMessage::WaveformLoaded(track_id, wf) => {
                self.waveforms.insert(track_id, wf);
                self.waveform_samples_cache
                    .retain(|&(id, _), _| id != track_id);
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
                    Ok(StreamResolution::Direct { url }) => {
                        self.active_drm_substitute = None;
                        self.audio.load(url, title, duration_sec);
                    }
                    Ok(StreamResolution::Alternative { url, track: alt }) => {
                        let alt_title = format!("{} - {}", alt.user.username, alt.title);
                        let alt_duration_sec = if alt.duration_ms > 0 {
                            (alt.duration_ms / 1000) as f64
                        } else {
                            duration_sec
                        };
                        let notice = format!(
                            "DRM track — playing non-DRM version: \"{}\" by {}",
                            alt.title, alt.user.username
                        );
                        self.active_drm_substitute = Some(alt);
                        self.player.duration_sec = alt_duration_sec;
                        self.audio.load(url, alt_title, alt_duration_sec);
                        self.show_toast(notice, false);
                    }
                    Err(err) => {
                        self.active_drm_substitute = None;
                        self.player.status = PlaybackStatus::Stopped;
                        self.player_pos_anchor = None;
                        self.playback_tick_task = None;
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
                    } else if !snap.mpv_available && self.player.mpv_available {
                        self.show_toast(
                            "mpv is not installed — audio playback requires mpv on PATH.",
                            true,
                        );
                    }
                    let prev_status = self.player.status;
                    let now = std::time::Instant::now();
                    if snap.status == PlaybackStatus::Playing {
                        let next_anchor = if prev_status == PlaybackStatus::Playing
                            && let Some((anchor_pos, anchor_at)) = self.player_pos_anchor
                        {
                            let extrapolated = anchor_pos + anchor_at.elapsed().as_secs_f64();
                            let drift = snap.position_sec - extrapolated;
                            if drift.abs() > 0.08 {
                                (snap.position_sec, now)
                            } else {
                                (extrapolated + drift * 0.5, now)
                            }
                        } else {
                            (snap.position_sec, now)
                        };
                        self.player_pos_anchor = Some(next_anchor);
                    } else {
                        self.player_pos_anchor = None;
                    }
                    self.player = snap;
                    self.sync_playback_ticker(cx);
                    self.sync_media_controls(false);
                }
                AudioEvent::TrackEnded => {
                    self.handle_track_ended();
                }
            },
            AppMessage::MediaControl(event) => {
                self.handle_media_control(event, cx);
            }
            AppMessage::Tray(event) => {
                self.handle_tray_event(event, cx);
            }
        }
    }

    pub(crate) fn attach_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.window_handle = window.window_handle();
        self.saved_window_bounds = Some(window.window_bounds());
        configure_window_chrome(window);
        self.focus_handle.focus(window, cx);
        self.set_window_visible(true);

        let weak = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |view, cx| view.request_close_window(window, cx))
                .unwrap_or(true)
        });
    }

    pub(crate) fn set_window_visible(&mut self, visible: bool) {
        self.window_visible = visible;
        self.sync_tray_state();
    }

    pub(crate) fn request_close_window(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.config.close_to_tray && self.tray.is_available() {
            self.saved_window_bounds = Some(window.window_bounds());
            self.set_window_visible(false);
            #[cfg(target_os = "windows")]
            {
                crate::tray::hide_window(window);
                return false;
            }
            #[cfg(not(target_os = "windows"))]
            {
                return true;
            }
        }
        self.shutdown_tray();
        cx.quit();
        true
    }

    pub(crate) fn shutdown_tray(&mut self) {
        self.tray.shutdown();
    }

    fn build_tray_state(&self) -> TrayState {
        let is_playing = matches!(
            self.player.status,
            PlaybackStatus::Playing | PlaybackStatus::Loading
        );
        let tooltip = if let Some(track) = self.current_track.as_ref() {
            format!("Soundrust — {} · {}", track.title, track.user.username)
        } else {
            "Soundrust".to_string()
        };
        TrayState {
            window_visible: self.window_visible,
            is_playing,
            has_track: self.current_track.is_some(),
            tooltip,
        }
    }

    pub(crate) fn sync_tray_state(&mut self) {
        let state = self.build_tray_state();
        self.tray.update(state);
    }

    fn handle_tray_event(&mut self, event: TrayEvent, cx: &mut Context<Self>) {
        match event {
            TrayEvent::ToggleWindow => {
                if self.window_visible {
                    cx.defer(|cx| {
                        crate::hide_main_window(cx);
                    });
                } else {
                    cx.defer(|cx| {
                        crate::restore_main_window(cx);
                    });
                }
            }
            TrayEvent::PlayPause => {
                self.toggle_play_pause();
            }
            TrayEvent::Next => {
                self.play_next();
            }
            TrayEvent::Previous => {
                self.play_prev();
            }
            TrayEvent::Quit => {
                self.shutdown_tray();
                cx.quit();
            }
        }
    }

    pub(crate) fn sync_media_controls(&mut self, force: bool) {
        let pos = self.smooth_position_sec();
        if let Some(controls) = self.media_controls.as_mut() {
            controls.sync_metadata(self.current_track.as_ref(), self.player.duration_sec);
            controls.sync_playback(
                self.player.status,
                pos,
                self.player.volume,
                self.player.muted,
                force,
            );
        }
        self.sync_tray_state();
    }

    fn handle_media_control(&mut self, event: MediaControlEvent, cx: &mut Context<Self>) {
        match event {
            MediaControlEvent::Play => {
                if self.current_track.is_none() {
                    if !self.queue.is_empty() {
                        self.play_queue_index(0);
                    } else if !self.discover_tracks.is_empty() {
                        self.play_track_from_list(self.discover_tracks.clone(), 0);
                    }
                } else if self.player.status == PlaybackStatus::Stopped {
                    if let Some(idx) = self.current_index {
                        self.play_queue_index(idx);
                    }
                } else {
                    self.audio.set_paused(false);
                }
            }
            MediaControlEvent::Pause => {
                if self.current_track.is_some() {
                    self.audio.set_paused(true);
                }
            }
            MediaControlEvent::Toggle => self.toggle_play_pause(),
            MediaControlEvent::Next => self.play_next(),
            MediaControlEvent::Previous => self.play_prev(),
            MediaControlEvent::Stop => {
                self.audio.stop();
                self.player.status = PlaybackStatus::Stopped;
                self.player_pos_anchor = None;
                self.playback_tick_task = None;
                self.player.position_sec = 0.0;
                self.sync_media_controls(true);
            }
            MediaControlEvent::Seek(direction) => {
                self.seek_by_delta(direction, 10.0);
            }
            MediaControlEvent::SeekBy(direction, delta) => {
                self.seek_by_delta(direction, delta.as_secs_f64());
            }
            MediaControlEvent::SetPosition(pos) => {
                if self.current_track.is_some() {
                    let target = pos.0.as_secs_f64().clamp(0.0, self.player.duration_sec.max(0.0));
                    self.set_player_position_anchor(target);
                    self.audio.seek_to(target);
                    self.sync_media_controls(true);
                }
            }
            MediaControlEvent::SetVolume(vol) => {
                self.set_volume(vol as f32);
            }
            MediaControlEvent::Raise => {
                cx.defer(|cx| {
                    crate::restore_main_window(cx);
                });
            }
            MediaControlEvent::Quit => {
                self.shutdown_tray();
                cx.quit();
            }
            _ => {}
        }
    }

    fn seek_by_delta(&mut self, direction: SeekDirection, seconds: f64) {
        if self.current_track.is_none() {
            return;
        }
        let current = self.smooth_position_sec();
        let dur = self.player.duration_sec.max(0.0);
        let target = match direction {
            SeekDirection::Forward => (current + seconds).min(dur),
            SeekDirection::Backward => (current - seconds).max(0.0),
        };
        self.set_player_position_anchor(target);
        self.audio.seek_to(target);
        self.sync_media_controls(true);
    }

    pub(crate) fn show_toast(&mut self, text: impl Into<String>, is_error: bool) {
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

    pub(crate) fn waveform_samples(&mut self, track_id: u64, bars: usize) -> Arc<[f32]> {
        if let Some(cached) = self.waveform_samples_cache.get(&(track_id, bars)) {
            return cached.clone();
        }
        let samples: Arc<[f32]> = if let Some(wf) = self.waveforms.get(&track_id)
            && !wf.samples.is_empty()
        {
            if wf.samples.len() == bars {
                wf.samples.as_slice().into()
            } else {
                WaveformData::from_raw_samples(&wf.samples, bars)
                    .samples
                    .into()
            }
        } else {
            WaveformData::synthetic(track_id, bars).samples.into()
        };
        self.waveform_samples_cache
            .insert((track_id, bars), samples.clone());
        samples
    }

    pub(crate) fn artwork_for(&mut self, track: &Track) -> Option<CachedArtwork> {
        let url = track.display_artwork()?;
        if let Some(cached) = self.artwork_cache.get(&url) {
            return Some(cached);
        }
        self.request_artwork_url(url);
        None
    }

    pub(crate) fn artwork_by_url(&mut self, url: Option<String>) -> Option<CachedArtwork> {
        let u = url?;
        if let Some(cached) = self.artwork_cache.get(&u) {
            return Some(cached);
        }
        self.request_artwork_url(u);
        None
    }

    fn record_history(&mut self, track: &Track) {
        self.config.local_history.retain(|t| t.id != track.id);
        self.config.local_history.insert(0, track.clone());
        self.config.local_history.truncate(50);
        let _ = save_config(&self.config);
        self.history_tracks.retain(|t| t.id != track.id);
        self.history_tracks.insert(0, track.clone());
        self.history_tracks.truncate(50);
    }

    fn record_recent_search_item(&mut self, item: RecentSearchItem) {
        push_recent_search_item(&mut self.config.recent_search_items, item);
        let _ = save_config(&self.config);
    }

    pub(crate) fn record_recent_artist(&mut self, user: &UserSummary) {
        if user.id == 0 {
            return;
        }
        self.record_recent_search_item(RecentSearchItem::Artist { user: user.clone() });
    }

    pub(crate) fn record_recent_playlist(&mut self, playlist: &Playlist) {
        if playlist.id == 0 {
            return;
        }
        self.record_recent_search_item(RecentSearchItem::Playlist {
            playlist: compact_playlist_for_recent(playlist),
        });
    }

    pub(crate) fn record_recent_track(&mut self, track: &Track) {
        if track.id == 0 {
            return;
        }
        self.record_recent_search_item(RecentSearchItem::Track {
            track: track.clone(),
        });
    }

    fn clear_search_history(&mut self) {
        self.config.recent_searches.clear();
        self.config.recent_search_items.clear();
        let _ = save_config(&self.config);
        self.show_toast("Search history cleared", false);
    }

    pub(crate) fn play_track_from_list(&mut self, list: Vec<Track>, index: usize) {
        if index >= list.len() {
            return;
        }
        self.queue = list;
        self.play_queue_index(index);
    }

    pub(crate) fn smooth_position_sec(&self) -> f64 {
        let dur = self.player.duration_sec.max(0.0);
        let raw = if self.player.status == PlaybackStatus::Playing {
            if let Some((pos, at)) = self.player_pos_anchor {
                pos + at.elapsed().as_secs_f64()
            } else {
                self.player.position_sec
            }
        } else {
            self.player.position_sec
        };
        if dur > 0.0 {
            raw.clamp(0.0, dur)
        } else {
            raw.max(0.0)
        }
    }

    pub(crate) fn set_player_position_anchor(&mut self, pos: f64) {
        self.player.position_sec = pos.max(0.0);
        if self.player.status == PlaybackStatus::Playing {
            self.player_pos_anchor = Some((self.player.position_sec, std::time::Instant::now()));
        } else {
            self.player_pos_anchor = None;
        }
    }

    fn sync_playback_ticker(&mut self, cx: &mut Context<Self>) {
        if self.player.status == PlaybackStatus::Playing {
            if self.playback_tick_task.is_none() {
                self.playback_tick_task = Some(cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(33))
                            .await;
                        let keep_going = this
                            .update(cx, |view, cx| {
                                if view.player.status == PlaybackStatus::Playing {
                                    if !view.now_playing_open {
                                        cx.notify();
                                    }
                                    true
                                } else {
                                    view.playback_tick_task = None;
                                    false
                                }
                            })
                            .unwrap_or(false);
                        if !keep_going {
                            break;
                        }
                    }
                }));
            }
        } else {
            self.playback_tick_task = None;
        }
    }

    pub(crate) fn seek_track(&mut self, track: Track, list: Vec<Track>, index: usize, ratio: f32) {
        let clamped = ratio.clamp(0.0, 1.0);
        let is_current = self.current_track.as_ref().map(|t| t.id) == Some(track.id);
        let duration = (track.duration_ms / 1000) as f64;
        if is_current {
            let target = clamped as f64 * self.player.duration_sec.max(duration);
            self.set_player_position_anchor(target);
            self.audio.seek_to(target);
            self.sync_media_controls(true);
        } else {
            self.play_track_from_list(list, index);
            if duration > 0.0 {
                self.audio.seek_to(clamped as f64 * duration);
            }
        }
    }

    pub(crate) fn seek_callback(
        &self,
        cx: &mut Context<Self>,
        track: Track,
        list: Rc<[Track]>,
        index: usize,
    ) -> SeekCallback {
        let weak = cx.entity().downgrade();
        Rc::new(move |ratio, _window, cx| {
            let _ = weak.update(cx, |this, cx| {
                if this.active_tab == NavTab::Search {
                    this.record_recent_track(&track);
                }
                this.seek_track(track.clone(), list.to_vec(), index, ratio);
                cx.notify();
            });
        })
    }

    pub(crate) fn lyrics_offset_for(&self, track_id: u64) -> i64 {
        self.lyrics_offset_ms.get(&track_id).copied().unwrap_or(0)
    }

    pub(crate) fn adjust_lyrics_offset(&mut self, track_id: u64, delta_ms: i64) {
        let next = (self.lyrics_offset_for(track_id) + delta_ms).clamp(-15_000, 15_000);
        if next == 0 {
            self.lyrics_offset_ms.remove(&track_id);
        } else {
            self.lyrics_offset_ms.insert(track_id, next);
        }
    }

    pub(crate) fn reset_lyrics_offset(&mut self, track_id: u64) {
        self.lyrics_offset_ms.remove(&track_id);
    }

    pub(crate) fn open_now_playing(&mut self, _cx: &mut Context<Self>) {
        let Some(track) = self.current_track.clone() else {
            return;
        };
        if !self.now_playing_open {
            self.now_playing_open = true;
            self.now_playing_open_gen = self.now_playing_open_gen.wrapping_add(1).max(1);
            self.now_playing_opened_at = std::time::Instant::now();
            self.now_playing_last_frame_at = None;
            self.lyrics_last_active_idx = None;
            self.lyrics_auto_scroll_paused_until = None;
            self.lyrics_current_scroll_y = 0.0;
            self.lyrics_scroll_velocity = 0.0;
            self.lyrics_visual_alphas.clear();
            self.lyrics_visual_track_id = None;
            self.lyrics_scroll_handle
                .set_offset(gpui::point(px(0.0), px(0.0)));
        }
        self.request_hero_artwork(&track);
        self.fetch_lyrics_for_track(&track, false);
    }

    pub(crate) fn close_now_playing(&mut self) {
        self.now_playing_open = false;
        self.now_playing_last_frame_at = None;
        self.lyrics_search_open = false;
        if self.active_input == ActiveInput::LyricsSearch {
            self.active_input = ActiveInput::None;
            self.input_select_all = false;
        }
    }

    pub(crate) fn toggle_now_playing(&mut self, cx: &mut Context<Self>) {
        if self.now_playing_open {
            self.close_now_playing();
        } else {
            self.open_now_playing(cx);
        }
    }

    pub(crate) fn toggle_lyrics_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.lyrics_search_open = !self.lyrics_search_open;
        if self.lyrics_search_open {
            if self.lyrics_search_input.is_empty()
                && let Some(track) = &self.current_track
            {
                self.lyrics_search_input = format!("{} {}", track.user.username, track.title);
            }
            self.active_input = ActiveInput::LyricsSearch;
            self.input_select_all = true;
            self.focus_handle.focus(window, cx);
        } else if self.active_input == ActiveInput::LyricsSearch {
            self.active_input = ActiveInput::None;
            self.input_select_all = false;
        }
    }

    pub(crate) fn submit_lyrics_search(&mut self) {
        let Some(track) = self.current_track.clone() else {
            return;
        };
        let query = self.lyrics_search_input.trim().to_string();
        if query.is_empty() {
            return;
        }
        let track_id = track.id;
        let duration_sec = (track.duration_ms / 1000) as f64;
        self.lyrics_cache.insert(track_id, LyricsState::Loading);
        self.lyrics_last_active_idx = None;
        self.lyrics_current_scroll_y = 0.0;
        self.lyrics_scroll_velocity = 0.0;
        self.lyrics_visual_alphas.clear();
        self.lyrics_visual_track_id = None;
        self.lyrics_auto_scroll_paused_until = None;
        self.active_input = ActiveInput::None;
        self.input_select_all = false;

        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let state = match lyrics::search_lyrics_manual(&query, duration_sec).await {
                Ok(Some(data)) => LyricsState::Loaded(data),
                Ok(None) => LyricsState::NotFound,
                Err(err) => LyricsState::Error(err),
            };
            let _ = tx.send(AppMessage::LyricsLoaded(track_id, state));
        });
    }

    pub(crate) fn request_hero_artwork(&mut self, track: &Track) {
        let Some(url) = track.display_artwork() else {
            self.hero_artwork_url = None;
            self.hero_artwork_image = None;
            self.set_ambient_target(
                None,
                Some(derive_palette_from_accent(placeholder_accent_for(track.id))),
            );
            return;
        };
        if self.hero_artwork_url.as_deref() == Some(url.as_str()) {
            return;
        }
        self.hero_artwork_url = Some(url.clone());
        self.hero_artwork_image = None;
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let hero = fetch_hero_artwork(&url).await;
            let _ = tx.send(AppMessage::HeroArtworkLoaded(url, hero));
        });
    }

    pub(crate) fn fetch_lyrics_for_track(&mut self, track: &Track, force: bool) {
        if !force
            && let Some(existing) = self.lyrics_cache.get(&track.id)
            && !matches!(existing, LyricsState::Error(_))
        {
            return;
        }
        let track_id = track.id;
        let title = track.title.clone();
        let artist = track.user.username.clone();
        let duration_sec = (track.duration_ms / 1000) as f64;
        self.lyrics_cache.insert(track_id, LyricsState::Loading);

        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let state = match lyrics::fetch_lyrics(&title, &artist, duration_sec).await {
                Ok(Some(data)) => LyricsState::Loaded(data),
                Ok(None) => LyricsState::NotFound,
                Err(err) => LyricsState::Error(err),
            };
            let _ = tx.send(AppMessage::LyricsLoaded(track_id, state));
        });
    }

    fn play_queue_index(&mut self, index: usize) {
        let Some(track) = self.queue.get(index).cloned() else {
            return;
        };
        self.current_index = Some(index);
        self.current_track = Some(track.clone());
        self.active_drm_substitute = None;
        self.request_artwork(&track);
        self.ensure_waveform(&track);
        self.record_history(&track);

        if let Some(art) = self.artwork_for(&track) {
            self.set_ambient_target(Some(art.accent), Some(derive_palette_from_accent(art.accent)));
        } else {
            let fallback = placeholder_accent_for(track.id);
            self.set_ambient_target(Some(fallback), Some(derive_palette_from_accent(fallback)));
        }

        self.lyrics_last_active_idx = None;
        self.lyrics_auto_scroll_paused_until = None;
        self.lyrics_current_scroll_y = 0.0;
        self.lyrics_scroll_velocity = 0.0;
        self.lyrics_visual_alphas.clear();
        self.lyrics_visual_track_id = None;
        self.lyrics_search_input.clear();
        self.lyrics_scroll_handle
            .set_offset(gpui::point(px(0.0), px(0.0)));
        self.request_hero_artwork(&track);
        self.fetch_lyrics_for_track(&track, false);

        if self.inspector_tab == InspectorTab::Comments
            || self.inspector_tab == InspectorTab::Related
        {
            self.refresh_track_extras(track.id);
        }

        self.player.status = PlaybackStatus::Loading;
        self.player.position_sec = 0.0;
        self.player_pos_anchor = None;
        self.playback_tick_task = None;
        self.player.duration_sec = (track.duration_ms / 1000) as f64;
        self.player.error = None;
        self.sync_media_controls(true);

        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        let track_id = track.id;
        let title = format!("{} - {}", track.user.username, track.title);
        let duration_sec = (track.duration_ms / 1000) as f64;
        let allow_non_drm_fallback = self.config.find_non_drm_alternative;
        self.rt.spawn(async move {
            let result = client
                .resolve_playable_stream(&track, allow_non_drm_fallback)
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

    pub(crate) fn toggle_play_pause(&mut self) {
        if self.current_track.is_none() {
            if !self.queue.is_empty() {
                self.play_queue_index(0);
            } else if !self.discover_tracks.is_empty() {
                self.play_track_from_list(self.discover_tracks.clone(), 0);
            }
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

    fn handle_track_ended(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        match self.repeat_mode {
            RepeatMode::One => {
                if let Some(idx) = self.current_index {
                    self.play_queue_index(idx);
                }
            }
            RepeatMode::All => self.play_next(),
            RepeatMode::Off => {
                if let Some(idx) = self.current_index
                    && idx + 1 >= self.queue.len()
                    && !self.shuffle
                {
                    return;
                }
                self.play_next();
            }
        }
    }

    pub(crate) fn play_next(&mut self) {
        if self.queue.is_empty() {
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

    pub(crate) fn play_prev(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        if self.player.position_sec > 4.0 {
            self.set_player_position_anchor(0.0);
            self.audio.seek_to(0.0);
            self.sync_media_controls(true);
            return;
        }
        let prev = self
            .current_index
            .map(|i| if i == 0 { self.queue.len() - 1 } else { i - 1 })
            .unwrap_or(0);
        self.play_queue_index(prev);
    }

    pub(crate) fn toggle_like(&mut self, track: &Track) {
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

        if self.auth.authenticated {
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

    fn toggle_playlist_like(&mut self, playlist: &Playlist) {
        if !self.auth.authenticated {
            self.show_toast("Sign in to like playlists", true);
            return;
        }
        let was_liked = self.liked_playlist_ids.contains(&playlist.id);
        let desired_liked = !was_liked;
        if was_liked {
            self.liked_playlist_ids.remove(&playlist.id);
            self.liked_sets.retain(|p| p.id != playlist.id);
        } else {
            self.liked_playlist_ids.insert(playlist.id);
            if !self.liked_sets.iter().any(|p| p.id == playlist.id) {
                self.liked_sets.insert(0, playlist.clone());
            }
        }
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        let user_id = self.auth.user_id;
        let pid = playlist.id;
        self.rt.spawn(async move {
            let result = client
                .set_playlist_liked(user_id, pid, desired_liked)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::PlaylistLikeSynced {
                playlist_id: pid,
                desired_liked,
                result,
            });
        });
    }

    pub(crate) fn toggle_follow(&mut self, user: &UserSummary) {
        if !self.auth.authenticated {
            self.show_toast("Sign in to follow artists", true);
            return;
        }
        let was = self.following_ids.contains(&user.id);
        let desired = !was;
        if was {
            self.following_ids.remove(&user.id);
            self.following_users.retain(|u| u.id != user.id);
            self.show_toast(format!("Unfollowed {}", user.username), false);
        } else {
            self.following_ids.insert(user.id);
            if !self.following_users.iter().any(|u| u.id == user.id) {
                self.following_users.insert(0, user.clone());
            }
            self.show_toast(format!("Following {}", user.username), false);
        }
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        let user_clone = user.clone();
        self.rt.spawn(async move {
            let result = client
                .set_user_followed(user_clone.id, desired)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::FollowSynced {
                user: user_clone,
                desired_followed: desired,
                result,
            });
        });
    }

    pub(crate) fn toggle_repost_track(&mut self, track: &Track) {
        if !self.auth.authenticated {
            self.show_toast("Sign in to repost tracks", true);
            return;
        }
        let was = self.reposted_track_ids.contains(&track.id);
        let desired = !was;
        if was {
            self.reposted_track_ids.remove(&track.id);
            self.my_reposts.retain(|t| t.id != track.id);
            self.show_toast(format!("Removed repost of \"{}\"", track.title), false);
        } else {
            self.reposted_track_ids.insert(track.id);
            if !self.my_reposts.iter().any(|t| t.id == track.id) {
                self.my_reposts.insert(0, track.clone());
            }
            self.show_toast(format!("Reposted \"{}\"", track.title), false);
        }
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        let uid = self.auth.user_id;
        let track_clone = track.clone();
        self.rt.spawn(async move {
            let result = client
                .set_track_reposted(uid, track_clone.id, desired)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::RepostTrackSynced {
                track: track_clone,
                desired_reposted: desired,
                result,
            });
        });
    }

    fn toggle_repost_playlist(&mut self, playlist: &Playlist) {
        if !self.auth.authenticated {
            self.show_toast("Sign in to repost playlists", true);
            return;
        }
        let was = self.reposted_playlist_ids.contains(&playlist.id);
        let desired = !was;
        if was {
            self.reposted_playlist_ids.remove(&playlist.id);
            self.show_toast("Removed repost", false);
        } else {
            self.reposted_playlist_ids.insert(playlist.id);
            self.show_toast(format!("Reposted \"{}\"", playlist.title), false);
        }
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        let uid = self.auth.user_id;
        let pid = playlist.id;
        self.rt.spawn(async move {
            let result = client
                .set_playlist_reposted(uid, pid, desired)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::RepostPlaylistSynced {
                playlist_id: pid,
                desired_reposted: desired,
                result,
            });
        });
    }

    pub(crate) fn add_to_queue(&mut self, track: Track) {
        if !self.queue.iter().any(|t| t.id == track.id) {
            self.queue.push(track.clone());
        }
        self.show_toast(format!("Queued \"{}\"", track.title), false);
    }

    pub(crate) fn play_next_in_queue(&mut self, track: Track) {
        if let Some(pos) = self.queue.iter().position(|t| t.id == track.id) {
            if self.current_index == Some(pos) {
                return;
            }
            self.queue.remove(pos);
            if let Some(cur) = self.current_index
                && pos < cur
            {
                self.current_index = Some(cur - 1);
            }
        }
        let insert_at = self
            .current_index
            .map(|i| (i + 1).min(self.queue.len()))
            .unwrap_or(0);
        self.queue.insert(insert_at, track.clone());
        self.show_toast(format!("Will play \"{}\" next", track.title), false);
    }

    fn move_queue_item(&mut self, idx: usize, delta: isize) {
        let new_idx = idx as isize + delta;
        if new_idx < 0 || new_idx as usize >= self.queue.len() {
            return;
        }
        let target = new_idx as usize;
        self.queue.swap(idx, target);
        if self.current_index == Some(idx) {
            self.current_index = Some(target);
        } else if self.current_index == Some(target) {
            self.current_index = Some(idx);
        }
    }

    fn remove_queue_item(&mut self, idx: usize) {
        if idx >= self.queue.len() {
            return;
        }
        self.queue.remove(idx);
        if let Some(cur) = self.current_index {
            if idx == cur {
                self.current_index = None;
            } else if idx < cur {
                self.current_index = Some(cur - 1);
            }
        }
    }

    pub(crate) fn run_search(&mut self) {
        let query = self.search_query.trim().to_string();
        if query.is_empty() {
            return;
        }
        self.navigate_to(NavTab::Search, None, true);
        self.loading_search = true;

        if looks_like_soundcloud_url(&query) {
            let client = self.client.clone();
            let tx = self.msg_tx.clone();
            self.rt.spawn(async move {
                let res = client.resolve_url(&query).await.map_err(|e| e.to_string());
                let _ = tx.send(AppMessage::UrlResolved(res));
            });
            return;
        }

        push_recent_query(&mut self.config.recent_searches, query.clone());
        let _ = save_config(&self.config);

        self.search_tracks.clear();
        self.search_tracks_next = None;
        self.search_users.clear();
        self.search_users_next = None;
        self.search_playlists.clear();
        self.search_playlists_next = None;
        self.search_albums.clear();
        self.search_albums_next = None;

        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        let q = query.clone();
        self.rt.spawn(async move {
            let (tracks_res, users_res, pl_res, alb_res) = tokio::join!(
                client.search_tracks_page(&q, None, 24),
                client.search_users_page(&q, None, 20),
                client.search_playlists_page(&q, None, 16),
                client.search_albums_page(&q, None, 16),
            );
            let tracks_res = tracks_res.map_err(|e| e.to_string());
            let users_res = users_res.map_err(|e| e.to_string());
            let pl_res = pl_res.map_err(|e| e.to_string());
            let alb_res = alb_res.map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::SearchTracksLoaded {
                query: q.clone(),
                append: false,
                result: tracks_res,
            });
            let _ = tx.send(AppMessage::SearchUsersLoaded {
                query: q.clone(),
                append: false,
                result: users_res,
            });
            let _ = tx.send(AppMessage::SearchPlaylistsLoaded {
                query: q.clone(),
                append: false,
                is_album: false,
                result: pl_res,
            });
            let _ = tx.send(AppMessage::SearchPlaylistsLoaded {
                query: q,
                append: false,
                is_album: true,
                result: alb_res,
            });
        });
    }

    fn load_more_search(&mut self) {
        if self.loading_more_search {
            return;
        }
        let q = self.search_query.trim().to_string();
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        match self.search_tab {
            SearchTab::All | SearchTab::Tracks => {
                let Some(next) = self.search_tracks_next.clone() else {
                    return;
                };
                self.loading_more_search = true;
                self.rt.spawn(async move {
                    let result = client
                        .search_tracks_page(&q, Some(&next), 24)
                        .await
                        .map_err(|e| e.to_string());
                    let _ = tx.send(AppMessage::SearchTracksLoaded {
                        query: q,
                        append: true,
                        result,
                    });
                });
            }
            SearchTab::Artists => {
                let Some(next) = self.search_users_next.clone() else {
                    return;
                };
                self.loading_more_search = true;
                self.rt.spawn(async move {
                    let result = client
                        .search_users_page(&q, Some(&next), 20)
                        .await
                        .map_err(|e| e.to_string());
                    let _ = tx.send(AppMessage::SearchUsersLoaded {
                        query: q,
                        append: true,
                        result,
                    });
                });
            }
            SearchTab::Playlists => {
                let Some(next) = self.search_playlists_next.clone() else {
                    return;
                };
                self.loading_more_search = true;
                self.rt.spawn(async move {
                    let result = client
                        .search_playlists_page(&q, Some(&next), 16)
                        .await
                        .map_err(|e| e.to_string());
                    let _ = tx.send(AppMessage::SearchPlaylistsLoaded {
                        query: q,
                        append: true,
                        is_album: false,
                        result,
                    });
                });
            }
            SearchTab::Albums => {
                let Some(next) = self.search_albums_next.clone() else {
                    return;
                };
                self.loading_more_search = true;
                self.rt.spawn(async move {
                    let result = client
                        .search_albums_page(&q, Some(&next), 16)
                        .await
                        .map_err(|e| e.to_string());
                    let _ = tx.send(AppMessage::SearchPlaylistsLoaded {
                        query: q,
                        append: true,
                        is_album: true,
                        result,
                    });
                });
            }
        }
    }

    fn refresh_likes(&mut self) {
        if !self.auth.authenticated && self.config.oauth_token.is_none() {
            return;
        }
        self.loading_likes = true;
        self.likes_error = None;
        self.likes_next_href = None;
        let user_id = self.auth.user_id;
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let result = client
                .fetch_likes_page(user_id, None, 50)
                .await
                .map_err(|e| e.to_string());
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
        let user_id = self.auth.user_id;
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let result = client
                .fetch_likes_page(user_id, Some(&next), 50)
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

    fn refresh_liked_sets(&mut self) {
        if !self.auth.authenticated {
            return;
        }
        self.loading_liked_sets = true;
        let uid = self.auth.user_id;
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let result = client
                .fetch_liked_playlists_page(uid, None, 30)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::LikedSetsLoaded {
                append: false,
                result,
            });
        });
    }

    fn load_more_liked_sets(&mut self) {
        let Some(next) = self.liked_sets_next_href.clone() else {
            return;
        };
        if self.loading_liked_sets {
            return;
        }
        self.loading_liked_sets = true;
        let uid = self.auth.user_id;
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let result = client
                .fetch_liked_playlists_page(uid, Some(&next), 30)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::LikedSetsLoaded {
                append: true,
                result,
            });
        });
    }

    fn refresh_my_reposts(&mut self) {
        let Some(uid) = self.auth.user_id else {
            return;
        };
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let result = client
                .fetch_user_reposts_page(uid, None, 30)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::MyRepostsLoaded {
                append: false,
                result,
            });
        });
    }

    fn load_more_my_reposts(&mut self) {
        let Some(uid) = self.auth.user_id else {
            return;
        };
        let Some(next) = self.my_reposts_next_href.clone() else {
            return;
        };
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let result = client
                .fetch_user_reposts_page(uid, Some(&next), 30)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::MyRepostsLoaded {
                append: true,
                result,
            });
        });
    }

    fn refresh_following(&mut self) {
        let Some(uid) = self.auth.user_id else {
            return;
        };
        self.loading_following = true;
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let result = client
                .fetch_user_followings_page(uid, None, 50)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::FollowingLoaded {
                append: false,
                result,
            });
        });
    }

    fn load_more_following(&mut self) {
        let Some(uid) = self.auth.user_id else {
            return;
        };
        let Some(next) = self.following_next_href.clone() else {
            return;
        };
        self.loading_following = true;
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let result = client
                .fetch_user_followings_page(uid, Some(&next), 50)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::FollowingLoaded {
                append: true,
                result,
            });
        });
    }

    fn refresh_history(&mut self) {
        self.loading_history = true;
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let res = client
                .fetch_play_history(40)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::HistoryLoaded(res));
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

    pub(crate) fn save_credentials(&mut self) {
        let cid = Some(self.client_id_input.trim().to_string()).filter(|s| !s.is_empty());
        let raw_tok = self.oauth_token_input.trim();
        let tok = if raw_tok.is_empty() {
            None
        } else {
            let cleaned =
                browser_session::clean_oauth_token(raw_tok).unwrap_or_else(|| raw_tok.to_string());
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

    pub(crate) fn import_browser_session(&mut self) {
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

    pub(crate) fn paste_and_connect(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn start_oauth_login(&mut self) {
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
        self.show_toast("Opening browser for SoundCloud sign-in...", false);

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

    pub(crate) fn cancel_oauth_login(&mut self) {
        if let Some(tx) = self.oauth_cancel_tx.take() {
            let _ = tx.send(());
        }
        self.oauth_in_progress = false;
        self.show_toast("Sign-in cancelled", false);
    }

    pub(crate) fn sign_out(&mut self) {
        self.oauth_token_input.clear();
        self.config.oauth_token = None;
        self.config.auth_mode = AuthMode::None;
        self.config.oauth_refresh_token = None;
        self.config.oauth_expires_at = None;
        let _ = save_config(&self.config);
        self.likes.clear();
        self.liked_sets.clear();
        self.my_reposts.clear();
        self.liked_ids.clear();
        self.liked_playlist_ids.clear();
        self.following_ids.clear();
        self.following_users.clear();
        self.reposted_track_ids.clear();
        self.reposted_playlist_ids.clear();
        self.playlists.clear();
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

    pub(crate) fn discover_client_id(&mut self) {
        self.discovering_cid = true;
        let client = self.client.clone();
        let tx = self.msg_tx.clone();
        self.rt.spawn(async move {
            let res = client.discover_client_id().await.map_err(|e| e.to_string());
            let _ = tx.send(AppMessage::ClientIdDiscovered(res));
        });
    }

    pub(crate) fn set_volume(&mut self, value: f32) {
        let vol = value.clamp(0.0, 1.0);
        self.player.volume = vol;
        self.player.muted = false;
        self.config.volume = vol;
        self.audio.set_volume(vol);
        let _ = save_config(&self.config);
        self.sync_media_controls(true);
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let mods = &event.keystroke.modifiers;

        if key.eq_ignore_ascii_case("f11")
            && !mods.control
            && !mods.alt
            && !mods.platform
            && !mods.shift
        {
            window.toggle_fullscreen();
            return;
        }

        if key == "escape" && self.modal.is_some() {
            self.close_modal();
            cx.notify();
            return;
        }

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
                        ActiveInput::Comment => self.submit_comment(),
                        ActiveInput::PlaylistTitle | ActiveInput::PlaylistDescription => {
                            match self.modal.clone() {
                                Some(ModalState::CreatePlaylist { .. }) => {
                                    self.submit_create_playlist();
                                }
                                Some(ModalState::EditPlaylist { playlist_id }) => {
                                    self.submit_edit_playlist(playlist_id);
                                }
                                _ => {}
                            }
                        }
                        ActiveInput::LyricsSearch => self.submit_lyrics_search(),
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
                if self.current_track.is_some() {
                    let target = (self.smooth_position_sec() + 5.0).min(self.player.duration_sec);
                    self.set_player_position_anchor(target);
                    self.audio.seek_to(target);
                    self.sync_media_controls(true);
                    cx.notify();
                }
            }
            "left" => {
                if self.current_track.is_some() {
                    let target = (self.smooth_position_sec() - 5.0).max(0.0);
                    self.set_player_position_anchor(target);
                    self.audio.seek_to(target);
                    self.sync_media_controls(true);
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
            "f" | "F" => {
                if self.current_track.is_some() {
                    self.toggle_now_playing(cx);
                    cx.notify();
                }
            }
            "escape" => {
                if self.lyrics_search_open {
                    self.lyrics_search_open = false;
                    cx.notify();
                } else if self.now_playing_open {
                    self.close_now_playing();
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
            ActiveInput::Comment => &mut self.comment_input,
            ActiveInput::PlaylistTitle => &mut self.modal_title_input,
            ActiveInput::PlaylistDescription => &mut self.modal_desc_input,
            ActiveInput::LyricsSearch => &mut self.lyrics_search_input,
            ActiveInput::None => &mut self.search_query,
        }
    }

    pub(crate) fn render_segmented_tab(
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

    fn render_sidebar(
        &mut self,
        is_csd: bool,
        left_controls: Option<Div>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let nav_items: [(NavTab, &'static [u8], &'static str); 7] = [
            (NavTab::Discover, ICON_DISCOVER, "Discover"),
            (NavTab::Playlists, ICON_PLAYLISTS, "Playlists"),
            (NavTab::Likes, ICON_LIKES, "Likes"),
            (NavTab::Following, ICON_FOLLOWING, "Following"),
            (NavTab::History, ICON_HISTORY, "History"),
            (NavTab::Search, ICON_SEARCH, "Search"),
            (NavTab::Settings, ICON_SETTINGS, "Settings"),
        ];
        let active_tab = self.active_tab;
        let playlists = self.playlists.clone();
        let selected_pl_id = self.selected_playlist.as_ref().map(|p| p.id);
        let account_name = self
            .auth
            .username
            .clone()
            .unwrap_or_else(|| "Guest session".to_string());
        let account_av = self
            .artwork_by_url(
                self.auth
                    .avatar_url
                    .as_deref()
                    .map(|u| u.replace("-large.", "-t500x500.")),
            )
            .map(|a| a.image);
        let my_id = self.auth.user_id;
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
                apply_window_drag(
                    div()
                        .h(px(56.0))
                        .flex_shrink_0()
                        .pl(px(if left_controls.is_some() { 10.0 } else { 18.0 }))
                        .pr(px(16.0))
                        .flex()
                        .items_center()
                        .gap(px(10.0)),
                    is_csd,
                )
                .when_some(left_controls, |el, ctrls| el.child(ctrls))
                .child(block_window_drag(
                    div().child(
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
                )),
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
                                    .child(
                                        svg()
                                            .data(ICON_SEARCH)
                                            .w(px(15.0))
                                            .h(px(15.0))
                                            .flex_shrink_0()
                                            .text_color(Theme::text_secondary()),
                                    )
                                    .child("Quick search"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(Theme::text_muted())
                                    .child("Ctrl+K"),
                            ),
                    )
                    .child({
                        const NAV_ROW_HEIGHT: f32 = 36.0;
                        const NAV_ROW_GAP: f32 = 3.0;
                        const NAV_ROW_STEP: f32 = NAV_ROW_HEIGHT + NAV_ROW_GAP;
                        let active_sidebar_idx = Self::sidebar_tab_index(active_tab);
                        let indicator_idx =
                            active_sidebar_idx.unwrap_or(self.last_sidebar_tab_idx);
                        let indicator_target_y = indicator_idx as f32 * NAV_ROW_STEP;
                        let indicator_target_opacity =
                            if active_sidebar_idx.is_some() { 1.0 } else { 0.0 };
                        let pill_spring = SpringConfig::new(460.0, 36.0, 1.0);
                        let fade_spring = SpringConfig::new(420.0, 38.0, 1.0);
                        let item_spring = SpringConfig::new(440.0, 38.0, 1.0);
                        let hover_bg = Theme::with_alpha(Theme::text_primary(), 0.045);

                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .gap(px(NAV_ROW_GAP))
                            .child(
                                div()
                                    .id("sidebar-nav-indicator")
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .h(px(NAV_ROW_HEIGHT))
                                    .rounded(px(10.0))
                                    .overflow_hidden()
                                    .border_1()
                                    .border_color(Theme::hairline_strong())
                                    .bg(linear_gradient(
                                        180.0,
                                        linear_color_stop(Theme::bg_row_active_top(), 0.0),
                                        linear_color_stop(Theme::bg_row_active_bot(), 1.0),
                                    ))
                                    .child(
                                        div()
                                            .absolute()
                                            .left_0()
                                            .top(px(8.0))
                                            .bottom(px(8.0))
                                            .w(px(2.5))
                                            .rounded_r(px(3.0))
                                            .bg(Theme::sc_orange()),
                                    )
                                    .with_spring(
                                        "sidebar-nav-indicator-y",
                                        SpringAnimation::new(pill_spring).to(indicator_target_y),
                                        |el, y| el.top(px(y)),
                                    )
                                    .with_spring(
                                        "sidebar-nav-indicator-opacity",
                                        SpringAnimation::new(fade_spring)
                                            .to(indicator_target_opacity)
                                            .with_epsilon(0.005),
                                        |el, a| {
                                            el.map_element(|inner| inner.opacity(a.clamp(0.0, 1.0)))
                                        },
                                    ),
                            )
                            .children(nav_items.into_iter().map(|(tab, icon, label)| {
                                let is_active = active_tab == tab;
                                let target_active = if is_active { 1.0_f32 } else { 0.0_f32 };
                                let count = match tab {
                                    NavTab::Playlists if !self.playlists.is_empty() => {
                                        Some(self.playlists.len().to_string())
                                    }
                                    NavTab::Likes if !self.likes.is_empty() => {
                                        Some(self.likes.len().to_string())
                                    }
                                    NavTab::Likes if !self.liked_ids.is_empty() => {
                                        Some(self.liked_ids.len().to_string())
                                    }
                                    NavTab::Following if !self.following_ids.is_empty() => {
                                        Some(self.following_ids.len().to_string())
                                    }
                                    NavTab::History if !self.history_tracks.is_empty() => {
                                        Some(self.history_tracks.len().to_string())
                                    }
                                    _ => None,
                                };

                                div()
                                    .id(SharedString::from(format!("nav-{label}")))
                                    .relative()
                                    .h(px(NAV_ROW_HEIGHT))
                                    .px(px(12.0))
                                    .rounded(px(10.0))
                                    .overflow_hidden()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .border_1()
                                    .border_color(Theme::with_alpha(Theme::text_primary(), 0.0))
                                    .cursor_pointer()
                                    .when(!is_active, |el| el.hover(|s| s.bg(hover_bg)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.navigate_to(tab, None, true);
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(11.0))
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "nav-icon-{label}"
                                                    )))
                                                    .w(px(18.0))
                                                    .h(px(18.0))
                                                    .flex_shrink_0()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .with_spring(
                                                        SharedString::from(format!(
                                                            "nav-icon-color-{label}"
                                                        )),
                                                        SpringAnimation::new(item_spring)
                                                            .to(target_active)
                                                            .with_epsilon(0.01),
                                                        move |el, t| {
                                                            let color = Hsla::interpolate(
                                                                Theme::text_secondary(),
                                                                Theme::sc_orange(),
                                                                t.clamp(0.0, 1.0),
                                                            );
                                                            el.child(
                                                                svg()
                                                                    .data(icon)
                                                                    .w(px(18.0))
                                                                    .h(px(18.0))
                                                                    .text_color(color),
                                                            )
                                                        },
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "nav-label-{label}"
                                                    )))
                                                    .text_size(px(13.5))
                                                    .font_weight(if is_active {
                                                        FontWeight::SEMIBOLD
                                                    } else {
                                                        FontWeight::MEDIUM
                                                    })
                                                    .child(label)
                                                    .with_spring(
                                                        SharedString::from(format!(
                                                            "nav-label-color-{label}"
                                                        )),
                                                        SpringAnimation::new(item_spring)
                                                            .to(target_active)
                                                            .with_epsilon(0.01),
                                                        |el, t| {
                                                            let color = Hsla::interpolate(
                                                                Theme::text_secondary(),
                                                                Theme::text_primary(),
                                                                t.clamp(0.0, 1.0),
                                                            );
                                                            el.text_color(color)
                                                        },
                                                    ),
                                            ),
                                    )
                                    .when_some(count, |el, c| {
                                        el.child(
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(Theme::text_muted())
                                                .child(c),
                                        )
                                    })
                            }))
                    })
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
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(2.0))
                                            .child(
                                                obsidian_icon_btn("sidebar-new-pl", "+", false)
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.open_create_playlist_modal(
                                                            None, window, cx,
                                                        );
                                                        cx.notify();
                                                    })),
                                            )
                                            .child(
                                                obsidian_icon_btn("sidebar-refresh-pl", "↻", false)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.refresh_playlists();
                                                        cx.notify();
                                                    })),
                                            ),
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
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(uid) = my_id {
                            this.open_artist(uid);
                        } else {
                            this.open_settings_section(SettingsSection::Auth);
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .min_w_0()
                            .child(artist_avatar(
                                account_av,
                                my_id.unwrap_or(1),
                                &account_name,
                                32.0,
                            ))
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
                        obsidian_svg_btn("sidebar-account-settings", ICON_SETTINGS, 16.0, false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.navigate_to(NavTab::Settings, None, true);
                                cx.stop_propagation();
                                cx.notify();
                            })),
                    ),
            )
    }

    fn render_top_bar(
        &mut self,
        is_csd: bool,
        right_controls: Option<Div>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let can_back = self.nav_history_idx > 0;
        let can_fwd = self.nav_history_idx + 1 < self.nav_history.len();

        let breadcrumb = match self.active_tab {
            NavTab::Discover => div()
                .text_size(px(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(Theme::text_primary())
                .child("Discover")
                .into_any_element(),
            NavTab::Artist => div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(13.5))
                        .text_color(Theme::text_secondary())
                        .child("Artist"),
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
                        .child(
                            self.artist_profile
                                .as_ref()
                                .map(|p| p.username.clone())
                                .unwrap_or_else(|| "Loading...".to_string()),
                        ),
                )
                .into_any_element(),
            NavTab::Track => div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(13.5))
                        .text_color(Theme::text_secondary())
                        .child("Track"),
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
                        .child(
                            self.track_detail
                                .as_ref()
                                .map(|t| t.title.clone())
                                .unwrap_or_else(|| "Loading...".to_string()),
                        ),
                )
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
            NavTab::Following => div()
                .text_size(px(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(Theme::text_primary())
                .child("Following")
                .into_any_element(),
            NavTab::History => div()
                .text_size(px(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(Theme::text_primary())
                .child("History")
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
            NavTab::Settings => {
                let title = match self.settings_section {
                    None => "Settings",
                    Some(SettingsSection::Auth) => "Settings / Auth",
                    Some(SettingsSection::Equalizer) => "Settings / Equalizer",
                    Some(SettingsSection::App) => "Settings / App Settings",
                };
                div()
                    .text_size(px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Theme::text_primary())
                    .child(title)
                    .into_any_element()
            }
        };

        let center_control = if self.active_tab == NavTab::Discover {
            let dt = self.discover_tab;
            let active_idx = dt.index();
            let rects_cell = self.discover_tab_rects.clone();
            let (target_x, target_w, measured) = match rects_cell.get() {
                Some(rects) => (rects[active_idx].0, rects[active_idx].1, true),
                None => (0.0, 0.0, false),
            };
            let pill_spring = SpringConfig::new(500.0, 38.0, 1.0);
            let label_spring = SpringConfig::new(460.0, 38.0, 1.0);
            let hover_bg = Theme::with_alpha(Theme::text_primary(), 0.045);
            let tabs = [
                (DiscoverTab::Stream, "dtab-stream", "Stream"),
                (DiscoverTab::Charts, "dtab-charts", "Charts"),
                (DiscoverTab::Sets, "dtab-sets", "Sets"),
            ];

            let indicator = if measured {
                div()
                    .id("dtab-indicator")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .rounded(px(7.0))
                    .border_1()
                    .border_color(Theme::hairline_strong())
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(Theme::bg_prism_top(), 0.0),
                        linear_color_stop(Theme::bg_slab_top(), 1.0),
                    ))
                    .with_spring(
                        "dtab-indicator-x",
                        SpringAnimation::new(pill_spring)
                            .to(target_x)
                            .with_epsilon(0.1),
                        |el, x| el.left(px(x)),
                    )
                    .with_spring(
                        "dtab-indicator-w",
                        SpringAnimation::new(pill_spring)
                            .to(target_w)
                            .with_epsilon(0.1),
                        |el, w| el.map_element(|inner| inner.w(px(w))),
                    )
                    .into_any_element()
            } else {
                div().absolute().w_0().h_0().into_any_element()
            };

            Some(
                obsidian_well()
                    .p(px(3.0))
                    .rounded(px(10.0))
                    .child(
                        div()
                            .relative()
                            .flex()
                            .items_center()
                            .gap(px(2.0))
                            .on_children_prepainted(move |bounds, window, _| {
                                if bounds.len() >= 4 {
                                    let base_x = f32::from(bounds[1].origin.x);
                                    let next = [
                                        (
                                            f32::from(bounds[1].origin.x) - base_x,
                                            f32::from(bounds[1].size.width),
                                        ),
                                        (
                                            f32::from(bounds[2].origin.x) - base_x,
                                            f32::from(bounds[2].size.width),
                                        ),
                                        (
                                            f32::from(bounds[3].origin.x) - base_x,
                                            f32::from(bounds[3].size.width),
                                        ),
                                    ];
                                    let changed = match rects_cell.get() {
                                        None => true,
                                        Some(prev) => prev.iter().zip(next.iter()).any(|(a, b)| {
                                            (a.0 - b.0).abs() > 0.5 || (a.1 - b.1).abs() > 0.5
                                        }),
                                    };
                                    if changed {
                                        rects_cell.set(Some(next));
                                        window.request_animation_frame();
                                    }
                                }
                            })
                            .child(indicator)
                            .children(tabs.into_iter().map(|(tab, id, label)| {
                                let active = dt == tab;
                                let target_active = if active { 1.0_f32 } else { 0.0_f32 };
                                div()
                                    .id(id)
                                    .relative()
                                    .px(px(12.0))
                                    .py(px(5.0))
                                    .rounded(px(7.0))
                                    .text_size(px(12.5))
                                    .font_weight(if active {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .border_1()
                                    .cursor_pointer()
                                    .when(active && !measured, |el| {
                                        el.bg(linear_gradient(
                                            180.0,
                                            linear_color_stop(Theme::bg_prism_top(), 0.0),
                                            linear_color_stop(Theme::bg_slab_top(), 1.0),
                                        ))
                                        .border_color(Theme::hairline_strong())
                                    })
                                    .when(!(active && !measured), |el| {
                                        el.border_color(Theme::with_alpha(
                                            Theme::text_primary(),
                                            0.0,
                                        ))
                                    })
                                    .when(!active, |el| el.hover(|s| s.bg(hover_bg)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_discover_tab(tab);
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("dtab-label-{label}")))
                                            .child(label)
                                            .with_spring(
                                                SharedString::from(format!(
                                                    "dtab-label-color-{label}"
                                                )),
                                                SpringAnimation::new(label_spring)
                                                    .to(target_active)
                                                    .with_epsilon(0.01),
                                                |el, t| {
                                                    let color = Hsla::interpolate(
                                                        Theme::text_secondary(),
                                                        Theme::text_primary(),
                                                        t.clamp(0.0, 1.0),
                                                    );
                                                    el.text_color(color)
                                                },
                                            ),
                                    )
                            })),
                    ),
            )
        } else {
            None
        };

        let has_right_controls = right_controls.is_some();

        apply_window_drag(
            div()
                .relative()
                .h(px(56.0))
                .flex_shrink_0()
                .pl(px(20.0))
                .pr(px(if has_right_controls { 12.0 } else { 24.0 }))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0)),
            is_csd,
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .min_w_0()
                .flex_shrink(1.0)
                .child(block_window_drag(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .flex_shrink_0()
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
                ))
                .child(block_window_drag(
                    div().min_w_0().overflow_hidden().child({
                        let bc_gen = self.breadcrumb_transition_gen;
                        let bc_dir = self.breadcrumb_transition_dir;
                        let bc_horizontal = self.breadcrumb_transition_horizontal;
                        let bc_wrap = div().relative().min_w_0().overflow_hidden().child(breadcrumb);
                        if bc_gen > 0 {
                            bc_wrap
                                .with_animation(
                                    ("topbar-breadcrumb-transition", bc_gen),
                                    Animation::new(Duration::from_millis(220))
                                        .with_easing(ease_out_quint()),
                                    move |el, delta| {
                                        let alpha = (delta * 1.2).clamp(0.0, 1.0);
                                        if bc_horizontal {
                                            let offset_x = (1.0 - delta) * 8.0 * bc_dir;
                                            el.opacity(alpha).left(px(offset_x))
                                        } else {
                                            let offset_y = (1.0 - delta) * 6.0 * bc_dir;
                                            el.opacity(alpha).top(px(offset_y))
                                        }
                                    },
                                )
                                .into_any_element()
                        } else {
                            bc_wrap.into_any_element()
                        }
                    }),
                )),
        )
        .when_some(center_control, |el, ctrl| {
            el.child(block_window_drag(ctrl.flex_shrink_0()))
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .flex_shrink_0()
                .child(block_window_drag(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            obsidian_icon_btn("topbar-sync", "↻", self.loading_discover)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.bootstrap_sync();
                                    cx.notify();
                                })),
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
                ))
                .when_some(right_controls, |el, ctrls| {
                    el.child(
                        div()
                            .w(px(1.0))
                            .h(px(18.0))
                            .ml(px(4.0))
                            .bg(Theme::hairline_strong())
                            .flex_shrink_0(),
                    )
                    .child(ctrls)
                }),
        )
    }

    fn render_content(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        match self.active_tab {
            NavTab::Discover => self.render_discover(cx).into_any_element(),
            NavTab::Search => self.render_search(cx).into_any_element(),
            NavTab::Artist => self.render_artist_page(cx).into_any_element(),
            NavTab::Track => self.render_track_page(cx).into_any_element(),
            NavTab::Likes => self.render_likes(cx).into_any_element(),
            NavTab::Following => self.render_following(cx).into_any_element(),
            NavTab::History => self.render_history(cx).into_any_element(),
            NavTab::Playlists => self.render_playlists(cx).into_any_element(),
            NavTab::Queue => self.render_queue(cx).into_any_element(),
            NavTab::Settings => self.render_settings(cx).into_any_element(),
        }
    }

    pub(crate) fn render_playlist_grid(
        &mut self,
        playlists: &[Playlist],
        cx: &mut Context<Self>,
    ) -> Div {
        let pointer_pos = self.playlist_pointer_pos;

        let grid = div()
            .id("playlist-grid-wrap")
            .flex()
            .flex_wrap()
            .gap(px(16.0))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                this.playlist_pointer_pos = Some(event.position);
                cx.notify();
            }))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !*hovered {
                    this.playlist_pointer_pos = None;
                    cx.notify();
                }
            }))
            .children(playlists.iter().map(|pl| {
                let art = self.artwork_by_url(pl.display_artwork()).map(|a| a.image);
                let pl_id = pl.id;
                let artist_id = pl.user.id;
                let pl_meta = format!(
                    "{} · {} tracks",
                    pl.kind_label(),
                    pl.track_count.max(pl.tracks.len())
                );
                let pl_clone = pl.clone();
                let pl_for_play = pl.clone();
                let pl_artist = pl.user.clone();
                let card_group = SharedString::from(format!("pl-card-{pl_id}"));

                let cover_block = div()
                    .relative()
                    .w(px(170.0))
                    .h(px(170.0))
                    .rounded(px(12.0))
                    .overflow_hidden()
                    .child(cover_art(art, pl_id, 170.0, 12.0))
                    .child(
                        div()
                            .id(SharedString::from(format!("pl-play-{pl_id}")))
                            .absolute()
                            .right(px(10.0))
                            .bottom(px(10.0))
                            .opacity(0.0)
                            .group_hover(card_group.clone(), |s| s.opacity(1.0))
                            .child(
                                play_orb(
                                    SharedString::from(format!("pl-play-orb-{pl_id}")),
                                    false,
                                    38.0,
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if !pl_for_play.tracks.is_empty() {
                                        this.play_track_from_list(pl_for_play.tracks.clone(), 0);
                                    } else {
                                        this.open_playlist(pl_for_play.clone());
                                    }
                                    cx.notify();
                                })),
                            ),
                    );

                let inner = div()
                    .p(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(cover_block)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_primary())
                                    .truncate()
                                    .child(pl.title.clone()),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("pl-card-artist-{pl_id}")))
                                    .text_size(px(12.5))
                                    .text_color(Theme::text_secondary())
                                    .truncate()
                                    .hover(|s| s.text_color(Theme::sc_orange_bright()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if artist_id != 0 {
                                            if this.active_tab == NavTab::Search {
                                                this.record_recent_artist(&pl_artist);
                                            }
                                            this.open_artist(artist_id);
                                            cx.stop_propagation();
                                            cx.notify();
                                        }
                                    }))
                                    .child(pl.user.username.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(Theme::text_muted())
                                    .truncate()
                                    .child(pl_meta),
                            ),
                    );

                spotlight_card(card_group, pointer_pos, 16.0, inner)
                    .w(px(196.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.active_tab == NavTab::Search {
                            this.record_recent_playlist(&pl_clone);
                        }
                        this.open_playlist(pl_clone.clone());
                        cx.notify();
                    }))
            }));

        div().w_full().child(grid)
    }

    pub(crate) fn render_stream_rows(
        &mut self,
        prefix: &'static str,
        tracks: &[Track],
        cx: &mut Context<Self>,
    ) -> Div {
        let current_id = self.current_track.as_ref().map(|t| t.id);
        let is_playing_now = self.player.status == PlaybackStatus::Playing;
        let full_list: Rc<[Track]> = tracks.into();

        div()
            .flex()
            .flex_col()
            .child(hairline_h())
            .children(tracks.iter().enumerate().map(|(idx, track)| {
                let is_active = current_id == Some(track.id);
                let is_liked = self.liked_ids.contains(&track.id);
                let is_reposted = self.reposted_track_ids.contains(&track.id);
                let art = self.artwork_for(track).map(|a| a.image);
                let samples = self.waveform_samples(track.id, STREAM_WAVE_BARS);
                let progress = if is_active && self.player.duration_sec > 0.0 {
                    (self.smooth_position_sec() / self.player.duration_sec) as f32
                } else {
                    0.0
                };
                let seek_cb = self.seek_callback(cx, track.clone(), full_list.clone(), idx);
                let list_clone = full_list.clone();
                let track_open = track.clone();
                let track_artist = track.user.clone();
                let track_like = track.clone();
                let track_repost = track.clone();
                let track_add_pl = track.clone();
                let track_queue = track.clone();
                let artist_id = track.user.id;
                let genre = track
                    .genre
                    .clone()
                    .unwrap_or_else(|| "Electronic".to_string());
                let stats = format!(
                    "{} plays · ♥ {} · ↻ {}",
                    track.format_plays(),
                    track.format_likes(),
                    track.format_reposts()
                );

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
                            .gap(px(14.0))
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
                                    .id(SharedString::from(format!(
                                        "{prefix}-art-{}-{idx}",
                                        track.id
                                    )))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if this.active_tab == NavTab::Search {
                                            this.record_recent_track(&list_clone[idx]);
                                        }
                                        if current_id == Some(list_clone[idx].id) {
                                            this.toggle_play_pause();
                                        } else {
                                            this.play_track_from_list(list_clone.to_vec(), idx);
                                        }
                                        cx.notify();
                                    }))
                                    .child(cover_art(art, track.id, 56.0, 10.0)),
                            )
                            .child(
                                div()
                                    .w(px(218.0))
                                    .flex_shrink_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .min_w_0()
                                    .when_some(track.reposted_by.clone(), |el, by| {
                                        el.child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(Theme::text_muted())
                                                .truncate()
                                                .child(format!("↻ Reposted by {by}")),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "{prefix}-title-{}-{idx}",
                                                track.id
                                            )))
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if is_active {
                                                Theme::sc_orange_bright()
                                            } else {
                                                Theme::text_primary()
                                            })
                                            .truncate()
                                            .cursor_pointer()
                                            .hover(|s| s.text_color(Theme::sc_orange_bright()))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if this.active_tab == NavTab::Search {
                                                    this.record_recent_track(&track_open);
                                                }
                                                this.open_track_page(track_open.clone());
                                                cx.notify();
                                            }))
                                            .child(track.title.clone()),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "{prefix}-artist-{}-{idx}",
                                                track.id
                                            )))
                                            .flex()
                                            .items_center()
                                            .gap(px(4.0))
                                            .min_w_0()
                                            .cursor_pointer()
                                            .text_size(px(12.5))
                                            .text_color(Theme::text_secondary())
                                            .hover(|s| s.text_color(Theme::sc_orange_bright()))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if artist_id != 0 {
                                                    if this.active_tab == NavTab::Search {
                                                        this.record_recent_artist(&track_artist);
                                                    }
                                                    this.open_artist(artist_id);
                                                    cx.notify();
                                                }
                                            }))
                                            .child(
                                                div()
                                                    .truncate()
                                                    .child(format!("{} · {}", track.user.username, genre)),
                                            )
                                            .when(track.user.verified, |el| {
                                                el.child(verified_mark())
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(Theme::text_muted())
                                            .truncate()
                                            .child(if is_active && is_playing_now {
                                                format!("Playing · {stats}")
                                            } else if track.is_drm_only() {
                                                format!("DRM protected · {stats}")
                                            } else if track.is_preview_only {
                                                format!("30s preview · {stats}")
                                            } else {
                                                stats
                                            }),
                                    ),
                            )
                            .child(
                                div().flex_1().min_w_0().child(mirrored_waveform(
                                    format!("{prefix}-wf-{}-{idx}", track.id),
                                    samples,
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
                                    .gap(px(2.0))
                                    .flex_shrink_0()
                                    .child(
                                        div()
                                            .w(px(42.0))
                                            .flex()
                                            .justify_end()
                                            .pr(px(4.0))
                                            .text_size(px(12.0))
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
                                                "{prefix}-rp-{}-{idx}",
                                                track.id
                                            )),
                                            "↻",
                                            is_reposted,
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_repost_track(&track_repost);
                                            cx.notify();
                                        })),
                                    )
                                    .child(
                                        obsidian_icon_btn(
                                            SharedString::from(format!(
                                                "{prefix}-pl-{}-{idx}",
                                                track.id
                                            )),
                                            "≡",
                                            false,
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.open_add_to_playlist_modal(track_add_pl.clone());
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
        if self
            .discover_transition
            .is_some_and(|tr| tr.started_at.elapsed() >= DISCOVER_TRANSITION_DURATION)
        {
            self.discover_transition = None;
        }
        let discover_transition = self.discover_transition;
        let rim = self.effective_rim_accent();
        let all_tracks = self.discover_tracks.clone();
        let featured = self
            .current_track
            .clone()
            .or_else(|| all_tracks.first().cloned());
        let stream_tracks = match self.discover_tab {
            DiscoverTab::Charts => all_tracks.clone(),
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
        let is_charts = self.discover_tab == DiscoverTab::Charts;
        let has_more = if is_charts {
            self.discover_next_href.is_some()
        } else {
            self.stream_next_href.is_some()
        };

        div()
            .flex()
            .flex_col()
            .gap(px(26.0))
            .when_some(featured, |el, track| {
                let is_active = self.current_track.as_ref().map(|t| t.id) == Some(track.id);
                let is_playing = is_active && self.player.status == PlaybackStatus::Playing;
                let is_liked = self.liked_ids.contains(&track.id);
                let is_reposted = self.reposted_track_ids.contains(&track.id);
                let art = self.artwork_for(&track).map(|a| a.image);
                let samples = self.waveform_samples(track.id, WAVEFORM_BARS);
                let dur = if is_active {
                    self.player.duration_sec.max((track.duration_ms / 1000) as f64)
                } else {
                    (track.duration_ms / 1000) as f64
                };
                let pos = if is_active {
                    self.smooth_position_sec().clamp(0.0, dur.max(1.0))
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
                let all_tracks_rc: Rc<[Track]> = all_tracks.as_slice().into();
                let seek_cb =
                    self.seek_callback(cx, track.clone(), all_tracks_rc.clone(), featured_idx);
                let hero_drag_target = WaveformSeekTarget {
                    track: track.clone(),
                    list: all_tracks_rc.clone(),
                    index: featured_idx,
                };
                let list_for_play = all_tracks_rc;
                let track_open = track.clone();
                let track_play_id = track.id;
                let track_like = track.clone();
                let track_repost = track.clone();
                let track_add_pl = track.clone();
                let track_queue = track.clone();
                let artist_id = track.user.id;
                let genre = track
                    .genre
                    .clone()
                    .unwrap_or_else(|| "Electronic".to_string());
                let meta = format!(
                    "{} · {} plays · ♥ {} · ↻ {}",
                    genre,
                    track.format_plays(),
                    track.format_likes(),
                    track.format_reposts()
                );

                let hero_cover_size = if !is_playing { 154.0 } else { 164.0 };
                let hero_lyric_peek = is_active
                    .then(|| self.current_synced_lyric_line(track.id))
                    .flatten();
                let hero_wf_opts = self.waveform_opts(
                    "spotlight-wf",
                    dur,
                    is_active && self.player.status == PlaybackStatus::Loading,
                    true,
                    Some(hero_drag_target),
                    cx,
                );
                let hero_cover_shadow = vec![
                    gpui::BoxShadow {
                        color: gpui::rgba(0x000000e0).into(),
                        offset: gpui::point(px(0.0), px(18.0)),
                        blur_radius: px(36.0),
                        spread_radius: px(-12.0),
                        inset: false,
                    },
                    gpui::BoxShadow {
                        color: Theme::with_alpha(
                            self.display_palette[0],
                            if is_playing { 0.42 } else { 0.18 },
                        ),
                        offset: gpui::point(px(0.0), px(8.0)),
                        blur_radius: px(34.0),
                        spread_radius: px(-10.0),
                        inset: false,
                    },
                ];
                let hero_cover_el = div()
                    .w(px(164.0))
                    .h(px(164.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .id("spotlight-cover-btn")
                            .group("spotlight-cover-btn")
                            .relative()
                            .rounded(px(14.0))
                            .overflow_hidden()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.current_track.is_some() {
                                    this.open_now_playing(cx);
                                    cx.notify();
                                }
                            }))
                            .child(
                                div()
                                    .w(px(hero_cover_size))
                                    .h(px(hero_cover_size))
                                    .flex_shrink_0()
                                    .rounded(px(14.0))
                                    .shadow(hero_cover_shadow)
                                    .child(cover_art(art, track.id, hero_cover_size, 14.0)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .rounded(px(14.0))
                                    .bg(gpui::rgba(0x0000007a))
                                    .opacity(0.0)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .group_hover("spotlight-cover-btn", |s| s.opacity(1.0))
                                    .child(
                                        svg()
                                            .data(ICON_EXPAND)
                                            .w(px(26.0))
                                            .h(px(26.0))
                                            .text_color(Theme::text_primary()),
                                    ),
                            ),
                    );
                let hero_inner = div()
                    .relative()
                    .flex()
                    .flex_col()
                    .child(self.render_ambient_wash(0.24, 0.14, 17.0))
                    .child(specular_meniscus(rim, 18.0))
                    .child(
                        div()
                            .relative()
                            .p(px(22.0))
                            .flex()
                            .items_stretch()
                            .gap(px(24.0))
                            .child(hero_cover_el)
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
                                                                        == Some(track_play_id)
                                                                    {
                                                                        this.toggle_play_pause();
                                                                    } else if !list_for_play
                                                                        .is_empty()
                                                                    {
                                                                        this.play_track_from_list(
                                                                            list_for_play.to_vec(),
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
                                                                        .id("spotlight-artist")
                                                                        .flex()
                                                                        .items_center()
                                                                        .gap(px(5.0))
                                                                        .text_size(px(13.0))
                                                                        .text_color(
                                                                            Theme::text_secondary(),
                                                                        )
                                                                        .cursor_pointer()
                                                                        .hover(|s| {
                                                                            s.text_color(
                                                                                Theme::sc_orange_bright(),
                                                                            )
                                                                        })
                                                                        .on_click(cx.listener(
                                                                            move |this, _, _, cx| {
                                                                                this.open_artist(
                                                                                    artist_id,
                                                                                );
                                                                                cx.notify();
                                                                            },
                                                                        ))
                                                                        .child(
                                                                            track
                                                                                .user
                                                                                .username
                                                                                .clone(),
                                                                        )
                                                                        .when(
                                                                            track.user.verified,
                                                                            |el| {
                                                                                el.child(
                                                                                    verified_mark(),
                                                                                )
                                                                            },
                                                                        ),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .id("spotlight-title")
                                                                        .text_size(px(22.0))
                                                                        .font_weight(
                                                                            FontWeight::BOLD,
                                                                        )
                                                                        .text_color(
                                                                            Theme::text_primary(),
                                                                        )
                                                                        .truncate()
                                                                        .cursor_pointer()
                                                                        .hover(|s| {
                                                                            s.text_color(
                                                                                Theme::sc_orange_bright(),
                                                                            )
                                                                        })
                                                                        .on_click(cx.listener(
                                                                            move |this, _, _, cx| {
                                                                                this.open_track_page(
                                                                                    track_open.clone(),
                                                                                );
                                                                                cx.notify();
                                                                            },
                                                                        ))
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
                                                        .gap(px(4.0))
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
                                                                "spotlight-repost",
                                                                "↻",
                                                                is_reposted,
                                                            )
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.toggle_repost_track(
                                                                        &track_repost,
                                                                    );
                                                                    cx.notify();
                                                                },
                                                            )),
                                                        )
                                                        .child(
                                                            obsidian_icon_btn(
                                                                "spotlight-pl",
                                                                "≡",
                                                                false,
                                                            )
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.open_add_to_playlist_modal(
                                                                        track_add_pl.clone(),
                                                                    );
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
                                        .child(mirrored_waveform_enhanced(
                                            "spotlight-wf",
                                            samples,
                                            progress,
                                            64.0,
                                            2.0,
                                            &[],
                                            Some(seek_cb),
                                            hero_wf_opts,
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
                                                        .gap(px(12.0))
                                                        .text_size(px(12.5))
                                                        .child(if let Some(lyric) = hero_lyric_peek {
                                                            div()
                                                                .id("spotlight-lyric-peek")
                                                                .flex_1()
                                                                .min_w_0()
                                                                .flex()
                                                                .items_center()
                                                                .gap(px(7.0))
                                                                .cursor_pointer()
                                                                .text_color(Theme::text_primary())
                                                                .hover(|s| {
                                                                    s.text_color(
                                                                        Theme::sc_orange_bright(),
                                                                    )
                                                                })
                                                                .on_click(cx.listener(
                                                                    |this, _, _, cx| {
                                                                        this.open_now_playing(cx);
                                                                        cx.notify();
                                                                    },
                                                                ))
                                                                .child(
                                                                    svg()
                                                                        .data(ICON_LYRICS)
                                                                        .w(px(13.0))
                                                                        .h(px(13.0))
                                                                        .flex_shrink_0()
                                                                        .text_color(rim),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .truncate()
                                                                        .font_weight(
                                                                            FontWeight::MEDIUM,
                                                                        )
                                                                        .child(lyric),
                                                                )
                                                                .into_any_element()
                                                        } else {
                                                            div()
                                                                .text_color(Theme::text_secondary())
                                                                .child(
                                                                    "Live SoundCloud HLS waveform scrubbing",
                                                                )
                                                                .into_any_element()
                                                        })
                                                        .child(
                                                            div()
                                                                .flex_shrink_0()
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
                        );

                let hero_ptr = self.hero_pointer_pos;
                el.child(
                    spotlight_card("discover-hero-card", hero_ptr, 18.0, hero_inner)
                        .w_full()
                        .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                            this.hero_pointer_pos = Some(event.position);
                            cx.notify();
                        }))
                        .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                            if !*hovered {
                                this.hero_pointer_pos = None;
                                cx.notify();
                            }
                        })),
                )
            })
            .child({
                let tab_body = div()
                    .relative()
                    .flex()
                    .flex_col()
                    .gap(px(26.0))
                    .when(is_charts, |el| {
                        let kind = self.chart_kind;
                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            filter_pill(
                                                "ckind-top",
                                                "Top 50",
                                                kind == ChartKind::Top,
                                            )
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.chart_kind = ChartKind::Top;
                                                this.refresh_charts(false);
                                                cx.notify();
                                            })),
                                        )
                                        .child(
                                            filter_pill(
                                                "ckind-trending",
                                                "Trending",
                                                kind == ChartKind::Trending,
                                            )
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.chart_kind = ChartKind::Trending;
                                                this.refresh_charts(false);
                                                cx.notify();
                                            })),
                                        ),
                                )
                                .child(
                                    div().flex().flex_wrap().gap(px(6.0)).children(
                                        CHART_GENRES.iter().enumerate().map(|(i, g)| {
                                            filter_pill(
                                                SharedString::from(format!("genre-{i}")),
                                                g.label,
                                                self.chart_genre_idx == i,
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.chart_genre_idx = i;
                                                this.refresh_charts(false);
                                                cx.notify();
                                            }))
                                        }),
                                    ),
                                ),
                        )
                    })
                    .when(show_sets && !playlists.is_empty(), |el| {
                        let heading = if self.discover_tab == DiscoverTab::Sets {
                            "All SoundCloud sets"
                        } else {
                            "Your sets"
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
                                                        this.navigate_to(
                                                            NavTab::Playlists,
                                                            None,
                                                            true,
                                                        );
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
                            DiscoverTab::Charts => CHART_GENRES[self.chart_genre_idx].label,
                            _ => {
                                if self.auth.authenticated {
                                    "Fresh in your stream"
                                } else {
                                    "Top charts"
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
                                .child(if self.loading_discover && stream_tracks.is_empty() {
                                    skeleton_stream_rows(6).into_any_element()
                                } else if stream_tracks.is_empty() {
                                    self.render_empty_card(
                                        "No tracks loaded",
                                        "Check your internet connection or click Refresh in the top bar.",
                                    )
                                    .into_any_element()
                                } else {
                                    self.render_stream_rows("discover", &stream_tracks, cx)
                                        .into_any_element()
                                })
                                .when(has_more, |c| {
                                    c.child(
                                        div().pt(px(6.0)).flex().justify_center().child(
                                            obsidian_btn(
                                                "discover-load-more",
                                                if self.loading_more_discover {
                                                    "Loading..."
                                                } else {
                                                    "Load more"
                                                },
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if is_charts {
                                                    this.refresh_charts(true);
                                                } else {
                                                    this.load_more_stream();
                                                }
                                                cx.notify();
                                            })),
                                        ),
                                    )
                                }),
                        )
                    });

                match discover_transition {
                    Some(tr) => tab_body
                        .with_animation(
                            ("discover-tab-transition", tr.generation),
                            Animation::new(DISCOVER_TRANSITION_DURATION)
                                .with_easing(ease_out_quint()),
                            move |el, delta| {
                                let alpha = (delta * 1.2).clamp(0.0, 1.0);
                                let offset_x = (1.0 - delta) * 18.0 * tr.dir;
                                el.opacity(alpha).left(px(offset_x))
                            },
                        )
                        .into_any_element(),
                    None => tab_body.into_any_element(),
                }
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
            let is_mine = self.auth.user_id == Some(pl.user.id) && pl.user.id != 0;
            let is_liked = self.liked_playlist_ids.contains(&pl.id);
            let is_reposted = self.reposted_playlist_ids.contains(&pl.id);
            let tracks_for_play = tracks.clone();
            let tracks_for_shuffle = tracks.clone();
            let pl_for_like = pl.clone();
            let pl_for_repost = pl.clone();
            let pl_for_edit = pl.clone();
            let pl_for_remove = if is_mine && !pl.is_album {
                Some(pl.clone())
            } else {
                None
            };
            let creator_id = pl.user.id;
            let permalink = pl.permalink_url.clone();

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
                                        .gap(px(8.0))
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
                                                .flex()
                                                .items_center()
                                                .flex_wrap()
                                                .gap(px(6.0))
                                                .text_size(px(13.5))
                                                .text_color(Theme::text_secondary())
                                                .child(format!("{} by", pl.kind_label()))
                                                .child(
                                                    div()
                                                        .id("pl-header-artist")
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(Theme::text_primary())
                                                        .cursor_pointer()
                                                        .hover(|s| {
                                                            s.text_color(Theme::sc_orange_bright())
                                                        })
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                if creator_id != 0 {
                                                                    this.open_artist(creator_id);
                                                                    cx.notify();
                                                                }
                                                            },
                                                        ))
                                                        .child(pl.user.username.clone()),
                                                )
                                                .child(if self.loading_playlist_detail {
                                                    format!(
                                                        "· Loading ({}/{})...",
                                                        tracks.len(),
                                                        pl.track_count
                                                    )
                                                } else {
                                                    format!(
                                                        "· {} tracks · {} · {}",
                                                        pl.track_count.max(tracks.len()),
                                                        pl.format_total_duration(),
                                                        if pl.is_public { "Public" } else { "Private" }
                                                    )
                                                }),
                                        )
                                        .when_some(pl.description.clone(), |el, d| {
                                            el.child(
                                                div()
                                                    .text_size(px(12.5))
                                                    .text_color(Theme::text_muted())
                                                    .max_w(px(680.0))
                                                    .child(d),
                                            )
                                        })
                                        .child(
                                            div()
                                                .pt(px(6.0))
                                                .flex()
                                                .items_center()
                                                .flex_wrap()
                                                .gap(px(8.0))
                                                .child(
                                                    primary_cta_btn(
                                                        "play-set-btn",
                                                        if is_playing_set {
                                                            "❚❚  Pause"
                                                        } else {
                                                            "▶  Play"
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
                                                    obsidian_svg_btn(
                                                        "shuffle-set-btn",
                                                        ICON_SHUFFLE,
                                                        16.0,
                                                        self.shuffle,
                                                    )
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            if tracks_for_shuffle.is_empty() {
                                                                return;
                                                            }
                                                            this.shuffle = true;
                                                            let mut shuffled =
                                                                tracks_for_shuffle.clone();
                                                            let mut seed =
                                                                uuid::Uuid::new_v4().as_u128()
                                                                    as u64;
                                                            for i in (1..shuffled.len()).rev() {
                                                                seed = seed
                                                                    .wrapping_mul(
                                                                        6364136223846793005,
                                                                    )
                                                                    .wrapping_add(
                                                                        1442695040888963407,
                                                                    );
                                                                let j = (seed as usize) % (i + 1);
                                                                shuffled.swap(i, j);
                                                            }
                                                            this.play_track_from_list(shuffled, 0);
                                                            this.show_toast("Shuffling set", false);
                                                            cx.notify();
                                                        },
                                                    )),
                                                )
                                                .when(!is_mine, |el| {
                                                    el.child(
                                                        toggle_action_btn(
                                                            "pl-like-btn",
                                                            if is_liked { "♥ Liked" } else { "♡ Like" },
                                                            is_liked,
                                                        )
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.toggle_playlist_like(
                                                                    &pl_for_like,
                                                                );
                                                                cx.notify();
                                                            },
                                                        )),
                                                    )
                                                })
                                                .child(
                                                    toggle_action_btn(
                                                        "pl-repost-btn",
                                                        if is_reposted { "↻ Reposted" } else { "↻ Repost" },
                                                        is_reposted,
                                                    )
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            this.toggle_repost_playlist(
                                                                &pl_for_repost,
                                                            );
                                                            cx.notify();
                                                        },
                                                    )),
                                                )
                                                .when(is_mine && !pl.is_album, |el| {
                                                    el.child(
                                                        obsidian_btn("pl-edit-btn", "Edit")
                                                            .on_click(cx.listener(
                                                                move |this, _, window, cx| {
                                                                    this.open_edit_playlist_modal(
                                                                        &pl_for_edit,
                                                                        window,
                                                                        cx,
                                                                    );
                                                                    cx.notify();
                                                                },
                                                            )),
                                                    )
                                                })
                                                .when_some(permalink, |el, url| {
                                                    el.child(
                                                        obsidian_btn("pl-open-sc", "Open ↗")
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    if let Err(err) =
                                                                        oauth::open_in_browser(&url)
                                                                    {
                                                                        this.show_toast(
                                                                            err.to_string(),
                                                                            true,
                                                                        );
                                                                    }
                                                                    cx.notify();
                                                                },
                                                            )),
                                                    )
                                                }),
                                        ),
                                ),
                        ),
                )
                .child(self.render_track_table("pl-table", &tracks, pl_for_remove, false, cx))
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
                                    .child("Create, edit, and play your SoundCloud sets and saved collections."),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .when(authed, |el| {
                                el.child(
                                    primary_cta_btn("new-pl-btn", "+ New playlist").on_click(
                                        cx.listener(|this, _, window, cx| {
                                            this.open_create_playlist_modal(None, window, cx);
                                            cx.notify();
                                        }),
                                    ),
                                )
                                .child(obsidian_btn("refresh-pl", "↻ Refresh").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.refresh_playlists();
                                        cx.notify();
                                    }),
                                ))
                            })
                            .when(!authed, |el| {
                                el.child(primary_cta_btn("pl-signin-btn", "Sign in").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.open_settings_section(SettingsSection::Auth);
                                        cx.notify();
                                    }),
                                ))
                            }),
                    ),
            )
            .child(if self.loading_playlists && playlists.is_empty() {
                skeleton_card_grid(6, 196.0).into_any_element()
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
                    div().flex().justify_center().child(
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
        remove_from_pl: Option<Playlist>,
        is_queue_view: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let current_id = self.current_track.as_ref().map(|t| t.id);
        let is_playing_now = self.player.status == PlaybackStatus::Playing;
        let full_list: Rc<[Track]> = tracks.into();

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
                    .gap(px(12.0))
                    .text_size(px(12.0))
                    .text_color(Theme::text_muted())
                    .child(div().w(px(32.0)).flex().justify_center().child("#"))
                    .child(div().flex_1().min_w_0().child("Track"))
                    .child(div().w(px(120.0)).child("Genre"))
                    .child(div().w(px(72.0)).flex().justify_end().child("Plays"))
                    .child(div().w(px(64.0)).flex().justify_end().child("Likes"))
                    .child(div().w(px(52.0)).flex().justify_end().child("Time"))
                    .child(div().w(px(if is_queue_view { 128.0 } else { 108.0 }))),
            )
            .child(hairline_h())
            .children(tracks.iter().enumerate().map(|(idx, track)| {
                let is_active = current_id == Some(track.id);
                let is_liked = self.liked_ids.contains(&track.id);
                let art = self.artwork_for(track).map(|a| a.image);
                let list_clone = full_list.clone();
                let track_like = track.clone();
                let track_add_pl = track.clone();
                let track_queue = track.clone();
                let track_open = track.clone();
                let artist_id = track.user.id;
                let pl_rm = remove_from_pl.clone();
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
                            .gap(px(12.0))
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
                                    this.play_track_from_list(list_clone.to_vec(), idx);
                                }
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .w(px(32.0))
                                    .flex()
                                    .justify_center()
                                    .text_size(px(12.5))
                                    .text_color(Theme::text_muted())
                                    .child(if is_active {
                                        eq_bars_animated(
                                            is_playing_now,
                                            self.visual_phase(),
                                            !cx.reduce_motion(),
                                        )
                                        .into_any_element()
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
                                                    .id(SharedString::from(format!(
                                                        "{prefix}-t-{}-{idx}",
                                                        track.id
                                                    )))
                                                    .text_size(px(13.5))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(if is_active {
                                                        Theme::sc_orange_bright()
                                                    } else {
                                                        Theme::text_primary()
                                                    })
                                                    .truncate()
                                                    .hover(|s| {
                                                        s.text_color(Theme::sc_orange_bright())
                                                    })
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.open_track_page(track_open.clone());
                                                        cx.stop_propagation();
                                                        cx.notify();
                                                    }))
                                                    .child(track.title.clone()),
                                            )
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "{prefix}-a-{}-{idx}",
                                                        track.id
                                                    )))
                                                    .text_size(px(12.0))
                                                    .text_color(Theme::text_secondary())
                                                    .truncate()
                                                    .hover(|s| {
                                                        s.text_color(Theme::sc_orange_bright())
                                                    })
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        if artist_id != 0 {
                                                            this.open_artist(artist_id);
                                                            cx.stop_propagation();
                                                            cx.notify();
                                                        }
                                                    }))
                                                    .child(track.user.username.clone()),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .w(px(120.0))
                                    .text_size(px(12.0))
                                    .text_color(Theme::text_secondary())
                                    .truncate()
                                    .child(genre),
                            )
                            .child(
                                div()
                                    .w(px(72.0))
                                    .flex()
                                    .justify_end()
                                    .text_size(px(12.0))
                                    .text_color(Theme::text_secondary())
                                    .child(track.format_plays()),
                            )
                            .child(
                                div()
                                    .w(px(64.0))
                                    .flex()
                                    .justify_end()
                                    .text_size(px(12.0))
                                    .text_color(if is_liked {
                                        Theme::sc_orange_bright()
                                    } else {
                                        Theme::text_secondary()
                                    })
                                    .child(track.format_likes()),
                            )
                            .child(
                                div()
                                    .w(px(52.0))
                                    .flex()
                                    .justify_end()
                                    .text_size(px(12.0))
                                    .text_color(Theme::text_secondary())
                                    .child(track.format_duration()),
                            )
                            .child(
                                div()
                                    .w(px(if is_queue_view { 128.0 } else { 108.0 }))
                                    .flex()
                                    .justify_end()
                                    .gap(px(2.0))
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
                                    .when(is_queue_view, |el| {
                                        el.child(
                                            obsidian_icon_btn(
                                                SharedString::from(format!(
                                                    "{prefix}-up-{}-{idx}",
                                                    track.id
                                                )),
                                                "↑",
                                                false,
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.move_queue_item(idx, -1);
                                                cx.stop_propagation();
                                                cx.notify();
                                            })),
                                        )
                                        .child(
                                            obsidian_icon_btn(
                                                SharedString::from(format!(
                                                    "{prefix}-dn-{}-{idx}",
                                                    track.id
                                                )),
                                                "↓",
                                                false,
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.move_queue_item(idx, 1);
                                                cx.stop_propagation();
                                                cx.notify();
                                            })),
                                        )
                                        .child(
                                            obsidian_icon_btn(
                                                SharedString::from(format!(
                                                    "{prefix}-rm-{}-{idx}",
                                                    track.id
                                                )),
                                                "×",
                                                false,
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.remove_queue_item(idx);
                                                cx.stop_propagation();
                                                cx.notify();
                                            })),
                                        )
                                    })
                                    .when(!is_queue_view, |el| {
                                        el.child(
                                            obsidian_icon_btn(
                                                SharedString::from(format!(
                                                    "{prefix}-pl-{}-{idx}",
                                                    track.id
                                                )),
                                                "≡",
                                                false,
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.open_add_to_playlist_modal(
                                                    track_add_pl.clone(),
                                                );
                                                cx.stop_propagation();
                                                cx.notify();
                                            })),
                                        )
                                        .when_some(pl_rm, |h, pl| {
                                            let tid = track.id;
                                            h.child(
                                                obsidian_icon_btn(
                                                    SharedString::from(format!(
                                                        "{prefix}-rmpl-{}-{idx}",
                                                        track.id
                                                    )),
                                                    "×",
                                                    false,
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.remove_track_from_playlist(
                                                        pl.clone(),
                                                        tid,
                                                    );
                                                    cx.stop_propagation();
                                                    cx.notify();
                                                })),
                                            )
                                        })
                                        .when(remove_from_pl.is_none(), |h| {
                                            h.child(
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
                                            )
                                        })
                                    }),
                            ),
                    )
                    .child(hairline_h())
            }))
    }

    fn render_likes(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let likes = self.likes.clone();
        let liked_sets = self.liked_sets.clone();
        let reposts = self.my_reposts.clone();
        let authed = self.auth.authenticated;
        let loading = self.loading_likes;
        let has_more_likes = self.likes_next_href.is_some();
        let loading_more_likes = self.loading_more_likes;
        let likes_for_play = likes.clone();
        let tab = self.likes_tab;
        let err_msg = self.likes_error.clone();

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
                                    .child("Likes and library"),
                            )
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .text_color(Theme::text_secondary())
                                    .child(format!(
                                        "{} tracks · {} sets · {} reposts",
                                        likes.len().max(self.liked_ids.len()),
                                        liked_sets.len().max(self.liked_playlist_ids.len()),
                                        reposts.len().max(self.reposted_track_ids.len())
                                    )),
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
                                        this.refresh_liked_sets();
                                        if this.auth.auth_mode == AuthMode::ApiV2Token {
                                            this.refresh_my_reposts();
                                        }
                                        cx.notify();
                                    }),
                                ))
                            })
                            .when(!authed, |el| {
                                el.child(primary_cta_btn("likes-signin-btn", "Sign in").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.open_settings_section(SettingsSection::Auth);
                                        cx.notify();
                                    }),
                                ))
                            })
                            .when(tab == LikesTab::Tracks && !likes.is_empty(), |el| {
                                el.child(primary_cta_btn("play-likes", "▶  Play likes").on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.play_track_from_list(likes_for_play.clone(), 0);
                                        cx.notify();
                                    }),
                                ))
                            }),
                    ),
            )
            .child(
                obsidian_well()
                    .p(px(3.0))
                    .rounded(px(10.0))
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .child(
                        Self::render_segmented_tab("ltab-tracks", "Tracks", tab == LikesTab::Tracks)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.likes_tab = LikesTab::Tracks;
                                cx.notify();
                            })),
                    )
                    .child(
                        Self::render_segmented_tab(
                            "ltab-sets",
                            "Sets & albums",
                            tab == LikesTab::Sets,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.likes_tab = LikesTab::Sets;
                            if this.liked_sets.is_empty() && this.auth.authenticated {
                                this.refresh_liked_sets();
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        Self::render_segmented_tab(
                            "ltab-reposts",
                            "Reposts",
                            tab == LikesTab::Reposts,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.likes_tab = LikesTab::Reposts;
                            if this.my_reposts.is_empty()
                                && this.auth.authenticated
                                && this.auth.auth_mode == AuthMode::ApiV2Token
                            {
                                this.refresh_my_reposts();
                            }
                            cx.notify();
                        })),
                    ),
            )
            .child(match tab {
                LikesTab::Tracks => {
                    if loading && likes.is_empty() {
                        skeleton_stream_rows(6).into_any_element()
                    } else if likes.is_empty() {
                        if let Some(err) = err_msg {
                            self.render_empty_card(
                                "Could not load likes",
                                &err,
                            )
                            .into_any_element()
                        } else {
                            self.render_empty_card(
                                if authed {
                                    "No liked tracks yet"
                                } else {
                                    "Connect your account for synced likes"
                                },
                                if authed {
                                    "Tracks you like on SoundCloud will appear here. Try clicking Refresh."
                                } else {
                                    "Sign in via your browser (Settings → Import from browser) or paste an OAuth token."
                                },
                            )
                            .into_any_element()
                        }
                    } else {
                        self.render_stream_rows("likes", &likes, cx)
                            .into_any_element()
                    }
                }
                LikesTab::Sets => {
                    if self.loading_liked_sets && liked_sets.is_empty() {
                        skeleton_card_grid(4, 196.0).into_any_element()
                    } else if liked_sets.is_empty() {
                        self.render_empty_card(
                            "No liked sets yet",
                            "Playlists and albums you like on SoundCloud will appear here.",
                        )
                        .into_any_element()
                    } else {
                        self.render_playlist_grid(&liked_sets, cx)
                            .into_any_element()
                    }
                }
                LikesTab::Reposts => {
                    if reposts.is_empty() {
                        self.render_empty_card(
                            "No reposts loaded",
                            "Tracks you repost on SoundCloud appear here when signed in with a browser session.",
                        )
                        .into_any_element()
                    } else {
                        self.render_stream_rows("reposts", &reposts, cx)
                            .into_any_element()
                    }
                }
            })
            .when(tab == LikesTab::Tracks && has_more_likes, |el| {
                el.child(
                    div().flex().justify_center().child(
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
            .when(tab == LikesTab::Sets && self.liked_sets_next_href.is_some(), |el| {
                el.child(
                    div().flex().justify_center().child(
                        obsidian_btn("load-more-liked-sets", "Load more sets").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.load_more_liked_sets();
                                cx.notify();
                            }),
                        ),
                    ),
                )
            })
            .when(tab == LikesTab::Reposts && self.my_reposts_next_href.is_some(), |el| {
                el.child(
                    div().flex().justify_center().child(
                        obsidian_btn("load-more-reposts", "Load more reposts").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.load_more_my_reposts();
                                cx.notify();
                            }),
                        ),
                    ),
                )
            })
    }

    fn render_following(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let users = self.following_users.clone();
        let authed = self.auth.authenticated;
        let has_more = self.following_next_href.is_some();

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
                                    .child("Following"),
                            )
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .text_color(Theme::text_secondary())
                                    .child(format!(
                                        "{} artists you follow.",
                                        users.len().max(self.following_ids.len())
                                    )),
                            ),
                    )
                    .when(authed, |el| {
                        el.child(obsidian_btn("refresh-following", "↻ Refresh").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.refresh_following();
                                cx.notify();
                            }),
                        ))
                    }),
            )
            .child(if self.loading_following && users.is_empty() {
                skeleton_card_grid(6, 210.0).into_any_element()
            } else if users.is_empty() {
                self.render_empty_card(
                    if authed {
                        "Not following anyone yet"
                    } else {
                        "Sign in to see artists you follow"
                    },
                    "Search for artists and click Follow to build your SoundCloud stream.",
                )
                .into_any_element()
            } else {
                self.render_artist_grid("following", &users, cx)
                    .into_any_element()
            })
            .when(has_more, |el| {
                el.child(
                    div().flex().justify_center().child(
                        obsidian_btn("load-more-following", "Load more artists").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.load_more_following();
                                cx.notify();
                            }),
                        ),
                    ),
                )
            })
    }

    fn render_history(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let tracks = self.history_tracks.clone();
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
                                    .child("Listening history"),
                            )
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .text_color(Theme::text_secondary())
                                    .child(format!("{} recently played tracks.", tracks.len())),
                            ),
                    )
                    .when(
                        self.auth.authenticated && self.auth.auth_mode == AuthMode::ApiV2Token,
                        |el| {
                            el.child(obsidian_btn("refresh-history", "↻ Sync").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.refresh_history();
                                    cx.notify();
                                }),
                            ))
                        },
                    ),
            )
            .child(if self.loading_history && tracks.is_empty() {
                skeleton_stream_rows(5).into_any_element()
            } else if tracks.is_empty() {
                self.render_empty_card(
                    "No listening history yet",
                    "Tracks you play in Soundrust or on SoundCloud will appear here.",
                )
                .into_any_element()
            } else {
                self.render_stream_rows("history", &tracks, cx)
                    .into_any_element()
            })
    }

    fn render_search(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let search_focused = self.active_input == ActiveInput::Search;
        let query_empty = self.search_query.is_empty();
        let show_recent = self.search_query.trim().is_empty();
        let display_query = if query_empty {
            "Search tracks, artists, playlists, or paste a SoundCloud URL...".to_string()
        } else if search_focused {
            format!("{}|", self.search_query)
        } else {
            self.search_query.clone()
        };
        let recent = self.config.recent_searches.clone();
        let recent_items = self.config.recent_search_items.clone();
        let has_any_recent = !recent.is_empty() || !recent_items.is_empty();
        let mut recent_users = Vec::new();
        let mut recent_tracks = Vec::new();
        let mut recent_playlists = Vec::new();
        let mut recent_albums = Vec::new();
        if show_recent {
            for item in &recent_items {
                match item {
                    RecentSearchItem::Artist { user } => recent_users.push(user.clone()),
                    RecentSearchItem::Track { track } => recent_tracks.push(track.clone()),
                    RecentSearchItem::Playlist { playlist } if playlist.is_album => {
                        recent_albums.push(playlist.clone());
                    }
                    RecentSearchItem::Playlist { playlist } => {
                        recent_playlists.push(playlist.clone());
                    }
                }
            }
        }
        let tab = self.search_tab;
        let tracks = self.search_tracks.clone();
        let users = self.search_users.clone();
        let playlists = self.search_playlists.clone();
        let albums = self.search_albums.clone();
        let loading = self.loading_search;
        let has_more = !show_recent
            && match tab {
                SearchTab::All | SearchTab::Tracks => self.search_tracks_next.is_some(),
                SearchTab::Artists => self.search_users_next.is_some(),
                SearchTab::Playlists => self.search_playlists_next.is_some(),
                SearchTab::Albums => self.search_albums_next.is_some(),
            };
        let any_results = !tracks.is_empty()
            || !users.is_empty()
            || !playlists.is_empty()
            || !albums.is_empty();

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
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .max_w(px(720.0))
                            .child(
                                obsidian_well()
                                    .id("search-bar-input")
                                    .flex_1()
                                    .min_w_0()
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
                                        svg()
                                            .data(ICON_SEARCH)
                                            .w(px(16.0))
                                            .h(px(16.0))
                                            .flex_shrink_0()
                                            .text_color(if search_focused {
                                                Theme::sc_orange()
                                            } else {
                                                Theme::text_secondary()
                                            }),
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
                                        el.child(
                                            obsidian_icon_btn("clear-search-btn", "×", false)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.search_query.clear();
                                                    cx.stop_propagation();
                                                    cx.notify();
                                                })),
                                        )
                                    }),
                            )
                            .child(primary_cta_btn("run-search-btn", "Search").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.run_search();
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(
                        obsidian_well()
                            .p(px(3.0))
                            .rounded(px(10.0))
                            .flex()
                            .items_center()
                            .gap(px(2.0))
                            .child(
                                Self::render_segmented_tab("stab-all", "All", tab == SearchTab::All)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.search_tab = SearchTab::All;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Self::render_segmented_tab(
                                    "stab-tracks",
                                    "Tracks",
                                    tab == SearchTab::Tracks,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.search_tab = SearchTab::Tracks;
                                    cx.notify();
                                })),
                            )
                            .child(
                                Self::render_segmented_tab(
                                    "stab-artists",
                                    "Artists",
                                    tab == SearchTab::Artists,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.search_tab = SearchTab::Artists;
                                    cx.notify();
                                })),
                            )
                            .child(
                                Self::render_segmented_tab(
                                    "stab-playlists",
                                    "Playlists",
                                    tab == SearchTab::Playlists,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.search_tab = SearchTab::Playlists;
                                    cx.notify();
                                })),
                            )
                            .child(
                                Self::render_segmented_tab(
                                    "stab-albums",
                                    "Albums",
                                    tab == SearchTab::Albums,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.search_tab = SearchTab::Albums;
                                    cx.notify();
                                })),
                            ),
                    )
                    .when(show_recent && has_any_recent, |el| {
                        el.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .text_size(px(20.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(Theme::text_primary())
                                        .child("Recent searches"),
                                )
                                .child(
                                    obsidian_btn("clear-search-history", "Clear history")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.clear_search_history();
                                            cx.notify();
                                        })),
                                ),
                        )
                    })
                    .when(show_recent && !recent.is_empty(), |el| {
                        el.child(
                            div()
                                .flex()
                                .items_center()
                                .flex_wrap()
                                .gap(px(10.0))
                                .text_size(px(12.5))
                                .children(recent.into_iter().enumerate().map(|(i, q)| {
                                    let q_click = q.clone();
                                    div()
                                        .id(SharedString::from(format!("recent-q-{i}")))
                                        .px(px(11.0))
                                        .py(px(5.0))
                                        .rounded_full()
                                        .bg(Theme::bg_well())
                                        .border_1()
                                        .border_color(Theme::hairline())
                                        .text_color(Theme::text_secondary())
                                        .cursor_pointer()
                                        .hover(|s| {
                                            s.border_color(Theme::hairline_strong())
                                                .text_color(Theme::sc_orange_bright())
                                        })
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
            .child(if show_recent {
                if !has_any_recent {
                    self.render_empty_card(
                        "Search tracks, artists, and sets",
                        "Type a query or paste any soundcloud.com link and press Enter.",
                    )
                    .into_any_element()
                } else {
                    match tab {
                        SearchTab::All => {
                            if recent_items.is_empty() {
                                self.render_empty_card(
                                    "No recent items yet",
                                    "Open any track, artist, or playlist from search results to keep it here.",
                                )
                                .into_any_element()
                            } else {
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(26.0))
                                    .when(!recent_users.is_empty(), |el| {
                                        el.child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(12.0))
                                                .child(
                                                    div()
                                                        .text_size(px(20.0))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(Theme::text_primary())
                                                        .child("Artists"),
                                                )
                                                .child(self.render_artist_grid(
                                                    "recent-s-art",
                                                    &recent_users,
                                                    cx,
                                                )),
                                        )
                                    })
                                    .when(!recent_tracks.is_empty(), |el| {
                                        el.child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(12.0))
                                                .child(
                                                    div()
                                                        .text_size(px(20.0))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(Theme::text_primary())
                                                        .child("Tracks"),
                                                )
                                                .child(self.render_stream_rows(
                                                    "recent-s-tr",
                                                    &recent_tracks,
                                                    cx,
                                                )),
                                        )
                                    })
                                    .when(!recent_playlists.is_empty(), |el| {
                                        el.child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(12.0))
                                                .child(
                                                    div()
                                                        .text_size(px(20.0))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(Theme::text_primary())
                                                        .child("Playlists"),
                                                )
                                                .child(self.render_playlist_grid(
                                                    &recent_playlists,
                                                    cx,
                                                )),
                                        )
                                    })
                                    .when(!recent_albums.is_empty(), |el| {
                                        el.child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(12.0))
                                                .child(
                                                    div()
                                                        .text_size(px(20.0))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(Theme::text_primary())
                                                        .child("Albums"),
                                                )
                                                .child(self.render_playlist_grid(
                                                    &recent_albums,
                                                    cx,
                                                )),
                                        )
                                    })
                                    .into_any_element()
                            }
                        }
                        SearchTab::Tracks => {
                            if recent_tracks.is_empty() {
                                self.render_empty_card(
                                    "No recent tracks",
                                    "Play or open a track from search results to save it here.",
                                )
                                .into_any_element()
                            } else {
                                self.render_stream_rows("recent-tr", &recent_tracks, cx)
                                    .into_any_element()
                            }
                        }
                        SearchTab::Artists => {
                            if recent_users.is_empty() {
                                self.render_empty_card(
                                    "No recent artists",
                                    "Open an artist from search results to save them here.",
                                )
                                .into_any_element()
                            } else {
                                self.render_artist_grid("recent-art", &recent_users, cx)
                                    .into_any_element()
                            }
                        }
                        SearchTab::Playlists => {
                            if recent_playlists.is_empty() {
                                self.render_empty_card(
                                    "No recent playlists",
                                    "Open a playlist from search results to save it here.",
                                )
                                .into_any_element()
                            } else {
                                self.render_playlist_grid(&recent_playlists, cx)
                                    .into_any_element()
                            }
                        }
                        SearchTab::Albums => {
                            if recent_albums.is_empty() {
                                self.render_empty_card(
                                    "No recent albums",
                                    "Open an album from search results to save it here.",
                                )
                                .into_any_element()
                            } else {
                                self.render_playlist_grid(&recent_albums, cx)
                                    .into_any_element()
                            }
                        }
                    }
                }
            } else if loading && !any_results {
                skeleton_stream_rows(5).into_any_element()
            } else if !any_results {
                self.render_empty_card(
                    "Search tracks, artists, and sets",
                    "Type a query or paste any soundcloud.com link and press Enter.",
                )
                .into_any_element()
            } else {
                match tab {
                    SearchTab::All => div()
                        .flex()
                        .flex_col()
                        .gap(px(26.0))
                        .when(!users.is_empty(), |el| {
                            let slice: Vec<_> = users.iter().take(4).cloned().collect();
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
                                                    .child("Artists"),
                                            )
                                            .child(
                                                div()
                                                    .id("search-more-artists")
                                                    .text_size(px(12.5))
                                                    .text_color(Theme::text_secondary())
                                                    .cursor_pointer()
                                                    .hover(|s| {
                                                        s.text_color(Theme::text_primary())
                                                    })
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.search_tab = SearchTab::Artists;
                                                        cx.notify();
                                                    }))
                                                    .child(format!("See all ({})", users.len())),
                                            ),
                                    )
                                    .child(self.render_artist_grid("s-all", &slice, cx)),
                            )
                        })
                        .when(!tracks.is_empty(), |el| {
                            el.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(12.0))
                                    .child(
                                        div()
                                            .text_size(px(20.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Theme::text_primary())
                                            .child("Tracks"),
                                    )
                                    .child(self.render_stream_rows("search", &tracks, cx)),
                            )
                        })
                        .when(!playlists.is_empty(), |el| {
                            let slice: Vec<_> = playlists.iter().take(4).cloned().collect();
                            el.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(12.0))
                                    .child(
                                        div()
                                            .text_size(px(20.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Theme::text_primary())
                                            .child("Playlists"),
                                    )
                                    .child(self.render_playlist_grid(&slice, cx)),
                            )
                        })
                        .when(!albums.is_empty(), |el| {
                            let slice: Vec<_> = albums.iter().take(4).cloned().collect();
                            el.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(12.0))
                                    .child(
                                        div()
                                            .text_size(px(20.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Theme::text_primary())
                                            .child("Albums"),
                                    )
                                    .child(self.render_playlist_grid(&slice, cx)),
                            )
                        })
                        .into_any_element(),
                    SearchTab::Tracks => {
                        if tracks.is_empty() {
                            self.render_empty_card("No tracks found", "Try another search query.")
                                .into_any_element()
                        } else {
                            self.render_stream_rows("search-tr", &tracks, cx)
                                .into_any_element()
                        }
                    }
                    SearchTab::Artists => {
                        if users.is_empty() {
                            self.render_empty_card("No artists found", "Try another artist name.")
                                .into_any_element()
                        } else {
                            self.render_artist_grid("search-art", &users, cx)
                                .into_any_element()
                        }
                    }
                    SearchTab::Playlists => {
                        if playlists.is_empty() {
                            self.render_empty_card(
                                "No playlists found",
                                "Try another search query.",
                            )
                            .into_any_element()
                        } else {
                            self.render_playlist_grid(&playlists, cx)
                                .into_any_element()
                        }
                    }
                    SearchTab::Albums => {
                        if albums.is_empty() {
                            self.render_empty_card("No albums found", "Try another search query.")
                                .into_any_element()
                        } else {
                            self.render_playlist_grid(&albums, cx).into_any_element()
                        }
                    }
                }
            })
            .when(has_more && any_results, |el| {
                el.child(
                    div().flex().justify_center().child(
                        obsidian_btn(
                            "search-load-more",
                            if self.loading_more_search {
                                "Loading..."
                            } else {
                                "Load more results"
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.load_more_search();
                            cx.notify();
                        })),
                    ),
                )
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
                self.render_track_table("queue-view", &queue, None, true, cx)
                    .into_any_element()
            })
    }

    pub(crate) fn render_kv_row(label: &'static str, value: impl Into<SharedString>) -> Div {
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

    pub(crate) fn render_empty_card(&self, title: &'static str, body: &str) -> Div {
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
                    .child(body.to_string()),
            )
    }

    fn render_inspector(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.inspector_tab;
        let eq_anim = !cx.reduce_motion();
        let eq_phase = self.visual_phase();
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
            .w(px(316.0))
            .flex_shrink_0()
            .h_full()
            .bg(Theme::bg_rail())
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(46.0))
                    .flex_shrink_0()
                    .px(px(12.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        obsidian_well()
                            .p(px(2.0))
                            .rounded(px(10.0))
                            .flex()
                            .items_center()
                            .gap(px(1.0))
                            .child(
                                Self::render_segmented_tab(
                                    "insp-queue",
                                    "Queue",
                                    tab == InspectorTab::Queue,
                                )
                                .px(px(7.5))
                                .text_size(px(11.5))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.inspector_tab = InspectorTab::Queue;
                                    cx.notify();
                                })),
                            )
                            .child(
                                Self::render_segmented_tab(
                                    "insp-lyrics",
                                    "Lyrics",
                                    tab == InspectorTab::Lyrics,
                                )
                                .px(px(7.5))
                                .text_size(px(11.5))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.inspector_tab = InspectorTab::Lyrics;
                                    if let Some(t) = this.current_track.clone() {
                                        this.fetch_lyrics_for_track(&t, false);
                                    }
                                    cx.notify();
                                })),
                            )
                            .child(
                                Self::render_segmented_tab(
                                    "insp-info",
                                    "Info",
                                    tab == InspectorTab::TrackInfo,
                                )
                                .px(px(7.5))
                                .text_size(px(11.5))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.inspector_tab = InspectorTab::TrackInfo;
                                    cx.notify();
                                })),
                            )
                            .child(
                                Self::render_segmented_tab(
                                    "insp-comments",
                                    "Chat",
                                    tab == InspectorTab::Comments,
                                )
                                .px(px(7.5))
                                .text_size(px(11.5))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.inspector_tab = InspectorTab::Comments;
                                    if let Some(t) = this.current_track.clone() {
                                        this.refresh_track_extras(t.id);
                                    }
                                    cx.notify();
                                })),
                            )
                            .child(
                                Self::render_segmented_tab(
                                    "insp-related",
                                    "More",
                                    tab == InspectorTab::Related,
                                )
                                .px(px(7.5))
                                .text_size(px(11.5))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.inspector_tab = InspectorTab::Related;
                                    if let Some(t) = this.current_track.clone() {
                                        this.refresh_track_extras(t.id);
                                    }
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
                    .child(match tab {
                        InspectorTab::Lyrics => self.render_inspector_lyrics(cx).into_any_element(),
                        InspectorTab::Queue => div()
                            .flex()
                            .flex_col()
                            .gap(px(18.0))
                            .when_some(current.clone(), |el, active| {
                                let art = self.artwork_for(&active).map(|a| a.image);
                                let aid = active.user.id;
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
                                        .child({
                                            let dur = self
                                                .player
                                                .duration_sec
                                                .max((active.duration_ms / 1000) as f64)
                                                .max(1.0);
                                            let pos = self.smooth_position_sec().clamp(0.0, dur);
                                            let pct = (pos / dur).clamp(0.0, 1.0) as f32;
                                            let rim = self.effective_rim_accent();
                                            div()
                                                .id("insp-now-playing")
                                                .relative()
                                                .overflow_hidden()
                                                .p(px(12.0))
                                                .rounded(px(14.0))
                                                .bg(Theme::bg_slab_bot())
                                                .border_1()
                                                .border_color(Theme::hairline_strong())
                                                .flex()
                                                .flex_col()
                                                .gap(px(10.0))
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.toggle_play_pause();
                                                    cx.notify();
                                                }))
                                                .child(self.render_ambient_wash(0.22, 0.12, 13.0))
                                                .child(
                                                    div()
                                                        .relative()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(12.0))
                                                        .child(cover_art(art, active.id, 62.0, 10.0))
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .flex()
                                                                .flex_col()
                                                                .gap(px(3.0))
                                                                .child(
                                                                    div()
                                                                        .text_size(px(13.5))
                                                                        .font_weight(
                                                                            FontWeight::SEMIBOLD,
                                                                        )
                                                                        .text_color(
                                                                            Theme::text_primary(),
                                                                        )
                                                                        .truncate()
                                                                        .child(active.title),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .id("insp-np-artist")
                                                                        .text_size(px(12.0))
                                                                        .text_color(
                                                                            Theme::text_secondary(),
                                                                        )
                                                                        .truncate()
                                                                        .hover(|s| {
                                                                            s.text_color(
                                                                                Theme::sc_orange_bright(),
                                                                            )
                                                                        })
                                                                        .on_click(cx.listener(
                                                                            move |this, _, _, cx| {
                                                                                if aid != 0 {
                                                                                    this.open_artist(
                                                                                        aid,
                                                                                    );
                                                                                    cx.stop_propagation();
                                                                                    cx.notify();
                                                                                }
                                                                            },
                                                                        ))
                                                                        .child(
                                                                            active.user.username,
                                                                        ),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .pt(px(2.0))
                                                                        .flex()
                                                                        .items_center()
                                                                        .justify_between()
                                                                        .child(
                                                                            div()
                                                                                .text_size(px(11.0))
                                                                                .text_color(
                                                                                    Theme::text_muted(),
                                                                                )
                                                                                .child(format!(
                                                                                    "{} / {}",
                                                                                    format_seconds(pos),
                                                                                    format_seconds(dur)
                                                                                )),
                                                                        )
                                                                        .child(eq_bars_animated(
                                                                            is_playing, eq_phase,
                                                                            eq_anim,
                                                                        )),
                                                                ),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .relative()
                                                        .w_full()
                                                        .h(px(3.0))
                                                        .rounded_full()
                                                        .bg(Theme::with_alpha(
                                                            Theme::text_primary(),
                                                            0.12,
                                                        ))
                                                        .overflow_hidden()
                                                        .child(
                                                            div()
                                                                .h_full()
                                                                .w(gpui::relative(pct))
                                                                .rounded_full()
                                                                .bg(rim),
                                                        ),
                                                )
                                        }),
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
                                            ),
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
                                                        obsidian_icon_btn(
                                                            SharedString::from(format!(
                                                                "insp-qrm-{q_idx}"
                                                            )),
                                                            "×",
                                                            false,
                                                        )
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.remove_queue_item(q_idx);
                                                                cx.stop_propagation();
                                                                cx.notify();
                                                            },
                                                        )),
                                                    )
                                            }))
                                            .into_any_element()
                                    }),
                            )
                            .into_any_element(),
                        InspectorTab::TrackInfo => {
                            if let Some(active) = current {
                                let art = self.artwork_for(&active).map(|a| a.image);
                                let is_liked = self.liked_ids.contains(&active.id);
                                let is_reposted = self.reposted_track_ids.contains(&active.id);
                                let track_like = active.clone();
                                let track_repost = active.clone();
                                let track_add_pl = active.clone();
                                let track_page = active.clone();
                                let aid = active.user.id;
                                let genre = active
                                    .genre
                                    .clone()
                                    .unwrap_or_else(|| "Music".to_string());
                                let stream_state = if self.active_drm_substitute.is_some() {
                                    "Non-DRM substitute"
                                } else if active.is_drm_only() {
                                    "DRM protected"
                                } else if active.is_preview_only {
                                    "30s preview"
                                } else {
                                    "HLS stream ready"
                                };

                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(14.0))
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
                                                    .id("insp-info-title")
                                                    .text_size(px(16.0))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(Theme::text_primary())
                                                    .cursor_pointer()
                                                    .hover(|s| {
                                                        s.text_color(Theme::sc_orange_bright())
                                                    })
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.open_track_page(track_page.clone());
                                                        cx.notify();
                                                    }))
                                                    .child(active.title.clone()),
                                            )
                                            .child(
                                                div()
                                                    .id("insp-info-artist")
                                                    .text_size(px(13.0))
                                                    .text_color(Theme::text_secondary())
                                                    .cursor_pointer()
                                                    .hover(|s| {
                                                        s.text_color(Theme::sc_orange_bright())
                                                    })
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        if aid != 0 {
                                                            this.open_artist(aid);
                                                            cx.notify();
                                                        }
                                                    }))
                                                    .child(active.user.username.clone()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .gap(px(8.0))
                                            .child(
                                                toggle_action_btn(
                                                    "insp-like-btn",
                                                    if is_liked { "♥ Liked" } else { "♡ Like" },
                                                    is_liked,
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.toggle_like(&track_like);
                                                    cx.notify();
                                                })),
                                            )
                                            .child(
                                                toggle_action_btn(
                                                    "insp-rp-btn",
                                                    if is_reposted { "↻ Reposted" } else { "↻ Repost" },
                                                    is_reposted,
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.toggle_repost_track(&track_repost);
                                                    cx.notify();
                                                })),
                                            )
                                            .child(
                                                obsidian_btn("insp-pl-btn", "+ Playlist").on_click(
                                                    cx.listener(move |this, _, _, cx| {
                                                        this.open_add_to_playlist_modal(
                                                            track_add_pl.clone(),
                                                        );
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
                                                "Reposts",
                                                active.format_reposts(),
                                            ))
                                            .child(hairline_h())
                                            .child(Self::render_kv_row(
                                                "Comments",
                                                active.format_comments(),
                                            ))
                                            .child(hairline_h())
                                            .child(Self::render_kv_row(
                                                "Duration",
                                                active.format_duration(),
                                            ))
                                            .child(hairline_h())
                                            .child(Self::render_kv_row("Stream", stream_state)),
                                    )
                                    .into_any_element()
                            } else {
                                div()
                                    .text_size(px(13.0))
                                    .text_color(Theme::text_muted())
                                    .child("Select a track to inspect metadata.")
                                    .into_any_element()
                            }
                        }
                        InspectorTab::Comments => {
                            let comments = self.track_comments.clone();
                            let active = self.current_track.clone();
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                .when_some(active, |el, tr| {
                                    let dur_ms = tr.duration_ms.max(1);
                                    let open_t = tr.clone();
                                    el.child(
                                        obsidian_btn("insp-open-comments", "Open full track page")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.open_track_page(open_t.clone());
                                                cx.notify();
                                            })),
                                    )
                                    .child(if comments.is_empty() {
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(Theme::text_muted())
                                            .child("No comments loaded for this track yet.")
                                            .into_any_element()
                                    } else {
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(8.0))
                                            .children(comments.into_iter().take(25).map(|c| {
                                                let ratio = (c.timestamp_ms as f32 / dur_ms as f32)
                                                    .clamp(0.0, 1.0);
                                                let tr_seek = tr.clone();
                                                let cuid = c.user.id;
                                                div()
                                                    .p(px(8.0))
                                                    .rounded(px(9.0))
                                                    .bg(Theme::bg_well())
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(2.0))
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .justify_between()
                                                            .text_size(px(11.5))
                                                            .child(
                                                                div()
                                                                    .id(SharedString::from(
                                                                        format!("ic-u-{}", c.id),
                                                                    ))
                                                                    .font_weight(
                                                                        FontWeight::SEMIBOLD,
                                                                    )
                                                                    .text_color(
                                                                        Theme::text_primary(),
                                                                    )
                                                                    .cursor_pointer()
                                                                    .on_click(cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            if cuid != 0 {
                                                                                this.open_artist(
                                                                                    cuid,
                                                                                );
                                                                                cx.notify();
                                                                            }
                                                                        },
                                                                    ))
                                                                    .child(c.user.username.clone()),
                                                            )
                                                            .child(
                                                                div()
                                                                    .id(SharedString::from(
                                                                        format!("ic-t-{}", c.id),
                                                                    ))
                                                                    .text_color(
                                                                        Theme::sc_orange_bright(),
                                                                    )
                                                                    .cursor_pointer()
                                                                    .on_click(cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            this.seek_track(
                                                                                tr_seek.clone(),
                                                                                vec![
                                                                                    tr_seek.clone(),
                                                                                ],
                                                                                0,
                                                                                ratio,
                                                                            );
                                                                            cx.notify();
                                                                        },
                                                                    ))
                                                                    .child(c.format_timestamp()),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(12.0))
                                                            .text_color(Theme::text_secondary())
                                                            .child(c.body),
                                                    )
                                            }))
                                            .into_any_element()
                                    })
                                })
                                .into_any_element()
                        }
                        InspectorTab::Related => {
                            let related = self.track_related.clone();
                            let list = related.clone();
                            if related.is_empty() {
                                div()
                                    .text_size(px(12.5))
                                    .text_color(Theme::text_muted())
                                    .child("Play a track to see related SoundCloud recommendations.")
                                    .into_any_element()
                            } else {
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .children(related.into_iter().enumerate().map(|(i, t)| {
                                        let art = self.artwork_for(&t).map(|a| a.image);
                                        let l = list.clone();
                                        div()
                                            .id(SharedString::from(format!("insp-rel-{i}-{}", t.id)))
                                            .p(px(7.0))
                                            .rounded(px(9.0))
                                            .flex()
                                            .items_center()
                                            .gap(px(10.0))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(Theme::bg_hover()))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.play_track_from_list(l.clone(), i);
                                                cx.notify();
                                            }))
                                            .child(cover_art(art, t.id, 36.0, 7.0))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .flex()
                                                    .flex_col()
                                                    .child(
                                                        div()
                                                            .text_size(px(12.5))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(Theme::text_primary())
                                                            .truncate()
                                                            .child(t.title),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(11.5))
                                                            .text_color(Theme::text_muted())
                                                            .truncate()
                                                            .child(t.user.username),
                                                    ),
                                            )
                                    }))
                                    .into_any_element()
                            }
                        }
                    }),
            )
    }

    fn render_inspector_lyrics(&self, cx: &mut Context<Self>) -> Div {
        let Some(track) = self.current_track.clone() else {
            return self.render_empty_card(
                "No track playing",
                "Play any track to view synchronized lyrics here.",
            );
        };
        let state = self
            .lyrics_cache
            .get(&track.id)
            .cloned()
            .unwrap_or(LyricsState::Loading);
        let offset_ms = self.lyrics_offset_for(track.id);
        let offset_sec = offset_ms as f64 / 1000.0;
        let synced_pos = (self.smooth_position_sec() + offset_sec).max(0.0);
        let dur_sec = self.player.duration_sec.max(1.0);
        let rim = self.effective_rim_accent();

        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Theme::text_secondary())
                    .child("Lyrics"),
            )
            .child(
                div()
                    .id("insp-lyrics-expand")
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rim)
                    .cursor_pointer()
                    .hover(|s| s.text_color(Theme::text_primary()))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_now_playing(cx);
                        cx.notify();
                    }))
                    .child("Fullscreen ↗"),
            );

        let body = match state {
            LyricsState::Loading => div()
                .text_size(px(13.0))
                .text_color(Theme::text_muted())
                .child("Loading lyrics...")
                .into_any_element(),
            LyricsState::Loaded(data) if data.instrumental => self
                .render_empty_card("Instrumental", "This track has no vocals.")
                .into_any_element(),
            LyricsState::Loaded(data) if data.is_synced() => {
                let active_idx = data.active_line_index(synced_pos);
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .children(data.synced.iter().enumerate().map(|(i, line)| {
                        let dist = active_idx.map(|a| a.abs_diff(i)).unwrap_or(i + 1);
                        let is_active = dist == 0;
                        let alpha = match dist {
                            0 => 1.0,
                            1 => 0.56,
                            2 => 0.36,
                            _ => 0.22,
                        };
                        let seek_target =
                            ((line.time_ms as f64 - offset_ms as f64) / 1000.0).clamp(0.0, dur_sec);
                        div()
                            .id(SharedString::from(format!("insp-lyric-{i}")))
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(8.0))
                            .when(is_active, |el| {
                                el.bg(Theme::with_alpha(rim, 0.14))
                                    .border_1()
                                    .border_color(Theme::with_alpha(rim, 0.35))
                            })
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_hover()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_player_position_anchor(seek_target);
                                this.audio.seek_to(seek_target);
                                this.sync_media_controls(true);
                                cx.notify();
                            }))
                            .text_size(px(if is_active { 14.5 } else { 13.0 }))
                            .line_height(px(if is_active { 20.0 } else { 18.0 }))
                            .font_weight(if is_active {
                                FontWeight::BOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(Theme::with_alpha(Theme::text_primary(), alpha))
                            .child(line.text.clone())
                    }))
                    .into_any_element()
            }
            LyricsState::Loaded(data) => div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(data.plain.iter().map(|line| {
                    if line.is_empty() {
                        div().h(px(6.0))
                    } else {
                        div()
                            .text_size(px(13.0))
                            .line_height(px(19.0))
                            .text_color(Theme::text_secondary())
                            .child(line.clone())
                    }
                }))
                .into_any_element(),
            LyricsState::NotFound => self
                .render_empty_card("No lyrics found", "Open fullscreen to search manually.")
                .into_any_element(),
            LyricsState::Error(err) => self
                .render_empty_card("Lyrics unavailable", &err)
                .into_any_element(),
        };

        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(header)
            .child(body)
    }

    fn render_player_dock(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let rim = self.effective_rim_accent();
        let track = self.current_track.clone();
        let is_playing = self.player.status == PlaybackStatus::Playing;
        let is_loading = self.player.status == PlaybackStatus::Loading;
        let dur = self.player.duration_sec.max(0.0);
        let pos = self.smooth_position_sec().clamp(0.0, dur.max(1.0));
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
        let is_reposted = track
            .as_ref()
            .map(|t| self.reposted_track_ids.contains(&t.id))
            .unwrap_or(false);
        let effective_vol = if self.player.muted {
            0.0
        } else {
            self.player.volume
        };
        let dock_seek_cb = track.as_ref().map(|t| {
            let idx = self.current_index.unwrap_or(0);
            self.seek_callback(cx, t.clone(), Rc::from(self.queue.as_slice()), idx)
        });
        let dock_drag_target = track.as_ref().map(|t| WaveformSeekTarget {
            track: t.clone(),
            list: Rc::from(self.queue.as_slice()),
            index: self.current_index.unwrap_or(0),
        });
        let dock_wf_opts = self.waveform_opts("dock-wf", dur, is_loading, true, dock_drag_target, cx);
        let dock_lyric_peek = track
            .as_ref()
            .and_then(|t| self.current_synced_lyric_line(t.id));
        let repeat_icon = match self.repeat_mode {
            RepeatMode::One => ICON_REPEAT_ONE,
            _ => ICON_REPEAT,
        };
        let repeat_active = self.repeat_mode != RepeatMode::Off;
        let lyrics_tab_open = self.inspector_open && self.inspector_tab == InspectorTab::Lyrics;

        obsidian_prism()
            .w_full()
            .h(px(if dock_lyric_peek.is_some() { 94.0 } else { 82.0 }))
            .flex()
            .flex_col()
            .occlude()
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let mut changed = this.handle_eq_drag_move(event.position);
                if this.handle_waveform_drag_move(event.position) {
                    changed = true;
                }
                if changed {
                    cx.notify();
                }
            }))
            .when(track.is_some(), |el| {
                el.child(self.render_ambient_wash(0.20, 0.10, 21.0))
            })
            .child(specular_meniscus(rim, 28.0))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .px(px(18.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(20.0))
                    .child(
                        div()
                            .w(px(290.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .child(if track.is_some() {
                                div()
                                    .id("dock-cover-btn")
                                    .group("dock-cover-btn")
                                    .relative()
                                    .flex_shrink_0()
                                    .rounded(px(10.0))
                                    .overflow_hidden()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_now_playing(cx);
                                        cx.notify();
                                    }))
                                    .child(cover_art(art, wf_seed, 48.0, 10.0))
                                    .child(
                                        div()
                                            .absolute()
                                            .inset_0()
                                            .rounded(px(10.0))
                                            .bg(gpui::rgba(0x0000007a))
                                            .opacity(0.0)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .group_hover("dock-cover-btn", |s| s.opacity(1.0))
                                            .child(
                                                svg()
                                                    .data(ICON_EXPAND)
                                                    .w(px(18.0))
                                                    .h(px(18.0))
                                                    .text_color(Theme::text_primary()),
                                            ),
                                    )
                                    .into_any_element()
                            } else {
                                cover_art(art, wf_seed, 48.0, 10.0)
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(if let Some(t) = track.clone() {
                                        let t_title = t.title.clone();
                                        div()
                                            .id("dock-track-title")
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Theme::text_primary())
                                            .truncate()
                                            .cursor_pointer()
                                            .hover(|s| s.text_color(Theme::sc_orange_bright()))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.open_track_page(t.clone());
                                                cx.notify();
                                            }))
                                            .child(t_title)
                                            .into_any_element()
                                    } else {
                                        div()
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Theme::text_primary())
                                            .truncate()
                                            .child("Nothing playing")
                                            .into_any_element()
                                    })
                                    .child(if is_loading {
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(Theme::text_secondary())
                                            .truncate()
                                            .child("Buffering stream...")
                                            .into_any_element()
                                    } else if let Some(t) = track.clone() {
                                        let aid = t.user.id;
                                        div()
                                            .id("dock-artist-name")
                                            .text_size(px(12.0))
                                            .text_color(Theme::text_secondary())
                                            .truncate()
                                            .cursor_pointer()
                                            .hover(|s| s.text_color(Theme::sc_orange_bright()))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if aid != 0 {
                                                    this.open_artist(aid);
                                                    cx.notify();
                                                }
                                            }))
                                            .child(t.user.username)
                                            .into_any_element()
                                    } else {
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(Theme::text_secondary())
                                            .truncate()
                                            .child("Select a track to start")
                                            .into_any_element()
                                    }),
                            )
                            .when_some(track.clone(), |el, t| {
                                let t_rp = t.clone();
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
                                .child(
                                    obsidian_icon_btn("dock-rp-btn", "↻", is_reposted).on_click(
                                        cx.listener(move |this, _, _, cx| {
                                            this.toggle_repost_track(&t_rp);
                                            cx.notify();
                                        }),
                                    ),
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
                                        obsidian_svg_btn(
                                            "dock-shuffle",
                                            ICON_SHUFFLE,
                                            16.0,
                                            self.shuffle,
                                        )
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
                                    .child(
                                        obsidian_svg_btn("dock-prev", ICON_PREV, 16.0, false)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.play_prev();
                                                cx.notify();
                                            })),
                                    )
                                    .child(play_orb("dock-play", is_playing, 40.0).on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.toggle_play_pause();
                                            cx.notify();
                                        }),
                                    ))
                                    .child(
                                        obsidian_svg_btn("dock-next", ICON_NEXT, 16.0, false)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.play_next();
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        obsidian_svg_btn(
                                            "dock-repeat",
                                            repeat_icon,
                                            16.0,
                                            repeat_active,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.repeat_mode = this.repeat_mode.next();
                                            let msg = match this.repeat_mode {
                                                RepeatMode::Off => "Repeat off",
                                                RepeatMode::All => "Repeat queue",
                                                RepeatMode::One => "Repeat track",
                                            };
                                            this.show_toast(msg, false);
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
                                        div().flex_1().min_w_0().child(mirrored_waveform_enhanced(
                                            "dock-wf",
                                            samples,
                                            progress,
                                            24.0,
                                            1.5,
                                            &[],
                                            dock_seek_cb,
                                            dock_wf_opts,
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
                            )
                            .when_some(dock_lyric_peek, |el, lyric| {
                                el.child(
                                    div()
                                        .id("dock-lyric-peek")
                                        .max_w(px(480.0))
                                        .px(px(8.0))
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .cursor_pointer()
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(Theme::with_alpha(Theme::text_primary(), 0.82))
                                        .hover(|s| s.text_color(rim))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.open_now_playing(cx);
                                            cx.notify();
                                        }))
                                        .child(
                                            svg()
                                                .data(ICON_LYRICS)
                                                .w(px(11.5))
                                                .h(px(11.5))
                                                .flex_shrink_0()
                                                .text_color(rim),
                                        )
                                        .child(div().truncate().child(lyric)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .w(px(230.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(6.0))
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
                                obsidian_svg_btn(
                                    "dock-lyrics-btn",
                                    ICON_LYRICS,
                                    15.0,
                                    lyrics_tab_open,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if this.inspector_open
                                        && this.inspector_tab == InspectorTab::Lyrics
                                    {
                                        this.inspector_open = false;
                                    } else {
                                        this.inspector_open = true;
                                        this.inspector_tab = InspectorTab::Lyrics;
                                        if let Some(t) = this.current_track.clone() {
                                            this.fetch_lyrics_for_track(&t, false);
                                        }
                                    }
                                    cx.notify();
                                })),
                            )
                            .child(
                                obsidian_icon_btn("dock-queue-btn", "≡", self.inspector_open && !lyrics_tab_open)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if this.inspector_open
                                            && this.inspector_tab != InspectorTab::Lyrics
                                        {
                                            this.inspector_open = false;
                                        } else {
                                            this.inspector_open = true;
                                            if this.inspector_tab == InspectorTab::Lyrics {
                                                this.inspector_tab = InspectorTab::Queue;
                                            }
                                        }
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.tick_palette_fade(window, cx);
        if self.player.status == PlaybackStatus::Loading && !cx.reduce_motion() {
            window.request_animation_frame();
        }
        let rim = self.effective_rim_accent();
        let inspector_open = self.inspector_open;
        let tiling = client_tiling(window);
        let is_csd = tiling.is_some();
        let (left_controls, right_controls) = if is_csd {
            render_window_controls(window, cx)
        } else {
            (None, None)
        };
        let (np_left_controls, np_right_controls) = if is_csd && self.now_playing_open {
            render_window_controls(window, cx)
        } else {
            (None, None)
        };

        let content = self.render_content(cx).into_any_element();
        if inspector_open {
            self.inspector_mounted.set(true);
        }
        let inspector_panel = if inspector_open || self.inspector_mounted.get() {
            Some(self.render_inspector(cx).into_any_element())
        } else {
            None
        };
        let inspector_mounted = self.inspector_mounted.clone();
        let nav_gen = self.nav_transition_gen;
        let nav_dir = self.nav_transition_dir;
        const INSPECTOR_WIDTH: f32 = 316.0;
        const INSPECTOR_HAIRLINE_WIDTH: f32 = 1.0;
        const INSPECTOR_TOTAL_WIDTH: f32 = INSPECTOR_WIDTH + INSPECTOR_HAIRLINE_WIDTH;
        let drawer_spring = SpringConfig::new(420.0, 41.0, 1.0);
        let drawer_target = if inspector_open { 1.0_f32 } else { 0.0_f32 };

        let root = div()
            .id("soundrust-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let mut changed = this.handle_eq_drag_move(event.position);
                if this.handle_waveform_drag_move(event.position) {
                    changed = true;
                }
                if changed {
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let mut changed = this.finish_eq_drag();
                    if this.finish_waveform_drag() {
                        changed = true;
                    }
                    if changed {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let mut changed = this.finish_eq_drag();
                    if this.finish_waveform_drag() {
                        changed = true;
                    }
                    if changed {
                        cx.notify();
                    }
                }),
            )
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(Theme::bg_void())
            .text_color(Theme::text_primary())
            .child(
                div()
                    .size_full()
                    .flex()
                    .child(self.render_sidebar(is_csd, left_controls, cx))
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
                            .child(self.render_top_bar(is_csd, right_controls, cx))
                            .child(hairline_h())
                            .child(
                                div()
                                    .id("workspace-body")
                                    .flex_1()
                                    .min_h_0()
                                    .flex()
                                    .with_spring(
                                        "inspector-drawer-progress",
                                        SpringAnimation::new(drawer_spring)
                                            .to(drawer_target)
                                            .with_epsilon(0.003),
                                        move |el, raw_p| {
                                            let p = raw_p.clamp(0.0, 1.0);
                                            let content_pad_x = 32.0 - 4.0 * p;
                                            let content_max_w = 1240.0 - 140.0 * p;
                                            let content_wrap = div()
                                                .relative()
                                                .w_full()
                                                .max_w(px(content_max_w))
                                                .mx_auto()
                                                .child(content);
                                            let content_el = if nav_gen > 0 {
                                                content_wrap
                                                    .with_animation(
                                                        ("content-tab-transition", nav_gen),
                                                        Animation::new(Duration::from_millis(240))
                                                            .with_easing(ease_out_quint()),
                                                        move |el, delta| {
                                                            let alpha =
                                                                (delta * 1.15).clamp(0.0, 1.0);
                                                            let offset_y =
                                                                (1.0 - delta) * 14.0 * nav_dir;
                                                            el.opacity(alpha).top(px(offset_y))
                                                        },
                                                    )
                                                    .into_any_element()
                                            } else {
                                                content_wrap.into_any_element()
                                            };

                                            let row = el.child(
                                                div()
                                                    .id("content-scroll")
                                                    .relative()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .min_h_0()
                                                    .overflow_y_scroll()
                                                    .px(px(content_pad_x))
                                                    .pt(px(24.0))
                                                    .pb(px(124.0))
                                                    .child(content_el),
                                            );

                                            if p <= 0.001 {
                                                inspector_mounted.set(false);
                                                return row;
                                            }
                                            inspector_mounted.set(true);

                                            let drawer_width = INSPECTOR_TOTAL_WIDTH * p;
                                            let hairline_alpha = (p * 4.0).clamp(0.0, 1.0);
                                            let content_alpha = ((p - 0.12) / 0.88).clamp(0.0, 1.0);
                                            let slide_x = (1.0 - p) * 24.0;

                                            row.child(
                                                div()
                                                    .w(px(drawer_width))
                                                    .h_full()
                                                    .flex_shrink_0()
                                                    .overflow_hidden()
                                                    .bg(Theme::bg_rail())
                                                    .flex()
                                                    .child(hairline_v().opacity(hairline_alpha))
                                                    .child(
                                                        div()
                                                            .relative()
                                                            .w(px(INSPECTOR_WIDTH))
                                                            .h_full()
                                                            .flex_shrink_0()
                                                            .overflow_hidden()
                                                            .child(
                                                                div()
                                                                    .relative()
                                                                    .left(px(slide_x))
                                                                    .w(px(INSPECTOR_WIDTH))
                                                                    .h_full()
                                                                    .opacity(content_alpha)
                                                                    .when_some(
                                                                        inspector_panel,
                                                                        |el, panel| el.child(panel),
                                                                    ),
                                                            ),
                                                    ),
                                            )
                                        },
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(px(16.0))
                    .right(px(16.0))
                    .bottom(px(14.0))
                    .child(self.render_player_dock(cx)),
            )
            .when_some(
                self.render_now_playing_overlay(window, is_csd, np_left_controls, np_right_controls, cx),
                |el, overlay| el.child(overlay),
            )
            .when_some(self.render_modal_overlay(cx), |el, modal| el.child(modal))
            .when_some(self.render_toast(cx), |el, toast| el.child(toast));

        #[cfg(target_os = "linux")]
        if let Some(tiling) = tiling {
            return wrap_with_window_frame(root, window, tiling).into_any_element();
        }

        root.into_any_element()
    }
}
