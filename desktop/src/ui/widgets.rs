//! Piezas reutilizables: portadas con sombra, mosaicos 2×2, ecualizador animado,
//! badge explícito «E», tarjetas estilo Spotify/iOS y filas de canción.

use super::icons::{Icon, icon};
use super::theme::{self, BOLD, MEDIUM, Pal, SEMIBOLD};
use crate::app::{App, ListRef, Message, Route};
use crate::art::{self, ArtSize, ArtState};
use crate::model::*;
use iced::widget::text::Wrapping;
use iced::widget::{Space, button, column, container, hover, image, mouse_area, row, scrollable, sensor, space, text};
use iced::{Alignment, Color, ContentFit, Element, Length, Padding, mouse};

pub const CARD_W: f32 = 186.0;
pub const CARD_H: f32 = 250.0;
pub const ROW_H: f32 = 58.0;

pub fn fmt_time(secs: f64) -> String {
    if !secs.is_finite() || secs <= 0.0 {
        return "0:00".into();
    }
    let s = secs as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

pub fn fmt_total(secs: f64) -> String {
    let m = (secs / 60.0).round() as u64;
    if m >= 60 { format!("{} h {} min", m / 60, m % 60) } else { format!("{m} min") }
}

pub fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Detecta y limpia sufijos `[Explicit]` / `(Explicit Version/Lyrics/Content)` igual que iOS, Android y Web.
pub fn clean_explicit(title: &str) -> (String, bool) {
    let patterns = [
        "[explicit version]",
        "(explicit version)",
        "[explicit lyrics]",
        "(explicit lyrics)",
        "[explicit content]",
        "(explicit content)",
        "[explicit]",
        "(explicit)",
    ];
    let lower = title.to_ascii_lowercase();
    for pat in patterns {
        if let Some(idx) = lower.find(pat) {
            let mut out = String::with_capacity(title.len());
            out.push_str(&title[..idx]);
            out.push_str(&title[idx + pat.len()..]);
            let cleaned = out.split_whitespace().collect::<Vec<_>>().join(" ");
            return (if cleaned.is_empty() { title.to_string() } else { cleaned }, true);
        }
    }
    (title.to_string(), false)
}

/// Etiqueta compacta «E» para canciones explícitas.
pub fn explicit_badge<'a>(p: Pal, on_dark: bool) -> Element<'a, Message> {
    let fg = if on_dark { Color::WHITE } else { p.text };
    let el = container(text("E").size(9.5).font(BOLD).color(fg))
        .center(Length::Fixed(15.0));
    if on_dark {
        el.style(theme::explicit_badge_dark()).into()
    } else {
        el.style(theme::explicit_badge(p)).into()
    }
}

/// Título de una línea con badge «E» pegado justo al lado del texto (como iOS/Android/Spotify).
pub fn title_line<'a>(
    raw: &str,
    size: f32,
    font: iced::Font,
    color: Color,
    p: Pal,
    on_dark: bool,
) -> Element<'a, Message> {
    let (clean, explicit) = clean_explicit(raw);
    if !explicit {
        return clipped(line(clean, size).font(font).color(color));
    }
    clipped(
        row![
            container(line(clean, size).font(font).color(color)).clip(true),
            explicit_badge(p, on_dark),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
}

/// Texto de una línea: lo que no cabe se recorta en vez de saltar de renglón.
pub fn line<'a>(content: impl text::IntoFragment<'a>, size: impl Into<iced::Pixels>) -> text::Text<'a> {
    text(content).size(size).wrapping(Wrapping::None)
}

pub fn clipped<'a>(el: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(el).clip(true).width(Length::Fill).into()
}

/// Ecualizador animado de 3 barras (fluido continuo estilo Web/Android).
pub fn eq_bars<'a>(app: &App, color: Color) -> Element<'a, Message> {
    let playing = app.shown().is_some_and(|s| s.playing);
    let t = app.anim_secs() * 5.2;
    let h = |phase: f32, speed: f32| -> f32 {
        if !playing {
            return 4.5;
        }
        let s = (t * speed + phase).sin() * 0.5 + 0.5;
        3.5 + s * 11.5
    };
    let bar = |height: f32| {
        container(Space::new().width(3.0).height(height))
            .style(theme::rounded(color, theme::PILL))
    };
    container(
        row![bar(h(0.0, 1.3)), bar(h(2.1, 1.75)), bar(h(4.2, 1.1))]
            .spacing(2.5)
            .align_y(Alignment::End),
    )
    .width(16)
    .height(16)
    .align_x(Alignment::Center)
    .align_y(Alignment::End)
    .into()
}

/// Portada con carga perezosa y gradiente de respaldo por semilla.
pub fn cover<'a>(app: &'a App, url: Option<&str>, size: f32, radius: f32, class: ArtSize) -> Element<'a, Message> {
    cover_with_seed(app, url, url.unwrap_or("duomusic"), size, radius, class)
}

pub fn cover_with_seed<'a>(
    app: &'a App,
    url: Option<&str>,
    seed: &str,
    size: f32,
    radius: f32,
    class: ArtSize,
) -> Element<'a, Message> {
    cover_with_radius(app, url, seed, size, iced::border::Radius::from(radius), class)
}

fn cover_with_radius<'a>(
    app: &'a App,
    url: Option<&str>,
    seed: &str,
    size: f32,
    radius: iced::border::Radius,
    class: ArtSize,
) -> Element<'a, Message> {
    let p = app.pal;
    let state = url.and_then(|u| app.art.get(&(u.to_string(), class)));
    if let Some(ArtState::Ready(art)) = state {
        return image(art.handle.clone())
            .width(size)
            .height(size)
            .content_fit(ContentFit::Cover)
            .border_radius(radius)
            .into();
    }
    let placeholder: Element<'a, Message> = if url.is_some() {
        container(icon(Icon::Note, (size * 0.34).clamp(13.0, 72.0), p.muted))
            .center(Length::Fixed(size))
            .style(move |_| iced::widget::container::Style {
                background: Some(p.surface_high.into()),
                border: iced::Border { radius, ..Default::default() },
                ..Default::default()
            })
            .into()
    } else {
        let (c1, c2) = art::seed_gradient(seed);
        let a = theme::tone_color(c1, 1.0);
        let b = theme::tone_color(c2, 1.0);
        container(icon(Icon::Note, (size * 0.36).clamp(13.0, 72.0), Color { a: 0.85, ..Color::WHITE }))
            .center(Length::Fixed(size))
            .style(move |_| iced::widget::container::Style {
                background: Some(iced::Background::Gradient(
                    iced::gradient::Linear::new(iced::Radians(2.35)).add_stop(0.0, a).add_stop(1.0, b).into(),
                )),
                border: iced::Border { radius, ..Default::default() },
                ..Default::default()
            })
            .into()
    };
    match (url, state) {
        (Some(u), None) => {
            let owned = u.to_string();
            sensor(placeholder)
                .anticipate(600)
                .on_show(move |_| Message::NeedArt(owned.clone(), class))
                .into()
        }
        _ => placeholder,
    }
}

/// Portada con sombra suave y borde hairline (como las tarjetas y cabeceras de iOS/Android).
pub fn cover_shadow<'a>(
    app: &'a App,
    url: Option<&str>,
    seed: &str,
    size: f32,
    radius: f32,
    class: ArtSize,
    depth: f32,
) -> Element<'a, Message> {
    container(cover_with_seed(app, url, seed, size, radius, class))
        .width(size)
        .height(size)
        .style(theme::art_shadow(app.pal, radius, depth))
        .into()
}

/// Mosaico 2×2 automático para playlists propias con 4 o más portadas distintas (como iOS `PlaylistArt`).
pub fn mosaic_cover<'a>(
    app: &'a App,
    urls: &[&str],
    seed: &str,
    size: f32,
    radius: f32,
    class: ArtSize,
) -> Element<'a, Message> {
    let mut unique: Vec<&str> = Vec::with_capacity(4);
    for &u in urls {
        if !u.is_empty() && !unique.contains(&u) {
            unique.push(u);
            if unique.len() == 4 {
                break;
            }
        }
    }
    if unique.len() < 4 {
        return cover_with_seed(app, unique.first().copied(), seed, size, radius, class);
    }
    let gap = 2.5;
    let pad = 3.0;
    let cell = (size - pad * 2.0 - gap) / 2.0;
    let inner_r = (radius * 0.45).clamp(4.0, 9.0);
    let grid = column![
        row![
            cover_with_seed(app, Some(unique[0]), seed, cell, inner_r, class),
            cover_with_seed(app, Some(unique[1]), seed, cell, inner_r, class),
        ]
        .spacing(gap),
        row![
            cover_with_seed(app, Some(unique[2]), seed, cell, inner_r, class),
            cover_with_seed(app, Some(unique[3]), seed, cell, inner_r, class),
        ]
        .spacing(gap),
    ]
    .spacing(gap);
    container(grid)
        .width(size)
        .height(size)
        .padding(pad)
        .center(Length::Fixed(size))
        .style(theme::rounded(app.pal.surface_high, radius))
        .into()
}

/// Portada degradada violeta con corazón para «Me gusta».
pub fn liked_cover<'a>(size: f32, radius: f32) -> Element<'a, Message> {
    container(icon(Icon::HeartFull, (size * 0.44).clamp(16.0, 88.0), Color::WHITE))
        .center(Length::Fixed(size))
        .style(theme::liked_art(radius))
        .into()
}

/// Portada degradada índigo para «Descargas».
pub fn downloads_cover<'a>(size: f32, radius: f32) -> Element<'a, Message> {
    container(icon(Icon::ArrowDown, (size * 0.44).clamp(16.0, 84.0), Color::WHITE))
        .center(Length::Fixed(size))
        .style(theme::downloads_art(radius))
        .into()
}

/// Tono de la portada, si ya está cargada.
pub fn tone_of(app: &App, url: Option<&str>) -> Option<[f32; 3]> {
    let url = url?;
    for class in [ArtSize::Big, ArtSize::Card, ArtSize::Thumb] {
        if let Some(ArtState::Ready(a)) = app.art.get(&(url.to_string(), class)) {
            return Some(a.tone);
        }
    }
    None
}

/// Paleta de 4 cuadrantes de la portada (para vista inmersiva).
pub fn quadrants_of(app: &App, url: Option<&str>) -> Option<[[f32; 3]; 4]> {
    let url = url?;
    for class in [ArtSize::Big, ArtSize::Card, ArtSize::Thumb] {
        if let Some(ArtState::Ready(a)) = app.art.get(&(url.to_string(), class)) {
            return Some(a.quadrants);
        }
    }
    None
}

/// Textura difuminada de la portada grande (si ya cargó).
pub fn backdrop_of(app: &App, url: Option<&str>) -> Option<image::Handle> {
    let url = url?;
    if let Some(ArtState::Ready(a)) = app.art.get(&(url.to_string(), ArtSize::Big)) {
        return a.backdrop.clone();
    }
    None
}

pub fn icon_btn<'a>(i: Icon, size: f32, p: Pal, active: bool, msg: Option<Message>) -> Element<'a, Message> {
    let color = if active { p.accent } else { p.muted };
    let enabled = msg.is_some();
    let tint = if enabled { color } else { iced::Color { a: p.muted.a * 0.38, ..p.muted } };
    let content = container(icon(i, size, tint)).center(Length::Fixed(size + 14.0));
    button(content).padding(0).style(theme::ghost(p, active)).on_press_maybe(msg).into()
}

pub fn pill<'a>(
    label: &'a str,
    i: Option<Icon>,
    style: impl Fn(&iced::Theme, button::Status) -> button::Style + 'a,
    fg: iced::Color,
    msg: Option<Message>,
) -> Element<'a, Message> {
    let mut content = row![].spacing(8).align_y(Alignment::Center);
    if let Some(i) = i {
        content = content.push(icon(i, 16.0, fg));
    }
    content = content.push(text(label).size(13.5).font(SEMIBOLD));
    button(content).padding(Padding::new(9.0).left(16).right(16)).style(style).on_press_maybe(msg).into()
}

pub fn section_title<'a>(t: impl text::IntoFragment<'a>, p: Pal) -> Element<'a, Message> {
    text(t).size(21).font(BOLD).color(p.text).into()
}

pub fn subtle<'a>(t: impl text::IntoFragment<'a>, p: Pal) -> text::Text<'a> {
    text(t).size(13).color(p.muted)
}

/// Botón de reproducir que flota sobre una portada al pasar el ratón (estilo Spotify Windows).
fn play_overlay<'a>(p: Pal, msg: Message) -> Element<'a, Message> {
    let b = button(container(icon(Icon::Play, 20.0, Color::WHITE)).center(Length::Fixed(46.0)))
        .padding(0)
        .style(theme::play_solid(Color::WHITE, p.accent_solid))
        .on_press(msg);
    container(b)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_right(Length::Fill)
        .align_bottom(Length::Fill)
        .padding(10)
        .into()
}

pub fn album_card<'a>(app: &'a App, a: &'a Album) -> Element<'a, Message> {
    let sub = match (a.artist.as_deref().filter(|s| !s.is_empty()), a.year) {
        (Some(ar), Some(y)) => format!("{ar} · {y}"),
        (Some(ar), None) => ar.to_string(),
        (None, Some(y)) => y.to_string(),
        (None, None) => String::new(),
    };
    tile(
        app,
        a.cover_url.as_deref(),
        false,
        a.title.clone(),
        sub,
        Message::Go(Route::Album(a.id.clone())),
        Some(Message::PlayAlbum(a.id.clone())),
    )
}

pub fn saved_album_card<'a>(app: &'a App, a: &'a SavedAlbum) -> Element<'a, Message> {
    let sub = match (a.artist.as_deref().filter(|s| !s.is_empty()), a.year) {
        (Some(ar), Some(y)) => format!("{ar} · {y}"),
        (Some(ar), None) => ar.to_string(),
        (None, Some(y)) => y.to_string(),
        (None, None) => String::new(),
    };
    tile(
        app,
        a.cover_url.as_deref(),
        false,
        a.title.clone(),
        sub,
        Message::Go(Route::Album(a.id.clone())),
        Some(Message::PlayAlbum(a.id.clone())),
    )
}

pub fn artist_card<'a>(app: &'a App, a: &'a Artist) -> Element<'a, Message> {
    tile(
        app,
        a.image_url.as_deref(),
        true,
        a.name.clone(),
        "Artista".to_string(),
        Message::Go(Route::Artist(a.id.clone())),
        Some(Message::PlayArtist(a.id.clone())),
    )
}

pub fn followed_artist_card<'a>(app: &'a App, a: &'a FollowedArtist) -> Element<'a, Message> {
    tile(
        app,
        a.image_url.as_deref(),
        true,
        a.name.clone(),
        "Artista".to_string(),
        Message::Go(Route::Artist(a.id.clone())),
        Some(Message::PlayArtist(a.id.clone())),
    )
}

pub fn playlist_card<'a>(app: &'a App, pl: &'a Playlist) -> Element<'a, Message> {
    let sub = pl.track_count.map(|n| plural(n as usize, "canción", "canciones")).unwrap_or_else(|| "Playlist".into());
    tile(
        app,
        pl.cover_url.as_deref(),
        false,
        pl.title.clone(),
        sub,
        Message::Go(Route::Playlist(pl.id.clone())),
        Some(Message::PlayPlaylist(pl.id.clone())),
    )
}

pub fn item_card<'a>(app: &'a App, item: &'a Item) -> Element<'a, Message> {
    match item {
        Item::Album(a) => album_card(app, a),
        Item::Artist(a) => artist_card(app, a),
        Item::Playlist(pl) => playlist_card(app, pl),
    }
}

/// Recorta con puntos suspensivos cuando el texto excede el ancho visual de una tarjeta.
fn truncate_ellipsis(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}…", head.trim_end())
    } else {
        head
    }
}

/// Tarjeta genérica de tamaño fijo con sombra suave y botón de reproducción flotante.
pub fn tile<'a>(
    app: &'a App,
    url: Option<&str>,
    round: bool,
    title: String,
    subtitle: String,
    open: Message,
    play: Option<Message>,
) -> Element<'a, Message> {
    let p = app.pal;
    let side = CARD_W - 22.0;
    let radius = if round { side / 2.0 } else { theme::R_LG };
    let art = if round {
        cover_with_seed(app, url, &title, side, radius, ArtSize::Card)
    } else {
        cover_shadow(app, url, &title, side, radius, ArtSize::Card, 12.0)
    };
    let art: Element<'a, Message> = match play {
        Some(msg) => hover(art, play_overlay(p, msg)),
        None => art,
    };
    let (clean_t, explicit) = clean_explicit(&title);
    let shown_t = truncate_ellipsis(&clean_t, if explicit { 17 } else { 20 });
    let shown_sub = truncate_ellipsis(&subtitle, 24);
    let title_el: Element<'a, Message> = if round {
        container(clipped(line(shown_t, 14).font(SEMIBOLD).color(p.text))).center_x(Length::Fill).into()
    } else if explicit {
        clipped(
            row![
                container(line(shown_t, 14.0).font(SEMIBOLD).color(p.text)).clip(true),
                explicit_badge(p, false),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
    } else {
        clipped(line(shown_t, 14.0).font(SEMIBOLD).color(p.text))
    };
    let sub_el: Element<'a, Message> = if round {
        container(clipped(line(shown_sub, 12.5).color(p.muted))).center_x(Length::Fill).into()
    } else {
        clipped(line(shown_sub, 12.5).color(p.muted))
    };
    let body = column![
        art,
        Space::new().height(11),
        title_el,
        Space::new().height(3),
        sub_el,
    ]
    .width(Length::Fixed(side));
    button(body).padding(11).width(Length::Fixed(CARD_W)).style(theme::tile(p)).on_press(open).into()
}

/// Estantería con desplazamiento horizontal (estilo iOS/Android/Spotify).
pub fn shelf<'a>(app: &'a App, title: &'a str, items: &'a [Item], see_all: Option<Route>) -> Element<'a, Message> {
    let p = app.pal;
    let mut head = row![section_title(title, p), space().width(Length::Fill)].align_y(Alignment::Center);
    if let Some(route) = see_all {
        head = head.push(
            button(
                row![text("Mostrar todo").size(12.5).font(SEMIBOLD), icon(Icon::ChevronRight, 13.0, p.muted)]
                    .spacing(2)
                    .align_y(Alignment::Center),
            )
            .padding(Padding::new(4.0).left(8).right(4))
            .style(theme::link(p, p.muted))
            .on_press(Message::Go(route)),
        );
    }
    let cards = row(items.iter().take(24).map(|i| item_card(app, i))).spacing(8);
    column![
        container(head).padding(Padding::ZERO.left(6).right(6)),
        scrollable(cards)
            .direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::hidden()))
            .width(Length::Fill),
    ]
    .spacing(10)
    .into()
}

/// Cuadrícula virtualizada de tarjetas: solo construye las filas visibles.
pub fn card_grid<'a, T>(
    app: &'a App,
    items: &'a [T],
    width: f32,
    top_offset: f32,
    card: impl Fn(&'a App, &'a T) -> Element<'a, Message>,
) -> Element<'a, Message> {
    let gap = 8.0;
    let step = CARD_W + gap;
    let columns = (((width + gap) / step).floor() as usize).max(1);
    let rows = items.len().div_ceil(columns);
    let row_h = CARD_H + gap;
    let scroll = (app.scroll_y - top_offset).max(0.0);
    let first = ((scroll / row_h).floor() as usize).saturating_sub(2);
    let last = (((scroll + app.viewport_h) / row_h).ceil() as usize + 2).min(rows);
    let mut col = column![Space::new().height(first as f32 * row_h)].spacing(gap);
    for r in first..last {
        let start = r * columns;
        let end = (start + columns).min(items.len());
        let cells = row(items[start..end].iter().map(|i| card(app, i))).spacing(gap);
        col = col.push(container(cells).height(CARD_H));
    }
    col.push(Space::new().height(rows.saturating_sub(last) as f32 * row_h)).into()
}

pub struct RowOptions {
    pub show_cover: bool,
    pub show_album: bool,
    /// Muestra el número de pista del álbum en lugar de la posición.
    pub album_numbers: bool,
}

/// Cabecera de tabla estilo Spotify escritorio (`#`, `TÍTULO`, `ÁLBUM`, duración).
pub fn track_table_header<'a>(app: &'a App, show_album: bool) -> Element<'a, Message> {
    let p = app.pal;
    let mut r = row![
        container(text("#").size(11.5).font(SEMIBOLD).color(p.muted)).center_x(Length::Fixed(32.0)),
        container(text("TÍTULO").size(11).font(SEMIBOLD).color(p.muted)).width(Length::FillPortion(5)),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    if show_album && super::pages::content_width(app) >= 620.0 {
        r = r.push(container(text("ÁLBUM").size(11).font(SEMIBOLD).color(p.muted)).width(Length::FillPortion(3)));
    }
    r = r
        .push(Space::new().width(31))
        .push(container(icon(Icon::Clock, 13.5, p.muted)).width(46).align_right(Length::Fixed(46.0)))
        .push(Space::new().width(31));
    column![
        container(r).padding(Padding::ZERO.left(10).right(10).bottom(8)),
        container(Space::new().width(Length::Fill).height(1)).style(theme::bg(p.line)),
    ]
    .spacing(0)
    .into()
}

/// Lista virtualizada de canciones. `top_offset` es lo que hay encima de ella en la página.
pub fn track_list<'a>(
    app: &'a App,
    tracks: &'a [Track],
    list: ListRef,
    opts: RowOptions,
    top_offset: f32,
) -> Element<'a, Message> {
    let total = tracks.len();
    let (first, last) = if total <= 120 {
        (0, total)
    } else {
        let scroll = (app.scroll_y - top_offset).max(0.0);
        let first = ((scroll / ROW_H) as usize).saturating_sub(20);
        (first, (first + (app.viewport_h / ROW_H) as usize + 40).min(total))
    };
    let mut col = column![Space::new().height(first as f32 * ROW_H)].spacing(2);
    for (i, t) in tracks.iter().enumerate().take(last).skip(first) {
        col = col.push(single_row(app, t, list, i, &opts));
    }
    col.push(Space::new().height((total - last) as f32 * ROW_H)).into()
}

pub fn is_current(app: &App, t: &Track) -> bool {
    app.shown().is_some_and(|s| s.track.id == t.id)
}

pub fn single_row<'a>(app: &'a App, t: &'a Track, list: ListRef, i: usize, opts: &RowOptions) -> Element<'a, Message> {
    let p = app.pal;
    let hovered = app.hover_row == Some((list, i));
    let current = is_current(app, t);
    let fav = app.library.is_favorite(&t.id);

    let lead: Element<'a, Message> = if hovered {
        let (ic, msg) = if current && app.shown().is_some_and(|s| s.playing) {
            (Icon::Pause, Message::TogglePlay)
        } else {
            (Icon::Play, Message::PlayAt(list, i))
        };
        button(container(icon(ic, 15.0, p.text)).center(Length::Fixed(32.0)))
            .padding(0)
            .style(theme::ghost(p, false))
            .on_press(msg)
            .into()
    } else if current {
        container(eq_bars(app, p.accent)).center(Length::Fixed(32.0)).into()
    } else {
        let n = if opts.album_numbers { t.track.unwrap_or(i as i64 + 1) } else { i as i64 + 1 };
        container(text(n).size(13).font(MEDIUM).color(p.muted)).center(Length::Fixed(32.0)).into()
    };

    let title_color = if current { p.accent } else { p.text };
    let artist = t.artist_line();
    let artist_el: Element<'a, Message> = if !artist.is_empty() {
        button(line(artist, 12.5))
            .padding(0)
            .style(theme::link(p, p.muted))
            .on_press(Message::OpenArtistOf(t.clone()))
            .into()
    } else {
        Space::new().height(0).into()
    };
    let info = column![
        title_line(t.title.as_str(), 14.0, if current { SEMIBOLD } else { MEDIUM }, title_color, p, false),
        clipped(artist_el),
    ]
    .spacing(2)
    .width(Length::FillPortion(5));

    let mut r = row![lead].spacing(12).align_y(Alignment::Center).height(ROW_H);
    if opts.show_cover {
        r = r.push(cover_with_seed(app, t.cover(), &t.title, 42.0, theme::R_SM + 1.0, ArtSize::Thumb));
    }
    r = r.push(info);
    if opts.show_album && super::pages::content_width(app) >= 620.0 {
        let album = t.album.as_deref().unwrap_or("");
        let el: Element<'a, Message> = match t.album_id.as_deref().filter(|a| !a.is_empty()) {
            Some(id) => button(line(album, 13))
                .padding(0)
                .style(theme::link(p, p.muted))
                .on_press(Message::Go(Route::Album(id.to_string())))
                .into(),
            None => line(album, 13).color(p.muted).into(),
        };
        r = r.push(container(clipped(el)).width(Length::FillPortion(3)));
    }
    let heart: Element<'a, Message> = if hovered || fav {
        icon_btn(if fav { Icon::HeartFull } else { Icon::Heart }, 16.5, p, fav, Some(Message::ToggleFavoriteAt(list, i)))
    } else {
        Space::new().width(31).height(31).into()
    };
    let more: Element<'a, Message> = if hovered {
        icon_btn(Icon::More, 16.5, p, false, Some(Message::OpenMenu(list, i)))
    } else {
        Space::new().width(31).height(31).into()
    };
    if app.offline_index.get(&t.id).is_some() {
        r = r.push(
            container(icon(Icon::ArrowDown, 11.5, p.accent))
                .center(Length::Fixed(20.0))
                .style(theme::rounded(p.primary_container, theme::PILL)),
        );
    }
    let duration = container(text(fmt_time(t.duration_secs())).size(13).color(p.muted))
        .width(46)
        .align_right(Length::Fixed(46.0));
    r = r.push(heart).push(duration).push(more);

    let styled = container(r).padding(Padding::ZERO.left(10).right(10)).style(move |th: &iced::Theme| {
        if current {
            theme::rounded(p.active_row, theme::R_LG)(th)
        } else if hovered {
            theme::rounded(p.fill, theme::R_LG)(th)
        } else {
            iced::widget::container::Style::default()
        }
    });
    mouse_area(styled)
        .on_enter(Message::HoverRow(Some((list, i))))
        .on_exit(Message::HoverRow(None))
        .on_double_click(Message::PlayAt(list, i))
        .on_right_press(Message::OpenMenu(list, i))
        .interaction(mouse::Interaction::Pointer)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formato_de_tiempo() {
        assert_eq!(fmt_time(0.0), "0:00");
        assert_eq!(fmt_time(-3.0), "0:00");
        assert_eq!(fmt_time(f64::NAN), "0:00");
        assert_eq!(fmt_time(65.9), "1:05");
        assert_eq!(fmt_time(3725.0), "1:02:05");
        assert_eq!(fmt_total(3725.0), "1 h 2 min");
        assert_eq!(fmt_total(120.0), "2 min");
    }

    #[test]
    fn plurales() {
        assert_eq!(plural(1, "canción", "canciones"), "1 canción");
        assert_eq!(plural(0, "canción", "canciones"), "0 canciones");
    }

    #[test]
    fn limpia_explicit() {
        assert_eq!(clean_explicit("Noche [Explicit]"), ("Noche".into(), true));
        assert_eq!(clean_explicit("Luz (Explicit Version)"), ("Luz".into(), true));
        assert_eq!(clean_explicit("Cristal"), ("Cristal".into(), false));
    }
}
