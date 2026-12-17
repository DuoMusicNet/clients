//! Portadas: descarga sin credenciales, caché en disco, miniaturas, paleta de
//! cuatro cuadrantes y fondo difuminado para la vista inmersiva.

use iced::widget::image::Handle;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use tokio::sync::Semaphore;

/// Lado en píxeles según el uso; cuenta con pantallas de densidad 2×.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArtSize {
    Thumb,
    Card,
    Big,
}

impl ArtSize {
    fn pixels(self) -> u32 {
        match self {
            ArtSize::Thumb => 128,
            ArtSize::Card => 384,
            ArtSize::Big => 1100,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Art {
    pub handle: Handle,
    /// RGB del tono dominante, ya ajustado para usarlo de fondo.
    pub tone: [f32; 3],
    /// Cuatro cuadrantes (TL, TR, BL, BR) al estilo de iOS para degradados ricos.
    pub quadrants: [[f32; 3]; 4],
    /// Portada difuminada a baja resolución para el fondo atmosférico de «Reproduciendo ahora».
    pub backdrop: Option<Handle>,
}

#[derive(Debug, Clone, Default)]
pub enum ArtState {
    #[default]
    Loading,
    Ready(Art),
    Failed,
}

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    // Cliente aparte, sin Authorization: las portadas pueden estar en otros hosts.
    reqwest::Client::builder()
        .user_agent(concat!("DuoMusicDesktop/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .build()
        .expect("cliente de portadas")
});
static LIMIT: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(6)));
const MAX_BYTES: u64 = 25 * 1024 * 1024;
const DISK_LIMIT: u64 = 300 * 1024 * 1024;

fn cache_path(url: &str) -> PathBuf {
    let mut h = DefaultHasher::new();
    url.hash(&mut h);
    crate::store::paths().cache.join("art").join(format!("{:016x}", h.finish()))
}

fn artwork_request(
    raw: &str,
    api: Option<&crate::api::Api>,
) -> Result<(reqwest::RequestBuilder, String), String> {
    if let Some(api) = api.filter(|api| api.standalone) {
        let path = if raw.starts_with('/') {
            raw.to_owned()
        } else {
            url::Url::parse(raw).map_err(|_| "URL de portada no válida")?.path().to_owned()
        };
        let id = path.strip_prefix("/api/v1/catalog/artwork/").ok_or("Ruta de portada no admitida")?;
        if id.is_empty() || id.len() > 256 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b"%_-:".contains(&b)) {
            return Err("Identificador de portada no válido".into());
        }
        let url = format!("{}{}", api.origin, path);
        return Ok((api.artwork(&url), url));
    }
    let parsed = url::Url::parse(raw).map_err(|e| e.to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("esquema no admitido".into());
    }
    Ok((CLIENT.get(parsed), raw.to_owned()))
}

async fn fetch(raw: &str, api: Option<&crate::api::Api>, scope: &str) -> Result<Vec<u8>, String> {
    let (request, url) = artwork_request(raw, api)?;
    let path = cache_path(&format!("{scope}|{url}"));
    if let Ok(bytes) = tokio::fs::read(&path).await {
        return Ok(bytes);
    }
    let mut resp = request.send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    if resp.content_length().is_some_and(|l| l > MAX_BYTES) {
        return Err("imagen demasiado grande".into());
    }
    let private = resp.headers().get("cache-control")
        .and_then(|v| v.to_str().ok()).is_some_and(|s| s.contains("no-store"));
    let mut bytes = vec![];
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
        if (bytes.len() + chunk.len()) as u64 > MAX_BYTES {
            return Err("imagen demasiado grande".into());
        }
        bytes.extend(chunk);
    }
    if !private {
        if let Some(dir) = path.parent() {
            let _ = tokio::fs::create_dir_all(dir).await;
        }
        let _ = tokio::fs::write(&path, &bytes).await;
    }
    Ok(bytes)
}

pub async fn load(url: String, size: ArtSize, api: Option<crate::api::Api>, scope: String) -> Result<Art, String> {
    let _permit = LIMIT.clone().acquire_owned().await.map_err(|e| e.to_string())?;
    let bytes = fetch(&url, api.as_ref(), &scope).await?;
    tokio::task::spawn_blocking(move || decode(&bytes, size))
        .await
        .map_err(|e| e.to_string())?
}

fn decode(bytes: &[u8], size: ArtSize) -> Result<Art, String> {
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let side = size.pixels();
    let scaled = if img.width().max(img.height()) > side {
        img.resize(side, side, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    let rgba = scaled.into_rgba8();
    let tone = dominant_tone(&rgba);
    let quadrants = quadrant_tones(&rgba);
    let backdrop = if size == ArtSize::Big {
        Some(make_backdrop(&rgba))
    } else {
        None
    };
    let (w, h) = rgba.dimensions();
    Ok(Art { handle: Handle::from_rgba(w, h, rgba.into_raw()), tone, quadrants, backdrop })
}

/// Genera una versión suave y difuminada de la portada para el fondo inmersivo (como Android/iOS).
fn make_backdrop(img: &image::RgbaImage) -> Handle {
    let small = image::imageops::resize(img, 96, 96, image::imageops::FilterType::Triangle);
    let mut blurred = image::imageops::blur(&small, 11.0);
    // Refuerza ligeramente la saturación y oscurece suavemente para mantener el contraste del texto blanco.
    for px in blurred.pixels_mut() {
        let [r, g, b, _] = px.0;
        let (h, s, v) = rgb_to_hsv(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
        let s = if s > 0.08 { (s * 1.25 + 0.04).min(0.95) } else { s };
        let v = (v * 0.62).clamp(0.06, 0.56);
        let [nr, ng, nb] = hsv_to_rgb(h, s, v);
        px.0 = [(nr * 255.0) as u8, (ng * 255.0) as u8, (nb * 255.0) as u8, 255];
    }
    let (w, h) = blurred.dimensions();
    Handle::from_rgba(w, h, blurred.into_raw())
}

fn rgb_to_hsv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d <= f32::EPSILON {
        0.0
    } else if (max - r).abs() <= f32::EPSILON {
        60.0 * (((g - b) / d) % 6.0)
    } else if (max - g).abs() <= f32::EPSILON {
        60.0 * (((b - r) / d) + 2.0)
    } else {
        60.0 * (((r - g) / d) + 4.0)
    };
    let h = if h < 0.0 { h + 360.0 } else { h };
    let s = if max <= f32::EPSILON { 0.0 } else { d / max };
    (h, s, max)
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h = h.rem_euclid(360.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [(r + m).clamp(0.0, 1.0), (g + m).clamp(0.0, 1.0), (b + m).clamp(0.0, 1.0)]
}

/// Gradiente determinista de respaldo para portadas ausentes (igual que iOS y Android).
pub fn seed_gradient(seed: &str) -> ([f32; 3], [f32; 3]) {
    let mut h: u64 = 5381;
    for b in seed.bytes() {
        h = h.wrapping_mul(33).wrapping_add(b as u64);
    }
    let hue = (h % 360) as f32;
    (hsv_to_rgb(hue, 0.48, 0.72), hsv_to_rgb((hue + 42.0) % 360.0, 0.56, 0.44))
}

/// Paleta de 4 cuadrantes (TL, TR, BL, BR) ponderada por saturación (como iOS `Images.swift`).
fn quadrant_tones(img: &image::RgbaImage) -> [[f32; 3]; 4] {
    let small = image::imageops::resize(img, 16, 16, image::imageops::FilterType::Triangle);
    let mut acc = [[0.0f32; 4]; 4]; // r, g, b, w
    for (x, y, p) in small.enumerate_pixels() {
        let q = (if y >= 8 { 2 } else { 0 }) + (if x >= 8 { 1 } else { 0 });
        let [pr, pg, pb, pa] = p.0;
        let (fr, fg, fb) = (pr as f32 / 255.0, pg as f32 / 255.0, pb as f32 / 255.0);
        let sat = fr.max(fg).max(fb) - fr.min(fg).min(fb);
        let w = (0.05 + sat * 1.5) * (pa as f32 / 255.0);
        acc[q][0] += fr * w;
        acc[q][1] += fg * w;
        acc[q][2] += fb * w;
        acc[q][3] += w;
    }
    let mut out = [[0.24, 0.18, 0.38]; 4];
    for i in 0..4 {
        let w = acc[i][3];
        if w <= f32::EPSILON {
            continue;
        }
        let (h, s, v) = rgb_to_hsv(acc[i][0] / w, acc[i][1] / w, acc[i][2] / w);
        let s = if s > 0.12 { (s * 1.25 + 0.05).min(1.0) } else { s };
        let v = v.clamp(0.24, 0.64);
        out[i] = hsv_to_rgb(h, s, v);
    }
    out
}

/// Media ponderada por saturación: evita que negros y blancos lleven el color a gris.
fn dominant_tone(img: &image::RgbaImage) -> [f32; 3] {
    let (w, h) = img.dimensions();
    let step = (w.max(h) / 32).max(1) as usize;
    let (mut r, mut g, mut b, mut total) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for (i, p) in img.pixels().enumerate() {
        if i % step != 0 {
            continue;
        }
        let [pr, pg, pb, pa] = p.0;
        let (fr, fg, fb) = (pr as f32 / 255.0, pg as f32 / 255.0, pb as f32 / 255.0);
        let max = fr.max(fg).max(fb);
        let min = fr.min(fg).min(fb);
        let weight = ((max - min) * 1.3 + 0.04) * (pa as f32 / 255.0);
        r += fr * weight;
        g += fg * weight;
        b += fb * weight;
        total += weight;
    }
    if total <= f32::EPSILON {
        return [0.30, 0.22, 0.46];
    }
    let (hue, sat, val) = rgb_to_hsv(r / total, g / total, b / total);
    let sat = if sat > 0.10 { (sat * 1.2 + 0.04).clamp(0.25, 0.85) } else { sat };
    let val = val.clamp(0.26, 0.56);
    let mut c = hsv_to_rgb(hue, sat, val);
    // Limita la luminosidad: el texto claro encima debe seguir siendo legible.
    let lum = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let target = lum.clamp(0.16, 0.42);
    if lum > 0.0 {
        let k = target / lum;
        for v in &mut c {
            *v = (*v * k).clamp(0.0, 1.0);
        }
    }
    c
}

/// Recorta la caché de disco al arrancar, borrando primero lo menos reciente.
pub fn prune_disk_cache() {
    let dir = crate::store::paths().cache.join("art");
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<_> = entries
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((m.modified().ok()?, m.len(), e.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    if total <= DISK_LIMIT {
        return;
    }
    files.sort();
    for (_, len, path) in files {
        if total <= DISK_LIMIT {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            total -= len;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portada_del_servidor_solo_envia_el_bearer_al_origen_seleccionado() {
        let mut api = crate::api::Api::new("https://casa.test:8443", "prueba");
        api.standalone = true;
        let r = artwork_request("https://other.example/api/v1/catalog/artwork/local%3A1", Some(&api))
            .unwrap().0.build().unwrap();
        assert_eq!(r.url().as_str(), "https://casa.test:8443/api/v1/catalog/artwork/local%3A1");
        assert!(r.headers().contains_key("Authorization"));
        assert!(artwork_request("/api/v1/library", Some(&api)).is_err());
        let public = artwork_request("https://example.test/cover", None).unwrap().0.build().unwrap();
        assert!(!public.headers().contains_key("Authorization"));
    }

    #[test]
    fn tono_de_imagen_saturada_es_de_ese_color() {
        let img = image::RgbaImage::from_pixel(64, 64, image::Rgba([200, 30, 30, 255]));
        let t = dominant_tone(&img);
        assert!(t[0] > t[1] * 2.0 && t[0] > t[2] * 2.0, "{t:?}");
    }

    #[test]
    fn tono_oscuro_y_claro_quedan_en_rango_legible() {
        for px in [[0u8, 0, 0, 255], [255, 255, 255, 255], [0, 0, 0, 0]] {
            let img = image::RgbaImage::from_pixel(8, 8, image::Rgba(px));
            let t = dominant_tone(&img);
            let lum = 0.2126 * t[0] + 0.7152 * t[1] + 0.0722 * t[2];
            assert!(lum <= 0.43, "{px:?} → {t:?}");
        }
    }

    #[test]
    fn decode_reduce_genera_blur_y_rechaza_basura() {
        let img = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(600, 300, image::Rgba([9, 9, 200, 255])));
        let mut buf = std::io::Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
        let thumb = decode(buf.get_ref(), ArtSize::Thumb).unwrap();
        assert!(thumb.backdrop.is_none());
        let big = decode(buf.get_ref(), ArtSize::Big).unwrap();
        assert!(big.backdrop.is_some());
        assert!(decode(b"no es una imagen", ArtSize::Thumb).is_err());
    }

    #[test]
    fn gradiente_por_semilla_es_estable() {
        assert_eq!(seed_gradient("album:1"), seed_gradient("album:1"));
        assert_ne!(seed_gradient("album:1"), seed_gradient("album:2"));
    }
}
