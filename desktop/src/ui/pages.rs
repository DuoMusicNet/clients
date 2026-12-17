//! Páginas de contenido: estética DuoMusic iOS/Android con estructura de
//! escritorio estilo Spotify Windows.

use super::icons::{Icon, icon};
use super::theme::{self, BOLD, MEDIUM, Pal, SEMIBOLD};
use super::widgets::*;
use crate::app::{
    App, ArtistTab, CollectionTab, HomeFilter, LOGIN_FIRST, LOGIN_PASSWORD, ListRef, Message, PageData, Route,
};
use crate::art::ArtSize;
use crate::directory_login::Action as Directory;
use crate::model::*;
use crate::store::ThemeChoice;
use iced::widget::{Space, button, center, column, container, hover, image, mouse_area, row, scrollable, space, stack, text, text_input};
use iced::{Alignment, Color, ContentFit, Element, Length, Padding, mouse};

/// Ancho útil del contenido de la página.
pub fn content_width(app: &App) -> f32 {
    let mut w = app.window_size.width - super::sidebar_width(app) - 2.0 * super::PAGE_MARGIN - 2.0 * super::GAP;
    w -= super::panel_width(app);
    w.max(240.0)
}

pub fn view(app: &App) -> Element<'_, Message> {
    match (&app.route, app.pages.get(&app.route)) {
        (Route::Community, _) => super::community::view(app),
        (Route::Search, _) => search(app),
        (Route::Favorites, _) => favorites(app),
        (Route::Playlists, _) => playlists(app),
        (Route::Settings, _) => settings(app),
        (Route::Downloads, _) => downloads(app),
        (Route::Recent, _) => history_page(app, false),
        (Route::Top, _) => history_page(app, true),
        (_, Some(PageData::Home(shelves))) => home(app, shelves),
        (Route::Daily, Some(PageData::Editorial(ep))) => editorial(app, ep, true),
        (Route::Discovery, Some(PageData::Editorial(ep))) => editorial(app, ep, false),
        (_, Some(PageData::Albums(items, _))) => albums(app, items),
        (_, Some(PageData::Artists(items, _))) => artists(app, items),
        (_, Some(PageData::Tracks(items, total))) => tracks(app, items, *total),
        (_, Some(PageData::Album(a))) => album(app, a),
        (_, Some(PageData::Artist(a))) => artist(app, a),
        (_, Some(PageData::ArtistTracks(name, items))) => artist_tracks_page(app, name, items),
        (_, Some(PageData::Playlist(pl))) => playlist(app, pl),
        (_, Some(PageData::UserPlaylist(pl, _))) => user_playlist(app, pl),
        (_, Some(PageData::Error(e))) => error(app, e),
        _ => loading(app),
    }
}

fn message_page<'a>(app: &'a App, i: Icon, title: &'a str, detail: Option<&'a str>, action: Option<Element<'a, Message>>) -> Element<'a, Message> {
    let p = app.pal;
    let mut c = column![
        container(icon(i, 30.0, p.accent))
            .center(Length::Fixed(64.0))
            .style(theme::rounded(p.primary_container, theme::PILL)),
        text(title).size(18).font(BOLD).color(p.text),
    ]
    .spacing(12)
    .align_x(Alignment::Center);
    if let Some(d) = detail {
        c = c.push(text(d).size(13.5).color(p.muted).center());
    }
    if let Some(a) = action {
        c = c.push(Space::new().height(4)).push(a);
    }
    container(c).center_x(Length::Fill).padding(Padding::ZERO.top(84)).into()
}

fn loading(app: &App) -> Element<'_, Message> {
    let p = app.pal;
    // Esqueletos pulsantes (1,4 s, igual que `.skeleton` en la versión web).
    let pulse = ((app.anim_secs() * std::f32::consts::TAU / 1.4).sin() * 0.5 + 0.5) * 0.45 + 0.55;
    let base = p.surface_high;
    let sk_color = |phase: f32| {
        let k = (((app.anim_secs() * std::f32::consts::TAU / 1.4) + phase).sin() * 0.5 + 0.5) * 0.42 + 0.52;
        Color { a: (base.a * k).clamp(0.15, 1.0), ..base }
    };
    let bar = |w: f32, h: f32, r: f32, phase: f32| {
        container(Space::new().width(w).height(h)).style(theme::rounded(sk_color(phase), r))
    };
    let cols = ((content_width(app) + 14.0) / (CARD_W + 14.0)).floor().max(2.0).min(6.0) as usize;
    let mut cards = row![].spacing(14);
    for i in 0..cols {
        let ph = i as f32 * 0.35;
        cards = cards.push(
            container(
                column![
                    bar(CARD_W - 24.0, CARD_W - 24.0, theme::R_MD, ph),
                    bar(CARD_W - 56.0, 14.0, 6.0, ph + 0.2),
                    bar(CARD_W - 96.0, 11.0, 5.0, ph + 0.4),
                ]
                .spacing(9),
            )
            .width(CARD_W)
            .padding(12)
            .style(theme::rounded(Color { a: p.surface.a * pulse, ..p.surface }, theme::R_LG)),
        );
    }
    let mut rows = column![].spacing(10);
    for i in 0..4 {
        let ph = i as f32 * 0.25 + 0.6;
        rows = rows.push(
            row![
                bar(44.0, 44.0, theme::R_SM, ph),
                column![bar(220.0, 13.0, 6.0, ph + 0.15), bar(140.0, 10.0, 5.0, ph + 0.3)].spacing(6),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        );
    }
    column![
        bar(220.0, 28.0, 10.0, 0.0),
        cards,
        Space::new().height(10),
        bar(160.0, 18.0, 8.0, 0.5),
        rows,
    ]
    .spacing(18)
    .padding(Padding::ZERO.top(12))
    .width(Length::Fill)
    .into()
}

fn error<'a>(app: &'a App, e: &'a str) -> Element<'a, Message> {
    let p = app.pal;
    let retry = pill("Reintentar", None, theme::primary(p), Color::WHITE, Some(Message::Retry));
    message_page(app, Icon::Note, "No se ha podido cargar", Some(e), Some(retry))
}

fn page_title<'a>(t: &'a str, p: Pal) -> Element<'a, Message> {
    text(t).size(32).font(BOLD).color(p.text).into()
}

// ---- Inicio (Spotify Windows quick-grid + Retomar tintado + Bento + estanterías iOS/Android)

const GAP: f32 = 14.0;
const COMPACT_ROW_H: f32 = 54.0;
const BENTO_W: f32 = 740.0;

fn see_all<'a>(p: Pal, msg: Message) -> Element<'a, Message> {
    button(row![text("Mostrar todo").size(12.5).font(SEMIBOLD), icon(Icon::ChevronRight, 13.0, p.muted)].spacing(2).align_y(Alignment::Center))
        .padding(Padding::new(3.0).left(6).right(4))
        .style(theme::link(p, p.muted))
        .on_press(msg)
        .into()
}

fn block<'a>(
    p: Pal,
    eyebrow: &'a str,
    title: &'a str,
    more: Option<Message>,
    body: Element<'a, Message>,
    height: Option<f32>,
) -> Element<'a, Message> {
    let mut head = row![
        column![clipped(line(eyebrow, 11.5).font(MEDIUM).color(p.muted)), clipped(line(title, 17).font(BOLD).color(p.text))]
            .spacing(2)
            .width(Length::Fill)
    ]
    .align_y(Alignment::Start);
    if let Some(m) = more {
        head = head.push(see_all(p, m));
    }
    let card = container(column![head, body].spacing(12)).padding(18).width(Length::Fill).style(theme::block(p));
    match height {
        Some(h) => card.height(h).into(),
        None => card.into(),
    }
}

fn block_empty<'a>(p: Pal, msg: &'a str) -> Element<'a, Message> {
    container(text(msg).size(13).color(p.muted)).padding(Padding::ZERO.top(8)).into()
}

fn compact_row<'a>(app: &'a App, t: &'a Track, list: ListRef, i: usize, number: bool, trailing: String) -> Element<'a, Message> {
    let p = app.pal;
    let hovered = app.hover_row == Some((list, i));
    let current = is_current(app, t);
    let mut r = row![].spacing(12).align_y(Alignment::Center).height(COMPACT_ROW_H);
    if number {
        let num_el: Element<'a, Message> = if current {
            container(eq_bars(app, p.accent)).center(Length::Fixed(18.0)).into()
        } else {
            container(text(i + 1).size(12.5).font(MEDIUM).color(p.muted)).width(18).align_right(Length::Fixed(18.0)).into()
        };
        r = r.push(num_el);
    }
    r = r
        .push(cover_with_seed(app, t.cover(), &t.title, 40.0, theme::R_SM + 1.0, ArtSize::Thumb))
        .push(
            column![
                title_line(t.title.as_str(), 13.5, if current { SEMIBOLD } else { MEDIUM }, if current { p.accent } else { p.text }, p, false),
                clipped(line(t.artist_line(), 12).color(p.muted)),
            ]
            .spacing(2)
            .width(Length::Fill),
        )
        .push(text(trailing).size(12.5).color(p.muted));
    let body = container(r).padding(Padding::ZERO.left(8).right(10)).style(move |th: &iced::Theme| {
        if current {
            theme::rounded(p.active_row, theme::R_MD)(th)
        } else if hovered {
            theme::rounded(p.fill, theme::R_MD)(th)
        } else {
            container::Style::default()
        }
    });
    mouse_area(body)
        .on_enter(Message::HoverRow(Some((list, i))))
        .on_exit(Message::HoverRow(None))
        .on_press(Message::PlayAt(list, i))
        .on_right_press(Message::OpenMenu(list, i))
        .interaction(mouse::Interaction::Pointer)
        .into()
}

/// Acceso rápido horizontal estilo Spotify Windows (portada 56×56 + título + play flotante).
fn quick_card<'a>(
    p: Pal,
    art: Element<'a, Message>,
    title: String,
    open: Message,
    play: Option<Message>,
) -> Element<'a, Message> {
    let base = button(
        row![
            art,
            clipped(line(title, 13.5).font(BOLD).color(p.text)),
            Space::new().width(8),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .height(56),
    )
    .padding(0)
    .width(Length::Fill)
    .style(theme::quick_tile(p))
    .on_press(open);

    match play {
        Some(msg) => {
            let play_btn = button(container(icon(Icon::Play, 15.0, Color::WHITE)).center(Length::Fixed(36.0)))
                .padding(0)
                .style(theme::play_solid(Color::WHITE, p.accent_solid))
                .on_press(msg);
            let over = container(play_btn)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_right(Length::Fill)
                .center_y(Length::Fill)
                .padding(Padding::ZERO.right(10));
            hover(base, over)
        }
        None => base.into(),
    }
}

fn quick_grid<'a>(app: &'a App, shelves: &'a [Shelf]) -> Option<Element<'a, Message>> {
    let p = app.pal;
    let mut cards: Vec<Element<'a, Message>> = Vec::new();
    let mut seen = std::collections::HashSet::new();

    // 1. Canciones que te gustan
    cards.push(quick_card(
        p,
        liked_cover(56.0, theme::R_MD),
        "Canciones que te gustan".into(),
        Message::Go(Route::Favorites),
        (!app.library.favorites.is_empty()).then_some(Message::PlayAt(ListRef::Favorites, 0)),
    ));

    // 2. Playlists del usuario (hasta 2)
    for pl in app.library.playlists.iter().take(2) {
        if seen.insert(pl.id.clone()) {
            let art = cover_with_seed(app, pl.cover_url.as_deref().filter(|u| !u.is_empty()), &pl.name, 56.0, theme::R_MD, ArtSize::Thumb);
            cards.push(quick_card(
                p,
                art,
                pl.name.clone(),
                Message::Go(Route::UserPlaylist(pl.id.clone())),
                Some(Message::PlayUserPlaylist(pl.id.clone())),
            ));
        }
    }

    // 3. Álbumes recientes o destacados hasta completar 6 accesos
    for r in &app.history.recent {
        if cards.len() >= 6 {
            break;
        }
        if let Some(id) = r.track.album_id.as_deref().filter(|s| !s.is_empty()) {
            if seen.insert(id.to_string()) {
                let title = r.track.album.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| r.track.title.clone());
                let art = cover_with_seed(app, r.track.cover(), &title, 56.0, theme::R_MD, ArtSize::Thumb);
                cards.push(quick_card(
                    p,
                    art,
                    title,
                    Message::Go(Route::Album(id.to_string())),
                    Some(Message::PlayAlbum(id.to_string())),
                ));
            }
        }
    }
    for item in shelves.iter().flat_map(|s| s.items.iter()) {
        if cards.len() >= 6 {
            break;
        }
        match item {
            Item::Album(a) if seen.insert(a.id.clone()) => {
                let art = cover_with_seed(app, a.cover_url.as_deref(), &a.title, 56.0, theme::R_MD, ArtSize::Thumb);
                cards.push(quick_card(
                    p,
                    art,
                    a.title.clone(),
                    Message::Go(Route::Album(a.id.clone())),
                    Some(Message::PlayAlbum(a.id.clone())),
                ));
            }
            Item::Playlist(pl) if seen.insert(pl.id.clone()) => {
                let art = cover_with_seed(app, pl.cover_url.as_deref(), &pl.title, 56.0, theme::R_MD, ArtSize::Thumb);
                cards.push(quick_card(
                    p,
                    art,
                    pl.title.clone(),
                    Message::Go(Route::Playlist(pl.id.clone())),
                    Some(Message::PlayPlaylist(pl.id.clone())),
                ));
            }
            _ => {}
        }
    }
    if cards.len() < 2 {
        return None;
    }
    let cols = if content_width(app) >= 760.0 { 3 } else { 2 };
    let mut rows = column![].spacing(10);
    let mut it = cards.into_iter().peekable();
    while it.peek().is_some() {
        let mut r = row![].spacing(10);
        let mut n = 0;
        for c in it.by_ref().take(cols) {
            r = r.push(container(c).width(Length::FillPortion(1)));
            n += 1;
        }
        while n < cols {
            r = r.push(Space::new().width(Length::FillPortion(1)));
            n += 1;
        }
        rows = rows.push(r);
    }
    Some(rows.into())
}

/// «Retomar»: tarjeta destacada teñida con el tono de la portada.
fn hero_card<'a>(app: &'a App, shelves: &'a [Shelf]) -> Option<Element<'a, Message>> {
    let p = app.pal;
    let albums = || shelves.iter().flat_map(|s| s.items.iter()).filter_map(|i| match i {
        Item::Album(a) => Some(a),
        _ => None,
    });
    let last = app.history.recent.first().map(|r| &r.track);
    let (eyebrow, title, url, artist, album_id, year, count, play) = match last {
        Some(t) => {
            let id = t.album_id.clone().filter(|s| !s.is_empty());
            let known = id.as_ref().and_then(|id| albums().find(|a| &a.id == id));
            let title = known.map(|a| a.title.clone()).or_else(|| t.album.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| t.title.clone());
            let play = match &id {
                Some(id) => Message::PlayAlbum(id.clone()),
                None => Message::PlayAt(ListRef::Recent, 0),
            };
            (
                "RETOMAR DONDE LO DEJASTE",
                title,
                known.and_then(|a| a.cover_url.clone()).or_else(|| t.cover().map(str::to_string)),
                t.artist_line(),
                id,
                known.and_then(|a| a.year),
                known.and_then(|a| a.track_count),
                play,
            )
        }
        None => {
            let a = albums().next()?;
            (
                "PARA EMPEZAR",
                a.title.clone(),
                a.cover_url.clone(),
                a.artist.clone().unwrap_or_default(),
                Some(a.id.clone()),
                a.year,
                a.track_count,
                Message::PlayAlbum(a.id.clone()),
            )
        }
    };
    let mut meta = vec![artist];
    if let Some(y) = year {
        meta.push(y.to_string());
    }
    if let Some(n) = count {
        meta.push(plural(n as usize, "canción", "canciones"));
    }
    let meta: Vec<String> = meta.into_iter().filter(|s| !s.is_empty()).collect();
    let mut actions = row![
        pill("Reproducir", Some(Icon::Play), theme::primary(p), Color::WHITE, Some(play)),
    ]
    .spacing(10);
    if let Some(id) = album_id {
        actions = actions.push(pill("Abrir álbum", Some(Icon::Album), theme::outline(p), p.text, Some(Message::Go(Route::Album(id)))));
    }
    let tone = tone_of(app, url.as_deref()).unwrap_or([0.42, 0.24, 0.78]);
    let info = column![
        text(eyebrow).size(11).font(SEMIBOLD).color(p.accent),
        title_line(&title, 26.0, BOLD, p.text, p, false),
        clipped(line(meta.join(" · "), 13.5).color(p.muted)),
        Space::new().height(10),
        actions,
    ]
    .spacing(4)
    .width(Length::Fill);
    let body = row![cover_shadow(app, url.as_deref(), &title, 148.0, theme::R_LG, ArtSize::Card, 18.0), info]
        .spacing(22)
        .align_y(Alignment::Center);
    Some(container(body).padding(20).width(Length::Fill).style(theme::tinted_block(tone, p)).into())
}

fn home<'a>(app: &'a App, shelves: &'a [Shelf]) -> Element<'a, Message> {
    let p = app.pal;
    let wide = content_width(app) >= BENTO_W;

    if shelves.is_empty() && app.history.recent.is_empty() && app.library.favorites.is_empty() {
        return message_page(
            app,
            Icon::Note,
            "Aún no hay música",
            Some("Cuando el servidor termine de indexar tu carpeta, aparecerá aquí."),
            None,
        );
    }

    let filter_chip = |label: &'static str, target: HomeFilter| {
        button(text(label).size(13).font(SEMIBOLD))
            .padding(Padding::new(6.0).left(14).right(14))
            .style(theme::chip(p, app.home_filter == target))
            .on_press(Message::SetHomeFilter(target))
    };
    let mut col = column![
        column![
            page_title("Inicio", p),
            subtle("¿Qué te apetece escuchar hoy?", p),
        ]
        .spacing(4)
        .padding(Padding::ZERO.left(4)),
        row![
            filter_chip("Todo", HomeFilter::All),
            filter_chip("Álbumes", HomeFilter::Albums),
            filter_chip("Artistas", HomeFilter::Artists),
        ]
        .spacing(8)
        .padding(Padding::ZERO.left(4)),
    ]
    .spacing(18);

    // 1. Cuadrícula de accesos rápidos (Spotify Windows) en modo «Todo».
    if app.home_filter == HomeFilter::All {
        if let Some(qg) = quick_grid(app, shelves) {
            col = col.push(qg);
        }
    }

    // 1b. Estante «Para ti» (listas diarias privadas generadas por IA).
    if app.home_filter == HomeFilter::All {
        if let Some(daily) = &app.daily_recs {
            if !daily.playlists.is_empty() {
                let per_row = ((content_width(app) + 14.0) / (CARD_W + 14.0)).floor().max(2.0) as usize;
                let cards: Vec<Element<'a, Message>> = daily
                    .playlists
                    .iter()
                    .take(per_row)
                    .map(|pl| {
                        let sub = pl
                            .track_count
                            .filter(|&n| n > 0)
                            .map(|n| plural(n as usize, "canción", "canciones"))
                            .unwrap_or_else(|| "Para ti · IA".into());
                        tile(
                            app,
                            pl.cover_url.as_deref(),
                            false,
                            pl.title.clone(),
                            sub,
                            Message::Go(Route::Playlist(pl.id.clone())),
                            Some(Message::PlayPlaylist(pl.id.clone())),
                        )
                    })
                    .collect();
                let refresh_btn = pill(
                    if app.daily_refreshing { "Actualizando…" } else { "Actualizar" },
                    Some(Icon::Flame),
                    theme::secondary(p),
                    p.text,
                    (!app.daily_refreshing).then_some(Message::RefreshDailyRecs),
                );
                let head = row![
                    column![
                        text("Para ti").size(22).font(BOLD).color(p.text),
                        subtle("Listas diarias personales según tus escuchas", p),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    refresh_btn,
                ]
                .align_y(Alignment::Center)
                .padding(Padding::ZERO.left(4));
                col = col.push(column![head, row(cards).spacing(14)].spacing(12));
            }
        }
    }

    // 2. Tarjeta Retomar + Actividad reciente / En bucle (cuando hay historial).
    let has_activity = !app.history.recent.is_empty() || !app.history.counts.is_empty();
    if app.home_filter == HomeFilter::All && has_activity {
        let recent_rows: Element<'a, Message> = if app.history.recent.is_empty() {
            block_empty(p, "Lo que escuches en este equipo aparecerá aquí.")
        } else {
            column(app.history.recent.iter().take(4).enumerate().map(|(i, r)| {
                compact_row(app, &r.track, ListRef::Recent, i, false, fmt_time(r.track.duration_secs()))
            }))
            .spacing(2)
            .into()
        };
        let top = app.history.top(5);
        let top_rows: Element<'a, Message> = if top.is_empty() {
            block_empty(p, "Tus canciones más escuchadas aparecerán aquí.")
        } else {
            column(top.iter().enumerate().map(|(i, c)| {
                compact_row(app, &c.track, ListRef::Top, i, true, format!("{}×", c.count))
            }))
            .spacing(2)
            .into()
        };
        let recent_card = block(p, "HISTORIAL", "Escuchado recientemente", Some(Message::Go(Route::Recent)), recent_rows, None);
        let top_card = block(p, "DESDE SIEMPRE", "En bucle", Some(Message::Go(Route::Top)), top_rows, None);

        if let Some(h) = hero_card(app, shelves) {
            col = col.push(h);
        }
        if wide {
            col = col.push(row![recent_card, top_card].spacing(GAP));
        } else {
            col = col.push(recent_card).push(top_card);
        }
    } else if app.home_filter == HomeFilter::All {
        if let Some(h) = hero_card(app, shelves) {
            col = col.push(h);
        }
    }

    // 3. Estanterías del servidor con sus títulos originales y enlaces editoriales correctos.
    for s in shelves {
        let all_albums = s.items.iter().all(|i| matches!(i, Item::Album(_)));
        let all_artists = s.items.iter().all(|i| matches!(i, Item::Artist(_)));
        let all_playlists = s.items.iter().all(|i| matches!(i, Item::Playlist(_)));
        let keep = match app.home_filter {
            HomeFilter::All => true,
            HomeFilter::Albums => s.items.iter().any(|i| matches!(i, Item::Album(_))),
            HomeFilter::Artists => s.items.iter().any(|i| matches!(i, Item::Artist(_))),
        };
        if !keep {
            continue;
        }
        let lower = s.title.to_ascii_lowercase();
        let see = if all_albums {
            Some(Route::Albums)
        } else if all_artists {
            Some(Route::Artists)
        } else if all_playlists {
            if lower.contains("descubr") {
                Some(Route::Discovery)
            } else if lower.contains("día") || lower.contains("diari") || lower.contains("listas") {
                Some(Route::Daily)
            } else {
                Some(Route::Playlists)
            }
        } else {
            None
        };
        col = col.push(shelf(app, s.title.as_str(), &s.items, see));
    }

    // 4. Artistas que sigues (si los hay, como iOS & Android).
    if app.home_filter != HomeFilter::Albums && !app.library.following.is_empty() {
        let cards = row(app.library.following.iter().take(20).map(|a| followed_artist_card(app, a))).spacing(8);
        let head = row![
            section_title("Artistas que sigues", p),
            space().width(Length::Fill),
            see_all(p, Message::Go(Route::Artists)),
        ]
        .align_y(Alignment::Center);
        col = col.push(
            column![
                container(head).padding(Padding::ZERO.left(6).right(6)),
                scrollable(cards)
                    .direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::hidden()))
                    .width(Length::Fill),
            ]
            .spacing(10),
        );
    }

    col.into()
}

fn editorial<'a>(app: &'a App, ep: &'a EditorialPage, is_daily: bool) -> Element<'a, Message> {
    let p = app.pal;
    let title = if is_daily { "Listas del día" } else { "Descubrimiento" };
    let subtitle = if is_daily {
        "Selección editorial actualizada a diario"
    } else {
        "Nuevas listas para explorar"
    };
    let switch = row![
        button(text("Listas diarias").size(13).font(SEMIBOLD))
            .padding(Padding::new(7.0).left(15).right(15))
            .style(theme::segment(p, is_daily))
            .on_press(Message::Go(Route::Daily)),
        button(text("Descubrimiento").size(13).font(SEMIBOLD))
            .padding(Padding::new(7.0).left(15).right(15))
            .style(theme::segment(p, !is_daily))
            .on_press(Message::Go(Route::Discovery)),
    ]
    .spacing(8)
    .padding(Padding::ZERO.left(6));

    let mut col = column![
        collection_header(p, title, subtitle.into()),
        switch,
    ]
    .spacing(16);

    if let Some(note) = ep.note.as_deref().filter(|s| !s.trim().is_empty()) {
        col = col.push(
            container(text(note).size(13).color(p.muted))
                .padding(Padding::new(12.0).left(16).right(16))
                .style(theme::block(p)),
        );
    }
    if ep.shelves.is_empty() {
        return col
            .push(message_page(app, Icon::Playlists, "Sin listas disponibles ahora mismo", None, None))
            .into();
    }
    let columns = ((content_width(app) / (CARD_W + 8.0)).floor() as usize).max(1);
    for s in &ep.shelves {
        let cells: Vec<Element<'a, Message>> = s.items.iter().map(|i| item_card(app, i)).collect();
        col = col.push(grid_block(s.title.as_str(), cells, columns, p));
    }
    col.into()
}

fn artist_tracks_page<'a>(app: &'a App, name: &'a str, items: &'a [Track]) -> Element<'a, Message> {
    let p = app.pal;
    let header = column![
        collection_header(p, name, format!("Todas las canciones · {}", plural(items.len(), "canción", "canciones"))),
        container(row(play_buttons(p, !items.is_empty())).spacing(10)).padding(Padding::ZERO.left(6)),
    ]
    .spacing(16);
    if items.is_empty() {
        return column![header, message_page(app, Icon::Note, "Sin canciones", None, None)].spacing(20).into();
    }
    let list = column![
        track_table_header(app, true),
        track_list(app, items, ListRef::Page, RowOptions { show_cover: true, show_album: true, album_numbers: false }, 175.0),
    ]
    .spacing(4);
    column![header, list].spacing(20).into()
}

fn history_page(app: &App, top: bool) -> Element<'_, Message> {
    let p = app.pal;
    let (title, sub, count) = if top {
        ("En bucle", "Tus canciones más reproducidas en este equipo", app.history.counts.len().min(crate::app::TOP_PAGE))
    } else {
        ("Recientes", "Últimas canciones reproducidas", app.history.recent.len())
    };
    let header = column![
        collection_header(p, title, format!("{sub} · {}", plural(count, "canción", "canciones"))),
        container(row(play_buttons(p, count > 0)).spacing(10)).padding(Padding::ZERO.left(6)),
    ]
    .spacing(16);
    if count == 0 {
        let hint = if top { "Las canciones que más escuches aparecerán aquí." } else { "Lo que escuches en este equipo aparecerá aquí." };
        return column![header, message_page(app, Icon::Clock, "Aún no hay nada", Some(hint), None)].spacing(20).into();
    }
    let mut col = column![track_table_header(app, true)].spacing(2);
    if top {
        for (i, c) in app.history.top(crate::app::TOP_PAGE).into_iter().enumerate() {
            col = col.push(saved_row(app, &c.track, i));
        }
    } else {
        for (i, r) in app.history.recent.iter().enumerate() {
            col = col.push(saved_row(app, &r.track, i));
        }
    }
    column![header, col].spacing(20).into()
}

// ---- Búsqueda (Spotify Windows: Mejor resultado + Canciones + Recientes + Descubrimiento)

fn search(app: &App) -> Element<'_, Message> {
    let p = app.pal;
    let mut col = column![].spacing(26);

    if let Some(e) = &app.search_error {
        return col.push(message_page(app, Icon::Search, "La búsqueda ha fallado", Some(e), None)).into();
    }
    let Some(results) = &app.search_results else {
        if app.searching {
            return col.push(container(text("Buscando…").size(14).color(p.muted)).padding(Padding::ZERO.top(24))).into();
        }
        col = col.push(
            column![
                page_title("Buscar", p),
                subtle("Encuentra canciones, artistas, álbumes o playlists en tu servidor.", p),
            ]
            .spacing(4)
            .padding(Padding::ZERO.left(6)),
        );
        // Búsquedas recientes (como iOS y Android).
        if !app.settings.recent_searches.is_empty() {
            let head = row![
                section_title("Búsquedas recientes", p),
                space().width(Length::Fill),
                button(text("Borrar").size(12.5).font(SEMIBOLD))
                    .padding(4)
                    .style(theme::link(p, p.muted))
                    .on_press(Message::ClearRecentSearches),
            ]
            .align_y(Alignment::Center);
            let chips = row(app.settings.recent_searches.iter().map(|q| {
                let q1 = q.clone();
                let q2 = q.clone();
                container(
                    row![
                        button(
                            row![icon(Icon::Clock, 13.5, p.muted), text(q.as_str()).size(13).font(MEDIUM).color(p.text)]
                                .spacing(7)
                                .align_y(Alignment::Center),
                        )
                        .padding(Padding::new(6.0).left(12).right(6))
                        .style(theme::link(p, p.text))
                        .on_press(Message::PickRecentSearch(q1)),
                        button(container(icon(Icon::Close, 11.5, p.muted)).center(Length::Fixed(22.0)))
                            .padding(0)
                            .style(theme::ghost(p, false))
                            .on_press(Message::RemoveRecentSearch(q2)),
                    ]
                    .spacing(2)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::ZERO.right(4))
                .style(theme::rounded(p.surface_high, theme::PILL))
                .into()
            }))
            .spacing(8)
            .wrap()
            .vertical_spacing(8);
            col = col.push(column![container(head).padding(Padding::ZERO.left(6).right(6)), chips].spacing(12));
        }

        // Explora / Descubrimiento (aprovecha las estanterías ya cargadas de Inicio).
        if let Some(PageData::Home(shelves)) = app.pages.get(&Route::Home) {
            let explore: Vec<&Item> = shelves
                .iter()
                .flat_map(|s| s.items.iter())
                .filter(|i| matches!(i, Item::Playlist(_) | Item::Album(_)))
                .take(12)
                .collect();
            if !explore.is_empty() {
                let columns = ((content_width(app) / (CARD_W + 8.0)).floor() as usize).max(1);
                col = col.push(grid_block(
                    "Explora tu biblioteca",
                    explore.into_iter().map(|i| item_card(app, i)).collect(),
                    columns,
                    p,
                ));
            }
        }
        return col.into();
    };

    let empty = results.tracks.is_empty()
        && results.albums.is_empty()
        && results.artists.is_empty()
        && results.playlists.is_empty();
    if empty {
        return col.push(message_page(app, Icon::Search, "Sin resultados", Some("Prueba con otro término o revisa la ortografía."), None)).into();
    }

    // Fila superior estilo Spotify Windows: «Mejor resultado» a la izquierda + «Canciones» a la derecha.
    let wide = content_width(app) >= 780.0;
    let top_result = top_search_card(app, results);
    let tracks_block: Option<Element<'_, Message>> = if !results.tracks.is_empty() {
        let shown = if wide && top_result.is_some() { results.tracks.len().min(5) } else { results.tracks.len().min(12) };
        Some(
            column![
                container(section_title("Canciones", p)).padding(Padding::ZERO.left(6)),
                track_list(
                    app,
                    &results.tracks[..shown],
                    ListRef::Search,
                    RowOptions { show_cover: true, show_album: !wide, album_numbers: false },
                    0.0,
                )
            ]
            .spacing(10)
            .into(),
        )
    } else {
        None
    };

    match (wide, top_result, tracks_block) {
        (true, Some(top_el), Some(tr_el)) => {
            col = col.push(
                row![
                    container(column![section_title("Mejor resultado", p), top_el].spacing(10)).width(Length::FillPortion(4)),
                    container(tr_el).width(Length::FillPortion(6)),
                ]
                .spacing(22)
                .align_y(Alignment::Start),
            );
            if results.tracks.len() > 5 {
                let extra = results.tracks.len().min(20);
                let mut more = column![].spacing(2);
                let opts = RowOptions { show_cover: true, show_album: true, album_numbers: false };
                for i in 5..extra {
                    more = more.push(single_row(app, &results.tracks[i], ListRef::Search, i, &opts));
                }
                col = col.push(
                    column![
                        container(section_title("Más canciones", p)).padding(Padding::ZERO.left(6)),
                        more,
                    ]
                    .spacing(10),
                );
            }
        }
        (_, Some(top_el), Some(tr_el)) => {
            col = col
                .push(column![section_title("Mejor resultado", p), top_el].spacing(10))
                .push(tr_el);
        }
        (_, Some(top_el), None) => {
            col = col.push(column![section_title("Mejor resultado", p), top_el].spacing(10));
        }
        (_, None, Some(tr_el)) => {
            col = col.push(tr_el);
        }
        _ => {}
    }

    let columns = ((content_width(app) / (CARD_W + 8.0)).floor() as usize).max(1);
    let grid_of = |title, cells| grid_block(title, cells, columns, p);
    if !results.artists.is_empty() {
        col = col.push(grid_of("Artistas", results.artists.iter().take(12).map(|a| artist_card(app, a)).collect()));
    }
    if !results.albums.is_empty() {
        col = col.push(grid_of("Álbumes", results.albums.iter().take(12).map(|a| album_card(app, a)).collect()));
    }
    if !results.playlists.is_empty() {
        col = col.push(grid_of("Playlists", results.playlists.iter().take(12).map(|a| playlist_card(app, a)).collect()));
    }
    col.into()
}

/// Tarjeta «Mejor resultado» (Spotify Windows + iOS SearchView).
fn top_search_card<'a>(app: &'a App, r: &'a SearchResults) -> Option<Element<'a, Message>> {
    let p = app.pal;
    let q = app.search_text.trim().to_ascii_lowercase();
    // Prioriza artista si coincide por nombre; si no, primera canción o primer álbum.
    let (title, sub, kind, url, round, open, play) = if let Some(a) = r.artists.first().filter(|a| a.name.to_ascii_lowercase().contains(&q)) {
        (
            a.name.clone(),
            "Artista".to_string(),
            "Artista",
            a.image_url.as_deref(),
            true,
            Message::Go(Route::Artist(a.id.clone())),
            Message::PlayArtist(a.id.clone()),
        )
    } else if let Some(t) = r.tracks.first() {
        (
            t.title.clone(),
            t.artist_line(),
            "Canción",
            t.cover(),
            false,
            Message::PlayAt(ListRef::Search, 0),
            Message::PlayAt(ListRef::Search, 0),
        )
    } else if let Some(a) = r.albums.first() {
        (
            a.title.clone(),
            a.artist.clone().unwrap_or_default(),
            "Álbum",
            a.cover_url.as_deref(),
            false,
            Message::Go(Route::Album(a.id.clone())),
            Message::PlayAlbum(a.id.clone()),
        )
    } else if let Some(a) = r.artists.first() {
        (
            a.name.clone(),
            "Artista".to_string(),
            "Artista",
            a.image_url.as_deref(),
            true,
            Message::Go(Route::Artist(a.id.clone())),
            Message::PlayArtist(a.id.clone()),
        )
    } else {
        return None;
    };

    let art = if round {
        cover_with_seed(app, url, &title, 96.0, 48.0, ArtSize::Card)
    } else {
        cover_shadow(app, url, &title, 96.0, theme::R_LG, ArtSize::Card, 14.0)
    };
    let badge = container(text(kind).size(11.5).font(SEMIBOLD).color(p.accent))
        .padding(Padding::new(3.0).left(10).right(10))
        .style(theme::rounded(p.primary_container, theme::PILL));
    let play_btn = button(container(icon(Icon::Play, 20.0, Color::WHITE)).center(Length::Fixed(48.0)))
        .padding(0)
        .style(theme::play_solid(Color::WHITE, p.accent_solid))
        .on_press(play);
    let mut meta_row = row![badge].spacing(10).align_y(Alignment::Center);
    if !sub.is_empty() && !sub.eq_ignore_ascii_case(kind) {
        meta_row = meta_row.push(clipped(line(sub, 13.5).color(p.muted)));
    }
    let body = column![
        row![art, space().width(Length::Fill), play_btn].align_y(Alignment::End),
        Space::new().height(12),
        title_line(&title, 24.0, BOLD, p.text, p, false),
        meta_row,
    ]
    .spacing(6);
    let tone = tone_of(app, url).unwrap_or([0.42, 0.24, 0.78]);
    let card = container(body).padding(20).width(Length::Fill).style(theme::tinted_block(tone, p));
    Some(mouse_area(card).on_press(open).interaction(mouse::Interaction::Pointer).into())
}

// ---- Colecciones

const LIST_HEADER: f32 = 130.0;

fn collection_header<'a>(p: Pal, title: &'a str, count: String) -> Element<'a, Message> {
    column![page_title(title, p), subtle(count, p)].spacing(4).padding(Padding::ZERO.left(6)).into()
}

fn collection_tabs<'a>(p: Pal, current: CollectionTab, saved_label: &'a str, saved_n: usize, on_pick: fn(CollectionTab) -> Message) -> Element<'a, Message> {
    let tab = |label: String, target: CollectionTab| {
        button(text(label).size(13).font(SEMIBOLD))
            .padding(Padding::new(7.0).left(15).right(15))
            .style(theme::segment(p, current == target))
            .on_press(on_pick(target))
    };
    row![
        tab("Catálogo".into(), CollectionTab::Catalog),
        tab(format!("{saved_label} ({saved_n})"), CollectionTab::Saved),
    ]
    .spacing(8)
    .padding(Padding::ZERO.left(6))
    .into()
}

fn albums<'a>(app: &'a App, items: &'a [Album]) -> Element<'a, Message> {
    let p = app.pal;
    let saved = &app.library.saved_albums;
    let tabs = collection_tabs(p, app.albums_tab, "Guardados", saved.len(), Message::SetAlbumsTab);
    if app.albums_tab == CollectionTab::Saved {
        let head = column![
            collection_header(p, "Álbumes", plural(saved.len(), "álbum guardado", "álbumes guardados")),
            tabs,
        ]
        .spacing(14);
        if saved.is_empty() {
            return column![
                head,
                message_page(app, Icon::Album, "No hay álbumes guardados", Some("Pulsa «Guardar» en cualquier álbum para añadirlo aquí."), None),
            ]
            .spacing(18)
            .into();
        }
        return column![head, card_grid(app, saved, content_width(app), LIST_HEADER, saved_album_card)]
            .spacing(18)
            .into();
    }
    let head = column![
        collection_header(p, "Álbumes", plural(items.len(), "álbum", "álbumes")),
        tabs,
    ]
    .spacing(14);
    if items.is_empty() {
        return column![head, message_page(app, Icon::Album, "No hay álbumes", None, None)].spacing(18).into();
    }
    column![head, card_grid(app, items, content_width(app), LIST_HEADER, album_card)]
        .spacing(18)
        .into()
}

fn artists<'a>(app: &'a App, items: &'a [Artist]) -> Element<'a, Message> {
    let p = app.pal;
    let following = &app.library.following;
    let tabs = collection_tabs(p, app.artists_tab, "Siguiendo", following.len(), Message::SetArtistsTab);
    if app.artists_tab == CollectionTab::Saved {
        let head = column![
            collection_header(p, "Artistas", plural(following.len(), "artista seguido", "artistas seguidos")),
            tabs,
        ]
        .spacing(14);
        if following.is_empty() {
            return column![
                head,
                message_page(app, Icon::Artists, "Aún no sigues a ningún artista", Some("Pulsa «Seguir» en la página de un artista para verlo aquí."), None),
            ]
            .spacing(18)
            .into();
        }
        return column![head, card_grid(app, following, content_width(app), LIST_HEADER, followed_artist_card)]
            .spacing(18)
            .into();
    }
    let head = column![
        collection_header(p, "Artistas", plural(items.len(), "artista", "artistas")),
        tabs,
    ]
    .spacing(14);
    if items.is_empty() {
        return column![head, message_page(app, Icon::Artists, "No hay artistas", None, None)].spacing(18).into();
    }
    column![head, card_grid(app, items, content_width(app), LIST_HEADER, artist_card)]
        .spacing(18)
        .into()
}

fn play_buttons<'a>(p: Pal, enabled: bool) -> Vec<Element<'a, Message>> {
    vec![
        pill("Reproducir", Some(Icon::Play), theme::primary(p), Color::WHITE, enabled.then_some(Message::PlayAll { shuffle: false })),
        pill("Aleatorio", Some(Icon::Shuffle), theme::secondary(p), p.text, enabled.then_some(Message::PlayAll { shuffle: true })),
    ]
}

fn tracks<'a>(app: &'a App, items: &'a [Track], total: Option<u64>) -> Element<'a, Message> {
    let p = app.pal;
    let count = total.unwrap_or(items.len() as u64) as usize;
    let header = column![
        collection_header(p, "Canciones", plural(count, "canción", "canciones")),
        container(row(play_buttons(p, !items.is_empty())).spacing(10)).padding(Padding::ZERO.left(6)),
    ]
    .spacing(16);
    let list = column![
        track_table_header(app, true),
        track_list(app, items, ListRef::Page, RowOptions { show_cover: true, show_album: true, album_numbers: false }, 175.0),
    ]
    .spacing(4);
    column![header, list].spacing(20).into()
}

fn favorites(app: &App) -> Element<'_, Message> {
    let p = app.pal;
    let favs = &app.library.favorites;
    let count = favs.len();
    let secs: f64 = favs.iter().map(|s| s.track.duration_secs()).sum();
    let mut actions = play_buttons(p, count > 0);
    actions.extend(download_button(app, favs.iter().map(|s| s.track.id.as_str())));
    actions.extend(keep_playlist(app,"liked"));
    let mut meta_str = plural(count, "canción", "canciones");
    if secs > 0.0 {
        meta_str = format!("{meta_str} · {}", fmt_total(secs));
    }
    let compact = content_width(app) < COMPACT_W;
    let side = if compact { 132.0 } else { 212.0 };
    let art = container(liked_cover(side, theme::R_XL))
        .width(side)
        .height(side)
        .style(theme::art_shadow(p, theme::R_XL, 24.0));
    let head = custom_hero(app, art.into(), "Playlist", "Canciones que te gustan", vec![meta_text(meta_str, p)], actions);
    if count == 0 {
        return column![
            head,
            message_page(app, Icon::Heart, "Aún no hay favoritos", Some("Pulsa el corazón de una canción para guardarla aquí."), None),
        ]
        .spacing(22)
        .into();
    }
    let body = column![track_table_header(app, true), saved_rows(app, favs, HERO_H + 64.0)].spacing(4);
    column![head, body].spacing(24).into()
}

fn saved_rows<'a>(app: &'a App, saved: &'a [SavedTrack], top_offset: f32) -> Element<'a, Message> {
    let total = saved.len();
    let scroll = (app.scroll_y - top_offset).max(0.0);
    let first = ((scroll / ROW_H) as usize).saturating_sub(20);
    let last = (first + (app.viewport_h / ROW_H) as usize + 40).min(total);
    let mut col = column![Space::new().height(first as f32 * ROW_H)].spacing(2);
    for i in first..last {
        col = col.push(saved_row(app, &saved[i].track, i));
    }
    col.push(Space::new().height((total - last) as f32 * ROW_H)).into()
}

fn fmt_size(bytes: u64) -> String {
    if bytes<1024 {return format!("{bytes} B")}
    if bytes<1024*1024 {return format!("{:.0} KiB",bytes as f64/1024.)}
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1024.0 { format!("{:.1} GB", mb / 1024.0) } else { format!("{mb:.0} MB") }
}

fn keep_playlist<'a>(app: &'a App,id:&str)->Option<Element<'a,Message>>{
    if !app.can_download{return None}
    let active=app.offline_index.lists.contains_key(id);
    let p=app.pal;
    Some(pill(if active{"Dejar de sincronizar"}else{"Mantener sin conexión"},None,theme::secondary(p),if active{p.accent}else{p.text},Some(Message::Copies(crate::app::copies::Action::Toggle(id.to_string())))))
}

fn downloads(app: &App) -> Element<'_, Message> {
    let p = app.pal;
    let index = &app.offline_index;
    let count = index.items.len();
    let mut summary = plural(count, "canción", "canciones");
    if count > 0 {
        summary = format!("{summary} · {}", fmt_size(index.total_size()));
    }
    let pending = app.download_queue.len();
    let mut actions = play_buttons(p, count > 0);
    if count > 0 {
        actions.push(pill("Eliminar todo", Some(Icon::Trash), theme::secondary(p), p.text, Some(Message::RemoveAllDownloadsOpen)));
    }
    let compact = content_width(app) < COMPACT_W;
    let side = if compact { 132.0 } else { 188.0 };
    let art = container(downloads_cover(side, theme::R_XL))
        .width(side)
        .height(side)
        .style(theme::art_shadow(p, theme::R_XL, 20.0));
    let mut col = column![custom_hero(app, art.into(), "Sin conexión", "Descargas", vec![meta_text(summary, p)], actions)].spacing(20);

    if !index.lists.is_empty() {
        use crate::app::copies::Action;
        col=col.push(row![text("Playlists sincronizadas").size(17).font(BOLD).color(p.text).width(Length::Fill),
            pill("Sincronizar ahora",None,theme::secondary(p),p.text,Some(Message::Copies(Action::Refresh)))].align_y(Alignment::Center));
        for (id,list) in &index.lists {
            let count=list.ids.iter().filter(|x|index.get(x).is_some()).count();
            col=col.push(row![column![text(list.title.clone()).size(14).color(p.text),text(format!("Disponibles · {} de {}",count,list.ids.len())).size(12).color(p.muted)].width(Length::Fill),
            pill("Reproducir",Some(Icon::Play),theme::secondary(p),p.text,(count>0).then(||Message::Copies(Action::Play(id.clone())))),
            pill("Desvincular",None,theme::secondary(p),p.text,Some(Message::Copies(Action::Toggle(id.clone()))))].spacing(8).align_y(Alignment::Center));
        }
    }
    if let Some(current) = app.download_queue.front() {
        let (received, expected) = app.download_progress.bytes();
        let progress = if expected > 0 { format!("{} de {}", fmt_size(received), fmt_size(expected)) } else { fmt_size(received) };
        let state = if app.downloading { "Descargando" } else { "En pausa" };
        let status = format!("{state} · {} · {pending} en cola · {progress}", current.title);
        col = col.push(
            container(
                row![icon(Icon::ArrowDown, 15.0, p.accent), text(status).size(13).font(MEDIUM).color(p.text).width(Length::Fill),
                     pill(if app.downloading {"Pausar"} else {"Reanudar"},None,theme::secondary(p),p.text,Some(Message::ToggleTransfers)),
                     pill("Cancelar cola",None,theme::secondary(p),p.err,Some(Message::CancelTransfers))]
                    .spacing(10)
                    .align_y(Alignment::Center),
            )
            .padding(Padding::new(10.0).left(14).right(14))
            .style(theme::rounded(p.surface_high, theme::R_MD)),
        );
    }
    if count == 0 {
        let hint = if app.can_download {
            "Usa «Descargar» en un álbum o una playlist para escucharlos sin conexión."
        } else {
            "Para descargar necesitas una fuente compatible y permiso de descarga."
        };
        return col.push(message_page(app, Icon::ArrowDown, "No hay descargas", Some(hint), None)).into();
    }
    let top = if pending > 0 { 290.0 } else { 250.0 };
    let total = count;
    let scroll = (app.scroll_y - top).max(0.0);
    let first = ((scroll / ROW_H) as usize).saturating_sub(20);
    let last = (first + (app.viewport_h / ROW_H) as usize + 40).min(total);
    let mut rows = column![track_table_header(app, true), Space::new().height(first as f32 * ROW_H)].spacing(2);
    for i in first..last {
        rows = rows.push(saved_row(app, &index.items[i].track, i));
    }
    col.push(rows.push(Space::new().height((total - last) as f32 * ROW_H))).into()
}

fn download_button<'a>(app: &'a App, tracks: impl Iterator<Item = &'a str>) -> Option<Element<'a, Message>> {
    if !app.can_download {
        return None;
    }
    let (mut total, mut stored) = (0, 0);
    for id in tracks {
        if !app.sources.downloadable(id) { continue; }
        total += 1;
        if app.offline_index.get(id).is_some() {
            stored += 1;
        }
    }
    let p = app.pal;
    if total == 0 {
        return None;
    }
    if total == stored {
        return Some(pill("Descargado", Some(Icon::Check), theme::secondary(p), p.accent, None));
    }
    Some(pill("Descargar", Some(Icon::ArrowDown), theme::secondary(p), p.text, Some(Message::DownloadPage)))
}

fn saved_row<'a>(app: &'a App, t: &'a Track, i: usize) -> Element<'a, Message> {
    let opts = RowOptions { show_cover: true, show_album: true, album_numbers: false };
    single_row(app, t, ListRef::Page, i, &opts)
}

fn playlists(app: &App) -> Element<'_, Message> {
    let p = app.pal;
    let lib = &app.library;
    let import_btn = pill("Importar de Spotify", Some(Icon::Plus), theme::secondary(p), p.text, Some(Message::OpenSpotifyImport));
    let new_btn = pill("Nueva playlist", Some(Icon::Plus), theme::primary(p), Color::WHITE, Some(Message::NewPlaylistOpen(Vec::new())));
    let header = row![
        column![page_title("Playlists", p)].width(Length::Fill).padding(Padding::ZERO.left(6)),
        row![app.settings.capabilities.spotify_imports.unwrap_or(true).then_some(import_btn), new_btn].spacing(10),
    ]
    .align_y(Alignment::Center);

    let mut col = column![header].spacing(26);
    if lib.playlists.is_empty() && lib.saved_playlists.is_empty() {
        return col
            .push(message_page(app, Icon::Playlists, "Aún no hay playlists", Some("Crea una o guarda las que te gusten."), None))
            .into();
    }
    let columns = ((content_width(app) / (CARD_W + 8.0)).floor() as usize).max(1);
    let mine: Vec<Element<'_, Message>> = lib
        .playlists
        .iter()
        .map(|pl| {
            let sub = plural(pl.track_count.unwrap_or(0) as usize, "canción", "canciones");
            tile(
                app,
                pl.cover_url.as_deref(),
                false,
                pl.name.clone(),
                sub,
                Message::Go(Route::UserPlaylist(pl.id.clone())),
                Some(Message::PlayUserPlaylist(pl.id.clone())),
            )
        })
        .collect();
    let saved: Vec<Element<'_, Message>> = lib
        .saved_playlists
        .iter()
        .map(|pl| {
            let sub = if pl.available == Some(false) {
                "Temporalmente no disponible".into()
            } else {
                plural(pl.track_count.unwrap_or(0) as usize, "canción", "canciones")
            };
            tile(
                app,
                pl.cover_url.as_deref(),
                false,
                pl.title.clone(),
                sub,
                Message::Go(Route::Playlist(pl.id.clone())),
                (pl.available != Some(false)).then(|| Message::PlayPlaylist(pl.id.clone())),
            )
        })
        .collect();
    if !mine.is_empty() {
        col = col.push(grid_block("Tuyas", mine, columns, p));
    }
    if !saved.is_empty() {
        col = col.push(grid_block("Guardadas", saved, columns, p));
    }
    col.into()
}

fn grid_block<'a>(title: &'a str, cells: Vec<Element<'a, Message>>, columns: usize, p: Pal) -> Element<'a, Message> {
    let mut rows = column![].spacing(8);
    let mut it = cells.into_iter().peekable();
    while it.peek().is_some() {
        rows = rows.push(row(it.by_ref().take(columns)).spacing(8));
    }
    column![container(section_title(title, p)).padding(Padding::ZERO.left(6)), rows].spacing(12).into()
}

// ---- Detalle (Álbum, Artista editorial panorámico, Playlist)

const HERO_H: f32 = 264.0;
const COMPACT_W: f32 = 620.0;

fn custom_hero<'a>(
    app: &'a App,
    art: Element<'a, Message>,
    kind: &'a str,
    title: &'a str,
    meta: Vec<Element<'a, Message>>,
    actions: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let p = app.pal;
    let compact = content_width(app) < COMPACT_W;
    let (clean_title, explicit) = clean_explicit(title);
    let size = match (compact, clean_title.chars().count() > 34) {
        (true, _) => 26,
        (false, true) => 34,
        (false, false) => 44,
    };
    let title_el: Element<'a, Message> = if explicit {
        row![text(clean_title).size(size).font(BOLD).color(p.text), explicit_badge(p, false)]
            .spacing(10)
            .align_y(Alignment::Center)
            .into()
    } else {
        text(clean_title).size(size).font(BOLD).color(p.text).into()
    };
    let info = column![
        text(kind.to_uppercase()).size(11.5).font(SEMIBOLD).color(p.accent),
        title_el,
        row(meta).spacing(10).align_y(Alignment::Center).wrap(),
        Space::new().height(10),
        row(actions).spacing(10).align_y(Alignment::Center).wrap().vertical_spacing(8),
    ]
    .spacing(6)
    .width(Length::Fill);
    row![art, info]
        .spacing(if compact { 18 } else { 28 })
        .align_y(if compact { Alignment::Center } else { Alignment::End })
        .padding(Padding::ZERO.left(6).right(6).top(8))
        .into()
}

fn hero<'a>(
    app: &'a App,
    url: Option<&str>,
    round: bool,
    kind: &'a str,
    title: &'a str,
    meta: Vec<Element<'a, Message>>,
    actions: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let compact = content_width(app) < COMPACT_W;
    let side = if compact { 132.0 } else { 216.0 };
    let radius = if round { side / 2.0 } else { theme::R_XL };
    let art = if round {
        cover_with_seed(app, url, title, side, radius, ArtSize::Card)
    } else {
        cover_shadow(app, url, title, side, radius, ArtSize::Card, 26.0)
    };
    custom_hero(app, art, kind, title, meta, actions)
}

fn meta_text<'a>(t: impl text::IntoFragment<'a>, p: Pal) -> Element<'a, Message> {
    text(t).size(14).color(p.muted).into()
}

fn meta_link<'a>(t: impl text::IntoFragment<'a>, p: Pal, msg: Message) -> Element<'a, Message> {
    button(text(t).size(14).font(SEMIBOLD)).padding(0).style(theme::link(p, p.text)).on_press(msg).into()
}

fn total_seconds(tracks: &[Track]) -> f64 {
    tracks.iter().map(Track::duration_secs).sum()
}

fn album<'a>(app: &'a App, a: &'a Album) -> Element<'a, Message> {
    let p = app.pal;
    let mut meta = Vec::new();
    if let Some(name) = a.artist.as_deref().filter(|s| !s.is_empty()) {
        meta.push(match a.artist_id.as_deref().filter(|s| !s.is_empty()) {
            Some(id) => meta_link(name, p, Message::Go(Route::Artist(id.to_string()))),
            None => meta_text(name, p),
        });
    }
    let mut details = Vec::new();
    if let Some(y) = a.year {
        details.push(y.to_string());
    }
    details.push(plural(a.tracks.len(), "canción", "canciones"));
    if total_seconds(&a.tracks) > 0.0 {
        details.push(fmt_total(total_seconds(&a.tracks)));
    }
    meta.push(meta_text(details.join(" · "), p));

    let saved = app.library.album_saved(&a.id);
    let mut actions = play_buttons(p, !a.tracks.is_empty());
    actions.push(pill(
        if saved { "Guardado" } else { "Guardar" },
        Some(if saved { Icon::Check } else { Icon::Plus }),
        theme::secondary(p),
        if saved { p.accent } else { p.text },
        Some(Message::ToggleSaveAlbum(a.id.clone())),
    ));
    actions.extend(download_button(app, a.tracks.iter().map(|t| t.id.as_str())));
    let list = column![
        track_table_header(app, false),
        track_list(
            app,
            &a.tracks,
            ListRef::Page,
            RowOptions { show_cover: false, show_album: false, album_numbers: true },
            HERO_H + 64.0,
        ),
    ]
    .spacing(4);
    column![hero(app, a.cover_url.as_deref(), false, "Álbum", &a.title, meta, actions), list]
        .spacing(26)
        .into()
}

/// Página de Artista con Hero editorial full-bleed (como iOS, Android y Spotify Windows),
/// tarjeta «Último lanzamiento» y pestañas Música / Álbumes.
fn artist<'a>(app: &'a App, page: &'a ArtistPage) -> Element<'a, Message> {
    let p = app.pal;
    let a = &page.artist;
    let following = app.library.is_following(&a.id);
    let white = Color::WHITE;
    let soft_white = Color { a: 0.78, ..white };

    // Fondo del banner panorámico: prefiere `banner_url` del servidor y cae a `image_url`.
    let banner_h = 310.0;
    let hero_photo = a
        .banner_url
        .as_deref()
        .filter(|u| !u.is_empty())
        .or_else(|| a.image_url.as_deref().filter(|u| !u.is_empty()));
    let bg_photo: Element<'a, Message> = match hero_photo {
        Some(url) => match app.art.get(&(url.to_string(), ArtSize::Big)).or_else(|| app.art.get(&(url.to_string(), ArtSize::Card))) {
            Some(crate::art::ArtState::Ready(art)) => image(art.handle.clone())
                .width(Length::Fill)
                .height(banner_h)
                .content_fit(ContentFit::Cover)
                .into(),
            _ => {
                let (c1, c2) = crate::art::seed_gradient(&a.name);
                let u = url.to_string();
                let placeholder = container(Space::new().width(Length::Fill).height(banner_h)).style(theme::seed_gradient(c1, c2, 0.0));
                iced::widget::sensor(placeholder)
                    .anticipate(600)
                    .on_show(move |_| Message::NeedArt(u.clone(), ArtSize::Big))
                    .into()
            }
        },
        None => {
            let (c1, c2) = crate::art::seed_gradient(&a.name);
            container(Space::new().width(Length::Fill).height(banner_h))
                .style(theme::seed_gradient(c1, c2, 0.0))
                .into()
        }
    };

    let mut summary_parts = Vec::new();
    if !page.albums.is_empty() {
        summary_parts.push(plural(page.albums.len(), "álbum", "álbumes"));
    }
    if !page.singles.is_empty() {
        summary_parts.push(plural(page.singles.len(), "sencillo", "sencillos"));
    }
    if !page.tracks.is_empty() {
        summary_parts.push(plural(page.tracks.len(), "canción", "canciones"));
    }

    let play_btn = pill(
        "Reproducir",
        Some(Icon::Play),
        theme::primary(p),
        white,
        (!page.tracks.is_empty()).then_some(Message::PlayAll { shuffle: false }),
    );
    let shuffle_btn = pill(
        "Aleatorio",
        Some(Icon::Shuffle),
        theme::glass(false),
        white,
        (!page.tracks.is_empty()).then_some(Message::PlayAll { shuffle: true }),
    );
    let follow_btn = pill(
        if following { "Siguiendo" } else { "Seguir" },
        Some(if following { Icon::Check } else { Icon::Plus }),
        theme::glass(following),
        if following { Color::from_rgb(0.69, 0.54, 1.0) } else { white },
        Some(Message::ToggleFollow(a.clone())),
    );

    let title_size = if a.name.chars().count() > 26 { 38 } else { 48 };
    let hero_fg = container(
        column![
            space().height(Length::Fill),
            text("ARTISTA").size(11.5).font(BOLD).color(Color::from_rgb(0.75, 0.63, 1.0)),
            text(a.name.as_str()).size(title_size).font(BOLD).color(white),
            if !summary_parts.is_empty() {
                Element::from(text(summary_parts.join(" · ")).size(14).font(MEDIUM).color(soft_white))
            } else {
                Space::new().height(0).into()
            },
            Space::new().height(10),
            row![play_btn, shuffle_btn, follow_btn].spacing(10).align_y(Alignment::Center).wrap().vertical_spacing(8),
        ]
        .spacing(4),
    )
    .padding(Padding::new(super::PAGE_MARGIN).bottom(24))
    .width(Length::Fill)
    .height(banner_h);

    let hero_banner = stack![
        bg_photo,
        container(Space::new()).width(Length::Fill).height(banner_h).style(theme::artist_scrim(p)),
        hero_fg,
    ]
    .width(Length::Fill)
    .height(banner_h);

    let mut body = column![].spacing(26).padding(Padding::ZERO.left(super::PAGE_MARGIN).right(super::PAGE_MARGIN));

    // Pestañas estilo Android (`TextTabs`: Música / Álbumes).
    let has_discography = !page.albums.is_empty() || !page.singles.is_empty();
    if has_discography {
        let tab_btn = |label: &'static str, target: ArtistTab| {
            let active = app.artist_tab == target;
            button(
                column![
                    text(label).size(14.5).font(if active { BOLD } else { MEDIUM }).color(if active { p.text } else { p.muted }),
                    container(Space::new().width(28).height(3))
                        .style(theme::rounded(if active { p.accent } else { Color::TRANSPARENT }, theme::PILL)),
                ]
                .spacing(6)
                .align_x(Alignment::Center),
            )
            .padding(Padding::new(4.0).left(8).right(8))
            .style(theme::link(p, p.text))
            .on_press(Message::SetArtistTab(target))
        };
        body = body.push(row![tab_btn("Música", ArtistTab::Music), tab_btn("Álbumes", ArtistTab::Albums)].spacing(18));
    }

    let columns = ((content_width(app) / (CARD_W + 8.0)).floor() as usize).max(1);

    if app.artist_tab == ArtistTab::Music || !has_discography {
        // Tarjeta «Último lanzamiento» (como Android `LatestRelease`).
        if let Some(latest) = page
            .albums
            .iter()
            .chain(page.singles.iter())
            .max_by_key(|al| al.year.unwrap_or(0))
        {
            let latest_card = {
                let mut sub = Vec::new();
                if let Some(y) = latest.year {
                    sub.push(y.to_string());
                }
                if let Some(n) = latest.track_count {
                    sub.push(plural(n as usize, "canción", "canciones"));
                }
                let play_btn = button(container(icon(Icon::Play, 18.0, Color::WHITE)).center(Length::Fixed(42.0)))
                    .padding(0)
                    .style(theme::play_solid(Color::WHITE, p.accent_solid))
                    .on_press(Message::PlayAlbum(latest.id.clone()));
                let r = row![
                    cover_shadow(app, latest.cover_url.as_deref(), &latest.title, 72.0, theme::R_MD, ArtSize::Thumb, 12.0),
                    column![
                        text("ÚLTIMO LANZAMIENTO").size(10.5).font(BOLD).color(p.accent),
                        title_line(&latest.title, 16.5, BOLD, p.text, p, false),
                        clipped(line(sub.join(" · "), 13).color(p.muted)),
                    ]
                    .spacing(3)
                    .width(Length::Fill),
                    play_btn,
                ]
                .spacing(16)
                .align_y(Alignment::Center);
                let box_el = container(r).padding(16).width(Length::Fill).max_width(560).style(theme::block(p));
                mouse_area(box_el)
                    .on_press(Message::Go(Route::Album(latest.id.clone())))
                    .interaction(mouse::Interaction::Pointer)
            };
            body = body.push(latest_card);
        }

        if !page.tracks.is_empty() {
            let n = page.tracks.len().min(10);
            let mut pop_head = row![section_title("Populares", p), space().width(Length::Fill)].align_y(Alignment::Center);
            pop_head = pop_head.push(see_all(p, Message::Go(Route::ArtistTracks(a.id.clone(), a.name.clone()))));
            body = body.push(
                column![
                    container(pop_head).padding(Padding::ZERO.left(6).right(6)),
                    track_list(
                        app,
                        &page.tracks[..n],
                        ListRef::Page,
                        RowOptions { show_cover: true, show_album: true, album_numbers: false },
                        0.0,
                    )
                ]
                .spacing(10),
            );
        }
        if !page.playlists.is_empty() {
            let cells: Vec<_> = page.playlists.iter().map(|pl| playlist_card(app, pl)).collect();
            body = body.push(grid_block("Playlists del artista", cells, columns, p));
        } else if page.playlists_status.as_deref() == Some("preparing") {
            body = body.push(
                container(
                    row![
                        icon(Icon::Playlists, 15.0, p.accent),
                        text("Preparando playlists de este artista…").size(13).font(MEDIUM).color(p.muted),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::new(12.0).left(16).right(16))
                .style(theme::block(p)),
            );
        }
        if !page.albums.is_empty() {
            let cells: Vec<_> = page.albums.iter().take(12).map(|x| album_card(app, x)).collect();
            body = body.push(grid_block("Álbumes", cells, columns, p));
        }
        if !page.singles.is_empty() {
            let cells: Vec<_> = page.singles.iter().take(12).map(|x| album_card(app, x)).collect();
            body = body.push(grid_block("Sencillos y EP", cells, columns, p));
        }
    } else {
        if !page.albums.is_empty() {
            body = body.push(grid_block("Álbumes", page.albums.iter().map(|x| album_card(app, x)).collect(), columns, p));
        }
        if !page.singles.is_empty() {
            body = body.push(grid_block("Sencillos y EP", page.singles.iter().map(|x| album_card(app, x)).collect(), columns, p));
        }
    }

    column![hero_banner, body].spacing(18).into()
}

fn playlist<'a>(app: &'a App, pl: &'a Playlist) -> Element<'a, Message> {
    let p = app.pal;
    let saved = app.library.playlist_saved(&pl.id);
    let mut meta = vec![meta_text(
        format!("{} · {}", plural(pl.tracks.len(), "canción", "canciones"), fmt_total(total_seconds(&pl.tracks))),
        p,
    )];
    if pl.next_status.as_deref() == Some("queued") {
        meta.push(
            container(line("Añadiendo más canciones…", 11.5).font(SEMIBOLD).color(p.accent))
                .padding(Padding::new(3.0).left(10).right(10))
                .style(theme::rounded(p.primary_container, theme::PILL))
                .into(),
        );
    }
    let eyebrow = match pl.kind.as_deref() {
        Some("dj") => "Selección de DJ Lua",
        Some("radio") => "Radio con IA",
        Some("daily_mix" | "daily_discovery") => "Para ti · IA",
        _ => "Playlist",
    };
    let mut actions = play_buttons(p, !pl.tracks.is_empty());
    actions.push(pill(
        if saved { "Guardada" } else { "Guardar" },
        Some(if saved { Icon::Check } else { Icon::Plus }),
        theme::secondary(p),
        if saved { p.accent } else { p.text },
        Some(Message::ToggleSavePlaylist(pl.id.clone())),
    ));
    actions.extend(download_button(app, pl.tracks.iter().map(|t| t.id.as_str())));
    let mut page_col = column![hero(app, pl.cover_url.as_deref(), false, eyebrow, &pl.title, meta, actions)].spacing(22);
    if let Some(msg) = pl.message.as_deref().filter(|m| !m.is_empty()) {
        page_col = page_col.push(
            container(
                row![icon(Icon::Flame, 15.0, p.accent), text(msg).size(13.5).color(p.text)]
                    .spacing(8)
                    .align_y(Alignment::Center),
            )
            .padding(14)
            .width(Length::Fill)
            .style(theme::block(p)),
        );
    }
    let list = column![
        track_table_header(app, true),
        track_list(
            app,
            &pl.tracks,
            ListRef::Page,
            RowOptions { show_cover: true, show_album: true, album_numbers: false },
            HERO_H + 64.0,
        ),
    ]
    .spacing(4);
    page_col.push(list).into()
}

fn user_playlist<'a>(app: &'a App, pl: &'a UserPlaylist) -> Element<'a, Message> {
    let p = app.pal;
    let covers: Vec<&str> = pl.tracks.iter().filter_map(|s| s.track.cover()).collect();
    let secs: f64 = pl.tracks.iter().map(|s| s.track.duration_secs()).sum();
    let meta = vec![meta_text(format!("{} · {}", plural(pl.tracks.len(), "canción", "canciones"), fmt_total(secs)), p)];
    let mut actions = play_buttons(p, !pl.tracks.is_empty());
    if !pl.tracks.is_empty() {
        let edit_btn = if app.playlist_edit {
            pill("Listo", Some(Icon::Check), theme::primary(p), Color::WHITE, Some(Message::TogglePlaylistEdit))
        } else {
            pill("Editar orden", Some(Icon::Edit), theme::secondary(p), p.text, Some(Message::TogglePlaylistEdit))
        };
        actions.push(edit_btn);
        if app.settings.personalization() {
            let rev = match app.pages.get(&Route::UserPlaylist(pl.id.clone())) {
                Some(PageData::UserPlaylist(_, r)) => *r,
                _ => app.library.rev,
            };
            actions.push(pill(
                "Editar con Lua",
                Some(Icon::Flame),
                theme::secondary(p),
                p.accent,
                Some(Message::OpenDjEditPlaylist {
                    id: pl.id.clone(),
                    name: pl.name.clone(),
                    rev,
                    tracks: pl.tracks.iter().map(|s| s.track.clone()).collect(),
                }),
            ));
        }
    }
    actions.extend(download_button(app, pl.tracks.iter().map(|s| s.track.id.as_str())));
    actions.extend(keep_playlist(app,&pl.id));
    actions.push(icon_btn(Icon::Edit, 17.0, p, false, Some(Message::RenameOpen(pl.id.clone(), pl.name.clone()))));
    actions.push(icon_btn(Icon::Trash, 17.0, p, false, Some(Message::DeleteOpen(pl.id.clone(), pl.name.clone()))));

    // Mosaico 2×2 automático como iOS `PlaylistArt`.
    let compact = content_width(app) < COMPACT_W;
    let side = if compact { 132.0 } else { 216.0 };
    let art = container(mosaic_cover(app, &covers, &pl.name, side, theme::R_XL, ArtSize::Card))
        .width(side)
        .height(side)
        .style(theme::art_shadow(p, theme::R_XL, 24.0));
    let head = custom_hero(app, art.into(), "Tu playlist", &pl.name, meta, actions);
    if pl.tracks.is_empty() {
        return column![
            head,
            message_page(app, Icon::Playlists, "Esta playlist está vacía", Some("Añade canciones desde el menú «…» de cualquier lista."), None)
        ]
        .spacing(26)
        .into();
    }
    if app.playlist_edit {
        let total = pl.tracks.len();
        let mut edit_col = column![].spacing(4);
        for (i, s) in pl.tracks.iter().enumerate() {
            let t = &s.track;
            let up = (i > 0).then(|| Message::MoveInPlaylist(pl.id.clone(), i, true));
            let down = (i + 1 < total).then(|| Message::MoveInPlaylist(pl.id.clone(), i, false));
            let rm = Message::RemoveFromPlaylist(pl.id.clone(), t.id.clone());
            let r = row![
                container(text(i + 1).size(13).font(MEDIUM).color(p.muted)).center_x(Length::Fixed(28.0)),
                cover_with_seed(app, t.cover(), &t.title, 42.0, theme::R_SM + 1.0, ArtSize::Thumb),
                column![
                    title_line(&t.title, 14.0, MEDIUM, p.text, p, false),
                    clipped(line(t.artist_line(), 12.5).color(p.muted)),
                ]
                .spacing(2)
                .width(Length::Fill),
                icon_btn(Icon::ArrowUp, 15.0, p, false, up),
                icon_btn(Icon::ArrowDown, 15.0, p, false, down),
                icon_btn(Icon::Trash, 15.0, p, false, Some(rm)),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
            .height(ROW_H);
            edit_col = edit_col.push(
                container(r)
                    .padding(Padding::ZERO.left(10).right(10))
                    .style(theme::rounded(p.surface, theme::R_LG)),
            );
        }
        return column![head, edit_col].spacing(24).into();
    }
    let body = column![track_table_header(app, true), saved_rows(app, &pl.tracks, HERO_H + 64.0)].spacing(4);
    column![head, body].spacing(24).into()
}

// ---- Ajustes

fn settings(app: &App) -> Element<'_, Message> {
    let p = app.pal;
    let group = |title: &'static str, description: &'static str, control: Element<'static, Message>| -> Element<'static, Message> {
        container(
            row![
                column![
                    text(title).size(14.5).font(SEMIBOLD).color(p.text),
                    text(description).size(13).color(p.muted)
                ]
                .spacing(3)
                .width(Length::Fill),
                control,
            ]
            .spacing(24)
            .align_y(Alignment::Center),
        )
        .padding(18)
        .style(theme::block(p))
        .into()
    };

    let current_quality = app.settings.quality.clone();
    let quality = row(
        [("original", "Original"), ("320", "320"), ("192", "192"), ("128", "128")].into_iter().map(move |(v, label)| {
            button(text(label).size(13).font(SEMIBOLD))
                .padding(Padding::new(7.0).left(14).right(14))
                .style(theme::segment(p, current_quality == v))
                .on_press(Message::SetQuality(v))
                .into()
        }),
    )
    .spacing(6);
    let cur_theme = app.settings.theme;
    let theme_ctl = row(
        [(ThemeChoice::System, "Sistema"), (ThemeChoice::Dark, "Oscuro"), (ThemeChoice::Light, "Claro")]
            .into_iter()
            .map(move |(v, label)| {
                button(text(label).size(13).font(SEMIBOLD))
                    .padding(Padding::new(7.0).left(14).right(14))
                    .style(theme::segment(p, cur_theme == v))
                    .on_press(Message::SetTheme(v))
                    .into()
            }),
    )
    .spacing(6);

    let spatial_on = app.settings.spatial;
    let spatial_ctl = row([(true, "Sí"), (false, "No")].into_iter().map(move |(v, label)| {
        button(text(label).size(13).font(SEMIBOLD))
            .padding(Padding::new(7.0).left(14).right(14))
            .style(theme::segment(p, spatial_on == v))
            .on_press(Message::SetSpatial(v))
            .into()
    }))
    .spacing(6);

    let autoplay_on = app.settings.autoplay;
    let autoplay_ctl = row([(true, "Sí"), (false, "No")].into_iter().map(move |(v, label)| {
        button(text(label).size(13).font(SEMIBOLD))
            .padding(Padding::new(7.0).left(14).right(14))
            .style(theme::segment(p, autoplay_on == v))
            .on_press(Message::SetAutoplay(v))
            .into()
    }))
    .spacing(6);

    let (server, user) = match &app.session {
        Some(s) => (s.api.origin.to_string(), s.user.username.clone()),
        None => Default::default(),
    };
    let account: Element<'_, Message> = container(
        row![
            column![
                text(user).size(15).font(BOLD).color(p.text),
                text(server).size(13).color(p.muted)
            ]
            .spacing(3)
            .width(Length::Fill),
            (!app.settings.online).then(|| pill("Cambiar contraseña", None, theme::secondary(p), p.text, Some(Message::PasswordOpen))),
            pill(if app.settings.online { "Salir del servidor" } else { "Cerrar sesión" }, None, theme::secondary(p), p.err, Some(Message::Logout)),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding(18)
    .style(theme::block(p))
    .into();

    let shortcuts: Element<'_, Message> = {
        let cmd = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" };
        let entries = [
            ("Reproducir / pausa", "Espacio".to_string()),
            ("Adelantar / retroceder 10 s", "→  ←".to_string()),
            ("Siguiente / anterior", format!("{cmd}→  {cmd}←")),
            ("Volumen", format!("{cmd}↑  {cmd}↓")),
            ("Silenciar / Aleatorio / Repetir", "M  ·  S  ·  R".to_string()),
            ("Vista inmersiva (pantalla completa)", "N".to_string()),
            ("Buscar", format!("{cmd}K  o  {cmd}F")),
            ("Letra / cola", format!("{cmd}L  {cmd}U")),
            ("Expandir / colapsar barra lateral", format!("{cmd}B")),
            ("Atrás / adelante", format!("{cmd}[  {cmd}]")),
            ("Pantalla completa de la ventana", if cfg!(target_os = "macos") { "⌃⌘F".to_string() } else { "F11".to_string() }),
        ];
        let mut col = column![text("Atajos de teclado").size(14.5).font(BOLD).color(p.text)].spacing(9);
        for (label, keys) in entries {
            col = col.push(
                row![
                    text(label).size(13).color(p.muted).width(Length::Fill),
                    container(text(keys).size(12).font(SEMIBOLD).color(p.text))
                        .padding(Padding::new(3.0).left(8).right(8))
                        .style(theme::kbd(p)),
                ]
                .align_y(Alignment::Center),
            );
        }
        container(col).padding(18).style(theme::block(p)).into()
    };

    let is_admin = !app.settings.capabilities.relayed && app.session.as_ref().is_some_and(|s| s.user.role.eq_ignore_ascii_case("admin"));
    let version = format!("DuoMusic para escritorio {}", env!("CARGO_PKG_VERSION"));

    // Personalización con IA («Música para ti») + Borrar historial.
    let seg = |label: &'static str, active: bool, msg: Message| {
        button(text(label).size(13).font(SEMIBOLD))
            .padding(Padding::new(7.0).left(14).right(14))
            .style(theme::segment(p, active))
            .on_press(msg)
    };
    let pers_enabled = app.personalization.as_ref().map(|x| x.enabled).unwrap_or(true);
    let pers_ctl = row![
        seg("Activada", pers_enabled, Message::RequestTogglePersonalization(true)),
        seg("Desactivada", !pers_enabled, Message::RequestTogglePersonalization(false)),
    ]
    .spacing(6);
    let pers_desc = match &app.personalization {
        Some(st) if !st.provider.available => "Guarda tus escuchas para «Para ti», radios y DJ Lua. (Proveedor IA no disponible ahora mismo).",
        _ => "Usa tu historial de escuchas para «Para ti», radios y DJ Lua. Los metadatos de tus escuchas pueden usarse por el proveedor de IA.",
    };
    let ai_card = container(
        column![
            row![
                column![
                    text("Música para ti (IA)").size(14.5).font(SEMIBOLD).color(p.text),
                    text(pers_desc).size(13).color(p.muted),
                ]
                .spacing(3)
                .width(Length::Fill),
                pers_ctl,
            ]
            .spacing(16)
            .align_y(Alignment::Center),
            row![
                pill("Abrir DJ Lua", Some(Icon::Flame), theme::secondary(p), p.accent, Some(Message::OpenDjLua(None))),
                pill("Borrar historial y selecciones IA", Some(Icon::Trash), theme::secondary(p), p.err, Some(Message::ClearHistoryOpen)),
            ]
            .spacing(10),
        ]
        .spacing(12),
    )
    .padding(18)
    .style(theme::block(p));

    // Dispositivos, Connect bidireccional, mando remoto y Android TV.
    let remote_in_ctl = row![
        seg("Activado", app.settings.remote_input_allowed, Message::SetRemoteInputAllowed(true)),
        seg("Desactivado", !app.settings.remote_input_allowed, Message::SetRemoteInputAllowed(false)),
    ]
    .spacing(6);
    let pairing = app.settings.capabilities.pairing.unwrap_or(true);
    let devices_card = container(
        column![
            row![
                column![
                    text(if pairing { "Dispositivos y Android TV" } else { "DuoMusic Connect" }).size(14.5).font(SEMIBOLD).color(p.text),
                    text("Controla este equipo desde otros dispositivos de la misma cuenta y servidor.").size(13).color(p.muted),
                ]
                .spacing(3)
                .width(Length::Fill),
                pairing.then(|| pill("Vincular Android TV", Some(Icon::Devices), theme::secondary(p), p.text, Some(Message::OpenLinkTv))),
            ]
            .spacing(16)
            .align_y(Alignment::Center),
            row![
                column![
                    text("Permitir mando remoto").size(13.5).font(SEMIBOLD).color(p.text),
                    text("Permite navegar por esta interfaz desde otro dispositivo de tu cuenta (remoteInput).").size(12.5).color(p.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                remote_in_ctl,
            ]
            .spacing(16)
            .align_y(Alignment::Center),
        ]
        .spacing(14),
    )
    .padding(18)
    .style(theme::block(p));

    let mut list_col = column![account].spacing(12).max_width(780);
    if app.settings.online && app.directory.account.is_some() {
        let enabled = !app.directory.busy;
        let mut picker = column![
            text("Cuenta general").size(14.5).font(SEMIBOLD).color(p.text),
            text(app.directory.issuer.clone()).size(12.5).color(p.muted),
            row![
                pill(if enabled { "Cambiar de servidor" } else { "Conectando…" },None,theme::secondary(p),p.text,
                    enabled.then_some(Message::Directory(Directory::Refresh))),
                pill("Invitaciones",None,theme::secondary(p),p.text,
                    enabled.then_some(Message::Directory(Directory::OpenBrowser))),
            ].spacing(8)
        ].spacing(9);
        if let Some(servers) = &app.directory.servers {
            if servers.is_empty() {
                picker=picker.push(text("Tu cuenta solo pertenece a este servidor.").size(13).color(p.muted));
            }
            for (index, server) in servers.iter().enumerate() {
                picker=picker.push(button(column![
                    text(if server.server_id == app.settings.server_id { format!("Reconectar · {}",server.name) } else {server.name.clone()}).size(14).font(SEMIBOLD),
                    text(server.route_label()).size(12)
                ].spacing(4)).padding(12).width(Length::Fill)
                    .style(theme::secondary(p)).on_press_maybe((enabled && !server.relay_required).then_some(Message::Directory(Directory::Select(index)))));
            }
        }
        if let Some(error)=&app.directory.error {
            picker=picker.push(text(error.clone()).size(13).color(p.err));
        }
        list_col = list_col.push(container(picker).width(Length::Fill).padding(18).style(theme::block(p)));
    }
    if app.sources.items.len() > 1 {
        let active = if app.settings.source.is_empty() {
            app.sources.default_source.as_deref().unwrap_or("")
        } else { &app.settings.source };
        let mut options = column![
            text("Módulo de catálogo").size(14.5).font(SEMIBOLD).color(p.text),
            text("Se aplica al inicio, la búsqueda y el explorador. Tu cola sigue sonando.").size(13).color(p.muted),
        ].spacing(8);
        for source in app.sources.items.values() {
            let label = if source.available { source.name.clone() } else { format!("{} · Sin conexión",source.name) };
            options = options.push(button(text(label).size(13).font(SEMIBOLD))
                .style(theme::segment(p, active == source.id)).padding(9)
                .on_press(Message::SelectSource(source.id.clone())));
        }
        list_col = list_col.push(container(options).width(Length::Fill).padding(18).style(theme::block(p)));
    }
    if app.settings.access.transcode != Some(false) {
        list_col = list_col.push(group("Calidad de audio", "Se aplica a la siguiente canción. Las numéricas se convierten en el servidor.", quality.into()));
    }
    if !app.settings.capabilities.server_side_audio {
        list_col = list_col.push(group("Audio espacial (Dolby Atmos)", "Solicita la pista espacial cuando esté disponible.", spatial_ctl.into()));
    }
    if app.settings.personalization() {
        list_col = list_col.push(group("Seguir escuchando", "Al acabarse la cola, continúa con música afín.", autoplay_ctl.into())).push(ai_card);
    }
    if app.settings.access.connect != Some(false) {
        list_col = list_col.push(devices_card);
    }
    list_col = list_col.push(group("Apariencia", "Oscuro, claro o lo que use el sistema.", theme_ctl.into()));

    if is_admin {
        let mut status_col = column![
            text("Biblioteca del servidor").size(14.5).font(SEMIBOLD).color(p.text),
            text(
                app.scan_status
                    .as_deref()
                    .unwrap_or("Vuelve a escanear los archivos locales en tu servidor DuoMusic.")
            )
            .size(13)
            .color(p.muted),
        ]
        .spacing(3)
        .width(Length::Fill);
        let _ = &mut status_col;
        list_col = list_col.push(
            container(
                row![
                    status_col,
                    pill(
                        if app.scan_busy { "Escaneando…" } else { "Escanear biblioteca" },
                        None,
                        theme::secondary(p),
                        p.text,
                        (!app.scan_busy).then_some(Message::AdminScan)
                    ),
                ]
                .spacing(16)
                .align_y(Alignment::Center),
            )
            .padding(18)
            .style(theme::block(p)),
        );
    }

    list_col = list_col
        .push(shortcuts)
        .push(container(text(version).size(12).color(p.muted)).padding(Padding::ZERO.left(6)));

    column![container(page_title("Ajustes", p)).padding(Padding::ZERO.left(6)), list_col]
        .spacing(24)
        .into()
}

// ---- Acceso (Login con fondo ambiental violeta estilo Android/iOS)

pub fn login(app: &App) -> Element<'_, Message> {
    let p = app.pal;
    let Some(form) = &app.login else { return Space::new().into() };
    let field = |label: &'static str, input: Element<'static, Message>| -> Element<'static, Message> {
        column![text(label).size(12.5).font(SEMIBOLD).color(p.muted), input].spacing(6).into()
    };
    let server = text_input("https://musica.tudominio.es", &form.server)
        .id(LOGIN_FIRST)
        .on_input(Message::LoginServer)
        .on_submit(Message::LoginSubmit)
        .padding(12)
        .size(14)
        .style(theme::input(p));
    let user = text_input("usuario", &form.username)
        .on_input(Message::LoginUser)
        .on_submit(Message::LoginSubmit)
        .padding(12)
        .size(14)
        .style(theme::input(p));
    let pass = text_input("contraseña", &form.password)
        .id(LOGIN_PASSWORD)
        .secure(true)
        .on_input(Message::LoginPass)
        .on_submit(Message::LoginSubmit)
        .padding(12)
        .size(14)
        .style(theme::input(p));

    let logo_box = container(image(super::logo()).width(74).height(74).border_radius(18))
        .style(theme::art_shadow(p, 18.0, 24.0));
    let picker = &app.directory;
    let action = |a| (!form.busy).then_some(Message::Directory(a));
    let mode = |value, label: &'static str| button(container(text(label).size(13).font(SEMIBOLD)).center_x(Length::Fill))
        .padding(10).width(Length::Fill).style(theme::segment(p, picker.online == value))
        .on_press_maybe(action(Directory::Mode(value)));
    let submit = |label: &'static str, msg: Message| button(
        container(text(if form.busy { "Conectando…" } else { label }).size(14.5).font(BOLD)).center_x(Length::Fill)
    ).width(Length::Fill).padding(13).style(theme::primary(p)).on_press_maybe((!form.busy).then_some(msg));
    let mut col = column![
        container(logo_box).center_x(Length::Fill),
        container(text("DuoMusic").size(28).font(BOLD).color(p.text)).center_x(Length::Fill),
        row![mode(false, "Servidor directo"), mode(true, "Cuenta general")].spacing(6),
    ].spacing(14).width(368);

    if !picker.online {
        col = col.push(field("Servidor", server.into()))
            .push(field("Usuario", user.into()))
            .push(field("Contraseña", pass.into()));
        if form.server.trim().to_ascii_lowercase().starts_with("http://") {
            col = col.push(text("Conexión sin cifrar. Úsala solo en tu red local.").size(12).color(p.muted));
        }
        col = col.push(submit("Entrar", Message::LoginSubmit));
    } else if picker.account.is_some() {
        col = col.push(text("Mis servidores").size(18).font(SEMIBOLD).color(p.text))
            .push(text(picker.issuer.clone()).size(12.5).color(p.muted));
        if let Some(servers) = &picker.servers {
            let mut list = column![].spacing(8).width(Length::Fill);
            if servers.is_empty() {
                list = list.push(text("Acepta una invitación en tu cuenta para añadir un servidor.").size(14).color(p.muted));
            }
            for (index, item) in servers.iter().enumerate() {
                list = list.push(button(column![
                    text(item.name.clone()).size(15).font(BOLD),
                    text(item.route_label()).size(12.5),
                ].spacing(4)).width(Length::Fill).padding(12)
                    .style(theme::secondary(p)).on_press_maybe(if item.relay_required { None } else { action(Directory::Select(index)) }));
            }
            col = col.push(scrollable(list).height(Length::Fixed((servers.len().clamp(1, 4) * 70) as f32)));
        }
        col = col.push(row![
            pill("Actualizar", None, theme::secondary(p), p.text, action(Directory::Refresh)),
            pill("Invitaciones", None, theme::secondary(p), p.text, action(Directory::OpenBrowser)),
        ].spacing(8))
        .push(pill("Cerrar cuenta general", None, theme::secondary(p), p.err, action(Directory::Forget)));
    } else if let Some(code) = &picker.approval {
        col = col.push(text(format!("Comprueba este código en {}",picker.issuer)).color(p.muted).size(14))
            .push(container(text(code.user_code.clone()).size(27).font(BOLD).color(p.accent)).center_x(Length::Fill))
            .push(submit("Autorizar en el navegador", Message::Directory(Directory::OpenBrowser)))
            .push(pill("Cancelar",None,theme::secondary(p),p.text,action(Directory::Cancel)));
    } else {
        let issuer = text_input("https://cuentas.tudominio.es", &picker.issuer)
            .id(LOGIN_FIRST).on_submit(Message::Directory(Directory::Start))
            .on_input(|s| Message::Directory(Directory::Issuer(s)))
            .padding(12).size(14).style(theme::input(p));
        col = col.push(text("Autoriza DuoMusic en el navegador para ver todos tus servidores.").size(14).color(p.muted))
            .push(field("Servicio de cuentas", issuer.into()))
            .push(submit("Obtener código", Message::Directory(Directory::Start)));
    }
    if let Some(n) = &form.notice { col = col.push(text(n.clone()).size(13).color(p.muted)); }
    if let Some(e) = &form.error { col = col.push(text(e.clone()).size(13).font(MEDIUM).color(p.err)); }
    let card = container(col).padding(36).style(theme::card(p));
    let page = container(center(card)).width(Length::Fill).height(Length::Fill).style(theme::login_bg(p));
    stack![page, super::drag_strip(app)].into()
}
