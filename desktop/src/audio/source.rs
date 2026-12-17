//! Fuente de audio HTTP con rangos. Un hilo descarga en segundo plano sobre un búfer
//! disperso y el lector se bloquea solo cuando pide bytes que aún no han llegado.
//! Un salto lejano reabre la descarga en esa posición.

use super::LoadError;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use symphonia::core::io::MediaSource;

const CHUNK: usize = 64 * 1024;
/// Si el lector salta más allá de esto, compensa reabrir antes que descargar hasta allí.
const REOPEN_DISTANCE: u64 = 512 * 1024;
const RETRIES: u32 = 6;

/// Intervalos descargados, ordenados y sin solapes.
#[derive(Default, Debug)]
pub(super) struct Ranges(Vec<(u64, u64)>);

impl Ranges {
    pub(super) fn insert(&mut self, start: u64, end: u64) {
        if end <= start {
            return;
        }
        let mut merged = (start, end);
        self.0.retain(|&(s, e)| {
            if e < merged.0 || s > merged.1 {
                true
            } else {
                merged = (merged.0.min(s), merged.1.max(e));
                false
            }
        });
        let at = self.0.partition_point(|&(s, _)| s < merged.0);
        self.0.insert(at, merged);
    }

    /// Fin del tramo continuo que contiene `pos`, si lo hay.
    pub(super) fn end_at(&self, pos: u64) -> Option<u64> {
        self.0.iter().find(|&&(s, e)| s <= pos && pos < e).map(|&(_, e)| e)
    }

    /// Primer byte sin descargar a partir de `from` (dando la vuelta al principio).
    pub(super) fn first_gap(&self, from: u64, total: u64) -> Option<u64> {
        let scan = |mut p: u64, limit: u64| {
            for &(s, e) in &self.0 {
                if e <= p {
                    continue;
                }
                if s > p {
                    break;
                }
                p = e;
            }
            (p < limit).then_some(p)
        };
        scan(from, total).or_else(|| scan(0, from.min(total)))
    }
}

struct State {
    buf: Vec<u8>,
    ranges: Ranges,
    want: u64,
    error: Option<LoadError>,
    /// `true` mientras el lector espera datos: la interfaz muestra «cargando».
    waiting: bool,
}

struct Shared {
    state: Mutex<State>,
    data: Condvar,
    cancelled: AtomicBool,
}

pub struct HttpSource {
    shared: Arc<Shared>,
    pos: u64,
    total: u64,
}

/// Cabeceras de calidad que informa el servidor.
#[derive(Debug, Clone, Default)]
pub struct AudioHeaders {
    pub codec: Option<String>,
    pub bitrate: Option<u32>,
    pub sample_rate: Option<u32>,
    pub duration: Option<f64>,
    pub content_type: Option<String>,
    pub spatial: bool,
}

fn header<T: std::str::FromStr>(r: &reqwest::blocking::Response, name: &str) -> Option<T> {
    r.headers().get(name)?.to_str().ok()?.trim().parse().ok()
}

fn client() -> reqwest::blocking::Client {
    // El servidor puede tardar en responder: la conversión termina antes de servir el primer byte.
    reqwest::blocking::Client::builder()
        .user_agent(concat!("DuoMusicDesktop/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        // En el cliente bloqueante este límite se aplica a cada operación, no a la descarga entera.
        .timeout(Duration::from_secs(180))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("cliente HTTP de audio")
}

fn classify(status: u16) -> LoadError {
    match status {
        401 => LoadError::Unauthorized,
        404 => LoadError::NotFound,
        422 | 415 => LoadError::Unsupported,
        s if s == 429 || s >= 500 => LoadError::Network,
        s => LoadError::Other(format!("HTTP {s}")),
    }
}

fn open_range(
    http: &reqwest::blocking::Client,
    url: &str,
    auth: &str,
    from: u64,
) -> Result<reqwest::blocking::Response, LoadError> {
    let resp = http
        .get(url)
        .header("Authorization", auth)
        .header("Range", format!("bytes={from}-"))
        .send()
        .map_err(|_| LoadError::Network)?;
    let status = resp.status().as_u16();
    if status == 206 || (status == 200 && from == 0) {
        Ok(resp)
    } else {
        log::warn!("audio HTTP {status} (ct={:?}) en rango desde {from}", resp.headers().get("content-type"));
        Err(classify(status))
    }
}

impl HttpSource {
    /// Abre la URL (reintenta errores temporales) y arranca la descarga.
    pub fn open(url: &str, auth: &str, cancel: &AtomicBool) -> Result<(Self, AudioHeaders), LoadError> {
        let http = client();
        let mut attempt = 0;
        let first = loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(LoadError::Cancelled);
            }
            match open_range(&http, url, auth, 0) {
                Ok(r) => break r,
                Err(LoadError::Network) if attempt < RETRIES => {
                    attempt += 1;
                    sleep_cancellable(backoff(attempt), cancel);
                }
                Err(e) => return Err(e),
            }
        };

        let total = total_length(&first).ok_or(LoadError::Other("el servidor no indica el tamaño".into()))?;
        let spatial = header::<String>(&first, "x-amazon-spatial")
            .or_else(|| header::<String>(&first, "x-audio-spatial"))
            .is_some_and(|v| !v.is_empty() && v != "0" && !v.eq_ignore_ascii_case("false"));
        let headers = AudioHeaders {
            codec: header(&first, "x-audio-codec").or_else(|| header(&first, "x-amazon-codec")),
            bitrate: header(&first, "x-audio-bitrate").or_else(|| header(&first, "x-amazon-bitrate")),
            sample_rate: header(&first, "x-audio-sample-rate"),
            duration: header(&first, "x-audio-duration"),
            content_type: header(&first, "content-type"),
            spatial,
        };

        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                // `vec![0; n]` se reserva de forma perezosa: las páginas sin tocar no ocupan memoria real.
                buf: vec![0; total as usize],
                ranges: Ranges::default(),
                want: 0,
                error: None,
                waiting: false,
            }),
            data: Condvar::new(),
            cancelled: AtomicBool::new(false),
        });

        let (s, url, auth) = (shared.clone(), url.to_string(), auth.to_string());
        std::thread::Builder::new()
            .name("audio-download".into())
            .spawn(move || download(s, http, url, auth, first, total))
            .map_err(|e| LoadError::Other(e.to_string()))?;

        Ok((HttpSource { shared, pos: 0, total }, headers))
    }

    pub fn probe_handle(&self) -> SourceProbe {
        SourceProbe(self.shared.clone())
    }
}

/// Permite preguntar si el lector está esperando datos sin tener el lector.
#[derive(Clone)]
pub struct SourceProbe(Arc<Shared>);

impl SourceProbe {
    pub fn is_waiting(&self) -> bool {
        self.0.state.lock().map(|s| s.waiting).unwrap_or(false)
    }
}

impl Drop for HttpSource {
    fn drop(&mut self) {
        self.shared.cancelled.store(true, Ordering::Relaxed);
        self.shared.data.notify_all();
    }
}

fn total_length(r: &reqwest::blocking::Response) -> Option<u64> {
    if r.status().as_u16() == 206 {
        let cr = r.headers().get("content-range")?.to_str().ok()?;
        return cr.rsplit('/').next()?.trim().parse().ok();
    }
    r.content_length()
}

fn backoff(attempt: u32) -> Duration {
    Duration::from_millis(500 * 2u64.pow(attempt.min(4)))
}

fn sleep_cancellable(d: Duration, cancel: &AtomicBool) {
    let end = Instant::now() + d;
    while Instant::now() < end && !cancel.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn download(
    shared: Arc<Shared>,
    http: reqwest::blocking::Client,
    url: String,
    auth: String,
    first: reqwest::blocking::Response,
    total: u64,
) {
    let mut resp = Some((first, 0u64));
    let mut chunk = vec![0u8; CHUNK];
    let mut failures = 0u32;

    loop {
        if shared.cancelled.load(Ordering::Relaxed) {
            return;
        }
        // Decide por dónde seguir: lo que pide el lector tiene prioridad.
        let target = {
            let st = shared.state.lock().unwrap();
            st.ranges.first_gap(st.want, total)
        };
        let Some(target) = target else {
            return; // Archivo completo.
        };

        let (mut body, mut pos) = match resp.take() {
            Some((b, p)) if p == target => (b, p),
            _ => match open_range(&http, &url, &auth, target) {
                Ok(b) => (b, target),
                Err(LoadError::Network) if failures < RETRIES => {
                    failures += 1;
                    sleep_cancellable(backoff(failures), &shared.cancelled);
                    continue;
                }
                Err(e) => {
                    shared.state.lock().unwrap().error = Some(e);
                    shared.data.notify_all();
                    return;
                }
            },
        };

        // Lee esta respuesta mientras siga siendo útil.
        loop {
            if shared.cancelled.load(Ordering::Relaxed) {
                return;
            }
            match body.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    failures = 0;
                    let n = n.min((total.saturating_sub(pos)) as usize);
                    if n == 0 {
                        break;
                    }
                    let mut st = shared.state.lock().unwrap();
                    st.buf[pos as usize..pos as usize + n].copy_from_slice(&chunk[..n]);
                    st.ranges.insert(pos, pos + n as u64);
                    pos += n as u64;
                    let want = st.want;
                    drop(st);
                    shared.data.notify_all();
                    // El lector ha saltado lejos, adelante o atrás: reabrir allí.
                    let ahead = want > pos && want - pos > REOPEN_DISTANCE;
                    if want < pos.saturating_sub(n as u64) || ahead {
                        let st = shared.state.lock().unwrap();
                        if st.ranges.end_at(want).is_none() {
                            break;
                        }
                    }
                }
                Err(_) => {
                    failures += 1;
                    if failures > RETRIES {
                        shared.state.lock().unwrap().error = Some(LoadError::Network);
                        shared.data.notify_all();
                        return;
                    }
                    sleep_cancellable(backoff(failures), &shared.cancelled);
                    break;
                }
            }
        }
    }
}

impl Read for HttpSource {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.total || out.is_empty() {
            return Ok(0);
        }
        let mut st = self.shared.state.lock().unwrap();
        st.want = self.pos;
        loop {
            if let Some(end) = st.ranges.end_at(self.pos) {
                st.waiting = false;
                let n = ((end - self.pos) as usize).min(out.len());
                out[..n].copy_from_slice(&st.buf[self.pos as usize..self.pos as usize + n]);
                self.pos += n as u64;
                st.want = self.pos;
                return Ok(n);
            }
            if let Some(e) = &st.error {
                return Err(io::Error::other(e.to_string()));
            }
            if self.shared.cancelled.load(Ordering::Relaxed) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelado"));
            }
            st.waiting = true;
            let (next, _) = self.shared.data.wait_timeout(st, Duration::from_millis(200)).unwrap();
            st = next;
        }
    }
}

impl Seek for HttpSource {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let next = match from {
            SeekFrom::Start(p) => p as i128,
            SeekFrom::End(d) => self.total as i128 + d as i128,
            SeekFrom::Current(d) => self.pos as i128 + d as i128,
        };
        if next < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "posición negativa"));
        }
        self.pos = (next as u64).min(self.total);
        self.shared.state.lock().unwrap().want = self.pos;
        Ok(self.pos)
    }
}

impl MediaSource for HttpSource {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rangos_fusionan_solapes_y_contiguos() {
        let mut r = Ranges::default();
        r.insert(10, 20);
        r.insert(30, 40);
        r.insert(20, 30);
        assert_eq!(r.0, vec![(10, 40)]);
        r.insert(0, 5);
        r.insert(3, 12);
        assert_eq!(r.0, vec![(0, 40)]);
        r.insert(50, 50);
        assert_eq!(r.0, vec![(0, 40)]);
    }

    #[test]
    fn end_at_solo_dentro_del_tramo() {
        let mut r = Ranges::default();
        r.insert(10, 20);
        assert_eq!(r.end_at(10), Some(20));
        assert_eq!(r.end_at(19), Some(20));
        assert_eq!(r.end_at(20), None);
        assert_eq!(r.end_at(9), None);
    }

    #[test]
    fn hueco_prioriza_lo_pedido_y_da_la_vuelta() {
        let mut r = Ranges::default();
        r.insert(0, 10);
        r.insert(20, 30);
        assert_eq!(r.first_gap(0, 100), Some(10));
        assert_eq!(r.first_gap(5, 100), Some(10));
        assert_eq!(r.first_gap(25, 100), Some(30));
        r.insert(30, 100);
        assert_eq!(r.first_gap(50, 100), Some(10));
        r.insert(10, 20);
        assert_eq!(r.first_gap(50, 100), None);
    }
}
