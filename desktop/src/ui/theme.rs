//! Sistema visual de DuoMusic Escritorio: paleta tonal violeta (Android M3) +
//! acento lavanda luminoso y acabados de vidrio/sombra (iOS), en un diseño
//! de escritorio estilo Spotify.

use iced::border::{self, Radius};
use iced::widget::{button, container, scrollable, slider, text_input};
use iced::{Background, Border, Color, Font, Shadow, Theme, Vector, font, gradient};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pal {
    pub dark: bool,
    /// Marco más profundo tras los paneles redondeados.
    pub bg: Color,
    /// Panel principal (barra lateral, página, panel lateral derecho).
    pub panel: Color,
    /// Superficie elevada (tarjetas, bloques, barra del reproductor).
    pub surface: Color,
    /// Superficie de controles y tarjetas interactivas (buscador, accesos rápidos).
    pub surface_high: Color,
    /// Relleno tonal para la fila que está sonando (`secondaryContainer`).
    pub active_row: Color,
    /// Contenedor tonal de acento (`primaryContainer`) para la pestaña activa.
    pub primary_container: Color,
    pub text: Color,
    pub muted: Color,
    pub line: Color,
    pub fill: Color,
    pub fill2: Color,
    pub track: Color,
    pub accent: Color,
    pub accent_solid: Color,
    pub accent_press: Color,
    pub err: Color,
}

const fn hex(r: u8, g: u8, b: u8) -> Color {
    Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}
const fn alpha(r: u8, g: u8, b: u8, a: f32) -> Color {
    Color { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
}

impl Pal {
    pub const DARK: Pal = Pal {
        dark: true,
        bg: hex(0x09, 0x08, 0x0f),
        panel: hex(0x13, 0x10, 0x1c),
        surface: hex(0x1b, 0x17, 0x26),
        surface_high: hex(0x24, 0x1f, 0x32),
        active_row: hex(0x34, 0x2c, 0x4d),
        primary_container: hex(0x3b, 0x25, 0x77),
        text: hex(0xf4, 0xf3, 0xf8),
        muted: hex(0xa4, 0x9e, 0xb8),
        line: alpha(255, 255, 255, 0.065),
        fill: alpha(255, 255, 255, 0.055),
        fill2: alpha(255, 255, 255, 0.105),
        track: alpha(255, 255, 255, 0.22),
        accent: hex(0xb0, 0x89, 0xff),
        accent_solid: hex(0x7c, 0x3a, 0xed),
        accent_press: hex(0x6d, 0x28, 0xd9),
        err: hex(0xff, 0x7a, 0x7a),
    };
    pub const LIGHT: Pal = Pal {
        dark: false,
        bg: hex(0xea, 0xe4, 0xf4),
        panel: hex(0xff, 0xff, 0xff),
        surface: hex(0xf5, 0xf1, 0xfa),
        surface_high: hex(0xeb, 0xe4, 0xf5),
        active_row: hex(0xe7, 0xdd, 0xfb),
        primary_container: hex(0xeb, 0xe1, 0xff),
        text: hex(0x17, 0x16, 0x1c),
        muted: hex(0x62, 0x5b, 0x71),
        line: alpha(23, 22, 28, 0.085),
        fill: alpha(23, 22, 28, 0.045),
        fill2: alpha(23, 22, 28, 0.085),
        track: alpha(23, 22, 28, 0.17),
        accent: hex(0x88, 0x54, 0xf4),
        accent_solid: hex(0x7c, 0x3a, 0xed),
        accent_press: hex(0x64, 0x25, 0xd4),
        err: hex(0xd7, 0x00, 0x15),
    };
}

pub fn iced_theme(p: Pal) -> Theme {
    Theme::custom(
        if p.dark { "DuoMusic oscuro" } else { "DuoMusic claro" }.to_string(),
        iced::theme::Palette {
            background: p.bg,
            text: p.text,
            primary: p.accent_solid,
            success: p.accent,
            warning: p.accent,
            danger: p.err,
        },
    )
}

// ---- Tipografía

pub const FONT: Font = Font::with_name("Inter");
pub const MEDIUM: Font = Font { weight: font::Weight::Medium, ..FONT };
pub const SEMIBOLD: Font = Font { weight: font::Weight::Semibold, ..FONT };
pub const BOLD: Font = Font { weight: font::Weight::Bold, ..FONT };

// ---- Radios (expresivos estilo Android M3 + iOS)

pub const R_SHELL: f32 = 16.0;
pub const R_XL: f32 = 20.0;
pub const R_LG: f32 = 14.0;
pub const R_MD: f32 = 10.0;
pub const R_SM: f32 = 7.0;
pub const PILL: f32 = 999.0;

// ---- Contenedores y superficies

pub fn bg(c: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style { background: Some(c.into()), ..Default::default() }
}

pub fn panel(p: Pal) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(p.panel.into()),
        border: Border { color: p.line, width: 1.0, radius: 0.0.into() },
        ..Default::default()
    }
}

/// Panel redondeado del escritorio (barra lateral, área principal, cola/letras).
pub fn shell(p: Pal) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(p.panel.into()),
        border: Border { color: p.line, width: 1.0, radius: R_SHELL.into() },
        ..Default::default()
    }
}

/// Barra inferior del reproductor: superficie tonal elevada con sombra sutil.
pub fn player_dock(p: Pal) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(if p.dark { p.panel } else { p.panel }.into()),
        border: Border { color: p.line, width: 1.0, radius: R_SHELL.into() },
        shadow: Shadow {
            color: Color { a: if p.dark { 0.35 } else { 0.08 }, ..Color::BLACK },
            offset: Vector::new(0.0, 4.0),
            blur_radius: 18.0,
        },
        ..Default::default()
    }
}

/// Tarjeta tonal dentro de un panel (sin borde marcado, separada por tono).
pub fn block(p: Pal) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(p.surface.into()),
        border: Border { color: p.line, width: 1.0, radius: R_XL.into() },
        ..Default::default()
    }
}

/// Marco con sombra y borde hairline para portadas (estilo iOS/Android).
pub fn art_shadow(p: Pal, radius: f32, depth: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        border: Border {
            color: if p.dark { alpha(255, 255, 255, 0.09) } else { alpha(23, 22, 28, 0.08) },
            width: 0.8,
            radius: radius.into(),
        },
        shadow: Shadow {
            color: Color { a: if p.dark { 0.45 } else { 0.18 }, ..Color::BLACK },
            offset: Vector::new(0.0, depth * 0.42),
            blur_radius: depth,
        },
        ..Default::default()
    }
}

/// Degradado de respaldo determinista para carátulas vacías.
pub fn seed_gradient(c1: [f32; 3], c2: [f32; 3], radius: f32) -> impl Fn(&Theme) -> container::Style {
    let a = tone_color(c1, 1.0);
    let b = tone_color(c2, 1.0);
    move |_| container::Style {
        background: Some(Background::Gradient(
            gradient::Linear::new(iced::Radians(2.35)).add_stop(0.0, a).add_stop(1.0, b).into(),
        )),
        border: border::rounded(radius),
        ..Default::default()
    }
}

/// Portada degradada violeta para «Me gusta» (como iOS y Android).
pub fn liked_art(radius: f32) -> impl Fn(&Theme) -> container::Style {
    let a = hex(0x7c, 0x3a, 0xed);
    let b = hex(0xb0, 0x89, 0xff);
    move |_| container::Style {
        background: Some(Background::Gradient(
            gradient::Linear::new(iced::Radians(2.35)).add_stop(0.0, a).add_stop(1.0, b).into(),
        )),
        border: border::rounded(radius),
        ..Default::default()
    }
}

/// Portada degradada índigo-teal para «Descargas».
pub fn downloads_art(radius: f32) -> impl Fn(&Theme) -> container::Style {
    let a = hex(0x2e, 0x26, 0x5c);
    let b = hex(0x5b, 0x3e, 0xc8);
    move |_| container::Style {
        background: Some(Background::Gradient(
            gradient::Linear::new(iced::Radians(2.35)).add_stop(0.0, a).add_stop(1.0, b).into(),
        )),
        border: border::rounded(radius),
        ..Default::default()
    }
}

/// Indicador de atajo de teclado.
pub fn kbd(p: Pal) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(p.fill.into()),
        border: Border { color: p.line, width: 1.0, radius: 6.0.into() },
        ..Default::default()
    }
}

/// Buscador tipo píldora elevada (estilo Spotify Windows + Android).
pub fn search_pill(p: Pal) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(p.surface_high.into()),
        border: Border { color: p.line, width: 1.0, radius: PILL.into() },
        ..Default::default()
    }
}

/// Badge compacto «E» de contenido explícito (como iOS/Android).
pub fn explicit_badge(p: Pal) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Color { a: 0.22, ..p.muted }.into()),
        border: border::rounded(3.5),
        ..Default::default()
    }
}

pub fn explicit_badge_dark() -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(alpha(255, 255, 255, 0.20).into()),
        border: border::rounded(3.5),
        ..Default::default()
    }
}

/// Tarjeta flotante (menús contextuales, modales, selector de dispositivos).
pub fn card(p: Pal) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(if p.dark { p.surface_high } else { p.panel }.into()),
        border: Border { color: p.line, width: 1.0, radius: R_XL.into() },
        shadow: Shadow {
            color: Color { a: if p.dark { 0.62 } else { 0.18 }, ..Color::BLACK },
            offset: Vector::new(0.0, 14.0),
            blur_radius: 42.0,
        },
        ..Default::default()
    }
}

/// Franja elegante de DuoMusic Connect (tonal, borde sutil, nunca estridente).
pub fn remote_bar(p: Pal) -> impl Fn(&Theme) -> container::Style {
    let bg = if p.dark {
        alpha(0x28, 0x1c, 0x4b, 0.96)
    } else {
        p.primary_container
    };
    let border_col = Color { a: if p.dark { 0.42 } else { 0.35 }, ..p.accent };
    move |_| container::Style {
        background: Some(bg.into()),
        border: Border { color: border_col, width: 1.0, radius: R_MD.into() },
        ..Default::default()
    }
}

/// Contenedor redondeado con color de fondo y borde fino.
pub fn rounded_bordered(c: Color, border_c: Color, r: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(c.into()),
        border: Border { color: border_c, width: 1.0, radius: r.into() },
        ..Default::default()
    }
}

pub fn rounded(c: Color, r: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(c.into()),
        border: border::rounded(r),
        ..Default::default()
    }
}

/// Velo oscuro con opacidad animable (para cajón de «Reproduciendo ahora»).
pub fn scrim_alpha(a: f32) -> impl Fn(&Theme) -> container::Style {
    let a = a.clamp(0.0, 1.0);
    move |_| container::Style {
        background: Some(Color { a, ..Color::BLACK }.into()),
        ..Default::default()
    }
}

/// Aviso flotante (toast) con opacidad animable al entrar y salir.
pub fn toast_card(p: Pal, a: f32) -> impl Fn(&Theme) -> container::Style {
    let a = a.clamp(0.0, 1.0);
    let bg = if p.dark { p.surface_high } else { p.panel };
    move |_| container::Style {
        background: Some(Color { a: bg.a * a, ..bg }.into()),
        border: Border { color: Color { a: p.line.a * a, ..p.line }, width: 1.0, radius: R_XL.into() },
        shadow: Shadow {
            color: Color { a: (if p.dark { 0.62 } else { 0.18 }) * a, ..Color::BLACK },
            offset: Vector::new(0.0, 14.0),
            blur_radius: 42.0,
        },
        ..Default::default()
    }
}

/// Velo oscuro detrás de modales y menús.
pub fn scrim(p: Pal) -> impl Fn(&Theme) -> container::Style {
    let a = if p.dark { 0.62 } else { 0.30 };
    move |_| container::Style {
        background: Some(Color { a, ..Color::BLACK }.into()),
        ..Default::default()
    }
}

pub fn tone_color(tone: [f32; 3], a: f32) -> Color {
    Color { r: tone[0], g: tone[1], b: tone[2], a }
}

/// Desvanecido suave superior/inferior para el contenedor de letras (estilo Apple Music).
pub fn edge_fade(c: Color, from_top: bool) -> impl Fn(&Theme) -> container::Style {
    let solid = Color { a: 0.96, ..c };
    let mid = Color { a: 0.48, ..c };
    let clear = Color { a: 0.0, ..c };
    let angle = if from_top { std::f32::consts::PI } else { 0.0 };
    move |_| container::Style {
        background: Some(Background::Gradient(
            gradient::Linear::new(iced::Radians(angle))
                .add_stop(0.0, solid)
                .add_stop(0.45, mid)
                .add_stop(1.0, clear)
                .into(),
        )),
        ..Default::default()
    }
}

/// Lavado ambiental violeta superior (`duoBackdrop` de Android) para Inicio, Buscar y Biblioteca.
pub fn duo_backdrop(p: Pal) -> impl Fn(&Theme) -> container::Style {
    let base = if p.dark { hex(0x3a, 0x20, 0x7a) } else { hex(0xdd, 0xce, 0xff) };
    let top = Color { a: if p.dark { 0.46 } else { 0.68 }, ..base };
    let mid = Color { a: if p.dark { 0.14 } else { 0.22 }, ..base };
    let end = Color { a: 0.0, ..base };
    move |_| container::Style {
        background: Some(Background::Gradient(
            gradient::Linear::new(iced::Radians(std::f32::consts::PI))
                .add_stop(0.0, top)
                .add_stop(0.42, mid)
                .add_stop(1.0, end)
                .into(),
        )),
        border: Border { radius: border::Radius::default().top(R_SHELL), ..Default::default() },
        ..Default::default()
    }
}

/// Degradado de 3 paradas desde el tono de la portada hacia transparente (iOS/Android).
pub fn hero_gradient(tone: [f32; 3], p: Pal) -> impl Fn(&Theme) -> container::Style {
    let top = tone_color(tone, if p.dark { 0.72 } else { 0.44 });
    let mid = tone_color(tone, if p.dark { 0.24 } else { 0.14 });
    let bottom = tone_color(tone, 0.0);
    move |_| container::Style {
        background: Some(Background::Gradient(
            gradient::Linear::new(iced::Radians(std::f32::consts::PI))
                .add_stop(0.0, top)
                .add_stop(0.55, mid)
                .add_stop(1.0, bottom)
                .into(),
        )),
        border: Border { radius: border::Radius::default().top(R_SHELL), ..Default::default() },
        ..Default::default()
    }
}

/// Degradado suave horizontal para la tarjeta «Retomar» o «Mejor resultado».
pub fn tinted_block(tone: [f32; 3], p: Pal) -> impl Fn(&Theme) -> container::Style {
    let left = tone_color(tone, if p.dark { 0.32 } else { 0.18 });
    let right = p.surface;
    move |_| container::Style {
        background: Some(Background::Gradient(
            gradient::Linear::new(iced::Radians(std::f32::consts::FRAC_PI_2))
                .add_stop(0.0, left)
                .add_stop(0.75, right)
                .into(),
        )),
        border: Border { color: p.line, width: 1.0, radius: R_XL.into() },
        ..Default::default()
    }
}

/// Velo editorial de 5 paradas para el Hero panorámico de Artista (como Android/iOS).
pub fn artist_scrim(p: Pal) -> impl Fn(&Theme) -> container::Style {
    let panel = p.panel;
    move |_| container::Style {
        background: Some(Background::Gradient(
            gradient::Linear::new(iced::Radians(std::f32::consts::PI))
                .add_stop(0.0, alpha(0, 0, 0, 0.42))
                .add_stop(0.28, alpha(0, 0, 0, 0.06))
                .add_stop(0.56, alpha(0, 0, 0, 0.24))
                .add_stop(0.84, alpha(10, 8, 16, 0.72))
                .add_stop(1.0, panel)
                .into(),
        )),
        ..Default::default()
    }
}

/// Fondo atmosférico de respaldo para la vista inmersiva (cuando aún no cargó el blur).
pub fn immersive(quads: [[f32; 3]; 4]) -> impl Fn(&Theme) -> container::Style {
    let base = hex(0x0d, 0x0b, 0x14);
    let mix = |tone: [f32; 3], k: f32| Color {
        r: base.r + (tone[0] - base.r) * k,
        g: base.g + (tone[1] - base.g) * k,
        b: base.b + (tone[2] - base.b) * k,
        a: 1.0,
    };
    let a = mix(quads[0], 0.85);
    let b = mix(quads[1], 0.55);
    let c = mix(quads[2], 0.30);
    let d = mix(quads[3], 0.14);
    move |_| container::Style {
        background: Some(Background::Gradient(
            gradient::Linear::new(iced::Radians(2.45))
                .add_stop(0.0, a)
                .add_stop(0.35, b)
                .add_stop(0.72, c)
                .add_stop(1.0, d)
                .into(),
        )),
        ..Default::default()
    }
}

/// Velo degradado sobre la portada difuminada en «Reproduciendo ahora» (estilo Android + iOS).
pub fn immersive_veil(tone: [f32; 3]) -> impl Fn(&Theme) -> container::Style {
    let top = Color { r: tone[0] * 0.45, g: tone[1] * 0.45, b: tone[2] * 0.45, a: 0.36 };
    let mid = alpha(11, 9, 18, 0.42);
    let bot = alpha(11, 9, 18, 0.82);
    move |_| container::Style {
        background: Some(Background::Gradient(
            gradient::Linear::new(iced::Radians(std::f32::consts::PI))
                .add_stop(0.0, top)
                .add_stop(0.55, mid)
                .add_stop(1.0, bot)
                .into(),
        )),
        ..Default::default()
    }
}

/// Fondo ambiental para la pantalla de acceso (Login).
pub fn login_bg(p: Pal) -> impl Fn(&Theme) -> container::Style {
    let top = if p.dark { hex(0x28, 0x18, 0x52) } else { hex(0xdf, 0xd4, 0xf8) };
    let bot = p.bg;
    move |_| container::Style {
        background: Some(Background::Gradient(
            gradient::Linear::new(iced::Radians(2.6)).add_stop(0.0, top).add_stop(0.65, bot).into(),
        )),
        ..Default::default()
    }
}

// ---- Botones

fn base_button(radius: f32, text: Color, background: Option<Color>) -> button::Style {
    button::Style {
        background: background.map(Background::Color),
        text_color: text,
        border: border::rounded(radius),
        shadow: Shadow::default(),
        snap: false,
    }
}

fn dim(c: Color, k: f32) -> Color {
    Color { a: c.a * k, ..c }
}

pub fn primary(p: Pal) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let c = match s {
            button::Status::Hovered => Color { a: 0.92, ..p.accent_solid },
            button::Status::Pressed => p.accent_press,
            button::Status::Disabled => dim(p.accent_solid, 0.38),
            button::Status::Active => p.accent_solid,
        };
        let mut st = base_button(PILL, Color::WHITE, Some(c));
        if matches!(s, button::Status::Active | button::Status::Hovered) {
            st.shadow = Shadow {
                color: Color { a: if p.dark { 0.35 } else { 0.22 }, ..p.accent_solid },
                offset: Vector::new(0.0, 4.0),
                blur_radius: 14.0,
            };
        }
        st
    }
}

pub fn secondary(p: Pal) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let (c, t) = match s {
            button::Status::Hovered => (p.fill2, p.text),
            button::Status::Pressed => (p.track, p.text),
            button::Status::Disabled => (p.fill, dim(p.muted, 0.55)),
            button::Status::Active => (p.surface_high, p.text),
        };
        base_button(PILL, t, Some(c))
    }
}

pub fn danger(p: Pal) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let c = match s {
            button::Status::Hovered | button::Status::Pressed => Color { a: 0.85, ..p.err },
            button::Status::Disabled => dim(p.err, 0.4),
            button::Status::Active => p.err,
        };
        base_button(PILL, if p.dark { Color::BLACK } else { Color::WHITE }, Some(c))
    }
}

/// Botones integrados de ventana para Windows y Linux (Minimizar / Maximizar-Restaurar).
pub fn win_control(p: Pal, on_dark: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let fg = if on_dark { Color::WHITE } else { p.text };
        let muted = if on_dark { alpha(255, 255, 255, 0.78) } else { p.muted };
        let hover_bg = if on_dark { alpha(255, 255, 255, 0.14) } else { p.fill2 };
        let press_bg = if on_dark { alpha(255, 255, 255, 0.22) } else { p.track };
        let (c, t) = match s {
            button::Status::Hovered => (Some(hover_bg), fg),
            button::Status::Pressed => (Some(press_bg), fg),
            button::Status::Disabled => (None, dim(muted, 0.4)),
            button::Status::Active => (None, muted),
        };
        base_button(R_SM, t, c)
    }
}

/// Botón de cerrar ventana (Windows / Linux) con acento rojo nativo al pasar el ratón.
pub fn win_close(p: Pal, on_dark: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    let red = hex(0xe8, 0x11, 0x23);
    let red_press = hex(0xc4, 0x0e, 0x1e);
    move |_, s| {
        let muted = if on_dark { alpha(255, 255, 255, 0.78) } else { p.muted };
        let (c, t) = match s {
            button::Status::Hovered => (Some(red), Color::WHITE),
            button::Status::Pressed => (Some(red_press), Color::WHITE),
            button::Status::Disabled => (None, dim(muted, 0.4)),
            button::Status::Active => (None, muted),
        };
        base_button(R_SM, t, c)
    }
}

/// Botón de icono sin fondo hasta hover.
pub fn ghost(p: Pal, active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let fg = if active { p.accent } else { p.text };
        let (c, t) = match s {
            button::Status::Hovered => (Some(p.fill2), fg),
            button::Status::Pressed => (Some(p.track), fg),
            button::Status::Disabled => (None, dim(p.muted, 0.45)),
            button::Status::Active => (None, if active { p.accent } else { p.muted }),
        };
        base_button(PILL, t, c)
    }
}

/// Botón circular de navegación en barra superior (`<`, `>`).
pub fn nav_circle(p: Pal) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let (c, t) = match s {
            button::Status::Hovered => (Some(p.surface_high), p.text),
            button::Status::Pressed => (Some(p.fill2), p.text),
            button::Status::Disabled => (Some(p.fill), dim(p.muted, 0.35)),
            button::Status::Active => (Some(p.surface), p.muted),
        };
        base_button(PILL, t, c)
    }
}

/// Botón de la columna de iconos (modo colapsado).
pub fn rail(p: Pal, selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let c = if selected {
            Some(p.primary_container)
        } else {
            match s {
                button::Status::Hovered => Some(p.fill),
                button::Status::Pressed => Some(p.fill2),
                _ => None,
            }
        };
        base_button(R_MD, if selected { p.accent } else { p.muted }, c)
    }
}

/// Fila de navegación de la barra lateral expandida (estilo Spotify Windows).
pub fn sidebar_nav(p: Pal, selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let c = if selected {
            Some(p.primary_container)
        } else {
            match s {
                button::Status::Hovered => Some(p.fill),
                button::Status::Pressed => Some(p.fill2),
                _ => None,
            }
        };
        base_button(R_MD, if selected { p.text } else { p.muted }, c)
    }
}

/// Miniatura de playlist en la columna colapsada.
pub fn rail_cover(p: Pal, selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let mut style = base_button(R_MD, p.text, None);
        let hot = selected || matches!(s, button::Status::Hovered | button::Status::Pressed);
        style.border = Border {
            color: if selected { p.accent } else if hot { p.track } else { Color::TRANSPARENT },
            width: 2.0,
            radius: R_MD.into(),
        };
        style
    }
}

/// Fila de biblioteca en la barra lateral (estilo Spotify Windows).
pub fn lib_row(p: Pal, selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let c = if selected {
            Some(p.active_row)
        } else {
            match s {
                button::Status::Hovered => Some(p.fill),
                button::Status::Pressed => Some(p.fill2),
                _ => None,
            }
        };
        base_button(R_MD, p.text, c)
    }
}

/// Tarjeta horizontal de acceso rápido en Inicio (estilo Spotify Windows).
pub fn quick_tile(p: Pal) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let c = match s {
            button::Status::Hovered => p.surface_high,
            button::Status::Pressed => p.active_row,
            _ => p.surface,
        };
        let mut st = base_button(R_MD, p.text, Some(c));
        st.border = Border { color: p.line, width: 1.0, radius: R_MD.into() };
        st
    }
}

/// Botón claro sobre fondo oscuro (y al revés en tema claro).
pub fn light(p: Pal) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let c = match s {
            button::Status::Hovered => Color { a: 0.90, ..p.text },
            button::Status::Pressed => Color { a: 0.78, ..p.text },
            button::Status::Disabled => Color { a: 0.40, ..p.text },
            button::Status::Active => p.text,
        };
        base_button(PILL, if p.dark { p.bg } else { p.panel }, Some(c))
    }
}

/// Botón de contorno suave.
pub fn outline(p: Pal) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let mut style = base_button(PILL, p.text, match s {
            button::Status::Hovered => Some(p.fill),
            button::Status::Pressed => Some(p.fill2),
            _ => None,
        });
        style.border = Border { color: p.track, width: 1.0, radius: PILL.into() };
        style
    }
}

/// Botón translúcido tipo Liquid Glass (iOS 26) para Vista Inmersiva y Hero de Artista.
pub fn glass(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let bg = match s {
            button::Status::Hovered => alpha(255, 255, 255, 0.24),
            button::Status::Pressed => alpha(255, 255, 255, 0.30),
            button::Status::Disabled => alpha(255, 255, 255, 0.06),
            button::Status::Active => {
                if active { alpha(176, 137, 255, 0.28) } else { alpha(255, 255, 255, 0.14) }
            }
        };
        let mut st = base_button(PILL, Color::WHITE, Some(bg));
        st.border = Border {
            color: if active { alpha(176, 137, 255, 0.55) } else { alpha(255, 255, 255, 0.20) },
            width: 1.0,
            radius: PILL.into(),
        };
        st
    }
}

pub fn menu_item(p: Pal, destructive: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let fg = if destructive { p.err } else { p.text };
        let c = match s {
            button::Status::Hovered => Some(p.fill2),
            button::Status::Pressed => Some(p.track),
            _ => None,
        };
        base_button(R_MD, fg, c)
    }
}

/// Texto clicable como enlace.
pub fn link(p: Pal, color: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let t = match s {
            button::Status::Hovered | button::Status::Pressed => p.text,
            _ => color,
        };
        base_button(0.0, t, None)
    }
}

/// Tarjeta entera clicable (estanterías y cuadrículas).
pub fn tile(p: Pal) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let c = match s {
            button::Status::Hovered => Some(p.surface_high),
            button::Status::Pressed => Some(p.active_row),
            _ => Some(Color { a: if p.dark { 0.45 } else { 0.0 }, ..p.surface }),
        };
        base_button(R_XL, p.text, c)
    }
}

pub fn segment(p: Pal, selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let (c, t) = if selected {
            (Some(p.accent_solid), Color::WHITE)
        } else {
            match s {
                button::Status::Hovered | button::Status::Pressed => (Some(p.fill2), p.text),
                _ => (Some(p.surface_high), p.muted),
            }
        };
        base_button(PILL, t, c)
    }
}

/// Chip pequeño de filtro (barra lateral, álbumes, artistas).
pub fn chip(p: Pal, selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let (c, t) = if selected {
            (Some(p.text), if p.dark { p.bg } else { p.panel })
        } else {
            match s {
                button::Status::Hovered | button::Status::Pressed => (Some(p.fill2), p.text),
                _ => (Some(p.surface_high), p.muted),
            }
        };
        base_button(PILL, t, c)
    }
}

/// Controles sobre el reproductor inmersivo: siempre claros.
pub fn on_dark(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let white = Color::WHITE;
        let (c, t) = match s {
            button::Status::Hovered => (Some(dim(white, 0.16)), white),
            button::Status::Pressed => (Some(dim(white, 0.24)), white),
            button::Status::Disabled => (None, dim(white, 0.32)),
            button::Status::Active => (None, if active { white } else { dim(white, 0.72) }),
        };
        base_button(PILL, t, c)
    }
}

pub fn play_solid(fg: Color, back: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, s| {
        let c = match s {
            button::Status::Hovered => Color { a: 0.92, ..back },
            button::Status::Pressed => Color { a: 0.82, ..back },
            button::Status::Disabled => Color { a: 0.35, ..back },
            button::Status::Active => back,
        };
        let mut st = base_button(PILL, fg, Some(c));
        st.shadow = Shadow {
            color: alpha(0, 0, 0, 0.36),
            offset: Vector::new(0.0, 4.0),
            blur_radius: 14.0,
        };
        st
    }
}

/// Botón Play/Pause expresivo estilo Android M3 con radio animado (`t`: 0 = círculo, 1 = squircle).
pub fn play_expressive_t(fg: Color, back: Color, t: f32) -> impl Fn(&Theme, button::Status) -> button::Style {
    let t = t.clamp(0.0, 1.0);
    let radius = 32.0 - 14.0 * t;
    move |_, s| {
        let c = match s {
            button::Status::Hovered => Color { a: 0.92, ..back },
            button::Status::Pressed => Color { a: 0.80, ..back },
            button::Status::Disabled => Color { a: 0.35, ..back },
            button::Status::Active => back,
        };
        let mut st = base_button(radius, fg, Some(c));
        st.shadow = Shadow {
            color: alpha(0, 0, 0, 0.42),
            offset: Vector::new(0.0, 6.0),
            blur_radius: 18.0,
        };
        st
    }
}

/// Botón Play/Pause expresivo estilo Android M3 (squircle cuando suena, círculo en pausa).
pub fn play_expressive(fg: Color, back: Color, playing: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    let radius = if playing { 20.0 } else { PILL };
    move |_, s| {
        let c = match s {
            button::Status::Hovered => Color { a: 0.92, ..back },
            button::Status::Pressed => Color { a: 0.80, ..back },
            button::Status::Disabled => Color { a: 0.35, ..back },
            button::Status::Active => back,
        };
        let mut st = base_button(radius, fg, Some(c));
        st.shadow = Shadow {
            color: alpha(0, 0, 0, 0.42),
            offset: Vector::new(0.0, 6.0),
            blur_radius: 18.0,
        };
        st
    }
}

// ---- Entrada de texto

pub fn input(p: Pal) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_, s| {
        let focused = matches!(s, text_input::Status::Focused { .. });
        text_input::Style {
            background: p.surface_high.into(),
            border: Border {
                color: if focused { p.accent } else { p.line },
                width: if focused { 1.5 } else { 1.0 },
                radius: R_MD.into(),
            },
            icon: p.muted,
            placeholder: p.muted,
            value: p.text,
            selection: Color { a: 0.35, ..p.accent },
        }
    }
}

// ---- Deslizadores

/// Barra fina estilo Spotify: se tiñe de acento y muestra el asa al pasar el ratón.
pub fn bar(fill: Color, hover_fill: Color, rest: Color, knob: Color) -> impl Fn(&Theme, slider::Status) -> slider::Style {
    move |_, s| {
        let active = matches!(s, slider::Status::Hovered | slider::Status::Dragged);
        slider::Style {
            rail: slider::Rail {
                backgrounds: ((if active { hover_fill } else { fill }).into(), rest.into()),
                width: if active { 5.0 } else { 4.0 },
                border: border::rounded(PILL),
            },
            handle: slider::Handle {
                shape: slider::HandleShape::Circle { radius: if active { 6.5 } else { 0.0 } },
                background: knob.into(),
                border_width: 0.0,
                border_color: Color::TRANSPARENT,
            },
        }
    }
}

// ---- Scroll

pub fn scroll(p: Pal) -> impl Fn(&Theme, scrollable::Status) -> scrollable::Style {
    move |_, s| {
        let hot = match s {
            scrollable::Status::Hovered { is_vertical_scrollbar_hovered, .. } => is_vertical_scrollbar_hovered,
            scrollable::Status::Dragged { .. } => true,
            scrollable::Status::Active { .. } => false,
        };
        let rail = scrollable::Rail {
            background: None,
            border: Border::default(),
            scroller: scrollable::Scroller {
                background: (if hot { p.track } else { p.fill2 }).into(),
                border: Border { radius: Radius::from(PILL), ..Default::default() },
            },
        };
        scrollable::Style {
            container: container::Style::default(),
            vertical_rail: rail,
            horizontal_rail: rail,
            gap: None,
            auto_scroll: scrollable::AutoScroll {
                background: p.panel.into(),
                border: border::rounded(PILL),
                shadow: Shadow::default(),
                icon: p.text,
            },
        }
    }
}
