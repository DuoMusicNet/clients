//! Composición de la ventana estilo Spotify Windows / Escritorio con estética
//! DuoMusic iOS + Android: barra lateral expandible con «Tu biblioteca»,
//! área central con lavado ambiental, panel derecho y barra de reproducción inferior.

pub mod icons;
mod jam;
pub mod pages;
mod community;
pub mod player;
pub mod theme;
pub mod widgets;

use crate::app::{
    App, DjEditTarget, LibFilter, ListRef, MODAL_INPUT, Message, MenuState, Modal, PAGE_SCROLL, PageData, PasswordField,
    Route, SEARCH_INPUT, SleepChoice,
};
use crate::art::ArtSize;
use iced::widget::{Space, button, center, column, container, image, mouse_area, opaque, pin, row, scrollable, space, stack, text, text_input, tooltip};
use iced::{Alignment, Color, Element, Length, Padding, Point};
#[cfg(not(target_os = "macos"))]
use iced::{mouse, window};
use icons::{Icon, icon};
use std::sync::LazyLock;
use theme::{BOLD, MEDIUM, Pal, SEMIBOLD};
use widgets::*;

/// Separación entre los paneles redondeados de la ventana.
pub const GAP: f32 = 8.0;
const SIDEBAR_EXPANDED_W: f32 = 256.0;
const SIDEBAR_COLLAPSED_W: f32 = 74.0;
pub const PANEL_W: f32 = 340.0;
pub const PAGE_MARGIN: f32 = 24.0;
const TOP_H: f32 = 44.0;
const MENU_W: f32 = 248.0;

static LOGO: LazyLock<image::Handle> =
    LazyLock::new(|| image::Handle::from_bytes(include_bytes!("../../assets/logo.png").as_slice()));

pub fn logo() -> image::Handle {
    LOGO.clone()
}

pub fn sidebar_is_collapsed(app: &App) -> bool {
    app.sidebar_collapsed || app.window_size.width < 1040.0
}

pub fn sidebar_width(app: &App) -> f32 {
    let t = app.sidebar_progress().clamp(0.0, 1.0);
    let w = SIDEBAR_EXPANDED_W + (SIDEBAR_COLLAPSED_W - SIDEBAR_EXPANDED_W) * t;
    w + GAP
}

pub fn panel_width(app: &App) -> f32 {
    let t = app.panel_progress().clamp(0.0, 1.0);
    if t <= 0.01 { 0.0 } else { PANEL_W * t + GAP }
}

pub fn lyrics_spacing(app: &App) -> f32 {
    player::lyrics_spacing_for(app.now_playing)
}

/// Zona arrastrable y con doble clic para maximizar/restaurar la ventana en todos los SO.
pub fn titlebar_drag<'a>(app: &'a App) -> Element<'a, Message> {
    let mut area = mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
        .on_press(Message::TitlebarPress)
        .on_release(Message::TitlebarRelease)
        .on_exit(Message::TitlebarRelease)
        .on_right_press(Message::ShowSystemMenu);
    if app.titlebar_pressed_active() {
        area = area.on_move(|_| Message::TitlebarMove);
    }
    area.into()
}

/// Margen izquierdo reservado a los semáforos nativos de macOS (desaparece en pantalla completa).
pub fn macos_traffic_inset(app: &App) -> f32 {
    if cfg!(target_os = "macos") && !app.window_fullscreen { 78.0 } else { 0.0 }
}

/// Botones de ventana integrados para Windows y Linux (Minimizar, Maximizar/Restaurar, Cerrar).
/// En macOS los semáforos son nativos del sistema, por lo que no se duplican.
pub fn window_controls<'a>(app: &'a App, on_dark: bool) -> Element<'a, Message> {
    #[cfg(target_os = "macos")]
    {
        let _ = (app, on_dark);
        Space::new().width(0).height(0).into()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let p = app.pal;
        let fg = if on_dark { Color { a: 0.85, ..Color::WHITE } } else { p.muted };
        let max_icon = if app.window_maximized || app.window_fullscreen {
            Icon::WinRestore
        } else {
            Icon::WinMaximize
        };
        let ctrl = |ic: Icon, msg: Message| {
            button(container(icon(ic, 12.5, fg)).center(Length::Fill))
                .width(36)
                .height(30)
                .padding(0)
                .style(theme::win_control(p, on_dark))
                .on_press(msg)
        };
        let close_icon = iced::widget::hover(
            container(icon(Icon::WinClose, 12.5, fg)).center(Length::Fill),
            container(icon(Icon::WinClose, 12.5, Color::WHITE)).center(Length::Fill),
        );
        let close = button(close_icon)
            .width(36)
            .height(30)
            .padding(0)
            .style(theme::win_close(p, on_dark))
            .on_press(Message::CloseRequested);
        let divider = container(Space::new().width(1).height(18)).style(theme::rounded(
            if on_dark { Color { a: 0.18, ..Color::WHITE } } else { p.line },
            theme::PILL,
        ));
        row![
            Space::new().width(4),
            divider,
            Space::new().width(4),
            ctrl(Icon::WinMinimize, Message::MinimizeWindow),
            ctrl(max_icon, Message::ToggleMaximize),
            close,
        ]
        .spacing(2)
        .align_y(Alignment::Center)
        .into()
    }
}

/// Barra de arrastre minimalista (para la pantalla de acceso) con controles de SO en Windows/Linux.
pub fn drag_strip<'a>(app: &'a App) -> Element<'a, Message> {
    let controls = container(
        row![space().width(Length::Fill), window_controls(app, false)]
            .align_y(Alignment::Center)
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .padding(Padding::new(0.0).right(8));
    container(stack![titlebar_drag(app), controls].width(Length::Fill).height(Length::Fill))
        .height(TOP_H)
        .width(Length::Fill)
        .into()
}

/// Bordes invisibles de redimensionado para ventana sin marco en Windows y Linux.
fn window_frame<'a>(app: &'a App, content: Element<'a, Message>) -> Element<'a, Message> {
    #[cfg(target_os = "macos")]
    {
        let _ = app;
        content
    }
    #[cfg(not(target_os = "macos"))]
    {
        if app.window_maximized || app.window_fullscreen {
            return content;
        }
        const EDGE: f32 = 5.0;
        const CORNER: f32 = 10.0;
        let handle = |w: Length, h: Length, dir: window::Direction, cursor: mouse::Interaction| -> Element<'a, Message> {
            mouse_area(Space::new().width(w).height(h))
                .on_press(Message::DragResize(dir))
                .interaction(cursor)
                .into()
        };
        let top = row![
            handle(Length::Fixed(CORNER), Length::Fixed(EDGE), window::Direction::NorthWest, mouse::Interaction::ResizingDiagonallyDown),
            handle(Length::Fill, Length::Fixed(EDGE), window::Direction::North, mouse::Interaction::ResizingVertically),
            handle(Length::Fixed(CORNER), Length::Fixed(EDGE), window::Direction::NorthEast, mouse::Interaction::ResizingDiagonallyUp),
        ]
        .width(Length::Fill);
        let mid = row![
            handle(Length::Fixed(EDGE), Length::Fill, window::Direction::West, mouse::Interaction::ResizingHorizontally),
            Space::new().width(Length::Fill).height(Length::Fill),
            handle(Length::Fixed(EDGE), Length::Fill, window::Direction::East, mouse::Interaction::ResizingHorizontally),
        ]
        .width(Length::Fill)
        .height(Length::Fill);
        let bot = row![
            handle(Length::Fixed(CORNER), Length::Fixed(EDGE), window::Direction::SouthWest, mouse::Interaction::ResizingDiagonallyUp),
            handle(Length::Fill, Length::Fixed(EDGE), window::Direction::South, mouse::Interaction::ResizingVertically),
            handle(Length::Fixed(CORNER), Length::Fixed(EDGE), window::Direction::SouthEast, mouse::Interaction::ResizingDiagonallyDown),
        ]
        .width(Length::Fill);
        let borders = column![top, mid, bot].width(Length::Fill).height(Length::Fill);
        stack![content, borders].width(Length::Fill).height(Length::Fill).into()
    }
}

pub fn root(app: &App) -> Element<'_, Message> {
    if app.session.is_none() {
        if app.login.is_some() {
            return window_frame(app, pages::login(app));
        }
        return container(Space::new()).width(Length::Fill).height(Length::Fill).style(theme::bg(app.pal.bg)).into();
    }

    let mut body = row![sidebar(app), page_area(app)].spacing(GAP).height(Length::Fill);
    if app.panel.is_some() || app.panel_progress() > 0.01 {
        body = body.push(player::panel(app));
    }
    let mut main = column![top_bar(app), body].spacing(GAP);
    if let Some(err_strip) = playback_error_strip(app) {
        main = main.push(err_strip);
    }
    if let Some(strip) = remote_strip(app) {
        main = main.push(strip);
    }
    let main = main.push(player::bar(app));
    let window = container(main)
        .padding(Padding::new(GAP).top(4.0))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::bg(app.pal.bg));
    let mut layers: Vec<Element<'_, Message>> = vec![window.into()];

    let np_t = app.np_progress().clamp(0.0, 1.0);
    if app.now_playing || np_t > 0.005 {
        let slide_y = ((1.0 - np_t) * app.window_size.height).max(0.0);
        let scrim = container(Space::new())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::scrim_alpha(np_t * 0.55));
        let drawer = container(player::now_playing(app))
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(Padding::ZERO.top(slide_y));
        layers.push(stack![scrim, drawer].width(Length::Fill).height(Length::Fill).into());
    }
    if app.devices_open {
        layers.push(device_picker(app));
    }
    if app.sleep_open {
        layers.push(sleep_picker(app));
    }
    if let Some(m) = &app.menu {
        layers.push(track_menu(app, m));
    }
    if let Some(m) = &app.modal {
        layers.push(modal(app, m));
    }
    let toast_t = app.toast_progress().clamp(0.0, 1.0);
    if let Some(t) = app.toast.as_deref().or_else(|| (toast_t > 0.01).then_some(app.toast_last.as_str())) {
        if !t.is_empty() {
            layers.push(toast(app, t, toast_t));
        }
    }
    window_frame(app, stack(layers).width(Length::Fill).height(Length::Fill).into())
}

// ---- Barra lateral estilo Spotify Windows (expandible y colapsable)

fn tip<'a>(p: Pal, content: impl Into<Element<'a, Message>>, label: String) -> Element<'a, Message> {
    let bubble = container(text(label).size(12.5).font(MEDIUM).color(p.text))
        .padding(Padding::new(5.0).left(10).right(10))
        .style(theme::card(p));
    tooltip(content, bubble, tooltip::Position::Right).gap(8).into()
}

fn initials(name: &str) -> String {
    let mut parts = name.split(|c: char| !c.is_alphanumeric()).filter(|s| !s.is_empty());
    let first = parts.next().unwrap_or("?");
    let out: String = match parts.next() {
        Some(second) => first.chars().take(1).chain(second.chars().take(1)).collect(),
        None => first.chars().take(2).collect(),
    };
    out.to_uppercase()
}

fn sidebar(app: &App) -> Element<'_, Message> {
    let t = app.sidebar_progress().clamp(0.0, 1.0);
    let w = SIDEBAR_EXPANDED_W + (SIDEBAR_COLLAPSED_W - SIDEBAR_EXPANDED_W) * t;
    let inner = if w < 156.0 { sidebar_collapsed(app) } else { sidebar_expanded(app) };
    container(inner).width(w).height(Length::Fill).clip(true).into()
}

fn nav_item<'a>(app: &App, i: Icon, label: &'a str, route: Route) -> Element<'a, Message> {
    let p = app.pal;
    let selected = app.route == route;
    let ic_color = if selected { p.accent } else { p.muted };
    let txt_color = if selected { p.text } else { p.muted };
    button(
        row![
            icon(i, 18.0, ic_color),
            line(label, 14).font(if selected { SEMIBOLD } else { MEDIUM }).color(txt_color),
        ]
        .spacing(14)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(Padding::new(9.0).left(12).right(12))
    .style(theme::sidebar_nav(p, selected))
    .on_press(Message::Go(route))
    .into()
}

fn lib_item<'a>(
    p: Pal,
    art: Element<'a, Message>,
    title: String,
    subtitle: String,
    selected: bool,
    route: Route,
) -> Element<'a, Message> {
    let title_color = if selected { p.accent } else { p.text };
    let r = row![
        art,
        column![
            clipped(line(title, 13.5).font(if selected { SEMIBOLD } else { MEDIUM }).color(title_color)),
            clipped(line(subtitle, 11.5).color(p.muted)),
        ]
        .spacing(2)
        .width(Length::Fill),
    ]
    .spacing(11)
    .align_y(Alignment::Center);
    button(r)
        .width(Length::Fill)
        .padding(Padding::new(6.0).left(8).right(8))
        .style(theme::lib_row(p, selected))
        .on_press(Message::Go(route))
        .into()
}

fn lib_chip<'a>(app: &App, label: &'a str, filter: LibFilter) -> Element<'a, Message> {
    let p = app.pal;
    let selected = app.lib_filter == filter;
    let next = if selected && filter != LibFilter::All { LibFilter::All } else { filter };
    button(text(label).size(12).font(MEDIUM))
        .padding(Padding::new(5.0).left(11).right(11))
        .style(theme::chip(p, selected))
        .on_press(Message::SetLibFilter(next))
        .into()
}

fn sidebar_expanded(app: &App) -> Element<'_, Message> {
    let p = app.pal;

    // Tarjeta superior: marca + navegación principal.
    let brand = row![
        button(
            row![
                image(logo()).width(28).height(28).border_radius(8),
                text("DuoMusic").size(16.5).font(BOLD).color(p.text),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .padding(Padding::new(4.0).left(6).right(8))
        .style(theme::link(p, p.text))
        .on_press(Message::Go(Route::Home)),
        space().width(Length::Fill),
        tip(p, icon_btn(Icon::Sidebar, 16.0, p, false, Some(Message::ToggleSidebar)), "Colapsar barra lateral".into()),
    ]
    .align_y(Alignment::Center);

    let nav_card = container(
        column![
            brand,
            Space::new().height(4),
            nav_item(app, Icon::Home, "Inicio", Route::Home),
            nav_item(app, Icon::Search, "Buscar", Route::Search),
            nav_item(app, Icon::Playlists, "Diario", Route::Daily),
            nav_item(app, Icon::Clock, "Recientes", Route::Recent),
            nav_item(app, Icon::Flame, "En bucle", Route::Top),
            app.has_community().then(||nav_item(app, Icon::Artists, "Comunidad", Route::Community)),
        ]
        .spacing(3),
    )
    .padding(Padding::new(10.0).top(10).bottom(10))
    .width(Length::Fill)
    .style(theme::shell(p));

    // Tarjeta inferior: «Tu biblioteca» al estilo Spotify Windows.
    let lib_head = row![
        button(
            row![
                icon(Icon::Library, 18.0, p.muted),
                text("Tu biblioteca").size(14.5).font(BOLD).color(p.text),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .padding(Padding::new(4.0).left(6).right(6))
        .style(theme::link(p, p.text))
        .on_press(Message::Go(Route::Playlists)),
        space().width(Length::Fill),
        tip(
            p,
            icon_btn(Icon::Plus, 16.5, p, false, Some(Message::NewPlaylistOpen(Vec::new()))),
            "Nueva playlist".into(),
        ),
    ]
    .align_y(Alignment::Center);

    let chips = scrollable(
        row![
            lib_chip(app, "Playlists", LibFilter::Playlists),
            lib_chip(app, "Álbumes", LibFilter::Albums),
            lib_chip(app, "Artistas", LibFilter::Artists),
        ]
        .spacing(6),
    )
    .direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::hidden()))
    .width(Length::Fill);

    let mut items = column![].spacing(2);

    // Accesos fijos de colección (cuando el filtro es «Todo» o «Playlists»).
    if matches!(app.lib_filter, LibFilter::All | LibFilter::Playlists) {
        let fav_n = app.library.favorites.len();
        items = items.push(lib_item(
            p,
            liked_cover(42.0, theme::R_SM + 1.0),
            "Canciones que te gustan".into(),
            format!("Playlist · {}", plural(fav_n, "canción", "canciones")),
            app.route == Route::Favorites,
            Route::Favorites,
        ));
        if app.can_download || !app.offline_index.items.is_empty() {
            let dl_n = app.offline_index.items.len();
            items = items.push(lib_item(
                p,
                downloads_cover(42.0, theme::R_SM + 1.0),
                "Descargas".into(),
                format!("Sin conexión · {}", plural(dl_n, "canción", "canciones")),
                app.route == Route::Downloads,
                Route::Downloads,
            ));
        }
    }

    // Accesos directos a las vistas completas del catálogo.
    if app.lib_filter == LibFilter::All {
        let catalog_link = |i: Icon, title: &str, sub: &str, route: Route| {
            let sel = app.route == route;
            let box_art = container(icon(i, 18.0, if sel { p.accent } else { p.muted }))
                .center(Length::Fixed(42.0))
                .style(theme::rounded(if sel { p.primary_container } else { p.surface_high }, theme::R_SM + 1.0));
            lib_item(p, box_art.into(), title.into(), sub.into(), sel, route)
        };
        items = items
            .push(catalog_link(Icon::Note, "Canciones", "Biblioteca completa", Route::Tracks))
            .push(catalog_link(Icon::Album, "Álbumes", "Explorar álbumes", Route::Albums))
            .push(catalog_link(Icon::Artists, "Artistas", "Explorar artistas", Route::Artists));
    }

    // Playlists propias y guardadas.
    if matches!(app.lib_filter, LibFilter::All | LibFilter::Playlists) {
        for pl in &app.library.playlists {
            let route = Route::UserPlaylist(pl.id.clone());
            let sub = format!("Playlist · {}", plural(pl.track_count.unwrap_or(0) as usize, "canción", "canciones"));
            let art = cover_with_seed(app, pl.cover_url.as_deref().filter(|u| !u.is_empty()), &pl.name, 42.0, theme::R_SM + 1.0, ArtSize::Thumb);
            items = items.push(lib_item(p, art, pl.name.clone(), sub, app.route == route, route));
        }
        for pl in &app.library.saved_playlists {
            let route = Route::Playlist(pl.id.clone());
            let sub = format!("Guardada · {}", plural(pl.track_count.unwrap_or(0) as usize, "canción", "canciones"));
            let art = cover_with_seed(app, pl.cover_url.as_deref().filter(|u| !u.is_empty()), &pl.title, 42.0, theme::R_SM + 1.0, ArtSize::Thumb);
            items = items.push(lib_item(p, art, pl.title.clone(), sub, app.route == route, route));
        }
    }

    // Álbumes guardados.
    if matches!(app.lib_filter, LibFilter::All | LibFilter::Albums) {
        for a in &app.library.saved_albums {
            let route = Route::Album(a.id.clone());
            let sub = match a.artist.as_deref().filter(|s| !s.is_empty()) {
                Some(ar) => format!("Álbum · {ar}"),
                None => "Álbum guardado".into(),
            };
            let art = cover_with_seed(app, a.cover_url.as_deref().filter(|u| !u.is_empty()), &a.title, 42.0, theme::R_SM + 1.0, ArtSize::Thumb);
            items = items.push(lib_item(p, art, a.title.clone(), sub, app.route == route, route));
        }
        if app.lib_filter == LibFilter::Albums && app.library.saved_albums.is_empty() {
            items = items.push(
                container(text("Guarda álbumes para tenerlos aquí a mano.").size(12.5).color(p.muted))
                    .padding(Padding::new(10.0)),
            );
        }
    }

    // Artistas seguidos.
    if matches!(app.lib_filter, LibFilter::All | LibFilter::Artists) {
        for a in &app.library.following {
            let route = Route::Artist(a.id.clone());
            let art = cover_with_seed(app, a.image_url.as_deref().filter(|u| !u.is_empty()), &a.name, 42.0, 21.0, ArtSize::Thumb);
            items = items.push(lib_item(p, art, a.name.clone(), "Artista".into(), app.route == route, route));
        }
        if app.lib_filter == LibFilter::Artists && app.library.following.is_empty() {
            items = items.push(
                container(text("Sigue a tus artistas favoritos para verlos aquí.").size(12.5).color(p.muted))
                    .padding(Padding::new(10.0)),
            );
        }
    }

    let library_card = container(
        column![
            lib_head,
            chips,
            scrollable(items)
                .direction(player::thin_scrollbar())
                .style(theme::scroll(p))
                .height(Length::Fill),
        ]
        .spacing(10),
    )
    .padding(Padding::new(10.0).bottom(8))
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::shell(p));

    column![nav_card, library_card]
        .spacing(GAP)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn rail_button<'a>(app: &App, i: Icon, label: &str, msg: Message, selected: bool) -> Element<'a, Message> {
    let p = app.pal;
    let color = if selected { p.accent } else { p.muted };
    let b = button(container(icon(i, 18.0, color)).center(Length::Fixed(42.0)))
        .padding(0)
        .style(theme::rail(p, selected))
        .on_press(msg);
    tip(p, b, label.to_string())
}

fn sidebar_collapsed(app: &App) -> Element<'_, Message> {
    let p = app.pal;

    let logo_btn = tip(
        p,
        button(image(logo()).width(32).height(32).border_radius(9))
            .padding(4)
            .style(theme::rail(p, false))
            .on_press(Message::Go(Route::Home)),
        "DuoMusic".into(),
    );

    let nav_card = container(
        column![
            logo_btn,
            rail_button(app, Icon::Home, "Inicio", Message::Go(Route::Home), app.route == Route::Home),
            rail_button(app, Icon::Search, "Buscar", Message::Go(Route::Search), app.route == Route::Search),
            rail_button(app, Icon::Playlists, "Diario", Message::Go(Route::Daily), app.route == Route::Daily || app.route == Route::Discovery),
            rail_button(app, Icon::Clock, "Recientes", Message::Go(Route::Recent), app.route == Route::Recent),
            rail_button(app, Icon::Flame, "En bucle", Message::Go(Route::Top), app.route == Route::Top),
            app.has_community().then(||rail_button(app, Icon::Artists, "Comunidad", Message::Go(Route::Community), app.route == Route::Community)),
        ]
        .spacing(4)
        .align_x(Alignment::Center),
    )
    .padding(Padding::new(8.0))
    .width(Length::Fill)
    .style(theme::shell(p));

    let mut lib_list = column![
        tip(
            p,
            button(liked_cover(38.0, theme::R_SM + 1.0))
                .padding(2)
                .style(theme::rail_cover(p, app.route == Route::Favorites))
                .on_press(Message::Go(Route::Favorites)),
            "Canciones que te gustan".into(),
        ),
        tip(
            p,
            button(downloads_cover(38.0, theme::R_SM + 1.0))
                .padding(2)
                .style(theme::rail_cover(p, app.route == Route::Downloads))
                .on_press(Message::Go(Route::Downloads)),
            "Descargas".into(),
        ),
        rail_button(app, Icon::Note, "Canciones", Message::Go(Route::Tracks), app.route == Route::Tracks),
        rail_button(app, Icon::Album, "Álbumes", Message::Go(Route::Albums), app.route == Route::Albums),
        rail_button(app, Icon::Artists, "Artistas", Message::Go(Route::Artists), app.route == Route::Artists),
        rail_button(app, Icon::Playlists, "Playlists", Message::Go(Route::Playlists), app.route == Route::Playlists),
    ]
    .spacing(6)
    .align_x(Alignment::Center);

    let user = app.library.playlists.iter().map(|pl| (pl.name.as_str(), pl.cover_url.as_deref(), Route::UserPlaylist(pl.id.clone())));
    let saved = app.library.saved_playlists.iter().map(|pl| (pl.title.as_str(), pl.cover_url.as_deref(), Route::Playlist(pl.id.clone())));
    for (name, url, route) in user.chain(saved) {
        let selected = app.route == route;
        let b = button(cover_with_seed(app, url.filter(|u| !u.is_empty()), name, 38.0, theme::R_SM + 1.0, ArtSize::Thumb))
            .padding(2)
            .style(theme::rail_cover(p, selected))
            .on_press(Message::Go(route));
        lib_list = lib_list.push(tip(p, b, name.to_string()));
    }

    let library_card = container(
        column![
            rail_button(app, Icon::Sidebar, "Expandir biblioteca", Message::ToggleSidebar, false),
            rail_button(app, Icon::Plus, "Nueva playlist", Message::NewPlaylistOpen(Vec::new()), false),
            scrollable(lib_list)
                .direction(scrollable::Direction::Vertical(scrollable::Scrollbar::hidden()))
                .height(Length::Fill),
        ]
        .spacing(6)
        .align_x(Alignment::Center),
    )
    .padding(Padding::new(8.0))
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::shell(p));

    column![nav_card, library_card]
        .spacing(GAP)
        .width(SIDEBAR_COLLAPSED_W)
        .height(Length::Fill)
        .into()
}

// ---- Panel principal

fn page_tone(app: &App) -> Option<[f32; 3]> {
    let url = match (&app.route, app.pages.get(&app.route)) {
        (_, Some(PageData::Album(a))) => a.cover_url.as_deref(),
        (_, Some(PageData::Playlist(pl))) => pl.cover_url.as_deref(),
        (_, Some(PageData::UserPlaylist(pl, _))) => pl.tracks.first().and_then(|s| s.track.cover()),
        _ => None,
    };
    tone_of(app, url)
}

fn search_box(app: &App) -> Element<'_, Message> {
    let p = app.pal;
    let shortcut = if cfg!(target_os = "macos") { "⌘K" } else { "Ctrl K" };
    let input = text_input("Buscar canciones, artistas, álbumes…", &app.search_text)
        .id(SEARCH_INPUT)
        .on_input(Message::SearchInput)
        .padding(Padding::new(2.0))
        .size(13.5)
        .style(move |t, s| {
            let mut st = theme::input(p)(t, s);
            st.background = Color::TRANSPARENT.into();
            st.border = iced::Border::default();
            st
        });
    let trailing: Element<'_, Message> = if !app.search_text.is_empty() {
        button(container(icon(Icon::Close, 13.0, p.muted)).center(Length::Fixed(24.0)))
            .padding(0)
            .style(theme::ghost(p, false))
            .on_press(Message::ClearSearch)
            .into()
    } else {
        container(text(shortcut).size(10.5).font(SEMIBOLD).color(p.muted))
            .padding(Padding::new(3.0).left(7).right(7))
            .style(theme::kbd(p))
            .into()
    };
    container(
        row![icon(Icon::Search, 15.5, p.muted), input, trailing]
            .spacing(9)
            .align_y(Alignment::Center),
    )
    .width(360)
    .padding(Padding::new(6.0).left(14).right(9))
    .style(theme::search_pill(p))
    .into()
}

fn top_bar(app: &App) -> Element<'_, Message> {
    let p = app.pal;
    let nav_circle_btn = |ic: Icon, msg: Option<Message>| {
        let col = if msg.is_some() { p.text } else { Color { a: 0.35, ..p.muted } };
        button(container(icon(ic, 15.0, col)).center(Length::Fixed(32.0)))
            .padding(0)
            .style(theme::nav_circle(p))
            .on_press_maybe(msg)
    };
    let back = nav_circle_btn(Icon::ChevronLeft, app.can_go_back().then_some(Message::Back));
    let forward = nav_circle_btn(Icon::ChevronRight, app.can_go_forward().then_some(Message::Forward));
    let home_btn = {
        let active = app.route == Route::Home;
        button(container(icon(Icon::Home, 16.0, if active { p.accent } else { p.muted })).center(Length::Fixed(32.0)))
            .padding(0)
            .style(theme::nav_circle(p))
            .on_press(Message::Go(Route::Home))
    };
    let theme_icon = if p.dark { Icon::Sun } else { Icon::Moon };

    let username = app.session.as_ref().map(|s| s.user.username.clone()).unwrap_or_default();
    // Avatar estilo iOS `AccountButton` (círculo tintado con acento + nombre).
    let avatar_badge = container(text(initials(&username)).size(11.0).font(BOLD).color(p.accent))
        .center(Length::Fixed(26.0))
        .style(theme::rounded(Color { a: 0.20, ..p.accent }, theme::PILL));
    let profile_pill = button(
        row![avatar_badge, line(username.clone(), 13).font(SEMIBOLD).color(p.text)]
            .spacing(7)
            .align_y(Alignment::Center),
    )
    .padding(Padding::new(3.0).left(4).right(12))
    .style(theme::secondary(p))
    .on_press(Message::Go(Route::Settings));

    let lua_pill = button(
        row![icon(Icon::Flame, 14.0, p.accent), line("DJ Lua", 12.5).font(SEMIBOLD).color(p.text)]
            .spacing(6)
            .align_y(Alignment::Center),
    )
    .padding(Padding::new(5.5).left(11).right(12))
    .style(theme::secondary(p))
    .on_press(Message::OpenDjLua(None));

    let left_controls = row![
        Space::new().width(macos_traffic_inset(app)),
        back,
        forward,
        Space::new().width(4),
        home_btn,
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let right_controls = row![
        app.settings.personalization().then_some(lua_pill),
        icon_btn(theme_icon, 16.0, p, false, Some(Message::ToggleTheme)),
        icon_btn(Icon::Settings, 16.0, p, app.route == Route::Settings, Some(Message::Go(Route::Settings))),
        profile_pill,
        window_controls(app, false),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let bar_row = row![
        left_controls,
        space().width(Length::Fill),
        search_box(app),
        space().width(Length::Fill),
        right_controls,
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .width(Length::Fill)
    .height(Length::Fill);

    let right_pad = if cfg!(target_os = "macos") { 6.0 } else { 2.0 };
    let foreground = container(bar_row)
        .padding(Padding::new(0.0).left(4).right(right_pad))
        .width(Length::Fill)
        .height(Length::Fill);

    container(stack![titlebar_drag(app), foreground].width(Length::Fill).height(Length::Fill))
        .height(TOP_H)
        .width(Length::Fill)
        .into()
}

fn page_area(app: &App) -> Element<'_, Message> {
    let p = app.pal;
    let is_artist_hero = matches!(app.pages.get(&app.route), Some(PageData::Artist(_)));
    let enter_offset = ((1.0 - app.page_progress().clamp(0.0, 1.0)) * 12.0).max(0.0);
    let pad = if is_artist_hero {
        Padding::ZERO.top(enter_offset).bottom(36)
    } else {
        Padding::ZERO.left(PAGE_MARGIN).right(PAGE_MARGIN).bottom(36).top(18.0 + enter_offset)
    };
    let content = container(pages::view(app)).padding(pad).width(Length::Fill);
    let scroller = scrollable(content)
        .id(PAGE_SCROLL)
        .on_scroll(Message::PageScrolled)
        .direction(player::thin_scrollbar())
        .style(theme::scroll(p))
        .width(Length::Fill)
        .height(Length::Fill);

    let mut col = column![];
    if let Some(msg) = &app.offline {
        let banner = container(
            row![
                text(msg.clone()).size(13).color(p.text).width(Length::Fill),
                button(text("Reintentar").size(12.5).font(SEMIBOLD))
                    .padding(Padding::new(5.0).left(12).right(12))
                    .style(theme::secondary(p))
                    .on_press(Message::Retry),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding(Padding::new(9.0).left(14).right(10))
        .style(theme::rounded(p.surface_high, theme::R_MD));
        col = col.push(container(banner).padding(Padding::ZERO.left(PAGE_MARGIN).right(PAGE_MARGIN).top(12)));
    }
    let foreground = col.push(scroller).width(Length::Fill).height(Length::Fill);

    let backdrop: Option<Element<'_, Message>> = if is_artist_hero {
        None
    } else if let Some(tone) = page_tone(app) {
        Some(container(Space::new()).height(440).width(Length::Fill).style(theme::hero_gradient(tone, p)).into())
    } else if app.route == Route::Favorites {
        Some(
            container(Space::new())
                .height(420)
                .width(Length::Fill)
                .style(theme::hero_gradient([0.48, 0.24, 0.90], p))
                .into(),
        )
    } else {
        // Lavado ambiental violeta superior (como `duoBackdrop` de Android).
        Some(container(Space::new()).height(340).width(Length::Fill).style(theme::duo_backdrop(p)).into())
    };

    let inner: Element<'_, Message> = match backdrop {
        Some(bg_el) => stack![bg_el, foreground].width(Length::Fill).height(Length::Fill).into(),
        None => foreground.into(),
    };
    container(inner).width(Length::Fill).height(Length::Fill).style(theme::shell(p)).clip(true).into()
}

// ---- Salida de audio (Connect) y aviso de reproducción

fn playback_error_strip(app: &App) -> Option<Element<'_, Message>> {
    let msg = app.playback_error.as_deref()?;
    let p = app.pal;
    let content = row![
        text(msg).size(13).font(MEDIUM).color(p.text).width(Length::Fill),
        button(text("Reintentar").size(12.5).font(SEMIBOLD))
            .padding(Padding::new(5.0).left(12).right(12))
            .style(theme::primary(p))
            .on_press(Message::RetryPlayback),
        icon_btn(Icon::Close, 14.0, p, false, Some(Message::DismissPlaybackError)),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    Some(
        container(content)
            .padding(Padding::new(7.0).left(16).right(10))
            .width(Length::Fill)
            .style(theme::rounded(p.surface_high, theme::R_MD))
            .into(),
    )
}

fn remote_strip(app: &App) -> Option<Element<'_, Message>> {
    let p = app.pal;
    app.connect.selected.as_ref()?;
    let name = app.connect.selected_name.clone().unwrap_or_else(|| "el dispositivo".to_string());
    let primary_action = |label: &'static str, msg: Message| -> Element<'_, Message> {
        button(text(label).size(12).font(SEMIBOLD))
            .padding(Padding::new(4.5).left(12).right(12))
            .style(theme::primary(p))
            .on_press(msg)
            .into()
    };
    let secondary_action = |label: &'static str, msg: Message| -> Element<'_, Message> {
        button(text(label).size(12).font(SEMIBOLD))
            .padding(Padding::new(4.5).left(12).right(12))
            .style(theme::secondary(p))
            .on_press(msg)
            .into()
    };
    let live_dot = |active: bool| {
        let c = if active { p.accent } else { p.muted };
        container(Space::new().width(7).height(7)).style(theme::rounded(c, theme::PILL))
    };
    let content: Element<'_, Message> = if let Some(d) = app.remote_device() {
        let playing = d.state.as_ref().is_some_and(|s| s.playing);
        let mut r = row![live_dot(playing), icon(Icon::Devices, 15.0, p.accent)]
            .spacing(8)
            .align_y(Alignment::Center);
        let label = match &d.state {
            Some(s) => format!("{} {name}", if s.playing { "Sonando en" } else { "En pausa en" }),
            None => format!("Conectado a {name} · en espera"),
        };
        r = r.push(text(label).size(12.5).font(SEMIBOLD).color(p.text).width(Length::Fill));
        if d.state.is_some() {
            r = r.push(primary_action("Continuar aquí", Message::TransferHere));
        }
        r = r.push(secondary_action("Dejar de controlar", Message::SelectDevice(None)));
        r.into()
    } else {
        let status = if app.connect.connected { format!("{name} no está disponible") } else { "Reconectando…".to_string() };
        row![
            live_dot(false),
            icon(Icon::Devices, 15.0, p.muted),
            text(status).size(12.5).font(SEMIBOLD).color(p.muted).width(Length::Fill),
            secondary_action("Usar este equipo", Message::SelectDevice(None)),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    };
    Some(
        container(content)
            .padding(Padding::new(6.0).left(14).right(10))
            .width(Length::Fill)
            .style(theme::remote_bar(p))
            .into(),
    )
}

fn device_row<'a>(p: Pal, name: String, detail: String, selected: bool, msg: Message) -> Element<'a, Message> {
    let color = if selected { p.accent } else { p.text };
    let mut info = column![clipped(line(name, 13.5).font(SEMIBOLD).color(color))].spacing(2).width(Length::Fill);
    if !detail.is_empty() {
        info = info.push(clipped(line(detail, 12).color(p.muted)));
    }
    let mut r = row![
        container(icon(Icon::Devices, 16.0, if selected { p.accent } else { p.muted }))
            .center(Length::Fixed(36.0))
            .style(theme::rounded(if selected { p.primary_container } else { p.fill }, theme::PILL)),
        info,
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    if selected {
        r = r.push(icon(Icon::Check, 15.0, p.accent));
    }
    button(r)
        .width(Length::Fill)
        .padding(Padding::new(8.0).left(10).right(10))
        .style(theme::menu_item(p, false))
        .on_press(msg)
        .into()
}

fn device_picker(app: &App) -> Element<'_, Message> {
    if app.jam.available && (app.jam.panel || app.jam.room.is_some()) && app.connect.selected.is_none() {return jam::card(app);}
    const WIDTH: f32 = 332.0;
    let p = app.pal;
    let here_selected = app.connect.selected.is_none();
    let mut col = column![
        container(text("Conectar a un dispositivo").size(13).font(BOLD).color(p.text)).padding(Padding::new(8.0).left(10)),
        device_row(p, "Este equipo".to_string(), "Reproducción local".to_string(), here_selected, Message::SelectDevice(None)),
    ]
    .spacing(2);
    for d in &app.connect.devices {
        let selected = app.connect.selected.as_deref() == Some(d.id.as_str());
        let detail = match &d.state {
            Some(s) => format!("{}: {}", if s.playing { "Sonando" } else { "En pausa" }, s.track.title),
            None => "En espera · listo para reproducir".to_string(),
        };
        col = col.push(device_row(p, d.name.clone(), detail, selected, Message::SelectDevice(Some(d.id.clone()))));
    }
    let selected_remote = app.remote_device();
    let has_transfer = selected_remote.is_some_and(|d| d.state.is_some());
    let has_remote_pad = selected_remote.is_some_and(|d| d.can("remoteInput"));
    if has_transfer {
        col = col.push(menu_button(Icon::Computer, "Continuar en este equipo", p, false, Message::TransferHere));
    }
    if has_remote_pad {
        let pad_btn = |label: &'static str, key: &'static str| {
            button(container(text(label).size(12.5).font(SEMIBOLD).color(p.text)).center_x(Length::Fill))
                .padding(Padding::new(6.0).left(10).right(10))
                .style(theme::secondary(p))
                .on_press(Message::SendRemoteInput(key))
        };
        let pad = container(
            column![
                text("Mando remoto").size(11.5).font(BOLD).color(p.muted),
                row![Space::new().width(Length::Fill), pad_btn("▲", "up").width(62), Space::new().width(Length::Fill)],
                row![
                    pad_btn("◀", "left").width(Length::Fill),
                    pad_btn("OK", "select").width(Length::Fill),
                    pad_btn("▶", "right").width(Length::Fill),
                ]
                .spacing(6),
                row![Space::new().width(Length::Fill), pad_btn("▼", "down").width(62), Space::new().width(Length::Fill)],
                row![
                    pad_btn("Atrás", "back").width(Length::Fill),
                    pad_btn("Inicio", "home").width(Length::Fill),
                ]
                .spacing(6),
            ]
            .spacing(6),
        )
        .padding(10)
        .style(theme::rounded(p.surface, theme::R_MD));
        col = col.push(container(pad).padding(Padding::new(4.0).left(4).right(4)));
    }
    let can_jam=app.jam.available && app.connect.selected.is_none();
    if can_jam {col=col.push(menu_button(Icon::Devices,"Jam · Escuchar con amigos",p,false,Message::Jam(crate::app::jam::Action::Open)));}
    col = col.push(menu_button(Icon::Plus, "Vincular Android TV…", p, false, Message::OpenLinkTv));
    let rows = app.connect.devices.len() as f32;
    let height = 142.0 + if can_jam {42.0}else{0.0}
        + rows * 56.0
        + if has_transfer { 38.0 } else { 0.0 }
        + if has_remote_pad { 196.0 } else { 0.0 };
    let card = container(col).padding(8).width(WIDTH).style(theme::card(p));
    let pos = Point::new(
        (app.window_size.width - WIDTH - 18.0).max(8.0),
        (app.window_size.height - player::BAR_H - height - 2.0 * GAP - 8.0).max(8.0),
    );
    stack![
        mouse_area(Space::new().width(Length::Fill).height(Length::Fill)).on_press(Message::ToggleDevices),
        pin(opaque(card)).position(pos).width(Length::Fill).height(Length::Fill),
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn sleep_picker(app: &App) -> Element<'_, Message> {
    const WIDTH: f32 = 244.0;
    let p = app.pal;
    let mut col = column![
        container(text("Temporizador de sueño").size(13).font(BOLD).color(p.text)).padding(Padding::new(8.0).left(10)),
        menu_button(Icon::Clock, "15 minutos", p, false, Message::SetSleepTimer(Some(SleepChoice::Mins(15)))),
        menu_button(Icon::Clock, "30 minutos", p, false, Message::SetSleepTimer(Some(SleepChoice::Mins(30)))),
        menu_button(Icon::Clock, "45 minutos", p, false, Message::SetSleepTimer(Some(SleepChoice::Mins(45)))),
        menu_button(Icon::Clock, "60 minutos", p, false, Message::SetSleepTimer(Some(SleepChoice::Mins(60)))),
        menu_button(Icon::Note, "Fin de esta canción", p, false, Message::SetSleepTimer(Some(SleepChoice::EndOfTrack))),
    ]
    .spacing(2);
    if app.sleep_timer.is_some() {
        col = col.push(menu_button(Icon::Close, "Desactivar temporizador", p, true, Message::SetSleepTimer(None)));
    }
    let height = 240.0 + if app.sleep_timer.is_some() { 38.0 } else { 0.0 };
    let card = container(col).padding(8).width(WIDTH).style(theme::card(p));
    let pos = Point::new(
        (app.window_size.width - WIDTH - 160.0).max(8.0),
        (app.window_size.height - player::BAR_H - height - 2.0 * GAP - 8.0).max(8.0),
    );
    stack![
        mouse_area(Space::new().width(Length::Fill).height(Length::Fill)).on_press(Message::ToggleSleepMenu),
        pin(opaque(card)).position(pos).width(Length::Fill).height(Length::Fill),
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

// ---- Menú contextual

fn menu_button<'a>(i: Icon, label: &'a str, p: Pal, destructive: bool, msg: Message) -> Element<'a, Message> {
    let color = if destructive { p.err } else { p.text };
    button(row![icon(i, 15.0, color), line(label, 13).font(MEDIUM)].spacing(10).align_y(Alignment::Center))
        .width(Length::Fill)
        .padding(Padding::new(8.5).left(11).right(11))
        .style(theme::menu_item(p, destructive))
        .on_press(msg)
        .into()
}

fn track_menu<'a>(app: &'a App, m: &'a MenuState) -> Element<'a, Message> {
    let p = app.pal;
    let t = &m.track;
    let fav = app.library.is_favorite(&t.id);
    let height;
    let card_inner: Element<'a, Message> = if m.add_to_playlist {
        let mut list = column![
            menu_button(Icon::Plus, "Nueva playlist…", p, false, Message::NewPlaylistOpen(vec![t.clone()])),
        ]
        .spacing(1);
        for pl in &app.library.playlists {
            list = list.push(menu_button(
                Icon::Playlists,
                pl.name.as_str(),
                p,
                false,
                Message::AddToPlaylist(pl.id.clone(), vec![t.clone()]),
            ));
        }
        let rows = 1 + app.library.playlists.len();
        height = (18.0 + 36.0 * rows as f32).min(360.0);
        scrollable(list)
            .direction(player::thin_scrollbar())
            .style(theme::scroll(p))
            .height(Length::Shrink)
            .into()
    } else {
        let mut col = column![].spacing(1);
        let mut n = 0;
        let mut push = |c: iced::widget::Column<'a, Message>, el| {
            n += 1;
            c.push(el)
        };
        if m.list != ListRef::Queue {
            col = push(col, menu_button(Icon::Play, "Reproducir", p, false, Message::PlayAt(m.list, m.index)));
        }
        col = push(col, menu_button(Icon::PlayNext, "Reproducir después", p, false, Message::PlayNextAt(m.list, m.index)));
        col = push(col, menu_button(Icon::Queue, "Añadir a la cola", p, false, Message::EnqueueAt(m.list, m.index)));
        if app.settings.personalization() {
            col = push(col, menu_button(Icon::Equalizer, "Crear radio de esta canción", p, false, Message::StartRadioAt(m.list, m.index)));
            col = push(col, menu_button(Icon::Flame, "Pídeselo a DJ Lua", p, false, Message::OpenDjLuaAt(m.list, m.index)));
        }
        col = push(
            col,
            menu_button(
                if fav { Icon::HeartFull } else { Icon::Heart },
                if fav { "Quitar de Me gusta" } else { "Añadir a Me gusta" },
                p,
                false,
                Message::ToggleFavorite(t.clone()),
            ),
        );
        col = push(col, menu_button(Icon::PlaylistAdd, "Añadir a playlist…", p, false, Message::MenuAddToPlaylist));
        if app.offline_index.get(&t.id).is_some() {
            col = push(col, menu_button(Icon::Trash, "Quitar descarga", p, false, Message::RemoveDownload(t.id.clone())));
        } else if app.can_download && app.sources.downloadable(&t.id) {
            col = push(col, menu_button(Icon::ArrowDown, "Descargar", p, false, Message::DownloadAt(m.list, m.index)));
        }
        if let Some(id) = t.album_id.as_deref().filter(|s| !s.is_empty()) {
            col = push(col, menu_button(Icon::Album, "Ir al álbum", p, false, Message::GoFromMenu(Route::Album(id.to_string()))));
        }
        if !t.artist_line().is_empty() {
            let label = if t.artist_choices().len() > 1 { "Ir a los artistas…" } else { "Ir al artista" };
            col = push(col, menu_button(Icon::Artists, label, p, false, Message::OpenArtistOf(t.clone())));
        }
        if let (Route::UserPlaylist(pid), ListRef::Page) = (&app.route, m.list) {
            let total = match app.pages.get(&app.route) {
                Some(PageData::UserPlaylist(pl, _)) => pl.tracks.len(),
                _ => 0,
            };
            if m.index > 0 {
                col = push(col, menu_button(Icon::ArrowUp, "Subir", p, false, Message::MoveInPlaylist(pid.clone(), m.index, true)));
            }
            if m.index + 1 < total {
                col = push(col, menu_button(Icon::ArrowDown, "Bajar", p, false, Message::MoveInPlaylist(pid.clone(), m.index, false)));
            }
            col = push(col, menu_button(Icon::Trash, "Quitar de la playlist", p, true, Message::RemoveFromPlaylist(pid.clone(), t.id.clone())));
        }
        height = 18.0 + 36.0 * n as f32;
        col.into()
    };
    let card = container(card_inner).padding(7).width(MENU_W).max_height(360).style(theme::card(p));
    let pos = Point::new(
        m.pos.x.min(app.window_size.width - MENU_W - 12.0).max(8.0),
        m.pos.y.min(app.window_size.height - height - 12.0).max(8.0),
    );
    stack![
        mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
            .on_press(Message::CloseMenu)
            .on_right_press(Message::CloseMenu),
        pin(opaque(card)).position(pos).width(Length::Fill).height(Length::Fill),
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

// ---- Modales

fn modal<'a>(app: &'a App, m: &'a Modal) -> Element<'a, Message> {
    let p = app.pal;
    let title_el = |t: &'a str| -> Element<'a, Message> { text(t).size(19).font(BOLD).color(p.text).into() };
    let cancel = pill("Cancelar", None, theme::secondary(p), p.text, Some(Message::ModalClose));

    let name_field = |value: &'a str| -> Element<'a, Message> {
        text_input("Nombre", value)
            .id(MODAL_INPUT)
            .on_input(Message::ModalInput)
            .on_submit(Message::ModalSubmit)
            .padding(12)
            .size(14)
            .style(theme::input(p))
            .into()
    };

    let content: Element<'a, Message> = match m {
        Modal::NewPlaylist { name, .. } => column![
            title_el("Nueva playlist"),
            name_field(name),
            row![
                space().width(Length::Fill),
                cancel,
                pill("Crear", None, theme::primary(p), Color::WHITE, (!name.trim().is_empty()).then_some(Message::ModalSubmit)),
            ]
            .spacing(8),
        ]
        .spacing(16)
        .into(),
        Modal::Rename { name, .. } => column![
            title_el("Renombrar playlist"),
            name_field(name),
            row![
                space().width(Length::Fill),
                cancel,
                pill("Guardar", None, theme::primary(p), Color::WHITE, (!name.trim().is_empty()).then_some(Message::ModalSubmit)),
            ]
            .spacing(8),
        ]
        .spacing(16)
        .into(),
        Modal::ConfirmDelete { name, .. } => column![
            title_el("Eliminar playlist"),
            text(format!("Se eliminará «{name}». Esta acción no se puede deshacer.")).size(14).color(p.muted),
            row![
                space().width(Length::Fill),
                cancel,
                pill("Eliminar", None, theme::danger(p), Color::WHITE, Some(Message::ModalSubmit)),
            ]
            .spacing(8),
        ]
        .spacing(16)
        .into(),
        Modal::ChangePassword { current, new, confirm, error, busy } => {
            let input = |placeholder: &'a str, value: &'a str, field: PasswordField| {
                text_input(placeholder, value)
                    .secure(true)
                    .on_input(move |v| Message::PasswordField(field, v))
                    .on_submit(Message::ModalSubmit)
                    .padding(12)
                    .size(14)
                    .style(theme::input(p))
            };
            let mut col = column![
                title_el("Cambiar contraseña"),
                text("Se cerrarán todas tus sesiones, también las de otros dispositivos.").size(13).color(p.muted),
                input("Contraseña actual", current, PasswordField::Current).id(MODAL_INPUT),
                input("Contraseña nueva", new, PasswordField::New),
                input("Repite la contraseña nueva", confirm, PasswordField::Confirm),
            ]
            .spacing(12);
            if let Some(e) = error {
                col = col.push(text(e.as_str()).size(13).color(p.err));
            }
            col.push(
                row![
                    space().width(Length::Fill),
                    cancel,
                    pill(
                        if *busy { "Cambiando…" } else { "Cambiar" },
                        None,
                        theme::primary(p),
                        Color::WHITE,
                        (!*busy).then_some(Message::ModalSubmit)
                    ),
                ]
                .spacing(8),
            )
            .into()
        }
        Modal::RemoveAllDownloads => column![
            title_el("Eliminar todas las descargas"),
            text("Dejarán de estar disponibles sin conexión. Tu música en el servidor no cambia.").size(14).color(p.muted),
            row![
                space().width(Length::Fill),
                cancel,
                pill("Eliminar", None, theme::danger(p), Color::WHITE, Some(Message::RemoveAllDownloads)),
            ]
            .spacing(8),
        ]
        .spacing(16)
        .into(),
        Modal::LogoutFailed => column![
            title_el("No se pudo contactar con el servidor"),
            text("La sesión sigue activa en el servidor. Puedes reintentarlo o cerrarla solo en este equipo.")
                .size(14)
                .color(p.muted),
            row![
                space().width(Length::Fill),
                pill("Solo en este equipo", None, theme::secondary(p), p.text, Some(Message::LogoutLocal)),
                pill("Reintentar", None, theme::primary(p), Color::WHITE, Some(Message::ModalSubmit)),
            ]
            .spacing(8),
        ]
        .spacing(16)
        .into(),
        Modal::ArtistPicker(refs) => {
            let mut list = column![].spacing(4);
            for ar in refs {
                let target = match ar.id.clone() {
                    Some(id) => Message::GoFromMenu(Route::Artist(id)),
                    None => Message::PickRecentSearch(ar.name.clone()),
                };
                let avatar = container(text(initials(&ar.name)).size(13).font(BOLD).color(p.accent))
                    .center(Length::Fixed(38.0))
                    .style(theme::rounded(p.primary_container, theme::PILL));
                list = list.push(
                    button(
                        row![
                            avatar,
                            clipped(line(ar.name.as_str(), 14.5).font(SEMIBOLD).color(p.text)),
                            icon(Icon::ChevronRight, 15.0, p.muted),
                        ]
                        .spacing(12)
                        .align_y(Alignment::Center),
                    )
                    .width(Length::Fill)
                    .padding(Padding::new(8.0).left(10).right(10))
                    .style(theme::menu_item(p, false))
                    .on_press(target),
                );
            }
            container(
                column![
                    row![
                        title_el("Elige un artista"),
                        space().width(Length::Fill),
                        icon_btn(Icon::Close, 16.0, p, false, Some(Message::ModalClose)),
                    ]
                    .align_y(Alignment::Center),
                    scrollable(list).direction(player::thin_scrollbar()).style(theme::scroll(p)).height(Length::Shrink),
                ]
                .spacing(12),
            )
            .max_height(420)
            .into()
        }
        Modal::DjLua { prompt, seed, busy, status, error } => {
            let input = text_input("Ej.: rap español nocturno con buena producción…", prompt)
                .id(MODAL_INPUT)
                .on_input(Message::DjPromptInput)
                .on_submit(Message::DjSubmit)
                .padding(12)
                .size(14)
                .style(theme::input(p));
            let suggestion = |label: &'static str| {
                button(text(label).size(12).font(MEDIUM).color(p.text))
                    .padding(Padding::new(5.0).left(10).right(10))
                    .style(theme::secondary(p))
                    .on_press(Message::DjPickSuggestion(label.to_string()))
            };
            let mut c = column![
                row![
                    icon(Icon::Flame, 20.0, p.accent),
                    title_el("DJ Lua"),
                    space().width(Length::Fill),
                    icon_btn(Icon::Close, 16.0, p, false, Some(Message::ModalClose)),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                text("Pide un ambiente, género, artista o combinación y Lua armará una selección al vuelo.")
                    .size(13)
                    .color(p.muted),
            ]
            .spacing(12);
            if let Some(t) = seed {
                c = c.push(
                    container(
                        row![
                            cover_with_seed(app, t.cover(), &t.title, 32.0, theme::R_SM, ArtSize::Thumb),
                            column![
                                clipped(line(format!("Referencia: {}", t.title), 12.5).font(SEMIBOLD).color(p.text)),
                                clipped(line(t.artist_line(), 11.5).color(p.muted)),
                            ]
                            .width(Length::Fill),
                            icon_btn(Icon::Close, 14.0, p, false, Some(Message::DjClearSeed)),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    )
                    .padding(8)
                    .style(theme::rounded(p.surface, theme::R_MD)),
                );
            }
            c = c.push(input).push(
                column![
                    row![
                        suggestion("Algo tranquilo para concentrarme"),
                        suggestion("Energía para entrenar"),
                    ]
                    .spacing(6),
                    row![suggestion("Descubrir música nueva parecida a mis gustos")].spacing(6),
                ]
                .spacing(6),
            );
            if let Some(st) = status {
                c = c.push(text(st.as_str()).size(13).font(MEDIUM).color(p.accent));
            }
            if let Some(e) = error {
                c = c.push(text(e.as_str()).size(13).color(p.err));
            }
            if let Some(last) = &app.last_dj {
                let open_pl = pill(
                    "Abrir playlist",
                    Some(Icon::Playlists),
                    theme::secondary(p),
                    p.text,
                    Some(Message::GoFromMenu(Route::Playlist(last.id.clone()))),
                );
                c = c.push(
                    container(
                        row![
                            column![
                                clipped(line(last.title.as_str(), 13).font(SEMIBOLD).color(p.text)),
                                clipped(line(plural(last.tracks.len(), "canción", "canciones"), 11.5).color(p.muted)),
                            ]
                            .width(Length::Fill),
                            open_pl,
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center),
                    )
                    .padding(10)
                    .style(theme::rounded(p.surface, theme::R_MD)),
                );
            }
            let send = pill(
                if *busy { "Preparando…" } else { "Pedir a Lua" },
                Some(Icon::Flame),
                theme::primary(p),
                Color::WHITE,
                (!*busy && !prompt.trim().is_empty()).then_some(Message::DjSubmit),
            );
            c.push(row![space().width(Length::Fill), cancel, send].spacing(8)).into()
        }
        Modal::DjEdit { target, prompt, busy, status, error } => {
            let heading = match target {
                DjEditTarget::LocalQueue => "Editar cola con DJ Lua".to_string(),
                DjEditTarget::UserPlaylist { name, .. } => format!("Editar «{name}» con Lua"),
            };
            let input = text_input("Ej.: ordena de más suave a más intensa y quita lentas…", prompt)
                .id(MODAL_INPUT)
                .on_input(Message::DjEditInput)
                .on_submit(Message::DjEditSubmit)
                .padding(12)
                .size(14)
                .style(theme::input(p));
            let mut c = column![
                row![icon(Icon::Flame, 18.0, p.accent), text(heading).size(18).font(BOLD).color(p.text)]
                    .spacing(8)
                    .align_y(Alignment::Center),
                text("Lua puede reordenar, filtrar, quitar o añadir canciones afines (hasta 150 pistas).")
                    .size(13)
                    .color(p.muted),
                input,
            ]
            .spacing(12);
            if let Some(st) = status {
                c = c.push(text(st.as_str()).size(13).font(MEDIUM).color(p.accent));
            }
            if let Some(e) = error {
                c = c.push(text(e.as_str()).size(13).color(p.err));
            }
            let apply = pill(
                if *busy { "Editando…" } else { "Aplicar con Lua" },
                Some(Icon::Flame),
                theme::primary(p),
                Color::WHITE,
                (!*busy && !prompt.trim().is_empty()).then_some(Message::DjEditSubmit),
            );
            c.push(row![space().width(Length::Fill), cancel, apply].spacing(8)).into()
        }
        Modal::SpotifyImport { url, busy, job, error } => {
            let input = text_input("https://open.spotify.com/playlist/…", url)
                .id(MODAL_INPUT)
                .on_input(Message::SpotifyUrlInput)
                .on_submit(Message::SpotifyImportSubmit)
                .padding(12)
                .size(14)
                .style(theme::input(p));
            let mut c = column![
                title_el("Importar playlist de Spotify"),
                text("Pega el enlace de una playlist pública de Spotify (hasta 500 canciones) para crear una copia en tu biblioteca.")
                    .size(13)
                    .color(p.muted),
                input,
            ]
            .spacing(12);
            if let Some(j) = job {
                let title = j.name.as_deref().unwrap_or("Analizando playlist…");
                let detail = if j.status == "ready" {
                    let unavail = j.unavailable_track_count.unwrap_or(0);
                    let dup = j.duplicate_track_count.unwrap_or(0);
                    format!("{} disponibles · {} no encontradas · {} duplicadas", j.tracks.len(), unavail, dup)
                } else {
                    match j.source_track_count {
                        Some(tot) if tot > 0 => format!("Procesadas {} de {tot}…", j.processed),
                        _ => "Leyendo lista pública…".to_string(),
                    }
                };
                c = c.push(
                    container(
                        column![
                            text(title).size(14).font(SEMIBOLD).color(p.text),
                            text(detail).size(12.5).color(p.muted),
                        ]
                        .spacing(3),
                    )
                    .padding(12)
                    .width(Length::Fill)
                    .style(theme::rounded(p.surface, theme::R_MD)),
                );
            }
            if let Some(e) = error {
                c = c.push(text(e.as_str()).size(13).color(p.err));
            }
            let primary = if let Some(j) = job.as_ref().filter(|j| j.status == "ready" && !j.tracks.is_empty()) {
                let _ = j;
                pill(
                    if *busy { "Guardando…" } else { "Guardar en mi biblioteca" },
                    Some(Icon::Check),
                    theme::primary(p),
                    Color::WHITE,
                    (!*busy).then_some(Message::SpotifyImportConfirm),
                )
            } else {
                pill(
                    if *busy { "Analizando…" } else { "Analizar enlace" },
                    Some(Icon::Search),
                    theme::primary(p),
                    Color::WHITE,
                    (!*busy && !url.trim().is_empty()).then_some(Message::SpotifyImportSubmit),
                )
            };
            c.push(row![space().width(Length::Fill), cancel, primary].spacing(8)).into()
        }
        Modal::LinkTv { code, busy, inspected, error } => {
            let input = text_input("XXXX-XXXX-XXXX", code)
                .id(MODAL_INPUT)
                .on_input(Message::LinkTvCodeInput)
                .on_submit(Message::ModalSubmit)
                .padding(12)
                .size(15)
                .style(theme::input(p));
            let mut c = column![
                title_el("Vincular Android TV"),
                text("En tu TV abre DuoMusic → Vincular desde la web e introduce aquí el código de 12 caracteres.")
                    .size(13)
                    .color(p.muted),
                input,
            ]
            .spacing(12);
            if let Some(info) = inspected {
                let account = app.session.as_ref().map(|s| s.user.username.as_str()).unwrap_or("tu cuenta");
                c = c.push(
                    container(
                        column![
                            text(format!("Dispositivo encontrado: {}", info.name)).size(14).font(SEMIBOLD).color(p.accent),
                            text(format!("Se iniciará sesión en esta TV con la cuenta «{account}».")).size(12.5).color(p.muted),
                        ]
                        .spacing(4),
                    )
                    .padding(12)
                    .width(Length::Fill)
                    .style(theme::rounded(p.primary_container, theme::R_MD)),
                );
            }
            if let Some(e) = error {
                c = c.push(text(e.as_str()).size(13).color(p.err));
            }
            let primary = if inspected.is_some() {
                pill(
                    if *busy { "Vinculando…" } else { "Confirmar y vincular" },
                    Some(Icon::Check),
                    theme::primary(p),
                    Color::WHITE,
                    (!*busy).then_some(Message::LinkTvApprove),
                )
            } else {
                pill(
                    if *busy { "Comprobando…" } else { "Comprobar código" },
                    None,
                    theme::primary(p),
                    Color::WHITE,
                    (!*busy && !code.trim().is_empty()).then_some(Message::LinkTvInspect),
                )
            };
            c.push(row![space().width(Length::Fill), cancel, primary].spacing(8)).into()
        }
        Modal::ConfirmDisablePersonalization => column![
            title_el("¿Desactivar personalización con IA?"),
            text("Se desactivará «Para ti», las radios y DJ Lua, y se borrará tu historial de escuchas en el servidor junto con las listas generadas y sus referencias guardadas.")
                .size(13.5)
                .color(p.muted),
            row![
                space().width(Length::Fill),
                cancel,
                pill("Desactivar y borrar", None, theme::danger(p), Color::WHITE, Some(Message::ConfirmDisablePersonalization)),
            ]
            .spacing(8),
        ]
        .spacing(16)
        .into(),
        Modal::ConfirmClearHistory => column![
            title_el("¿Borrar historial de escuchas?"),
            text("Se eliminará tu historial de escuchas en el servidor, las listas «Para ti», radios y selecciones de DJ Lua guardadas. La personalización seguirá activada.")
                .size(13.5)
                .color(p.muted),
            row![
                space().width(Length::Fill),
                cancel,
                pill("Borrar historial", None, theme::danger(p), Color::WHITE, Some(Message::ConfirmClearHistory)),
            ]
            .spacing(8),
        ]
        .spacing(16)
        .into(),
    };

    let card = container(content).padding(24).width(430).style(theme::card(p));
    opaque(
        mouse_area(center(opaque(card)).style(theme::scrim(p)))
            .on_press(Message::ModalClose),
    )
}

fn toast<'a>(app: &'a App, t: &'a str, alpha: f32) -> Element<'a, Message> {
    let p = app.pal;
    let a = alpha.clamp(0.0, 1.0);
    let lift = (1.0 - a) * 14.0;
    let fg = Color { a: p.text.a * a, ..p.text };
    let chip = container(text(t).size(13).font(SEMIBOLD).color(fg))
        .padding(Padding::new(10.0).left(18).right(18))
        .style(theme::toast_card(p, a));
    container(chip)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::End)
        .padding(Padding::ZERO.bottom((player::BAR_H + 2.0 * GAP + 12.0 - lift).max(4.0)))
        .into()
}
