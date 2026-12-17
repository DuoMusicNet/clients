//! Iconos de DuoMusic: los mismos trazos que la web (`src/components/Icon.tsx`).

use iced::widget::svg::{self, Handle, Svg};
use iced::{Color, Element, Length};
use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    Devices,
    Clock,
    Sun,
    Moon,
    Logout,
    Sidebar,
    Settings,
    More,
    PlaylistAdd,
    Edit,
    Trash,
    ArrowUp,
    ArrowDown,
    Check,
    Play,
    Pause,
    Prev,
    Next,
    Shuffle,
    Repeat,
    RepeatOne,
    Queue,
    Volume,
    Mute,
    Plus,
    Close,
    PlayNext,
    Equalizer,
    Lyrics,
    Home,
    Search,
    Artists,
    Playlists,
    Album,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    Quote,
    Library,
    Note,
    Heart,
    HeartFull,
    Computer,
    Expand,
    Flame,
    WinMinimize,
    WinMaximize,
    WinRestore,
    WinClose,
}

const fn paths(icon: Icon) -> &'static str {
    match icon {
        Icon::Clock => r##"<circle cx="12" cy="12" r="9" /><path d="M12 7v5l3 2" />"##,
        Icon::Sun => r##"<circle cx="12" cy="12" r="4" /><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4" />"##,
        Icon::Moon => r##"<path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z" />"##,
        Icon::Logout => r##"<path d="M15 4h3a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2h-3" /><path d="M10 17l-5-5 5-5" /><path d="M5 12h11" />"##,
        Icon::Sidebar => r##"<rect x="3" y="4" width="18" height="16" rx="2" /><path d="M9 4v16" />"##,
        Icon::Devices => r##"<rect x="2" y="3" width="14" height="11" rx="2" /><path d="M9 14v5M5 19h8" /><rect x="16" y="9" width="6" height="12" rx="1.5" />"##,
        Icon::Settings => r##"<path d="m9 3-.5 2-2 .9-1.8-.6-2 3.4 1.4 1.5v2.6l-1.4 1.5 2 3.4 1.8-.6 2 .9L9 21h6l.5-2 2-.9 1.8.6 2-3.4-1.4-1.5v-2.6l1.4-1.5-2-3.4-1.8.6-2-.9L15 3z" /><circle cx="12" cy="12" r="3" />"##,
        Icon::More => r##"<circle cx="5" cy="12" r="1.6" fill="#fff" stroke="none" /><circle cx="12" cy="12" r="1.6" fill="#fff" stroke="none" /><circle cx="19" cy="12" r="1.6" fill="#fff" stroke="none" />"##,
        Icon::PlaylistAdd => r##"<path d="M3 6h13" /><path d="M3 12h9" /><path d="M3 18h7" /><path d="M18 12v8" /><path d="M14 16h8" />"##,
        Icon::Edit => r##"<path d="M4 20h4L19 9l-4-4L4 16z" /><path d="m13.5 6.5 4 4" />"##,
        Icon::Trash => r##"<path d="M4 7h16" /><path d="M10 11v6" /><path d="M14 11v6" /><path d="M6 7l1 13h10l1-13" /><path d="M9 7V4h6v3" />"##,
        Icon::ArrowUp => r##"<path d="M12 19V5" /><path d="m6 11 6-6 6 6" />"##,
        Icon::ArrowDown => r##"<path d="M12 5v14" /><path d="m6 13 6 6 6-6" />"##,
        Icon::Check => r##"<path d="m5 12 5 5 9-10" />"##,
        Icon::Play => r##"<path d="M8 5.5v13a1 1 0 0 0 1.5.86l10.5-6.5a1 1 0 0 0 0-1.72L9.5 4.64A1 1 0 0 0 8 5.5z" fill="#fff" stroke="none" />"##,
        Icon::Pause => r##"<rect x="6" y="5" width="4" height="14" rx="1" fill="#fff" stroke="none" /><rect x="14" y="5" width="4" height="14" rx="1" fill="#fff" stroke="none" />"##,
        Icon::Prev => r##"<path d="M18 6v12l-9-6z" fill="#fff" /><path d="M6 6v12" />"##,
        Icon::Next => r##"<path d="M6 6v12l9-6z" fill="#fff" /><path d="M18 6v12" />"##,
        Icon::Shuffle => r##"<path d="M16 3h5v5" /><path d="M4 20 21 3" /><path d="M21 16v5h-5" /><path d="m15 15 6 6" /><path d="m4 4 5 5" />"##,
        Icon::Repeat => r##"<path d="m17 2 4 4-4 4" /><path d="M3 11v-1a4 4 0 0 1 4-4h14" /><path d="m7 22-4-4 4-4" /><path d="M21 13v1a4 4 0 0 1-4 4H3" />"##,
        Icon::RepeatOne => r##"<path d="m17 2 4 4-4 4" /><path d="M3 11v-1a4 4 0 0 1 4-4h14" /><path d="m7 22-4-4 4-4" /><path d="M21 13v1a4 4 0 0 1-4 4H3" /><path d="M11 10h1v4" />"##,
        Icon::Queue => r##"<path d="M3 6h13" /><path d="M3 12h13" /><path d="M3 18h8" /><path d="M19 15v6l-4-3z" fill="#fff" />"##,
        Icon::Volume => r##"<path d="M11 5 6 9H3v6h3l5 4z" fill="#fff" /><path d="M15.5 8.5a5 5 0 0 1 0 7" /><path d="M18.5 5.5a9 9 0 0 1 0 13" />"##,
        Icon::Mute => r##"<path d="M11 5 6 9H3v6h3l5 4z" fill="#fff" /><path d="m16 9 6 6" /><path d="m22 9-6 6" />"##,
        Icon::Plus => r##"<path d="M12 5v14" /><path d="M5 12h14" />"##,
        Icon::Close => r##"<path d="M6 6l12 12" /><path d="M18 6 6 18" />"##,
        Icon::PlayNext => r##"<path d="M4 6h10" /><path d="M4 12h6" /><path d="M4 18h6" /><path d="M14 11v8l6-4z" fill="#fff" />"##,
        Icon::Equalizer => r##"<path d="M6 20V10" /><path d="M12 20V4" /><path d="M18 20v-7" />"##,
        Icon::Lyrics => r##"<path d="M4 6h16" /><path d="M4 11h10" /><path d="M4 16h13" /><path d="M4 21h7" />"##,
        Icon::Home => r##"<path d="M4 11.5 12 4l8 7.5" /><path d="M6 10v9h4v-5h4v5h4v-9" />"##,
        Icon::Search => r##"<circle cx="11" cy="11" r="6.5" /><path d="m20 20-4.2-4.2" />"##,
        Icon::Artists => r##"<circle cx="9" cy="8" r="3.5" /><path d="M2.5 20a6.5 6.5 0 0 1 13 0" /><path d="M16 4.6a3.5 3.5 0 0 1 0 6.8" /><path d="M18.5 14.2A6.5 6.5 0 0 1 21.5 20" />"##,
        Icon::Playlists => r##"<path d="M3 6h12" /><path d="M3 11h12" /><path d="M3 16h7" /><path d="M19 8v9" /><circle cx="17" cy="17" r="2" fill="#fff" />"##,
        Icon::Album => r##"<rect x="3" y="3" width="18" height="18" rx="3" /><circle cx="12" cy="12" r="4" /><circle cx="12" cy="12" r="0.8" fill="#fff" />"##,
        Icon::ChevronDown => r##"<path d="m6 9 6 6 6-6" />"##,
        Icon::ChevronLeft => r##"<path d="m15 6-6 6 6 6" />"##,
        Icon::ChevronRight => r##"<path d="m9 6 6 6-6 6" />"##,
        Icon::Quote => r##"<path d="M21 15a2 2 0 0 1-2 2H8l-5 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z" /><path d="M8.5 11.5V10a1.7 1.7 0 0 1 1.7-1.7M13.5 11.5V10a1.7 1.7 0 0 1 1.7-1.7" />"##,
        Icon::Library => r##"<path d="M4 4v16" /><path d="M9 4v16" /><path d="m14.5 5.5 5 14" />"##,
        Icon::Note => r##"<path d="M9 18V5l11-2v13" /><circle cx="6" cy="18" r="3" fill="#fff" /><circle cx="17" cy="16" r="3" fill="#fff" />"##,
        Icon::Heart => r##"<path d="M12 20.2 4.6 13A4.9 4.9 0 0 1 11.6 6l.4.4.4-.4a4.9 4.9 0 0 1 7 7z" />"##,
        Icon::HeartFull => r##"<path d="M12 20.2 4.6 13A4.9 4.9 0 0 1 11.6 6l.4.4.4-.4a4.9 4.9 0 0 1 7 7z" fill="#fff" stroke="none" />"##,
        Icon::Computer => r##"<rect x="3" y="4" width="18" height="12" rx="2" /><path d="M8 20h8M12 16v4" />"##,
        Icon::Expand => r##"<path d="M15 3h6v6" /><path d="M9 21H3v-6" /><path d="m21 3-7 7" /><path d="m3 21 7-7" />"##,
        Icon::Flame => r##"<path d="M12 3q1 4 4 6.5t3 5.5a1 1 0 0 1-14 0 5 5 0 0 1 1-3 1 1 0 0 0 5 0c0-2-1.5-3-1.5-5q0-2 2.5-4" />"##,
        Icon::WinMinimize => r##"<path d="M5 12h14" />"##,
        Icon::WinMaximize => r##"<rect x="5" y="5" width="14" height="14" rx="1.8" />"##,
        Icon::WinRestore => r##"<rect x="4.5" y="8" width="11.5" height="11.5" rx="1.6" /><path d="M8.5 8V6.2A1.7 1.7 0 0 1 10.2 4.5h7.6a1.7 1.7 0 0 1 1.7 1.7v7.6a1.7 1.7 0 0 1-1.7 1.7H16" />"##,
        Icon::WinClose => r##"<path d="M6.5 6.5l11 11M17.5 6.5l-11 11" />"##,
    }
}

const ALL: &[Icon] = &[
    Icon::Devices,
    Icon::Clock,
    Icon::Sun,
    Icon::Moon,
    Icon::Logout,
    Icon::Sidebar,
    Icon::Settings,
    Icon::More,
    Icon::PlaylistAdd,
    Icon::Edit,
    Icon::Trash,
    Icon::ArrowUp,
    Icon::ArrowDown,
    Icon::Check,
    Icon::Play,
    Icon::Pause,
    Icon::Prev,
    Icon::Next,
    Icon::Shuffle,
    Icon::Repeat,
    Icon::RepeatOne,
    Icon::Queue,
    Icon::Volume,
    Icon::Mute,
    Icon::Plus,
    Icon::Close,
    Icon::PlayNext,
    Icon::Equalizer,
    Icon::Lyrics,
    Icon::Home,
    Icon::Search,
    Icon::Artists,
    Icon::Playlists,
    Icon::Album,
    Icon::ChevronDown,
    Icon::ChevronLeft,
    Icon::ChevronRight,
    Icon::Quote,
    Icon::Library,
    Icon::Note,
    Icon::Heart,
    Icon::HeartFull,
    Icon::Computer,
    Icon::Expand,
    Icon::Flame,
    Icon::WinMinimize,
    Icon::WinMaximize,
    Icon::WinRestore,
    Icon::WinClose,
];

// Se crean una sola vez: iced cachea el rasterizado por identidad del `Handle`.
static HANDLES: LazyLock<HashMap<Icon, Handle>> = LazyLock::new(|| {
    ALL.iter()
        .map(|i| {
            let doc = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{}</svg>"##,
                paths(*i)
            );
            (*i, Handle::from_memory(doc.into_bytes()))
        })
        .collect()
});

pub fn icon<'a, M: 'a>(i: Icon, size: f32, color: Color) -> Element<'a, M> {
    Svg::new(HANDLES[&i].clone())
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_, _| svg::Style { color: Some(color) })
        .into()
}
