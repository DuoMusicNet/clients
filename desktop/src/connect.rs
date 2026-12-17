//! DuoMusic Connect bidireccional (`role: "both"`): este equipo controla los móviles y
//! Android TV de la cuenta, y a la vez se anuncia como reproductor controlable (`playQueue`,
//! `queueControl`, `idle` y opcionalmente `remoteInput`).
//!
//! En servidores antiguos que solo acepten `role: "controller"`, cae automáticamente a modo
//! controlador tras el primer cierre sin `ready`.

use crate::model::Track;
use crate::queue::Repeat;
use iced::futures::channel::mpsc as fmpsc;
use iced::futures::{SinkExt, Stream, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::{self, Message as Ws};

/// El core envía latidos: dos perdidos bastan para dar la conexión por muerta.
const SILENCE: Duration = Duration::from_secs(12);
const MAX_BACKOFF: Duration = Duration::from_secs(30);
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(7);
pub const MAX_QUEUE: usize = 1000;
/// Tope de la interpolación: sin noticias durante más tiempo, no se inventa progreso.
const MAX_EXTRAPOLATION: f64 = 20.0;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteState {
    pub track: Track,
    #[serde(default)]
    pub position: f64,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub playing: bool,
    #[serde(default)]
    pub buffering: bool,
    #[serde(default)]
    pub updated_at: Option<i64>,
    #[serde(default)]
    pub sequence: Option<i64>,
    #[serde(default)]
    pub queue_revision: Option<String>,
    #[serde(default)]
    pub queue_index: Option<usize>,
    #[serde(default)]
    pub shuffle: bool,
    #[serde(default)]
    pub repeat: Option<String>,
    #[serde(default)]
    pub volume: Option<f32>,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub can_next: Option<bool>,
}

impl RemoteState {
    pub fn repeat_mode(&self) -> Repeat {
        match self.repeat.as_deref() {
            Some("all") => Repeat::All,
            Some("one") => Repeat::One,
            _ => Repeat::Off,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteDevice {
    pub id: String,
    #[serde(default)]
    pub instance_id: Option<String>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub state: Option<RemoteState>,
    /// Momento en el que `state.position` era cierta, según el reloj de este equipo.
    #[serde(skip, default = "Instant::now")]
    pub sampled_at: Instant,
}

impl RemoteDevice {
    pub fn can(&self, capability: &str) -> bool {
        self.capabilities.iter().any(|c| c == capability)
    }

    pub fn is_idle(&self) -> bool {
        self.state.is_none()
    }

    /// Posición estimada entre muestras, sin pasar de la duración.
    pub fn position_at(&self, now: Instant) -> f64 {
        let Some(s) = &self.state else { return 0.0 };
        let elapsed = if s.playing && !s.buffering {
            now.saturating_duration_since(self.sampled_at).as_secs_f64().min(MAX_EXTRAPOLATION)
        } else {
            0.0
        };
        let limit = if s.duration > 0.0 { s.duration } else { f64::MAX };
        (s.position + elapsed).min(limit)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InboundCommand {
    #[serde(default)]
    pub handoff: bool,
    #[serde(default)]
    pub playing: Option<bool>,
    #[serde(default)]
    pub repeat: Option<String>,
    pub id: String,
    pub action: String,
    #[serde(default)]
    pub expires_at: Option<i64>,
    #[serde(default)]
    pub track_id: Option<String>,
    #[serde(default)]
    pub position: Option<f64>,
    #[serde(default)]
    pub queue: Option<Vec<Track>>,
    #[serde(default)]
    pub index: Option<usize>,
    #[serde(default)]
    pub shuffle: Option<bool>,
    #[serde(default)]
    pub queue_revision: Option<String>,
    #[serde(default)]
    pub operation: Option<String>,
    #[serde(default)]
    pub track: Option<Track>,
    #[serde(default)]
    pub from: Option<usize>,
    #[serde(default)]
    pub to: Option<usize>,
    #[serde(default)]
    pub value: Option<Value>,
    #[serde(default)]
    pub key: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeReply {
    pub playback_mode: String,
    pub snapshot: Option<Snapshot>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Snapshot {
    #[serde(default)]
    pub playing: Option<bool>,
    #[serde(default)]
    pub shuffle: bool,
    pub queue: Vec<Track>,
    pub index: usize,
    #[serde(default)]
    pub position: f64,
    #[serde(default)]
    pub repeat: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Inbound {
    SourcesChanged,
    Jam(Value),
    Ready { device_id: Option<String>, server_time: Option<i64>, can_publish: bool, jam: bool },
    Devices { items: Vec<RemoteDevice>, server_time: Option<i64>, single: Option<bool>, active: Option<String> },
    Queue { device_id: String, revision: String, queue: Vec<Track> },
    Result { id: String, ok: bool, error: Option<String>, device: Option<Box<RemoteDevice>>, server_time: Option<i64>, snapshot: Option<Snapshot> },
    Command(Box<InboundCommand>),
}

/// Convierte un mensaje del servidor. Lo desconocido se ignora: el protocolo puede crecer.
pub fn parse_inbound(raw: &str) -> Option<Inbound> {
    let m: Value = serde_json::from_str(raw).ok()?;
    let server_time = m.get("serverTime").and_then(Value::as_i64);
    match m.get("type")?.as_str()? {
        "sourcesChanged" => Some(Inbound::SourcesChanged),
        "jam" => Some(Inbound::Jam(m)),
        "ready" => Some(Inbound::Ready {
            jam:m["jam"]==true,
            device_id: m.get("deviceId").and_then(Value::as_str).map(str::to_string),
            server_time,
            can_publish: false,
        }),
        "devices" => {
            // Un dispositivo malformado no debe vaciar la lista de los demás.
            // Exigimos que `state` exista (puede ser `null` en dispositivos `idle`).
            let items = m
                .get("items")?
                .as_array()?
                .iter()
                .filter(|d| d.get("state").is_some())
                .filter_map(|d| serde_json::from_value(d.clone()).ok())
                .collect();
            let single = match m["playbackMode"].as_str() {
                Some("single") => Some(true),
                Some("multiple") => Some(false),
                _ => None,
            };
            let active = m["activeDeviceId"].as_str().map(str::to_owned);
            Some(Inbound::Devices { items, server_time, single, active })
        }
        "queue" => {
            let queue: Vec<Track> = serde_json::from_value(m.get("queue")?.clone()).ok()?;
            if queue.len() > MAX_QUEUE {
                return None;
            }
            Some(Inbound::Queue {
                device_id: m.get("deviceId")?.as_str()?.to_string(),
                revision: m.get("revision")?.as_str()?.to_string(),
                queue,
            })
        }
        "result" => Some(Inbound::Result {
            id: m.get("id")?.as_str()?.to_string(),
            ok: m.get("ok").and_then(Value::as_bool).unwrap_or(false),
            error: m.get("error").and_then(Value::as_str).map(str::to_string),
            device: m.get("device").and_then(|d| serde_json::from_value(d.clone()).ok()).map(Box::new),
            server_time,
            snapshot: m.get("snapshot").and_then(|s| serde_json::from_value(s.clone()).ok()),
        }),
        "command" => {
            let cmd: InboundCommand = serde_json::from_value(m).ok()?;
            Some(Inbound::Command(Box::new(cmd)))
        }
        _ => None,
    }
}

/// Construye el mensaje `state` de este equipo como reproductor Connect (`role: "both"`).
#[allow(clippy::too_many_arguments)]
pub fn state_message(
    track: &Track,
    position: f64,
    duration: f64,
    playing: bool,
    buffering: bool,
    can_next: bool,
    shuffle: bool,
    repeat: Repeat,
    volume: f32,
    muted: bool,
    queue_revision: &str,
    queue_index: usize,
    queue: Option<&[Track]>,
) -> String {
    let repeat_str = match repeat {
        Repeat::Off => "off",
        Repeat::All => "all",
        Repeat::One => "one",
    };
    let mut state = json!({
        "track": track_json(track),
        "position": position.max(0.0),
        "duration": duration.max(0.0),
        "playing": playing,
        "buffering": buffering,
        "canNext": can_next,
        "shuffle": shuffle,
        "repeat": repeat_str,
        "volume": volume.clamp(0.0, 1.0),
        "muted": muted,
        "queueRevision": queue_revision,
        "queueIndex": queue_index,
    });
    if let Some(items) = queue {
        if items.len() <= MAX_QUEUE {
            let arr: Vec<Value> = items.iter().map(track_json).collect();
            state["queue"] = Value::Array(arr);
        }
    }
    json!({ "type": "state", "state": state }).to_string()
}

pub fn idle_state_message() -> String {
    json!({ "type": "state", "state": Value::Null }).to_string()
}

pub fn ack_message(id: &str, ok: bool, error: Option<&str>, snapshot: Option<Value>) -> String {
    let mut body = json!({ "type": "ack", "id": id, "ok": ok });
    if let Some(e) = error {
        body["error"] = Value::String(e.to_string());
    }
    if let Some(s) = snapshot {
        body["snapshot"] = s;
    }
    body.to_string()
}

/// Metadatos que se envían de una pista: los mismos que acepta el servidor.
pub fn track_json(t: &Track) -> Value {
    let cover = t
        .cover_url
        .as_deref()
        .filter(|u| u.starts_with("https://"))
        .unwrap_or_default();
    json!({
        "id": t.id,
        "title": t.title,
        "explicit": t.explicit,
        "artist": t.artist_line(),
        "artistId": t.artist_target().unwrap_or_default(),
        "album": t.album.clone().unwrap_or_default(),
        "albumId": t.album_id.clone().unwrap_or_default(),
        "coverUrl": cover,
        "duration": t.duration_secs(),
    })
}

pub fn error_message(code: Option<&str>) -> &'static str {
    match code {
        Some("DEVICE_OFFLINE") => "El móvil se ha desconectado",
        Some("DEVICE_TIMEOUT") => "El móvil no ha confirmado la orden. Comprueba su reproducción antes de reintentar",
        Some("TRACK_CHANGED") => "La canción ha cambiado. Vuelve a intentarlo",
        Some("COMMAND_FAILED") => "El móvil no pudo completar la orden",
        Some("DEVICE_BUSY") => "Hay otra orden en curso",
        Some("UNSUPPORTED_COMMAND") => "Actualiza la app del móvil para controlar su cola desde aquí",
        Some("QUEUE_CHANGED") => "La cola ha cambiado en el móvil. Vuelve a intentarlo",
        Some("INVALID_QUEUE") => "No se pudo enviar la lista al móvil. El límite es de 1000 canciones",
        _ => "No se pudo completar la orden",
    }
}

/// Estado de presencia y selección. Sin red ni interfaz.
#[derive(Debug, Default)]
pub struct ConnectState {
    pub single: Option<bool>,
    pub connected: bool,
    pub can_publish: bool,
    pub self_device_id: Option<String>,
    pub server_offset_ms: i64,
    pub devices: Vec<RemoteDevice>,
    pub queues: HashMap<String, (String, Vec<Track>)>,
    /// Salida elegida. Que el dispositivo desaparezca no autoriza a sonar en este equipo.
    pub selected: Option<String>,
    pub selected_name: Option<String>,
    target_instance: Option<String>,
}

impl ConnectState {
    pub fn selected_device(&self) -> Option<&RemoteDevice> {
        let id = self.selected.as_deref()?;
        self.devices.iter().find(|d| d.id == id)
    }

    pub fn set_ready(&mut self, device_id: Option<String>, server_time: Option<i64>, can_publish: bool, local_now_ms: i64) {
        self.connected = true;
        self.can_publish = can_publish;
        self.self_device_id = device_id;
        if let Some(st) = server_time {
            self.server_offset_ms = st - local_now_ms;
        }
    }

    pub fn is_expired(&self, expires_at: Option<i64>, local_now_ms: i64) -> bool {
        expires_at.is_some_and(|exp| local_now_ms + self.server_offset_ms > exp)
    }

    pub fn select(&mut self, id: Option<&str>) {
        let device = id.and_then(|i| self.devices.iter().find(|d| d.id == i));
        self.selected_name = device.map(|d| d.name.clone());
        self.target_instance = device.and_then(|d| d.instance_id.clone());
        self.selected = id.map(str::to_string);
    }

    /// Aplica una lista. Conserva la selección si el dispositivo reconecta con otro id efímero
    /// y excluye nuestra propia instancia (`self_device_id`).
    pub fn apply_devices(&mut self, items: Vec<RemoteDevice>, server_time: Option<i64>, now: Instant) {
        let sampled: Vec<RemoteDevice> = items
            .into_iter()
            .filter(|d| self.self_device_id.as_deref() != Some(d.id.as_str()))
            .map(|d| self.sample(d, server_time, now))
            .collect();
        if let Some(instance) = &self.target_instance
            && let Some(d) = sampled.iter().find(|d| d.instance_id.as_ref() == Some(instance))
        {
            self.selected = Some(d.id.clone());
        }
        if let Some(d) = self.selected.as_ref().and_then(|id| sampled.iter().find(|d| &d.id == id)) {
            self.selected_name = Some(d.name.clone());
            self.target_instance = d.instance_id.clone().or(self.target_instance.take());
        }
        self.queues.retain(|id, _| sampled.iter().any(|d| &d.id == id));
        self.devices = sampled;
    }

    /// Muestra confirmada por el resultado de una orden.
    pub fn apply_device(&mut self, device: RemoteDevice, server_time: Option<i64>, now: Instant) {
        let sampled = self.sample(device, server_time, now);
        if let Some(slot) = self.devices.iter_mut().find(|d| d.id == sampled.id) {
            *slot = sampled;
        }
    }

    /// Una cola solo sirve si es del dispositivo vivo y de su revisión actual.
    pub fn apply_queue(&mut self, device_id: String, revision: String, queue: Vec<Track>) {
        let current = self
            .devices
            .iter()
            .find(|d| d.id == device_id)
            .and_then(|d| d.state.as_ref())
            .is_some_and(|s| s.queue_revision.as_deref() == Some(revision.as_str()));
        if current {
            self.queues.insert(device_id, (revision, queue));
        }
    }

    /// Cola al día del dispositivo seleccionado, si la hay.
    pub fn selected_queue(&self) -> Option<&[Track]> {
        let d = self.selected_device()?;
        let state = d.state.as_ref()?;
        let (revision, queue) = self.queues.get(&d.id)?;
        (state.queue_revision.as_deref() == Some(revision.as_str())).then_some(queue.as_slice())
    }

    pub fn disconnected(&mut self) {
        self.connected = false;
        self.can_publish = false;
        self.self_device_id = None;
        self.devices.clear();
        self.queues.clear();
    }

    /// Fija cuándo era cierta la posición. Ambas marcas son del servidor: el reloj de este
    /// equipo no tiene por qué coincidir con el suyo.
    fn sample(&self, mut d: RemoteDevice, server_time: Option<i64>, now: Instant) -> RemoteDevice {
        if let Some(old) = self.devices.iter().find(|o| o.id == d.id) {
            if let (Some(a), Some(b)) = (&old.state, &d.state) {
                if let (Some(x), Some(y)) = (a.sequence, b.sequence) {
                    if y < x {
                        return old.clone(); // Muestra atrasada.
                    }
                    if y == x {
                        d.sampled_at = old.sampled_at; // La misma muestra: no reinicia la interpolación.
                        return d;
                    }
                }
            }
        }
        let updated_at = d.state.as_ref().and_then(|s| s.updated_at);
        let age_ms = server_time.zip(updated_at).map_or(0, |(s, u)| (s - u).clamp(0, 20_000));
        d.sampled_at = now.checked_sub(Duration::from_millis(age_ms as u64)).unwrap_or(now);
        d
    }
}

/// Identidad de la conexión. Cambia con la cuenta o el permiso de mando remoto, y entonces se reconecta.
#[derive(Clone)]
pub struct Credentials {
    pub generation: u64,
    pub origin: String,
    pub token: String,
    pub device_key: String,
    pub device_name: String,
    pub allow_remote_input: bool,
    pub watch_sources: bool,
}

impl Hash for Credentials {
    // El token no forma parte del identificador de la suscripción.
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.generation.hash(state);
        self.origin.hash(state);
        self.device_key.hash(state);
        self.allow_remote_input.hash(state);
        self.watch_sources.hash(state);
    }
}

#[derive(Debug, Clone)]
pub enum ConnEvent {
    /// Canal para enviar órdenes. Dura lo que la suscripción.
    Attached(UnboundedSender<String>),
    Inbound(Inbound),
    Disconnected,
    /// `4001` o un 401 al conectar: hay que confirmar la sesión con el servidor.
    SessionRejected,
}

pub fn websocket_url(origin: &str) -> String {
    let rest = origin.strip_prefix("https://").map(|r| format!("wss://{r}"));
    let plain = origin.strip_prefix("http://").map(|r| format!("ws://{r}"));
    format!("{}/api/v1/connect", rest.or(plain).unwrap_or_else(|| origin.to_string()))
}

enum Ended {
    /// Reintentar con espera.
    Retry { reset_backoff: bool },
    SessionRejected,
    /// El servidor no tiene Connect: se reintenta muy de vez en cuando.
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HelloMode {
    BothNative,
    BothWeb,
    ControllerOnly,
}

impl HelloMode {
    fn can_publish(self) -> bool {
        !matches!(self, HelloMode::ControllerOnly)
    }
    fn next_fallback(self) -> Option<HelloMode> {
        match self {
            HelloMode::BothNative => Some(HelloMode::BothWeb),
            HelloMode::BothWeb => Some(HelloMode::ControllerOnly),
            HelloMode::ControllerOnly => None,
        }
    }
}

pub fn stream(creds: &Credentials) -> impl Stream<Item = ConnEvent> + use<> {
    let creds = creds.clone();
    iced::stream::channel(64, async move |mut out: fmpsc::Sender<ConnEvent>| {
        let (tx, mut commands) = unbounded_channel::<String>();
        let _ = out.send(ConnEvent::Attached(tx)).await;
        let mut backoff = Duration::from_secs(1);
        let mut mode = HelloMode::BothNative;
        loop {
            // Una orden pensada para la conexión anterior no debe aplicarse en la siguiente.
            while commands.try_recv().is_ok() {}
            let (ended, degrade) = run_connection(&creds, mode, &mut out, &mut commands).await;
            let mut quick_retry = false;
            if degrade {
                if let Some(next) = mode.next_fallback() {
                    log::info!("connect: cambiando modo {:?} -> {:?}", mode, next);
                    mode = next;
                    quick_retry = true;
                }
            }
            let _ = out.send(ConnEvent::Disconnected).await;
            let wait = match ended {
                Ended::Retry { reset_backoff } => {
                    if reset_backoff {
                        backoff = Duration::from_secs(1);
                    }
                    let w = if quick_retry {
                        Duration::from_millis(350)
                    } else {
                        backoff + Duration::from_millis(rand::random::<u64>() % 500)
                    };
                    backoff = (backoff * 2).min(MAX_BACKOFF);
                    w
                }
                Ended::SessionRejected => {
                    let _ = out.send(ConnEvent::SessionRejected).await;
                    // Si la sesión seguía siendo válida (fallo temporal), se volverá a intentar.
                    MAX_BACKOFF
                }
                Ended::Unavailable => Duration::from_secs(300),
            };
            tokio::time::sleep(wait).await;
        }
    })
}

fn hello_message(creds: &Credentials, mode: HelloMode) -> String {
    if mode == HelloMode::ControllerOnly {
        return json!({ "type": "hello", "version": 1, "role": "controller" }).to_string();
    }
    let platform = match mode {
        HelloMode::BothNative => "desktop",
        HelloMode::BothWeb => "web",
        HelloMode::ControllerOnly => unreachable!(),
    };
    let mut caps = vec!["playQueue", "queueControl", "idle", "handoff", "jam"];
    if creds.allow_remote_input {
        caps.push("remoteInput");
    }
    let mut hello = json!({
        "type": "hello",
        "version": 1,
        "role": "both",
        "platform": platform,
        "deviceKey": creds.device_key,
        "name": creds.device_name,
        "includeIdle": true,
        "capabilities": caps,
    });
    if creds.watch_sources {
        hello["watchSources"] = json!(true);
    }
    hello.to_string()
}

async fn run_connection(
    creds: &Credentials,
    mode: HelloMode,
    out: &mut fmpsc::Sender<ConnEvent>,
    commands: &mut tokio::sync::mpsc::UnboundedReceiver<String>,
) -> (Ended, bool) {
    let Ok(mut request) = websocket_url(&creds.origin).into_client_request() else {
        return (Ended::Unavailable, false);
    };
    let Ok(auth) = HeaderValue::from_str(&format!("Bearer {}", creds.token)) else {
        return (Ended::Unavailable, false);
    };
    request.headers_mut().insert("Authorization", auth);

    let (mut socket, _) = match tokio_tungstenite::connect_async(request).await {
        Ok(s) => s,
        Err(tungstenite::Error::Http(resp)) => {
            let ended = match resp.status().as_u16() {
                401 => Ended::SessionRejected,
                404 => Ended::Unavailable,
                _ => Ended::Retry { reset_backoff: false },
            };
            return (ended, false);
        }
        Err(e) => {
            log::info!("connect: {e}");
            return (Ended::Retry { reset_backoff: false }, false);
        }
    };
    if socket.send(Ws::text(hello_message(creds, mode))).await.is_err() {
        return (Ended::Retry { reset_backoff: false }, false);
    }

    let opened_at = Instant::now();
    let mut ready = false;
    loop {
        tokio::select! {
            frame = tokio::time::timeout(SILENCE, socket.next()) => {
                let frame = match frame {
                    Ok(f) => f,
                    Err(_) => {
                        log::info!("connect: sin noticias del servidor");
                        let healthy = ready && opened_at.elapsed() >= Duration::from_secs(5);
                        return (Ended::Retry { reset_backoff: healthy }, false);
                    }
                };
                match frame {
                    Some(Ok(Ws::Text(raw))) => {
                        if let Some(mut inbound) = parse_inbound(raw.as_str()) {
                            if let Inbound::Ready { ref mut can_publish, ref device_id, .. } = inbound {
                                *can_publish = mode.can_publish();
                                ready = true;
                                log::info!("connect: listo (modo={mode:?}, publish={}, id={device_id:?})", *can_publish);
                            }
                            if out.send(ConnEvent::Inbound(inbound)).await.is_err() {
                                return (Ended::Retry { reset_backoff: false }, false);
                            }
                        }
                    }
                    Some(Ok(Ws::Close(frame))) => {
                        let code = frame.as_ref().map(|f| f.code);
                        let reason = frame.as_ref().map(|f| f.reason.as_str()).unwrap_or("");
                        log::warn!("connect: cierre {code:?} ({reason:?}) [modo={mode:?}, ready={ready}]");
                        let healthy = ready && opened_at.elapsed() >= Duration::from_secs(5);
                        let policy_reject = matches!(code, Some(CloseCode::Policy)) && !healthy;
                        let early_close = !ready && !matches!(code, Some(CloseCode::Library(4001)));
                        let degrade = mode.can_publish() && (policy_reject || early_close);
                        return match code {
                            Some(CloseCode::Library(4001)) => (Ended::SessionRejected, false),
                            _ => (Ended::Retry { reset_backoff: healthy }, degrade),
                        };
                    }
                    Some(Ok(_)) => {} // Ping y Pong: tungstenite responde solo, y cuentan como latido.
                    Some(Err(e)) => {
                        log::info!("connect: {e}");
                        let healthy = ready && opened_at.elapsed() >= Duration::from_secs(5);
                        return (Ended::Retry { reset_backoff: healthy }, false);
                    }
                    None => {
                        let healthy = ready && opened_at.elapsed() >= Duration::from_secs(5);
                        return (Ended::Retry { reset_backoff: healthy }, !ready && mode.can_publish());
                    }
                }
            }
            command = commands.recv() => {
                let Some(command) = command else { return (Ended::Retry { reset_backoff: false }, false) };
                if socket.send(Ws::text(command)).await.is_err() {
                    let healthy = ready && opened_at.elapsed() >= Duration::from_secs(5);
                    return (Ended::Retry { reset_backoff: healthy }, false);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, seq: i64, pos: f64, playing: bool, revision: &str) -> RemoteDevice {
        serde_json::from_value(json!({
            "id": id, "instanceId": format!("inst-{id}"), "name": format!("Móvil {id}"),
            "capabilities": ["playQueue", "queueControl"],
            "state": {
                "track": {"id":"x:1","title":"Uno","duration":100}, "position": pos, "duration": 100.0,
                "playing": playing, "buffering": false, "sequence": seq, "updatedAt": 1000,
                "queueRevision": revision, "queueIndex": 0,
            }
        }))
        .unwrap()
    }

    #[test]
    fn url_del_socket_por_esquema() {
        assert_eq!(websocket_url("https://m.example.org"), "wss://m.example.org/api/v1/connect");
        assert_eq!(websocket_url("http://127.0.0.1:3000"), "ws://127.0.0.1:3000/api/v1/connect");
    }

    #[test]
    fn mensajes_conocidos_y_desconocidos() {
        assert!(matches!(
            parse_inbound(r#"{"type":"ready","version":1,"deviceId":"d1","serverTime":123}"#),
            Some(Inbound::Ready { device_id: Some(ref d), server_time: Some(123), .. }) if d == "d1"
        ));
        assert!(matches!(parse_inbound(r#"{"type":"sourcesChanged"}"#), Some(Inbound::SourcesChanged)));
        assert!(parse_inbound(r#"{"type":"otro"}"#).is_none());
        assert!(parse_inbound("no es json").is_none());
        let r = parse_inbound(r#"{"type":"result","id":"a","ok":false,"error":"QUEUE_CHANGED"}"#).unwrap();
        assert!(matches!(r, Inbound::Result { ok: false, error: Some(e), .. } if e == "QUEUE_CHANGED"));
        let cmd = parse_inbound(r#"{"type":"command","id":"c1","action":"remoteInput","key":"right"}"#).unwrap();
        assert!(matches!(cmd, Inbound::Command(c) if c.action == "remoteInput" && c.key.as_deref() == Some("right")));
    }

    #[test]
    fn dispositivos_idle_y_autoexclusion() {
        let raw = json!({"type":"devices","serverTime":5,"items":[
            {"id":"yo","name":"PC","state":null,"capabilities":["idle"]},
            {"id":"tv","name":"TV del salón","platform":"android-tv","state":null,"capabilities":["idle","playQueue","remoteInput"]}
        ]})
        .to_string();
        let Some(Inbound::Devices { items, .. }) = parse_inbound(&raw) else { panic!() };
        assert_eq!(items.len(), 2);
        let mut c = ConnectState::default();
        c.set_ready(Some("yo".into()), Some(5000), true, 4000);
        c.apply_devices(items, Some(5000), Instant::now());
        assert_eq!(c.devices.len(), 1);
        assert_eq!(c.devices[0].id, "tv");
        assert!(c.devices[0].is_idle());
        assert!(c.devices[0].can("remoteInput"));
    }

    #[test]
    fn un_dispositivo_malformado_no_vacia_la_lista() {
        let raw = json!({"type":"devices","serverTime":5,"items":[
            {"id":"roto"},
            {"id":"bien","state":{"track":{"id":"x:1","title":"U"}}}
        ]})
        .to_string();
        let Some(Inbound::Devices { items, .. }) = parse_inbound(&raw) else { panic!() };
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "bien");
    }

    #[test]
    fn la_cola_demasiado_larga_se_ignora() {
        let queue: Vec<Value> = (0..1001).map(|i| json!({"id": format!("x:{i}"), "title":"t"})).collect();
        let raw = json!({"type":"queue","deviceId":"a","revision":"r","queue":queue}).to_string();
        assert!(parse_inbound(&raw).is_none());
    }

    #[test]
    fn la_posicion_se_interpola_solo_sonando_y_con_tope() {
        let now = Instant::now();
        let mut d = device("a", 1, 10.0, true, "r");
        d.sampled_at = now - Duration::from_secs(2);
        assert!((d.position_at(now) - 12.0).abs() < 0.01);
        d.sampled_at = now - Duration::from_secs(500);
        assert_eq!(d.position_at(now), 30.0);
        d.state.as_mut().unwrap().position = 95.0;
        assert_eq!(d.position_at(now), 100.0);
        d.state.as_mut().unwrap().playing = false;
        assert_eq!(d.position_at(now), 95.0);
    }

    #[test]
    fn la_edad_de_la_muestra_usa_el_reloj_del_servidor() {
        let now = Instant::now();
        let mut c = ConnectState::default();
        c.apply_devices(vec![device("a", 1, 10.0, true, "r")], Some(4000), now);
        // updatedAt = 1000, serverTime = 4000: la posición es de hace 3 s.
        assert!((c.devices[0].position_at(now) - 13.0).abs() < 0.01);
    }

    #[test]
    fn una_muestra_atrasada_no_retrocede_y_la_repetida_no_reinicia() {
        let t0 = Instant::now();
        let mut c = ConnectState::default();
        c.apply_devices(vec![device("a", 5, 50.0, true, "r")], None, t0);
        let t1 = t0 + Duration::from_secs(2);
        c.apply_devices(vec![device("a", 4, 40.0, true, "r")], None, t1);
        assert_eq!(c.devices[0].state.as_ref().unwrap().position, 50.0);
        c.apply_devices(vec![device("a", 5, 50.0, true, "r")], None, t1);
        assert_eq!(c.devices[0].sampled_at, t0);
        c.apply_devices(vec![device("a", 6, 60.0, true, "r")], None, t1);
        assert_eq!(c.devices[0].state.as_ref().unwrap().position, 60.0);
        assert_eq!(c.devices[0].sampled_at, t1);
    }

    #[test]
    fn la_cola_exige_dispositivo_vivo_y_revision_actual() {
        let now = Instant::now();
        let mut c = ConnectState::default();
        c.apply_devices(vec![device("a", 1, 0.0, true, "r1")], None, now);
        c.select(Some("a"));
        let q = vec![Track { id: "x:1".into(), ..Default::default() }];
        c.apply_queue("a".into(), "vieja".into(), q.clone());
        assert!(c.selected_queue().is_none());
        c.apply_queue("otro".into(), "r1".into(), q.clone());
        assert!(c.selected_queue().is_none());
        c.apply_queue("a".into(), "r1".into(), q.clone());
        assert_eq!(c.selected_queue().unwrap().len(), 1);
        // Cambia la revisión: la copia deja de ser válida hasta recibir la nueva.
        c.apply_devices(vec![device("a", 2, 0.0, true, "r2")], None, now);
        assert!(c.selected_queue().is_none());
    }

    #[test]
    fn la_seleccion_sobrevive_a_la_reconexion_con_otro_id() {
        let now = Instant::now();
        let mut c = ConnectState::default();
        c.apply_devices(vec![device("a", 1, 0.0, true, "r")], None, now);
        c.select(Some("a"));
        c.disconnected();
        assert_eq!(c.selected.as_deref(), Some("a"));
        assert!(c.selected_device().is_none());
        let mut nuevo = device("b", 1, 0.0, true, "r");
        nuevo.instance_id = Some("inst-a".into());
        c.apply_devices(vec![nuevo], None, now);
        assert_eq!(c.selected.as_deref(), Some("b"));
        assert_eq!(c.selected_device().unwrap().id, "b");
    }

    #[test]
    fn perder_el_dispositivo_no_cambia_la_salida() {
        let now = Instant::now();
        let mut c = ConnectState::default();
        c.apply_devices(vec![device("a", 1, 0.0, true, "r")], None, now);
        c.select(Some("a"));
        c.apply_devices(vec![], None, now);
        assert_eq!(c.selected.as_deref(), Some("a"));
        assert_eq!(c.selected_name.as_deref(), Some("Móvil a"));
        c.select(None);
        assert!(c.selected.is_none());
    }

    #[test]
    fn los_metadatos_enviados_son_los_del_contrato() {
        let t = Track { id: "x:1".into(), title: "T".into(), provider: Some("x".into()), track: Some(3), ..Default::default() };
        let v = track_json(&t);
        assert_eq!(v["id"], "x:1");
        assert!(v.get("provider").is_none());
        assert!(v.get("track").is_none());
    }

    #[test]
    fn repeticion_remota() {
        let mut d = device("a", 1, 0.0, true, "r");
        assert_eq!(d.state.as_ref().unwrap().repeat_mode(), Repeat::Off);
        d.state.as_mut().unwrap().repeat = Some("one".into());
        assert_eq!(d.state.as_ref().unwrap().repeat_mode(), Repeat::One);
    }
}
