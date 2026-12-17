//! Persistencia local: ajustes en JSON, token en el almacén de credenciales del
//! sistema y espejos (biblioteca y cola) separados por `user.id`.

use crate::api::{Api, ApiError, ApiResult};
use crate::model::{Access, Capabilities, Library, ListenEvent, Track, User};
use crate::queue::Queue;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeChoice {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub origin: Option<String>,
    pub directory_origin: Option<String>,
    pub server_id: String,
    pub server_name: String,
    pub online: bool,
    pub access: Access,
    pub capabilities: Capabilities,
    pub source: String,
    pub profile_key: String,
    pub queue_scope: Option<String>,
    pub user: Option<User>,
    pub quality: String,
    pub theme: ThemeChoice,
    pub volume: f32,
    pub lyrics_panel: bool,
    pub queue_panel: bool,
    /// Seguir con canciones parecidas cuando se acaba la cola.
    pub autoplay: bool,
    /// Barra lateral izquierda colapsada a solo iconos.
    pub sidebar_collapsed: bool,
    /// Búsquedas recientes en este equipo.
    pub recent_searches: Vec<String>,
    /// Pedir audio espacial (Dolby Atmos) cuando esté disponible en el servidor.
    pub spatial: bool,
    /// Compensación de latencia local en una Jam con varias salidas.
    pub jam_latency_ms: i32,
    /// Ajuste manual de sincronía de letras por canción (en segundos, ±15 s).
    pub lyric_offsets: std::collections::HashMap<String, f64>,
    /// Identificador estable de esta instalación para Connect bidireccional e historial.
    pub device_key: String,
    /// Permite que otros dispositivos naveguen por la interfaz de este equipo (`remoteInput`).
    pub remote_input_allowed: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            origin: None,
            directory_origin: None,
            server_id: String::new(),
            server_name: String::new(),
            online: false,
            access: Access::default(),
            capabilities: Capabilities::default(),
            source: String::new(),
            profile_key: String::new(),
            queue_scope: None,
            user: None,
            quality: "original".into(),
            theme: ThemeChoice::System,
            volume: 0.8,
            lyrics_panel: false,
            queue_panel: false,
            autoplay: true,
            sidebar_collapsed: false,
            recent_searches: Vec::new(),
            spatial: false,
            jam_latency_ms: 0,
            lyric_offsets: std::collections::HashMap::new(),
            device_key: String::new(),
            remote_input_allowed: false,
        }
    }
}

impl Settings {
    /// Only playback state may follow a verified account to another route.
    /// Token storage, artwork, offline files and catalog remain origin-bound.
    pub fn playback_key(&self) -> String {
        if self.online && let Some(scope) = &self.queue_scope
            && scope.len() == 64 && scope.bytes().all(|b| b.is_ascii_hexdigit()) {
            if let Some(user) = &self.user { return self.storage_key(&format!("queue:{scope}"), &user.id); }
        }
        self.profile_key.clone()
    }
    /// Separa las mismas ids de catálogo en dos instalaciones o cuentas.
    pub fn storage_key(&self, origin: &str, user_id: &str) -> String {
        if self.server_id.is_empty() && !self.online && matches!(origin, "https://duomusic.net" | "https://web.duomusic.net") {
            return user_id.to_owned();
        }
        use sha2::{Digest, Sha256};
        let mut sources = self.access.sources.clone();
        if let Some(ids) = &mut sources { ids.sort(); }
        let issuer = if self.online { self.directory_origin.as_deref() } else { None };
        let mut data = serde_json::to_vec(&(origin, &self.server_id, user_id, self.online, issuer, sources)).unwrap();
        if self.access.clean_only == Some(true) { data.extend_from_slice(b"|clean"); }
        format!("{:x}", Sha256::digest(data))
    }

    pub fn personalization(&self) -> bool {
        self.capabilities.personalization.unwrap_or(!self.capabilities.server_side_audio)
    }

    pub fn history(&self) -> bool {
        self.capabilities.history.unwrap_or(!self.capabilities.server_side_audio)
    }

    pub fn select_profile(&mut self, origin: &str, user_id: &str) {
        let key = self.storage_key(origin, user_id);
        if key == self.profile_key { return }
        if !self.profile_key.is_empty() || self.online {
            self.recent_searches.clear();
            self.lyric_offsets.clear();
            self.remote_input_allowed = false;
            self.source.clear();
        }
        self.profile_key = key;
    }
}

/// Genera un UUID v4 estándar sin añadir dependencias externas.
pub fn new_uuid() -> String {
    let mut b = [0u8; 16];
    for byte in &mut b {
        *byte = rand::random();
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

pub fn device_display_name() -> String {
    let host = std::env::var("HOSTNAME")
        .ok()
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .map(|s| s.trim().trim_end_matches(".local").to_string())
        .filter(|s| !s.is_empty());
    match host {
        Some(h) => format!("DuoMusic ({h})"),
        None => "DuoMusic Escritorio".into(),
    }
}

/// Cola guardada entre sesiones: posición incluida, sin reanudar el audio por sorpresa.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SavedQueue {
    pub queue: Queue,
    pub position: f64,
}

pub struct Paths {
    pub config: PathBuf,
    pub data: PathBuf,
    pub cache: PathBuf,
}

/// `DUOMUSIC_DATA_DIR` aísla todo en una carpeta (pruebas y varias instalaciones).
pub fn paths() -> Paths {
    if let Some(dir) = std::env::var_os("DUOMUSIC_DATA_DIR") {
        let base = PathBuf::from(dir);
        return Paths { config: base.join("config"), data: base.join("data"), cache: base.join("cache") };
    }
    match directories::ProjectDirs::from("net", "DuoMusic", if PREVIEW {"DuoMusic Preview"} else {"DuoMusic"}) {
        Some(d) => Paths {
            config: d.config_dir().into(),
            data: d.data_dir().into(),
            cache: d.cache_dir().into(),
        },
        None => {
            let base = std::env::temp_dir().join(if PREVIEW {"duomusic-preview"} else {"duomusic-desktop"});
            Paths { config: base.join("config"), data: base.join("data"), cache: base.join("cache") }
        }
    }
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &PathBuf) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Escritura atómica: un corte a medias no deja un JSON roto.
fn write_json<T: Serialize>(path: &PathBuf, value: &T) {
    let Some(dir) = path.parent() else { return };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let Ok(bytes) = serde_json::to_vec(value) else { return };
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, bytes).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

pub fn load_settings() -> Settings {
    let mut s: Settings = read_json(&paths().config.join("settings.json")).unwrap_or_default();
    if s.device_key.is_empty() {
        s.device_key = new_uuid();
        save_settings(&s);
    }
    s
}

pub fn save_settings(s: &Settings) {
    write_json(&paths().config.join("settings.json"), s);
}

const MAX_PENDING_LISTENS: usize = 100;
const LISTEN_RETENTION_MS: i64 = 30 * 24 * 60 * 60 * 1000;

pub fn load_pending_listens(user_id: &str, now_ms: i64) -> Vec<ListenEvent> {
    let mut items: Vec<ListenEvent> = read_json(&user_dir(user_id).join("pending-listens.json")).unwrap_or_default();
    items.retain(|e| now_ms.saturating_sub(e.started_at) <= LISTEN_RETENTION_MS);
    if items.len() > MAX_PENDING_LISTENS {
        let drop_n = items.len() - MAX_PENDING_LISTENS;
        items.drain(..drop_n);
    }
    items
}

pub fn save_pending_listens(user_id: &str, items: &[ListenEvent]) {
    let keep = if items.len() > MAX_PENDING_LISTENS {
        &items[items.len() - MAX_PENDING_LISTENS..]
    } else {
        items
    };
    write_json(&user_dir(user_id).join("pending-listens.json"), &keep);
}

/// El id viene del servidor: se reduce a un nombre de carpeta seguro.
fn user_dir(user_id: &str) -> PathBuf {
    let safe: String =
        user_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(64).collect();
    paths().data.join("users").join(if safe.is_empty() { "_" } else { &safe })
}

pub fn load_library(user_id: &str) -> Option<Library> {
    read_json(&user_dir(user_id).join("library.json"))
}

pub fn save_library(user_id: &str, l: &Library) {
    write_json(&user_dir(user_id).join("library.json"), l);
}

pub fn load_queue(user_id: &str) -> Option<SavedQueue> {
    read_json(&user_dir(user_id).join("queue.json"))
}

pub fn forget_queue(user_id: &str) {
    let _ = std::fs::remove_file(user_dir(user_id).join("queue.json"));
}

pub fn save_queue(user_id: &str, q: &SavedQueue) {
    write_json(&user_dir(user_id).join("queue.json"), q);
}

// ---- Historial de escuchas (solo en este equipo)

const RECENT_MAX: usize = 200;
const COUNTS_MAX: usize = 2000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Played {
    pub track: Track,
    pub at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlayCount {
    pub track: Track,
    pub count: u32,
    pub last: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    /// Más reciente primero, sin repetidos.
    pub recent: Vec<Played>,
    pub counts: Vec<PlayCount>,
}

impl History {
    pub fn record(&mut self, track: &Track, now_ms: i64) {
        self.recent.retain(|p| p.track.id != track.id);
        self.recent.insert(0, Played { track: track.clone(), at: now_ms });
        self.recent.truncate(RECENT_MAX);
        match self.counts.iter_mut().find(|c| c.track.id == track.id) {
            Some(c) => {
                c.count += 1;
                c.last = now_ms;
                c.track = track.clone();
            }
            None => self.counts.push(PlayCount { track: track.clone(), count: 1, last: now_ms }),
        }
        if self.counts.len() > COUNTS_MAX {
            // Se olvida primero lo menos escuchado y, a igualdad, lo más antiguo.
            self.counts.sort_by(|a, b| b.count.cmp(&a.count).then(b.last.cmp(&a.last)));
            self.counts.truncate(COUNTS_MAX);
        }
    }

    /// Las más escuchadas; a igualdad, la más reciente primero.
    pub fn top(&self, n: usize) -> Vec<&PlayCount> {
        let mut v: Vec<&PlayCount> = self.counts.iter().collect();
        v.sort_by(|a, b| b.count.cmp(&a.count).then(b.last.cmp(&a.last)));
        v.truncate(n);
        v
    }
}

pub fn load_history(user_id: &str) -> History {
    read_json(&user_dir(user_id).join("history.json")).unwrap_or_default()
}

pub fn save_history(user_id: &str, h: &History) {
    write_json(&user_dir(user_id).join("history.json"), h);
}

// ---- Descargas sin conexión

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OfflineEntry {
    pub track: Track,
    /// Nombre del archivo dentro de la carpeta de descargas de la cuenta.
    pub file: String,
    pub size: u64,
    pub codec: Option<String>,
    pub bitrate: Option<u32>,
    pub sample_rate: Option<u32>,
    pub duration: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OfflineIndex {
    pub items: Vec<OfflineEntry>,
    #[serde(default)]
    pub lists: std::collections::BTreeMap<String,crate::app::copies::SavedList>,
}

impl OfflineIndex {
    pub fn get(&self, id: &str) -> Option<&OfflineEntry> {
        self.items.iter().find(|e| e.track.id == id)
    }
    pub fn upsert(&mut self, entry: OfflineEntry) {
        match self.items.iter_mut().find(|e| e.track.id == entry.track.id) {
            Some(old) => *old = entry,
            None => self.items.push(entry),
        }
    }
    pub fn remove(&mut self, id: &str) -> Option<OfflineEntry> {
        let i = self.items.iter().position(|e| e.track.id == id)?;
        Some(self.items.remove(i))
    }
    pub fn total_size(&self) -> u64 {
        self.items.iter().map(|e| e.size).sum()
    }
}

fn offline_dir(user_id: &str) -> PathBuf {
    user_dir(user_id).join("offline")
}

/// Solo admite un nombre simple: el índice no debe poder apuntar fuera de la carpeta.
pub fn offline_path(user_id: &str, file: &str) -> PathBuf {
    let safe: String = file.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    offline_dir(user_id).join(safe)
}

pub fn load_offline(user_id: &str) -> OfflineIndex {
    let mut index: OfflineIndex = read_json(&user_dir(user_id).join("offline.json")).unwrap_or_default();
    // Un archivo borrado a mano no debe parecer disponible.
    index.items.retain(|e| {
        !e.file.is_empty() && e.file.chars().all(|c| c.is_ascii_hexdigit()) && e.size > 0 &&
        std::fs::symlink_metadata(offline_path(user_id, &e.file)).is_ok_and(|s| s.is_file() && s.len() == e.size)
    });
    index
}

pub fn save_offline(user_id: &str, index: &OfflineIndex) {
    write_json(&user_dir(user_id).join("offline.json"), index);
}
pub fn save_transfers(user_id: &str, queue: &std::collections::VecDeque<Track>) {
    write_json(&user_dir(user_id).join("transfers.json"), queue);
}
pub fn load_transfers(user_id: &str, index: &OfflineIndex) -> std::collections::VecDeque<Track> {
    let mut queue: std::collections::VecDeque<Track> = read_json(&user_dir(user_id).join("transfers.json")).unwrap_or_default();
    queue.retain(|t| index.get(&t.id).is_none());
    queue
}
pub fn clear_partial(user_id: &str) {
    let _ = std::fs::remove_dir_all(user_dir(user_id).join("partial"));
}

/// Borra lo que no está en el índice: restos de descargas interrumpidas.
pub fn prune_offline_files(user_id: &str, index: &OfflineIndex) {
    let Ok(entries) = std::fs::read_dir(offline_dir(user_id)) else { return };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !index.items.iter().any(|i| i.file == name) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Nombre estable y sin datos del servidor: lo decide el cliente, nunca la respuesta.
fn offline_file_name(track_id: &str, quality: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in track_id.bytes().chain(quality.bytes()) {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// Descarga a un temporal y solo lo publica entero y decodificable. Con `original`, si
/// este equipo no puede decodificar el archivo, se guarda la versión convertida.
pub async fn download_track(api: Api, user_id: String, track: Track, quality: String, progress: crate::api::DownloadProgress) -> ApiResult<OfflineEntry> {
    let dir = offline_dir(&user_id);
    tokio::fs::create_dir_all(&dir).await.map_err(ApiError::local)?;
    let partial = user_dir(&user_id).join("partial");
    tokio::fs::create_dir_all(&partial).await.map_err(ApiError::local)?;
    let mut attempts = vec![quality.clone()];
    if quality == "original" && api.transcode {
        attempts.push("320".to_string());
    }
    let mut last = None;
    for q in attempts {
        let file = offline_file_name(&track.id, &q);
        let path = dir.join(&file);
        let tmp = partial.join(format!("{file}.part"));
        let url = format!("{}&download=1", api.audio_url(&track.id, &q, false));
        let headers = api.download(&url, &tmp, &progress).await?;
        let check = tmp.clone();
        let decodable = tokio::task::spawn_blocking(move || crate::audio::can_decode(&check))
            .await
            .map_err(ApiError::local)?;
        if !decodable {
            let _ = tokio::fs::remove_file(&tmp).await;
            last = Some(ApiError { status: Some(422), code: "UNSUPPORTED".into(), message: "Formato de audio no compatible".into() });
            continue;
        }
        tokio::fs::rename(&tmp, &path).await.map_err(ApiError::local)?;
        let size = tokio::fs::metadata(&path).await.map_err(ApiError::local)?.len();
        return Ok(OfflineEntry {
            track,
            file,
            size,
            codec: headers.codec,
            bitrate: headers.bitrate,
            sample_rate: headers.sample_rate,
            duration: headers.duration,
        });
    }
    Err(last.unwrap_or_else(|| ApiError { status: Some(422), code: "UNSUPPORTED".into(), message: String::new() }))
}

// ---- Token

pub const PREVIEW: bool = option_env!("DUOMUSIC_PRIVATE_PREVIEW").is_some();
const SERVICE: &str = if PREVIEW { "DuoMusic Preview" }else{"DuoMusic Desktop"};

fn directory_entry(issuer: &str) -> Option<keyring::Entry> {
    if keyring_disabled() { return None }
    keyring::Entry::new(if PREVIEW{"DuoMusic Preview Accounts"}else{"DuoMusic Desktop Accounts"}, issuer).ok()
}

pub fn load_account(issuer: &str) -> Option<crate::directory::Account> {
    crate::directory::secure_origin(issuer).ok().filter(|value| value == issuer)?;
    Some(crate::directory::Account {
        issuer: issuer.to_owned(),
        token: crate::directory::Secret(directory_entry(issuer)?.get_password().ok()?),
    })
}

pub fn save_account(account: &crate::directory::Account) -> bool {
    directory_entry(&account.issuer).is_some_and(|e| e.set_password(&account.token.0).is_ok())
}

pub fn forget_account(issuer: &str) {
    if let Some(e) = directory_entry(issuer) { let _ = e.delete_credential(); }
}

fn keyring_disabled() -> bool {
    std::env::var_os("DUOMUSIC_NO_KEYCHAIN").is_some()
}

fn entry(origin: &str, username: &str) -> Option<keyring::Entry> {
    keyring::Entry::new(SERVICE, &format!("{username}@{origin}")).ok()
}

/// Devuelve `false` si no se ha podido guardar: habrá que iniciar sesión la próxima vez.
pub fn save_token(origin: &str, username: &str, token: &str) -> bool {
    if keyring_disabled() {
        return false;
    }
    entry(origin, username).is_some_and(|e| match e.set_password(token) {
        Ok(()) => true,
        Err(err) => {
            log::warn!("no se pudo guardar la sesión en el sistema: {err}");
            false
        }
    })
}

pub fn load_token(origin: &str, username: &str) -> Option<String> {
    if keyring_disabled() {
        return None;
    }
    entry(origin, username)?.get_password().ok()
}

pub fn delete_token(origin: &str, username: &str) {
    if keyring_disabled() {
        return;
    }
    if let Some(e) = entry(origin, username) {
        let _ = e.delete_credential();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caches_separadas_por_servidor_cuenta_acceso_y_origen() {
        let mut s = Settings { server_id: "uno".into(), ..Settings::default() };
        let original = s.storage_key("https://a.test", "yo");
        assert_ne!(original, s.storage_key("https://b.test", "yo"));
        assert_ne!(original, s.storage_key("https://a.test", "otra"));
        s.server_id = "dos".into();
        assert_ne!(original, s.storage_key("https://a.test", "yo"));
        s.server_id = "uno".into();
        s.online = true;
        let online = s.storage_key("https://a.test", "yo");
        assert_ne!(original, online);
        s.access.sources = Some(vec!["local".into()]);
        assert_ne!(online, s.storage_key("https://a.test", "yo"));
        assert_eq!(Settings::default().storage_key("https://duomusic.net","old"), "old");
    }

    /// Usa el almacén real del sistema con una entrada temporal, que borra al terminar.
    /// Una instancia nueva de `Entry` debe leerla: un almacén simulado no pasaría.
    #[test]
    #[ignore]
    fn token_en_el_almacen_del_sistema() {
        let (o, u) = ("https://prueba-duomusic.invalid", "prueba");
        assert!(save_token(o, u, "valor-de-prueba"));
        assert_eq!(load_token(o, u).as_deref(), Some("valor-de-prueba"));
        delete_token(o, u);
        assert_eq!(load_token(o, u), None);
    }

    fn tr(id: &str) -> Track {
        Track { id: id.into(), title: id.into(), ..Default::default() }
    }

    #[test]
    fn historial_reciente_sin_repetidos_y_con_tope() {
        let mut h = History::default();
        h.record(&tr("a"), 1);
        h.record(&tr("b"), 2);
        h.record(&tr("a"), 3);
        assert_eq!(h.recent.iter().map(|p| p.track.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        for i in 0..300 {
            h.record(&tr(&format!("t{i}")), 10 + i);
        }
        assert_eq!(h.recent.len(), RECENT_MAX);
        assert_eq!(h.recent[0].track.id, "t299");
    }

    #[test]
    fn historial_cuenta_y_ordena() {
        let mut h = History::default();
        for (id, at) in [("a", 1), ("b", 2), ("b", 3), ("c", 4), ("c", 5)] {
            h.record(&tr(id), at);
        }
        let top: Vec<(&str, u32)> = h.top(10).iter().map(|c| (c.track.id.as_str(), c.count)).collect();
        assert_eq!(top, [("c", 2), ("b", 2), ("a", 1)]);
        assert_eq!(h.top(1).len(), 1);
    }

    #[test]
    fn la_ruta_de_descarga_no_escapa() {
        let p = offline_path("u", "../../../etc/passwd");
        assert!(!p.to_string_lossy().contains(".."));
        assert!(p.ends_with("etcpasswd"));
    }

    #[test]
    fn indice_sustituye_y_quita() {
        let e = |id: &str, size| OfflineEntry {
            track: Track { id: id.into(), ..Default::default() },
            file: id.into(),
            size,
            codec: None,
            bitrate: None,
            sample_rate: None,
            duration: None,
        };
        let mut i = OfflineIndex::default();
        i.upsert(e("a", 10));
        i.upsert(e("b", 5));
        i.upsert(e("a", 20));
        assert_eq!(i.items.len(), 2);
        assert_eq!(i.total_size(), 25);
        assert!(i.remove("a").is_some());
        assert!(i.remove("a").is_none());
        assert!(i.get("b").is_some());
    }

    #[test]
    fn el_nombre_de_archivo_distingue_calidad_y_es_estable() {
        assert_ne!(offline_file_name("x:1", "320"), offline_file_name("x:1", "128"));
        assert_eq!(offline_file_name("x:1", "320"), offline_file_name("x:1", "320"));
        assert!(offline_file_name("../x", "q").chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn ajustes_antiguos_rellenan_lo_que_falta() {
        let s: Settings = serde_json::from_str(r#"{"origin":"https://x.org","extra":1}"#).unwrap();
        assert_eq!(s.origin.as_deref(), Some("https://x.org"));
        assert_eq!(s.quality, "original");
        assert_eq!(s.volume, 0.8);
    }

    #[test]
    fn la_carpeta_de_usuario_no_escapa() {
        let d = user_dir("../../etc/passwd");
        assert!(!d.to_string_lossy().contains(".."));
        assert!(d.ends_with("etcpasswd"));
        assert!(user_dir("///").ends_with("_"));
    }

    #[test]
    fn uuid_v4_tiene_formato_estandar() {
        let a = new_uuid();
        let b = new_uuid();
        assert_eq!(a.len(), 36);
        assert_ne!(a, b);
        assert_eq!(a.as_bytes()[14], b'4');
        assert!(matches!(a.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
    }
}
