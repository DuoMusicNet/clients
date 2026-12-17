//! Salida cpal, anillo de muestras y reloj de reproducción.
//!
//! El reloj sale de lo que el dispositivo ha consumido, no de un temporizador: así
//! pausa, buffering y saltos conservan la sincronía de las letras.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone)]
struct Segment {
    token: String,
    /// Trama (contada desde el último vaciado) en la que empieza este tramo.
    start_frame: u64,
    base_secs: f64,
}

/// Estado compartido entre el callback de audio, el decodificador y la interfaz.
pub struct Shared {
    producer: Mutex<rtrb::Producer<f32>>,
    consumer: Mutex<rtrb::Consumer<f32>>,
    pub played: AtomicU64,
    pub written: AtomicU64,
    pub paused: AtomicBool,
    volume_bits: AtomicU32,
    pub channels: AtomicU32,
    pub rate: AtomicU32,
    segments: Mutex<VecDeque<Segment>>,
    /// Tras un vaciado, el callback sube la ganancia desde cero para evitar el chasquido.
    flushed: AtomicBool,
}

pub const RING_SECONDS: usize = 2;
const MAX_RATE: usize = 192_000;
const MAX_CHANNELS: usize = 8;

impl Shared {
    pub fn new() -> Arc<Self> {
        let (producer, consumer) = rtrb::RingBuffer::new(MAX_RATE * MAX_CHANNELS * RING_SECONDS);
        Arc::new(Shared {
            producer: Mutex::new(producer),
            consumer: Mutex::new(consumer),
            played: AtomicU64::new(0),
            written: AtomicU64::new(0),
            paused: AtomicBool::new(false),
            volume_bits: AtomicU32::new(1.0f32.to_bits()),
            channels: AtomicU32::new(2),
            rate: AtomicU32::new(48_000),
            segments: Mutex::new(VecDeque::new()),
            flushed: AtomicBool::new(false),
        })
    }

    pub fn set_volume(&self, v: f32) {
        self.volume_bits.store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    fn volume(&self) -> f32 {
        f32::from_bits(self.volume_bits.load(Ordering::Relaxed))
    }

    /// Capacidad deseada del anillo en tramas: lo que limita la latencia.
    fn target_frames(&self) -> u64 {
        self.rate.load(Ordering::Relaxed) as u64 * RING_SECONDS as u64
    }

    /// Escribe lo que quepa. Devuelve cuántas muestras aceptó.
    pub fn push(&self, data: &[f32], cancelled: &AtomicBool) -> usize {
        let Ok(mut p) = self.producer.lock() else { return 0 };
        // Bajo el cerrojo: tras `flush`, un decodificador cancelado no puede colar audio viejo.
        if cancelled.load(Ordering::Relaxed) {
            return 0;
        }
        let ch = self.channels.load(Ordering::Relaxed).max(1) as usize;
        let queued = self.written.load(Ordering::Relaxed).saturating_sub(self.played.load(Ordering::Relaxed));
        let room_frames = self.target_frames().saturating_sub(queued) as usize;
        let n = data.len().min(p.slots()).min(room_frames * ch);
        let n = n - n % ch;
        if n == 0 {
            return 0;
        }
        let Ok(mut chunk) = p.write_chunk_uninit(n) else { return 0 };
        let (a, b) = chunk.as_mut_slices();
        let (d1, d2) = data[..n].split_at(a.len());
        for (slot, v) in a.iter_mut().zip(d1) {
            slot.write(*v);
        }
        for (slot, v) in b.iter_mut().zip(d2) {
            slot.write(*v);
        }
        // SAFETY: las `n` posiciones se han inicializado justo arriba.
        unsafe { chunk.commit_all() };
        self.written.fetch_add((n / ch) as u64, Ordering::Relaxed);
        n
    }

    /// Descarta el audio pendiente y reinicia el reloj en `base_secs`.
    pub fn flush(&self, token: &str, base_secs: f64) {
        let _writer = self.producer.lock();
        if let Ok(mut c) = self.consumer.lock() {
            let n = c.slots();
            if let Ok(chunk) = c.read_chunk(n) {
                chunk.commit_all();
            }
        }
        self.played.store(0, Ordering::Relaxed);
        self.written.store(0, Ordering::Relaxed);
        self.flushed.store(true, Ordering::Relaxed);
        if let Ok(mut s) = self.segments.lock() {
            s.clear();
            s.push_back(Segment { token: token.to_string(), start_frame: 0, base_secs });
        }
    }

    /// Marca que lo próximo que se escriba pertenece a otra canción (sin cortes).
    pub fn begin_segment(&self, token: &str) {
        let start_frame = self.written.load(Ordering::Relaxed);
        if let Ok(mut s) = self.segments.lock() {
            s.push_back(Segment { token: token.to_string(), start_frame, base_secs: 0.0 });
        }
    }

    /// Canción y posición que está sonando de verdad en este instante.
    pub fn clock(&self) -> Option<(String, f64)> {
        let played = self.played.load(Ordering::Relaxed);
        let rate = self.rate.load(Ordering::Relaxed).max(1) as f64;
        let mut s = self.segments.lock().ok()?;
        while s.len() > 1 && s[1].start_frame <= played {
            s.pop_front();
        }
        let seg = s.front()?;
        Some((seg.token.clone(), seg.base_secs + played.saturating_sub(seg.start_frame) as f64 / rate))
    }

    /// Todo lo escrito ya ha sonado.
    pub fn drained(&self) -> bool {
        self.played.load(Ordering::Relaxed) >= self.written.load(Ordering::Relaxed)
    }

    pub fn clear_clock(&self) {
        if let Ok(mut s) = self.segments.lock() {
            s.clear();
        }
    }

    fn fill(&self, data: &mut [f32], gain: &mut f32) {
        let ch = self.channels.load(Ordering::Relaxed).max(1) as usize;
        if self.flushed.swap(false, Ordering::Relaxed) {
            *gain = 0.0;
        }
        let paused = self.paused.load(Ordering::Relaxed);
        let target = if paused { 0.0 } else { perceptual(self.volume()) };
        let rate = self.rate.load(Ordering::Relaxed).max(1) as f32;
        // Rampa de unos 8 ms: evita chasquidos en pausa, salto y cambios de volumen.
        let step = 1.0 / (rate * 0.008);

        let Ok(mut c) = self.consumer.try_lock() else {
            data.fill(0.0);
            return;
        };
        let mut played = 0u64;
        for frame in data.chunks_exact_mut(ch) {
            *gain += (target - *gain).clamp(-step, step);
            if paused && *gain <= f32::EPSILON {
                frame.fill(0.0);
                continue;
            }
            if c.slots() < ch {
                frame.fill(0.0);
                continue;
            }
            for slot in frame.iter_mut() {
                *slot = c.pop().unwrap_or(0.0) * *gain;
            }
            played += 1;
        }
        if played > 0 {
            self.played.fetch_add(played, Ordering::Relaxed);
        }
    }
}

/// Curva cúbica: el control de volumen se percibe lineal.
pub fn perceptual(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    v * v * v
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeviceFormat {
    pub name: String,
    pub rate: u32,
    pub channels: u16,
}

pub struct Output {
    _stream: cpal::Stream,
    pub format: DeviceFormat,
    pub failed: Arc<AtomicBool>,
}

fn device_name(d: &cpal::Device) -> String {
    d.description().map(|x| x.name().to_string()).unwrap_or_default()
}

/// Identifica el dispositivo por defecto para detectar cuándo cambia (auriculares…).
pub fn default_device_name() -> Option<String> {
    cpal::default_host().default_output_device().map(|d| device_name(&d))
}

/// Abre el dispositivo por defecto. La conversión a su formato de muestra la hace `cpal`
/// vía `FromSample`; internamente todo es `f32`.
pub fn open(shared: Arc<Shared>) -> Result<Output, String> {
    let device = cpal::default_host().default_output_device().ok_or("No hay salida de audio")?;
    let supported = device.default_output_config().map_err(|e| e.to_string())?;
    let rate = supported.sample_rate();
    let channels = supported.channels();
    let format = DeviceFormat { name: device_name(&device), rate, channels };
    let config: cpal::StreamConfig = supported.config();
    let failed = Arc::new(AtomicBool::new(false));
    let f2 = failed.clone();
    let on_err = move |e: cpal::Error| {
        log::warn!("salida de audio: {e}");
        f2.store(true, Ordering::Relaxed);
    };

    shared.rate.store(rate, Ordering::Relaxed);
    shared.channels.store(channels as u32, Ordering::Relaxed);

    use cpal::SampleFormat as F;
    let stream = match supported.sample_format() {
        F::F32 => {
            let s = shared.clone();
            let mut gain = 0.0f32;
            device.build_output_stream(config, move |d: &mut [f32], _| s.fill(d, &mut gain), on_err, None)
        }
        F::I16 => build_converted::<i16>(&device, config, shared.clone(), on_err),
        F::U16 => build_converted::<u16>(&device, config, shared.clone(), on_err),
        F::I32 => build_converted::<i32>(&device, config, shared.clone(), on_err),
        other => return Err(format!("Formato de salida no soportado: {other:?}")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(Output { _stream: stream, format, failed })
}

fn build_converted<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    shared: Arc<Shared>,
    on_err: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<cpal::Stream, cpal::Error>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let mut scratch: Vec<f32> = Vec::new();
    let mut gain = 0.0f32;
    device.build_output_stream(
        config,
        move |data: &mut [T], _| {
            scratch.resize(data.len(), 0.0);
            shared.fill(&mut scratch, &mut gain);
            for (out, v) in data.iter_mut().zip(&scratch) {
                *out = T::from_sample(*v);
            }
        },
        on_err,
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared(rate: u32) -> Arc<Shared> {
        let s = Shared::new();
        s.rate.store(rate, Ordering::Relaxed);
        s.channels.store(2, Ordering::Relaxed);
        s
    }

    #[test]
    fn el_reloj_cuenta_lo_consumido_y_cruza_tramos() {
        let s = shared(1000);
        let no = AtomicBool::new(false);
        s.flush("a", 10.0);
        assert_eq!(s.push(&[0.1; 200], &no), 200); // 100 tramas de «a»
        s.begin_segment("b");
        assert_eq!(s.push(&[0.1; 200], &no), 200);

        let mut out = [0.0; 100];
        let mut gain = 0.0;
        s.fill(&mut out, &mut gain); // 50 tramas
        let (tok, pos) = s.clock().unwrap();
        assert_eq!(tok, "a");
        assert!((pos - 10.05).abs() < 1e-9);

        s.fill(&mut out, &mut gain);
        s.fill(&mut out, &mut gain); // 150 tramas: 50 de «b»
        let (tok, pos) = s.clock().unwrap();
        assert_eq!(tok, "b");
        assert!((pos - 0.05).abs() < 1e-9);
    }

    #[test]
    fn en_pausa_no_consume_ni_avanza() {
        let s = shared(1000);
        let no = AtomicBool::new(false);
        s.flush("a", 0.0);
        s.push(&[0.5; 400], &no);
        s.paused.store(true, Ordering::Relaxed);
        let mut gain = 0.0;
        let mut out = [1.0; 100];
        s.fill(&mut out, &mut gain);
        assert_eq!(s.played.load(Ordering::Relaxed), 0);
        assert!(out.iter().all(|v| *v == 0.0));
    }

    #[test]
    fn sin_datos_rellena_con_silencio() {
        let s = shared(1000);
        let mut gain = 1.0;
        let mut out = [1.0; 8];
        s.fill(&mut out, &mut gain);
        assert!(out.iter().all(|v| *v == 0.0));
        assert_eq!(s.played.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn vaciar_descarta_y_reinicia() {
        let s = shared(1000);
        let no = AtomicBool::new(false);
        s.flush("a", 0.0);
        s.push(&[0.5; 400], &no);
        s.flush("a", 30.0);
        assert!(s.drained());
        let (_, pos) = s.clock().unwrap();
        assert_eq!(pos, 30.0);
        let mut out = [1.0; 8];
        let mut gain = 1.0;
        s.fill(&mut out, &mut gain);
        assert!(out.iter().all(|v| *v == 0.0));
    }

    #[test]
    fn decodificador_cancelado_no_escribe() {
        let s = shared(1000);
        let yes = AtomicBool::new(true);
        assert_eq!(s.push(&[0.5; 400], &yes), 0);
        assert_eq!(s.written.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn el_anillo_respeta_el_limite_de_latencia() {
        let s = shared(1000); // 2 s = 2000 tramas = 4000 muestras
        let no = AtomicBool::new(false);
        s.flush("a", 0.0);
        assert_eq!(s.push(&[0.0; 6000], &no), 4000);
        assert_eq!(s.push(&[0.0; 2], &no), 0);
    }

    #[test]
    fn volumen_perceptual_en_extremos() {
        assert_eq!(perceptual(0.0), 0.0);
        assert_eq!(perceptual(1.0), 1.0);
        assert!(perceptual(0.5) < 0.5);
        assert_eq!(perceptual(2.0), 1.0);
    }
}
