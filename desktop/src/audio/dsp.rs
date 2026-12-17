//! Adaptación de canales y frecuencia hacia el formato del dispositivo de salida.

use audioadapter_buffers::direct::InterleavedSlice;
use rubato::{
    Async, FixedAsync, Indexing, Resampler, SincInterpolationParameters, SincInterpolationType,
    WindowFunction,
};

const CHUNK: usize = 1024;

/// Convierte audio entrelazado de `src` a `dst` canales.
pub fn map_channels(input: &[f32], src: usize, dst: usize, out: &mut Vec<f32>) {
    out.clear();
    if src == 0 || dst == 0 {
        return;
    }
    if src == dst {
        out.extend_from_slice(input);
        return;
    }
    out.reserve(input.len() / src * dst);
    for f in input.chunks_exact(src) {
        match (src, dst) {
            (1, _) => {
                out.push(f[0]);
                out.push(if dst > 1 { f[0] } else { 0.0 });
                out.extend(std::iter::repeat_n(0.0, dst.saturating_sub(2)));
                if dst == 1 {
                    out.pop();
                }
            }
            (_, 1) => out.push((f[0] + f[1]) * 0.5),
            // Reducción 5.1/7.1 → estéreo: L, R, C, LFE, Ls, Rs…
            (s, 2) if s >= 6 => {
                out.push((f[0] + 0.707 * f[2] + 0.707 * f[4]) / 2.414);
                out.push((f[1] + 0.707 * f[2] + 0.707 * f[5]) / 2.414);
            }
            (s, d) if s > d => out.extend_from_slice(&f[..d]),
            (s, d) => {
                out.extend_from_slice(f);
                out.extend(std::iter::repeat_n(0.0, d - s));
            }
        }
    }
}

/// Remuestreador por bloques; sin efecto cuando las frecuencias coinciden.
pub struct Rate {
    inner: Option<Inner>,
    pub from: u32,
    pub to: u32,
    channels: usize,
}

struct Inner {
    resampler: Async<f32>,
    pending: Vec<f32>,
    output: Vec<f32>,
    /// Muestras iniciales de silencio por el retardo del filtro.
    skip_frames: usize,
}

impl Rate {
    pub fn new(from: u32, to: u32, channels: usize) -> Result<Self, String> {
        let inner = if from == to {
            None
        } else {
            let params = SincInterpolationParameters {
                sinc_len: 128,
                f_cutoff: None,
                oversampling_factor: 128,
                interpolation: SincInterpolationType::Linear,
                window: WindowFunction::BlackmanHarris2,
            };
            let resampler = Async::<f32>::new_sinc(
                to as f64 / from as f64,
                1.0,
                &params,
                CHUNK,
                channels,
                FixedAsync::Input,
            )
            .map_err(|e| e.to_string())?;
            let output = vec![0.0; resampler.output_frames_max() * channels];
            let skip_frames = resampler.output_delay();
            Some(Inner { resampler, pending: Vec::with_capacity(CHUNK * channels * 2), output, skip_frames })
        };
        Ok(Rate { inner, from, to, channels })
    }

    /// Procesa `input`; `emit` recibe los bloques ya convertidos. Devuelve `false` si `emit` pidió parar.
    pub fn process(&mut self, input: &[f32], emit: &mut dyn FnMut(&[f32]) -> bool) -> bool {
        let Some(inner) = &mut self.inner else {
            return emit(input);
        };
        inner.pending.extend_from_slice(input);
        let need = CHUNK * self.channels;
        let mut offset = 0;
        while inner.pending.len() - offset >= need {
            let ok = run_chunk(inner, self.channels, offset, emit);
            offset += need;
            if !ok {
                inner.pending.drain(..offset);
                return false;
            }
        }
        inner.pending.drain(..offset);
        true
    }

    /// Vacía la cola del filtro al final de la pista.
    pub fn finish(&mut self, emit: &mut dyn FnMut(&[f32]) -> bool) {
        let channels = self.channels;
        let need = CHUNK * channels;
        let Some(inner) = &mut self.inner else { return };
        let delay_frames = inner.resampler.output_delay();
        let pending_frames = inner.pending.len() / channels;
        // Salida que aún corresponde a audio real, y relleno para empujarla.
        let mut left = (pending_frames as f64 * self.to as f64 / self.from as f64) as usize + delay_frames;
        left = left.saturating_sub(inner.skip_frames.min(left));
        let mut guard = 0;
        while left > 0 && guard < 16 {
            inner.pending.resize(need.max(inner.pending.len()), 0.0);
            let mut limited = |block: &[f32]| {
                let frames = (block.len() / channels).min(left);
                left -= frames;
                emit(&block[..frames * channels])
            };
            if !run_chunk(inner, channels, 0, &mut limited) {
                return;
            }
            inner.pending.drain(..need);
            guard += 1;
        }
    }

    /// Olvida el estado del filtro tras un salto.
    pub fn reset(&mut self) {
        if let Some(inner) = &mut self.inner {
            inner.resampler.reset();
            inner.pending.clear();
            inner.skip_frames = inner.resampler.output_delay();
        }
    }
}

fn run_chunk(inner: &mut Inner, channels: usize, offset: usize, emit: &mut dyn FnMut(&[f32]) -> bool) -> bool {
    let block = &inner.pending[offset..offset + CHUNK * channels];
    let capacity = inner.output.len() / channels;
    let Ok(input) = InterleavedSlice::new(block, channels, CHUNK) else { return true };
    let Ok(mut output) = InterleavedSlice::new_mut(&mut inner.output, channels, capacity) else { return true };
    let indexing = Indexing::new();
    let Ok((_, written)) = inner.resampler.process_into_buffer(&input, &mut output, Some(&indexing)) else {
        return true;
    };
    let skip = inner.skip_frames.min(written);
    inner.skip_frames -= skip;
    if written > skip {
        return emit(&inner.output[skip * channels..written * channels]);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mapped(input: &[f32], s: usize, d: usize) -> Vec<f32> {
        let mut v = Vec::new();
        map_channels(input, s, d, &mut v);
        v
    }

    #[test]
    fn canales_basicos() {
        assert_eq!(mapped(&[1.0, 2.0], 2, 2), [1.0, 2.0]);
        assert_eq!(mapped(&[0.5, 0.25], 1, 2), [0.5, 0.5, 0.25, 0.25]);
        assert_eq!(mapped(&[0.5], 1, 1), [0.5]);
        assert_eq!(mapped(&[1.0, 0.0], 2, 1), [0.5]);
        assert_eq!(mapped(&[1.0, 2.0], 2, 4), [1.0, 2.0, 0.0, 0.0]);
        assert_eq!(mapped(&[0.5], 1, 4), [0.5, 0.5, 0.0, 0.0]);
    }

    #[test]
    fn reduccion_5_1_no_satura() {
        let out = mapped(&[1.0; 6], 6, 2);
        assert_eq!(out.len(), 2);
        assert!(out[0] <= 1.0 && out[1] <= 1.0);
    }

    fn resample_len(from: u32, to: u32, seconds: f32) -> (usize, Vec<f32>) {
        let mut rate = Rate::new(from, to, 2).unwrap();
        let n = (from as f32 * seconds) as usize;
        let mut input = Vec::with_capacity(n * 2);
        for i in 0..n {
            let v = (i as f32 * 440.0 * std::f32::consts::TAU / from as f32).sin() * 0.5;
            input.extend_from_slice(&[v, v]);
        }
        let mut out = Vec::new();
        for block in input.chunks(4096) {
            rate.process(block, &mut |b| {
                out.extend_from_slice(b);
                true
            });
        }
        rate.finish(&mut |b| {
            out.extend_from_slice(b);
            true
        });
        (out.len() / 2, out)
    }

    #[test]
    fn misma_frecuencia_no_toca_nada() {
        let (frames, out) = resample_len(48_000, 48_000, 0.1);
        assert_eq!(frames, 4800);
        assert!(out.iter().any(|v| v.abs() > 0.4));
    }

    #[test]
    fn remuestreo_conserva_duracion_y_tono() {
        let (frames, out) = resample_len(44_100, 48_000, 1.0);
        assert!((frames as i64 - 48_000).abs() < 64, "frames = {frames}");
        // Cruces por cero del canal izquierdo: 440 Hz ≈ 880 cruces por segundo.
        let left: Vec<f32> = out.chunks(2).map(|c| c[0]).collect();
        let crossings = left.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        assert!((crossings as i64 - 440).abs() <= 3, "cruces = {crossings}");
    }

    #[test]
    fn remuestreo_sin_silencio_inicial() {
        let (_, out) = resample_len(44_100, 48_000, 0.2);
        let first_loud = out.chunks(2).position(|c| c[0].abs() > 0.1).unwrap();
        assert!(first_loud < 200, "silencio inicial de {first_loud} tramas");
    }
}
