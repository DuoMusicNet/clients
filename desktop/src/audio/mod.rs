//! Motor de audio. Tres piezas:
//!
//! * el hilo de **control** posee la salida (`cpal::Stream` no es `Send`), atiende
//!   órdenes y emite eventos a partir del reloj real;
//! * un hilo **decodificador** por sesión: lee, decodifica y llena el anillo, y encadena
//!   la siguiente canción sin cortes;
//! * el **callback** del dispositivo, que solo consume del anillo.

mod dsp;
pub mod output;
pub mod source;

use dsp::{Rate, map_channels};
use output::Shared;
use source::{AudioHeaders, HttpSource, SourceProbe};
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
use symphonia::core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::common::Tier;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, Timestamp};
use tokio::sync::mpsc::UnboundedSender;

#[derive(Debug, Clone, PartialEq)]
pub enum LoadError {
    Unauthorized,
    NotFound,
    Unsupported,
    Network,
    NoDevice,
    Cancelled,
    Other(String),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            LoadError::Unauthorized => "La sesión ha caducado",
            LoadError::NotFound => "Esta canción ya no está disponible",
            LoadError::Unsupported => "Formato de audio no compatible",
            LoadError::Network => "Se ha perdido la conexión con el servidor",
            LoadError::NoDevice => "No hay ninguna salida de audio disponible",
            LoadError::Cancelled => "Cancelado",
            LoadError::Other(s) => s,
        })
    }
}

/// Canción a reproducir. `fallback_url` se usa si el dispositivo no puede decodificar la principal.
#[derive(Debug, Clone)]
pub struct TrackRequest {
    pub token: String,
    pub url: String,
    pub fallback_url: Option<String>,
    pub auth: String,
    /// Copia descargada; si existe y se puede abrir, no se usa la red.
    pub local: Option<LocalFile>,
}

#[derive(Debug, Clone)]
pub struct LocalFile {
    pub path: std::path::PathBuf,
    pub codec: Option<String>,
    pub bitrate: Option<u32>,
    pub sample_rate: Option<u32>,
    pub duration: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct StreamInfo {
    pub codec: Option<String>,
    pub bitrate: Option<u32>,
    pub sample_rate: Option<u32>,
    pub bits: Option<u32>,
    /// Duración real informada por el servidor o el contenedor.
    pub duration: Option<f64>,
    /// Audio espacial (Dolby Atmos) entregado por el servidor.
    pub spatial: bool,
}

#[derive(Debug, Clone)]
pub enum Event {
    /// Empieza a sonar `token`. Puede ser la canción pedida o la encadenada.
    Started { token: String },
    Info { token: String, info: StreamInfo },
    /// Se acabó la última canción preparada.
    Ended { token: String },
    Buffering(bool),
    Error { token: String, error: LoadError },
    DeviceChanged(String),
}

enum Command {
    Play { request: TrackRequest, start: f64, paused: bool },
    Preload(Option<TrackRequest>),
    Seek(f64),
    Stop,
}

/// Órdenes del control al decodificador.
enum DecoderCmd {
    Seek(f64),
    Preload(Option<TrackRequest>),
}

#[derive(Clone)]
pub struct Engine {
    tx: Sender<Command>,
    shared: Arc<Shared>,
}

impl Engine {
    pub fn start(events: UnboundedSender<Event>) -> Engine {
        let (tx, rx) = mpsc::channel();
        let shared = Shared::new();
        let s = shared.clone();
        std::thread::Builder::new()
            .name("audio-control".into())
            .spawn(move || control_loop(rx, s, events))
            .expect("hilo de audio");
        Engine { tx, shared }
    }

    pub fn play(&self, request: TrackRequest, start: f64, paused: bool) {
        self.shared.paused.store(paused, Ordering::Relaxed);
        let _ = self.tx.send(Command::Play { request, start, paused });
    }
    pub fn preload(&self, request: Option<TrackRequest>) {
        let _ = self.tx.send(Command::Preload(request));
    }
    pub fn seek(&self, secs: f64) {
        let _ = self.tx.send(Command::Seek(secs));
    }
    pub fn stop(&self) {
        let _ = self.tx.send(Command::Stop);
    }
    pub fn set_paused(&self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Relaxed);
    }
    pub fn set_volume(&self, v: f32) {
        // El arnés de pruebas nunca debe sonar.
        let v = if cfg!(feature = "e2e") { 0.0 } else { v };
        self.shared.set_volume(v);
    }
    /// Canción y posición que suenan de verdad, leídas del reloj del dispositivo.
    pub fn clock(&self) -> Option<(String, f64)> {
        self.shared.clock()
    }
}

struct Session {
    cancelled: Arc<AtomicBool>,
    tx: Sender<DecoderCmd>,
    token: Arc<Mutex<String>>,
    finished: Arc<AtomicBool>,
    probe: Arc<Mutex<Option<SourceProbe>>>,
}

fn control_loop(rx: Receiver<Command>, shared: Arc<Shared>, events: UnboundedSender<Event>) {
    let mut out = None;
    let mut device_name: Option<String> = None;
    let mut last_device_check = Instant::now() - Duration::from_secs(10);
    let mut session: Option<Session> = None;
    let mut playing_token: Option<String> = None;
    let mut ended_sent = false;
    let mut last_played = 0u64;
    let mut last_progress = Instant::now();
    let mut buffering = false;

    loop {
        // La salida se abre al primer uso y se reabre si falla o cambia el dispositivo.
        let failed = out.as_ref().is_some_and(|o: &output::Output| o.failed.load(Ordering::Relaxed));
        if failed || (out.is_some() && last_device_check.elapsed() > Duration::from_secs(2)) {
            last_device_check = Instant::now();
            let now = output::default_device_name();
            if failed || (now.is_some() && now != device_name) {
                out = None;
                if let Some(o) = open_output(&shared, &mut device_name, &events) {
                    out = Some(o);
                    // La frecuencia puede haber cambiado: recoloca el decodificador donde estaba.
                    if let (Some(s), Some((_, pos))) = (&session, shared.clock()) {
                        let _ = s.tx.send(DecoderCmd::Seek(pos));
                    }
                }
            }
        }

        match rx.recv_timeout(Duration::from_millis(40)) {
            Ok(Command::Play { request, start, paused }) => {
                if let Some(s) = session.take() {
                    s.cancelled.store(true, Ordering::Relaxed);
                }
                if out.is_none() {
                    out = open_output(&shared, &mut device_name, &events);
                    last_device_check = Instant::now();
                }
                shared.paused.store(paused, Ordering::Relaxed);
                shared.flush(&request.token, start);
                ended_sent = false;
                playing_token = None;
                if out.is_none() {
                    let _ = events.send(Event::Error { token: request.token, error: LoadError::NoDevice });
                    continue;
                }
                session = Some(spawn_decoder(request, start, shared.clone(), events.clone()));
                last_progress = Instant::now();
                last_played = 0;
                set_buffering(&mut buffering, true, &events);
            }
            Ok(Command::Preload(req)) => {
                if let Some(s) = &session {
                    let _ = s.tx.send(DecoderCmd::Preload(req));
                }
            }
            Ok(Command::Seek(t)) => {
                if let Some(s) = &session {
                    ended_sent = false;
                    let _ = s.tx.send(DecoderCmd::Seek(t.max(0.0)));
                    last_progress = Instant::now();
                }
            }
            Ok(Command::Stop) => {
                if let Some(s) = session.take() {
                    s.cancelled.store(true, Ordering::Relaxed);
                }
                shared.flush("", 0.0);
                shared.clear_clock();
                playing_token = None;
                set_buffering(&mut buffering, false, &events);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }

        // Eventos que dependen de lo que suena de verdad.
        let Some(s) = &session else { continue };
        if let Some((token, _)) = shared.clock()
            && !token.is_empty()
            && playing_token.as_deref() != Some(&token)
            && shared.played.load(Ordering::Relaxed) > 0
        {
            playing_token = Some(token.clone());
            let _ = events.send(Event::Started { token });
            set_buffering(&mut buffering, false, &events);
        }

        let played = shared.played.load(Ordering::Relaxed);
        if played != last_played {
            last_played = played;
            last_progress = Instant::now();
            set_buffering(&mut buffering, false, &events);
        }
        let finished = s.finished.load(Ordering::Relaxed);
        if finished && shared.drained() && !ended_sent {
            ended_sent = true;
            let token = s.token.lock().map(|t| t.clone()).unwrap_or_default();
            let _ = events.send(Event::Ended { token });
        }
        // Sin avanzar, sin pausa y sin terminar: el reproductor está esperando datos.
        let starving = !shared.paused.load(Ordering::Relaxed)
            && !finished
            && last_progress.elapsed() > Duration::from_millis(350);
        let waiting = s.probe.lock().ok().and_then(|p| p.as_ref().map(|p| p.is_waiting())).unwrap_or(false);
        if starving && waiting {
            set_buffering(&mut buffering, true, &events);
        }
    }
}

fn set_buffering(state: &mut bool, value: bool, events: &UnboundedSender<Event>) {
    if *state != value {
        *state = value;
        let _ = events.send(Event::Buffering(value));
    }
}

fn open_output(
    shared: &Arc<Shared>,
    name: &mut Option<String>,
    events: &UnboundedSender<Event>,
) -> Option<output::Output> {
    match output::open(shared.clone()) {
        Ok(o) => {
            if name.as_deref() != Some(&o.format.name) {
                let _ = events.send(Event::DeviceChanged(o.format.name.clone()));
            }
            *name = Some(o.format.name.clone());
            log::info!("salida: {} {} Hz, {} canales", o.format.name, o.format.rate, o.format.channels);
            Some(o)
        }
        Err(e) => {
            log::warn!("no se puede abrir la salida: {e}");
            None
        }
    }
}

fn spawn_decoder(
    request: TrackRequest,
    start: f64,
    shared: Arc<Shared>,
    events: UnboundedSender<Event>,
) -> Session {
    let cancelled = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    let token = Arc::new(Mutex::new(request.token.clone()));
    let probe = Arc::new(Mutex::new(None));
    let (tx, rx) = mpsc::channel();
    let d = Decoder {
        shared,
        events,
        cancelled: cancelled.clone(),
        finished: finished.clone(),
        token: token.clone(),
        probe: probe.clone(),
        rx,
        next: None,
        mapped: Vec::new(),
        scratch: Vec::new(),
    };
    std::thread::Builder::new()
        .name("audio-decode".into())
        .spawn(move || d.run(request, start))
        .expect("hilo de decodificación");
    Session { cancelled, tx, token, finished, probe }
}

struct Opened {
    token: String,
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    info: StreamInfo,
    /// `None` al leer de disco: ahí no hay que esperar a la red.
    probe: Option<SourceProbe>,
}

fn open_track(req: &TrackRequest, cancel: &AtomicBool) -> Result<Opened, LoadError> {
    if let Some(local) = &req.local {
        match open_file(&req.token, local) {
            Ok(o) => return Ok(o),
            Err(e) => log::warn!("{}: la copia local no se puede abrir ({e}); se usa la red", req.token),
        }
    }
    match open_url(&req.token, &req.url, &req.auth, cancel) {
        Err(LoadError::Unsupported) => match &req.fallback_url {
            Some(url) => {
                log::info!("{}: original no decodificable, se pide una versión convertida", req.token);
                open_url(&req.token, url, &req.auth, cancel)
            }
            None => Err(LoadError::Unsupported),
        },
        other => other,
    }
}

static CODECS: LazyLock<CodecRegistry> = LazyLock::new(|| {
    let mut registry = CodecRegistry::new();
    symphonia::default::register_enabled_codecs(&mut registry);
    registry.register_audio_decoder_at_tier::<symphonia_opus::OpusDecoder>(Tier::Fallback);
    registry
});

/// `symphonia-format-isomp4 0.6.1` copia el átomo `dOps` (big-endian, versión 0) tras
/// `OpusHead` sin convertir a little-endian (RFC 7845, versión 1). Lo normalizamos aquí
/// para que el decodificador de Opus reciba `pre_skip` y `output_gain` correctos.
fn normalize_opus_params(params: &AudioCodecParameters) -> AudioCodecParameters {
    let mut out = params.clone();
    if out.codec != CODEC_ID_OPUS {
        return out;
    }
    if let Some(extra) = out.extra_data.as_deref()
        && extra.len() >= 19
        && &extra[..8] == b"OpusHead"
        && extra[8] == 0
    {
        let mut fixed = extra.to_vec();
        fixed[8] = 1;
        let pre_skip = u16::from_be_bytes([extra[10], extra[11]]);
        fixed[10..12].copy_from_slice(&pre_skip.to_le_bytes());
        let input_rate = u32::from_be_bytes([extra[12], extra[13], extra[14], extra[15]]);
        fixed[12..16].copy_from_slice(&input_rate.to_le_bytes());
        let gain = i16::from_be_bytes([extra[16], extra[17]]);
        fixed[16..18].copy_from_slice(&gain.to_le_bytes());
        out.extra_data = Some(fixed.into_boxed_slice());
        if out.sample_rate.is_none_or(|r| !matches!(r, 8000 | 12000 | 16000 | 24000 | 48000)) {
            out.sample_rate = Some(48_000);
        }
    }
    out
}

fn hint_for(headers: &AudioHeaders) -> Hint {
    let mut hint = Hint::new();
    if let Some(ct) = &headers.content_type {
        let mime = ct.split(';').next().unwrap_or(ct).trim();
        hint.mime_type(mime);
        if mime.eq_ignore_ascii_case("audio/mp4") {
            hint.with_extension("m4a");
        }
    }
    hint
}

fn open_url(token: &str, url: &str, auth: &str, cancel: &AtomicBool) -> Result<Opened, LoadError> {
    let (source, headers) = HttpSource::open(url, auth, cancel)?;
    let probe = source.probe_handle();
    open_reader(token, Box::new(source), &headers, Some(probe))
}

fn open_file(token: &str, local: &LocalFile) -> Result<Opened, LoadError> {
    let file = std::fs::File::open(&local.path).map_err(|e| LoadError::Other(e.to_string()))?;
    let headers = AudioHeaders {
        codec: local.codec.clone(),
        bitrate: local.bitrate,
        sample_rate: local.sample_rate,
        duration: local.duration,
        content_type: None,
        spatial: false,
    };
    open_reader(token, Box::new(file), &headers, None)
}

/// Comprueba que este equipo sabe decodificar el archivo, sin reproducirlo.
pub fn can_decode(path: &std::path::Path) -> bool {
    let Ok(file) = std::fs::File::open(path) else { return false };
    open_reader("comprobación", Box::new(file), &AudioHeaders::default(), None).is_ok()
}

/// Reemplaza un tramo concreto de bytes en un `MediaSource` sin alterar longitudes ni offsets.
struct PatchedSource {
    inner: Box<dyn symphonia::core::io::MediaSource>,
    pos: u64,
    patch_start: u64,
    patch: Vec<u8>,
}

impl Read for PatchedSource {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(out)?;
        let r_start = self.pos;
        let r_end = r_start + n as u64;
        self.pos = r_end;
        let p_end = self.patch_start + self.patch.len() as u64;
        let ov_start = r_start.max(self.patch_start);
        let ov_end = r_end.min(p_end);
        if ov_start < ov_end {
            let dst = (ov_start - r_start) as usize;
            let src = (ov_start - self.patch_start) as usize;
            let len = (ov_end - ov_start) as usize;
            out[dst..dst + len].copy_from_slice(&self.patch[src..src + len]);
        }
        Ok(n)
    }
}

impl Seek for PatchedSource {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        self.pos = self.inner.seek(from)?;
        Ok(self.pos)
    }
}

impl symphonia::core::io::MediaSource for PatchedSource {
    fn is_seekable(&self) -> bool {
        self.inner.is_seekable()
    }
    fn byte_len(&self) -> Option<u64> {
        self.inner.byte_len()
    }
}

fn is_clear_audio_entry(fourcc: &[u8]) -> bool {
    matches!(
        fourcc,
        b"fLaC"
            | b"Opus"
            | b"mp4a"
            | b"alac"
            | b"ac-3"
            | b"ec-3"
            | b".mp3"
            | b"lpcm"
            | b"sowt"
            | b"twos"
            | b"in24"
            | b"in32"
            | b"fl32"
            | b"fl64"
            | b"ulaw"
            | b"alaw"
            | b"raw "
    )
}

/// Parchea en el sitio los átomos `stsd` dentro de `moov` que declaran más de una entrada
/// (p. ej. fMP4 de Amazon DASH con entrada clara + entrada cifrada descifrada por el core),
/// reduciendo `entry_count` a 1 y colocando delante la primera entrada de audio clara.
/// Conserva exactamente el tamaño del átomo para no desplazar ningún offset (`sidx`/`moof`).
fn patch_moov_stsd(buf: &mut [u8]) -> bool {
    let mut patched = false;
    patch_box_children(buf, &mut patched);
    patched
}

fn patch_box_children(buf: &mut [u8], patched: &mut bool) {
    let mut off = 0usize;
    while off + 8 <= buf.len() {
        let size = u32::from_be_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]) as usize;
        if size < 8 || off + size > buf.len() {
            break;
        }
        let kind = [buf[off + 4], buf[off + 5], buf[off + 6], buf[off + 7]];
        match &kind {
            b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" => {
                patch_box_children(&mut buf[off + 8..off + size], patched);
            }
            b"stsd" => {
                if patch_stsd_box(&mut buf[off..off + size]) {
                    *patched = true;
                }
            }
            _ => {}
        }
        off += size;
    }
}

fn patch_stsd_box(stsd: &mut [u8]) -> bool {
    if stsd.len() < 16 {
        return false;
    }
    let count = u32::from_be_bytes([stsd[12], stsd[13], stsd[14], stsd[15]]);
    if count <= 1 {
        return false;
    }
    // Recorre las entradas hijas para encontrar la primera entrada de audio clara.
    let entries_slice = &stsd[16..];
    let mut entries: Vec<(usize, usize, [u8; 4])> = Vec::new();
    let mut off = 0usize;
    for _ in 0..count {
        if off + 8 > entries_slice.len() {
            break;
        }
        let sz = u32::from_be_bytes([
            entries_slice[off],
            entries_slice[off + 1],
            entries_slice[off + 2],
            entries_slice[off + 3],
        ]) as usize;
        if sz < 8 || off + sz > entries_slice.len() {
            break;
        }
        let fourcc = [
            entries_slice[off + 4],
            entries_slice[off + 5],
            entries_slice[off + 6],
            entries_slice[off + 7],
        ];
        entries.push((off, off + sz, fourcc));
        off += sz;
    }
    if entries.is_empty() {
        return false;
    }
    let best = entries.iter().position(|(_, _, f)| is_clear_audio_entry(f)).unwrap_or(0);
    if best > 0 {
        let mut reordered = Vec::with_capacity(entries_slice.len());
        let (bs, be, _) = entries[best];
        reordered.extend_from_slice(&entries_slice[bs..be]);
        for (idx, &(s, e, _)) in entries.iter().enumerate() {
            if idx != best {
                reordered.extend_from_slice(&entries_slice[s..e]);
            }
        }
        if off < entries_slice.len() {
            reordered.extend_from_slice(&entries_slice[off..]);
        }
        stsd[16..16 + reordered.len()].copy_from_slice(&reordered);
    }
    stsd[12..16].copy_from_slice(&1u32.to_be_bytes());
    true
}

fn read_exact_or_eof(src: &mut dyn Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut total = 0;
    while total < buf.len() {
        match src.read(&mut buf[total..])? {
            0 => break,
            n => total += n,
        }
    }
    Ok(total)
}

/// Si la fuente es un ISO MP4 cuyo `moov/…/stsd` trae varias entradas (p. ej. DASH CENC),
/// envuelve la fuente parcheando `stsd` en memoria para que `symphonia-format-isomp4` lo abra.
fn maybe_patch_mp4(
    mut source: Box<dyn symphonia::core::io::MediaSource>,
) -> Box<dyn symphonia::core::io::MediaSource> {
    const MAX_SCAN: u64 = 512 * 1024;
    const MAX_MOOV: usize = 512 * 1024;
    if !source.is_seekable() {
        return source;
    }
    let mut head = [0u8; 8];
    let ok = read_exact_or_eof(&mut *source, &mut head).ok() == Some(8) && &head[4..8] == b"ftyp";
    if !ok {
        let _ = source.seek(SeekFrom::Start(0));
        return source;
    }

    let mut pos = 0u64;
    let mut found: Option<(u64, Vec<u8>)> = None;
    let _ = source.seek(SeekFrom::Start(0));
    while pos < MAX_SCAN {
        let mut hdr = [0u8; 8];
        if read_exact_or_eof(&mut *source, &mut hdr).ok() != Some(8) {
            break;
        }
        let raw_size = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as u64;
        let kind = [hdr[4], hdr[5], hdr[6], hdr[7]];
        let size = if raw_size == 1 {
            let mut ext = [0u8; 8];
            if read_exact_or_eof(&mut *source, &mut ext).ok() != Some(8) {
                break;
            }
            u64::from_be_bytes(ext)
        } else {
            raw_size
        };
        if size < 8 {
            break;
        }
        if &kind == b"moov" {
            if raw_size >= 8 && (size as usize) <= MAX_MOOV {
                let mut moov = vec![0u8; size as usize];
                moov[..8].copy_from_slice(&hdr);
                if read_exact_or_eof(&mut *source, &mut moov[8..]).ok() == Some(moov.len() - 8)
                    && patch_moov_stsd(&mut moov)
                {
                    log::info!("isomp4: normalizado stsd multi-entrada ({} bytes de moov)", moov.len());
                    found = Some((pos, moov));
                }
            }
            break;
        }
        if &kind == b"moof" || &kind == b"mdat" {
            break;
        }
        pos = pos.saturating_add(size);
        if source.seek(SeekFrom::Start(pos)).is_err() {
            break;
        }
    }
    let _ = source.seek(SeekFrom::Start(0));
    match found {
        Some((patch_start, patch)) => Box::new(PatchedSource { inner: source, pos: 0, patch_start, patch }),
        None => source,
    }
}

fn open_reader(
    token: &str,
    source: Box<dyn symphonia::core::io::MediaSource>,
    headers: &AudioHeaders,
    probe: Option<SourceProbe>,
) -> Result<Opened, LoadError> {
    let source = maybe_patch_mp4(source);
    let mss = MediaSourceStream::new(source, Default::default());
    let format = symphonia::default::get_probe()
        .probe(&hint_for(headers), mss, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| match e {
            SymError::IoError(_) => LoadError::Network,
            other => {
                log::warn!(
                    "{token}: contenedor no reconocido (ct={:?}, codec={:?}): {other}",
                    headers.content_type,
                    headers.codec
                );
                LoadError::Unsupported
            }
        })?;
    let track = format.default_track(TrackType::Audio).ok_or_else(|| {
        log::warn!("{token}: sin pista de audio (ct={:?}, codec={:?})", headers.content_type, headers.codec);
        LoadError::Unsupported
    })?;
    let raw_params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or_else(|| {
        log::warn!("{token}: sin parámetros de audio (ct={:?}, codec={:?})", headers.content_type, headers.codec);
        LoadError::Unsupported
    })?;
    let params = normalize_opus_params(raw_params);
    let decoder = CODECS
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(|e| {
            log::warn!(
                "{token}: códec no soportado (id={:?}, ct={:?}, header_codec={:?}): {e}",
                params.codec,
                headers.content_type,
                headers.codec
            );
            LoadError::Unsupported
        })?;
    let track_id = track.id;
    let container_duration = match (track.time_base, track.num_frames) {
        (Some(tb), Some(n)) => tb.calc_time(Timestamp::from(n as i64)).map(time_secs),
        _ => None,
    };
    let info = StreamInfo {
        codec: headers.codec.clone(),
        bitrate: headers.bitrate,
        sample_rate: headers.sample_rate.or(params.sample_rate),
        bits: params.bits_per_sample,
        duration: headers.duration.filter(|d| *d > 0.0).or(container_duration),
        spatial: headers.spatial,
    };
    Ok(Opened { token: token.to_string(), format, decoder, track_id, info, probe })
}

fn time_secs(t: Time) -> f64 {
    t.as_secs_f64()
}

type NextSlot = Arc<Mutex<Option<Result<Opened, LoadError>>>>;

struct PendingNext {
    slot: NextSlot,
    cancel: Arc<AtomicBool>,
    token: String,
}

impl Drop for PendingNext {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

struct Decoder {
    shared: Arc<Shared>,
    events: UnboundedSender<Event>,
    cancelled: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
    token: Arc<Mutex<String>>,
    probe: Arc<Mutex<Option<SourceProbe>>>,
    rx: Receiver<DecoderCmd>,
    next: Option<PendingNext>,
    mapped: Vec<f32>,
    scratch: Vec<f32>,
}

/// Lo que debe hacer el bucle tras atender las órdenes.
enum Flow {
    Continue,
    Seek(f64),
    Quit,
}

impl Decoder {
    fn run(mut self, request: TrackRequest, start: f64) {
        let mut cur = match open_track(&request, &self.cancelled) {
            Ok(o) => o,
            Err(error) => {
                if error != LoadError::Cancelled && !self.is_cancelled() {
                    let _ = self.events.send(Event::Error { token: request.token, error });
                }
                return;
            }
        };
        self.announce(&cur);
        let mut pending_seek = (start > 0.0).then_some(start);
        let mut rate = None;
        let mut skip_until = None;

        loop {
            if self.is_cancelled() {
                return;
            }
            match self.poll_commands() {
                Flow::Quit => return,
                Flow::Seek(t) => pending_seek = Some(t),
                Flow::Continue => {}
            }
            if let Some(t) = pending_seek.take() {
                self.finished.store(false, Ordering::Relaxed);
                self.shared.flush(&cur.token, t);
                if let Some(r) = &mut rate {
                    Rate::reset(r);
                }
                skip_until = self.seek_to(&mut cur, t);
            }

            let packet = match cur.format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => {
                    // Cola del filtro y encadenado con la siguiente.
                    if let Some(r) = &mut rate {
                        self.flush_rate(r);
                    }
                    match self.next_after_eof() {
                        Eof::Next(n) => {
                            cur = n;
                            rate = None;
                            skip_until = None;
                            self.shared.begin_segment(&cur.token);
                            self.announce(&cur);
                            continue;
                        }
                        Eof::Seek(t) => {
                            pending_seek = Some(t);
                            continue;
                        }
                        Eof::Quit => return,
                    }
                }
                Err(SymError::ResetRequired) => {
                    let _ = cur.decoder.reset();
                    continue;
                }
                Err(e) => {
                    if self.is_cancelled() {
                        return;
                    }
                    log::warn!("{}: error de lectura: {e}", cur.token);
                    let error = if matches!(e, SymError::IoError(_)) { LoadError::Network } else { LoadError::Unsupported };
                    let _ = self.events.send(Event::Error { token: cur.token.clone(), error });
                    return;
                }
            };
            if packet.track_id != cur.track_id {
                continue;
            }
            let pts = packet.pts;
            let trim_start = packet.trim_start.get() as usize;
            let trim_end = packet.trim_end.get() as usize;

            let audio = match cur.decoder.decode(&packet) {
                Ok(a) => a,
                Err(SymError::IoError(_)) | Err(SymError::DecodeError(_)) => continue,
                Err(e) => {
                    let _ = self.events.send(Event::Error {
                        token: cur.token.clone(),
                        error: LoadError::Other(e.to_string()),
                    });
                    return;
                }
            };
            let src_rate = audio.spec().rate();
            let src_ch = audio.spec().channels().count().max(1);
            let frames = audio.frames();
            self.scratch.resize(frames * src_ch, 0.0);
            audio.copy_to_slice_interleaved(&mut self.scratch);

            // Retardo y relleno del codificador: necesario para transiciones sin huecos.
            let mut begin = trim_start.min(frames);
            let mut end = frames.saturating_sub(trim_end).max(begin);
            // Salto preciso: descarta lo anterior al instante pedido.
            if let Some(required) = skip_until {
                if pts.get() + (end as i64) <= required {
                    continue;
                }
                let drop_frames = (required - pts.get()).max(0) as usize;
                begin = begin.max(drop_frames.min(end));
                skip_until = None;
            }
            if end > frames {
                end = frames;
            }
            if begin >= end {
                continue;
            }

            let dst_ch = self.shared.channels.load(Ordering::Relaxed).max(1) as usize;
            let dst_rate = self.shared.rate.load(Ordering::Relaxed).max(1);
            let rebuild = rate.as_ref().is_none_or(|r: &Rate| r.from != src_rate || r.to != dst_rate);
            if rebuild {
                match Rate::new(src_rate, dst_rate, dst_ch) {
                    Ok(r) => rate = Some(r),
                    Err(e) => {
                        let _ = self.events.send(Event::Error {
                            token: cur.token.clone(),
                            error: LoadError::Other(e),
                        });
                        return;
                    }
                }
            }
            let mut mapped = std::mem::take(&mut self.mapped);
            map_channels(&self.scratch[begin * src_ch..end * src_ch], src_ch, dst_ch, &mut mapped);
            let mut pending = None;
            let r = rate.as_mut().expect("remuestreador creado arriba");
            let this = &mut self;
            let keep_going = r.process(&mapped, &mut |block| match this.write_all(block) {
                Flow::Continue => true,
                Flow::Seek(t) => {
                    pending = Some(t);
                    false
                }
                Flow::Quit => false,
            });
            self.mapped = mapped;
            if !keep_going && pending.is_none() {
                return;
            }
            pending_seek = pending_seek.or(pending);
        }
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    fn announce(&self, cur: &Opened) {
        if let Ok(mut t) = self.token.lock() {
            *t = cur.token.clone();
        }
        if let Ok(mut p) = self.probe.lock() {
            *p = cur.probe.clone();
        }
        let _ = self.events.send(Event::Info { token: cur.token.clone(), info: cur.info.clone() });
    }

    /// Salta y devuelve la marca de tiempo exacta hasta la que hay que descartar audio.
    fn seek_to(&self, cur: &mut Opened, secs: f64) -> Option<i64> {
        let time = Time::try_from_secs_f64(secs.max(0.0))?;
        let to = SeekTo::Time { time, track_id: Some(cur.track_id) };
        match cur.format.seek(SeekMode::Accurate, to) {
            Ok(done) => {
                let _ = cur.decoder.reset();
                Some(done.required_ts.get())
            }
            Err(e) => {
                // Pasado el final o fuera de rango: deja que el bucle llegue al fin de pista.
                log::info!("{}: salto a {secs:.2}s no aplicado: {e}", cur.token);
                None
            }
        }
    }

    fn poll_commands(&mut self) -> Flow {
        let mut flow = Flow::Continue;
        loop {
            match self.rx.try_recv() {
                Ok(DecoderCmd::Seek(t)) => flow = Flow::Seek(t),
                Ok(DecoderCmd::Preload(req)) => self.set_next(req),
                Err(mpsc::TryRecvError::Empty) => return flow,
                Err(mpsc::TryRecvError::Disconnected) => return Flow::Quit,
            }
        }
    }

    fn set_next(&mut self, req: Option<TrackRequest>) {
        let Some(req) = req else {
            self.next = None;
            return;
        };
        if self.next.as_ref().is_some_and(|n| n.token == req.token) {
            return;
        }
        let slot: NextSlot = Arc::new(Mutex::new(None));
        let cancel = Arc::new(AtomicBool::new(false));
        let (s, c, t) = (slot.clone(), cancel.clone(), req.token.clone());
        let spawned = std::thread::Builder::new().name("audio-preload".into()).spawn(move || {
            let result = open_track(&req, &c);
            if let Ok(mut guard) = s.lock() {
                *guard = Some(result);
            }
        });
        self.next = spawned.is_ok().then_some(PendingNext { slot, cancel, token: t });
    }

    /// Escribe un bloque entero, esperando cuando el anillo está lleno.
    fn write_all(&mut self, mut data: &[f32]) -> Flow {
        while !data.is_empty() {
            if self.is_cancelled() {
                return Flow::Quit;
            }
            let n = self.shared.push(data, &self.cancelled);
            data = &data[n..];
            if !data.is_empty() {
                std::thread::sleep(Duration::from_millis(8));
                match self.poll_commands() {
                    Flow::Continue => {}
                    other => return other,
                }
            }
        }
        Flow::Continue
    }

    fn flush_rate(&mut self, r: &mut Rate) {
        let this = &mut *self;
        r.finish(&mut |block| matches!(this.write_all(block), Flow::Continue));
    }

    /// Fin de pista: encadena si hay siguiente preparada; si no, espera órdenes.
    fn next_after_eof(&mut self) -> Eof {
        loop {
            if self.is_cancelled() {
                return Eof::Quit;
            }
            match self.poll_commands() {
                Flow::Quit => return Eof::Quit,
                Flow::Seek(t) => return Eof::Seek(t),
                Flow::Continue => {}
            }
            if let Some(pending) = &self.next {
                let taken = pending.slot.lock().ok().and_then(|mut g| g.take());
                match taken {
                    Some(Ok(opened)) => {
                        // Evita que el `Drop` cancele una descarga que ya estamos usando.
                        let p = self.next.take().expect("comprobado arriba");
                        drop(p);
                        return Eof::Next(opened);
                    }
                    Some(Err(e)) => {
                        // La interfaz volverá a intentarlo con su flujo normal de errores.
                        log::info!("no se pudo preparar la siguiente: {e}");
                        self.next = None;
                    }
                    None => {
                        std::thread::sleep(Duration::from_millis(20));
                        continue;
                    }
                }
            }
            self.finished.store(true, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(30));
        }
    }
}

enum Eof {
    Next(Opened),
    Seek(f64),
    Quit,
}

#[cfg(test)]
mod tests {
    use super::*;
    use symphonia::core::packet::PacketRef;
    use symphonia::core::units::Duration as SymDuration;

    #[test]
    fn normaliza_dops_de_isomp4_a_opus_head_le() {
        // Cabecera producida por `symphonia-format-isomp4`: "OpusHead" + dOps (v0, big-endian).
        let mut dops = Vec::from(*b"OpusHead");
        dops.push(0); // versión dOps = 0
        dops.push(2); // estéreo
        dops.extend_from_slice(&312u16.to_be_bytes());
        dops.extend_from_slice(&48_000u32.to_be_bytes());
        dops.extend_from_slice(&(-256i16).to_be_bytes());
        dops.push(0); // family 0

        let mut params = AudioCodecParameters::new();
        params.for_codec(CODEC_ID_OPUS).with_extra_data(dops.into_boxed_slice());

        let fixed = normalize_opus_params(&params);
        let extra = fixed.extra_data.as_deref().unwrap();
        assert_eq!(extra[8], 1);
        assert_eq!(u16::from_le_bytes([extra[10], extra[11]]), 312);
        assert_eq!(u32::from_le_bytes([extra[12], extra[13], extra[14], extra[15]]), 48_000);
        assert_eq!(i16::from_le_bytes([extra[16], extra[17]]), -256);

        // Decodifica un paquete CELT FB estéreo de 20 ms (960 frames) con el registro real.
        let mut decoder = CODECS.make_audio_decoder(&fixed, &AudioDecoderOptions::default()).unwrap();
        let pkt_bytes = [0xFC, 0xFF, 0xFE];
        let packet = PacketRef::new(0, Timestamp::from(0u32), SymDuration::from(960u64), &pkt_bytes);
        let audio = decoder.decode_ref(&packet).unwrap();
        assert_eq!(audio.frames(), 960);
        assert_eq!(audio.spec().rate(), 48_000);
        assert_eq!(audio.spec().channels().count(), 2);
    }

    #[test]
    fn respeta_opus_head_ogg_v1_sin_tocarlo() {
        let mut ogg = Vec::from(*b"OpusHead");
        ogg.push(1); // versión RFC 7845 = 1
        ogg.push(2);
        ogg.extend_from_slice(&312u16.to_le_bytes());
        ogg.extend_from_slice(&48_000u32.to_le_bytes());
        ogg.extend_from_slice(&0i16.to_le_bytes());
        ogg.push(0);

        let mut params = AudioCodecParameters::new();
        params.for_codec(CODEC_ID_OPUS).with_extra_data(ogg.clone().into_boxed_slice());
        let fixed = normalize_opus_params(&params);
        assert_eq!(fixed.extra_data.as_deref().unwrap(), ogg.as_slice());
    }

    fn make_box(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + body.len());
        out.extend_from_slice(&((8 + body.len()) as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out
    }

    #[test]
    fn parchea_stsd_con_varias_entradas_sin_cambiar_tamano() {
        let enca = make_box(b"enca", &[0u8; 20]);
        let flac = make_box(b"fLaC", &[1u8; 24]);
        let mut stsd_body = Vec::new();
        stsd_body.extend_from_slice(&0u32.to_be_bytes()); // version + flags
        stsd_body.extend_from_slice(&2u32.to_be_bytes()); // 2 entradas
        stsd_body.extend_from_slice(&enca);
        stsd_body.extend_from_slice(&flac);

        let stsd = make_box(b"stsd", &stsd_body);
        let stbl = make_box(b"stbl", &stsd);
        let minf = make_box(b"minf", &stbl);
        let mdia = make_box(b"mdia", &minf);
        let trak = make_box(b"trak", &mdia);
        let moov = make_box(b"moov", &trak);
        let ftyp = make_box(b"ftyp", b"iso6\0\0\0\0iso6");
        let mdat = make_box(b"mdat", &[9u8; 16]);

        let mut file = Vec::new();
        file.extend_from_slice(&ftyp);
        let moov_off = file.len();
        file.extend_from_slice(&moov);
        file.extend_from_slice(&mdat);
        let orig_len = file.len();

        let cursor = std::io::Cursor::new(file);
        let mut patched = maybe_patch_mp4(Box::new(cursor));
        assert_eq!(patched.byte_len(), Some(orig_len as u64));

        // Lee en trozos pequeños de 7 bytes para verificar que el solape de bordes es exacto.
        let mut out = Vec::new();
        let mut chunk = [0u8; 7];
        loop {
            let n = patched.read(&mut chunk).unwrap();
            if n == 0 {
                break;
            }
            out.extend_from_slice(&chunk[..n]);
        }
        assert_eq!(out.len(), orig_len);
        // `stsd` empieza tras 5 cabeceras anidadas (moov/trak/mdia/minf/stbl = 40 bytes).
        let stsd_pos = moov_off + 40;
        assert_eq!(&out[stsd_pos + 4..stsd_pos + 8], b"stsd");
        assert_eq!(u32::from_be_bytes(out[stsd_pos + 12..stsd_pos + 16].try_into().unwrap()), 1);
        // La entrada clara `fLaC` ha pasado delante de `enca`.
        assert_eq!(&out[stsd_pos + 20..stsd_pos + 24], b"fLaC");
        // `mdat` al final no se ha movido ni modificado.
        assert_eq!(&out[orig_len - mdat.len()..], mdat.as_slice());
    }
}
