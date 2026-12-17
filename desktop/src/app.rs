//! Estado de la aplicación y lógica de `update`. Las vistas viven en `ui/`.
//!
//! Toda respuesta asíncrona lleva la generación de sesión: un resultado que llega
//! tras cambiar de cuenta se descarta y nunca se mezcla con la cuenta nueva.

pub mod community;
pub mod jam;
pub mod copies;
use crate::api::{self, Api, ApiError, ApiResult};
use crate::directory_login::{Action as DirectoryAction, Picker};
use crate::art::{self, Art, ArtSize, ArtState};
use crate::connect::{self, ConnEvent, ConnectState, Credentials, Inbound, MAX_QUEUE, RemoteDevice};
use crate::audio::{Engine, Event as AudioEvent, LoadError, LocalFile, StreamInfo, TrackRequest};
use crate::lyrics::{self, Lyrics};
use crate::media_keys::{Media, MediaEvent};
use crate::model::*;
use crate::queue::{Queue, Repeat};
use crate::store::{self, History, OfflineEntry, OfflineIndex, SavedQueue, Settings, ThemeChoice};
use crate::ui::{self, theme::Pal};
use iced::animation::Easing;
use iced::futures::{Stream, stream};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{operation, scrollable};
use iced::{Animation, Element, Event, Point, Size, Subscription, Task, Theme, event, mouse, system, window};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

pub const PAGE_SCROLL: &str = "page-scroll";
pub const LYRICS_SCROLL: &str = "lyrics-scroll";
pub const SEARCH_INPUT: &str = "search-input";
pub const LOGIN_FIRST: &str = "login-first";
pub const LOGIN_PASSWORD: &str = "login-password";
pub const MODAL_INPUT: &str = "modal-input";

const MAX_AUTO_SKIPS: u32 = 3;
/// Canciones de «En bucle» en el inicio y en su página.
pub const TOP_HOME: usize = 8;
pub const TOP_PAGE: usize = 100;

// Canales de eventos: los recoge una sola suscripción.
static ENGINE_RX: Mutex<Option<UnboundedReceiver<AudioEvent>>> = Mutex::new(None);
static MEDIA_RX: Mutex<Option<UnboundedReceiver<MediaEvent>>> = Mutex::new(None);

// Posición del cursor para abrir menús. Mover el ratón no provoca un `update`
// (ni, por tanto, reconstruir toda la vista).
static CURSOR_X: AtomicI32 = AtomicI32::new(0);
static CURSOR_Y: AtomicI32 = AtomicI32::new(0);

fn cursor() -> Point {
    Point::new(CURSOR_X.load(Ordering::Relaxed) as f32, CURSOR_Y.load(Ordering::Relaxed) as f32)
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Route {
    Home,
    Search,
    Favorites,
    Albums,
    Artists,
    Tracks,
    Playlists,
    Daily,
    Discovery,
    Community,
    Downloads,
    Recent,
    Top,
    Album(String),
    Artist(String),
    ArtistTracks(String, String),
    Playlist(String),
    UserPlaylist(String),
    Settings,
}

#[derive(Debug, Clone)]
pub enum PageData {
    Loading,
    Error(String),
    Home(Vec<Shelf>),
    Editorial(EditorialPage),
    Albums(Vec<Album>, Option<u64>),
    Artists(Vec<Artist>, Option<u64>),
    Tracks(Vec<Track>, Option<u64>),
    Album(Album),
    Artist(ArtistPage),
    ArtistTracks(String, Vec<Track>),
    Playlist(Playlist),
    UserPlaylist(UserPlaylist, i64),
}

/// De qué lista sale una fila: las filas no clonan la lista entera en cada mensaje.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListRef {
    Page,
    Search,
    Queue,
    /// Tarjetas del inicio.
    Recent,
    Favorites,
    Top,
}

#[derive(Debug, Clone)]
pub struct MenuState {
    pub pos: Point,
    pub track: Track,
    pub list: ListRef,
    pub index: usize,
    pub add_to_playlist: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiSessionKind {
    Radio,
    Dj,
}

#[derive(Debug, Clone)]
pub struct AiSession {
    pub id: String,
    pub kind: AiSessionKind,
    pub title: String,
    pub batch: i32,
    pub seen_ids: Vec<String>,
    pub fetching: bool,
    pub done: bool,
    /// Si se creó controlando un móvil, su id Connect; `None` si es reproducción local.
    pub for_remote: Option<String>,
    pub message: Option<String>,
}

#[derive(Debug, Clone)]
pub enum DjEditTarget {
    LocalQueue,
    UserPlaylist { id: String, name: String, rev: i64, original: Vec<Track> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepChoice {
    Mins(u64),
    EndOfTrack,
}

#[derive(Debug, Clone, Copy)]
pub enum SleepTimer {
    At(Instant),
    EndOfTrack,
}

#[derive(Debug, Clone)]
struct ActiveListen {
    event_id: String,
    track: Track,
    started_at_ms: i64,
    accumulated_ms: u64,
    playing_since: Option<Instant>,
    uploaded_ms: u64,
}

fn unix_now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
pub enum Modal {
    NewPlaylist { name: String, tracks: Vec<Track> },
    Rename { id: String, name: String },
    ConfirmDelete { id: String, name: String },
    LogoutFailed,
    RemoveAllDownloads,
    ChangePassword { current: String, new: String, confirm: String, error: Option<String>, busy: bool },
    ArtistPicker(Vec<ArtistRef>),
    DjLua {
        prompt: String,
        seed: Option<Track>,
        busy: bool,
        status: Option<String>,
        error: Option<String>,
    },
    DjEdit {
        target: DjEditTarget,
        prompt: String,
        busy: bool,
        status: Option<String>,
        error: Option<String>,
    },
    SpotifyImport {
        url: String,
        busy: bool,
        job: Option<SpotifyImportJob>,
        error: Option<String>,
    },
    LinkTv {
        code: String,
        busy: bool,
        inspected: Option<PairingInspectReply>,
        error: Option<String>,
    },
    ConfirmDisablePersonalization,
    ConfirmClearHistory,
}

#[derive(Debug, Clone, Default)]
pub struct LoginForm {
    pub server: String,
    pub username: String,
    pub password: String,
    pub busy: bool,
    pub error: Option<String>,
    pub notice: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LyricsState {
    Idle,
    Loading,
    Missing,
    Failed,
    Ready(Lyrics),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordField {
    Current,
    New,
    Confirm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidePanel {
    Queue,
    Lyrics,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LibFilter {
    #[default]
    All,
    Playlists,
    Albums,
    Artists,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CollectionTab {
    #[default]
    Catalog,
    Saved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ArtistTab {
    #[default]
    Music,
    Albums,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NpSideTab {
    #[default]
    Lyrics,
    Queue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HomeFilter {
    #[default]
    All,
    Albums,
    Artists,
}

#[derive(Debug, Clone)]
pub enum Message {
    Community(community::Action),
    // Ventana y sistema
    SystemMode(iced::theme::Mode),
    Resized(Size),
    Focused,
    TitlebarPress,
    TitlebarMove,
    TitlebarRelease,
    ToggleMaximize,
    ToggleFullscreen,
    MinimizeWindow,
    ShowSystemMenu,
    DragResize(window::Direction),
    WindowMaximized(bool),
    WindowMode(window::Mode),
    CloseRequested,
    KeyPressed(Key, keyboard::Modifiers),
    AnimFrame(Instant),
    #[cfg(target_os = "windows")]
    WindowHandle(u64),

    // Acceso
    LoginServer(String),
    LoginUser(String),
    LoginPass(String),
    LoginSubmit,
    LoginDone(Result<(String, AuthReply, Discovery), String>),
    Directory(DirectoryAction),
    RetiredServer,
    Sources(u64, ApiResult<SourceList>),
    SelectSource(String),
    SessionChecked(u64, ApiResult<AuthReply>),
    PlaybackRestored(u64, String, ApiResult<connect::ResumeReply>),
    Logout,
    LogoutDone(u64, ApiResult<()>),
    LogoutLocal,
    DismissBanner,

    // Navegación
    Go(Route),
    GoFromMenu(Route),
    Back,
    Forward,
    Retry,
    Loaded(u64, Route, ApiResult<PageData>),
    MoreLoaded(u64, Route, ApiResult<PageData>),
    PageScrolled(scrollable::Viewport),

    // Búsqueda
    SearchInput(String),
    SearchFire(u64),
    SearchDone(u64, u64, ApiResult<SearchResults>),
    ClearSearch,
    PickRecentSearch(String),
    RemoveRecentSearch(String),
    ClearRecentSearches,
    FocusSearch,
    ToggleTheme,
    ToggleSidebar,
    SetLibFilter(LibFilter),
    SetAlbumsTab(CollectionTab),
    SetArtistsTab(CollectionTab),
    SetArtistTab(ArtistTab),
    ToggleRemaining,
    SetNpTab(NpSideTab),
    SetHomeFilter(HomeFilter),
    SeekBy(f64),
    OpenArtistOf(Track),
    ArtistResolved(u64, String, ApiResult<Vec<ArtistRef>>),
    ArtistPlaylistsPolled(u64, String, ApiResult<ArtistPlaylistsReply>),
    OpenTrackMenuFor(Track),
    TogglePlaylistEdit,
    SaveQueueAsPlaylist,
    RetryPlayback,
    DismissPlaybackError,
    AdminScan,
    AdminScanDone(u64, ApiResult<ScanStatus>),

    // Personalización con IA, historial en servidor y «Para ti»
    PersonalizationLoaded(u64, ApiResult<PersonalizationStatus>),
    DailyRecsLoaded(u64, ApiResult<DailyRecommendations>),
    RefreshDailyRecs,
    DailyRecsRefreshed(u64, ApiResult<()>),
    RequestTogglePersonalization(bool),
    ConfirmDisablePersonalization,
    PersonalizationUpdated(u64, ApiResult<PersonalizationStatus>),
    ClearHistoryOpen,
    ConfirmClearHistory,
    HistoryCleared(u64, ApiResult<()>),
    ListensUploaded(u64, Vec<String>, ApiResult<()>),

    // Radios con IA y DJ Lua
    StartRadio(Track),
    StartRadioAt(ListRef, usize),
    RadioStarted(u64, u64, Track, Option<String>, ApiResult<AiCollection>),
    RadioPolled(u64, u64, String, Track, Option<String>, u32, ApiResult<AiCollection>),
    AiNextStarted(u64, String, AiSessionKind, i32, ApiResult<()>),
    AiNextPolled(u64, String, AiSessionKind, i32, u32, ApiResult<AiCollection>),
    AiPlaylistPolled(u64, String, ApiResult<AiCollection>),
    OpenDjLua(Option<Track>),
    OpenDjLuaAt(ListRef, usize),
    DjPromptInput(String),
    DjPickSuggestion(String),
    DjClearSeed,
    DjSubmit,
    DjStarted(u64, u64, Option<String>, ApiResult<AiCollection>),
    DjPolled(u64, u64, String, Option<String>, u32, ApiResult<AiCollection>),
    OpenDjEditQueue,
    OpenDjEditPlaylist { id: String, name: String, rev: i64, tracks: Vec<Track> },
    DjEditInput(String),
    DjEditSubmit,
    DjEditStarted(u64, u64, ApiResult<AiCollection>),
    DjEditPolled(u64, u64, String, u32, ApiResult<AiCollection>),
    DjEditApplied(u64, String, ApiResult<()>),

    // Importación de playlist pública de Spotify
    OpenSpotifyImport,
    SpotifyUrlInput(String),
    SpotifyImportSubmit,
    SpotifyImportStarted(u64, u64, ApiResult<SpotifyImportJob>),
    SpotifyImportPolled(u64, u64, String, u32, ApiResult<SpotifyImportJob>),
    SpotifyImportConfirm,
    SpotifyImportSaved(u64, ApiResult<UserPlaylistReply>),

    // Vinculación Android TV + mando remoto Connect + temporizador de sueño
    OpenLinkTv,
    LinkTvCodeInput(String),
    LinkTvInspect,
    LinkTvInspected(u64, ApiResult<PairingInspectReply>),
    LinkTvApprove,
    LinkTvApproved(u64, ApiResult<()>),
    SetRemoteInputAllowed(bool),
    SendRemoteInput(&'static str),
    ConnectPublishTick,
    ToggleSleepMenu,
    SetSleepTimer(Option<SleepChoice>),

    // Portadas
    NeedArt(String, ArtSize),
    ArtLoaded(u64, String, ArtSize, Result<Art, String>),

    // Biblioteca
    LibraryLoaded(u64, ApiResult<Option<Library>>),
    Wrote(u64, ApiResult<()>),
    ToggleFavorite(Track),
    ToggleFavoriteAt(ListRef, usize),
    ToggleFollow(Artist),
    ToggleSaveAlbum(String),
    ToggleSavePlaylist(String),
    PlaylistChanged(u64, String, ApiResult<()>),
    PlaylistAdded(u64, String, String, ApiResult<AddTracksReply>),
    RemoveFromPlaylist(String, String),
    MoveInPlaylist(String, usize, bool),
    AddToPlaylist(String, Vec<Track>),
    CreatedPlaylist(u64, ApiResult<UserPlaylistReply>),
    NewPlaylistOpen(Vec<Track>),
    ModalInput(String),
    ModalSubmit,
    ModalClose,
    RenameOpen(String, String),
    DeleteOpen(String, String),
    Deleted(u64, String, ApiResult<()>),

    // Connect
    Jam(jam::Action),
    Connect(ConnEvent),
    ConnectTimeout(String),
    ConnectFlush,
    ToggleDevices,
    SelectDevice(Option<String>),
    TransferHere,

    // Reproducción
    PlayAt(ListRef, usize),
    PlayAll { shuffle: bool },
    PlayAlbum(String),
    PlayPlaylist(String),
    PlayUserPlaylist(String),
    PlayArtist(String),
    PlayFetched(u64, ApiResult<Vec<Track>>),
    TogglePlay,
    Next,
    Previous,
    ToggleShuffle,
    CycleRepeat,
    ScrubMove(f32),
    ScrubEnd,
    SeekTo(f64),
    Volume(f32),
    ToggleMute,
    Tick,
    Audio(AudioEvent),
    Media(MediaEvent),
    PlayNextAt(ListRef, usize),
    EnqueueAt(ListRef, usize),
    QueueJump(usize),
    QueueRemove(usize),
    QueueMove(usize, usize),
    QueueClearUpcoming,

    // Letras y paneles
    LyricsLoaded(u64, String, ApiResult<Option<(String, Option<String>)>>),
    RetryLyrics,
    LyricJump(f64),
    LyricOffset(f64),
    LyricOffsetReset,
    LyricMeasured(usize, f32),
    LyricsViewport(scrollable::Viewport),
    LyricsUserScroll,
    TogglePanel(SidePanel),
    ToggleNowPlaying,
    SetNpLyrics(bool),

    // Menús, avisos y ajustes
    HoverRow(Option<(ListRef, usize)>),
    OpenMenu(ListRef, usize),
    CloseMenu,
    MenuAddToPlaylist,
    ToastExpired(u64),
    SetQuality(&'static str),
    SetSpatial(bool),
    SetTheme(ThemeChoice),
    SetAutoplay(bool),
    Capabilities(u64, ApiResult<Discovery>),
    DownloadTracks(Vec<Track>),
    DownloadAt(ListRef, usize),
    DownloadPage,
    Copies(copies::Action),
    DownloadDone(u64, u64, String, Result<OfflineEntry, ApiError>),
    DownloadTick,
    ToggleTransfers,
    CancelTransfers,
    RemoveDownload(String),
    RemoveAllDownloadsOpen,
    RemoveAllDownloads,
    PasswordOpen,
    PasswordField(PasswordField, String),
    PasswordDone(u64, ApiResult<()>),
    ContinuationLoaded(u64, String, ApiResult<Vec<Track>>),

    #[cfg(feature = "e2e")]
    E2e(crate::e2e::Step),
    #[cfg(feature = "e2e")]
    Screenshot(String, window::Screenshot),
}

/// Lo que muestran el reproductor y sus controles, sea de este equipo o de un móvil.
pub struct Shown<'a> {
    pub track: &'a Track,
    pub playing: bool,
    pub buffering: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub volume: f32,
    pub muted: bool,
    /// El volumen se puede cambiar (en un móvil exige `queueControl`).
    pub volume_enabled: bool,
    /// En remoto indica si el dispositivo tiene pista siguiente disponible.
    pub can_next: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CommandKind {
    Basic,
    Seek,
    Edit,
    Transfer,
}

#[derive(Debug)]
struct PendingCommand {
    destination: Option<String>,
    id: String,
    kind: CommandKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditKind {
    Structural,
    Volume,
    Mute,
}

#[derive(Debug)]
struct QueuedEdit {
    fields: serde_json::Value,
    kind: EditKind,
    /// Las operaciones por índice valen solo para la cola sobre la que se eligieron.
    revision: Option<String>,
}

pub struct Session {
    pub api: Api,
    pub user: User,
}

pub struct App {
    pub settings: Settings,
    pub system_dark: bool,
    pub pal: Pal,
    pub window_size: Size,
    pub window_id: Option<window::Id>,
    pub window_maximized: bool,
    pub window_fullscreen: bool,
    titlebar_pressed: bool,
    titlebar_press_pos: Option<Point>,
    last_titlebar_click: Option<Instant>,

    pub login: Option<LoginForm>,
    pub directory: Picker,
    pub community: community::State,
    pub sources: SourceList,
    catalog_generation: u64,
    paging: std::collections::HashSet<Route>,
    pub session: Option<Session>,
    pub generation: u64,
    pub offline: Option<String>,
    pub unencrypted: bool,

    pub route: Route,
    back: Vec<Route>,
    forward: Vec<Route>,
    pub pages: HashMap<Route, PageData>,
    pub scroll_y: f32,
    pub viewport_h: f32,

    pub search_text: String,
    pub search_results: Option<SearchResults>,
    pub search_error: Option<String>,
    pub searching: bool,
    search_seq: u64,

    pub art: HashMap<(String, ArtSize), ArtState>,
    pub library: Library,

    pub engine: Engine,
    media: Option<Media>,
    pub queue: Queue,
    pub position: f64,
    pub duration: f64,
    pub scrub: Option<f32>,
    pub paused: bool,
    pub buffering: bool,
    pub info: StreamInfo,
    pub volume: f32,
    pub muted: bool,
    /// Hay audio cargado en el motor. Si no, «reproducir» debe volver a pedirlo.
    engine_loaded: bool,
    current_token: Option<String>,
    preloaded: Option<(String, String)>,
    pending_info: Option<(String, StreamInfo)>,
    token_seq: u64,
    auto_skips: u32,
    last_save: Instant,
    /// Canción para la que ya se pidió continuación, y cuándo se puede reintentar tras un fallo.
    continuation_for: Option<String>,
    continuation_retry: Option<Instant>,

    pub history: History,
    pub offline_index: OfflineIndex,
    list_revision:u64,
    /// Pendientes de descargar, en orden. La primera es la que está en curso.
    pub download_queue: VecDeque<Track>,
    pub downloading: bool,
    download_task: Option<iced::task::Handle>,
    download_cycle: u64,
    pub download_progress: api::DownloadProgress,
    /// El servidor sirve archivos propios: solo entonces se ofrecen descargas permanentes.
    pub can_download: bool,

    pub connect: ConnectState,
    pub jam:jam::State,
    pub devices_open: bool,
    conn_tx: Option<UnboundedSender<String>>,
    conn_pending: Option<PendingCommand>,
    conn_edits: VecDeque<QueuedEdit>,
    conn_latest_queue: Option<(Vec<Track>, usize, bool)>,
    conn_flush_waits: u32,
    conn_seq: u64,
    /// Valores pedidos a un móvil, a la espera de su confirmación.
    pub remote_seek: Option<f64>,
    pub remote_volume: Option<f32>,
    /// Móvil del que se acaba de traer la música, por si aquí no llega a sonar.
    handoff: Option<String>,

    pub lyrics: LyricsState,
    lyrics_for: Option<String>,
    pub lyric_heights: HashMap<usize, f32>,
    lyric_scroll_y: f32,
    pub lyric_viewport_h: f32,
    lyrics_user_until: Option<Instant>,

    pub panel: Option<SidePanel>,
    pub now_playing: bool,
    pub np_lyrics: bool,
    pub np_tab: NpSideTab,
    pub sidebar_collapsed: bool,
    pub lib_filter: LibFilter,
    pub albums_tab: CollectionTab,
    pub artists_tab: CollectionTab,
    pub artist_tab: ArtistTab,
    pub home_filter: HomeFilter,
    pub playlist_edit: bool,
    pub playback_error: Option<String>,
    pub scan_status: Option<String>,
    pub scan_busy: bool,
    pub connect_local_only: bool,
    pub show_remaining: bool,
    pub sleep_open: bool,
    pub sleep_timer: Option<SleepTimer>,
    local_queue_rev: String,
    last_published_rev: Option<String>,
    last_connect_publish: Instant,
    pub personalization: Option<PersonalizationStatus>,
    pub daily_recs: Option<DailyRecommendations>,
    pub daily_refreshing: bool,
    pub ai_session: Option<AiSession>,
    pub last_dj: Option<AiCollection>,
    ai_seq: u64,
    active_listen: Option<ActiveListen>,
    pending_listens: Vec<ListenEvent>,
    uploading_listens: bool,
    pub eq_phase: u64,
    pub hover_row: Option<(ListRef, usize)>,
    pub menu: Option<MenuState>,
    pub modal: Option<Modal>,
    pub toast: Option<String>,
    pub toast_last: String,
    toast_seq: u64,

    // Motor de animaciones suaves a VSync (solo activo mientras haya transiciones en curso).
    boot_at: Instant,
    anim_now: Instant,
    anim_np: Animation<bool>,
    anim_playing: Animation<bool>,
    anim_panel: Animation<bool>,
    last_panel: SidePanel,
    anim_sidebar: Animation<bool>,
    anim_toast: Animation<bool>,
    anim_page: Animation<f32>,
    anim_bg: Animation<f32>,
    bg_from: [f32; 3],
    bg_to: [f32; 3],
    anim_lyric_idx: Option<usize>,
    anim_lyric: Animation<f32>,
    lyrics_scrolling: bool,

    #[cfg(feature = "e2e")]
    pub e2e: crate::e2e::Runner,
}

fn engine_stream() -> impl Stream<Item = Message> {
    let rx = ENGINE_RX.lock().ok().and_then(|mut g| g.take());
    stream::unfold(rx, |rx| async move {
        let mut rx = rx?;
        let ev = rx.recv().await?;
        Some((Message::Audio(ev), Some(rx)))
    })
}

fn media_stream() -> impl Stream<Item = Message> {
    let rx = MEDIA_RX.lock().ok().and_then(|mut g| g.take());
    stream::unfold(rx, |rx| async move {
        let mut rx = rx?;
        let ev = rx.recv().await?;
        Some((Message::Media(ev), Some(rx)))
    })
}

fn on_event(event: Event, status: event::Status, _window: window::Id) -> Option<Message> {
    match event {
        Event::Mouse(mouse::Event::CursorMoved { position }) => {
            CURSOR_X.store(position.x as i32, Ordering::Relaxed);
            CURSOR_Y.store(position.y as i32, Ordering::Relaxed);
            None
        }
        Event::Window(window::Event::Resized(size)) => Some(Message::Resized(size)),
        Event::Window(window::Event::Focused) => Some(Message::Focused),
        Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => match status {
            // Lo que ya usó un campo de texto no es un atajo (⌘← mueve el cursor, no cambia de canción),
            // pero Escape, Tab y F11 siempre se atienden.
            event::Status::Captured if !matches!(key, Key::Named(Named::Escape | Named::Tab | Named::F11)) => None,
            _ => Some(Message::KeyPressed(key, modifiers)),
        },
        _ => None,
    }
}

impl App {
    pub fn boot() -> (App, Task<Message>) {
        let settings = store::load_settings();
        let (etx, erx) = unbounded_channel();
        if let Ok(mut g) = ENGINE_RX.lock() {
            *g = Some(erx);
        }
        let (mtx, mrx) = unbounded_channel();
        if let Ok(mut g) = MEDIA_RX.lock() {
            *g = Some(mrx);
        }
        let engine = Engine::start(etx);
        engine.set_volume(settings.volume);
        std::thread::spawn(art::prune_disk_cache);

        let panel = if settings.lyrics_panel {
            Some(SidePanel::Lyrics)
        } else if settings.queue_panel {
            Some(SidePanel::Queue)
        } else {
            None
        };

        let volume = settings.volume;
        let sidebar_collapsed = settings.sidebar_collapsed;
        let now = Instant::now();
        let default_tone = [0.36, 0.22, 0.60];
        let mut app = App {
            system_dark: true,
            pal: Pal::DARK,
            window_size: Size::new(1280.0, 820.0),
            window_id: None,
            window_maximized: false,
            window_fullscreen: false,
            titlebar_pressed: false,
            titlebar_press_pos: None,
            last_titlebar_click: None,
            login: None,
            directory: Picker::from_settings(&settings),
            community: community::State::default(),
            sources: SourceList::default(),
            catalog_generation: 0,
            paging: std::collections::HashSet::new(),
            session: None,
            generation: 0,
            offline: None,
            unencrypted: false,
            route: Route::Home,
            back: Vec::new(),
            forward: Vec::new(),
            pages: HashMap::new(),
            scroll_y: 0.0,
            viewport_h: 700.0,
            search_text: String::new(),
            search_results: None,
            search_error: None,
            searching: false,
            search_seq: 0,
            art: HashMap::new(),
            library: Library::default(),
            engine,
            media: None,
            queue: Queue::default(),
            position: 0.0,
            duration: 0.0,
            scrub: None,
            paused: true,
            buffering: false,
            info: StreamInfo::default(),
            volume,
            muted: false,
            engine_loaded: false,
            current_token: None,
            preloaded: None,
            pending_info: None,
            token_seq: 0,
            auto_skips: 0,
            last_save: Instant::now(),
            continuation_for: None,
            continuation_retry: None,
            history: History::default(),
            offline_index: OfflineIndex::default(),
            list_revision:0,
            download_queue: VecDeque::new(),
            downloading: false,
            download_task: None,
            download_cycle: 0,
            download_progress: api::DownloadProgress::default(),
            can_download: false,
            connect: ConnectState::default(),
            jam:jam::State::default(),
            devices_open: false,
            conn_tx: None,
            conn_pending: None,
            conn_edits: VecDeque::new(),
            conn_latest_queue: None,
            conn_flush_waits: 0,
            conn_seq: 0,
            remote_seek: None,
            remote_volume: None,
            handoff: None,
            lyrics: LyricsState::Idle,
            lyrics_for: None,
            lyric_heights: HashMap::new(),
            lyric_scroll_y: 0.0,
            lyric_viewport_h: 600.0,
            lyrics_user_until: None,
            panel,
            now_playing: false,
            np_lyrics: true,
            np_tab: NpSideTab::Lyrics,
            sidebar_collapsed,
            lib_filter: LibFilter::All,
            albums_tab: CollectionTab::Catalog,
            artists_tab: CollectionTab::Catalog,
            artist_tab: ArtistTab::Music,
            home_filter: HomeFilter::All,
            playlist_edit: false,
            playback_error: None,
            scan_status: None,
            scan_busy: false,
            connect_local_only: false,
            show_remaining: false,
            sleep_open: false,
            sleep_timer: None,
            local_queue_rev: store::new_uuid(),
            last_published_rev: None,
            last_connect_publish: now,
            personalization: None,
            daily_recs: None,
            daily_refreshing: false,
            ai_session: None,
            last_dj: None,
            ai_seq: 0,
            active_listen: None,
            pending_listens: Vec::new(),
            uploading_listens: false,
            eq_phase: 0,
            hover_row: None,
            menu: None,
            modal: None,
            toast: None,
            toast_last: String::new(),
            toast_seq: 0,
            boot_at: now,
            anim_now: now,
            anim_np: Animation::new(false).duration(Duration::from_millis(380)).easing(Easing::EaseOutQuart),
            anim_playing: Animation::new(false).duration(Duration::from_millis(340)).easing(Easing::EaseOutCubic),
            anim_panel: Animation::new(panel.is_some()).duration(Duration::from_millis(240)).easing(Easing::EaseOutCubic),
            last_panel: panel.unwrap_or(SidePanel::Queue),
            anim_sidebar: Animation::new(sidebar_collapsed).duration(Duration::from_millis(240)).easing(Easing::EaseOutCubic),
            anim_toast: Animation::new(false).duration(Duration::from_millis(200)).easing(Easing::EaseOutCubic),
            anim_page: Animation::new(1.0).duration(Duration::from_millis(180)).easing(Easing::EaseOutCubic),
            anim_bg: Animation::new(1.0).duration(Duration::from_millis(600)).easing(Easing::EaseOutCubic),
            bg_from: default_tone,
            bg_to: default_tone,
            anim_lyric_idx: None,
            anim_lyric: Animation::new(1.0).duration(Duration::from_millis(320)).easing(Easing::EaseOutCubic),
            lyrics_scrolling: false,
            settings,
            #[cfg(feature = "e2e")]
            e2e: crate::e2e::Runner::from_env(),
        };
        app.refresh_palette();

        let mut tasks = vec![system::theme().map(Message::SystemMode), app.sync_window_state()];
        tasks.push(app.start_media(mtx));
        tasks.push(app.resume_session());
        #[cfg(feature = "e2e")]
        tasks.push(crate::e2e::start(&app.e2e));
        (app, Task::batch(tasks))
    }

    fn start_media(&mut self, tx: UnboundedSender<MediaEvent>) -> Task<Message> {
        #[cfg(not(target_os = "windows"))]
        {
            self.media = Some(Media::new(tx, None));
            Task::none()
        }
        #[cfg(target_os = "windows")]
        {
            // SMTC necesita la ventana: se crea cuando exista.
            let _ = MEDIA_TX.set(tx);
            window::latest()
                .then(|id| match id {
                    Some(id) => window::raw_id::<Message>(id),
                    None => Task::none(),
                })
                .map(Message::WindowHandle)
        }
    }

    fn resume_session(&mut self) -> Task<Message> {
        let saved = self.settings.origin.clone().zip(self.settings.user.clone());
        let token = saved.as_ref().and_then(|(o, u)| store::load_token(o, &u.username));
        match (saved, token) {
            (Some((origin, user)), Some(token)) => {
                let api = Api::new(&origin, &token);
                self.enter_session(api, user);
                let api = self.api().expect("sesión recién creada");
                let generation = self.generation;
                let check = Task::perform(async move { api.me().await }, move |r| {
                    Message::SessionChecked(generation, r)
                });
                Task::batch([
                    check,
                    self.check_capabilities(),
                    self.refresh_library(),
                    self.load_personalization(),
                    self.load_daily_recs(),
                    self.flush_pending_listens(),
                    self.load_route(),
                    self.ensure_lyrics(),
                ])
            }
            (saved, _) => {
                let mut form = LoginForm::default();
                if let Some((origin, user)) = saved {
                    form.server = origin;
                    form.username = user.username;
                } else if let Some(origin) = &self.settings.origin {
                    form.server = origin.clone();
                }
                let target = if form.server.is_empty() || form.username.is_empty() { LOGIN_FIRST } else { LOGIN_PASSWORD };
                self.login = Some(form);
                if self.directory.online && self.directory.account.is_some() {
                    return self.update_directory(DirectoryAction::Refresh);
                }
                operation::focus(target)
            }
        }
    }

    /// Prepara el estado de una cuenta. Primero muestra su espejo local.
    fn enter_session(&mut self, mut api: Api, user: User) {
        self.generation += 1;
        self.community=community::State::default();
        self.catalog_generation += 1;
        self.settings.select_profile(&api.origin, &user.id);
        store::save_settings(&self.settings);
        api.source = self.settings.source.clone();
        api.standalone = self.settings.capabilities.server_side_audio;
        api.transcode = self.settings.access.transcode != Some(false);
        let key = &self.settings.profile_key;
        self.login = None;
        self.unencrypted = api.origin.starts_with("http://");
        self.library = store::load_library(key).unwrap_or_default();
        if !self.settings.capabilities.playback_resume
            && let Some(saved) = store::load_queue(&self.settings.playback_key()) {
            self.queue = saved.queue;
            self.position = saved.position;
            self.duration = self.queue.current().map(Track::duration_secs).unwrap_or(0.0);
            if self.queue.current().is_some() {
                self.lyrics_for = None;
            }
        }
        self.history = store::load_history(key);
        self.pending_listens = if self.settings.history() { store::load_pending_listens(key, unix_now_ms()) } else { Vec::new() };
        self.uploading_listens = false;
        self.active_listen = None;
        self.personalization = None;
        self.daily_recs = None;
        self.daily_refreshing = false;
        self.ai_session = None;
        self.last_dj = None;
        self.sleep_timer = None;
        self.sleep_open = false;
        self.local_queue_rev = store::new_uuid();
        self.last_published_rev = None;
        if let Some(task) = self.download_task.take() { task.abort(); }
        self.offline_index = OfflineIndex::default();
        self.can_download = self.settings.access.download != Some(false) &&
            (self.settings.capabilities.downloads || self.settings.capabilities.local_files);
        self.download_queue.clear();
        if self.settings.access.download != Some(false) {
            self.offline_index = store::load_offline(key);
            store::prune_offline_files(key, &self.offline_index);
            self.download_queue = store::load_transfers(key, &self.offline_index);
        }
        self.downloading = false;
        self.session = Some(Session { api, user });
    }

    /// Consulta qué sirve este servidor. Sin respuesta, las descargas siguen desactivadas
    /// (lo ya descargado se puede reproducir igualmente).
    fn load_sources(&self) -> Task<Message> {
        let Some(api) = self.api().filter(|a| a.standalone) else { return Task::none() };
        let generation = self.generation;
        Task::perform(async move { api.sources().await }, move |r| Message::Sources(generation, r))
    }

    fn check_capabilities(&self) -> Task<Message> {
        let Some(api) = self.api() else { return Task::none() };
        let generation = self.generation;
        Task::perform(async move { api::discover(&api.origin).await }, move |r| {
            Message::Capabilities(generation, r)
        })
    }

    /// Pone en marcha la siguiente descarga, de una en una para no saturar la conversión del servidor.
    fn pump_downloads(&mut self) -> Task<Message> {
        if self.downloading || !self.can_download {
            return Task::none();
        }
        let Some(track) = self.download_queue.front().cloned() else { return Task::none() };
        let (Some(api), Some(user)) = (self.api(), self.session.as_ref().map(|_| self.settings.profile_key.clone())) else {
            return Task::none();
        };
        self.downloading = true;
        let generation = self.generation;
        let quality = if api.transcode { self.settings.quality.clone() } else { "original".to_owned() };
        let id = track.id.clone();
        self.download_cycle = self.download_cycle.wrapping_add(1);
        let cycle = self.download_cycle;
        self.download_progress = api::DownloadProgress::default();
        let (task, handle) = Task::perform(store::download_track(api, user, track, quality, self.download_progress.clone()), move |r| {
            Message::DownloadDone(generation, cycle, id.clone(), r)
        }).abortable();
        self.download_task = Some(handle.abort_on_drop());
        task
    }

    fn pause_transfers(&mut self, discard: bool) {
        self.download_cycle = self.download_cycle.wrapping_add(1);
        if let Some(task) = self.download_task.take() { task.abort(); }
        self.downloading = false;
        if discard {
            self.download_queue.clear();
            store::clear_partial(&self.settings.profile_key);
        }
        store::save_transfers(&self.settings.profile_key, &self.download_queue);
    }

    /// Cierra la cuenta en este equipo: nada de A debe quedar visible ni sonando en B.
    fn leave_session(&mut self, notice: Option<String>) -> Task<Message> {
        self.finalize_active_listen();
        self.save_queue();
        self.generation += 1;
        self.community=community::State::default();
        self.ai_session = None;
        self.last_dj = None;
        self.personalization = None;
        self.daily_recs = None;
        self.daily_refreshing = false;
        self.pending_listens.clear();
        self.uploading_listens = false;
        self.sleep_timer = None;
        self.sleep_open = false;
        self.engine.stop();
        self.engine_loaded = false;
        self.current_token = None;
        self.preloaded = None;
        if let Some(m) = &mut self.media {
            m.clear();
        }
        let mut form = LoginForm { notice, ..Default::default() };
        if let Some(s) = self.session.take() {
            store::delete_token(&s.api.origin, &s.user.username);
            form.server = s.api.origin.to_string();
            form.username = s.user.username;
        }
        self.settings.user = None;
        self.catalog_generation += 1;
        self.paging.clear();
        self.sources = SourceList::default();
        self.art.clear();
        self.download_queue.clear();
        if let Some(task) = self.download_task.take() { task.abort(); }
        self.offline_index = OfflineIndex::default();
        self.can_download = false;
        self.downloading = false;
        self.search_seq += 1;
        self.searching = false;
        self.search_error = None;
        self.directory.reset();
        self.directory.online = self.settings.online && self.directory.account.is_some();
        if self.settings.online { form.username.clear(); }
        store::save_settings(&self.settings);
        self.library = Library::default();
        self.queue = Queue::default();
        self.history = History::default();
        self.reset_connect();
        self.continuation_for = None;
        self.continuation_retry = None;
        self.pages.clear();
        self.route = Route::Home;
        self.back.clear();
        self.forward.clear();
        self.search_text.clear();
        self.search_results = None;
        self.position = 0.0;
        self.duration = 0.0;
        self.paused = true;
        self.buffering = false;
        self.info = StreamInfo::default();
        self.lyrics = LyricsState::Idle;
        self.lyrics_for = None;
        self.now_playing = false;
        self.menu = None;
        self.modal = None;
        self.offline = None;
        let target = if form.server.is_empty() || form.username.is_empty() { LOGIN_FIRST } else { LOGIN_PASSWORD };
        self.login = Some(form);
        if self.directory.online { return self.update_directory(DirectoryAction::Refresh); }
        operation::focus(target)
    }

    pub fn api(&self) -> Option<Api> {
        self.session.as_ref().map(|s| s.api.clone())
    }

    pub fn title(&self) -> String {
        match self.shown() {
            Some(s) if s.playing => {
                let (clean, _) = ui::widgets::clean_explicit(&s.track.title);
                format!("{clean} — {}", s.track.artist_line())
            }
            _ if store::PREVIEW => "DuoMusic · Pruebas privadas".to_string(),
            _ => "DuoMusic".to_string(),
        }
    }

    pub fn theme(&self) -> Theme {
        ui::theme::iced_theme(self.pal)
    }

    fn refresh_palette(&mut self) {
        let dark = match self.settings.theme {
            ThemeChoice::System => self.system_dark,
            ThemeChoice::Dark => true,
            ThemeChoice::Light => false,
        };
        self.pal = if dark { Pal::DARK } else { Pal::LIGHT };
        #[cfg(target_os = "macos")]
        crate::macos_window::sync_appearance_async(self.pal.bg.r, self.pal.bg.g, self.pal.bg.b);
    }

    pub fn titlebar_pressed_active(&self) -> bool {
        self.titlebar_pressed
    }

    pub fn is_playing(&self) -> bool {
        self.engine_loaded && !self.paused
    }

    pub fn remote_device(&self) -> Option<&RemoteDevice> {
        self.connect.selected_device()
    }

    /// Lo que hay que mostrar en la salida elegida. Con un móvil elegido que ya no está
    /// no se muestra nada: que desaparezca no significa que suene aquí.
    pub fn shown(&self) -> Option<Shown<'_>> {
        if self.connect.selected.is_some() {
            let d = self.remote_device()?;
            let s = d.state.as_ref()?;
            let volume_enabled = d.can("queueControl") && s.volume.is_some();
            return Some(Shown {
                track: &s.track,
                playing: s.playing,
                buffering: s.buffering,
                shuffle: s.shuffle,
                repeat: s.repeat_mode(),
                volume: self.remote_volume.or(s.volume).unwrap_or(1.0),
                muted: s.muted,
                volume_enabled,
                can_next: s.can_next.unwrap_or(true),
            });
        }
        Some(Shown {
            track: self.queue.current()?,
            playing:self.jam.room.as_ref().map_or_else(||self.is_playing(),|r|r.playing),
            buffering: self.buffering,
            shuffle: self.queue.shuffle,
            repeat: self.queue.repeat,
            volume: self.volume,
            muted: self.muted,
            volume_enabled: true,
            can_next: true,
        })
    }

    pub fn shown_position(&self) -> f64 {
        if self.connect.selected.is_some() {
            return match (self.remote_seek, self.remote_device()) {
                (Some(t), _) => t,
                (None, Some(d)) => d.position_at(Instant::now()),
                (None, None) => 0.0,
            };
        }
        self.position
    }

    /// Ajuste de sincronía manual de letras para la canción visible (segundos).
    pub fn current_lyric_offset(&self) -> f64 {
        let Some(id) = self.shown().map(|s| s.track.id.as_str()) else { return 0.0 };
        self.settings.lyric_offsets.get(id).copied().unwrap_or(0.0)
    }

    /// Posición efectiva para resaltar y desplazar la letra (posición + ajuste manual).
    pub fn lyrics_time(&self) -> f64 {
        (self.shown_position() + self.current_lyric_offset()).max(0.0)
    }

    /// ¿Hay una orden remota pendiente sobre un móvil?
    pub fn remote_busy(&self) -> bool {
        self.connect.selected.is_some() && self.conn_pending.is_some()
    }

    pub fn shown_duration(&self) -> f64 {
        if self.connect.selected.is_some() {
            return self.remote_device().and_then(|d| d.state.as_ref()).map_or(0.0, |s| {
                if s.duration > 0.0 { s.duration } else { s.track.duration_secs() }
            });
        }
        self.duration
    }

    /// Cola de la salida elegida y posición actual dentro de ella.
    pub fn shown_queue(&self) -> (&[Track], Option<usize>) {
        if self.connect.selected.is_some() {
            let index = self.remote_device().and_then(|d| d.state.as_ref()).and_then(|s| s.queue_index);
            return (self.connect.selected_queue().unwrap_or(&[]), index);
        }
        (&self.queue.items, self.queue.index)
    }

    pub fn sleep_remaining_label(&self) -> Option<String> {
        match self.sleep_timer? {
            SleepTimer::EndOfTrack => Some("Fin de pista".into()),
            SleepTimer::At(deadline) => {
                let left = deadline.saturating_duration_since(Instant::now()).as_secs();
                let mins = (left + 59) / 60;
                Some(format!("{mins} min"))
            }
        }
    }

    pub fn lyrics_browsing(&self) -> bool {
        self.lyrics_user_until.is_some_and(|u| Instant::now() < u)
    }

    pub fn lyric_scroll_y(&self) -> f32 {
        self.lyric_scroll_y
    }

    pub fn word_timed_visible(&self) -> bool {
        let lyrics_shown = (self.now_playing && self.np_lyrics) || (!self.now_playing && self.panel == Some(SidePanel::Lyrics));
        lyrics_shown && matches!(self.lyrics, LyricsState::Ready(ref l) if l.synced)
    }

    // ---- Progreso de animaciones (0.0..=1.0)

    pub fn np_progress(&self) -> f32 {
        self.anim_np.interpolate(0.0, 1.0, self.anim_now)
    }
    pub fn playing_progress(&self) -> f32 {
        self.anim_playing.interpolate(0.0, 1.0, self.anim_now)
    }
    pub fn panel_progress(&self) -> f32 {
        self.anim_panel.interpolate(0.0, 1.0, self.anim_now)
    }
    pub fn shown_panel(&self) -> SidePanel {
        self.panel.unwrap_or(self.last_panel)
    }
    pub fn sidebar_progress(&self) -> f32 {
        self.anim_sidebar.interpolate(0.0, 1.0, self.anim_now)
    }
    pub fn toast_progress(&self) -> f32 {
        self.anim_toast.interpolate(0.0, 1.0, self.anim_now)
    }
    pub fn page_progress(&self) -> f32 {
        self.anim_page.interpolate_with(|v| v, self.anim_now)
    }
    pub fn bg_tone_now(&self) -> [f32; 3] {
        let t = self.anim_bg.interpolate_with(|v| v, self.anim_now).clamp(0.0, 1.0);
        [
            self.bg_from[0] + (self.bg_to[0] - self.bg_from[0]) * t,
            self.bg_from[1] + (self.bg_to[1] - self.bg_from[1]) * t,
            self.bg_from[2] + (self.bg_to[2] - self.bg_from[2]) * t,
        ]
    }
    pub fn lyric_line_progress(&self, i: usize) -> f32 {
        if self.anim_lyric_idx == Some(i) {
            self.anim_lyric.interpolate_with(|v| v, self.anim_now).clamp(0.0, 1.0)
        } else {
            1.0
        }
    }
    pub fn anim_secs(&self) -> f32 {
        self.anim_now.saturating_duration_since(self.boot_at).as_secs_f32()
    }
    pub fn is_page_loading(&self) -> bool {
        self.session.is_some()
            && (matches!(self.pages.get(&self.route), Some(PageData::Loading))
                || (self.route == Route::Search && self.searching))
    }
    pub fn is_animating(&self) -> bool {
        let now = self.anim_now;
        self.anim_np.is_animating(now)
            || self.anim_playing.is_animating(now)
            || self.anim_panel.is_animating(now)
            || self.anim_sidebar.is_animating(now)
            || self.anim_toast.is_animating(now)
            || self.anim_page.is_animating(now)
            || self.anim_bg.is_animating(now)
            || self.anim_lyric.is_animating(now)
            || self.lyrics_scrolling
            || self.is_page_loading()
            || (self.word_timed_visible() && self.shown().is_some_and(|s| s.playing))
    }

    fn sync_playing_anim(&mut self) {
        let playing = self.shown().is_some_and(|s| s.playing);
        if self.anim_playing.value() != playing {
            let now = Instant::now();
            self.anim_now = now;
            self.anim_playing.go_mut(playing, now);
        }
    }

    fn sync_sidebar_anim(&mut self) {
        let collapsed = self.sidebar_collapsed || self.window_size.width < 1040.0;
        if self.anim_sidebar.value() != collapsed {
            let now = Instant::now();
            self.anim_now = now;
            self.anim_sidebar.go_mut(collapsed, now);
        }
    }

    fn sync_bg_tone(&mut self) {
        let target = self
            .shown()
            .and_then(|s| s.track.cover_big().map(str::to_string))
            .and_then(|u| ui::widgets::tone_of(self, Some(u.as_str())))
            .unwrap_or([0.36, 0.22, 0.60]);
        let diff = (target[0] - self.bg_to[0]).abs()
            + (target[1] - self.bg_to[1]).abs()
            + (target[2] - self.bg_to[2]).abs();
        if diff > 0.01 {
            let now = Instant::now();
            self.anim_now = now;
            self.bg_from = self.bg_tone_now();
            self.bg_to = target;
            self.anim_bg = Animation::new(0.0)
                .duration(Duration::from_millis(600))
                .easing(Easing::EaseOutCubic)
                .go(1.0, now);
        }
    }

    fn trigger_page_enter(&mut self) {
        let now = Instant::now();
        self.anim_now = now;
        self.anim_page = Animation::new(0.0)
            .duration(Duration::from_millis(180))
            .easing(Easing::EaseOutCubic)
            .go(1.0, now);
    }

    fn set_now_playing(&mut self, open: bool) {
        if self.now_playing != open {
            self.now_playing = open;
            let now = Instant::now();
            self.anim_now = now;
            self.anim_np.go_mut(open, now);
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            event::listen_with(on_event),
            window::close_requests().map(|_| Message::CloseRequested),
            Subscription::run(engine_stream),
            Subscription::run(media_stream),
            system::theme_changes().map(Message::SystemMode),
        ];
        if self.downloading && self.route == Route::Downloads {
            subs.push(iced::time::every(Duration::from_millis(300)).map(|_| Message::DownloadTick));
        }
        if let Some(s) = &self.session && self.settings.access.connect != Some(false) {
            let creds = Credentials {
                generation: self.generation,
                origin: s.api.origin.to_string(),
                token: s.api.token().to_string(),
                device_key: self.settings.device_key.clone(),
                device_name: store::device_display_name(),
                allow_remote_input: self.settings.remote_input_allowed,
                watch_sources: self.settings.capabilities.live_sources,
            };
            subs.push(Subscription::run_with(creds, connect::stream).map(Message::Connect));
            if self.connect.connected && self.connect.can_publish {
                // Publicación periódica de estado cada 5 s (solo cuando el socket acepta rol de reproductor).
                subs.push(iced::time::every(Duration::from_secs(5)).map(|_| Message::ConnectPublishTick));
            }
        }
        if self.jam.room.is_some()||self.jam.pending {
            subs.push(iced::time::every(Duration::from_millis(400)).map(|_|Message::Jam(jam::Action::Beat)));
        }
        if self.is_animating() {
            subs.push(window::frames().map(Message::AnimFrame));
        } else if self.shown().is_some_and(|s| s.playing) {
            // Reloj y ecualizador fluido (~20 fps) mientras suena sin transiciones activas.
            subs.push(iced::time::every(Duration::from_millis(50)).map(|_| Message::Tick));
        }
        Subscription::batch(subs)
    }

    pub fn view(&self) -> Element<'_, Message> {
        ui::root(self)
    }

    // ---- Avisos

    fn toast(&mut self, text: impl Into<String>) -> Task<Message> {
        let s = text.into();
        self.toast = Some(s.clone());
        self.toast_last = s;
        self.toast_seq += 1;
        let now = Instant::now();
        self.anim_now = now;
        self.anim_toast.go_mut(true, now);
        let seq = self.toast_seq;
        Task::perform(tokio::time::sleep(Duration::from_millis(3200)), move |_| Message::ToastExpired(seq))
    }

    /// Reacción común a errores de API. Solo un 401 cierra sesión.
    fn api_failure(&mut self, e: &ApiError) -> Task<Message> {
        if e.is_unauthorized() {
            return self.leave_session(Some("La sesión ha caducado. Vuelve a entrar.".into()));
        }
        if e.status.is_none() {
            self.offline = Some("Sin conexión con el servidor. Se muestra lo último guardado.".into());
            return Task::none();
        }
        self.toast(e.user_message())
    }

    /// Fallos de tareas de fondo que el usuario no pidió: un 5xx no merece interrumpirle.
    fn background_failure(&mut self, e: &ApiError) -> Task<Message> {
        if e.is_unauthorized() || e.status.is_none() {
            return self.api_failure(e);
        }
        log::info!("tarea de fondo: {}", e.user_message());
        Task::none()
    }

    // ---- Navegación

    fn go(&mut self, route: Route) -> Task<Message> {
        if route == self.route && !matches!(route, Route::Search) {
            return self.load_route();
        }
        let prev = std::mem::replace(&mut self.route, route);
        self.back.push(prev);
        if self.back.len() > 64 {
            self.back.remove(0);
        }
        self.forward.clear();
        self.after_navigation()
    }

    fn after_navigation(&mut self) -> Task<Message> {
        self.scroll_y = 0.0;
        self.hover_row = None;
        self.set_now_playing(false);
        self.artist_tab = ArtistTab::Music;
        self.playlist_edit = false;
        self.trigger_page_enter();
        let reset = operation::scroll_to(
            PAGE_SCROLL,
            scrollable::AbsoluteOffset { x: None, y: Some(0.0) },
        );
        let focus = if self.route == Route::Search { operation::focus(SEARCH_INPUT) } else { Task::none() };
        Task::batch([reset, focus, self.load_route()])
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }
    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// Carga la página actual. Si hay copia, se muestra mientras se revalida.
    fn load_route(&mut self) -> Task<Message> {
        if self.route == Route::Community { return self.update_community(community::Action::Refresh); }
        if self.community.serial>0 {self.community.reset();}
        let Some(api) = self.api() else { return Task::none() };
        let route = self.route.clone();
        if matches!(
            route,
            Route::Search | Route::Favorites | Route::Playlists | Route::Downloads | Route::Recent | Route::Top | Route::Settings
        ) {
            return Task::none();
        }
        let has_data = matches!(
            self.pages.get(&route),
            Some(d) if !matches!(d, PageData::Loading | PageData::Error(_))
        );
        if !has_data {
            self.pages.insert(route.clone(), PageData::Loading);
        }
        let generation = self.catalog_generation;
        let r2 = route.clone();
        Task::perform(fetch_page(api, route, 0), move |res| Message::Loaded(generation, r2.clone(), res))
    }

    fn more_task(&self, route: Route, offset: u64) -> Task<Message> {
        let Some(api) = self.api() else { return Task::none() };
        let generation = self.catalog_generation;
        let r2 = route.clone();
        Task::perform(fetch_page(api, route, offset), move |res| Message::MoreLoaded(generation, r2.clone(), res))
    }

    /// Pide la siguiente página al aproximarse al final de la visible.
    fn continue_paging(&mut self, route: &Route) -> Task<Message> {
        if self.paging.contains(route) { return Task::none() }
        let progress = match self.pages.get(route) {
            Some(PageData::Albums(v, t)) => Some((v.len() as u64, *t)),
            Some(PageData::Artists(v, t)) => Some((v.len() as u64, *t)),
            Some(PageData::Tracks(v, t)) => Some((v.len() as u64, *t)),
            _ => None,
        };
        match progress {
            Some((have, Some(total))) if have > 0 && have < total => {
                self.paging.insert(route.clone());
                self.more_task(route.clone(), have)
            },
            _ => Task::none(),
        }
    }

    /// Canciones de la lista de la página actual.
    pub fn page_tracks(&self) -> Vec<Track> {
        match (&self.route, self.pages.get(&self.route)) {
            (Route::Favorites, _) => self.library.favorites.iter().map(|s| s.track.clone()).collect(),
            (Route::Downloads, _) => self.offline_index.items.iter().map(|e| e.track.clone()).collect(),
            (Route::Recent, _) => self.recent_tracks(),
            (Route::Top, _) => self.top_tracks(TOP_PAGE),
            (_, Some(PageData::Album(a))) => a.tracks.clone(),
            (_, Some(PageData::Artist(a))) => a.tracks.clone(),
            (_, Some(PageData::ArtistTracks(_, t))) => t.clone(),
            (_, Some(PageData::Playlist(p))) => p.tracks.clone(),
            (_, Some(PageData::UserPlaylist(p, _))) => p.tracks.iter().map(|s| s.track.clone()).collect(),
            (_, Some(PageData::Tracks(t, _))) => t.clone(),
            _ => Vec::new(),
        }
    }

    /// Guarda el texto y programa la búsqueda con una pequeña espera entre pulsaciones.
    fn update_search(&mut self, text: String) -> Task<Message> {
        self.search_text = text;
        self.search_seq += 1;
        let seq = self.search_seq;
        if self.search_text.trim().is_empty() {
            self.search_results = None;
            self.search_error = None;
            self.searching = false;
            return Task::none();
        }
        self.searching = true;
        Task::perform(tokio::time::sleep(Duration::from_millis(220)), move |_| Message::SearchFire(seq))
    }

    pub fn recent_tracks(&self) -> Vec<Track> {
        self.history.recent.iter().map(|p| p.track.clone()).collect()
    }

    pub fn top_tracks(&self, n: usize) -> Vec<Track> {
        self.history.top(n).into_iter().map(|c| c.track.clone()).collect()
    }

    /// Cuenta una escucha de lo que acaba de empezar a sonar en este equipo.
    fn record_play(&mut self) {
        let (Some(track), Some(_)) = (self.queue.current().cloned(), &self.session) else { return };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        self.history.record(&track, now);
        store::save_history(&self.settings.profile_key, &self.history);
    }

    fn list_tracks(&self, list: ListRef) -> Vec<Track> {
        match list {
            ListRef::Page => self.page_tracks(),
            ListRef::Search => self.search_results.as_ref().map(|s| s.tracks.clone()).unwrap_or_default(),
            ListRef::Queue => self.shown_queue().0.to_vec(),
            ListRef::Recent => self.recent_tracks(),
            ListRef::Favorites => self.library.favorites.iter().map(|s| s.track.clone()).collect(),
            ListRef::Top => self.top_tracks(TOP_HOME),
        }
    }

    fn list_track(&self, list: ListRef, i: usize) -> Option<Track> {
        match (list, &self.route, self.pages.get(&self.route)) {
            (ListRef::Queue, ..) => self.shown_queue().0.get(i).cloned(),
            (ListRef::Search, ..) => self.search_results.as_ref()?.tracks.get(i).cloned(),
            (_, Route::Favorites, _) => self.library.favorites.get(i).map(|s| s.track.clone()),
            (_, Route::Downloads, _) => self.offline_index.items.get(i).map(|e| e.track.clone()),
            (ListRef::Recent, ..) | (_, Route::Recent, _) => self.history.recent.get(i).map(|p| p.track.clone()),
            (ListRef::Favorites, ..) => self.library.favorites.get(i).map(|s| s.track.clone()),
            (ListRef::Top, ..) | (_, Route::Top, _) => self.history.top(TOP_PAGE).get(i).map(|c| c.track.clone()),
            (_, _, Some(PageData::Album(a))) => a.tracks.get(i).cloned(),
            (_, _, Some(PageData::Artist(a))) => a.tracks.get(i).cloned(),
            (_, _, Some(PageData::ArtistTracks(_, t))) => t.get(i).cloned(),
            (_, _, Some(PageData::Playlist(p))) => p.tracks.get(i).cloned(),
            (_, _, Some(PageData::UserPlaylist(p, _))) => p.tracks.get(i).map(|s| s.track.clone()),
            (_, _, Some(PageData::Tracks(t, _))) => t.get(i).cloned(),
            _ => None,
        }
    }

    // ---- Biblioteca

    fn refresh_library(&self) -> Task<Message> {
        let Some(api) = self.api() else { return Task::none() };
        let generation = self.generation;
        let known = (self.library.rev > 0 || self.library.catalog_rev.is_some())
            .then(|| (self.library.rev, self.library.catalog_rev.clone()));
        Task::perform(async move { api.library(known).await }, move |r| Message::LibraryLoaded(generation, r))
    }

    fn save_library(&self) {
        if self.session.is_some() {
            store::save_library(&self.settings.profile_key, &self.library);
        }
    }

    fn write<F, Fut>(&self, f: F) -> Task<Message>
    where
        F: FnOnce(Api) -> Fut,
        Fut: Future<Output = ApiResult<()>> + Send + 'static,
    {
        let Some(api) = self.api() else { return Task::none() };
        let generation = self.generation;
        Task::perform(f(api), move |r| Message::Wrote(generation, r))
    }

    fn reload_user_playlist(&self, id: String) -> Task<Message> {
        let Some(api) = self.api() else { return Task::none() };
        let generation = self.catalog_generation;
        let route = Route::UserPlaylist(id);
        let r2 = route.clone();
        Task::perform(fetch_page(api, route, 0), move |res| Message::Loaded(generation, r2.clone(), res))
    }

    // ---- Reproducción

    fn new_token(&mut self, id: &str) -> String {
        self.token_seq += 1;
        format!("{}|{}", self.token_seq, id)
    }

    fn request_for(&mut self, track: &Track) -> Option<TrackRequest> {
        let api = self.api()?;
        let quality = if api.transcode { self.settings.quality.clone() } else { "original".to_owned() };
        let spatial = self.settings.spatial && !api.standalone;
        let token = self.new_token(&track.id);
        let fallback = if spatial {
            // Si el dispositivo no decodifica Dolby Atmos (EC-3), reintenta en estéreo con la misma calidad.
            Some(api.audio_url(&track.id, &quality, false))
        } else if api.transcode && quality == "original" {
            Some(api.audio_url(&track.id, "320", false))
        } else {
            None
        };
        let local = self.offline_index.get(&track.id).map(|e| LocalFile {
            path: store::offline_path(&self.settings.profile_key, &e.file),
            codec: e.codec.clone(),
            bitrate: e.bitrate,
            sample_rate: e.sample_rate,
            duration: e.duration,
        });
        Some(TrackRequest { token, url: api.audio_url(&track.id, &quality, spatial), fallback_url: fallback, auth: api.bearer(), local })
    }

    /// Lanza la canción actual de la cola desde `start`.
    fn play_current(&mut self, start: f64, paused: bool) -> Task<Message> {
        let Some(track) = self.queue.current().cloned() else {
            self.stop_engine();
            return Task::none();
        };
        if self.offline.is_some() && self.offline_index.get(&track.id).is_none() {
            self.stop_engine();
            self.position = start;
            self.on_track_changed(&track);
            return self.toast("Sin conexión: esta canción no está descargada");
        }
        let Some(request) = self.request_for(&track) else { return Task::none() };
        self.playback_error = None;
        self.current_token = Some(request.token.clone());
        self.preloaded = None;
        self.engine.play(request, start, paused);
        self.engine_loaded = true;
        self.paused = paused;
        self.position = start;
        self.scrub = None;
        self.info = StreamInfo::default();
        self.on_track_changed(&track);
        self.bump_local_rev();
        self.publish_local_state(false);
        self.sync_preload();
        self.save_queue();
        let listen_task = self.begin_active_listen(&track, !paused);
        Task::batch([self.load_lyrics(&track), self.maybe_continue(), listen_task])
    }

    fn stop_engine(&mut self) {
        self.finalize_active_listen();
        self.engine.stop();
        self.engine_loaded = false;
        self.paused = true;
        self.buffering = false;
        self.current_token = None;
        self.preloaded = None;
        self.publish_local_state(false);
        if let Some(m) = &mut self.media {
            m.clear();
        }
    }

    /// Mantiene preparada la siguiente canción para encadenarla sin cortes.
    fn sync_preload(&mut self) {
        if self.jam.room.is_some()||!self.engine_loaded {
            return;
        }
        let next = (self.queue.repeat != Repeat::One)
            .then(|| self.queue.peek_auto_next())
            .flatten()
            .and_then(|i| self.queue.items.get(i).cloned());
        match next {
            Some(track) => {
                if self.preloaded.as_ref().is_some_and(|(_, id)| *id == track.id) {
                    return;
                }
                if let Some(req) = self.request_for(&track) {
                    self.preloaded = Some((req.token.clone(), track.id.clone()));
                    self.engine.preload(Some(req));
                }
            }
            None => {
                if self.preloaded.take().is_some() {
                    self.engine.preload(None);
                }
            }
        }
    }

    /// Pide más música si la cola está a punto de acabarse. Solo se llama al empezar una
    /// canción: así «Vaciar» no rellena la cola nada más pulsarlo.
    fn maybe_continue(&mut self) -> Task<Message> {
        if self.jam.room.is_some(){return Task::none()}
        // Si hay una radio/sesión DJ Lua activa para esta salida, tiene prioridad sobre autoplay normal
        // (y funciona incluso si autoplay normal está desactivado).
        if self.ai_session.as_ref().is_some_and(|s| s.for_remote.is_none()) {
            return self.maybe_continue_ai();
        }
        let Some(api) = self.api() else { return Task::none() };
        let Some(seed) = self.queue.current().cloned() else { return Task::none() };
        let idx = self.queue.index.unwrap_or(0);
        let remaining = self.queue.items.len().saturating_sub(idx + 1);
        if !self.settings.autoplay || !self.settings.personalization()
            || remaining > 3
            || self.queue.repeat != Repeat::Off
            || self.continuation_for.as_deref() == Some(&seed.id)
            || self.continuation_retry.is_some_and(|t| Instant::now() < t)
        {
            return Task::none();
        }
        self.continuation_for = Some(seed.id.clone());
        let generation = self.generation;
        // Semillas: hasta 5 pistas recientes terminando en la actual (igual que la web).
        let seed_start = idx.saturating_sub(4);
        let seeds: Vec<Track> = self.queue.items[seed_start..=idx].to_vec();
        let mut exclude: Vec<String> = self.queue.items.iter().rev().take(480).map(|t| t.id.clone()).collect();
        for r in self.history.recent.iter().take(40) {
            if !exclude.contains(&r.track.id) {
                exclude.push(r.track.id.clone());
            }
        }
        exclude.truncate(500);
        let id = seed.id.clone();
        Task::perform(async move { api.continuation(seeds, exclude).await }, move |r| {
            Message::ContinuationLoaded(generation, id.clone(), r)
        })
    }

    fn push_media_track(&mut self, track: &Track, duration: f64) {
        let (clean, _) = ui::widgets::clean_explicit(&track.title);
        if let Some(m) = &mut self.media {
            m.set_track(
                &clean,
                &track.artist_line(),
                track.album.as_deref().unwrap_or(""),
                track.cover(),
                duration,
            );
        }
    }

    fn on_track_changed(&mut self, track: &Track) {
        self.duration = track.duration_secs();
        self.lyrics_user_until = None;
        self.lyric_scroll_y = 0.0;
        self.anim_lyric_idx = None;
        self.lyrics_scrolling = false;
        self.sync_bg_tone();
        self.sync_playing_anim();
        self.push_media_track(track, track.duration_secs());
        self.push_media_state();
    }

    fn push_media_state(&mut self) {
        self.sync_playing_anim();
        let (playing, pos) = match self.shown() {
            Some(s) => (s.playing, self.shown_position()),
            None => (false, 0.0),
        };
        if let Some(m) = &mut self.media {
            m.set_state(playing, pos);
        }
    }

    fn load_lyrics(&mut self, track: &Track) -> Task<Message> {
        if self.lyrics_for.as_deref() == Some(&track.id)
            && !matches!(self.lyrics, LyricsState::Idle | LyricsState::Failed)
        {
            return Task::none();
        }
        self.lyrics_for = Some(track.id.clone());
        self.lyric_heights.clear();
        self.lyrics = LyricsState::Loading;
        let Some(api) = self.api() else { return Task::none() };
        let (generation, id, track) = (self.generation, track.id.clone(), track.clone());
        Task::perform(async move { api.lyrics(&track).await }, move |r| {
            Message::LyricsLoaded(generation, id.clone(), r)
        })
    }

    fn set_queue_and_play(&mut self, tracks: Vec<Track>, start: usize) -> Task<Message> {
        if tracks.is_empty() {
            return Task::none();
        }
        if self.jam.room.is_some(){return self.jam_select(tracks,start,false)}
        // Una selección manual abandona la radio/DJ activa.
        self.ai_session = None;
        if self.connect.selected.is_some() {
            let shuffle = self.remote_device().and_then(|d| d.state.as_ref()).is_some_and(|s| s.shuffle);
            return self.remote_play_queue(tracks, start, shuffle);
        }
        self.auto_skips = 0;
        // Una selección nueva vuelve a poder pedir continuación, aunque sea la misma canción.
        self.continuation_for = None;
        self.queue.set(tracks, start);
        self.bump_local_rev();
        self.play_current(0.0, false)
    }

    fn advance(&mut self, manual: bool) -> Task<Message> {
        let next = if manual { self.queue.peek_next() } else { self.queue.peek_auto_next() };
        match next {
            Some(i) => {
                self.queue.jump(i);
                self.play_current(0.0, false)
            }
            None => {
                // Fin de cola: se queda en la última, lista para volver a empezar.
                self.engine.stop();
                self.engine_loaded = false;
                self.paused = true;
                self.position = 0.0;
                self.current_token = None;
                self.preloaded = None;
                self.push_media_state();
                self.save_queue();
                Task::none()
            }
        }
    }

    fn previous(&mut self) -> Task<Message> {
        if self.position > 3.0 && self.engine_loaded {
            return self.seek(0.0);
        }
        match self.queue.peek_previous() {
            Some(i) => {
                self.queue.jump(i);
                self.play_current(0.0, self.paused && self.engine_loaded)
            }
            None if self.engine_loaded => self.seek(0.0),
            None => Task::none(),
        }
    }

    fn seek(&mut self, secs: f64) -> Task<Message> {
        let max = if self.duration > 0.0 { (self.duration - 0.25).max(0.0) } else { secs };
        let secs = secs.clamp(0.0, max);
        self.position = secs;
        self.lyrics_user_until = None;
        if self.engine_loaded {
            self.engine.seek(secs);
            self.push_media_state();
            self.publish_local_state(false);
            Task::none()
        } else {
            self.play_current(secs, self.paused)
        }
    }

    fn toggle_play(&mut self) -> Task<Message> {
        if self.queue.current().is_none() {
            return Task::none();
        }
        if !self.engine_loaded {
            return self.play_current(self.position, false);
        }
        self.paused = !self.paused;
        self.engine.set_paused(self.paused);
        self.sync_listen_clock();
        self.push_media_state();
        self.publish_local_state(false);
        self.save_queue();
        if self.paused { self.flush_active_listen() } else { Task::none() }
    }

    fn media_set_playing(&mut self, playing: bool) -> Task<Message> {
        if self.shown().is_some_and(|s| s.playing != playing) {
            return self.update(Message::TogglePlay);
        }
        Task::none()
    }

    fn shared_playback(&self) -> bool {
        self.settings.capabilities.playback_resume && self.connect.single != Some(false)
    }

    fn fetch_playback(&self) -> Task<Message> {
        if !self.settings.capabilities.playback_resume || self.engine_loaded || self.connect.selected.is_some() {
            return Task::none();
        }
        let Some(api) = self.api() else { return Task::none() };
        let generation = self.generation;
        let rev = self.local_queue_rev.clone();
        Task::perform(async move { api.resume_playback().await },
            move |r| Message::PlaybackRestored(generation, rev.clone(), r))
    }

    fn restore_playback(&mut self, reply: connect::ResumeReply) -> Task<Message> {
        let single = match reply.playback_mode.as_str() {
            "single" => true,
            "multiple" => false,
            _ => return Task::none(),
        };
        if self.connect.single.is_some_and(|live| live != single) { return Task::none() }
        self.connect.single = Some(single);
        let key = self.settings.playback_key();
        if single {
            store::forget_queue(&key);
            let Some(saved) = reply.snapshot else {
                self.queue = Queue::default();
                self.position = 0.0;
                self.duration = 0.0;
                return Task::none();
            };
            if saved.queue.len() > 1000 || saved.index >= saved.queue.len() { return Task::none() }
            self.queue.shuffle = false;
            self.queue.set(saved.queue, saved.index);
            self.queue.shuffle = saved.shuffle;
            self.queue.repeat = match saved.repeat.as_deref() {
                Some("all") => Repeat::All,
                Some("one") => Repeat::One,
                _ => Repeat::Off,
            };
            self.position = saved.position.max(0.0);
        } else if let Some(saved) = store::load_queue(&key) {
            self.queue = saved.queue;
            self.position = saved.position;
        } else { return Task::none() }
        self.bump_local_rev();
        self.paused = true;
        self.duration = self.queue.current().map(Track::duration_secs).unwrap_or(0.0);
        self.lyrics_for = None;
        self.ensure_lyrics()
    }

    fn save_queue(&mut self) {
        self.last_save = Instant::now();
        if self.session.is_some() && self.jam.room.is_none() && !self.shared_playback() {
            store::save_queue(&self.settings.playback_key(), &SavedQueue { queue: self.queue.clone(), position: self.position });
        }
    }

    fn apply_volume(&self) {
        self.engine.set_volume(if self.muted { 0.0 } else { self.volume });
    }

    fn handle_audio(&mut self, ev: AudioEvent) -> Task<Message> {
        match ev {
            AudioEvent::Started { token } => {
                if self.current_token.as_deref() == Some(&token) {
                    self.handoff = None;
                    self.buffering = false;
                    self.auto_skips = 0;
                    self.sync_listen_clock();
                    self.publish_local_state(false);
                    // Un salto o una pausa no vuelven a emitir `Started`: es una escucha por inicio.
                    self.record_play();
                    return Task::none();
                }
                // La siguiente preparada ya está sonando: el motor la encadenó solo.
                if self.preloaded.as_ref().is_some_and(|(t, _)| *t == token) {
                    if matches!(self.sleep_timer, Some(SleepTimer::EndOfTrack)) {
                        self.sleep_timer = None;
                        self.paused = true;
                        self.engine.set_paused(true);
                        self.sync_listen_clock();
                        self.publish_local_state(false);
                        self.push_media_state();
                        return self.toast("Temporizador de sueño finalizado");
                    }
                    self.preloaded = None;
                    self.current_token = Some(token);
                    if let Some(i) = self.queue.peek_auto_next() {
                        self.queue.jump(i);
                    }
                    self.position = 0.0;
                    self.auto_skips = 0;
                    let pending = self.pending_info.take().filter(|(t, _)| Some(t) == self.current_token.as_ref());
                    self.record_play();
                    if let Some(track) = self.queue.current().cloned() {
                        let listen_task = self.begin_active_listen(&track, !self.paused);
                        self.on_track_changed(&track);
                        self.bump_local_rev();
                        self.publish_local_state(false);
                        self.info = pending.map(|(_, i)| i).unwrap_or_default();
                        if let Some(d) = self.info.duration {
                            self.duration = d;
                        }
                        self.sync_preload();
                        self.save_queue();
                        return Task::batch([self.load_lyrics(&track), self.maybe_continue(), listen_task]);
                    }
                }
                Task::none()
            }
            AudioEvent::Info { token, info } => {
                if self.current_token.as_deref() == Some(&token) {
                    if let Some(d) = info.duration {
                        self.duration = d;
                    }
                    self.info = info;
                } else if self.preloaded.as_ref().is_some_and(|(t, _)| *t == token) {
                    // El motor ya la decodifica, pero aún no suena: se aplica al empezar.
                    self.pending_info = Some((token, info));
                }
                Task::none()
            }
            AudioEvent::Ended { token } => {
                // Órdenes viejas de otra canción no deben mover la cola.
                let current = self.current_token.as_deref() == Some(&token);
                let preloaded = self.preloaded.as_ref().is_some_and(|(t, _)| *t == token);
                if !current && !preloaded {
                    return Task::none();
                }
                let upload = self.flush_active_listen();
                if self.jam.room.is_some(){return Task::batch([upload,self.jam_ended()])}
                if matches!(self.sleep_timer, Some(SleepTimer::EndOfTrack)) {
                    self.sleep_timer = None;
                    self.stop_engine();
                    self.push_media_state();
                    return Task::batch([upload, self.toast("Temporizador de sueño finalizado")]);
                }
                Task::batch([upload, self.advance(false)])
            }
            AudioEvent::Buffering(b) => {
                self.buffering = b;
                self.sync_listen_clock();
                self.publish_local_state(false);
                Task::none()
            }
            AudioEvent::Error { token, error } => {
                if self.current_token.as_deref() != Some(&token) {
                    return Task::none();
                }
                self.handle_audio_error(error)
            }
            AudioEvent::DeviceChanged(_) => Task::none(),
        }
    }

    fn handle_audio_error(&mut self, error: LoadError) -> Task<Message> {
        self.engine_loaded = false;
        self.buffering = false;
        self.paused = true;
        // El móvil se pausó al traer la música: mejor devolvérsela que dejar silencio.
        if let Some(phone) = self.handoff.take()
            && error != LoadError::Unauthorized
        {
            self.connect.select(Some(&phone));
            let resume = self.send_command("play", serde_json::json!({}), CommandKind::Basic);
            let lyrics = self.ensure_lyrics();
            return Task::batch([self.toast("No se pudo reproducir aquí. Sigue en el móvil"), resume, lyrics]);
        }
        match error {
            LoadError::Unauthorized => {
                self.leave_session(Some("La sesión ha caducado. Vuelve a entrar.".into()))
            }
            // Una canción que ya no existe o no se puede leer no debe parar la música.
            LoadError::NotFound | LoadError::Unsupported => {
                let message = error.to_string();
                let toast = self.toast(message);
                self.auto_skips += 1;
                if self.jam.room.is_none() && self.auto_skips <= MAX_AUTO_SKIPS && self.queue.peek_next().is_some() {
                    Task::batch([toast, self.advance(true)])
                } else {
                    toast
                }
            }
            // Red: la canción sigue en su sitio, barra persistente con «Reintentar».
            other => {
                let msg = other.to_string();
                self.playback_error = Some(msg.clone());
                self.push_media_state();
                let check = self.refresh_library();
                Task::batch([self.toast(msg), check])
            }
        }
    }

    fn lyrics_autoscroll(&mut self, dt_secs: f32) -> Task<Message> {
        let LyricsState::Ready(lyrics) = &self.lyrics else {
            self.lyrics_scrolling = false;
            return Task::none();
        };
        if !lyrics.synced || self.lyrics_user_until.is_some_and(|u| Instant::now() < u) {
            self.lyrics_scrolling = false;
            return Task::none();
        }
        self.lyrics_user_until = None;
        let Some(active) = lyrics.active_line(self.lyrics_time() + 0.10) else {
            self.lyrics_scrolling = false;
            return Task::none();
        };
        if self.anim_lyric_idx != Some(active) {
            self.anim_lyric_idx = Some(active);
            let now = self.anim_now;
            self.anim_lyric = Animation::new(0.0)
                .duration(Duration::from_millis(380))
                .easing(Easing::EaseOutQuart)
                .go(1.0, now);
        }
        const FALLBACK: f32 = 44.0;
        let above: f32 = (0..active).map(|i| self.lyric_heights.get(&i).copied().unwrap_or(FALLBACK)).sum();
        // Espaciador superior al 28 % (estilo Apple Music / iOS): la línea activa reposa justo ahí.
        let target = above + ui::lyrics_spacing(self) * active as f32;
        let delta = target - self.lyric_scroll_y;
        if delta.abs() < 0.75 {
            self.lyrics_scrolling = false;
            return Task::none();
        }
        self.lyrics_scrolling = true;
        // Amortiguación exponencial suave tipo spring (independiente de 60/120 Hz).
        let factor = 1.0 - (-7.8 * dt_secs.clamp(0.004, 0.12)).exp();
        self.lyric_scroll_y += delta * factor;
        operation::scroll_to(
            LYRICS_SCROLL,
            scrollable::AbsoluteOffset { x: None, y: Some(self.lyric_scroll_y) },
        )
    }

    fn fetch_and_play<F, Fut>(&self, f: F) -> Task<Message>
    where
        F: FnOnce(Api) -> Fut,
        Fut: Future<Output = ApiResult<Vec<Track>>> + Send + 'static,
    {
        let Some(api) = self.api() else { return Task::none() };
        let generation = self.generation;
        Task::perform(f(api), move |r| Message::PlayFetched(generation, r))
    }

    fn close_modal_with(&mut self, task: Task<Message>) -> Task<Message> {
        self.modal = None;
        task
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        if let Some(task)=self.jam_intercept(&message){return task;}
        if self.connect.selected.is_some()
            && let Some(task) = self.remote_intercept(&message)
        {
            return task;
        }
        match message {
            Message::Jam(action)=>self.jam_action(action),
            Message::Connect(ev) => self.handle_connect(ev),
            Message::ConnectTimeout(id) => {
                if self.conn_pending.as_ref().is_some_and(|p| p.id == id) {
                    // No se repite: el móvil puede haberla aplicado aunque no llegase la confirmación.
                    self.conn_pending = None;
                    self.conn_edits.clear();
                    self.remote_seek = None;
                    self.remote_volume = None;
                    return self.toast(connect::error_message(Some("DEVICE_TIMEOUT")));
                }
                Task::none()
            }
            Message::ConnectFlush => self.flush_edits(),
            Message::ToggleDevices => {
                self.devices_open = !self.devices_open;
                Task::none()
            }
            Message::SelectDevice(id) => {
                self.devices_open = false;
                self.change_output(id)
            }
            Message::TransferHere => {
                self.devices_open = false;
                self.send_command("transfer", serde_json::json!({}), CommandKind::Transfer)
            }
            #[cfg(target_os = "windows")]
            Message::WindowHandle(raw) => {
                if let Some(tx) = MEDIA_TX.get() {
                    self.media = Some(Media::new(tx.clone(), Some(raw as *mut std::ffi::c_void)));
                }
                Task::none()
            }
            Message::SystemMode(mode) => {
                self.system_dark = !matches!(mode, iced::theme::Mode::Light);
                self.refresh_palette();
                Task::none()
            }
            Message::Resized(size) => {
                self.window_size = size;
                self.sync_sidebar_anim();
                self.sync_window_state()
            }
            Message::AnimFrame(now) => {
                let dt = now.saturating_duration_since(self.anim_now).as_secs_f32();
                self.anim_now = now;
                if let (Some((token, pos)), Some(cur)) = (self.engine.clock(), &self.current_token) {
                    if token == *cur {
                        self.position = pos;
                    }
                }
                let mut tasks = vec![self.lyrics_autoscroll(dt)];
                if let Some(sleep_task) = self.check_sleep_timer() {
                    tasks.push(sleep_task);
                }
                if self.shown().is_some_and(|s| s.playing) && self.last_save.elapsed() > Duration::from_secs(15) {
                    self.save_queue();
                    self.push_media_state();
                    tasks.push(self.maybe_upload_active_listen());
                }
                Task::batch(tasks)
            }
            Message::Focused => {
                #[cfg(target_os = "macos")]
                crate::macos_window::sync_appearance_async(self.pal.bg.r, self.pal.bg.g, self.pal.bg.b);
                // Otro dispositivo puede haber cambiado la biblioteca o las listas «Para ti».
                Task::batch([
                    self.sync_window_state(),
                    self.refresh_library(),
                    self.load_daily_recs(),
                    self.flush_pending_listens(),
                ])
            }
            Message::TitlebarPress => {
                let now = Instant::now();
                if self.last_titlebar_click.is_some_and(|prev| now.duration_since(prev) < Duration::from_millis(420)) {
                    self.titlebar_pressed = false;
                    self.titlebar_press_pos = None;
                    self.last_titlebar_click = None;
                    return self.toggle_maximize_window();
                }
                self.titlebar_pressed = true;
                self.titlebar_press_pos = Some(cursor());
                self.last_titlebar_click = Some(now);
                Task::none()
            }
            Message::TitlebarMove => {
                if !self.titlebar_pressed {
                    return Task::none();
                }
                let moved = self.titlebar_press_pos.is_none_or(|p| {
                    let cur = cursor();
                    (cur.x - p.x).abs() >= 3.0 || (cur.y - p.y).abs() >= 3.0
                });
                if !moved {
                    return Task::none();
                }
                self.titlebar_pressed = false;
                self.titlebar_press_pos = None;
                self.last_titlebar_click = None;
                window::latest().then(|id| match id {
                    Some(id) => window::drag(id),
                    None => Task::none(),
                })
            }
            Message::TitlebarRelease => {
                self.titlebar_pressed = false;
                self.titlebar_press_pos = None;
                Task::none()
            }
            Message::ToggleMaximize => {
                self.titlebar_pressed = false;
                self.titlebar_press_pos = None;
                self.last_titlebar_click = None;
                self.toggle_maximize_window()
            }
            Message::ToggleFullscreen => {
                #[cfg(target_os = "macos")]
                {
                    crate::macos_window::toggle_fullscreen_async();
                    Task::none()
                }
                #[cfg(not(target_os = "macos"))]
                {
                    let next = if self.window_fullscreen { window::Mode::Windowed } else { window::Mode::Fullscreen };
                    self.window_fullscreen = !self.window_fullscreen;
                    window::latest().then(move |id| match id {
                        Some(id) => Task::batch([
                            window::set_mode(id, next),
                            window::is_maximized(id).map(Message::WindowMaximized),
                        ]),
                        None => Task::none(),
                    })
                }
            }
            Message::MinimizeWindow => window::latest().then(|id| match id {
                Some(id) => window::minimize(id, true),
                None => Task::none(),
            }),
            Message::ShowSystemMenu => window::latest().then(|id| match id {
                Some(id) => window::show_system_menu(id),
                None => Task::none(),
            }),
            Message::DragResize(dir) => window::latest().then(move |id| match id {
                Some(id) => window::drag_resize(id, dir),
                None => Task::none(),
            }),
            Message::WindowMaximized(max) => {
                self.window_maximized = max;
                Task::none()
            }
            Message::WindowMode(mode) => {
                self.window_fullscreen = matches!(mode, window::Mode::Fullscreen);
                Task::none()
            }
            Message::KeyPressed(key, modifiers) => self.handle_key(key, modifiers),
            Message::CloseRequested => {
                // Conserva la posición exacta y las escuchas pendientes para el próximo arranque.
                self.finalize_active_listen();
                self.save_queue();
                iced::exit()
            }

            // ---- Acceso
            Message::LoginServer(v) => {
                if let Some(f) = &mut self.login {
                    if f.server != v { f.password.clear(); }
                    f.server = v;
                    f.error = None;
                }
                Task::none()
            }
            Message::LoginUser(v) => {
                if let Some(f) = &mut self.login {
                    f.username = v;
                    f.error = None;
                }
                Task::none()
            }
            Message::LoginPass(v) => {
                if let Some(f) = &mut self.login {
                    f.password = v;
                    f.error = None;
                }
                Task::none()
            }
            Message::Community(action)=>self.update_community(action),
            Message::Directory(action) => self.update_directory(action),
            Message::RetiredServer => Task::none(),
            Message::LoginSubmit if self.directory.online => self.update_directory(DirectoryAction::Start),
            Message::LoginSubmit => self.submit_login(),
            Message::LoginDone(result) => self.finish_login(result),
            Message::PlaybackRestored(generation, rev, result) => {
                if self.jam.room.is_none() && generation == self.generation && rev == self.local_queue_rev &&
                    !self.engine_loaded && self.connect.selected.is_none() &&
                    let Ok(reply) = result {
                    return self.restore_playback(reply);
                }
                Task::none()
            }
            Message::SessionChecked(generation, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                match result {
                    Ok(reply) => {
                        self.offline = None;
                        if self.session.as_ref().is_some_and(|s| s.user.id != reply.user.id)
                            || (!self.settings.server_id.is_empty() && self.settings.server_id != reply.server_id)
                            || self.settings.online != (reply.session.method == "online")
                            || (self.settings.online && self.settings.access != reply.access)
                        {
                            return self.leave_session(Some("La identidad o los permisos han cambiado. Entra de nuevo.".into()));
                        }
                        if let Some(s) = &mut self.session {
                            s.user = reply.user.clone();
                        }
                        self.settings.user = Some(reply.user);
                        store::save_settings(&self.settings);
                        self.fetch_playback()
                    }
                    Err(e) => self.background_failure(&e),
                }
            }
            Message::Logout => {
                let Some(api) = self.api() else { return Task::none() };
                self.stop_engine();
                let generation = self.generation;
                Task::perform(async move { api.logout().await }, move |r| Message::LogoutDone(generation, r))
            }
            Message::LogoutDone(generation, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                match result {
                    Ok(()) => self.leave_session(None),
                    Err(e) if e.is_unauthorized() => self.leave_session(None),
                    // No se puede afirmar que se revocó en el servidor: se le dice al usuario.
                    Err(_) => {
                        self.modal = Some(Modal::LogoutFailed);
                        Task::none()
                    }
                }
            }
            Message::LogoutLocal => self.leave_session(Some(
                "Sesión cerrada en este equipo. Puede seguir activa en el servidor hasta que caduque.".into(),
            )),
            Message::DismissBanner => {
                self.offline = None;
                self.refresh_library()
            }

            // ---- Navegación
            Message::Go(route) => self.go(route),
            Message::GoFromMenu(route) => {
                self.menu = None;
                self.modal = None;
                self.go(route)
            }
            Message::Back => {
                let Some(prev) = self.back.pop() else { return Task::none() };
                let cur = std::mem::replace(&mut self.route, prev);
                self.forward.push(cur);
                self.after_navigation()
            }
            Message::Forward => {
                let Some(next) = self.forward.pop() else { return Task::none() };
                let cur = std::mem::replace(&mut self.route, next);
                self.back.push(cur);
                self.after_navigation()
            }
            Message::Retry => {
                self.offline = None;
                self.pages.remove(&self.route);
                Task::batch([self.load_route(), self.refresh_library()])
            }
            Message::Loaded(generation, route, result) => {
                if generation != self.catalog_generation {
                    return Task::none();
                }
                match result {
                    Ok(data) => {
                        self.offline = None;
                        let poll = match (&route, &data) {
                            (Route::Artist(id), PageData::Artist(a))
                                if a.playlists_status.as_deref() == Some("preparing") =>
                            {
                                self.schedule_artist_playlists_poll(id.clone(), 5)
                            }
                            (Route::Playlist(id), PageData::Playlist(pl))
                                if id.starts_with("ai:") && pl.next_status.as_deref() == Some("queued") =>
                            {
                                self.schedule_ai_playlist_poll(id.clone(), pl.kind.clone(), 1200)
                            }
                            (Route::Home, _) => self.load_daily_recs(),
                            _ => Task::none(),
                        };
                        self.pages.insert(route.clone(), data);
                        poll
                    }
                    Err(e) => {
                        if e.is_unauthorized() {
                            return self.api_failure(&e);
                        }
                        // Con copia, se conserva: el fallo no borra lo que se está viendo.
                        let keep = matches!(
                            self.pages.get(&route),
                            Some(d) if !matches!(d, PageData::Loading | PageData::Error(_))
                        );
                        if keep {
                            return self.api_failure(&e);
                        }
                        // En `/catalog/albums` de servidores sin índice, un 404 equivale a una lista vacía.
                        let empty_ok = e.is_not_found() && matches!(route, Route::Albums | Route::Artists | Route::Tracks);
                        let data = match (&route, empty_ok) {
                            (Route::Albums, true) => PageData::Albums(Vec::new(), Some(0)),
                            (Route::Artists, true) => PageData::Artists(Vec::new(), Some(0)),
                            (Route::Tracks, true) => PageData::Tracks(Vec::new(), Some(0)),
                            _ => PageData::Error(e.user_message()),
                        };
                        self.pages.insert(route, data);
                        Task::none()
                    }
                }
            }
            Message::MoreLoaded(generation, route, result) => {
                if generation != self.catalog_generation {
                    return Task::none();
                }
                self.paging.remove(&route);
                let Ok(more) = result else { return Task::none() };
                match (self.pages.get_mut(&route), more) {
                    (Some(PageData::Albums(have, t)), PageData::Albums(new, nt)) if !new.is_empty() => {
                        have.extend(new);
                        *t = nt;
                    }
                    (Some(PageData::Artists(have, t)), PageData::Artists(new, nt)) if !new.is_empty() => {
                        have.extend(new);
                        *t = nt;
                    }
                    (Some(PageData::Tracks(have, t)), PageData::Tracks(new, nt)) if !new.is_empty() => {
                        have.extend(new);
                        *t = nt;
                    }
                    _ => return Task::none(),
                }
                Task::none()
            }
            Message::PageScrolled(v) => {
                self.scroll_y = v.absolute_offset().y;
                self.viewport_h = v.bounds().height;
                if self.scroll_y + 2.0 * self.viewport_h >= v.content_bounds().height {
                    return self.continue_paging(&self.route.clone());
                }
                Task::none()
            }

            // ---- Búsqueda
            Message::SearchInput(text) => {
                // Escribir en el buscador lleva a los resultados desde cualquier página.
                let nav = if self.route != Route::Search && !text.trim().is_empty() {
                    self.go(Route::Search)
                } else {
                    Task::none()
                };
                let search = self.update_search(text);
                Task::batch([nav, search])
            }
            Message::SearchFire(seq) => {
                if seq != self.search_seq {
                    return Task::none();
                }
                let Some(api) = self.api() else { return Task::none() };
                let (q, generation) = (self.search_text.trim().to_string(), self.generation);
                Task::perform(async move { api.search(&q).await }, move |r| {
                    Message::SearchDone(generation, seq, r)
                })
            }
            Message::SearchDone(generation, seq, result) => {
                if generation != self.generation || seq != self.search_seq {
                    return Task::none();
                }
                self.searching = false;
                match result {
                    Ok(r) => {
                        let q = self.search_text.trim().to_string();
                        if !q.is_empty()
                            && (!r.tracks.is_empty() || !r.albums.is_empty() || !r.artists.is_empty() || !r.playlists.is_empty())
                        {
                            self.settings.recent_searches.retain(|s| !s.eq_ignore_ascii_case(&q));
                            self.settings.recent_searches.insert(0, q);
                            self.settings.recent_searches.truncate(8);
                            store::save_settings(&self.settings);
                        }
                        self.search_results = Some(r);
                        self.search_error = None;
                        self.hover_row = None;
                        Task::none()
                    }
                    Err(e) if e.is_unauthorized() => self.api_failure(&e),
                    Err(e) => {
                        self.search_error = Some(e.user_message());
                        Task::none()
                    }
                }
            }
            Message::ClearSearch => {
                self.search_text.clear();
                self.search_results = None;
                self.search_error = None;
                self.searching = false;
                self.search_seq += 1;
                operation::focus(SEARCH_INPUT)
            }
            Message::PickRecentSearch(q) => {
                self.modal = None;
                let nav = if self.route != Route::Search { self.go(Route::Search) } else { Task::none() };
                let search = self.update_search(q);
                Task::batch([nav, search])
            }
            Message::RemoveRecentSearch(q) => {
                self.settings.recent_searches.retain(|s| s != &q);
                store::save_settings(&self.settings);
                Task::none()
            }
            Message::ClearRecentSearches => {
                self.settings.recent_searches.clear();
                store::save_settings(&self.settings);
                Task::none()
            }
            // El buscador vive en la barra superior: basta con darle el foco.
            Message::FocusSearch => operation::focus(SEARCH_INPUT),
            Message::ToggleTheme => {
                let next = if self.pal.dark { ThemeChoice::Light } else { ThemeChoice::Dark };
                self.update(Message::SetTheme(next))
            }
            Message::ToggleSidebar => {
                self.sidebar_collapsed = !self.sidebar_collapsed;
                self.settings.sidebar_collapsed = self.sidebar_collapsed;
                store::save_settings(&self.settings);
                self.sync_sidebar_anim();
                Task::none()
            }
            Message::SetLibFilter(f) => {
                self.lib_filter = f;
                Task::none()
            }
            Message::SetAlbumsTab(t) => {
                self.albums_tab = t;
                self.scroll_y = 0.0;
                Task::none()
            }
            Message::SetArtistsTab(t) => {
                self.artists_tab = t;
                self.scroll_y = 0.0;
                Task::none()
            }
            Message::SetArtistTab(t) => {
                self.artist_tab = t;
                Task::none()
            }
            Message::ToggleRemaining => {
                self.show_remaining = !self.show_remaining;
                Task::none()
            }
            Message::SetNpTab(tab) => {
                self.np_tab = tab;
                self.np_lyrics = true;
                self.lyric_heights.clear();
                self.lyric_scroll_y = 0.0;
                self.lyrics_user_until = None;
                self.ensure_lyrics()
            }
            Message::SetHomeFilter(f) => {
                self.home_filter = f;
                Task::none()
            }
            Message::SeekBy(delta) => {
                let max = self.shown_duration().max(0.0);
                let target = (self.shown_position() + delta).clamp(0.0, max);
                self.update(Message::SeekTo(target))
            }
            Message::OpenArtistOf(track) => {
                self.menu = None;
                let choices = track.artist_choices();
                let with_ids: Vec<ArtistRef> = choices.iter().filter(|a| a.id.is_some()).cloned().collect();
                if with_ids.len() > 1 {
                    self.modal = Some(Modal::ArtistPicker(with_ids));
                    return Task::none();
                }
                if let Some(id) = with_ids.first().and_then(|a| a.id.clone()) {
                    // Si es un nombre compuesto con un solo id (p. ej. "A & B"), intentamos resolver ambos por búsqueda.
                    let line = track.artist_line();
                    if api::split_artist_names(&line).len() <= 1 {
                        return self.go(Route::Artist(id));
                    }
                }
                let name = track.artist_line();
                if name.is_empty() {
                    return Task::none();
                }
                let Some(api) = self.api() else { return Task::none() };
                let generation = self.generation;
                let n2 = name.clone();
                Task::perform(async move { api.resolve_artists(&name).await }, move |r| {
                    Message::ArtistResolved(generation, n2.clone(), r)
                })
            }
            Message::ArtistResolved(generation, name, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                match result {
                    Ok(refs) if refs.len() == 1 => match refs[0].id.clone() {
                        Some(id) => self.go(Route::Artist(id)),
                        None => self.update(Message::PickRecentSearch(name)),
                    },
                    Ok(refs) if refs.len() > 1 => {
                        self.modal = Some(Modal::ArtistPicker(refs));
                        Task::none()
                    }
                    _ => self.update(Message::PickRecentSearch(name)),
                }
            }
            Message::ArtistPlaylistsPolled(generation, id, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                let Ok(reply) = result else { return Task::none() };
                let still_preparing = reply.status.as_deref() == Some("preparing");
                if let Some(PageData::Artist(a)) = self.pages.get_mut(&Route::Artist(id.clone())) {
                    a.playlists = reply.playlists;
                    a.playlists_status = reply.status;
                }
                if still_preparing && self.route == Route::Artist(id.clone()) {
                    let wait = reply.retry_after.unwrap_or(6).clamp(3, 30);
                    return self.schedule_artist_playlists_poll(id, wait);
                }
                Task::none()
            }
            Message::OpenTrackMenuFor(track) => {
                self.menu = Some(MenuState { pos: cursor(), track, list: ListRef::Queue, index: self.queue.index.unwrap_or(0), add_to_playlist: false });
                Task::none()
            }
            Message::TogglePlaylistEdit => {
                self.playlist_edit = !self.playlist_edit;
                Task::none()
            }
            Message::SaveQueueAsPlaylist => {
                let (items, _) = self.shown_queue();
                if items.is_empty() {
                    return Task::none();
                }
                self.modal = Some(Modal::NewPlaylist { name: String::new(), tracks: items.to_vec() });
                operation::focus(MODAL_INPUT)
            }
            Message::RetryPlayback => {
                self.playback_error = None;
                self.play_current(self.position, false)
            }
            Message::DismissPlaybackError => {
                self.playback_error = None;
                Task::none()
            }
            Message::AdminScan => {
                if self.scan_busy {
                    return Task::none();
                }
                let Some(api) = self.api() else { return Task::none() };
                self.scan_busy = true;
                self.scan_status = Some("Iniciando escaneo de biblioteca…".into());
                let generation = self.generation;
                Task::perform(async move { api.admin_start_scan().await }, move |r| {
                    Message::AdminScanDone(generation, r)
                })
            }
            Message::AdminScanDone(generation, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                self.scan_busy = false;
                match result {
                    Ok(s) => {
                        let msg = s
                            .message
                            .or(s.status)
                            .or(s.state)
                            .unwrap_or_else(|| "Escaneo iniciado en el servidor".into());
                        self.scan_status = Some(msg.clone());
                        self.toast(msg)
                    }
                    Err(e) => {
                        let msg = e.user_message();
                        self.scan_status = Some(msg.clone());
                        self.toast(msg)
                    }
                }
            }

            // ---- Personalización con IA, historial en servidor y «Para ti»
            Message::PersonalizationLoaded(generation, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                if let Ok(p) = result {
                    self.personalization = Some(p);
                }
                Task::none()
            }
            Message::DailyRecsLoaded(generation, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                if let Ok(d) = result {
                    self.daily_recs = Some(d);
                }
                Task::none()
            }
            Message::RefreshDailyRecs => {
                if self.daily_refreshing {
                    return Task::none();
                }
                let (Some(api), Some(uid)) = (self.api(), self.user_id()) else { return Task::none() };
                self.daily_refreshing = true;
                let generation = self.generation;
                Task::perform(async move { api.refresh_personal_daily(&uid).await }, move |r| {
                    Message::DailyRecsRefreshed(generation, r)
                })
            }
            Message::DailyRecsRefreshed(generation, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                self.daily_refreshing = false;
                match result {
                    Ok(()) => Task::batch([
                        self.toast("Actualizando tus listas «Para ti»…"),
                        self.load_daily_recs(),
                    ]),
                    Err(e) => self.api_failure(&e),
                }
            }
            Message::RequestTogglePersonalization(enable) => {
                if !enable {
                    self.modal = Some(Modal::ConfirmDisablePersonalization);
                    return Task::none();
                }
                let (Some(api), Some(uid)) = (self.api(), self.user_id()) else { return Task::none() };
                let generation = self.generation;
                Task::perform(async move { api.set_personalization(&uid, true).await }, move |r| {
                    Message::PersonalizationUpdated(generation, r)
                })
            }
            Message::ConfirmDisablePersonalization => {
                self.modal = None;
                let (Some(api), Some(uid)) = (self.api(), self.user_id()) else { return Task::none() };
                let generation = self.generation;
                Task::perform(async move { api.set_personalization(&uid, false).await }, move |r| {
                    Message::PersonalizationUpdated(generation, r)
                })
            }
            Message::PersonalizationUpdated(generation, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                match result {
                    Ok(st) => {
                        let enabled = st.enabled;
                        self.personalization = Some(st);
                        if !enabled {
                            self.clear_local_ai_state();
                        }
                        Task::batch([
                            self.toast(if enabled {
                                "Personalización con IA activada"
                            } else {
                                "Personalización desactivada e historial borrado"
                            }),
                            self.refresh_library(),
                            self.load_daily_recs(),
                        ])
                    }
                    Err(e) => self.api_failure(&e),
                }
            }
            Message::ClearHistoryOpen => {
                self.modal = Some(Modal::ConfirmClearHistory);
                Task::none()
            }
            Message::ConfirmClearHistory => {
                self.modal = None;
                let Some(api) = self.api() else { return Task::none() };
                let generation = self.generation;
                Task::perform(async move { api.clear_listens().await }, move |r| {
                    Message::HistoryCleared(generation, r)
                })
            }
            Message::HistoryCleared(generation, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                match result {
                    Ok(()) => {
                        self.clear_local_ai_state();
                        Task::batch([
                            self.toast("Historial y selecciones de IA borrados"),
                            self.refresh_library(),
                            self.load_daily_recs(),
                        ])
                    }
                    Err(e) => self.api_failure(&e),
                }
            }
            Message::ListensUploaded(generation, ids, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                self.uploading_listens = false;
                match result {
                    Ok(()) => {
                        self.pending_listens.retain(|e| !ids.contains(&e.event_id));
                        self.save_pending_listens();
                    }
                    Err(e) if e.is_unauthorized() => return self.api_failure(&e),
                    Err(e)
                        if matches!(
                            e.code.as_str(),
                            "HISTORY_RESET" | "PERSONALIZATION_DISABLED" | "ACCOUNT_CHANGED" | "LISTEN_CONFLICT"
                        ) =>
                    {
                        self.pending_listens.retain(|ev| !ids.contains(&ev.event_id));
                        self.save_pending_listens();
                    }
                    Err(_) => {}
                }
                Task::none()
            }

            // ---- Radios con IA y DJ Lua
            Message::StartRadio(track) => {
                self.menu = None;
                self.start_radio_for(track)
            }
            Message::StartRadioAt(list, i) => {
                self.menu = None;
                match self.list_track(list, i) {
                    Some(t) => self.start_radio_for(t),
                    None => Task::none(),
                }
            }
            Message::RadioStarted(generation, seq, seed, remote, result) => {
                if generation != self.generation || seq != self.ai_seq {
                    return Task::none();
                }
                match result {
                    Ok(col) => self.handle_radio_update(seq, seed, remote, 0, col),
                    Err(e) => self.api_failure(&e),
                }
            }
            Message::RadioPolled(generation, seq, id, seed, remote, attempt, result) => {
                if generation != self.generation || seq != self.ai_seq {
                    return Task::none();
                }
                match result {
                    Ok(col) => self.handle_radio_update(seq, seed, remote, attempt, col),
                    Err(e) if e.is_unauthorized() => self.api_failure(&e),
                    Err(e) if e.status.is_none() && attempt < 40 => {
                        self.schedule_radio_poll(seq, id, seed, remote, attempt + 1)
                    }
                    Err(e) => self.api_failure(&e),
                }
            }
            Message::AiNextStarted(generation, id, kind, target_batch, result) => {
                if generation != self.generation
                    || self.ai_session.as_ref().is_none_or(|s| s.id != id)
                {
                    return Task::none();
                }
                match result {
                    Ok(()) => self.schedule_ai_next_poll(id, kind, target_batch, 0),
                    Err(e) => {
                        if let Some(s) = &mut self.ai_session {
                            s.fetching = false;
                            if e.code == "RADIO_BATCH_CONFLICT" || e.status == Some(429) {
                                s.done = true;
                            }
                        }
                        if e.is_unauthorized() { self.api_failure(&e) } else { Task::none() }
                    }
                }
            }
            Message::AiNextPolled(generation, id, kind, target_batch, attempt, result) => {
                if generation != self.generation
                    || self.ai_session.as_ref().is_none_or(|s| s.id != id)
                {
                    return Task::none();
                }
                match result {
                    Ok(col) => {
                        if col.batch >= target_batch && !col.tracks.is_empty() {
                            return self.apply_ai_next_batch(col);
                        }
                        let terminal = matches!(col.next_status.as_deref(), Some("limited" | "failed"))
                            || matches!(col.status.as_str(), "limited" | "failed");
                        if terminal || attempt >= 60 {
                            if let Some(s) = &mut self.ai_session {
                                s.fetching = false;
                                if terminal {
                                    s.done = true;
                                }
                            }
                            return Task::none();
                        }
                        self.schedule_ai_next_poll(id, kind, target_batch, attempt + 1)
                    }
                    Err(e) if e.is_unauthorized() => self.api_failure(&e),
                    Err(_) => {
                        if let Some(s) = &mut self.ai_session {
                            s.fetching = false;
                        }
                        Task::none()
                    }
                }
            }
            Message::AiPlaylistPolled(generation, id, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                let Ok(col) = result else { return Task::none() };
                let still_queued = col.next_status.as_deref() == Some("queued");
                let kind = Some(col.kind.clone());
                let pl = col.to_playlist();
                if self.last_dj.as_ref().is_some_and(|d| d.id == id) {
                    self.last_dj = Some(col);
                }
                self.pages.insert(Route::Playlist(id.clone()), PageData::Playlist(pl));
                if still_queued && self.route == Route::Playlist(id.clone()) {
                    return self.schedule_ai_playlist_poll(id, kind, 1400);
                }
                Task::none()
            }
            Message::OpenDjLua(seed) => {
                self.menu = None;
                self.modal = Some(Modal::DjLua {
                    prompt: String::new(),
                    seed,
                    busy: false,
                    status: None,
                    error: None,
                });
                operation::focus(MODAL_INPUT)
            }
            Message::OpenDjLuaAt(list, i) => {
                self.menu = None;
                let seed = self.list_track(list, i);
                self.update(Message::OpenDjLua(seed))
            }
            Message::DjPromptInput(v) => {
                if let Some(Modal::DjLua { prompt, error, .. }) = &mut self.modal {
                    *prompt = v;
                    *error = None;
                }
                Task::none()
            }
            Message::DjPickSuggestion(v) => {
                if let Some(Modal::DjLua { prompt, error, .. }) = &mut self.modal {
                    *prompt = v;
                    *error = None;
                }
                Task::none()
            }
            Message::DjClearSeed => {
                if let Some(Modal::DjLua { seed, .. }) = &mut self.modal {
                    *seed = None;
                }
                Task::none()
            }
            Message::DjSubmit => self.submit_dj_lua(),
            Message::DjStarted(generation, seq, remote, result) => {
                if generation != self.generation || seq != self.ai_seq {
                    return Task::none();
                }
                match result {
                    Ok(col) => self.handle_dj_update(seq, remote, 0, col),
                    Err(e) => {
                        if let Some(Modal::DjLua { busy, status, error, .. }) = &mut self.modal {
                            *busy = false;
                            *status = None;
                            *error = Some(e.user_message());
                        }
                        if e.is_unauthorized() { self.api_failure(&e) } else { self.toast(e.user_message()) }
                    }
                }
            }
            Message::DjPolled(generation, seq, id, remote, attempt, result) => {
                if generation != self.generation || seq != self.ai_seq {
                    return Task::none();
                }
                match result {
                    Ok(col) => self.handle_dj_update(seq, remote, attempt, col),
                    Err(e) if e.is_unauthorized() => self.api_failure(&e),
                    Err(e) if e.status.is_none() && attempt < 120 => {
                        self.schedule_dj_poll(seq, id, remote, attempt + 1)
                    }
                    Err(e) => {
                        if let Some(Modal::DjLua { busy, status, error, .. }) = &mut self.modal {
                            *busy = false;
                            *status = None;
                            *error = Some(e.user_message());
                        }
                        self.toast(e.user_message())
                    }
                }
            }
            Message::OpenDjEditQueue => {
                if self.connect.selected.is_some() {
                    return self.toast("Editar con Lua solo está disponible en la cola local");
                }
                if self.queue.items.is_empty() {
                    return Task::none();
                }
                self.modal = Some(Modal::DjEdit {
                    target: DjEditTarget::LocalQueue,
                    prompt: String::new(),
                    busy: false,
                    status: None,
                    error: None,
                });
                operation::focus(MODAL_INPUT)
            }
            Message::OpenDjEditPlaylist { id, name, rev, tracks } => {
                if tracks.is_empty() {
                    return Task::none();
                }
                self.modal = Some(Modal::DjEdit {
                    target: DjEditTarget::UserPlaylist { id, name, rev, original: tracks },
                    prompt: String::new(),
                    busy: false,
                    status: None,
                    error: None,
                });
                operation::focus(MODAL_INPUT)
            }
            Message::DjEditInput(v) => {
                if let Some(Modal::DjEdit { prompt, error, .. }) = &mut self.modal {
                    *prompt = v;
                    *error = None;
                }
                Task::none()
            }
            Message::DjEditSubmit => self.submit_dj_edit(),
            Message::DjEditStarted(generation, seq, result) => {
                if generation != self.generation || seq != self.ai_seq {
                    return Task::none();
                }
                match result {
                    Ok(col) => self.handle_dj_edit_update(seq, 0, col),
                    Err(e) => {
                        if let Some(Modal::DjEdit { busy, status, error, .. }) = &mut self.modal {
                            *busy = false;
                            *status = None;
                            *error = Some(e.user_message());
                        }
                        if e.is_unauthorized() { self.api_failure(&e) } else { Task::none() }
                    }
                }
            }
            Message::DjEditPolled(generation, seq, _id, attempt, result) => {
                if generation != self.generation || seq != self.ai_seq {
                    return Task::none();
                }
                match result {
                    Ok(col) => self.handle_dj_edit_update(seq, attempt, col),
                    Err(e) if e.is_unauthorized() => self.api_failure(&e),
                    Err(e) => {
                        if let Some(Modal::DjEdit { busy, status, error, .. }) = &mut self.modal {
                            *busy = false;
                            *status = None;
                            *error = Some(e.user_message());
                        }
                        Task::none()
                    }
                }
            }
            Message::DjEditApplied(generation, id, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                self.modal = None;
                match result {
                    Ok(()) => Task::batch([
                        self.toast("Playlist actualizada con DJ Lua"),
                        self.refresh_library(),
                        self.reload_user_playlist(id),
                    ]),
                    Err(e) => self.api_failure(&e),
                }
            }

            // ---- Importación de playlist pública de Spotify
            Message::OpenSpotifyImport => {
                self.modal = Some(Modal::SpotifyImport {
                    url: String::new(),
                    busy: false,
                    job: None,
                    error: None,
                });
                operation::focus(MODAL_INPUT)
            }
            Message::SpotifyUrlInput(v) => {
                if let Some(Modal::SpotifyImport { url, error, job, .. }) = &mut self.modal {
                    *url = v;
                    *error = None;
                    *job = None;
                }
                Task::none()
            }
            Message::SpotifyImportSubmit => self.submit_spotify_import(),
            Message::SpotifyImportStarted(generation, seq, result) => {
                if generation != self.generation || seq != self.ai_seq {
                    return Task::none();
                }
                match result {
                    Ok(job) => self.handle_spotify_import_update(seq, 0, job),
                    Err(e) => {
                        if let Some(Modal::SpotifyImport { busy, error, .. }) = &mut self.modal {
                            *busy = false;
                            *error = Some(e.user_message());
                        }
                        if e.is_unauthorized() { self.api_failure(&e) } else { Task::none() }
                    }
                }
            }
            Message::SpotifyImportPolled(generation, seq, id, attempt, result) => {
                if generation != self.generation || seq != self.ai_seq {
                    return Task::none();
                }
                match result {
                    Ok(job) => self.handle_spotify_import_update(seq, attempt, job),
                    Err(e) if e.is_unauthorized() => self.api_failure(&e),
                    Err(e) if e.status.is_none() && attempt < 80 => {
                        self.schedule_spotify_import_poll(seq, id, attempt + 1)
                    }
                    Err(e) => {
                        if let Some(Modal::SpotifyImport { busy, error, .. }) = &mut self.modal {
                            *busy = false;
                            *error = Some(e.user_message());
                        }
                        Task::none()
                    }
                }
            }
            Message::SpotifyImportConfirm => {
                let (Some(api), Some(uid)) = (self.api(), self.user_id()) else { return Task::none() };
                let Some(Modal::SpotifyImport { job: Some(job), busy, .. }) = &mut self.modal else {
                    return Task::none();
                };
                if *busy || job.tracks.is_empty() {
                    return Task::none();
                }
                *busy = true;
                let name = job
                    .name
                    .clone()
                    .filter(|n| !n.trim().is_empty())
                    .unwrap_or_else(|| "Playlist importada".into());
                let tracks = job.tracks.clone();
                let req_id = job.id.clone();
                let generation = self.generation;
                Task::perform(
                    async move { api.create_playlist_from_import(&name, &tracks, &uid, &req_id).await },
                    move |r| Message::SpotifyImportSaved(generation, r),
                )
            }
            Message::SpotifyImportSaved(generation, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                self.modal = None;
                match result {
                    Ok(reply) => {
                        let id = reply.playlist.id.clone();
                        let t = self.toast(format!("Playlist «{}» importada", reply.playlist.name));
                        Task::batch([t, self.refresh_library(), self.go(Route::UserPlaylist(id))])
                    }
                    Err(e) => self.api_failure(&e),
                }
            }

            // ---- Vinculación Android TV, mando remoto y temporizador de sueño
            Message::OpenLinkTv => {
                self.modal = Some(Modal::LinkTv {
                    code: String::new(),
                    busy: false,
                    inspected: None,
                    error: None,
                });
                operation::focus(MODAL_INPUT)
            }
            Message::LinkTvCodeInput(v) => {
                if let Some(Modal::LinkTv { code, inspected, error, .. }) = &mut self.modal {
                    *code = v.to_uppercase();
                    *inspected = None;
                    *error = None;
                }
                Task::none()
            }
            Message::LinkTvInspect => {
                let Some(api) = self.api() else { return Task::none() };
                let Some(Modal::LinkTv { code, busy, error, .. }) = &mut self.modal else {
                    return Task::none();
                };
                if *busy {
                    return Task::none();
                }
                let clean: String = code.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
                if clean.len() < 8 {
                    *error = Some("Escribe el código de 12 caracteres que muestra la TV".into());
                    return Task::none();
                }
                *busy = true;
                *error = None;
                let generation = self.generation;
                Task::perform(async move { api.pairing_inspect(&clean).await }, move |r| {
                    Message::LinkTvInspected(generation, r)
                })
            }
            Message::LinkTvInspected(generation, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                if let Some(Modal::LinkTv { busy, inspected, error, .. }) = &mut self.modal {
                    *busy = false;
                    match result {
                        Ok(info) => *inspected = Some(info),
                        Err(e) => *error = Some(e.user_message()),
                    }
                }
                Task::none()
            }
            Message::LinkTvApprove => {
                let Some(api) = self.api() else { return Task::none() };
                let Some(Modal::LinkTv { code, busy, inspected, error }) = &mut self.modal else {
                    return Task::none();
                };
                if *busy || inspected.is_none() {
                    return Task::none();
                }
                let clean: String = code.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
                *busy = true;
                *error = None;
                let generation = self.generation;
                Task::perform(async move { api.pairing_approve(&clean).await }, move |r| {
                    Message::LinkTvApproved(generation, r)
                })
            }
            Message::LinkTvApproved(generation, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                match result {
                    Ok(()) => {
                        self.modal = None;
                        self.toast("Android TV vinculada a tu cuenta")
                    }
                    Err(e) => {
                        if let Some(Modal::LinkTv { busy, error, .. }) = &mut self.modal {
                            *busy = false;
                            *error = Some(e.user_message());
                        }
                        if e.is_unauthorized() { self.api_failure(&e) } else { Task::none() }
                    }
                }
            }
            Message::SetRemoteInputAllowed(on) => {
                self.settings.remote_input_allowed = on;
                store::save_settings(&self.settings);
                self.toast(if on {
                    "Mando remoto activado para este equipo"
                } else {
                    "Mando remoto desactivado"
                })
            }
            Message::SendRemoteInput(key) => {
                let Some(d) = self.remote_device() else {
                    return self.toast(connect::error_message(Some("DEVICE_OFFLINE")));
                };
                if !d.can("remoteInput") {
                    return self.toast("Ese dispositivo no tiene activado el mando remoto");
                }
                self.send_command("remoteInput", serde_json::json!({ "key": key }), CommandKind::Basic)
            }
            Message::ConnectPublishTick => {
                self.publish_local_state(false);
                Task::none()
            }
            Message::ToggleSleepMenu => {
                self.sleep_open = !self.sleep_open;
                self.devices_open = false;
                Task::none()
            }
            Message::SetSleepTimer(choice) => {
                self.sleep_open = false;
                self.sleep_timer = choice.map(|c| match c {
                    SleepChoice::Mins(m) => SleepTimer::At(Instant::now() + Duration::from_secs(m * 60)),
                    SleepChoice::EndOfTrack => SleepTimer::EndOfTrack,
                });
                match choice {
                    None => self.toast("Temporizador desactivado"),
                    Some(SleepChoice::EndOfTrack) => self.toast("Se pausará al terminar esta canción"),
                    Some(SleepChoice::Mins(m)) => self.toast(format!("Temporizador: pausa en {m} min")),
                }
            }

            // ---- Portadas
            Message::NeedArt(url, size) => {
                let key = (url.clone(), size);
                if self.art.contains_key(&key) {
                    return Task::none();
                }
                self.art.insert(key, ArtState::Loading);
                let u2 = url.clone();
                let generation = self.generation;
                Task::perform(art::load(url, size, self.api(), self.settings.profile_key.clone()),
                    move |r| Message::ArtLoaded(generation, u2.clone(), size, r))
            }
            Message::ArtLoaded(generation, url, size, result) => {
                if generation != self.generation { return Task::none(); }
                let state = match result {
                    Ok(a) => ArtState::Ready(a),
                    Err(e) => {
                        log::debug!("portada no disponible: {e}");
                        ArtState::Failed
                    }
                };
                self.art.insert((url, size), state);
                self.sync_bg_tone();
                if self.art.len() > 900 {
                    // Las portadas fuera de vista se vuelven a pedir (ya están en disco) al reaparecer.
                    let keep = self.queue.current().and_then(|t| t.cover().map(str::to_string));
                    self.art.retain(|(u, s), _| Some(u) == keep.as_ref() || *s == ArtSize::Big);
                }
                Task::none()
            }

            // ---- Biblioteca
            Message::LibraryLoaded(generation, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                match result {
                    Ok(Some(lib)) => {
                        self.offline = None;
                        // Nunca aplicar una revisión más vieja que la ya recibida.
                        if lib.rev >= self.library.rev {
                            self.library = lib;
                            self.save_library();
                        }
                        self.refresh_copies(false)
                    }
                    Ok(None) => {
                        self.offline = None;
                        self.refresh_copies(false)
                    }
                    Err(e) => self.background_failure(&e),
                }
            }
            Message::Wrote(generation, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                let reload = self.refresh_library();
                match result {
                    Ok(()) => reload,
                    Err(e) => Task::batch([self.api_failure(&e), reload]),
                }
            }
            Message::ToggleFavoriteAt(list, i) => match self.list_track(list, i) {
                Some(t) => self.toggle_favorite(t),
                None => Task::none(),
            },
            Message::ToggleFavorite(t) => self.toggle_favorite(t),
            Message::ToggleFollow(artist) => {
                let on = !self.library.is_following(&artist.id);
                if on {
                    self.library.following.insert(
                        0,
                        FollowedArtist {
                            id: artist.id.clone(),
                            name: artist.name.clone(),
                            image_url: artist.image_url.clone(),
                        },
                    );
                } else {
                    self.library.following.retain(|a| a.id != artist.id);
                }
                self.write(move |api| async move { api.set_following(&artist, on).await })
            }
            Message::ToggleSaveAlbum(id) => {
                let on = !self.library.album_saved(&id);
                if !on {
                    self.library.saved_albums.retain(|a| a.id != id);
                } else if let Some(PageData::Album(a)) = self.pages.get(&Route::Album(id.clone())) {
                    self.library.saved_albums.insert(
                        0,
                        SavedAlbum {
                            id: a.id.clone(),
                            title: a.title.clone(),
                            artist: a.artist.clone(),
                            artist_id: a.artist_id.clone(),
                            cover_url: a.cover_url.clone(),
                            year: a.year,
                            track_count: Some(a.tracks.len() as i64),
                        },
                    );
                }
                self.write(move |api| async move { api.set_album_saved(&id, on).await })
            }
            Message::ToggleSavePlaylist(id) => {
                let on = !self.library.playlist_saved(&id);
                if !on {
                    self.library.saved_playlists.retain(|p| p.id != id);
                } else if let Some(PageData::Playlist(p)) = self.pages.get(&Route::Playlist(id.clone())) {
                    self.library.saved_playlists.insert(
                        0,
                        SavedPlaylist {
                            id: p.id.clone(),
                            title: p.title.clone(),
                            track_count: Some(p.tracks.len() as i64),
                            cover_url: p.cover_url.clone(),
                            available: Some(true),
                        },
                    );
                }
                self.write(move |api| async move { api.set_playlist_saved(&id, on).await })
            }
            Message::RemoveFromPlaylist(pid, tid) => {
                self.menu = None;
                let Some(api) = self.api() else { return Task::none() };
                let (generation, p2) = (self.generation, pid.clone());
                Task::perform(async move { api.remove_from_playlist(&pid, &tid).await }, move |r| {
                    Message::PlaylistChanged(generation, p2.clone(), r)
                })
            }
            Message::MoveInPlaylist(pid, i, up) => {
                self.menu = None;
                let route = Route::UserPlaylist(pid.clone());
                let Some(PageData::UserPlaylist(p, _)) = self.pages.get_mut(&route) else { return Task::none() };
                let target = if up { i.checked_sub(1) } else { Some(i + 1) };
                let Some(j) = target.filter(|j| *j < p.tracks.len()) else { return Task::none() };
                p.tracks.swap(i, j);
                let ids: Vec<String> = p.tracks.iter().map(|s| s.track.id.clone()).collect();
                let rev = self.library.rev;
                let Some(api) = self.api() else { return Task::none() };
                let (generation, p2) = (self.generation, pid.clone());
                Task::perform(async move { api.reorder_playlist(&pid, &ids, rev).await }, move |r| {
                    Message::PlaylistChanged(generation, p2.clone(), r)
                })
            }
            Message::PlaylistChanged(generation, pid, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                // Tanto si funcionó como si hubo un conflicto (409), la verdad está en el servidor.
                let reload = Task::batch([self.reload_user_playlist(pid), self.refresh_library()]);
                match result {
                    Ok(()) => reload,
                    Err(e) if e.status == Some(409) => {
                        let toast = self.toast("La playlist cambió en otro dispositivo; se ha recargado");
                        Task::batch([toast, reload])
                    }
                    Err(e) => Task::batch([self.api_failure(&e), reload]),
                }
            }
            Message::AddToPlaylist(pid, tracks) => {
                self.menu = None;
                let Some(api) = self.api() else { return Task::none() };
                let (generation, p2) = (self.generation, pid.clone());
                let pname = self
                    .library
                    .playlists
                    .iter()
                    .find(|p| p.id == pid)
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| "la playlist".into());
                Task::perform(async move { api.add_to_playlist(&pid, &tracks).await }, move |r| {
                    Message::PlaylistAdded(generation, p2.clone(), pname.clone(), r)
                })
            }
            Message::PlaylistAdded(generation, pid, pname, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                let reload = Task::batch([self.reload_user_playlist(pid), self.refresh_library()]);
                match result {
                    Ok(reply) if reply.added == Some(0) => {
                        Task::batch([self.toast(format!("Ya estaba en «{pname}»")), reload])
                    }
                    Ok(_) => Task::batch([self.toast(format!("Añadida a «{pname}»")), reload]),
                    Err(e) => Task::batch([self.api_failure(&e), reload]),
                }
            }
            Message::NewPlaylistOpen(tracks) => {
                self.menu = None;
                self.modal = Some(Modal::NewPlaylist { name: String::new(), tracks });
                operation::focus(MODAL_INPUT)
            }
            Message::ModalInput(v) => {
                match &mut self.modal {
                    Some(Modal::NewPlaylist { name, .. }) | Some(Modal::Rename { name, .. }) => *name = v,
                    _ => {}
                }
                Task::none()
            }
            Message::ModalClose => {
                self.modal = None;
                Task::none()
            }
            Message::ModalSubmit => self.submit_modal(),
            Message::CreatedPlaylist(generation, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                match result {
                    Ok(reply) => {
                        let route = Route::UserPlaylist(reply.playlist.id.clone());
                        self.pages.insert(route.clone(), PageData::UserPlaylist(reply.playlist, reply.rev));
                        Task::batch([self.refresh_library(), self.go(route)])
                    }
                    // Una creación no es idempotente: se relee antes de que el usuario pueda repetirla.
                    Err(e) => Task::batch([self.api_failure(&e), self.refresh_library()]),
                }
            }
            Message::RenameOpen(id, name) => {
                self.modal = Some(Modal::Rename { id, name });
                operation::focus(MODAL_INPUT)
            }
            Message::DeleteOpen(id, name) => {
                self.modal = Some(Modal::ConfirmDelete { id, name });
                Task::none()
            }
            Message::Deleted(generation, id, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                match result {
                    Ok(()) => {
                        let route = Route::UserPlaylist(id);
                        self.pages.remove(&route);
                        self.back.retain(|r| *r != route);
                        self.forward.retain(|r| *r != route);
                        let nav = if self.route == route {
                            self.route = Route::Playlists;
                            self.after_navigation()
                        } else {
                            Task::none()
                        };
                        Task::batch([nav, self.refresh_library()])
                    }
                    Err(e) => self.api_failure(&e),
                }
            }

            // ---- Reproducción
            Message::PlayAt(list, i) => {
                self.menu = None;
                if list == ListRef::Queue {
                    return self.update(Message::QueueJump(i));
                }
                // En la búsqueda, la cola empieza por la canción elegida.
                let tracks = self.list_tracks(list);
                if list == ListRef::Search {
                    return match tracks.get(i).cloned() {
                        Some(t) => self.set_queue_and_play(vec![t], 0),
                        None => Task::none(),
                    };
                }
                self.set_queue_and_play(tracks, i)
            }
            Message::PlayAll { shuffle } => {
                let tracks = self.page_tracks();
                if tracks.is_empty() {
                    return Task::none();
                }
                let start = if shuffle {
                    use rand::Rng;
                    rand::rng().random_range(0..tracks.len())
                } else {
                    0
                };
                if self.jam.room.is_some(){return self.jam_select(tracks,start,shuffle)}
                if self.connect.selected.is_some() {
                    return self.remote_play_queue(tracks, start, shuffle);
                }
                if shuffle {
                    self.queue.shuffle = true;
                }
                self.set_queue_and_play(tracks, start)
            }
            Message::PlayAlbum(id) => {
                self.fetch_and_play(move |api| async move { api.album(&id).await.map(|a| a.tracks) })
            }
            Message::PlayPlaylist(id) => {
                self.fetch_and_play(move |api| async move { api.playlist(&id).await.map(|p| p.tracks) })
            }
            Message::PlayUserPlaylist(id) => {
                self.fetch_and_play(move |api| async move {
                    api.user_playlist(&id)
                        .await
                        .map(|r| r.playlist.tracks.into_iter().map(|s| s.track).collect())
                })
            }
            Message::PlayArtist(id) => {
                self.fetch_and_play(move |api| async move { api.artist(&id).await.map(|a| a.tracks) })
            }
            Message::PlayFetched(generation, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                match result {
                    Ok(tracks) => self.set_queue_and_play(tracks, 0),
                    Err(e) => self.api_failure(&e),
                }
            }
            Message::TogglePlay => self.toggle_play(),
            Message::Next => {
                self.auto_skips = 0;
                self.advance(true)
            }
            Message::Previous => {
                self.auto_skips = 0;
                self.previous()
            }
            Message::ToggleShuffle => {
                self.queue.toggle_shuffle();
                self.bump_local_rev();
                self.publish_local_state(false);
                self.preloaded = None;
                self.engine.preload(None);
                self.sync_preload();
                self.save_queue();
                Task::none()
            }
            Message::CycleRepeat => {
                self.queue.repeat = self.queue.repeat.cycle();
                self.bump_local_rev();
                self.publish_local_state(false);
                self.sync_preload();
                self.save_queue();
                Task::none()
            }
            Message::ScrubMove(v) => {
                self.scrub = Some(v);
                Task::none()
            }
            Message::ScrubEnd => match self.scrub.take() {
                Some(v) => self.seek(v as f64),
                None => Task::none(),
            },
            Message::SeekTo(t) => self.seek(t),
            Message::Volume(v) => {
                self.volume = v.clamp(0.0, 1.0);
                self.muted = false;
                self.apply_volume();
                self.publish_local_state(false);
                self.settings.volume = self.volume;
                store::save_settings(&self.settings);
                Task::none()
            }
            Message::ToggleMute => {
                self.muted = !self.muted;
                self.apply_volume();
                self.publish_local_state(false);
                Task::none()
            }
            Message::Tick => {
                let now = Instant::now();
                let dt = now.saturating_duration_since(self.anim_now).as_secs_f32();
                self.anim_now = now;
                self.eq_phase = self.eq_phase.wrapping_add(1);
                if let (Some((token, pos)), Some(cur)) = (self.engine.clock(), &self.current_token) {
                    if token == *cur {
                        self.position = pos;
                    }
                }
                let mut tasks = vec![self.lyrics_autoscroll(dt)];
                if let Some(sleep_task) = self.check_sleep_timer() {
                    tasks.push(sleep_task);
                }
                if self.last_save.elapsed() > Duration::from_secs(15) {
                    self.save_queue();
                    self.push_media_state();
                    tasks.push(self.maybe_upload_active_listen());
                }
                Task::batch(tasks)
            }
            Message::Audio(ev) => self.handle_audio(ev),
            Message::Media(ev) => match ev {
                MediaEvent::Play => self.media_set_playing(true),
                MediaEvent::Pause | MediaEvent::Stop => self.media_set_playing(false),
                MediaEvent::Toggle => self.update(Message::TogglePlay),
                MediaEvent::Next => self.update(Message::Next),
                MediaEvent::Previous => self.update(Message::Previous),
                MediaEvent::SeekTo(t) => self.update(Message::SeekTo(t)),
            },
            Message::PlayNextAt(list, i) => {
                self.menu = None;
                if let Some(t) = self.list_track(list, i) {
                    self.queue.play_next(t);
                    self.bump_local_rev();
                    self.publish_local_state(false);
                    self.sync_preload();
                    self.save_queue();
                    return self.toast("Sonará a continuación");
                }
                Task::none()
            }
            Message::EnqueueAt(list, i) => {
                self.menu = None;
                if let Some(t) = self.list_track(list, i) {
                    self.queue.append(vec![t]);
                    self.bump_local_rev();
                    self.publish_local_state(false);
                    self.sync_preload();
                    self.save_queue();
                    return self.toast("Añadida a la cola");
                }
                Task::none()
            }
            Message::QueueJump(i) => {
                self.auto_skips = 0;
                self.continuation_for = None;
                self.queue.jump(i);
                self.bump_local_rev();
                self.play_current(0.0, false)
            }
            Message::QueueRemove(i) => {
                self.hover_row = None;
                let was_current = self.queue.remove(i);
                self.bump_local_rev();
                let task = if was_current {
                    if self.queue.current().is_some() {
                        self.play_current(0.0, self.paused)
                    } else {
                        self.stop_engine();
                        self.position = 0.0;
                        self.duration = 0.0;
                        self.lyrics = LyricsState::Idle;
                        self.lyrics_for = None;
                        Task::none()
                    }
                } else {
                    self.publish_local_state(false);
                    self.sync_preload();
                    Task::none()
                };
                self.save_queue();
                task
            }
            Message::QueueMove(from, to) => {
                self.queue.move_item(from, to);
                self.bump_local_rev();
                self.publish_local_state(false);
                self.sync_preload();
                self.save_queue();
                Task::none()
            }
            Message::QueueClearUpcoming => {
                self.queue.clear_upcoming();
                self.ai_session = None;
                self.bump_local_rev();
                self.publish_local_state(false);
                self.sync_preload();
                self.save_queue();
                Task::none()
            }

            // ---- Letras y paneles
            Message::LyricsLoaded(generation, id, result) => {
                if generation != self.generation || self.lyrics_for.as_deref() != Some(&id) {
                    return Task::none();
                }
                self.lyrics = match result {
                    Ok(None) => LyricsState::Missing,
                    Ok(Some((xml, source))) => match lyrics::parse_ttml(&xml) {
                        Ok(mut l) if !l.lines.is_empty() => {
                            l.source = source;
                            LyricsState::Ready(l)
                        }
                        Ok(_) => LyricsState::Missing,
                        Err(e) => {
                            log::info!("letra no interpretable: {e}");
                            LyricsState::Failed
                        }
                    },
                    Err(e) if e.is_unauthorized() => return self.api_failure(&e),
                    Err(_) => LyricsState::Failed,
                };
                self.lyric_scroll_y = 0.0;
                Task::none()
            }
            Message::RetryLyrics => {
                self.lyrics_for = None;
                self.ensure_lyrics()
            }
            Message::LyricJump(begin) => {
                self.lyrics_user_until = None;
                let target = (begin - self.current_lyric_offset()).max(0.0);
                let seek = self.update(Message::SeekTo(target));
                let play = if self.shown().is_some_and(|s| !s.playing) {
                    self.update(Message::TogglePlay)
                } else {
                    Task::none()
                };
                Task::batch([seek, play])
            }
            Message::LyricOffset(delta) => {
                if let Some(id) = self.shown().map(|s| s.track.id.clone()) {
                    let cur = self.settings.lyric_offsets.get(&id).copied().unwrap_or(0.0);
                    let next = ((cur + delta) * 2.0).round() / 2.0;
                    let next = next.clamp(-15.0, 15.0);
                    if next.abs() < 0.01 {
                        self.settings.lyric_offsets.remove(&id);
                    } else {
                        if self.settings.lyric_offsets.len() >= 300 && !self.settings.lyric_offsets.contains_key(&id) {
                            if let Some(k) = self.settings.lyric_offsets.keys().next().cloned() {
                                self.settings.lyric_offsets.remove(&k);
                            }
                        }
                        self.settings.lyric_offsets.insert(id, next);
                    }
                    store::save_settings(&self.settings);
                }
                Task::none()
            }
            Message::LyricOffsetReset => {
                if let Some(id) = self.shown().map(|s| s.track.id.clone()) {
                    self.settings.lyric_offsets.remove(&id);
                    store::save_settings(&self.settings);
                }
                Task::none()
            }
            Message::LyricMeasured(i, h) => {
                self.lyric_heights.insert(i, h);
                Task::none()
            }
            Message::LyricsViewport(v) => {
                self.lyric_viewport_h = v.bounds().height;
                self.lyric_scroll_y = v.absolute_offset().y;
                Task::none()
            }
            Message::LyricsUserScroll => {
                // Igual que iOS: al desplazar a mano se muestra nítida y pausa el seguimiento 3 s.
                self.lyrics_user_until = Some(Instant::now() + Duration::from_secs(3));
                Task::none()
            }
            Message::TogglePanel(p) => {
                self.panel = if self.panel == Some(p) { None } else { Some(p) };
                if let Some(active) = self.panel {
                    self.last_panel = active;
                }
                let now = Instant::now();
                self.anim_now = now;
                self.anim_panel.go_mut(self.panel.is_some(), now);
                self.settings.lyrics_panel = self.panel == Some(SidePanel::Lyrics);
                self.settings.queue_panel = self.panel == Some(SidePanel::Queue);
                store::save_settings(&self.settings);
                self.lyric_heights.clear();
                self.lyric_scroll_y = 0.0;
                self.lyrics_user_until = None;
                self.ensure_lyrics()
            }
            Message::ToggleNowPlaying => {
                let next = !self.now_playing;
                self.set_now_playing(next);
                self.lyric_heights.clear();
                self.lyric_scroll_y = 0.0;
                self.lyrics_user_until = None;
                self.ensure_lyrics()
            }
            Message::SetNpLyrics(on) => {
                self.np_lyrics = on;
                self.lyric_heights.clear();
                self.lyric_scroll_y = 0.0;
                self.lyrics_user_until = None;
                Task::none()
            }

            // ---- Menús, avisos y ajustes
            Message::HoverRow(row) => {
                self.hover_row = row;
                Task::none()
            }
            Message::OpenMenu(list, index) => {
                let Some(track) = self.list_track(list, index) else { return Task::none() };
                self.menu = Some(MenuState { pos: cursor(), track, list, index, add_to_playlist: false });
                Task::none()
            }
            Message::CloseMenu => {
                self.menu = None;
                Task::none()
            }
            Message::MenuAddToPlaylist => {
                if let Some(m) = &mut self.menu {
                    m.add_to_playlist = true;
                }
                Task::none()
            }
            Message::ToastExpired(seq) => {
                if seq == self.toast_seq {
                    self.toast = None;
                    let now = Instant::now();
                    self.anim_now = now;
                    self.anim_toast.go_mut(false, now);
                }
                Task::none()
            }
            Message::SetQuality(q) => {
                self.settings.quality = q.to_string();
                store::save_settings(&self.settings);
                // Se aplica a la siguiente canción; lo preparado se descarta.
                self.preloaded = None;
                self.engine.preload(None);
                self.sync_preload();
                Task::none()
            }
            Message::SetSpatial(on) => {
                self.settings.spatial = on;
                store::save_settings(&self.settings);
                self.preloaded = None;
                self.engine.preload(None);
                self.sync_preload();
                Task::none()
            }
            Message::SetAutoplay(on) => {
                self.settings.autoplay = on;
                store::save_settings(&self.settings);
                self.continuation_for = None;
                Task::none()
            }
            Message::PasswordOpen => {
                self.modal = Some(Modal::ChangePassword {
                    current: String::new(),
                    new: String::new(),
                    confirm: String::new(),
                    error: None,
                    busy: false,
                });
                operation::focus(MODAL_INPUT)
            }
            Message::PasswordField(field, value) => {
                if let Some(Modal::ChangePassword { current, new, confirm, error, .. }) = &mut self.modal {
                    *error = None;
                    match field {
                        PasswordField::Current => *current = value,
                        PasswordField::New => *new = value,
                        PasswordField::Confirm => *confirm = value,
                    }
                }
                Task::none()
            }
            Message::PasswordDone(generation, result) => {
                if generation != self.generation {
                    return Task::none();
                }
                match result {
                    // El servidor ya ha revocado todas las sesiones de la cuenta.
                    Ok(()) => self.leave_session(Some("Contraseña cambiada. Vuelve a entrar con la nueva.".into())),
                    Err(e) => {
                        if let Some(Modal::ChangePassword { error, busy, .. }) = &mut self.modal {
                            *error = Some(e.user_message());
                            *busy = false;
                        }
                        Task::none()
                    }
                }
            }
            Message::ContinuationLoaded(generation, seed, result) => {
                // Descarta la respuesta si cambió la cuenta, la canción o el ajuste.
                let current = self.queue.current().map(|t| t.id.as_str());
                if generation != self.generation || current != Some(seed.as_str()) || !self.settings.autoplay {
                    return Task::none();
                }
                match result {
                    Ok(tracks) if !tracks.is_empty() && self.queue.repeat == Repeat::Off => {
                        self.queue.append(tracks);
                        self.sync_preload();
                        self.save_queue();
                    }
                    Ok(_) => {}
                    Err(e) => {
                        log::info!("sin continuación: {}", e.user_message());
                        self.continuation_for = None;
                        self.continuation_retry = Some(Instant::now() + Duration::from_secs(60));
                    }
                }
                Task::none()
            }
            Message::Capabilities(generation, result) => {
                if generation == self.generation
                    && let Ok(d) = result
                {
                    if !self.settings.server_id.is_empty() && d.server_id != self.settings.server_id {
                        return self.leave_session(Some("Ha cambiado la identidad del servidor.".into()));
                    }
                    self.can_download = (d.capabilities.downloads || d.capabilities.local_files) && self.settings.access.download != Some(false);
                    if let Some(session) = self.session.as_mut() {
                        session.api.standalone = d.capabilities.server_side_audio;
                    }
                    let upgraded = !self.settings.capabilities.playback_resume && d.capabilities.playback_resume;
                    self.settings.capabilities = d.capabilities;
                    self.settings.server_name = d.server_name.unwrap_or_default();
                    store::save_settings(&self.settings);
                    if upgraded { return Task::batch([self.fetch_playback(), self.load_sources()]) }
                    return self.load_sources();
                }
                Task::none()
            }
            Message::Sources(generation, result) => {
                if generation == self.generation && let Ok(sources) = result {
                    let changed = self.sources.revision.is_some() && self.sources.revision != sources.revision;
                    self.sources = sources;
                    if !self.settings.source.is_empty() && !self.sources.items.contains_key(&self.settings.source) {
                        return self.update(Message::SelectSource(String::new()));
                    }
                    if changed {
                        self.catalog_generation += 1;
                        self.pages.clear();
                        self.paging.clear();
                        self.search_results = None;
                        self.search_seq += 1;
                        self.searching = false;
                        return Task::batch([self.load_route(),self.refresh_copies(false)]);
                    }
                    return self.refresh_copies(false);
                }
                Task::none()
            }
            Message::SelectSource(id) => {
                if id == self.settings.source || (!id.is_empty() && !self.sources.items.contains_key(&id)) {
                    return Task::none();
                }
                let Some(session) = &mut self.session else { return Task::none() };
                session.api.source = id.clone();
                self.settings.source = id;
                store::save_settings(&self.settings);
                self.catalog_generation += 1;
                self.paging.clear();
                self.pages.clear();
                self.search_results = None;
                self.search_seq += 1;
                self.searching = false;
                self.search_text.clear();
                self.back.clear();
                self.forward.clear();
                self.go(Route::Home)
            }
            Message::DownloadTracks(tracks) => {
                self.menu = None;
                self.enqueue_downloads(tracks)
            }
            Message::DownloadAt(list, i) => {
                self.menu = None;
                match self.list_track(list, i) {
                    Some(t) => self.enqueue_downloads(vec![t]),
                    None => Task::none(),
                }
            }
            Message::DownloadPage => {
                let tracks = self.page_tracks();
                self.enqueue_downloads(tracks)
            }
            Message::Copies(action)=>self.copy_action(action),
            Message::DownloadTick => Task::none(),
            Message::ToggleTransfers => {
                if self.downloading {
                    self.pause_transfers(false);
                    return Task::none();
                }
                self.pump_downloads()
            }
            Message::CancelTransfers => {
                self.pause_transfers(true);
                Task::none()
            }
            Message::DownloadDone(generation, cycle, id, result) => {
                if generation != self.generation || cycle != self.download_cycle {
                    return Task::none();
                }
                self.download_task = None;
                self.downloading = false;
                if let Err(e) = &result && (e.status.is_none() || e.status == Some(0) || e.status == Some(429) || e.status.is_some_and(|s| s >= 500)) {
                    self.pause_transfers(false);
                    return self.toast("Descargas en pausa. Comprueba la red y el espacio disponible.");
                }
                if self.download_queue.front().is_some_and(|t| t.id == id) {
                    self.download_queue.pop_front();
                }
                if self.download_queue.len().is_multiple_of(20) || result.is_err() {
                    store::save_transfers(&self.settings.profile_key, &self.download_queue);
                }
                match result {
                    Ok(entry) => {
                        self.offline_index.upsert(entry);
                        if self.session.is_some() {
                            store::save_offline(&self.settings.profile_key, &self.offline_index);
                        }
                        self.pump_downloads()
                    }
                    Err(e) if e.is_unauthorized() => self.api_failure(&e),
                    Err(e) => {
                        let t = self.toast(format!("No se pudo descargar: {}", e.user_message()));
                        Task::batch([t, self.pump_downloads()])
                    }
                }
            }
            Message::RemoveDownload(id) => {
                self.menu = None;
                self.hover_row = None;
                if let (Some(_), Some(entry)) = (&self.session, self.offline_index.remove(&id)) {
                    let _ = std::fs::remove_file(store::offline_path(&self.settings.profile_key, &entry.file));
                    store::save_offline(&self.settings.profile_key, &self.offline_index);
                }
                Task::none()
            }
            Message::RemoveAllDownloadsOpen => {
                self.modal = Some(Modal::RemoveAllDownloads);
                Task::none()
            }
            Message::RemoveAllDownloads => {
                self.offline_index.lists.clear();self.list_revision=self.list_revision.wrapping_add(1);
                self.modal = None;
                self.pause_transfers(true);
                if self.session.is_some() {
                    for e in self.offline_index.items.drain(..) {
                        let _ = std::fs::remove_file(store::offline_path(&self.settings.profile_key, &e.file));
                    }
                    store::save_offline(&self.settings.profile_key, &self.offline_index);
                }
                Task::none()
            }
            Message::SetTheme(t) => {
                self.settings.theme = t;
                store::save_settings(&self.settings);
                self.refresh_palette();
                Task::none()
            }

            #[cfg(feature = "e2e")]
            Message::E2e(step) => crate::e2e::handle(self, step),
            #[cfg(feature = "e2e")]
            Message::Screenshot(name, shot) => {
                crate::e2e::save_screenshot(&name, shot);
                Task::none()
            }
        }
    }

    fn reset_connect(&mut self) {
        self.jam=jam::State::default();
        self.connect = ConnectState::default();
        self.devices_open = false;
        self.conn_tx = None;
        self.conn_pending = None;
        self.conn_edits.clear();
        self.conn_latest_queue = None;
        self.remote_seek = None;
        self.remote_volume = None;
        self.handoff = None;
    }

    fn change_output(&mut self, destination: Option<String>) -> Task<Message> {
        if self.connect.single != Some(true) {
            return self.select_output(destination);
        }
        if destination == self.connect.selected || self.conn_pending.is_some() {
            return Task::none();
        }
        if self.remote_device().is_some_and(|d| d.state.is_some()) {
            if let Some(id) = destination.as_deref()
                && !self.connect.devices.iter().any(|d| d.id == id && d.can("handoff")) {
                return self.toast("El destino necesita una versión compatible con el traspaso");
            }
            let task = self.send_command("transfer", serde_json::json!({}), CommandKind::Transfer);
            if let Some(pending) = &mut self.conn_pending {
                pending.destination = destination;
            }
            return task;
        }
        if let (Some(id), Some(index)) = (&destination, self.queue.index)
            && self.connect.selected.is_none() && self.queue.current().is_some() {
            let snapshot = connect::Snapshot {
                queue: self.queue.items.clone(), index, position: self.position.max(0.0),
                repeat: Some(match self.queue.repeat {
                    Repeat::All => "all", Repeat::One => "one", Repeat::Off => "off",
                }.into()),
                shuffle: self.queue.shuffle, playing: Some(self.is_playing()),
            };
            return self.move_queue(id.clone(), snapshot);
        }
        self.select_output(destination)
    }

    fn move_queue(&mut self, id: String, snapshot: connect::Snapshot) -> Task<Message> {
        if !self.connect.devices.iter().any(|d| d.id == id && d.can("handoff")) {
            return self.toast("Este dispositivo no puede recibir la reproducción");
        }
        if snapshot.queue.is_empty() || snapshot.queue.len() > MAX_QUEUE || snapshot.index >= snapshot.queue.len() {
            return self.toast(connect::error_message(Some("INVALID_QUEUE")));
        }
        let queue: Vec<_> = snapshot.queue.iter().map(connect::track_json).collect();
        let fields = serde_json::json!({
            "queue": queue, "index": snapshot.index, "position": snapshot.position.max(0.0),
            "repeat": snapshot.repeat.as_deref().unwrap_or("off"), "shuffle": snapshot.shuffle,
            "playing": snapshot.playing.unwrap_or(true), "handoff": true
        });
        if fields.to_string().len() > 2 * 1024 * 1024 - 2048 {
            return self.toast(connect::error_message(Some("INVALID_QUEUE")));
        }
        let selected = self.select_output(Some(id));
        // Both messages travel in order over the same authenticated socket.
        self.publish_local_state(true);
        let sent = self.send_command("playQueue", fields, CommandKind::Basic);
        Task::batch([selected, sent])
    }

    fn select_output(&mut self, id: Option<String>) -> Task<Message> {
        self.connect_local_only = id.is_none();
        // Solo una elección explícita cambia la salida. Este equipo calla al ceder el control.
        if id.is_some() && self.is_playing() {
            self.paused = true;
            self.engine.set_paused(true);
            self.push_media_state();
            self.save_queue();
        }
        self.conn_pending = None;
        self.conn_edits.clear();
        self.conn_latest_queue = None;
        self.remote_seek = None;
        self.remote_volume = None;
        self.connect.select(id.as_deref());
        self.lyric_heights.clear();
        self.lyric_scroll_y = 0.0;
        self.lyrics_user_until = None;
        if let Some(shown) = self.shown() {
            let t = shown.track.clone();
            let d = self.shown_duration();
            self.push_media_track(&t, d);
            self.push_media_state();
        }
        self.ensure_lyrics()
    }

    fn handle_connect(&mut self, ev: ConnEvent) -> Task<Message> {
        match ev {
            ConnEvent::Attached(tx) => {
                self.conn_tx = Some(tx);
                Task::none()
            }
            ConnEvent::Disconnected => {
                self.jam_exit(true);self.jam.available=false;
                let was_waiting = self.conn_pending.take().is_some();
                self.conn_edits.clear();
                self.conn_latest_queue = None;
                self.remote_seek = None;
                self.remote_volume = None;
                self.connect.disconnected();
                if was_waiting {
                    return self.toast("Se ha perdido la conexión con el control remoto");
                }
                Task::none()
            }
            ConnEvent::SessionRejected => {
                // Solo `/auth/me` confirma si la sesión caducó de verdad.
                let Some(api) = self.api() else { return Task::none() };
                let generation = self.generation;
                Task::perform(async move { api.me().await }, move |r| Message::SessionChecked(generation, r))
            }
            ConnEvent::Inbound(Inbound::Jam(message))=>self.jam_event(message),
            ConnEvent::Inbound(Inbound::Ready { device_id, server_time, can_publish,jam }) => {
                self.connect.set_ready(device_id, server_time, can_publish, unix_now_ms());
                self.last_published_rev = None;
                if can_publish {
                    self.publish_local_state(true);
                }
                self.jam_hello(jam && can_publish)
            }
            ConnEvent::Inbound(Inbound::SourcesChanged) => self.load_sources(),
            ConnEvent::Inbound(Inbound::Command(cmd)) => self.handle_inbound_command(*cmd),
            ConnEvent::Inbound(Inbound::Devices { items, server_time, single, active }) => {
                let previous = self.connect.single;
                self.connect.single = single;
                self.connect.apply_devices(items, server_time, Instant::now());
                if self.jam.room.is_some(){return Task::none()}
                if self.shared_playback() && single == Some(true) {
                    if previous != single { store::forget_queue(&self.settings.playback_key()) }
                    if active.is_none() && self.conn_pending.is_none() &&
                        (self.connect.selected.is_some() || previous == Some(false)) {
                        if self.connect.selected.is_some() && self.engine_loaded { self.stop_engine() }
                        self.connect.select(None);
                        return self.fetch_playback();
                    }
                }
                if single == Some(true) && let Some(id) = active {
                    if self.connect.self_device_id.as_ref() == Some(&id) {
                        self.connect.select(None);
                    } else if self.connect.selected.as_ref() != Some(&id)
                        && self.connect.devices.iter().any(|d| d.id == id && d.state.is_some()) {
                        let task = self.select_output(Some(id));
                        self.publish_local_state(true);
                        return task;
                    }
                } else if previous == Some(true) && single == Some(false) {
                    self.connect.select(None);
                }
                // Compatibility with directories predating the playback policy.
                if single.is_none() && self.connect.selected.is_none()
                    && !self.connect_local_only
                    && !self.is_playing()
                    && self.queue.current().is_none()
                {
                    let playing: Vec<String> = self
                        .connect
                        .devices
                        .iter()
                        .filter(|d| d.state.as_ref().is_some_and(|s| s.playing))
                        .map(|d| d.id.clone())
                        .collect();
                    if playing.len() == 1 {
                        self.connect.select(Some(&playing[0]));
                    }
                }
                let ai_cont = if self.ai_session.as_ref().is_some_and(|s| s.for_remote.is_some()) {
                    self.maybe_continue_ai()
                } else {
                    Task::none()
                };
                Task::batch([self.after_remote_update(), ai_cont])
            }
            ConnEvent::Inbound(Inbound::Queue { device_id, revision, queue }) => {
                self.connect.apply_queue(device_id, revision, queue);
                Task::none()
            }
            ConnEvent::Inbound(Inbound::Result { id, ok, error, device, server_time, snapshot }) => {
                if !self.conn_pending.as_ref().is_some_and(|p| p.id == id) {
                    return Task::none();
                }
                let pending = self.conn_pending.take();
                let kind = pending.as_ref().map(|p| p.kind);
                let destination = pending.and_then(|p| p.destination);
                if ok && let Some(d) = device {
                    self.connect.apply_device(*d, server_time, Instant::now());
                }
                if kind == Some(CommandKind::Seek) {
                    self.remote_seek = None;
                }
                if !self.conn_edits.iter().any(|e| e.kind == EditKind::Volume) {
                    self.remote_volume = None;
                }
                if !ok {
                    self.conn_edits.clear();
                    self.conn_latest_queue = None;
                    self.remote_seek = None;
                    self.remote_volume = None;
                    return self.toast(connect::error_message(error.as_deref()));
                }
                if kind == Some(CommandKind::Transfer) {
                    return match snapshot {
                        Some(s) => match destination {
                            Some(id) => self.move_queue(id, s),
                            None => self.continue_here(s),
                        },
                        None => self.toast(connect::error_message(None)),
                    };
                }
                let lyrics = self.after_remote_update();
                let next = match self.conn_latest_queue.take() {
                    Some((tracks, start, shuffle)) => self.remote_play_queue(tracks, start, shuffle),
                    None => self.flush_edits(),
                };
                Task::batch([lyrics, next])
            }
        }
    }

    /// Las letras y controles multimedia del SO siguen a la canción que suena en el móvil.
    fn after_remote_update(&mut self) -> Task<Message> {
        let remote = self
            .remote_device()
            .and_then(|d| d.state.as_ref())
            .map(|s| (s.track.clone(), self.shown_duration()));
        if let Some((t, dur)) = remote {
            self.push_media_track(&t, dur);
            self.push_media_state();
            if self.lyrics_for.as_deref() != Some(&t.id) {
                self.lyrics_user_until = None;
                self.lyric_scroll_y = 0.0;
                return self.load_lyrics(&t);
            }
        }
        Task::none()
    }

    fn bump_local_rev(&mut self) {
        self.local_queue_rev = store::new_uuid();
    }

    /// Publica el estado local del reproductor por Connect (`role: "both"`).
    /// Envía el array `queue` completo al reconectar (`force_queue`) o cuando cambia `local_queue_rev`.
    fn publish_local_state(&mut self, force_queue: bool) {
        let Some(tx) = self.conn_tx.as_ref().filter(|_| self.connect.connected && self.connect.can_publish) else {
            return;
        };
        self.last_connect_publish = Instant::now();
        if self.jam.room.as_ref().is_some_and(|r|!r.audible()) || (self.connect.single == Some(true) && self.connect.selected.is_some())
            || (self.shared_playback() && !self.engine_loaded) {
            let _ = tx.send(connect::idle_state_message());
            self.last_published_rev = None;
            return;
        }
        let Some(track) = self.queue.current() else {
            let _ = tx.send(connect::idle_state_message());
            self.last_published_rev = None;
            return;
        };
        let include_queue = force_queue || self.last_published_rev.as_deref() != Some(self.local_queue_rev.as_str());
        let queue_slice = include_queue.then_some(self.queue.items.as_slice());
        let idx = self.queue.index.unwrap_or(0);
        let msg = connect::state_message(
            track,
            self.position,
            if self.duration > 0.0 { self.duration } else { track.duration_secs() },
            self.is_playing(),
            self.buffering,
            self.queue.peek_next().is_some(),
            self.queue.shuffle,
            self.queue.repeat,
            self.volume,
            self.muted,
            &self.local_queue_rev,
            idx,
            queue_slice,
        );
        if tx.send(msg).is_ok() && include_queue {
            self.last_published_rev = Some(self.local_queue_rev.clone());
        }
    }

    fn send_ack(&self, id: &str, ok: bool, error: Option<&str>, snapshot: Option<serde_json::Value>) {
        if let Some(tx) = self.conn_tx.as_ref().filter(|_| self.connect.connected) {
            let _ = tx.send(connect::ack_message(id, ok, error, snapshot));
        }
    }

    /// Ejecuta una orden recibida por Connect sobre el motor **local** (sin re-enrutar a remoto).
    /// Publica siempre el estado resultante antes del `ack`, tal como exige el contrato.
    fn handle_inbound_command(&mut self, cmd: connect::InboundCommand) -> Task<Message> {
        let id = cmd.id.clone();
        if self.jam.room.is_some(){self.send_ack(&id,false,Some("DEVICE_BUSY"),None);return Task::none()}
        if self.connect.is_expired(cmd.expires_at, unix_now_ms()) {
            self.send_ack(&id, false, Some("DEVICE_TIMEOUT"), None);
            return Task::none();
        }
        let check_track = |this: &Self, tid: Option<&str>| -> bool {
            match tid {
                Some(expected) if !expected.is_empty() => this.queue.current().is_some_and(|t| t.id == expected),
                _ => true,
            }
        };
        match cmd.action.as_str() {
            "play" => {
                if !check_track(self, cmd.track_id.as_deref()) {
                    self.send_ack(&id, false, Some("TRACK_CHANGED"), None);
                    return Task::none();
                }
                let task = if self.queue.current().is_none() {
                    self.send_ack(&id, false, Some("COMMAND_FAILED"), None);
                    return Task::none();
                } else if !self.engine_loaded {
                    self.play_current(self.position, false)
                } else if self.paused {
                    self.paused = false;
                    self.engine.set_paused(false);
                    self.sync_listen_clock();
                    self.push_media_state();
                    self.save_queue();
                    Task::none()
                } else {
                    Task::none()
                };
                self.publish_local_state(false);
                self.send_ack(&id, true, None, None);
                task
            }
            "pause" => {
                if !check_track(self, cmd.track_id.as_deref()) {
                    self.send_ack(&id, false, Some("TRACK_CHANGED"), None);
                    return Task::none();
                }
                if self.engine_loaded && !self.paused {
                    self.paused = true;
                    self.engine.set_paused(true);
                    self.sync_listen_clock();
                    self.push_media_state();
                    self.save_queue();
                }
                self.publish_local_state(false);
                self.send_ack(&id, true, None, None);
                self.flush_active_listen()
            }
            "next" => {
                if !check_track(self, cmd.track_id.as_deref()) {
                    self.send_ack(&id, false, Some("TRACK_CHANGED"), None);
                    return Task::none();
                }
                if self.queue.peek_next().is_none() {
                    self.send_ack(&id, false, Some("COMMAND_FAILED"), None);
                    return Task::none();
                }
                self.auto_skips = 0;
                let task = self.advance(true);
                self.publish_local_state(false);
                self.send_ack(&id, true, None, None);
                task
            }
            "previous" => {
                if !check_track(self, cmd.track_id.as_deref()) {
                    self.send_ack(&id, false, Some("TRACK_CHANGED"), None);
                    return Task::none();
                }
                self.auto_skips = 0;
                let task = self.previous();
                self.publish_local_state(false);
                self.send_ack(&id, true, None, None);
                task
            }
            "seek" => {
                if !check_track(self, cmd.track_id.as_deref()) {
                    self.send_ack(&id, false, Some("TRACK_CHANGED"), None);
                    return Task::none();
                }
                let Some(pos) = cmd.position.filter(|p| p.is_finite() && *p >= 0.0) else {
                    self.send_ack(&id, false, Some("INVALID_POSITION"), None);
                    return Task::none();
                };
                let task = self.seek(pos);
                self.publish_local_state(false);
                self.send_ack(&id, true, None, None);
                task
            }
            "playQueue" => {
                let Some(tracks) = cmd.queue.filter(|q| !q.is_empty() && q.len() <= MAX_QUEUE) else {
                    self.send_ack(&id, false, Some("INVALID_QUEUE"), None);
                    return Task::none();
                };
                let index = cmd.index.unwrap_or(0);
                if index >= tracks.len() {
                    self.send_ack(&id, false, Some("INVALID_QUEUE"), None);
                    return Task::none();
                }
                self.ai_session = None;
                self.continuation_for = None;
                self.auto_skips = 0;
                self.connect.select(None);
                self.queue.shuffle = !cmd.handoff && cmd.shuffle.unwrap_or(self.queue.shuffle);
                self.queue.set(tracks, index);
                if cmd.handoff {
                    self.queue.shuffle = cmd.shuffle.unwrap_or(false);
                    self.queue.repeat = match cmd.repeat.as_deref() {
                        Some("one") => Repeat::One, Some("all") => Repeat::All, _ => Repeat::Off,
                    };
                }
                self.bump_local_rev();
                let position = if cmd.handoff { cmd.position.unwrap_or(0.0).clamp(0.0, 86400.0) } else { 0.0 };
                let task = self.play_current(position, cmd.handoff && cmd.playing == Some(false));
                self.publish_local_state(true);
                self.send_ack(&id, true, None, None);
                task
            }
            "transfer" => {
                if self.queue.items.is_empty() || self.queue.index.is_none() {
                    self.send_ack(&id, false, Some("COMMAND_FAILED"), None);
                    return Task::none();
                }
                let repeat_str = match self.queue.repeat {
                    Repeat::Off => "off",
                    Repeat::All => "all",
                    Repeat::One => "one",
                };
                let queue_json: Vec<serde_json::Value> = self.queue.items.iter().map(connect::track_json).collect();
                let snapshot = serde_json::json!({
                    "queue": queue_json,
                    "index": self.queue.index.unwrap_or(0),
                    "position": self.position.max(0.0),
                    "repeat": repeat_str, "shuffle": self.queue.shuffle, "playing": self.is_playing(),
                });
                if self.engine_loaded && !self.paused {
                    self.paused = true;
                    self.engine.set_paused(true);
                    self.sync_listen_clock();
                    self.push_media_state();
                    self.save_queue();
                }
                self.publish_local_state(false);
                self.send_ack(&id, true, None, Some(snapshot));
                self.flush_active_listen()
            }
            "queueEdit" => {
                if !check_track(self, cmd.track_id.as_deref()) {
                    self.send_ack(&id, false, Some("TRACK_CHANGED"), None);
                    return Task::none();
                }
                if cmd.queue_revision.as_deref() != Some(self.local_queue_rev.as_str()) {
                    self.send_ack(&id, false, Some("QUEUE_CHANGED"), None);
                    return Task::none();
                }
                let cur_idx = self.queue.index.unwrap_or(0);
                let mut task = Task::none();
                let ok = match cmd.operation.as_deref() {
                    Some("append") => match cmd.track {
                        Some(t) if self.queue.items.len() < MAX_QUEUE => {
                            self.queue.append(vec![t]);
                            self.sync_preload();
                            true
                        }
                        _ => false,
                    },
                    Some("next") => match cmd.track {
                        Some(t) if self.queue.items.len() < MAX_QUEUE => {
                            self.queue.play_next(t);
                            self.sync_preload();
                            true
                        }
                        _ => false,
                    },
                    Some("remove") => match cmd.from {
                        Some(i) if i > cur_idx && i < self.queue.items.len() => {
                            self.queue.remove(i);
                            self.sync_preload();
                            true
                        }
                        _ => false,
                    },
                    Some("move") => match (cmd.from, cmd.to) {
                        (Some(f), Some(t)) if f > cur_idx && t > cur_idx && f < self.queue.items.len() && t < self.queue.items.len() => {
                            self.queue.move_item(f, t);
                            self.sync_preload();
                            true
                        }
                        _ => false,
                    },
                    Some("clear") => {
                        self.queue.clear_upcoming();
                        self.ai_session = None;
                        self.sync_preload();
                        true
                    }
                    Some("jump") => match cmd.from {
                        Some(i) if i < self.queue.items.len() => {
                            self.queue.jump(i);
                            task = self.play_current(0.0, false);
                            true
                        }
                        _ => false,
                    },
                    Some("shuffle") => match cmd.value.and_then(|v| v.as_bool()) {
                        Some(on) => {
                            if self.queue.shuffle != on {
                                self.queue.toggle_shuffle();
                                self.preloaded = None;
                                self.engine.preload(None);
                                self.sync_preload();
                            }
                            true
                        }
                        None => false,
                    },
                    Some("repeat") => match cmd.value.as_ref().and_then(|v| v.as_str()) {
                        Some("off") => { self.queue.repeat = Repeat::Off; self.sync_preload(); true }
                        Some("all") => { self.queue.repeat = Repeat::All; self.sync_preload(); true }
                        Some("one") => { self.queue.repeat = Repeat::One; self.sync_preload(); true }
                        _ => false,
                    },
                    Some("volume") => match cmd.value.and_then(|v| v.as_f64()) {
                        Some(v) if (0.0..=1.0).contains(&v) => {
                            self.volume = v as f32;
                            self.muted = false;
                            self.apply_volume();
                            self.settings.volume = self.volume;
                            store::save_settings(&self.settings);
                            true
                        }
                        _ => false,
                    },
                    Some("mute") => match cmd.value.and_then(|v| v.as_bool()) {
                        Some(m) => {
                            self.muted = m;
                            self.apply_volume();
                            true
                        }
                        None => false,
                    },
                    _ => false,
                };
                if !ok {
                    self.send_ack(&id, false, Some("INVALID_QUEUE"), None);
                    return Task::none();
                }
                self.bump_local_rev();
                self.save_queue();
                self.publish_local_state(true);
                self.send_ack(&id, true, None, None);
                task
            }
            "remoteInput" => {
                // Rechaza si está desactivado, sin sesión o en pantalla sensible (contraseña/confirmación).
                let sensitive = matches!(
                    self.modal,
                    Some(Modal::ChangePassword { .. } | Modal::LinkTv { .. } | Modal::ConfirmDisablePersonalization | Modal::ConfirmClearHistory)
                );
                if !self.settings.remote_input_allowed || self.session.is_none() || sensitive {
                    self.send_ack(&id, false, Some("UNSUPPORTED_COMMAND"), None);
                    return Task::none();
                }
                let task = match cmd.key.as_deref() {
                    Some("home") => self.go(Route::Home),
                    Some("back") => {
                        if self.now_playing || self.modal.is_some() || self.menu.is_some() {
                            self.handle_escape()
                        } else {
                            self.update(Message::Back)
                        }
                    }
                    Some("down" | "right") => operation::focus_next(),
                    Some("up" | "left") => operation::focus_previous(),
                    Some("select") => self.toggle_play(),
                    _ => {
                        self.send_ack(&id, false, Some("UNSUPPORTED_COMMAND"), None);
                        return Task::none();
                    }
                };
                self.send_ack(&id, true, None, None);
                task
            }
            _ => {
                self.send_ack(&id, false, Some("UNSUPPORTED_COMMAND"), None);
                Task::none()
            }
        }
    }

    fn schedule_artist_playlists_poll(&self, id: String, wait_secs: u64) -> Task<Message> {
        let Some(api) = self.api() else { return Task::none() };
        let generation = self.generation;
        let id2 = id.clone();
        Task::perform(
            async move {
                tokio::time::sleep(Duration::from_secs(wait_secs)).await;
                api.artist_playlists(&id).await
            },
            move |r| Message::ArtistPlaylistsPolled(generation, id2.clone(), r),
        )
    }

    /// Trae a este equipo la cola que el móvil acaba de ceder, ya en su orden real.
    fn continue_here(&mut self, s: connect::Snapshot) -> Task<Message> {
        if s.queue.is_empty() || s.index >= s.queue.len() {
            return self.toast(connect::error_message(None));
        }
        let phone = self.connect.selected.clone();
        self.connect.select(None);
        self.handoff = phone;
        self.queue.shuffle = false;
        self.queue.repeat = match s.repeat.as_deref() {
            Some("all") => Repeat::All,
            Some("one") => Repeat::One,
            _ => Repeat::Off,
        };
        self.queue.set(s.queue, s.index);
        self.queue.shuffle = s.shuffle;
        self.bump_local_rev();
        self.lyric_heights.clear();
        self.play_current(s.position.max(0.0), s.playing == Some(false))
    }

    fn send_command(&mut self, action: &str, fields: serde_json::Value, kind: CommandKind) -> Task<Message> {
        let Some(d) = self.remote_device() else {
            return self.toast(connect::error_message(Some("DEVICE_OFFLINE")));
        };
        let device_id = d.id.clone();
        let track_id = d.state.as_ref().map(|s| s.track.id.clone());
        // Una sola orden a la vez: las pulsaciones repetidas mientras tanto se descartan.
        if self.conn_pending.is_some() {
            return Task::none();
        }
        let Some(tx) = self.conn_tx.clone().filter(|_| self.connect.connected) else {
            return self.toast(connect::error_message(Some("DEVICE_OFFLINE")));
        };
        self.conn_seq += 1;
        let id = format!("d{}-{:x}", self.conn_seq, rand::random::<u32>());
        let mut msg = serde_json::json!({"type":"command","id":id,"deviceId":device_id,"action":action});
        if action != "playQueue" && action != "remoteInput" {
            if let Some(tid) = track_id {
                msg["trackId"] = tid.into();
            }
        }
        if let (Some(m), Some(extra)) = (msg.as_object_mut(), fields.as_object()) {
            for (k, v) in extra {
                m.insert(k.clone(), v.clone());
            }
        }
        let raw = msg.to_string();
        if raw.len() > 2 * 1024 * 1024 - 1024 {
            return self.toast(connect::error_message(Some("INVALID_QUEUE")));
        }
        if tx.send(raw).is_err() {
            return self.toast(connect::error_message(Some("DEVICE_OFFLINE")));
        }
        self.conn_pending = Some(PendingCommand { id: id.clone(), kind, destination: None });
        Task::perform(tokio::time::sleep(connect::COMMAND_TIMEOUT), move |_| Message::ConnectTimeout(id.clone()))
    }

    fn remote_play_queue(&mut self, tracks: Vec<Track>, start: usize, shuffle: bool) -> Task<Message> {
        let Some(d) = self.remote_device() else {
            return self.toast(connect::error_message(Some("DEVICE_OFFLINE")));
        };
        if !d.can("playQueue") {
            return self.toast(connect::error_message(Some("UNSUPPORTED_COMMAND")));
        }
        if tracks.len() > MAX_QUEUE || start >= tracks.len() {
            return self.toast(connect::error_message(Some("INVALID_QUEUE")));
        }
        // Mientras hay una orden en curso, solo espera la selección más reciente.
        if self.conn_pending.is_some() {
            self.conn_latest_queue = Some((tracks, start, shuffle));
            return Task::none();
        }
        let queue: Vec<serde_json::Value> = tracks.iter().map(connect::track_json).collect();
        let fields = serde_json::json!({"queue": queue, "index": start, "shuffle": shuffle});
        self.send_command("playQueue", fields, CommandKind::Basic)
    }

    fn queue_edit(&mut self, fields: serde_json::Value, kind: EditKind, bind_revision: bool) -> Task<Message> {
        let Some(d) = self.remote_device() else {
            return self.toast(connect::error_message(Some("DEVICE_OFFLINE")));
        };
        if !d.can("queueControl") {
            return self.toast(connect::error_message(Some("UNSUPPORTED_COMMAND")));
        }
        let revision = bind_revision
            .then(|| d.state.as_ref().and_then(|s| s.queue_revision.clone()))
            .flatten();
        if self.conn_edits.len() >= 100 {
            return self.toast("Espera a que el móvil termine de actualizar la cola");
        }
        // Al arrastrar el volumen solo importa el último valor.
        if kind == EditKind::Volume {
            self.conn_edits.retain(|e| e.kind != EditKind::Volume);
        }
        self.conn_edits.push_back(QueuedEdit { fields, kind, revision });
        self.flush_edits()
    }

    /// Envía la siguiente edición con la revisión ya confirmada. Un fallo detiene el lote:
    /// si se perdió una confirmación, el móvil puede haber aplicado ya esa edición.
    fn flush_edits(&mut self) -> Task<Message> {
        if self.conn_pending.is_some() || self.conn_edits.is_empty() {
            return Task::none();
        }
        let Some(d) = self.remote_device() else {
            self.conn_edits.clear();
            return self.toast(connect::error_message(Some("DEVICE_OFFLINE")));
        };
        let current = d.state.as_ref().and_then(|s| s.queue_revision.clone());
        let structural = self.conn_edits.front().is_some_and(|e| e.kind == EditKind::Structural);
        // La cola nueva llega en un mensaje aparte, justo después del estado: se le da un momento.
        if structural && self.connect.selected_queue().is_none() {
            self.conn_flush_waits += 1;
            if self.conn_flush_waits <= 12 {
                return Task::perform(tokio::time::sleep(Duration::from_millis(100)), |_| Message::ConnectFlush);
            }
            self.conn_edits.clear();
            self.conn_flush_waits = 0;
            return self.toast(connect::error_message(Some("QUEUE_CHANGED")));
        }
        self.conn_flush_waits = 0;
        let (Some(edit), Some(revision)) = (self.conn_edits.pop_front(), current) else {
            self.conn_edits.clear();
            return self.toast(connect::error_message(Some("QUEUE_CHANGED")));
        };
        if edit.revision.is_some_and(|r| r != revision) {
            self.conn_edits.clear();
            return self.toast(connect::error_message(Some("QUEUE_CHANGED")));
        }
        let mut fields = edit.fields;
        fields["queueRevision"] = revision.into();
        self.send_command("queueEdit", fields, CommandKind::Edit)
    }

    /// Con un móvil elegido, los controles actúan sobre él. Devuelve `None` para lo que
    /// no depende de la salida.
    fn remote_intercept(&mut self, message: &Message) -> Option<Task<Message>> {
        use serde_json::json;
        let state = self
            .remote_device()
            .and_then(|d| d.state.as_ref())
            .map(|s| (s.playing, s.shuffle, s.repeat_mode(), s.muted));
        Some(match message {
            Message::TogglePlay => {
                let action = if state.is_some_and(|s| s.0) { "pause" } else { "play" };
                self.send_command(action, json!({}), CommandKind::Basic)
            }
            Message::Next => self.send_command("next", json!({}), CommandKind::Basic),
            Message::Previous => self.send_command("previous", json!({}), CommandKind::Basic),
            Message::SeekTo(t) => self.remote_seek_to(*t),
            Message::ScrubEnd => {
                let target = self.scrub.take()?;
                self.remote_seek_to(target as f64)
            }
            Message::ToggleShuffle => {
                let value = !state.is_some_and(|s| s.1);
                self.queue_edit(json!({"operation":"shuffle","value":value}), EditKind::Structural, false)
            }
            Message::CycleRepeat => {
                let value = match state.map_or(Repeat::Off, |s| s.2).cycle() {
                    Repeat::Off => "off",
                    Repeat::All => "all",
                    Repeat::One => "one",
                };
                self.queue_edit(json!({"operation":"repeat","value":value}), EditKind::Structural, false)
            }
            Message::Volume(v) => {
                let value = v.clamp(0.0, 1.0);
                self.remote_volume = Some(value);
                self.queue_edit(json!({"operation":"volume","value":value}), EditKind::Volume, false)
            }
            Message::ToggleMute => {
                let value = !state.is_some_and(|s| s.3);
                self.queue_edit(json!({"operation":"mute","value":value}), EditKind::Mute, false)
            }
            Message::PlayNextAt(list, i) | Message::EnqueueAt(list, i) => {
                self.menu = None;
                let operation = if matches!(message, Message::PlayNextAt(..)) { "next" } else { "append" };
                let track = self.list_track(*list, *i)?;
                self.queue_edit(json!({"operation":operation,"track":connect::track_json(&track)}), EditKind::Structural, false)
            }
            Message::QueueJump(i) => self.queue_edit(json!({"operation":"jump","from":i}), EditKind::Structural, true),
            Message::QueueRemove(i) => {
                self.hover_row = None;
                self.queue_edit(json!({"operation":"remove","from":i}), EditKind::Structural, true)
            }
            Message::QueueMove(from, to) => {
                self.queue_edit(json!({"operation":"move","from":from,"to":to}), EditKind::Structural, true)
            }
            Message::QueueClearUpcoming => self.queue_edit(json!({"operation":"clear"}), EditKind::Structural, true),
            _ => return None,
        })
    }

    /// Se muestra la posición pedida hasta que el móvil confirme la que ha medido.
    fn remote_seek_to(&mut self, secs: f64) -> Task<Message> {
        let secs = secs.max(0.0);
        if self.conn_pending.is_some() {
            return Task::none();
        }
        self.remote_seek = Some(secs);
        self.send_command("seek", serde_json::json!({"position": secs}), CommandKind::Seek)
    }

    fn ensure_lyrics(&mut self) -> Task<Message> {
        match self.shown().map(|s| s.track.clone()) {
            Some(t) => self.load_lyrics(&t),
            None => Task::none(),
        }
    }

    fn enqueue_downloads(&mut self, tracks: Vec<Track>) -> Task<Message> {
        if !self.can_download {
            return Task::none();
        }
        let before = self.download_queue.len();
        let mut known: std::collections::HashSet<String> = self.offline_index.items.iter()
            .map(|entry| entry.track.id.clone()).chain(self.download_queue.iter().map(|t| t.id.clone())).collect();
        let mut excluded = 0;
        self.download_queue.extend(tracks.into_iter().filter(|t| {
            if !self.sources.downloadable(&t.id) { excluded += 1; return false; }
            known.insert(t.id.clone())
        }));
        let added = self.download_queue.len() - before;
        if added == 0 {
            if excluded > 0 { return self.toast("Las fuentes de estas pistas no permiten descargar ahora."); }
            return self.toast("Ya está en tus descargas");
        }
        store::save_transfers(&self.settings.profile_key, &self.download_queue);
        let toast = self.toast(format!("Descargando {}", crate::ui::widgets::plural(added, "canción", "canciones")));
        Task::batch([toast, self.pump_downloads()])
    }

    fn toggle_favorite(&mut self, track: Track) -> Task<Message> {
        let on = !self.library.is_favorite(&track.id);
        if on {
            self.library.favorites.insert(0, SavedTrack { track: track.clone(), added_at: 0 });
        } else {
            self.library.favorites.retain(|s| s.track.id != track.id);
        }
        self.write(move |api| async move { api.set_favorite(&track, on).await })
    }

    fn submit_login(&mut self) -> Task<Message> {
        let Some(form) = &mut self.login else { return Task::none() };
        if form.busy {
            return Task::none();
        }
        let origin = match api::normalize_origin(&form.server) {
            Ok(o) => o,
            Err(e) => {
                form.error = Some(e);
                return Task::none();
            }
        };
        if form.username.trim().is_empty() || form.password.is_empty() {
            form.error = Some("Escribe tu usuario y contraseña".into());
            return Task::none();
        }
        form.busy = true;
        form.error = None;
        form.notice = None;
        form.server = origin.clone();
        let (user, pass) = (form.username.trim().to_string(), form.password.clone());
        Task::perform(
            async move {
                let found = api::discover(&origin).await.map_err(|e| match e.status {
                    None => "No se puede conectar con ese servidor".to_string(),
                    Some(_) => "Esa dirección no es un servidor DuoMusic".to_string(),
                })?;
                if found.api_version != Some(1) {
                    return Err("Este servidor usa otra versión del contrato".to_string());
                }
                if found.capabilities.relayed {
                    return Err("Esta dirección es de acceso remoto. Selecciona Cuenta general.".to_owned());
                }
                let reply = api::login(&origin, &user, &pass).await.map_err(|e| e.user_message())?;
                if found.server_id != reply.server_id { return Err("La identidad del servidor cambió durante el acceso.".to_string()); }
                Ok((origin, reply, found))
            },
            Message::LoginDone,
        )
    }

    pub(crate) fn replace_server(&mut self, prepared: (String, AuthReply, Discovery)) -> Task<Message> {
        let Some(previous)=self.api() else { return Task::none() };
        // Discard the login-view task. We already have a validated destination.
        let _ = self.leave_session(None);
        let close=Task::perform(async move { let _ = previous.logout().await; },|_| Message::RetiredServer);
        Task::batch([close,self.finish_login(Ok(prepared))])
    }

    pub(crate) fn finish_login(&mut self, result: Result<(String, AuthReply, Discovery), String>) -> Task<Message> {
        let Some(form) = &mut self.login else { return Task::none() };
        form.busy = false;
        match result {
            Err(e) => {
                form.error = Some(e);
                Task::none()
            }
            Ok((origin, reply, info)) => {
                let Some(token) = reply.session.token.clone().filter(|t| !t.is_empty() && !reply.user.id.is_empty()) else {
                    form.error = Some("El servidor no ha entregado un token de sesión".into());
                    return Task::none();
                };
                form.password.clear();
                let saved = store::save_token(&origin, &reply.user.username, &token);
                self.settings.origin = Some(origin.clone());
                self.settings.server_id = info.server_id;
                self.settings.online = reply.session.method == "online";
                self.settings.queue_scope = reply.session.queue_scope;
                self.settings.access = reply.access;
                self.settings.server_name = info.server_name.unwrap_or_default();
                self.settings.capabilities = info.capabilities;
                self.directory.reset();
                self.settings.user = Some(reply.user.clone());
                store::save_settings(&self.settings);
                self.enter_session(Api::new(&origin, &token), reply.user);
                self.can_download = (self.settings.capabilities.downloads || self.settings.capabilities.local_files) && self.settings.access.download != Some(false);
                let notice = if saved || std::env::var_os("DUOMUSIC_NO_KEYCHAIN").is_some() {
                    Task::none()
                } else {
                    self.toast("No se pudo guardar la sesión: tendrás que entrar de nuevo la próxima vez")
                };
                Task::batch([
                    self.fetch_playback(),
                    self.load_sources(),
                    self.refresh_library(),
                    self.load_personalization(),
                    self.flush_pending_listens(),
                    self.load_route(),
                    self.ensure_lyrics(),
                    notice,
                ])
            }
        }
    }

    fn submit_modal(&mut self) -> Task<Message> {
        let Some(modal) = self.modal.clone() else { return Task::none() };
        let Some(api) = self.api() else { return Task::none() };
        let generation = self.generation;
        match modal {
            Modal::NewPlaylist { name, tracks } => {
                let name = name.trim().to_string();
                if name.is_empty() {
                    return Task::none();
                }
                let task = Task::perform(async move { api.create_playlist(&name, &tracks).await }, move |r| {
                    Message::CreatedPlaylist(generation, r)
                });
                self.close_modal_with(task)
            }
            Modal::Rename { id, name } => {
                let name = name.trim().to_string();
                if name.is_empty() {
                    return Task::none();
                }
                let p2 = id.clone();
                let task = Task::perform(async move { api.rename_playlist(&id, &name).await }, move |r| {
                    Message::PlaylistChanged(generation, p2.clone(), r)
                });
                self.close_modal_with(task)
            }
            Modal::ConfirmDelete { id, .. } => {
                let i2 = id.clone();
                let task = Task::perform(async move { api.delete_playlist(&id).await }, move |r| {
                    Message::Deleted(generation, i2.clone(), r)
                });
                self.close_modal_with(task)
            }
            Modal::LogoutFailed => {
                self.modal = None;
                self.update(Message::Logout)
            }
            Modal::RemoveAllDownloads => self.update(Message::RemoveAllDownloads),
            Modal::ArtistPicker(_) => {
                self.modal = None;
                Task::none()
            }
            Modal::DjLua { .. } => self.submit_dj_lua(),
            Modal::DjEdit { .. } => self.submit_dj_edit(),
            Modal::SpotifyImport { job: Some(ref j), .. } if j.status == "ready" => {
                self.update(Message::SpotifyImportConfirm)
            }
            Modal::SpotifyImport { .. } => self.submit_spotify_import(),
            Modal::LinkTv { inspected: Some(_), .. } => self.update(Message::LinkTvApprove),
            Modal::LinkTv { .. } => self.update(Message::LinkTvInspect),
            Modal::ConfirmDisablePersonalization => self.update(Message::ConfirmDisablePersonalization),
            Modal::ConfirmClearHistory => self.update(Message::ConfirmClearHistory),
            Modal::ChangePassword { current, new, confirm, busy, .. } => {
                let problem = if busy {
                    return Task::none();
                } else if current.is_empty() {
                    Some("Escribe tu contraseña actual")
                } else if new.chars().count() < 8 || new.chars().count() > 1024 {
                    Some("La nueva contraseña debe tener al menos 8 caracteres")
                } else if new != confirm {
                    Some("Las contraseñas nuevas no coinciden")
                } else {
                    None
                };
                if let Some(Modal::ChangePassword { error, busy, .. }) = &mut self.modal {
                    *error = problem.map(str::to_string);
                    *busy = problem.is_none();
                }
                if problem.is_some() {
                    return Task::none();
                }
                Task::perform(async move { api.change_password(&current, &new).await }, move |r| {
                    Message::PasswordDone(generation, r)
                })
            }
        }
    }

    // ---- Historial de escuchas en servidor, personalización, «Para ti», radios IA, DJ Lua y Spotify

    fn user_id(&self) -> Option<String> {
        self.session.as_ref().map(|s| s.user.id.clone())
    }

    fn load_personalization(&self) -> Task<Message> {
        if !self.settings.personalization() { return Task::none(); }
        let Some(api) = self.api() else { return Task::none() };
        let generation = self.generation;
        Task::perform(async move { api.personalization().await }, move |r| {
            Message::PersonalizationLoaded(generation, r)
        })
    }

    fn load_daily_recs(&self) -> Task<Message> {
        if !self.settings.personalization() { return Task::none(); }
        let Some(api) = self.api() else { return Task::none() };
        let generation = self.generation;
        Task::perform(async move { api.personal_daily().await }, move |r| {
            Message::DailyRecsLoaded(generation, r)
        })
    }

    fn clear_local_ai_state(&mut self) {
        self.ai_session = None;
        self.last_dj = None;
        self.active_listen = None;
        self.pending_listens.clear();
        self.save_pending_listens();
    }

    fn save_pending_listens(&self) {
        if self.session.is_some() {
            store::save_pending_listens(&self.settings.profile_key, &self.pending_listens);
        }
    }

    /// Acumula tiempo real sonando (reloj monótono, sin pausas ni buffering ni control remoto).
    fn sync_listen_clock(&mut self) {
        let active_playing = self.connect.selected.is_none() && self.is_playing() && !self.buffering;
        let Some(cur) = &mut self.active_listen else { return };
        let now = Instant::now();
        if let Some(since) = cur.playing_since {
            cur.accumulated_ms = cur.accumulated_ms.saturating_add(now.saturating_duration_since(since).as_millis() as u64);
            cur.playing_since = active_playing.then_some(now);
        } else if active_playing {
            cur.playing_since = Some(now);
        }
    }

    fn current_listen_event(&mut self) -> Option<ListenEvent> {
        self.sync_listen_clock();
        let cur = self.active_listen.as_ref()?;
        if cur.accumulated_ms < 5_000 {
            return None;
        }
        Some(ListenEvent {
            event_id: cur.event_id.clone(),
            device_id: self.settings.device_key.clone(),
            track: cur.track.clone(),
            started_at: cur.started_at_ms,
            listened_ms: cur.accumulated_ms,
            source: "web".into(),
        })
    }

    fn queue_active_listen_for_upload(&mut self) {
        let Some(ev) = self.current_listen_event() else { return };
        if let Some(slot) = self.pending_listens.iter_mut().find(|e| e.event_id == ev.event_id) {
            slot.listened_ms = slot.listened_ms.max(ev.listened_ms);
        } else {
            self.pending_listens.push(ev);
        }
        if let Some(cur) = &mut self.active_listen {
            cur.uploaded_ms = cur.accumulated_ms;
        }
        self.save_pending_listens();
    }

    fn finalize_active_listen(&mut self) {
        self.queue_active_listen_for_upload();
        self.active_listen = None;
    }

    fn flush_active_listen(&mut self) -> Task<Message> {
        self.queue_active_listen_for_upload();
        self.flush_pending_listens()
    }

    fn maybe_upload_active_listen(&mut self) -> Task<Message> {
        self.sync_listen_clock();
        let qualify = self.active_listen.as_ref().is_some_and(|cur| {
            let dur_ms = (cur.track.duration_secs() * 1000.0) as u64;
            let threshold = if dur_ms > 0 { (dur_ms / 2).clamp(5_000, 30_000) } else { 30_000 };
            cur.accumulated_ms >= threshold && cur.accumulated_ms.saturating_sub(cur.uploaded_ms) >= 10_000
        });
        if qualify {
            self.queue_active_listen_for_upload();
            return self.flush_pending_listens();
        }
        Task::none()
    }

    fn begin_active_listen(&mut self, track: &Track, playing: bool) -> Task<Message> {
        if !self.settings.history() || self.personalization.as_ref().is_some_and(|p| !p.enabled) { return Task::none(); }
        self.finalize_active_listen();
        let upload = self.flush_pending_listens();
        self.active_listen = Some(ActiveListen {
            event_id: store::new_uuid(),
            track: track.clone(),
            started_at_ms: unix_now_ms(),
            accumulated_ms: 0,
            playing_since: (playing && self.connect.selected.is_none() && !self.buffering).then(Instant::now),
            uploaded_ms: 0,
        });
        upload
    }

    fn flush_pending_listens(&mut self) -> Task<Message> {
        if !self.settings.history() || self.uploading_listens || self.pending_listens.is_empty() {
            return Task::none();
        }
        if self.personalization.as_ref().is_some_and(|p| !p.enabled) {
            return Task::none();
        }
        let (Some(api), Some(uid)) = (self.api(), self.user_id()) else { return Task::none() };
        self.uploading_listens = true;
        let batch: Vec<ListenEvent> = self.pending_listens.iter().take(50).cloned().collect();
        let ids: Vec<String> = batch.iter().map(|e| e.event_id.clone()).collect();
        let generation = self.generation;
        Task::perform(async move { api.upload_listens(&uid, &batch).await }, move |r| {
            Message::ListensUploaded(generation, ids.clone(), r)
        })
    }

    fn check_sleep_timer(&mut self) -> Option<Task<Message>> {
        if let Some(SleepTimer::At(deadline)) = self.sleep_timer {
            if Instant::now() >= deadline {
                self.sleep_timer = None;
                if self.connect.selected.is_some() {
                    let pause = self.send_command("pause", serde_json::json!({}), CommandKind::Basic);
                    return Some(Task::batch([pause, self.toast("Temporizador de sueño finalizado")]));
                }
                if self.engine_loaded && !self.paused {
                    self.paused = true;
                    self.engine.set_paused(true);
                    self.sync_listen_clock();
                    self.push_media_state();
                    self.publish_local_state(false);
                    self.save_queue();
                    return Some(Task::batch([self.flush_active_listen(), self.toast("Temporizador de sueño finalizado")]));
                }
                return Some(self.toast("Temporizador de sueño finalizado"));
            }
        }
        None
    }

    // ---- Radios con IA

    fn start_radio_for(&mut self, seed: Track) -> Task<Message> {
        let (Some(api), Some(uid)) = (self.api(), self.user_id()) else { return Task::none() };
        let remote = self.connect.selected.clone();
        if let Some(d) = self.remote_device() {
            if !d.can("playQueue") {
                return self.toast(connect::error_message(Some("UNSUPPORTED_COMMAND")));
            }
        }
        self.ai_seq += 1;
        let seq = self.ai_seq;
        let req_id = store::new_uuid();
        let generation = self.generation;
        let s2 = seed.clone();
        let toast = self.toast(format!("Preparando radio de «{}»…", seed.title));
        let req = Task::perform(async move { api.start_radio(&uid, &req_id, &seed).await }, move |r| {
            Message::RadioStarted(generation, seq, s2.clone(), remote.clone(), r)
        });
        Task::batch([toast, req])
    }

    fn schedule_radio_poll(
        &self,
        seq: u64,
        id: String,
        seed: Track,
        remote: Option<String>,
        attempt: u32,
    ) -> Task<Message> {
        let Some(api) = self.api() else { return Task::none() };
        let generation = self.generation;
        let wait_ms = (500 + (attempt as u64) * 200).min(1500);
        let id2 = id.clone();
        Task::perform(
            async move {
                tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                api.get_radio(&id).await
            },
            move |r| Message::RadioPolled(generation, seq, id2.clone(), seed.clone(), remote.clone(), attempt, r),
        )
    }

    fn handle_radio_update(
        &mut self,
        seq: u64,
        seed: Track,
        remote: Option<String>,
        attempt: u32,
        col: AiCollection,
    ) -> Task<Message> {
        if col.status == "queued" || (col.batch < 0 && col.tracks.is_empty() && col.status != "failed" && col.status != "limited") {
            if attempt >= 160 {
                return self.toast("La radio está tardando demasiado; prueba de nuevo en un momento");
            }
            return self.schedule_radio_poll(seq, col.id, seed, remote, attempt + 1);
        }
        if col.status == "limited" {
            return self.toast("Se ha alcanzado el límite diario de IA");
        }
        if col.status == "failed" || col.tracks.is_empty() {
            let msg = col.error.unwrap_or_else(|| "No se pudo crear la radio".into());
            return self.toast(msg);
        }
        // Comprueba que sigue activa la misma salida elegida al iniciar la radio.
        if self.connect.selected != remote {
            return Task::none();
        }
        let mut seen = vec![seed.id.clone()];
        let mut recs: Vec<Track> = Vec::new();
        for t in &col.tracks {
            if !seen.contains(&t.id) {
                seen.push(t.id.clone());
                recs.push(t.clone());
            }
        }
        let title = if col.title.is_empty() { format!("Radio de {}", seed.title) } else { col.title.clone() };
        self.ai_session = Some(AiSession {
            id: col.id.clone(),
            kind: AiSessionKind::Radio,
            title: title.clone(),
            batch: col.batch.max(0),
            seen_ids: seen,
            fetching: false,
            done: false,
            for_remote: remote.clone(),
            message: col.message.clone(),
        });
        if remote.is_some() {
            let mut full = Vec::with_capacity(1 + recs.len());
            full.push(seed);
            full.extend(recs);
            let play = self.remote_play_queue(full, 0, false);
            return Task::batch([play, self.toast(format!("Radio iniciada: {title}"))]);
        }
        // Local: si ya suena la semilla, conserva su posición y sustituye solo lo pendiente.
        if self.queue.current().is_some_and(|t| t.id == seed.id) && self.engine_loaded {
            self.queue.clear_upcoming();
            self.queue.append(recs);
            self.bump_local_rev();
            self.publish_local_state(true);
            self.sync_preload();
            self.save_queue();
            return self.toast(format!("Radio lista: {title}"));
        }
        let mut full = Vec::with_capacity(1 + recs.len());
        full.push(seed);
        full.extend(recs);
        self.auto_skips = 0;
        self.continuation_for = None;
        self.queue.set(full, 0);
        self.bump_local_rev();
        let play = self.play_current(0.0, false);
        Task::batch([play, self.toast(format!("Radio iniciada: {title}"))])
    }

    // ---- DJ Lua

    fn submit_dj_lua(&mut self) -> Task<Message> {
        let (Some(api), Some(uid)) = (self.api(), self.user_id()) else { return Task::none() };
        let Some(Modal::DjLua { prompt, seed, busy, status, error }) = &mut self.modal else {
            return Task::none();
        };
        if *busy {
            return Task::none();
        }
        let cleaned = prompt.trim().to_string();
        if cleaned.is_empty() {
            *error = Some("Cuéntale a DJ Lua qué te apetece escuchar".into());
            return Task::none();
        }
        *busy = true;
        *error = None;
        *status = Some("Lua está preparando tu selección…".into());
        let seed = seed.clone();
        let remote = self.connect.selected.clone();
        let mut exclude: Vec<String> = self.queue.items.iter().rev().take(160).map(|t| t.id.clone()).collect();
        for r in self.history.recent.iter().take(40) {
            if !exclude.contains(&r.track.id) {
                exclude.push(r.track.id.clone());
            }
        }
        self.ai_seq += 1;
        let seq = self.ai_seq;
        let req_id = store::new_uuid();
        let generation = self.generation;
        Task::perform(
            async move { api.start_dj(&uid, &req_id, &cleaned, seed.as_ref(), &exclude).await },
            move |r| Message::DjStarted(generation, seq, remote.clone(), r),
        )
    }

    fn schedule_dj_poll(&self, seq: u64, id: String, remote: Option<String>, attempt: u32) -> Task<Message> {
        let Some(api) = self.api() else { return Task::none() };
        let generation = self.generation;
        let wait_ms = (450 + (attempt as u64) * 150).min(1500);
        let id2 = id.clone();
        Task::perform(
            async move {
                tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                api.get_dj(&id).await
            },
            move |r| Message::DjPolled(generation, seq, id2.clone(), remote.clone(), attempt, r),
        )
    }

    fn handle_dj_update(&mut self, seq: u64, remote: Option<String>, attempt: u32, col: AiCollection) -> Task<Message> {
        let has_tracks = col.batch >= 0 && !col.tracks.is_empty();
        if !has_tracks && !matches!(col.status.as_str(), "failed" | "limited") {
            if attempt >= 200 {
                if let Some(Modal::DjLua { busy, status, error, .. }) = &mut self.modal {
                    *busy = false;
                    *status = None;
                    *error = Some("Lua sigue preparándolo en segundo plano; vuelve a intentarlo en un momento".into());
                }
                return Task::none();
            }
            return self.schedule_dj_poll(seq, col.id, remote, attempt + 1);
        }
        if col.status == "limited" && !has_tracks {
            if let Some(Modal::DjLua { busy, status, error, .. }) = &mut self.modal {
                *busy = false;
                *status = None;
                *error = Some("Se ha alcanzado el límite diario de IA".into());
            }
            return Task::none();
        }
        if !has_tracks {
            let msg = col.error.unwrap_or_else(|| "Lua no pudo preparar la selección".into());
            if let Some(Modal::DjLua { busy, status, error, .. }) = &mut self.modal {
                *busy = false;
                *status = None;
                *error = Some(msg);
            }
            return Task::none();
        }

        // Primera tanda lista: se reproduce al instante (aunque `nextStatus == "queued"` siga ampliando).
        self.last_dj = Some(col.clone());
        let expanding = col.next_status.as_deref() == Some("queued");
        if let Some(Modal::DjLua { busy, status, error, .. }) = &mut self.modal {
            *busy = false;
            *error = None;
            *status = Some(
                col.message
                    .clone()
                    .unwrap_or_else(|| format!("Sonando «{}» ({} canciones)", col.title, col.tracks.len())),
            );
        }
        if self.connect.selected != remote {
            return Task::none();
        }
        let seen: Vec<String> = col.tracks.iter().map(|t| t.id.clone()).collect();
        let next_batch = col.batch.max(0) + 1;
        let id = col.id.clone();
        let title = if col.title.is_empty() { "Selección de DJ Lua".into() } else { col.title.clone() };
        self.ai_session = Some(AiSession {
            id: id.clone(),
            kind: AiSessionKind::Dj,
            title: title.clone(),
            batch: col.batch.max(0),
            seen_ids: seen,
            fetching: expanding,
            done: false,
            for_remote: remote.clone(),
            message: col.message.clone(),
        });
        let play_task = if remote.is_some() {
            self.remote_play_queue(col.tracks.clone(), 0, false)
        } else {
            self.auto_skips = 0;
            self.continuation_for = None;
            self.queue.set(col.tracks.clone(), 0);
            self.bump_local_rev();
            self.play_current(0.0, false)
        };
        let expand_task = if expanding {
            self.schedule_ai_next_poll(id, AiSessionKind::Dj, next_batch, 0)
        } else {
            Task::none()
        };
        Task::batch([play_task, expand_task, self.toast(format!("DJ Lua: {title}"))])
    }

    // ---- Continuación por tandas (Radios IA y DJ Lua, local y remoto Connect)

    fn maybe_continue_ai(&mut self) -> Task<Message> {
        let Some(sess) = self.ai_session.clone() else { return Task::none() };
        if sess.fetching || sess.done || sess.batch >= 7 {
            return Task::none();
        }
        if sess.for_remote != self.connect.selected {
            return Task::none();
        }
        let (items, idx_opt) = self.shown_queue();
        let idx = idx_opt.unwrap_or(0);
        let remaining = items.len().saturating_sub(idx + 1);
        let threshold = if sess.for_remote.is_some() { 5 } else { 3 };
        if remaining > threshold {
            return Task::none();
        }
        if sess.for_remote.is_none() && self.queue.repeat != Repeat::Off {
            return Task::none();
        }
        let (Some(api), Some(uid)) = (self.api(), self.user_id()) else { return Task::none() };
        let next_batch = sess.batch + 1;
        let mut exclude = sess.seen_ids.clone();
        for t in items.iter().rev().take(200) {
            if !exclude.contains(&t.id) {
                exclude.push(t.id.clone());
            }
        }
        exclude.truncate(500);
        if let Some(s) = &mut self.ai_session {
            s.fetching = true;
        }
        let id = sess.id.clone();
        let id2 = id.clone();
        let kind = sess.kind;
        let generation = self.generation;
        Task::perform(
            async move {
                match kind {
                    AiSessionKind::Radio => api.next_radio(&id, &uid, next_batch, &exclude).await,
                    AiSessionKind::Dj => api.next_dj(&id, &uid, next_batch, &exclude).await,
                }
            },
            move |r| Message::AiNextStarted(generation, id2.clone(), kind, next_batch, r),
        )
    }

    fn schedule_ai_next_poll(&self, id: String, kind: AiSessionKind, target_batch: i32, attempt: u32) -> Task<Message> {
        let Some(api) = self.api() else { return Task::none() };
        let generation = self.generation;
        let wait_ms = (800 + (attempt as u64) * 250).min(2000);
        let id2 = id.clone();
        Task::perform(
            async move {
                tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                match kind {
                    AiSessionKind::Radio => api.get_radio(&id).await,
                    AiSessionKind::Dj => api.get_dj(&id).await,
                }
            },
            move |r| Message::AiNextPolled(generation, id2.clone(), kind, target_batch, attempt, r),
        )
    }

    fn apply_ai_next_batch(&mut self, col: AiCollection) -> Task<Message> {
        let Some(sess) = &mut self.ai_session else { return Task::none() };
        if sess.id != col.id {
            return Task::none();
        }
        sess.fetching = false;
        sess.batch = sess.batch.max(col.batch);
        if sess.batch >= 7 {
            sess.done = true;
        }
        let mut new_tracks = Vec::new();
        for t in &col.tracks {
            if !sess.seen_ids.contains(&t.id) {
                sess.seen_ids.push(t.id.clone());
                new_tracks.push(t.clone());
            }
        }
        let for_remote = sess.for_remote.clone();
        if self.last_dj.as_ref().is_some_and(|d| d.id == col.id) {
            self.last_dj = Some(col.clone());
        }
        if new_tracks.is_empty() || for_remote != self.connect.selected {
            return Task::none();
        }
        if for_remote.is_some() {
            let mut tasks = Vec::new();
            for t in new_tracks {
                tasks.push(self.queue_edit(
                    serde_json::json!({"operation":"append","track":connect::track_json(&t)}),
                    EditKind::Structural,
                    false,
                ));
            }
            return Task::batch(tasks);
        }
        self.queue.append(new_tracks);
        self.bump_local_rev();
        self.publish_local_state(true);
        self.sync_preload();
        self.save_queue();
        Task::none()
    }

    fn schedule_ai_playlist_poll(&self, id: String, kind: Option<String>, wait_ms: u64) -> Task<Message> {
        let Some(api) = self.api() else { return Task::none() };
        let generation = self.generation;
        let id2 = id.clone();
        let is_radio = kind.as_deref() == Some("radio");
        Task::perform(
            async move {
                tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                if is_radio { api.get_radio(&id).await } else { api.get_dj(&id).await }
            },
            move |r| Message::AiPlaylistPolled(generation, id2.clone(), r),
        )
    }

    // ---- Edición de cola o playlist con DJ Lua (`POST /dj/edit`)

    fn submit_dj_edit(&mut self) -> Task<Message> {
        let (Some(api), Some(uid)) = (self.api(), self.user_id()) else { return Task::none() };
        let queue_upcoming = {
            let start = self.queue.index.map_or(0, |i| i + 1);
            if start < self.queue.items.len() {
                self.queue.items[start..].to_vec()
            } else {
                self.queue.items.clone()
            }
        };
        let Some(Modal::DjEdit { target, prompt, busy, status, error }) = &mut self.modal else {
            return Task::none();
        };
        if *busy {
            return Task::none();
        }
        let cleaned = prompt.trim().to_string();
        if cleaned.is_empty() {
            *error = Some("Describe qué cambio quieres hacer (ej. «quita las más lentas»)".into());
            return Task::none();
        }
        let tracks = match target {
            DjEditTarget::LocalQueue => queue_upcoming,
            DjEditTarget::UserPlaylist { original, .. } => original.clone(),
        };
        if tracks.is_empty() {
            *error = Some("No hay canciones pendientes que editar".into());
            return Task::none();
        }
        *busy = true;
        *error = None;
        *status = Some("Lua está reorganizando las canciones…".into());
        self.ai_seq += 1;
        let seq = self.ai_seq;
        let req_id = store::new_uuid();
        let generation = self.generation;
        Task::perform(
            async move { api.edit_dj(&uid, &req_id, &cleaned, &tracks).await },
            move |r| Message::DjEditStarted(generation, seq, r),
        )
    }

    fn handle_dj_edit_update(&mut self, seq: u64, attempt: u32, col: AiCollection) -> Task<Message> {
        if col.status == "queued" || (col.batch < 0 && col.tracks.is_empty() && col.status != "failed" && col.status != "limited") {
            if attempt >= 160 {
                if let Some(Modal::DjEdit { busy, status, error, .. }) = &mut self.modal {
                    *busy = false;
                    *status = None;
                    *error = Some("Tiempo de espera agotado".into());
                }
                return Task::none();
            }
            let Some(api) = self.api() else { return Task::none() };
            let generation = self.generation;
            let id = col.id.clone();
            let id2 = id.clone();
            return Task::perform(
                async move {
                    tokio::time::sleep(Duration::from_millis(600)).await;
                    api.get_dj(&id).await
                },
                move |r| Message::DjEditPolled(generation, seq, id2.clone(), attempt + 1, r),
            );
        }
        if col.status == "limited" || col.status == "failed" || col.tracks.is_empty() {
            let msg = col.error.unwrap_or_else(|| "Lua no pudo aplicar la edición".into());
            if let Some(Modal::DjEdit { busy, status, error, .. }) = &mut self.modal {
                *busy = false;
                *status = None;
                *error = Some(msg);
            }
            return Task::none();
        }
        let Some(Modal::DjEdit { target, .. }) = self.modal.clone() else { return Task::none() };
        match target {
            DjEditTarget::LocalQueue => {
                self.modal = None;
                let tail_start = self.queue.index.map_or(0, |i| i + 1);
                let tail_rest: Vec<Track> = if self.queue.items.len() > tail_start + 150 {
                    self.queue.items[tail_start + 150..].to_vec()
                } else {
                    Vec::new()
                };
                self.queue.clear_upcoming();
                let mut combined = col.tracks;
                combined.extend(tail_rest);
                self.queue.append(combined);
                self.bump_local_rev();
                self.publish_local_state(true);
                self.sync_preload();
                self.save_queue();
                let msg = col.message.unwrap_or_else(|| "Cola editada con DJ Lua".into());
                self.toast(msg)
            }
            DjEditTarget::UserPlaylist { id, rev, original, .. } => {
                let Some(api) = self.api() else { return Task::none() };
                let generation = self.generation;
                let edited = col.tracks;
                let tail: Vec<Track> = if original.len() > 150 { original[150..].to_vec() } else { Vec::new() };
                let mut desired = edited;
                desired.extend(tail);
                // Deduplica conservando orden (las playlists propias no admiten duplicados).
                let mut final_tracks: Vec<Track> = Vec::new();
                for t in desired {
                    if !final_tracks.iter().any(|x| x.id == t.id) {
                        final_tracks.push(t);
                    }
                }
                let id2 = id.clone();
                Task::perform(
                    async move {
                        let orig_ids: Vec<String> = original.iter().map(|t| t.id.clone()).collect();
                        let want_ids: Vec<String> = final_tracks.iter().map(|t| t.id.clone()).collect();
                        for oid in &orig_ids {
                            if !want_ids.contains(oid) {
                                api.remove_from_playlist(&id, oid).await?;
                            }
                        }
                        let to_add: Vec<Track> = final_tracks
                            .iter()
                            .filter(|t| !orig_ids.contains(&t.id))
                            .cloned()
                            .collect();
                        if !to_add.is_empty() {
                            api.add_to_playlist(&id, &to_add).await?;
                        }
                        let fresh = api.user_playlist(&id).await?;
                        let current_ids: Vec<String> = fresh.playlist.tracks.iter().map(|s| s.track.id.clone()).collect();
                        let ordered: Vec<String> = want_ids.into_iter().filter(|w| current_ids.contains(w)).collect();
                        if ordered.len() == current_ids.len() && ordered != current_ids {
                            api.reorder_playlist(&id, &ordered, fresh.rev.max(rev)).await?;
                        }
                        Ok(())
                    },
                    move |r| Message::DjEditApplied(generation, id2.clone(), r),
                )
            }
        }
    }

    // ---- Importación de playlist pública de Spotify

    fn submit_spotify_import(&mut self) -> Task<Message> {
        let (Some(api), Some(uid)) = (self.api(), self.user_id()) else { return Task::none() };
        let Some(Modal::SpotifyImport { url, busy, job, error }) = &mut self.modal else {
            return Task::none();
        };
        if *busy {
            return Task::none();
        }
        let cleaned = url.trim().to_string();
        if !cleaned.starts_with("https://open.spotify.com/") {
            *error = Some("Pega un enlace público de playlist de https://open.spotify.com/…".into());
            return Task::none();
        }
        *busy = true;
        *job = None;
        *error = None;
        self.ai_seq += 1;
        let seq = self.ai_seq;
        let generation = self.generation;
        Task::perform(async move { api.start_spotify_import(&cleaned, &uid).await }, move |r| {
            Message::SpotifyImportStarted(generation, seq, r)
        })
    }

    fn schedule_spotify_import_poll(&self, seq: u64, id: String, attempt: u32) -> Task<Message> {
        let Some(api) = self.api() else { return Task::none() };
        let generation = self.generation;
        let id2 = id.clone();
        Task::perform(
            async move {
                tokio::time::sleep(Duration::from_millis(1600)).await;
                api.get_spotify_import(&id).await
            },
            move |r| Message::SpotifyImportPolled(generation, seq, id2.clone(), attempt, r),
        )
    }

    fn handle_spotify_import_update(&mut self, seq: u64, attempt: u32, job: SpotifyImportJob) -> Task<Message> {
        let id = job.id.clone();
        let pending = matches!(job.status.as_str(), "queued" | "preparing");
        let failed = job.status == "failed";
        let err = job.error.clone();
        if let Some(Modal::SpotifyImport { busy, job: slot, error, .. }) = &mut self.modal {
            *slot = Some(job);
            if failed {
                *busy = false;
                *error = Some(err.unwrap_or_else(|| "No se pudo importar la playlist de Spotify".into()));
                return Task::none();
            }
            if !pending {
                *busy = false;
                return Task::none();
            }
        } else {
            return Task::none();
        }
        if attempt >= 120 {
            if let Some(Modal::SpotifyImport { busy, error, .. }) = &mut self.modal {
                *busy = false;
                *error = Some("Tiempo de espera agotado al preparar la playlist".into());
            }
            return Task::none();
        }
        self.schedule_spotify_import_poll(seq, id, attempt + 1)
    }

    fn sync_window_state(&self) -> Task<Message> {
        window::latest().then(|id| match id {
            Some(id) => Task::batch([
                window::is_maximized(id).map(Message::WindowMaximized),
                window::mode(id).map(Message::WindowMode),
            ]),
            None => Task::none(),
        })
    }

    fn toggle_maximize_window(&mut self) -> Task<Message> {
        #[cfg(target_os = "macos")]
        {
            crate::macos_window::toggle_zoom_async();
            Task::none()
        }
        #[cfg(not(target_os = "macos"))]
        {
            if self.window_fullscreen {
                self.window_fullscreen = false;
                return window::latest().then(|id| match id {
                    Some(id) => Task::batch([
                        window::set_mode(id, window::Mode::Windowed),
                        window::is_maximized(id).map(Message::WindowMaximized),
                    ]),
                    None => Task::none(),
                });
            }
            window::latest().then(|id| match id {
                Some(id) => Task::batch([
                    window::toggle_maximize(id),
                    window::is_maximized(id).map(Message::WindowMaximized),
                ]),
                None => Task::none(),
            })
        }
    }

    fn handle_escape(&mut self) -> Task<Message> {
        if self.menu.take().is_some() {
            return Task::none();
        }
        if self.modal.take().is_some() {
            return Task::none();
        }
        if self.now_playing {
            self.set_now_playing(false);
            self.lyric_heights.clear();
            return Task::none();
        }
        if self.window_fullscreen {
            return self.update(Message::ToggleFullscreen);
        }
        Task::none()
    }

    fn handle_key(&mut self, key: Key, m: keyboard::Modifiers) -> Task<Message> {
        if key == Key::Named(Named::Tab) && !m.command() && !m.control() && !m.alt() {
            return if m.shift() {
                operation::focus_previous()
            } else {
                operation::focus_next()
            };
        }
        // Atajos globales de ventana del sistema operativo (funcionan también en Login).
        match key.as_ref() {
            Key::Named(Named::F11) => return self.update(Message::ToggleFullscreen),
            Key::Character("f" | "F") if cfg!(target_os = "macos") && m.command() && m.control() => {
                return self.update(Message::ToggleFullscreen);
            }
            Key::Character("m" | "M") if cfg!(target_os = "macos") && m.command() && !m.shift() && !m.alt() => {
                return self.update(Message::MinimizeWindow);
            }
            Key::Character("w" | "W") if cfg!(target_os = "macos") && m.command() => {
                return self.update(Message::CloseRequested);
            }
            Key::Character("q" | "Q") if !cfg!(target_os = "macos") && m.control() => {
                return self.update(Message::CloseRequested);
            }
            _ => {}
        }
        if self.session.is_none() {
            return Task::none();
        }
        let cmd = m.command();
        match key.as_ref() {
            Key::Named(Named::Escape) => self.handle_escape(),
            Key::Named(Named::Space) if !cmd => self.update(Message::TogglePlay),
            Key::Named(Named::ArrowRight) if cmd => self.update(Message::Next),
            Key::Named(Named::ArrowLeft) if cmd => self.update(Message::Previous),
            Key::Named(Named::ArrowRight) if !cmd => self.update(Message::SeekBy(10.0)),
            Key::Named(Named::ArrowLeft) if !cmd => self.update(Message::SeekBy(-10.0)),
            Key::Named(Named::ArrowUp) if cmd => self.update(Message::Volume(self.volume + 0.05)),
            Key::Named(Named::ArrowDown) if cmd => self.update(Message::Volume(self.volume - 0.05)),
            Key::Character("f" | "k") if cmd => self.update(Message::FocusSearch),
            Key::Character("[") if cmd => self.update(Message::Back),
            Key::Character("]") if cmd => self.update(Message::Forward),
            Key::Character("l") if cmd => self.update(Message::TogglePanel(SidePanel::Lyrics)),
            Key::Character("u") if cmd => self.update(Message::TogglePanel(SidePanel::Queue)),
            Key::Character("b") if cmd => self.update(Message::ToggleSidebar),
            Key::Character("m") if !cmd => self.update(Message::ToggleMute),
            Key::Character("s") if !cmd => self.update(Message::ToggleShuffle),
            Key::Character("r") if !cmd => self.update(Message::CycleRepeat),
            Key::Character("n") if !cmd && self.shown().is_some() => self.update(Message::ToggleNowPlaying),
            _ => Task::none(),
        }
    }
}

#[cfg(target_os = "windows")]
static MEDIA_TX: std::sync::OnceLock<UnboundedSender<MediaEvent>> = std::sync::OnceLock::new();

/// Descarga los datos de una página.
async fn fetch_page(api: Api, route: Route, offset: u64) -> ApiResult<PageData> {
    Ok(match route {
        Route::Home => PageData::Home(api.home().await?),
        Route::Daily => PageData::Editorial(api.daily().await?),
        Route::Discovery => PageData::Editorial(api.discovery().await?),
        Route::Albums => {
            let p = api.albums(offset).await?;
            PageData::Albums(p.items, p.total)
        }
        Route::Artists => {
            let p = api.artists(offset).await?;
            PageData::Artists(p.items, p.total)
        }
        Route::Tracks => {
            let p = api.tracks(offset).await?;
            PageData::Tracks(p.items, p.total)
        }
        Route::Album(id) => PageData::Album(api.album(&id).await?),
        Route::Artist(id) => PageData::Artist(api.artist(&id).await?),
        Route::ArtistTracks(id, name) => PageData::ArtistTracks(name, api.artist_tracks(&id).await?),
        Route::Playlist(id) => PageData::Playlist(api.playlist(&id).await?),
        Route::UserPlaylist(id) => {
            let reply = api.user_playlist(&id).await?;
            PageData::UserPlaylist(reply.playlist, reply.rev)
        }
        Route::Search
        | Route::Favorites
        | Route::Playlists
        | Route::Downloads
        | Route::Recent
        | Route::Top
        | Route::Community
        | Route::Settings => PageData::Loading,
    })
}

pub fn run() -> iced::Result {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,symphonia_core=error,symphonia_bundle_mp3=error,iced_winit=error")).init();
    iced::application(App::boot, App::update, App::view)
        .title(App::title)
        .theme(App::theme)
        .subscription(App::subscription)
        .font(include_bytes!("../assets/fonts/Inter-Regular.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/Inter-Medium.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/Inter-SemiBold.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/Inter-Bold.ttf").as_slice())
        .default_font(ui::theme::FONT)
        .antialiasing(true)
        .exit_on_close_request(false)
        .window(window_settings())
        .run()
}

fn window_settings() -> window::Settings {
    let icon = image::load_from_memory(include_bytes!("../assets/logo.png")).ok().and_then(|img| {
        let img = img.into_rgba8();
        let (w, h) = img.dimensions();
        window::icon::from_rgba(img.into_raw(), w, h).ok()
    });
    window::Settings {
        size: Size::new(1280.0, 820.0),
        min_size: Some(Size::new(980.0, 620.0)),
        // En macOS conservamos los semáforos nativos sobre la barra integrada;
        // en Windows y Linux usamos marco sin bordes con botones de SO integrados.
        decorations: cfg!(target_os = "macos"),
        icon,
        #[cfg(target_os = "macos")]
        platform_specific: window::settings::PlatformSpecific {
            title_hidden: true,
            titlebar_transparent: true,
            fullsize_content_view: true,
        },
        ..Default::default()
    }
}
