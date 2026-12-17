//! Arnés de pruebas extremo a extremo (feature `e2e`). Conduce la app real con un
//! guion JSON, comprueba su estado y guarda capturas de la ventana. Con esta feature
//! el motor de audio está siempre en silencio.

use crate::app::{App, ListRef, Message, PageData, Route, SidePanel};
use crate::store::ThemeChoice;
use iced::{Task, window};
use serde::Deserialize;
use std::time::Duration;

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Step {
    Login { server: String, user: String, pass: String },
    Go { route: String },
    OpenAlbum { title: String },
    OpenArtist { name: String },
    OpenUserPlaylist { name: String },
    Search { q: String },
    PlayAt { index: usize, #[serde(default)] search: bool },
    PlayAll,
    Toggle,
    Next,
    Prev,
    Shuffle,
    Repeat,
    Seek { secs: f64 },
    Panel { which: String },
    NowPlaying,
    NpLyrics { on: bool },
    Theme { mode: String },
    Quality { value: String },
    Favorite { index: usize },
    SaveAlbum,
    FollowArtist,
    NewPlaylist { name: String },
    AddToPlaylist { name: String, index: usize },
    MovePlaylistTrack { index: usize, up: bool },
    RemovePlaylistTrack { index: usize },
    DeletePlaylist { name: String },
    Enqueue { index: usize },
    PlayNext { index: usize },
    Hover { index: usize },
    OpenMenu { index: usize },
    MenuAdd,
    CloseMenu,
    Logout,
    Resize { w: f32, h: f32 },
    Autoplay { on: bool },
    ChangePassword { current: String, new: String, confirm: String },
    ExpectModalError { contains: String },
    ExpectUpcomingAtLeast { n: usize },
    ExpectUpcoming { n: usize },
    ClearUpcoming,
    DownloadPage,
    PinFavorites,
    PlayPinned,
    JoinJam,
    CreateJam { both:bool },
    LeaveJam,
    ExpectJam { owner:bool,audible:bool,controls:bool },
    RemoveDownloadAt { index: usize },
    ExpectDownloads { n: usize },
    ExpectCanDownload { yes: bool },
    GoOffline,
    SelectDevice { name: String },
    SelectLocal,
    Transfer,
    OpenDevices,
    ExpectDevices { n: usize },
    ExpectRemote { title: String, playing: bool },
    ExpectRemotePositionBetween { min: f64, max: f64 },
    ExpectRemoteQueue { titles: Vec<String> },
    ExpectRemoteVolume { value: f32 },
    ExpectRemoteShuffle { value: bool },
    ExpectRemoteRepeat { value: String },
    ExpectOutputLocal { yes: bool },
    ExpectToastContains { text: String },
    Volume { value: f32 },
    Mute,
    QueueJump { index: usize },
    QueueRemove { index: usize },
    QueueMove { from: usize, to: usize },
    Wait { ms: u64 },
    Shot { name: String },
    ExpectPlaying { title: String },
    ExpectPaused { paused: bool },
    ExpectPositionBetween { min: f64, max: f64 },
    ExpectFavorites { n: usize },
    ExpectPlaylists { n: usize },
    ExpectPlaylistOrder { titles: Vec<String> },
    ExpectFollowing { n: usize },
    ExpectSavedAlbums { n: usize },
    ExpectQueue { titles: Vec<String> },
    ExpectLyrics { state: String },
    ExpectInfo { codec: String },
    ExpectLoggedIn { yes: bool },
    ExpectSearchTracks { min: usize },
    ExpectPage { kind: String, min_items: usize },
    Quit,
}

#[derive(Default)]
pub struct Runner {
    steps: Vec<Step>,
    next: usize,
    failures: u32,
    shots_dir: String,
}

impl Runner {
    pub fn from_env() -> Runner {
        let Ok(path) = std::env::var("DUOMUSIC_E2E") else { return Runner::default() };
        let raw = std::fs::read_to_string(&path).expect("guion e2e");
        let steps: Vec<Step> = serde_json::from_str(&raw).expect("guion e2e válido");
        let shots_dir = std::env::var("DUOMUSIC_E2E_SHOTS").unwrap_or_else(|_| ".".into());
        Runner { steps, next: 0, failures: 0, shots_dir }
    }
}

pub fn start(r: &Runner) -> Task<Message> {
    match r.steps.first().cloned() {
        Some(step) => Task::perform(tokio::time::sleep(Duration::from_millis(600)), move |_| Message::E2e(step.clone())),
        None => Task::none(),
    }
}

fn schedule_next(app: &mut App, delay: u64) -> Task<Message> {
    app.e2e.next += 1;
    match app.e2e.steps.get(app.e2e.next).cloned() {
        Some(step) => Task::perform(tokio::time::sleep(Duration::from_millis(delay)), move |_| Message::E2e(step.clone())),
        None => finish(app),
    }
}

fn finish(app: &App) -> ! {
    if app.e2e.failures > 0 {
        println!("E2E FALLOS: {}", app.e2e.failures);
        std::process::exit(1);
    }
    println!("E2E OK: {} pasos", app.e2e.steps.len());
    std::process::exit(0);
}

fn check(app: &mut App, ok: bool, what: String) {
    if ok {
        println!("ok   {what}");
    } else {
        println!("FAIL {what}");
        app.e2e.failures += 1;
    }
}

fn route_of(name: &str) -> Route {
    match name {
        "home" => Route::Home,
        "search" => Route::Search,
        "favorites" => Route::Favorites,
        "albums" => Route::Albums,
        "artists" => Route::Artists,
        "tracks" => Route::Tracks,
        "playlists" => Route::Playlists,
        "daily" => Route::Daily,
        "discovery" => Route::Discovery,
        "downloads" => Route::Downloads,
        "recent" => Route::Recent,
        "top" => Route::Top,
        "settings" => Route::Settings,
        other => panic!("ruta desconocida: {other}"),
    }
}

fn quality_of(v: &str) -> &'static str {
    match v {
        "original" => "original",
        "320" => "320",
        "192" => "192",
        "128" => "128",
        other => panic!("calidad desconocida: {other}"),
    }
}

fn album_id(app: &App, title: &str) -> Option<String> {
    app.pages.values().find_map(|d| match d {
        PageData::Albums(items, _) => items.iter().find(|a| a.title == title).map(|a| a.id.clone()),
        _ => None,
    })
}

fn artist_id(app: &App, name: &str) -> Option<String> {
    app.pages.values().find_map(|d| match d {
        PageData::Artists(items, _) => items.iter().find(|a| a.name == name).map(|a| a.id.clone()),
        _ => None,
    })
}

fn user_playlist_id(app: &App, name: &str) -> Option<String> {
    app.library.playlists.iter().find(|p| p.name == name).map(|p| p.id.clone())
}

pub fn handle(app: &mut App, step: Step) -> Task<Message> {
    match &step {
        Step::Login{..}|Step::ChangePassword{..}=>println!("---- account action"),
        _=>println!("---- {step:?}")
    }
    let mut delay = 200;
    let action: Task<Message> = match step {
        Step::Login { server, user, pass } => {
            let a = app.update(Message::LoginServer(server));
            let b = app.update(Message::LoginUser(user));
            let c = app.update(Message::LoginPass(pass));
            delay = 900;
            Task::batch([a, b, c, app.update(Message::LoginSubmit)])
        }
        Step::Go { route } => {
            delay = 500;
            app.update(Message::Go(route_of(&route)))
        }
        Step::OpenAlbum { title } => {
            delay = 500;
            let id = album_id(app, &title).unwrap_or_else(|| panic!("álbum no cargado: {title}"));
            app.update(Message::Go(Route::Album(id)))
        }
        Step::OpenArtist { name } => {
            delay = 500;
            let id = artist_id(app, &name).unwrap_or_else(|| panic!("artista no cargado: {name}"));
            app.update(Message::Go(Route::Artist(id)))
        }
        Step::OpenUserPlaylist { name } => {
            delay = 500;
            let id = user_playlist_id(app, &name).unwrap_or_else(|| panic!("playlist no cargada: {name}"));
            app.update(Message::Go(Route::UserPlaylist(id)))
        }
        Step::Search { q } => {
            delay = 700;
            app.update(Message::SearchInput(q))
        }
        Step::PlayAt { index, search } => {
            delay = 900;
            app.update(Message::PlayAt(if search { ListRef::Search } else { ListRef::Page }, index))
        }
        Step::PlayAll => {
            delay = 900;
            app.update(Message::PlayAll { shuffle: false })
        }
        Step::Toggle => app.update(Message::TogglePlay),
        Step::Next => {
            delay = 900;
            app.update(Message::Next)
        }
        Step::Prev => {
            delay = 900;
            app.update(Message::Previous)
        }
        Step::Shuffle => app.update(Message::ToggleShuffle),
        Step::Repeat => app.update(Message::CycleRepeat),
        Step::Seek { secs } => {
            delay = 500;
            app.update(Message::SeekTo(secs))
        }
        Step::Panel { which } => {
            let p = if which == "lyrics" { SidePanel::Lyrics } else { SidePanel::Queue };
            delay = 400;
            app.update(Message::TogglePanel(p))
        }
        Step::NowPlaying => {
            delay = 700;
            app.update(Message::ToggleNowPlaying)
        }
        Step::NpLyrics { on } => {
            delay = 400;
            app.update(Message::SetNpLyrics(on))
        }
        Step::Theme { mode } => app.update(Message::SetTheme(match mode.as_str() {
            "dark" => ThemeChoice::Dark,
            "light" => ThemeChoice::Light,
            _ => ThemeChoice::System,
        })),
        Step::Quality { value } => app.update(Message::SetQuality(quality_of(&value))),
        Step::Favorite { index } => {
            delay = 500;
            app.update(Message::ToggleFavoriteAt(ListRef::Page, index))
        }
        Step::SaveAlbum => {
            delay = 700;
            match &app.route {
                Route::Album(id) => {
                    let id = id.clone();
                    app.update(Message::ToggleSaveAlbum(id))
                }
                other => panic!("no estamos en un álbum: {other:?}"),
            }
        }
        Step::FollowArtist => {
            delay = 700;
            match app.pages.get(&app.route) {
                Some(PageData::Artist(a)) => {
                    let artist = a.artist.clone();
                    app.update(Message::ToggleFollow(artist))
                }
                other => panic!("no estamos en un artista: {other:?}"),
            }
        }
        Step::NewPlaylist { name } => {
            delay = 800;
            let a = app.update(Message::NewPlaylistOpen(Vec::new()));
            let b = app.update(Message::ModalInput(name));
            Task::batch([a, b, app.update(Message::ModalSubmit)])
        }
        Step::AddToPlaylist { name, index } => {
            delay = 700;
            let id = user_playlist_id(app, &name).unwrap_or_else(|| panic!("playlist no cargada: {name}"));
            let track = app.page_tracks().get(index).cloned().expect("pista");
            app.update(Message::AddToPlaylist(id, vec![track]))
        }
        Step::MovePlaylistTrack { index, up } => {
            delay = 700;
            match &app.route {
                Route::UserPlaylist(id) => {
                    let id = id.clone();
                    app.update(Message::MoveInPlaylist(id, index, up))
                }
                other => panic!("no estamos en una playlist propia: {other:?}"),
            }
        }
        Step::RemovePlaylistTrack { index } => {
            delay = 700;
            let track = app.page_tracks().get(index).cloned().expect("pista");
            match &app.route {
                Route::UserPlaylist(id) => {
                    let id = id.clone();
                    app.update(Message::RemoveFromPlaylist(id, track.id))
                }
                other => panic!("no estamos en una playlist propia: {other:?}"),
            }
        }
        Step::DeletePlaylist { name } => {
            delay = 800;
            let id = user_playlist_id(app, &name).unwrap_or_else(|| panic!("playlist no cargada: {name}"));
            let a = app.update(Message::DeleteOpen(id, name));
            Task::batch([a, app.update(Message::ModalSubmit)])
        }
        Step::Enqueue { index } => app.update(Message::EnqueueAt(ListRef::Page, index)),
        Step::PlayNext { index } => app.update(Message::PlayNextAt(ListRef::Page, index)),
        Step::Hover { index } => app.update(Message::HoverRow(Some((ListRef::Page, index)))),
        Step::OpenMenu { index } => {
            let t = app.update(Message::OpenMenu(ListRef::Page, index));
            if let Some(m) = &mut app.menu {
                m.pos = iced::Point::new(640.0, 300.0);
            }
            t
        }
        Step::MenuAdd => app.update(Message::MenuAddToPlaylist),
        Step::CloseMenu => app.update(Message::CloseMenu),
        Step::Logout => {
            delay = 700;
            app.update(Message::Logout)
        }
        Step::Resize { w, h } => {
            delay = 500;
            window::latest().then(move |id| match id {
                Some(id) => window::resize(id, iced::Size::new(w, h)),
                None => Task::none(),
            })
        }
        Step::Autoplay { on } => app.update(Message::SetAutoplay(on)),
        Step::ClearUpcoming => app.update(Message::QueueClearUpcoming),
        Step::ChangePassword { current, new, confirm } => {
            use crate::app::PasswordField as F;
            delay = 900;
            let a = app.update(Message::PasswordOpen);
            let _ = app.update(Message::PasswordField(F::Current, current));
            let _ = app.update(Message::PasswordField(F::New, new));
            let _ = app.update(Message::PasswordField(F::Confirm, confirm));
            Task::batch([a, app.update(Message::ModalSubmit)])
        }
        Step::ExpectModalError { contains } => {
            let have = match &app.modal {
                Some(crate::app::Modal::ChangePassword { error, .. }) => error.clone().unwrap_or_default(),
                _ => "<sin modal>".to_string(),
            };
            check(app, have.contains(&contains), format!("error de modal contiene «{contains}» (actual «{have}»)"));
            app.modal = None;
            Task::none()
        }
        Step::ExpectUpcomingAtLeast { n } => {
            let have = app.queue.items.len().saturating_sub(app.queue.index.unwrap_or(0) + 1);
            check(app, have >= n, format!("al menos {n} pendientes (actual {have})"));
            Task::none()
        }
        Step::ExpectUpcoming { n } => {
            let have = app.queue.items.len().saturating_sub(app.queue.index.unwrap_or(0) + 1);
            check(app, have == n, format!("{n} pendientes (actual {have})"));
            Task::none()
        }
        Step::DownloadPage => app.update(Message::DownloadPage),
        Step::PinFavorites=>app.update(Message::Copies(crate::app::copies::Action::Toggle("liked".into()))),
        Step::PlayPinned=>app.update(Message::Copies(crate::app::copies::Action::Play("liked".into()))),
        Step::JoinJam=>{
            delay=650;
            let _=app.update(Message::Jam(crate::app::jam::Action::Input(std::env::var("DUOMUSIC_E2E_INVITE").unwrap_or_default())));
            app.update(Message::Jam(crate::app::jam::Action::Join))
        }
        Step::CreateJam{both}=>{
            delay=650;
            app.update(Message::Jam(crate::app::jam::Action::Create(both)))
        }
        Step::LeaveJam=>{
            delay=550;
            let action=if app.jam.room.as_ref().is_some_and(|r|r.owner()){"end"}else{"leave"};
            app.update(Message::Jam(crate::app::jam::Action::Send(action,serde_json::json!({}))))
        }
        Step::ExpectJam{owner,audible,controls}=>{
            let ok=app.jam.room.as_ref().is_some_and(|r|r.owner()==owner&&r.audible()==audible&&r.controls()==controls);
            check(app,ok,format!("Jam (owner {owner}, audible {audible}, controls {controls})"));
            Task::none()
        }
        Step::RemoveDownloadAt { index } => {
            let id = app.offline_index.items.get(index).expect("descarga").track.id.clone();
            app.update(Message::RemoveDownload(id))
        }
        Step::ExpectDownloads { n } => {
            let have = app.offline_index.items.len();
            check(app, have == n, format!("{n} descargas (actual {have}, en cola {})", app.download_queue.len()));
            Task::none()
        }
        Step::ExpectCanDownload { yes } => {
            let have = app.can_download;
            check(app, have == yes, format!("descargas permitidas = {yes} (actual {have})"));
            Task::none()
        }
        Step::GoOffline => {
            app.offline = Some("Sin conexión con el servidor. Se muestra lo último guardado.".into());
            Task::none()
        }
        Step::SelectDevice { name } => {
            delay = 400;
            let id = app.connect.devices.iter().find(|d| d.name == name).map(|d| d.id.clone());
            let found = id.is_some();
            check(app, found, format!("dispositivo «{name}» en la lista"));
            app.update(Message::SelectDevice(id))
        }
        Step::SelectLocal => app.update(Message::SelectDevice(None)),
        Step::Transfer => {
            delay = 1200;
            app.update(Message::TransferHere)
        }
        Step::OpenDevices => app.update(Message::ToggleDevices),
        Step::ExpectDevices { n } => {
            let have = app.connect.devices.len();
            check(app, have == n, format!("{n} dispositivos (actual {have})"));
            Task::none()
        }
        Step::ExpectRemote { title, playing } => {
            let have = app.remote_device().and_then(|d| d.state.as_ref()).map(|s| (s.track.title.clone(), s.playing));
            let ok = have.as_ref().is_some_and(|(t, p)| *t == title && *p == playing);
            check(app, ok, format!("móvil con «{title}», playing={playing} (actual {have:?})"));
            Task::none()
        }
        Step::ExpectRemotePositionBetween { min, max } => {
            let pos = app.shown_position();
            check(app, pos >= min && pos <= max, format!("posición remota entre {min} y {max} (actual {pos:.2})"));
            Task::none()
        }
        Step::ExpectRemoteQueue { titles } => {
            let have: Vec<String> = app.shown_queue().0.iter().map(|t| t.title.clone()).collect();
            check(app, have == titles, format!("cola remota {titles:?} (actual {have:?})"));
            Task::none()
        }
        Step::ExpectRemoteVolume { value } => {
            let have = app.remote_device().and_then(|d| d.state.as_ref()).and_then(|s| s.volume).unwrap_or(-1.0);
            check(app, (have - value).abs() < 0.011, format!("volumen remoto {value} (actual {have})"));
            Task::none()
        }
        Step::ExpectRemoteShuffle { value } => {
            let have = app.remote_device().and_then(|d| d.state.as_ref()).map(|s| s.shuffle);
            check(app, have == Some(value), format!("aleatorio remoto {value} (actual {have:?})"));
            Task::none()
        }
        Step::ExpectRemoteRepeat { value } => {
            let have = app.remote_device().and_then(|d| d.state.as_ref()).and_then(|s| s.repeat.clone());
            check(app, have.as_deref() == Some(value.as_str()), format!("repetición remota {value} (actual {have:?})"));
            Task::none()
        }
        Step::ExpectOutputLocal { yes } => {
            let have = app.connect.selected.is_none();
            check(app, have == yes, format!("salida local = {yes} (actual {have})"));
            Task::none()
        }
        Step::ExpectToastContains { text } => {
            let have = app.toast.clone().unwrap_or_default();
            check(app, have.contains(&text), format!("aviso contiene «{text}» (actual «{have}»)"));
            Task::none()
        }
        Step::Volume { value } => app.update(Message::Volume(value)),
        Step::Mute => app.update(Message::ToggleMute),
        Step::QueueJump { index } => {
            delay = 500;
            app.update(Message::QueueJump(index))
        }
        Step::QueueRemove { index } => {
            delay = 500;
            app.update(Message::QueueRemove(index))
        }
        Step::QueueMove { from, to } => {
            delay = 500;
            app.update(Message::QueueMove(from, to))
        }
        Step::Wait { ms } => {
            delay = ms;
            Task::none()
        }
        Step::Shot { name } => {
            delay = 350;
            let path = format!("{}/{name}.png", app.e2e.shots_dir);
            window::latest()
                .then(|id| match id {
                    Some(id) => window::screenshot(id),
                    None => Task::none(),
                })
                .map(move |s| Message::Screenshot(path.clone(), s))
        }
        Step::ExpectPlaying { title } => {
            let cur = app.queue.current().map(|t| t.title.clone()).unwrap_or_default();
            check(app, cur == title && app.is_playing(), format!("sonando «{title}» (actual «{cur}», playing={})", app.is_playing()));
            Task::none()
        }
        Step::ExpectPaused { paused } => {
            check(app, app.paused == paused, format!("pausa = {paused} (actual {})", app.paused));
            Task::none()
        }
        Step::ExpectPositionBetween { min, max } => {
            let pos = app.position;
            check(app, pos >= min && pos <= max, format!("posición entre {min} y {max} (actual {pos:.2})"));
            Task::none()
        }
        Step::ExpectFavorites { n } => {
            let have = app.library.favorites.len();
            check(app, have == n, format!("{n} favoritos (actual {have})"));
            Task::none()
        }
        Step::ExpectPlaylists { n } => {
            let have = app.library.playlists.len();
            check(app, have == n, format!("{n} playlists (actual {have})"));
            Task::none()
        }
        Step::ExpectPlaylistOrder { titles } => {
            let have: Vec<String> = app.page_tracks().iter().map(|t| t.title.clone()).collect();
            check(app, have == titles, format!("orden de playlist {titles:?} (actual {have:?})"));
            Task::none()
        }
        Step::ExpectFollowing { n } => {
            let have = app.library.following.len();
            check(app, have == n, format!("{n} seguidos (actual {have})"));
            Task::none()
        }
        Step::ExpectSavedAlbums { n } => {
            let have = app.library.saved_albums.len();
            check(app, have == n, format!("{n} álbumes guardados (actual {have})"));
            Task::none()
        }
        Step::ExpectQueue { titles } => {
            let have: Vec<String> = app.queue.items.iter().map(|t| t.title.clone()).collect();
            check(app, have == titles, format!("cola {titles:?} (actual {have:?})"));
            Task::none()
        }
        Step::ExpectLyrics { state } => {
            use crate::app::LyricsState as L;
            let have = match &app.lyrics {
                L::Idle => "idle",
                L::Loading => "loading",
                L::Missing => "missing",
                L::Failed => "failed",
                L::Ready(l) if !l.synced => "text",
                L::Ready(l) if l.lines.iter().any(|x| !x.fragments.is_empty()) => "word",
                L::Ready(_) => "line",
            };
            check(app, have == state, format!("letra {state} (actual {have})"));
            Task::none()
        }
        Step::ExpectInfo { codec } => {
            let have = app.info.codec.clone().unwrap_or_default();
            check(app, have == codec, format!("códec {codec} (actual {have})"));
            Task::none()
        }
        Step::ExpectLoggedIn { yes } => {
            let have = app.session.is_some();
            check(app, have == yes, format!("sesión = {yes} (actual {have})"));
            Task::none()
        }
        Step::ExpectSearchTracks { min } => {
            let have = app.search_results.as_ref().map_or(0, |r| r.tracks.len());
            check(app, have >= min, format!("al menos {min} canciones en la búsqueda (actual {have})"));
            Task::none()
        }
        Step::ExpectPage { kind, min_items } => {
            let (have_kind, n) = match app.pages.get(&app.route) {
                Some(PageData::Home(s)) => ("home", s.len()),
                Some(PageData::Editorial(e)) => ("editorial", e.shelves.len()),
                Some(PageData::Albums(v, _)) => ("albums", v.len()),
                Some(PageData::Artists(v, _)) => ("artists", v.len()),
                Some(PageData::Tracks(v, _)) => ("tracks", v.len()),
                Some(PageData::Album(a)) => ("album", a.tracks.len()),
                Some(PageData::Artist(a)) => ("artist", a.tracks.len()),
                Some(PageData::ArtistTracks(_, v)) => ("artist_tracks", v.len()),
                Some(PageData::Playlist(p)) => ("playlist", p.tracks.len()),
                Some(PageData::UserPlaylist(p, _)) => ("user_playlist", p.tracks.len()),
                Some(PageData::Error(_)) => ("error", 0),
                Some(PageData::Loading) => ("loading", 0),
                None => ("none", 0),
            };
            check(app, have_kind == kind && n >= min_items, format!("página {kind} con ≥{min_items} (actual {have_kind} con {n})"));
            Task::none()
        }
        Step::Quit => finish(app),
    };
    Task::batch([action, schedule_next(app, delay)])
}

pub fn save_screenshot(path: &str, shot: window::Screenshot) {
    let (w, h) = (shot.size.width, shot.size.height);
    let Some(img) = image::RgbaImage::from_raw(w, h, shot.rgba.to_vec()) else {
        println!("FAIL captura inválida {path}");
        return;
    };
    match img.save(path) {
        Ok(()) => println!("captura {path}"),
        Err(e) => println!("FAIL captura {path}: {e}"),
    }
}
