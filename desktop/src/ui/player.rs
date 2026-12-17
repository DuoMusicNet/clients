//! Barra de reproducción estilo Spotify Windows, panel lateral con pestañas Cola/Letra
//! y vista inmersiva atmosférica (portada difuminada, controles de vidrio, letras con
//! profundidad y puntos de pausa instrumental estilo iOS/Android).

use super::icons::{Icon, icon};
use super::theme::{self, BOLD, MEDIUM, Pal, SEMIBOLD};
use super::widgets::*;
use crate::app::{App, LYRICS_SCROLL, ListRef, LyricsState, Message, NpSideTab, SidePanel};
use crate::art::ArtSize;
use crate::lyrics::{self, Fragment, Line, Lyrics};
use crate::model::Track;
use crate::queue::Repeat;
use iced::alignment;
use iced::widget::text::Span;
use iced::widget::{Space, button, column, container, hover, image, mouse_area, rich_text, row, scrollable, sensor, slider, space, stack, text};
use iced::{Alignment, Color, ContentFit, Element, Length, Padding, mouse};

pub const BAR_H: f32 = 80.0;
const QUEUE_SHOWN: usize = 300;
/// Pausa mínima (segundos) entre versos para mostrar puntos animados `•••` (como iOS `PauseDots`).
const PAUSE_DOTS_GAP: f64 = 7.0;

fn pct(app: &App) -> (f32, f32) {
    let max = app.shown_duration().max(1.0) as f32;
    let value = app.scrub.unwrap_or(app.shown_position() as f32).clamp(0.0, max);
    (value, max)
}

fn quality_label(app: &App) -> Option<(String, bool)> {
    if app.connect.selected.is_some() {
        return None;
    }
    let codec = app.info.codec.as_deref()?.to_ascii_uppercase();
    let codec = codec.split('_').next().unwrap_or(&codec).to_string();
    let lossless = matches!(codec.as_str(), "FLAC" | "ALAC" | "PCM" | "WAV" | "AIFF");
    let mut label = if lossless { format!("LOSSLESS · {codec}") } else { codec };
    if lossless {
        if let Some(rate) = app.info.sample_rate {
            let khz = rate as f32 / 1000.0;
            label = if app.info.bits.is_some_and(|b| b > 0) {
                format!("{label} {}/{khz:.1} kHz", app.info.bits.unwrap_or(0))
            } else {
                format!("{label} {khz:.1} kHz")
            };
        }
    } else if let Some(b) = app.info.bitrate {
        label = format!("{label} · {b} kbps");
    }
    Some((label, lossless))
}

fn scrubber<'a>(app: &App, fill: Color, hover_fill: Color, rest: Color, knob: Color) -> Element<'a, Message> {
    let (value, max) = pct(app);
    slider(0.0..=max, value, Message::ScrubMove)
        .on_release(Message::ScrubEnd)
        .step(0.1f32)
        .height(14)
        .style(theme::bar(fill, hover_fill, rest, knob))
        .into()
}

fn repeat_icon(r: Repeat) -> Icon {
    if r == Repeat::One { Icon::RepeatOne } else { Icon::Repeat }
}

/// Botón con punto indicador debajo cuando está activo (estilo iOS/Spotify).
fn dot_icon_btn<'a>(i: Icon, size: f32, p: Pal, active: bool, msg: Option<Message>) -> Element<'a, Message> {
    let dot_color = if active { p.accent } else { Color::TRANSPARENT };
    column![
        icon_btn(i, size, p, active, msg),
        container(Space::new().width(4).height(4)).style(theme::rounded(dot_color, theme::PILL)),
    ]
    .spacing(1)
    .align_x(Alignment::Center)
    .into()
}

pub fn bar(app: &App) -> Element<'_, Message> {
    let p = app.pal;
    let shown = app.shown();
    let track = shown.as_ref().map(|s| s.track);
    let has = track.is_some();
    let (shuffle, repeat, playing, buffering) =
        shown.as_ref().map_or((false, Repeat::Off, false, false), |s| (s.shuffle, s.repeat, s.playing, s.buffering));

    // Izquierda: portada con hover para expandir, título + badge E, artista, corazón y menú «…».
    let left: Element<'_, Message> = match track {
        Some(t) => {
            let artist_str = t.artist_line();
            let artist: Element<'_, Message> = if !artist_str.is_empty() {
                button(line(artist_str, 12.5))
                    .padding(0)
                    .style(theme::link(p, p.muted))
                    .on_press(Message::OpenArtistOf(t.clone()))
                    .into()
            } else {
                Space::new().height(0).into()
            };
            let fav = app.library.is_favorite(&t.id);
            let art_base = cover_shadow(app, t.cover(), &t.title, 56.0, theme::R_MD, ArtSize::Thumb, 10.0);
            let expand_overlay = container(
                container(icon(Icon::Expand, 14.0, Color::WHITE))
                    .center(Length::Fixed(26.0))
                    .style(theme::rounded(Color { a: 0.65, ..Color::BLACK }, theme::PILL)),
            )
            .width(56)
            .height(56)
            .align_right(56)
            .align_top(56)
            .padding(4);
            let art_btn = button(hover(art_base, expand_overlay))
                .padding(0)
                .style(theme::link(p, p.text))
                .on_press(Message::ToggleNowPlaying);
            let info_col = container(
                column![
                    title_line(t.title.as_str(), 14.0, SEMIBOLD, p.text, p, false),
                    clipped(artist),
                ]
                .spacing(3),
            )
            .max_width(210.0)
            .clip(true);
            let left_row = row![
                art_btn,
                info_col,
                Space::new().width(2),
                icon_btn(if fav { Icon::HeartFull } else { Icon::Heart }, 17.5, p, fav, Some(Message::ToggleFavorite(t.clone()))),
                icon_btn(Icon::More, 16.0, p, false, Some(Message::OpenTrackMenuFor(t.clone()))),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            mouse_area(left_row)
                .on_right_press(Message::OpenTrackMenuFor(t.clone()))
                .into()
        }
        None => row![
            container(icon(Icon::Note, 18.0, p.muted))
                .center(Length::Fixed(48.0))
                .style(theme::rounded(p.surface_high, theme::R_MD)),
            column![
                text("Sin reproducción").size(13.5).font(MEDIUM).color(p.muted),
                text("Elige una canción para empezar").size(12).color(Color { a: 0.7, ..p.muted }),
            ]
            .spacing(2),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .into(),
    };

    // Centro: transporte y barra de progreso (respeta `can_next` y `remote_busy`).
    let busy = app.remote_busy();
    let can_next = shown.as_ref().is_some_and(|s| s.can_next);
    let toggle_icon = if playing { Icon::Pause } else { Icon::Play };
    let play = button(
        container(icon(toggle_icon, 19.0, if p.dark { p.bg } else { Color::WHITE })).center(Length::Fixed(38.0)),
    )
    .padding(0)
    .style(theme::play_solid(if p.dark { p.bg } else { Color::WHITE }, if p.dark { p.text } else { p.accent_solid }))
    .on_press_maybe((has && !busy).then_some(Message::TogglePlay));
    let transport = row![
        dot_icon_btn(Icon::Shuffle, 16.0, p, shuffle, (has && !busy).then_some(Message::ToggleShuffle)),
        icon_btn(Icon::Prev, 19.0, p, false, (has && !busy).then_some(Message::Previous)),
        play,
        icon_btn(Icon::Next, 19.0, p, false, (has && !busy && can_next).then_some(Message::Next)),
        dot_icon_btn(repeat_icon(repeat), 16.0, p, repeat != Repeat::Off, (has && !busy).then_some(Message::CycleRepeat)),
    ]
    .spacing(12)
    .align_y(Alignment::Center);

    let (value, max) = pct(app);
    let elapsed = if buffering && app.scrub.is_none() { "···".to_string() } else { fmt_time(value as f64) };
    let right_time = if app.show_remaining && app.shown_duration() > 0.0 {
        format!("-{}", fmt_time((max - value) as f64))
    } else {
        fmt_time(app.shown_duration())
    };
    let progress = row![
        container(text(elapsed).size(11.5).font(MEDIUM).color(p.muted)).width(44).align_right(Length::Fixed(44.0)),
        scrubber(app, p.text, p.accent, p.track, p.text),
        button(container(text(right_time).size(11.5).font(MEDIUM).color(p.muted)).width(44))
            .padding(0)
            .style(theme::link(p, p.muted))
            .on_press(Message::ToggleRemaining),
    ]
    .spacing(9)
    .align_y(Alignment::Center);
    let center = column![container(transport).center_x(Length::Fill), progress].spacing(5).align_x(Alignment::Center);

    // Derecha: Dolby Atmos / calidad, Connect, Letra, Cola, volumen y expandir.
    let mut right = row![].spacing(3).align_y(Alignment::Center);
    if app.info.spatial && app.connect.selected.is_none() {
        right = right.push(
            container(line("DOLBY ATMOS", 9.5).font(BOLD).color(Color::WHITE))
                .padding(Padding::new(3.5).left(7).right(7))
                .style(theme::rounded(p.accent_solid, 5.0)),
        );
        right = right.push(Space::new().width(4));
    }
    if let Some((q, lossless)) = quality_label(app) {
        let fg = if lossless { p.accent } else { p.muted };
        let bg = if lossless { p.primary_container } else { p.surface_high };
        right = right.push(
            container(line(q, 10.0).font(BOLD).color(fg))
                .padding(Padding::new(3.5).left(8).right(8))
                .style(theme::rounded(bg, 5.0)),
        );
        right = right.push(Space::new().width(5));
    }
    let (vol, volume_enabled) = shown
        .as_ref()
        .map_or((if app.muted { 0.0 } else { app.volume }, true), |s| (if s.muted { 0.0 } else { s.volume }, s.volume_enabled));
    let remote_active = app.connect.selected.is_some();
    // Siempre visible en su sitio fijo para que los iconos de la derecha nunca salten ni bailen.
    right = right.push(icon_btn(
        Icon::Devices,
        17.0,
        p,
        remote_active || app.devices_open || app.jam.room.is_some(),
        Some(Message::ToggleDevices),
    ));
    if let Some(sleep_lbl) = app.sleep_remaining_label() {
        right = right.push(
            button(row![icon(Icon::Clock, 13.5, p.accent), text(sleep_lbl).size(11.5).font(SEMIBOLD).color(p.accent)].spacing(4).align_y(Alignment::Center))
                .padding(Padding::new(4.0).left(8).right(8))
                .style(theme::secondary(p))
                .on_press(Message::ToggleSleepMenu),
        );
    } else {
        right = right.push(icon_btn(Icon::Clock, 16.0, p, app.sleep_open, Some(Message::ToggleSleepMenu)));
    }
    right = right
        .push(icon_btn(Icon::Quote, 16.5, p, app.panel == Some(SidePanel::Lyrics), Some(Message::TogglePanel(SidePanel::Lyrics))))
        .push(icon_btn(Icon::Queue, 16.5, p, app.panel == Some(SidePanel::Queue), Some(Message::TogglePanel(SidePanel::Queue))))
        .push(icon_btn(
            if vol <= 0.0 { Icon::Mute } else { Icon::Volume },
            16.5,
            p,
            false,
            volume_enabled.then_some(Message::ToggleMute),
        ));
    if volume_enabled {
        right = right.push(
            container(
                slider(0.0..=1.0, vol, Message::Volume)
                    .step(0.01f32)
                    .height(14)
                    .style(theme::bar(p.text, p.accent, p.track, p.text)),
            )
            .width(88),
        );
    } else {
        right = right.push(Space::new().width(88));
    }
    right = right.push(icon_btn(Icon::Expand, 15.5, p, app.now_playing, has.then_some(Message::ToggleNowPlaying)));

    let body = row![
        container(left).width(Length::FillPortion(3)),
        container(center).width(Length::FillPortion(4)),
        container(right).width(Length::FillPortion(3)).align_x(Alignment::End),
    ]
    .spacing(20)
    .align_y(Alignment::Center);

    container(body)
        .height(BAR_H)
        .width(Length::Fill)
        .padding(Padding::new(0.0).left(16).right(16))
        .center_y(BAR_H)
        .style(theme::player_dock(p))
        .into()
}

// ---- Panel lateral derecho (Cola y Letras con pestañas limpias)

pub fn panel(app: &App) -> Element<'_, Message> {
    let p = app.pal;
    let active = app.shown_panel();
    let w = (super::PANEL_W * app.panel_progress().clamp(0.0, 1.0)).max(1.0);
    let tab = |label: &'static str, which: SidePanel| {
        let on = active == which;
        button(text(label).size(13).font(SEMIBOLD))
            .padding(Padding::new(6.0).left(13).right(13))
            .style(theme::segment(p, on))
            .on_press(Message::TogglePanel(if on { which } else { which }))
    };
    let close = icon_btn(Icon::Close, 15.0, p, false, Some(Message::TogglePanel(active)));

    let (items, index) = app.shown_queue();
    let has_upcoming = index.is_some_and(|i| i + 1 < items.len());
    let mut header_row = row![
        tab("Cola", SidePanel::Queue),
        tab("Letra", SidePanel::Lyrics),
        space().width(Length::Fill),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    if active == SidePanel::Queue && !items.is_empty() {
        if app.connect.selected.is_none() && app.settings.personalization() {
            header_row = header_row.push(icon_btn(
                Icon::Flame,
                15.5,
                p,
                false,
                Some(Message::OpenDjEditQueue),
            ));
        }
        header_row = header_row.push(icon_btn(
            Icon::PlaylistAdd,
            15.5,
            p,
            false,
            Some(Message::SaveQueueAsPlaylist),
        ));
    }
    if active == SidePanel::Queue && has_upcoming {
        header_row = header_row.push(
            button(text("Vaciar").size(12).font(SEMIBOLD))
                .padding(Padding::new(5.0).left(10).right(10))
                .style(theme::secondary(p))
                .on_press(Message::QueueClearUpcoming),
        );
    }
    header_row = header_row.push(close);

    let header = container(header_row)
        .padding(Padding::new(12.0).left(14).right(10))
        .height(56)
        .center_y(56);

    let body = match active {
        SidePanel::Queue => queue_body(app, false),
        SidePanel::Lyrics => lyrics_panel_body(app),
    };
    container(column![header, body])
        .width(w)
        .height(Length::Fill)
        .style(theme::shell(p))
        .clip(true)
        .into()
}

fn queue_body(app: &App, on_dark: bool) -> Element<'_, Message> {
    let p = app.pal;
    let (items, index) = app.shown_queue();
    let idx = index.unwrap_or(0);
    let muted = if on_dark { Color { a: 0.65, ..Color::WHITE } } else { p.muted };

    if items.is_empty() {
        let (title, hint) = match app.remote_device() {
            Some(d) if d.is_idle() => ("Dispositivo en espera", "Elige una canción para enviarla aquí"),
            Some(d) if !d.can("queueControl") => ("Cola no disponible", "Este dispositivo no comparte su cola"),
            Some(_) => ("Cargando cola…", "Sincronizando con el dispositivo remoto"),
            None if app.connect.selected.is_some() => ("Dispositivo no disponible", "Reconecta o vuelve a este equipo"),
            None => ("La cola está vacía", "Añade canciones o dale al play para empezar"),
        };
        let badge_bg = if on_dark { Color { a: 0.12, ..Color::WHITE } } else { p.surface_high };
        let fg = if on_dark { Color::WHITE } else { p.text };
        let card = column![
            container(icon(Icon::Queue, 22.0, muted))
                .center(Length::Fixed(52.0))
                .style(theme::rounded(badge_bg, theme::PILL)),
            text(title).size(14.5).font(SEMIBOLD).color(fg).center(),
            text(hint).size(12.5).color(muted).center(),
        ]
        .spacing(8)
        .align_x(Alignment::Center)
        .max_width(240.0);
        return container(card)
            .center(Length::Fill)
            .padding(Padding::new(24.0))
            .into();
    }
    let mut col = column![].spacing(2).padding(Padding::ZERO.left(10).right(10).bottom(18));
    if let Some(ai) = &app.ai_session {
        if ai.for_remote == app.connect.selected {
            let tag = match ai.kind {
                crate::app::AiSessionKind::Radio => "Radio IA",
                crate::app::AiSessionKind::Dj => "DJ Lua",
            };
            let fg = if on_dark { Color::WHITE } else { p.text };
            let badge_row = row![
                icon(Icon::Flame, 14.0, if on_dark { Color::from_rgb(0.69, 0.54, 1.0) } else { p.accent }),
                clipped(line(format!("{tag} · {}", ai.title), 12.5).font(SEMIBOLD).color(fg)),
                icon(Icon::ChevronRight, 13.0, if on_dark { Color { a: 0.7, ..Color::WHITE } } else { p.muted }),
            ]
            .spacing(7)
            .align_y(Alignment::Center);
            let badge_btn: Element<'_, Message> = if on_dark {
                button(badge_row)
                    .width(Length::Fill)
                    .padding(Padding::new(7.0).left(10).right(10))
                    .style(theme::glass(false))
                    .on_press(Message::Go(crate::app::Route::Playlist(ai.id.clone())))
                    .into()
            } else {
                button(badge_row)
                    .width(Length::Fill)
                    .padding(Padding::new(7.0).left(10).right(10))
                    .style(theme::secondary(p))
                    .on_press(Message::Go(crate::app::Route::Playlist(ai.id.clone())))
                    .into()
            };
            col = col.push(container(badge_btn).padding(Padding::ZERO.bottom(6)));
        }
    }
    if let Some(t) = index.and_then(|i| items.get(i)) {
        col = col.push(label_row("Sonando ahora", muted)).push(queue_row(app, t, idx, true, on_dark));
    }
    let upcoming = items.len().saturating_sub(idx + 1);
    if upcoming > 0 {
        col = col.push(label_row("A continuación", muted));
        for (i, t) in items.iter().enumerate().skip(idx + 1).take(QUEUE_SHOWN) {
            col = col.push(queue_row(app, t, i, false, on_dark));
        }
        if upcoming > QUEUE_SHOWN {
            let rest = plural(upcoming - QUEUE_SHOWN, "canción más", "canciones más");
            col = col.push(label_row_owned(format!("Y {rest}"), muted));
        }
    }
    scrollable(col)
        .direction(thin_scrollbar())
        .style(theme::scroll(p))
        .height(Length::Fill)
        .into()
}

pub fn thin_scrollbar() -> scrollable::Direction {
    scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(6).scroller_width(6).margin(2))
}

fn label_row_owned<'a>(t: String, color: Color) -> Element<'a, Message> {
    container(text(t).size(12).color(color)).padding(Padding::new(8.0).left(8)).into()
}

fn label_row<'a>(t: &'a str, color: Color) -> Element<'a, Message> {
    container(text(t).size(11.5).font(BOLD).color(color))
        .padding(Padding::new(8.0).top(12).left(8))
        .into()
}

fn queue_row<'a>(app: &'a App, t: &'a Track, i: usize, current: bool, on_dark: bool) -> Element<'a, Message> {
    let p = app.pal;
    let hovered = app.hover_row == Some((ListRef::Queue, i));
    let accent = if on_dark { Color::from_rgb(0.69, 0.54, 1.0) } else { p.accent };
    let title_color = if current { accent } else if on_dark { Color::WHITE } else { p.text };
    let sub_color = if on_dark { Color { a: 0.65, ..Color::WHITE } } else { p.muted };

    let mut r = row![
        cover_with_seed(app, t.cover(), &t.title, 42.0, theme::R_SM + 1.0, ArtSize::Thumb),
        column![
            title_line(t.title.as_str(), 13.5, if current { SEMIBOLD } else { MEDIUM }, title_color, p, on_dark),
            clipped(line(t.artist_line(), 12).color(sub_color))
        ]
        .spacing(2)
        .width(Length::Fill),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .height(56);

    if current && !hovered {
        r = r.push(container(eq_bars(app, accent)).padding(Padding::ZERO.right(6)));
    } else if hovered && !current {
        let (items, index) = app.shown_queue();
        let idx = index.unwrap_or(0);
        let up = (i > idx + 1).then(|| Message::QueueMove(i, i - 1));
        let down = (i + 1 < items.len()).then(|| Message::QueueMove(i, i + 1));
        r = r
            .push(icon_btn(Icon::ArrowUp, 14.0, p, false, up))
            .push(icon_btn(Icon::ArrowDown, 14.0, p, false, down))
            .push(icon_btn(Icon::Close, 14.0, p, false, Some(Message::QueueRemove(i))));
    } else if hovered && app.connect.selected.is_none() {
        r = r.push(icon_btn(Icon::Close, 14.0, p, false, Some(Message::QueueRemove(i))));
    }

    let bg_active = if on_dark { Color { a: 0.14, ..Color::WHITE } } else { p.active_row };
    let bg_hover = if on_dark { Color { a: 0.08, ..Color::WHITE } } else { p.fill };
    let body = container(r).padding(Padding::ZERO.left(8).right(6)).style(move |th: &iced::Theme| {
        if current {
            theme::rounded(bg_active, theme::R_MD)(th)
        } else if hovered {
            theme::rounded(bg_hover, theme::R_MD)(th)
        } else {
            container::Style::default()
        }
    });
    mouse_area(body)
        .on_enter(Message::HoverRow(Some((ListRef::Queue, i))))
        .on_exit(Message::HoverRow(None))
        .on_double_click(Message::QueueJump(i))
        .on_right_press(Message::OpenMenu(ListRef::Queue, i))
        .interaction(mouse::Interaction::Pointer)
        .into()
}

// ---- Letras estilo iOS / Apple Music (Vitrine: anclaje 28%, barrido suave por palabra,
// coros debajo, duetos izq/der, pausas con respiración + salida y bordes desvanecidos)

#[derive(Clone, Copy)]
struct LyricStyle {
    size: f32,
    active_size: f32,
    active: Color,
    idle: Color,
    spacing: f32,
    side_padding: f32,
}

pub fn lyrics_spacing_for(immersive: bool) -> f32 {
    if immersive { 26.0 } else { 18.0 }
}

fn lyrics_panel_body(app: &App) -> Element<'_, Message> {
    let p = app.pal;
    let style = LyricStyle {
        size: 19.5,
        active_size: 20.5,
        active: p.text,
        idle: p.text,
        spacing: lyrics_spacing_for(false),
        side_padding: 20.0,
    };
    lyrics_body(app, style, p.muted, false)
}

fn lyrics_body<'a>(app: &'a App, st: LyricStyle, status_color: Color, on_dark: bool) -> Element<'a, Message> {
    let p = app.pal;
    let badge_bg = if on_dark { Color { a: 0.12, ..Color::WHITE } } else { p.surface_high };
    let fg = if on_dark { Color::WHITE } else { p.text };
    let status = |title: &'a str, hint: &'a str| -> Element<'a, Message> {
        let block = column![
            container(icon(Icon::Quote, 22.0, status_color))
                .center(Length::Fixed(52.0))
                .style(theme::rounded(badge_bg, theme::PILL)),
            text(title).size(14.5).font(SEMIBOLD).color(fg).center(),
            text(hint).size(12.5).color(status_color).center(),
        ]
        .spacing(8)
        .align_x(Alignment::Center)
        .max_width(240.0);
        container(block)
            .center(Length::Fill)
            .padding(Padding::new(24.0))
            .into()
    };
    if app.shown().is_none() {
        return status("Sin reproducción", "Pon una canción para seguir la letra aquí");
    }
    match &app.lyrics {
        LyricsState::Ready(l) => lyrics_lines(app, l, st, on_dark),
        LyricsState::Loading | LyricsState::Idle => status("Cargando la letra…", "Buscando letra sincronizada"),
        LyricsState::Missing => status("Sin letra disponible", "Esta canción todavía no tiene letra en el servidor"),
        LyricsState::Failed => {
            let retry: Element<'a, Message> = if on_dark {
                pill("Reintentar", None, theme::glass(false), Color::WHITE, Some(Message::RetryLyrics))
            } else {
                pill("Reintentar", None, theme::secondary(p), p.text, Some(Message::RetryLyrics))
            };
            container(
                column![
                    container(icon(Icon::Quote, 22.0, status_color))
                        .center(Length::Fixed(52.0))
                        .style(theme::rounded(badge_bg, theme::PILL)),
                    text("No se ha podido cargar la letra").size(14.5).font(SEMIBOLD).color(fg).center(),
                    retry,
                ]
                .spacing(12)
                .align_x(Alignment::Center),
            )
            .center(Length::Fill)
            .padding(Padding::new(24.0))
            .into()
        }
    }
}

fn lerp(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if (edge1 - edge0).abs() < 1e-5 {
        return if x < edge0 { 0.0 } else { 1.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Atenuación suave en los bordes superior (12 %) e inferior (14 %) de la ventana de letras.
fn viewport_edge_alpha(rel_center: f32, vp_h: f32) -> f32 {
    let top_a = smoothstep(0.0, vp_h * 0.12, rel_center);
    let bot_a = 1.0 - smoothstep(vp_h * 0.86, vp_h, rel_center);
    (top_a * bot_a).clamp(0.08, 1.0)
}

/// Pausa instrumental estilo Apple Music / iOS `PauseDots`:
/// 3 puntos que se encienden en secuencia, respiran cada 4 s (0,85–1,12×)
/// y se hinchan + desvanecen en los últimos 0,35 s antes de la siguiente línea.
fn pause_dots<'a>(t: f64, gap_start: f64, gap_end: f64, breath_secs: f32, font_size: f32, color: Color) -> Element<'a, Message> {
    let span = (gap_end - gap_start).max(0.1);
    let progress = ((t - gap_start) / span).clamp(0.0, 1.0) as f32;
    let left = (gap_end - t).max(0.0) as f32;
    let out = if left < 0.35 { (left / 0.35).clamp(0.0, 1.0) } else { 1.0 };
    let breathe = 0.985 + 0.135 * (breath_secs * std::f32::consts::FRAC_PI_2).sin();
    let exit_swell = if out < 1.0 { 1.0 + (1.0 - out) * 0.22 } else { 1.0 };
    let base_size = (font_size * 0.44).clamp(8.5, 14.5);
    let dot_size = base_size * breathe * exit_swell;
    let gap = base_size * 0.56;

    let dot = |idx: usize| {
        let lit = (progress * 3.0 - idx as f32).clamp(0.0, 1.0);
        let alpha = ((0.30 + 0.70 * lit) * out).clamp(0.0, 1.0);
        container(Space::new().width(dot_size).height(dot_size))
            .style(theme::rounded(Color { a: alpha, ..color }, theme::PILL))
    };
    let row_h = base_size * 1.45;
    container(row![dot(0), dot(1), dot(2)].spacing(gap).align_y(Alignment::Center))
        .height(row_h)
        .center_y(row_h)
        .padding(Padding::ZERO.left(2))
        .into()
}

/// Construye los `Span` de una línea con barrido izquierda→derecha suave dentro de la palabra activa.
fn sweep_spans<'a>(
    frags: &[&'a Fragment],
    t: f64,
    size: f32,
    base_color: Color,
    lit_alpha: f32,
    dim_alpha: f32,
) -> Vec<Span<'a, Message>> {
    let mut spans = Vec::with_capacity(frags.len() + 8);
    let dim_col = Color { a: (base_color.a * dim_alpha).clamp(0.0, 1.0), ..base_color };
    let lit_col = Color { a: (base_color.a * lit_alpha).clamp(0.0, 1.0), ..base_color };
    let mut last_end = frags.iter().find(|f| f.timed).map_or(0.0, |f| f.begin);

    for f in frags {
        let k = if f.timed {
            last_end = f.end;
            lyrics::progress(f.begin, f.end, t)
        } else {
            // Espacios y puntuación de enlace: adoptan el progreso del fragmento previo.
            if t >= last_end { 1.0 } else { 0.0 }
        };

        if !f.timed || k <= 0.001 || k >= 0.999 {
            let c = if k >= 0.999 { lit_col } else { dim_col };
            spans.push(Span::new(f.text.as_str()).color(c).font(BOLD).size(size));
            continue;
        }

        // Palabra en barrido activo: gradiente suave letra a letra (efecto karaoke Apple Music).
        let indices: Vec<(usize, char)> = f.text.char_indices().collect();
        let n = indices.len();
        if n <= 1 {
            let c = lerp(dim_col, lit_col, smoothstep(0.0, 1.0, k));
            spans.push(Span::new(f.text.as_str()).color(c).font(BOLD).size(size));
            continue;
        }
        let edge = 0.16_f32;
        for (idx, &(byte_start, _)) in indices.iter().enumerate() {
            let byte_end = indices.get(idx + 1).map_or(f.text.len(), |&(b, _)| b);
            let pos = (idx as f32 + 0.5) / n as f32;
            let lit = 1.0 - smoothstep(k - edge, k + edge, pos);
            let c = lerp(dim_col, lit_col, lit);
            spans.push(Span::new(&f.text[byte_start..byte_end]).color(c).font(BOLD).size(size));
        }
    }
    spans
}

fn lyric_line<'a>(
    l: &'a Line,
    synced: bool,
    active: bool,
    browsing: bool,
    distance: usize,
    t: f64,
    pop: f32,
    edge_alpha: f32,
    right_align: bool,
    st: LyricStyle,
) -> Element<'a, Message> {
    let pop = pop.clamp(0.0, 1.0);
    let line_size = if synced && active {
        st.size + (st.active_size - st.size) * pop
    } else {
        st.size
    };
    let backing_size = line_size * 0.64;
    let align_h = if right_align { alignment::Horizontal::Right } else { alignment::Horizontal::Left };

    // Curva de contraste estilo Apple Music / iOS `Lyrics.swift`:
    // - Sin sincronizar: todas nítidas (0,90).
    // - Navegando a mano (3 s): todas claras (0,80) para leer cómodamente.
    // - En reproducción: activa al 100%, inactivas legibles y suaves (~0,36 → 0,24).
    let base_fade = if !synced {
        0.90
    } else if active {
        0.42 + 0.58 * pop
    } else if browsing {
        0.80
    } else {
        match distance {
            1 => 0.38,
            2 => 0.32,
            3 => 0.27,
            _ => 0.23,
        }
    };
    let fade = (base_fade * edge_alpha).clamp(0.0, 1.0);
    let word_dim = (0.38 * edge_alpha).clamp(0.0, 1.0);
    let word_lit = (1.0 * edge_alpha).clamp(0.0, 1.0);
    let base_col = if active || !synced { st.active } else { st.idle };

    // Separa voz principal y coros (`x-bg` en TTML por palabra, o `(coro)` al final en letras por línea).
    let main_frags: Vec<&'a Fragment> = l.fragments.iter().filter(|f| !f.background).collect();
    let bg_frags: Vec<&'a Fragment> = l.fragments.iter().filter(|f| f.background).collect();

    let mut stack_col = column![].spacing(4).width(Length::Fill);
    if right_align {
        stack_col = stack_col.align_x(Alignment::End);
    }

    if !l.fragments.is_empty() {
        let has_main = main_frags.iter().any(|f| !f.text.trim().is_empty());
        let has_bg = bg_frags.iter().any(|f| !f.text.trim().is_empty());

        if has_main {
            let el: Element<'a, Message> = if active && synced {
                rich_text(sweep_spans(&main_frags, t, line_size, st.active, word_lit, word_dim))
                    .size(line_size)
                    .line_height(1.22)
                    .align_x(align_h)
                    .width(Length::Fill)
                    .into()
            } else {
                let c = Color { a: base_col.a * fade, ..base_col };
                let spans: Vec<Span<'a, Message>> = main_frags
                    .iter()
                    .map(|f| Span::new(f.text.as_str()).color(c).font(BOLD).size(line_size))
                    .collect();
                rich_text(spans).size(line_size).line_height(1.22).align_x(align_h).width(Length::Fill).into()
            };
            stack_col = stack_col.push(el);
        }

        if has_bg {
            let bg_scale = if has_main { 0.80 } else { 1.0 };
            let el: Element<'a, Message> = if active && synced {
                rich_text(sweep_spans(&bg_frags, t, backing_size, st.active, word_lit * bg_scale, word_dim * bg_scale))
                    .size(backing_size)
                    .line_height(1.20)
                    .align_x(align_h)
                    .width(Length::Fill)
                    .into()
            } else {
                let c = Color { a: base_col.a * fade * bg_scale, ..base_col };
                let spans: Vec<Span<'a, Message>> = bg_frags
                    .iter()
                    .map(|f| Span::new(f.text.as_str()).color(c).font(BOLD).size(backing_size))
                    .collect();
                rich_text(spans).size(backing_size).line_height(1.20).align_x(align_h).width(Length::Fill).into()
            };
            stack_col = stack_col.push(el);
        }
    } else {
        let (main_txt, backing_txt) = lyrics::split_backing(l.text.as_str());
        let c = Color { a: base_col.a * fade, ..base_col };
        if !main_txt.is_empty() {
            stack_col = stack_col.push(
                text(main_txt)
                    .size(line_size)
                    .line_height(1.22)
                    .font(BOLD)
                    .color(c)
                    .align_x(align_h)
                    .width(Length::Fill),
            );
        }
        if let Some(bg) = backing_txt {
            let bg_c = Color { a: base_col.a * (if main_txt.is_empty() { fade } else { fade * 0.80 }), ..base_col };
            stack_col = stack_col.push(
                text(bg)
                    .size(backing_size)
                    .line_height(1.20)
                    .font(BOLD)
                    .color(bg_c)
                    .align_x(align_h)
                    .width(Length::Fill),
            );
        }
    }

    // Sutil elevación estilo Apple Music (`lift: 2.5 pt`) al activarse la línea.
    let top_lift = if synced && active { (1.0 - pop) * 2.5 } else { 2.5 };
    container(stack_col).padding(Padding::ZERO.top(top_lift)).width(Length::Fill).into()
}

/// Barra compacta de ajuste manual de sincronía en el pie (discreta estilo Apple Music).
fn sync_bar<'a>(app: &'a App, on_dark: bool) -> Element<'a, Message> {
    let p = app.pal;
    let offset = app.current_lyric_offset();
    let label = if offset.abs() < 0.01 {
        "0,0 s".to_string()
    } else if offset > 0.0 {
        format!("+{offset:.1} s").replace('.', ",")
    } else {
        format!("{offset:.1} s").replace('.', ",")
    };
    let fg = if on_dark { Color { a: 0.88, ..Color::WHITE } } else { p.text };
    let muted = if on_dark { Color { a: 0.56, ..Color::WHITE } } else { p.muted };
    let chip_btn = |txt: &'static str, msg: Message| -> Element<'a, Message> {
        let b = button(text(txt).size(11.0).font(SEMIBOLD).color(fg)).padding(Padding::new(3.5).left(8).right(8)).on_press(msg);
        if on_dark { b.style(theme::glass(false)).into() } else { b.style(theme::secondary(p)).into() }
    };
    let mut r = row![
        text("Sincronía").size(11.0).font(MEDIUM).color(muted),
        chip_btn("−0,5 s", Message::LyricOffset(-0.5)),
        container(text(label).size(11.0).font(SEMIBOLD).color(fg)).width(44).center_x(Length::Fixed(44.0)),
        chip_btn("+0,5 s", Message::LyricOffset(0.5)),
    ]
    .spacing(5)
    .align_y(Alignment::Center);
    if offset.abs() >= 0.01 {
        r = r.push(chip_btn("Restablecer", Message::LyricOffsetReset));
    }
    container(r)
        .padding(Padding::new(6.0).left(14).right(14).bottom(8))
        .center_x(Length::Fill)
        .into()
}

fn lyrics_lines<'a>(app: &'a App, l: &'a Lyrics, st: LyricStyle, on_dark: bool) -> Element<'a, Message> {
    let t = app.lyrics_time();
    let lead_t = t + 0.10;
    let active_set = l.active_lines(lead_t);
    let primary_active = active_set.first().copied();
    let browsing = app.lyrics_browsing();
    let vp_h = app.lyric_viewport_h.max(240.0);
    // Anclaje exacto al 28 % superior (como iOS `Lyrics.swift` / Apple Music).
    let top_pad = if l.synced { (vp_h * 0.28).max(48.0) } else { 20.0 };
    let bot_pad = if l.synced { (vp_h * 0.62).max(120.0) } else { 32.0 };
    let muted = if on_dark { Color { a: 0.50, ..Color::WHITE } } else { app.pal.muted };

    // Primer agente de voz (`v1`) a la izquierda; voces secundarias en duetos a la derecha (Apple Music).
    let has_duet = l.agents.len() > 1;
    let primary_agent: Option<&str> = if has_duet {
        l.lines.iter().find_map(|ln| ln.agent.as_deref())
    } else {
        None
    };

    let mut col = column![Space::new().height(top_pad)].spacing(st.spacing);

    // Pausa instrumental inicial si la primera línea empieza tarde (≥ 7 s).
    let breath = app.anim_secs();
    if l.synced {
        if let Some(first) = l.lines.first() {
            if !lyrics::is_pause_text(&first.text) && first.begin >= PAUSE_DOTS_GAP && t < first.begin {
                col = col.push(pause_dots(t, 0.0, first.begin, breath, st.size, st.active));
            }
        }
    }

    // Seguimos la coordenada Y aproximada de cada línea para aplicar máscara suave en los bordes
    // sobre el fondo difuminado de «Reproduciendo ahora» (donde no hay color sólido de panel).
    let scroll_y = app.lyric_scroll_y();
    let mut cursor_y = top_pad;

    for (i, line) in l.lines.iter().enumerate() {
        let est_h = app.lyric_heights.get(&i).copied().unwrap_or(st.size * 1.6);
        let rel_center = (cursor_y + est_h * 0.5) - scroll_y;
        cursor_y += est_h + st.spacing;

        let is_active = active_set.contains(&i);
        let dist = primary_active.map_or(2, |a| a.abs_diff(i));

        // Atenuación suave en los bordes superior (12 %) e inferior (14 %) en vista inmersiva.
        let edge_alpha = if on_dark && l.synced {
            viewport_edge_alpha(rel_center, vp_h)
        } else {
            1.0
        };

        // Las líneas instrumentales tipo «...» / «♪» de Amazon se muestran como PauseDots solo cuando están activas.
        if lyrics::is_pause_text(&line.text) {
            if !l.synced {
                continue;
            }
            let next_start = l
                .lines
                .iter()
                .skip(i + 1)
                .find(|ln| !lyrics::is_pause_text(&ln.text))
                .map(|ln| ln.begin)
                .unwrap_or(line.end);
            let pause_end = next_start.max(line.end);
            let pause_el: Element<'a, Message> = if t >= line.begin && t < pause_end {
                pause_dots(t, line.begin, pause_end, breath, st.size, st.active)
            } else {
                Space::new().height(0).into()
            };
            let measured = sensor(pause_el)
                .anticipate(10_000)
                .on_show(move |s| Message::LyricMeasured(i, s.height))
                .on_resize(move |s| Message::LyricMeasured(i, s.height));
            col = col.push(measured);
            continue;
        }

        let right_align = has_duet && line.agent.as_deref().is_some_and(|a| Some(a) != primary_agent);
        let pop = app.lyric_line_progress(i);
        let line_el = lyric_line(line, l.synced, is_active, browsing, dist, t, pop, edge_alpha, right_align, st);

        let measured = sensor(line_el)
            .anticipate(10_000)
            .on_show(move |s| Message::LyricMeasured(i, s.height))
            .on_resize(move |s| Message::LyricMeasured(i, s.height));
        if l.synced {
            col = col.push(
                mouse_area(measured)
                    .on_press(Message::LyricJump(line.begin))
                    .interaction(mouse::Interaction::Pointer),
            );
            // Pausa instrumental entre esta línea y la siguiente (hueco ≥ 7 s sin marcador explícito).
            if let Some(next) = l.lines.get(i + 1) {
                if !lyrics::is_pause_text(&next.text) {
                    let end = if line.end > line.begin { line.end } else { line.begin + 3.0 };
                    if next.begin - end >= PAUSE_DOTS_GAP && t >= end && t < next.begin {
                        col = col.push(pause_dots(t, end, next.begin, breath, st.size, st.active));
                    }
                }
            }
        } else {
            col = col.push(measured);
        }
    }

    if !l.synced {
        col = col.push(container(text("Sin sincronizar").size(12).font(MEDIUM).color(muted)).padding(Padding::ZERO.top(12)));
    }

    // Créditos y fuente (`Apple Music` / `Amazon Music` + compositores).
    if l.source.is_some() || !l.contributors.is_empty() {
        let mut credits = column![].spacing(4).padding(Padding::ZERO.top(22));
        if let Some(src) = &l.source {
            credits = credits.push(text(format!("Letra: {src}")).size(11.5).font(SEMIBOLD).color(muted));
        }
        if !l.contributors.is_empty() {
            let names: Vec<&str> = l.contributors.iter().map(|c| c.name.as_str()).collect();
            credits = credits.push(text(format!("Composición: {}", names.join(", "))).size(11.0).color(muted));
        }
        col = col.push(credits);
    }

    col = col.push(Space::new().height(bot_pad));
    let scroller = scrollable(container(col).padding(Padding::ZERO.left(st.side_padding).right(st.side_padding)))
        .id(LYRICS_SCROLL)
        .on_scroll(Message::LyricsViewport)
        .direction(scrollable::Direction::Vertical(scrollable::Scrollbar::hidden()))
        .height(Length::Fill)
        .width(Length::Fill);
    let scroll_body: Element<'a, Message> = mouse_area(scroller).on_scroll(|_| Message::LyricsUserScroll).into();

    // En el panel lateral (fondo sólido `p.panel`) superponemos desvanecido superior e inferior estilo Apple Music.
    let masked_body: Element<'a, Message> = if !on_dark {
        let top_fade = container(Space::new().width(Length::Fill).height(42.0))
            .width(Length::Fill)
            .style(theme::edge_fade(app.pal.panel, true));
        let bot_fade = container(Space::new().width(Length::Fill).height(52.0))
            .width(Length::Fill)
            .style(theme::edge_fade(app.pal.panel, false));
        let fades = column![top_fade, space().height(Length::Fill), bot_fade]
            .width(Length::Fill)
            .height(Length::Fill);
        stack![scroll_body, fades].width(Length::Fill).height(Length::Fill).into()
    } else {
        scroll_body
    };

    if l.synced {
        column![masked_body, sync_bar(app, on_dark)].height(Length::Fill).width(Length::Fill).into()
    } else {
        masked_body
    }
}

// ---- Vista inmersiva estilo iOS + Android (fondo difuminado real + vidrio + letras/cola)

pub fn now_playing(app: &App) -> Element<'_, Message> {
    let Some(shown) = app.shown() else { return Space::new().into() };
    let track = shown.track;
    let w = app.window_size.width;
    let h = app.window_size.height;
    let white = Color::WHITE;
    let soft = Color { a: 0.68, ..white };
    let lavender = Color::from_rgb(0.69, 0.54, 1.0);
    let url = track.cover_big();
    let tone = app.bg_tone_now();
    let quads = quadrants_of(app, url).unwrap_or([tone, tone, [0.18, 0.12, 0.30], [0.10, 0.08, 0.16]]);
    let side_open = app.np_lyrics;
    let side = ((h - 330.0).min(if side_open { w * 0.35 } else { w * 0.56 })).clamp(230.0, 520.0);

    let dark_btn = |i: Icon, size: f32, active: bool, msg: Option<Message>| -> Element<'_, Message> {
        let color = if active { lavender } else { soft };
        button(container(icon(i, size, color)).center(Length::Fixed(size + 18.0)))
            .padding(0)
            .style(theme::on_dark(active))
            .on_press_maybe(msg)
            .into()
    };

    let dot_dark_btn = |i: Icon, size: f32, active: bool, msg: Option<Message>| -> Element<'_, Message> {
        let dot = if active { lavender } else { Color::TRANSPARENT };
        column![
            dark_btn(i, size, active, msg),
            container(Space::new().width(4.5).height(4.5)).style(theme::rounded(dot, theme::PILL)),
        ]
        .spacing(2)
        .align_x(Alignment::Center)
        .into()
    };

    let fav = app.library.is_favorite(&track.id);
    let artist_str = track.artist_line();
    let artist_el: Element<'_, Message> = if !artist_str.is_empty() {
        button(line(artist_str, 16).font(MEDIUM))
            .padding(0)
            .style(theme::link(app.pal, soft))
            .on_press(Message::OpenArtistOf(track.clone()))
            .into()
    } else {
        Space::new().height(0).into()
    };
    let header = row![
        column![
            title_line(track.title.as_str(), 24.0, BOLD, white, app.pal, true),
            clipped(artist_el),
        ]
        .spacing(4)
        .width(Length::Fill),
        dark_btn(if fav { Icon::HeartFull } else { Icon::Heart }, 21.0, fav, Some(Message::ToggleFavorite(track.clone()))),
        dark_btn(Icon::More, 20.0, false, Some(Message::OpenTrackMenuFor(track.clone()))),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let (value, max) = pct(app);
    let quality = quality_label(app);
    let mut badges = row![].spacing(6).align_y(Alignment::Center);
    if app.info.spatial && app.connect.selected.is_none() {
        badges = badges.push(
            container(line("DOLBY ATMOS", 10.0).font(BOLD).color(white))
                .padding(Padding::new(3.5).left(8).right(8))
                .style(theme::rounded(app.pal.accent_solid, 5.0)),
        );
    }
    if let Some((q, lossless)) = quality {
        badges = badges.push(
            container(line(q, 10.5).font(BOLD).color(if lossless { lavender } else { soft }))
                .padding(Padding::new(3.5).left(8).right(8))
                .style(theme::rounded(Color { a: 0.16, ..white }, 5.0)),
        );
    }
    let times = row![
        text(fmt_time(value as f64)).size(12).font(MEDIUM).color(soft),
        container(badges).center_x(Length::Fill),
        text(format!("-{}", fmt_time((max - value) as f64))).size(12).font(MEDIUM).color(soft),
    ]
    .align_y(Alignment::Center);

    let toggle_icon = if shown.playing { Icon::Pause } else { Icon::Play };
    let play_t = app.playing_progress();
    // Botón Play/Pause expresivo con transición suave entre círculo y squircle.
    let play = button(container(icon(toggle_icon, 28.0, Color::from_rgb(0.06, 0.05, 0.09))).center(Length::Fixed(64.0)))
        .padding(0)
        .style(theme::play_expressive_t(Color::from_rgb(0.06, 0.05, 0.09), white, play_t))
        .on_press(Message::TogglePlay);
    let transport = row![
        dot_dark_btn(Icon::Shuffle, 19.0, shown.shuffle, Some(Message::ToggleShuffle)),
        button(container(icon(Icon::Prev, 28.0, white)).center(Length::Fixed(46.0)))
            .padding(0)
            .style(theme::on_dark(true))
            .on_press(Message::Previous),
        play,
        button(container(icon(Icon::Next, 28.0, white)).center(Length::Fixed(46.0)))
            .padding(0)
            .style(theme::on_dark(true))
            .on_press(Message::Next),
        dot_dark_btn(repeat_icon(shown.repeat), 19.0, shown.repeat != Repeat::Off, Some(Message::CycleRepeat)),
    ]
    .spacing(16)
    .align_y(Alignment::Center);

    let vol = if shown.muted { 0.0 } else { shown.volume };
    let volume_control: Element<'_, Message> = if shown.volume_enabled {
        slider(0.0..=1.0, vol, Message::Volume)
            .step(0.01f32)
            .height(14)
            .style(theme::bar(white, lavender, Color { a: 0.24, ..white }, white))
            .into()
    } else {
        Space::new().width(Length::Fill).into()
    };
    let volume = row![
        dark_btn(if vol <= 0.0 { Icon::Mute } else { Icon::Volume }, 17.0, false, shown.volume_enabled.then_some(Message::ToggleMute)),
        volume_control,
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    // La portada «respira» suavemente al pausar/reanudar (como web `.np-art.paused` e iOS).
    let art_side = side * (0.92 + 0.08 * play_t);
    let art_cover = container(cover_shadow(app, url, &track.title, art_side, theme::R_LG + 2.0, ArtSize::Big, 26.0 + 12.0 * play_t))
        .width(side)
        .height(side)
        .center(Length::Fixed(side));
    let left = column![
        art_cover,
        Space::new().height(24),
        header,
        Space::new().height(10),
        scrubber(app, white, lavender, Color { a: 0.24, ..white }, white),
        times,
        Space::new().height(12),
        container(transport).center_x(Length::Fill),
        Space::new().height(12),
        volume,
    ]
    .width(side)
    .align_x(Alignment::Center);

    // Barra superior estilo Liquid Glass de iOS 26.
    let close = button(container(icon(Icon::ChevronDown, 20.0, white)).center(Length::Fixed(40.0)))
        .padding(0)
        .style(theme::glass(false))
        .on_press(Message::ToggleNowPlaying);
    let context_el: Element<'_, Message> = if let Some(d) = app.remote_device() {
        row![
            icon(Icon::Devices, 14.0, lavender),
            line(format!("SONANDO EN {}", d.name.to_uppercase()), 11.5).font(BOLD).color(white),
            button(text("Continuar aquí").size(11.5).font(SEMIBOLD).color(white))
                .padding(Padding::new(4.0).left(10).right(10))
                .style(theme::glass(true))
                .on_press(Message::TransferHere),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
    } else {
        let context_label = track
            .album
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("REPRODUCIENDO AHORA");
        line(context_label.to_uppercase(), 12).font(BOLD).color(Color { a: 0.80, ..white }).into()
    };
    let np_pill = |ic: Icon, label: &'static str, active: bool, msg: Message| {
        button(
            row![icon(ic, 15.0, if active { lavender } else { white }), text(label).size(12.5).font(SEMIBOLD).color(white)]
                .spacing(7)
                .align_y(Alignment::Center),
        )
        .padding(Padding::new(8.0).left(13).right(14))
        .style(theme::glass(active))
        .on_press(msg)
    };
    let lyrics_active = side_open && app.np_tab == NpSideTab::Lyrics;
    let queue_active = side_open && app.np_tab == NpSideTab::Queue;
    let top_actions = row![
        np_pill(
            Icon::Quote,
            "Letra",
            lyrics_active,
            if lyrics_active { Message::SetNpLyrics(false) } else { Message::SetNpTab(NpSideTab::Lyrics) },
        ),
        np_pill(
            Icon::Queue,
            "Cola",
            queue_active,
            if queue_active { Message::SetNpLyrics(false) } else { Message::SetNpTab(NpSideTab::Queue) },
        ),
        super::window_controls(app, true),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let left_inset = if cfg!(target_os = "macos") && !app.window_fullscreen { 86.0 } else { 20.0 };
    let top_fg = container(
        row![
            container(close).width(Length::FillPortion(1)).align_x(Alignment::Start),
            container(context_el).width(Length::FillPortion(2)).center_x(Length::FillPortion(2)),
            container(top_actions).width(Length::FillPortion(1)).align_x(Alignment::End),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding(Padding::new(0.0).left(left_inset).right(if cfg!(target_os = "macos") { 24.0 } else { 12.0 }).top(8))
    .width(Length::Fill)
    .height(Length::Fill);

    let top = container(stack![super::titlebar_drag(app), top_fg].width(Length::Fill).height(Length::Fill))
        .height(60)
        .width(Length::Fill);

    let body: Element<'_, Message> = if side_open {
        let right_pane: Element<'_, Message> = match app.np_tab {
            NpSideTab::Lyrics => {
                let st = LyricStyle {
                    size: 29.0,
                    active_size: 30.5,
                    active: white,
                    idle: white,
                    spacing: lyrics_spacing_for(true),
                    side_padding: 16.0,
                };
                lyrics_body(app, st, soft, true)
            }
            NpSideTab::Queue => container(queue_body(app, true))
                .padding(Padding::new(10.0))
                .style(theme::rounded(Color { a: 0.08, ..white }, theme::R_XL))
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
        };
        row![
            container(left).width(Length::FillPortion(5)).center_x(Length::FillPortion(5)).center_y(Length::Fill),
            container(right_pane).width(Length::FillPortion(6)).height(Length::Fill).padding(Padding::ZERO.bottom(24)),
        ]
        .spacing(42)
        .padding(Padding::ZERO.left(44).right(48))
        .into()
    } else {
        container(left).center(Length::Fill).into()
    };

    // Fondo atmosférico con portada difuminada (blur real) + velo oscuro degradado.
    let bg_layer: Element<'_, Message> = match backdrop_of(app, url) {
        Some(blurred) => stack![
            image(blurred).width(Length::Fill).height(Length::Fill).content_fit(ContentFit::Cover),
            container(Space::new()).width(Length::Fill).height(Length::Fill).style(theme::immersive_veil(tone)),
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into(),
        None => container(Space::new()).width(Length::Fill).height(Length::Fill).style(theme::immersive(quads)).into(),
    };

    let page = stack![bg_layer, column![top, body].width(Length::Fill).height(Length::Fill)]
        .width(Length::Fill)
        .height(Length::Fill);

    let need_big = url.filter(|u| !app.art.contains_key(&(u.to_string(), ArtSize::Big))).map(str::to_string);
    let page: Element<'_, Message> = match need_big {
        Some(u) => sensor(page).on_show(move |_| Message::NeedArt(u.clone(), ArtSize::Big)).into(),
        None => page.into(),
    };
    iced::widget::opaque(page).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mascara_de_bordes_mantiene_centro_nitido() {
        assert!((viewport_edge_alpha(300.0, 600.0) - 1.0).abs() < 1e-4);
        assert!((viewport_edge_alpha(168.0, 600.0) - 1.0).abs() < 1e-4);
        assert!(viewport_edge_alpha(10.0, 600.0) < 0.3);
        assert!(viewport_edge_alpha(590.0, 600.0) < 0.3);
    }
}
