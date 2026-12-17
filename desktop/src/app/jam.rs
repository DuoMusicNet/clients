//! Server-authoritative clock, shared queue and party controls for the desktop player.
use super::{App, Duration, MediaEvent, Message, Queue, Repeat, Task, Track, connect, unix_now_ms};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Clone)]
pub enum Action {
    Open,
    Input(String),
    Join,
    Create(bool),
    Copy,
    Send(&'static str, Value),
    Beat,
    Latency(i32),
    End(String, u64),
    Start(String, u64),
}
#[derive(Clone, Deserialize)]
pub struct Member {
    pub id: String,
    pub username: String,
    pub device: String,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Room {
    pub room_id: String,
    #[serde(rename = "self")]
    pub me: String,
    pub host: String,
    pub speaker: String,
    pub mode: String,
    pub open_controls: bool,
    pub members: Vec<Member>,
    pub code: Option<String>,
    reconnect: Option<String>,
    pub playing: bool,
    position: f64,
    start_at: i64,
    pub revision: u64,
    playlist: u64,
    epoch: u64,
    index: usize,
    repeat: String,
    shuffle: bool,
    pub reconnecting: bool,
}
impl Room {
    pub fn owner(&self) -> bool {
        self.me == self.host
    }
    pub fn audible(&self) -> bool {
        self.mode == "together" || self.me == self.speaker
    }
    pub fn controls(&self) -> bool {
        self.owner() || self.open_controls
    }
    fn advance(&self, ms: i32) -> i64 {
        if self.mode == "together" {
            i64::from(ms.clamp(-500, 500))
        } else {
            0
        }
    }
    fn target(&self, now: i64, duration: f64) -> f64 {
        let elapsed = if self.playing {
            now.saturating_sub(self.start_at).max(0) as f64 / 1000.
        } else {
            0.
        };
        (self.position + elapsed).clamp(0., if duration > 0. { duration } else { 86400. })
    }
}

#[derive(Default)]
pub struct State {
    pub available: bool,
    pub room: Option<Room>,
    pub code: String,
    pub panel: bool,
    pub ending: bool,
    pub empty: bool,
    pub pending: bool,
    rejoin: Option<Value>,
    invite: Option<String>,
    ping: i64,
    pub rtt: Option<i64>,
    samples: Vec<(i64, i64, i64)>,
    last_seek: i64,
}

fn normalize(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .take(13)
        .collect()
}
fn wire(items: &[Track], index: usize) -> (Vec<Value>, usize) {
    let from = index.saturating_sub(80);
    (
        items
            .iter()
            .skip(from)
            .take(500)
            .map(connect::track_json)
            .collect(),
        index - from,
    )
}

impl App {
    pub(super) fn jam_action(&mut self, action: Action) -> Task<Message> {
        match action {
            Action::Open => {
                self.jam.panel = !self.jam.panel;
                self.devices_open = true;
                self.jam.ending = false;
                Task::none()
            }
            Action::Input(code) => {
                self.jam.code = normalize(&code);
                Task::none()
            }
            Action::Join => {
                let code = self.jam.code.clone();
                if code.len() != 12 || !code.bytes().all(|c| c.is_ascii_hexdigit()) {
                    return self.toast("Revisa los 12 caracteres de la sala.");
                }
                self.jam.invite = Some(code.clone());
                self.jam_send("join", json!({"code":code}))
            }
            Action::Create(both) => {
                let (queue, index) = if self.jam.empty {
                    (vec![], 0)
                } else {
                    wire(&self.queue.items, self.queue.index.unwrap_or(0))
                };
                self.jam_send("create",json!({"mode":if both{"together"}else{"speaker"},"openControls":false,
                    "index":index,"playing":self.is_playing()&&!queue.is_empty(),"position":if queue.is_empty(){0.}else{self.position},
                    "queue":queue,"shuffle":self.queue.shuffle,"repeat":match self.queue.repeat{Repeat::All=>"all",Repeat::One=>"one",Repeat::Off=>"off"}}))
            }
            Action::Send("confirm", _) => {
                self.jam.ending = !self.jam.ending;
                Task::none()
            }
            Action::Send("empty", _) => {
                self.jam.empty = !self.jam.empty;
                Task::none()
            }
            Action::Send(action, fields) => self.jam_send(action, fields),
            Action::Copy => self
                .jam
                .room
                .as_ref()
                .and_then(|r| r.code.clone())
                .map(iced::clipboard::write)
                .unwrap_or_default(),
            Action::Beat => self.jam_beat(),
            Action::Latency(ms) => {
                self.settings.jam_latency_ms = ms.clamp(-500, 500);
                crate::store::save_settings(&self.settings);
                if let Some(r) = &self.jam.room
                    && r.mode == "together"
                    && r.playing
                    && self.engine_loaded
                {
                    let target = r.target(
                        unix_now_ms() + self.connect.server_offset_ms + r.advance(ms),
                        self.duration,
                    );
                    self.engine.seek(target);
                    self.position = target;
                    self.jam.last_seek = unix_now_ms();
                }
                Task::none()
            }
            Action::End(id, epoch) => {
                if self.jam.room.as_ref().is_some_and(|r| {
                    r.room_id == id && r.epoch == epoch && r.speaker == r.me && r.playing
                }) {
                    return self.jam_send("ended", json!({}));
                }
                Task::none()
            }
            Action::Start(id, epoch) => {
                let Some(r) = &self.jam.room else {
                    return Task::none();
                };
                if r.room_id != id || r.epoch != epoch || !r.playing || !r.audible() {
                    return Task::none();
                }
                let position = r.target(
                    unix_now_ms()
                        + self.connect.server_offset_ms
                        + r.advance(self.settings.jam_latency_ms),
                    self.duration,
                );
                if self.engine_loaded {
                    if (self.position - position).abs() > 0.10 {
                        self.engine.seek(position);
                        self.position = position;
                    }
                    self.paused = false;
                    self.engine.set_paused(false);
                    self.push_media_state();
                    self.publish_local_state(true);
                    Task::none()
                } else {
                    self.play_current(position, false)
                }
            }
        }
    }

    fn jam_send(&mut self, action: &str, mut fields: Value) -> Task<Message> {
        if self.connect.selected.is_some() {
            return self.toast("Selecciona Este equipo para entrar en una Jam.");
        }
        if !self.jam.available {
            return self.toast("Se ha perdido la conexión de la sala.");
        }
        if let Some(r) = &self.jam.room {
            if !r.controls() && !matches!(action, "append" | "ended" | "clock" | "sync" | "leave") {
                return self
                    .toast("El anfitrión controla la reproducción. Puedes añadir canciones.");
            }
            fields["roomId"] = json!(r.room_id);
            fields["playlist"] = json!(r.playlist);
            fields["epoch"] = json!(r.epoch);
        }
        fields["type"] = json!("jam");
        fields["action"] = json!(action);
        let text = fields.to_string();
        if text.len() > 900000 {
            return self.toast("La selección es demasiado grande para la sala.");
        }
        if self
            .conn_tx
            .as_ref()
            .is_none_or(|tx| tx.send(text).is_err())
        {
            return self.toast("No se pudo conectar con la sala.");
        }
        if matches!(action, "create" | "join" | "rejoin") {
            self.jam.pending = true;
            self.jam.ping = unix_now_ms();
        }
        Task::none()
    }
    pub(super) fn jam_hello(&mut self, enabled: bool) -> Task<Message> {
        self.jam.available = enabled;
        self.jam.samples.clear();
        self.jam.rtt = None;
        if enabled {
            if let Some(fields) = self.jam.rejoin.clone() {
                return self.jam_send("rejoin", fields);
            }
            if let Some(code) = self.jam.invite.clone() {
                return self.jam_send("join", json!({"code":code}));
            }
        }
        Task::none()
    }
    pub(super) fn jam_exit(&mut self, retry: bool) {
        if let Some(room) = self.jam.room.take() {
            if room.owner() && retry {
                self.jam.rejoin = Some(json!({"roomId":room.room_id,"reconnect":room.reconnect}));
            }
            self.stop_engine();
            self.queue = Queue::default();
            self.duration = 0.;
            self.position = 0.;
            self.devices_open = false;
            self.bump_local_rev();
            self.jam.panel = false;
        }
        if !retry {
            self.jam.invite = None;
            self.jam.rejoin = None;
            self.jam.code.clear()
        }
        self.jam.pending = false;
        self.jam.ending = false;
    }
    pub(super) fn jam_event(&mut self, mut message: Value) -> Task<Message> {
        if !self.jam.available {
            return Task::none();
        }
        let now = unix_now_ms();
        match message["event"].as_str() {
            Some("clock") => {
                if let (Some(t), Some(server)) =
                    (message["sent"].as_i64(), message["serverTime"].as_i64())
                {
                    let delay = now.saturating_sub(t);
                    if (0..=4000).contains(&delay) {
                        self.jam
                            .samples
                            .retain(|(at, _, _)| now.saturating_sub(*at) <= 45000);
                        if self.jam.samples.len() >= 9 {
                            self.jam.samples.remove(0);
                        }
                        self.jam
                            .samples
                            .push((now, delay, server.saturating_sub(t + delay / 2)));
                        let mut samples = self.jam.samples.clone();
                        samples.sort_by_key(|s| s.1);
                        let best = samples[0].1;
                        self.jam.rtt = Some(best);
                        let mut offsets = samples
                            .iter()
                            .take(3)
                            .filter(|s| s.1 <= best + (best / 2).max(25))
                            .map(|s| s.2)
                            .collect::<Vec<_>>();
                        offsets.sort_unstable();
                        self.connect.server_offset_ms =
                            offsets[(offsets.len() - 1) / 2].midpoint(offsets[offsets.len() / 2]);
                    }
                }
                return Task::none();
            }
            Some("left") => {
                self.jam_exit(false);
                return self.toast("Has salido de la Jam.");
            }
            Some("error") => {
                self.jam.pending = false;
                if self.jam.room.is_none() {
                    self.jam.invite = None;
                    self.jam.rejoin = None
                }
                return self.toast(match message["error"].as_str() {
                    Some("JAM_SOURCE") => "Todos necesitan acceso a las canciones de la cola.",
                    Some("JAM_NOT_FOUND") => "Código incorrecto o sala cerrada.",
                    Some("JAM_OTHER_OUTPUT") => "Pasa la música a este equipo en Connect.",
                    Some("JAM_ALREADY_JOINED") => "Tu cuenta ya participa en una Jam.",
                    Some("JAM_CHANGED") => "La cola ha cambiado. Vuelve a intentarlo.",
                    _ => "No se pudo completar esa acción en la Jam.",
                });
            }
            Some("room") => {}
            _ => return Task::none(),
        }
        let items = message.get_mut("queue").map(Value::take);
        let Ok(next) = serde_json::from_value::<Room>(message) else {
            return Task::none();
        };
        let old = self.jam.room.as_ref();
        if old.is_some_and(|r| r.room_id != next.room_id || r.revision > next.revision) {
            return Task::none();
        }
        let fresh = old.is_none();
        let change = old.is_none_or(|r| {
            r.epoch != next.epoch || r.index != next.index || r.audible() != next.audible()
        });
        let previous = self.queue.current().map(|t| t.id.clone());
        let now = now + self.connect.server_offset_ms + next.advance(self.settings.jam_latency_ms);
        if let Some(items) = items {
            let Ok(tracks) = serde_json::from_value::<Vec<Track>>(items) else {
                return Task::none();
            };
            if tracks.len() > 500 || (!tracks.is_empty() && next.index >= tracks.len()) {
                return Task::none();
            }
            self.queue.shuffle = false;
            self.queue.set(tracks, next.index);
            self.bump_local_rev();
        } else if old.is_none_or(|r| r.playlist != next.playlist) {
            return Task::none();
        }
        self.queue.index = (!self.queue.items.is_empty()).then_some(next.index);
        self.queue.shuffle = next.shuffle;
        self.queue.repeat = match next.repeat.as_str() {
            "one" => Repeat::One,
            "all" => Repeat::All,
            _ => Repeat::Off,
        };
        if fresh {
            self.jam.panel = true;
            self.devices_open = true;
            self.menu = None;
            self.ai_session = None;
            self.jam.ping = 0;
            self.connect.select(None);
            self.engine.preload(None);
            self.preloaded = None;
        }
        if next.owner() {
            self.jam.invite = None;
            self.jam.rejoin = None
        }
        self.jam.code.clear();
        self.jam.pending = false;
        let different = previous.as_deref() != self.queue.current().map(|t| t.id.as_str());
        self.jam.room = Some(next.clone());
        if !change && !different {
            self.publish_local_state(true);
            return Task::none();
        }
        self.scrub = None;
        self.jam.last_seek = 0;
        if different || !next.audible() {
            self.stop_engine()
        }
        let Some(t) = self.queue.current().cloned() else {
            return Task::none();
        };
        self.duration = t.duration_secs();
        self.position = next.target(now, self.duration);
        if !next.audible() {
            self.paused = true;
            self.info = Default::default();
            self.publish_local_state(true);
            return self.load_lyrics(&t);
        }
        if self.engine_loaded {
            self.paused = true;
            self.engine.set_paused(true);
            if !next.playing {
                self.engine.seek(self.position)
            }
        }
        if !next.playing {
            self.publish_local_state(true);
            return self.load_lyrics(&t);
        }
        let delay = next.start_at.saturating_sub(now).clamp(0, 1600) as u64;
        Task::perform(
            tokio::time::sleep(Duration::from_millis(delay)),
            move |_| Message::Jam(Action::Start(next.room_id.clone(), next.epoch)),
        )
    }

    fn jam_beat(&mut self) -> Task<Message> {
        let now = unix_now_ms();
        if self.jam.pending && now - self.jam.ping > 10000 {
            self.jam.pending = false;
            return self.toast("El servidor no ha respondido.");
        }
        let Some(r) = &self.jam.room else {
            return Task::none();
        };
        let target = r.target(
            now + self.connect.server_offset_ms + r.advance(self.settings.jam_latency_ms),
            self.duration,
        );
        if !r.audible() {
            self.position = target
        } else if r.playing
            && !self.paused
            && !self.buffering
            && now - self.jam.last_seek > 1800
            && let Some((token, pos)) = self.engine.clock()
            && self.current_token.as_ref() == Some(&token)
            && (pos - target).abs() > 0.36
        {
            self.jam.last_seek = now;
            self.engine.seek(target);
            self.position = target;
        }
        if now - self.jam.ping
            > if self.jam.samples.len() < 3 {
                300
            } else {
                10000
            }
        {
            self.jam.ping = now;
            return self.jam_send("clock", json!({"sent":now}));
        }
        Task::none()
    }
    pub(super) fn jam_select(
        &mut self,
        tracks: Vec<Track>,
        i: usize,
        shuffle: bool,
    ) -> Task<Message> {
        let Some(r) = &self.jam.room else {
            return Task::none();
        };
        let Some(t) = tracks.get(i) else {
            return Task::none();
        };
        if !r.controls() {
            return self.jam_send("append", json!({"track":connect::track_json(t)}));
        }
        let (queue, index) = wire(&tracks, i);
        self.jam_send(
            "replace",
            json!({"queue":queue,"index":index,"shuffle":shuffle}),
        )
    }
    pub(super) fn jam_ended(&mut self) -> Task<Message> {
        self.paused = true;
        self.engine_loaded = false;
        self.current_token = None;
        if let Some(r) = &self.jam.room
            && r.speaker == r.me
        {
            let wait = r.advance(self.settings.jam_latency_ms).max(0) as u64;
            let (id, epoch) = (r.room_id.clone(), r.epoch);
            return Task::perform(tokio::time::sleep(Duration::from_millis(wait)), move |_| {
                Message::Jam(Action::End(id.clone(), epoch))
            });
        }
        Task::none()
    }
    pub(super) fn jam_intercept(&mut self, message: &Message) -> Option<Task<Message>> {
        let r = self.jam.room.as_ref()?;
        let (action, fields) = match message {
            Message::TogglePlay => (if r.playing { "pause" } else { "play" }, json!({})),
            Message::Media(MediaEvent::Pause | MediaEvent::Stop) => {
                (if r.controls() { "pause" } else { "leave" }, json!({}))
            }
            Message::Media(MediaEvent::Play) => ("play", json!({})),
            Message::Next => ("next", json!({})),
            Message::Previous => ("previous", json!({})),
            Message::ScrubEnd => ("seek", json!({"position":self.scrub.take()?})),
            Message::SeekTo(t) => ("seek", json!({"position":t})),
            Message::PlayNextAt(list, i) | Message::EnqueueAt(list, i) => {
                let next = r.controls() && matches!(message, Message::PlayNextAt(..));
                let track = self.list_track(*list, *i)?;
                self.menu = None;
                (
                    if next { "nextUp" } else { "append" },
                    json!({"track":connect::track_json(&track)}),
                )
            }
            Message::ToggleShuffle => ("shuffle", json!({})),
            Message::CycleRepeat => ("repeat", json!({})),
            Message::QueueClearUpcoming => ("clear", json!({})),
            Message::QueueJump(i) => ("jump", json!({"from":i})),
            Message::QueueMove(i, j) => ("move", json!({"from":i,"to":j})),
            Message::QueueRemove(i) => ("remove", json!({"from":i})),
            Message::SelectDevice(_) | Message::TransferHere => {
                return Some(self.toast("Sal de la Jam para cambiar de dispositivo en Connect."));
            }
            Message::RetryPlayback if !r.audible() || !r.playing => return Some(Task::none()),
            _ => return None,
        };
        Some(self.jam_send(action, fields))
    }
}
