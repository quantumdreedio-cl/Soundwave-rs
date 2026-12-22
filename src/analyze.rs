//! Frequency analysis: Hann window, FFT, 32 log-spaced bands and loudness.
//!
//! Audio arrives as 512-sample blocks at 48 kHz. The FFT works on the newest
//! 2048 samples (four blocks, 75% overlap) so that the low bands have real
//! frequency bins: 2048 points give 23.4 Hz per bin, 512 points gave 93.75 Hz
//! and left the first bars without their own bin.

use std::f32::consts::PI;
use std::sync::Arc;

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

/// Number of bars in the ring.
pub const BANDS: usize = 32;
/// Samples per block that enters the analyzer (hop size).
pub const BLOCK: usize = 512;
/// Sample rate of the blocks that enter the analyzer.
pub const SAMPLE_RATE: u32 = 48_000;
/// FFT window length in samples. Must be a power of two and a multiple of [`BLOCK`].
pub const FFT_SIZE: usize = 2048;
/// Lowest band edge in Hz.
pub const MIN_HZ: f32 = 30.0;
/// Highest band edge in Hz.
pub const MAX_HZ: f32 = 16_000.0;
/// Quietest level in dB that is still shown.
pub const FLOOR_DB: f32 = -80.0;
/// Raw RMS below this value counts as silence.
pub const SILENCE_RMS: f32 = 1e-4;
/// Smoothing factor per block when a band rises (fast attack). A block is
/// about 10.7 ms, so a jump reaches 90% in 3 blocks (32 ms).
pub const ATTACK: f32 = 0.55;
/// Smoothing factor per block when a band falls (slow release). A full bar
/// falls to 10% in 19 blocks (about 0.2 s) and to 1% in 36 blocks (0.38 s).
pub const RELEASE: f32 = 0.12;

/// Constant smoothing factor in both directions.
///
/// `next` moves the value toward the target by `attack` of the gap when the
/// target is higher, and by `release` of the gap when it is lower.
#[derive(Clone, Copy, Debug)]
pub struct Smoother {
    value: f32,
    attack: f32,
    release: f32,
}

impl Smoother {
    /// A smoother that starts at zero.
    pub fn new(attack: f32, release: f32) -> Self {
        Self {
            value: 0.0,
            attack,
            release,
        }
    }

    /// Move one step toward `target` and return the new value.
    pub fn next(&mut self, target: f32) -> f32 {
        let factor = if target > self.value {
            self.attack
        } else {
            self.release
        };
        self.value += (target - self.value) * factor;
        self.value
    }

    /// Go back to zero.
    pub fn reset(&mut self) {
        self.value = 0.0;
    }
}

/// Band edge ratio: the frequency span of each band grows by this factor.
fn band_ratio() -> f32 {
    (MAX_HZ / MIN_HZ).powf(1.0 / BANDS as f32)
}

/// FFT bin range `(first, last)` that belongs to `band`, both ends included.
///
/// A bin belongs to the band that holds its centre frequency. Bands below the
/// first usable bin (about 47 Hz) have no bin of their own; they show the
/// nearest bin, so the lowest bars can move together.
pub fn band_bins(band: usize) -> (usize, usize) {
    let bin_hz = SAMPLE_RATE as f32 / FFT_SIZE as f32;
    let max_bin = FFT_SIZE / 2 - 1;
    let ratio = band_ratio();
    let low = MIN_HZ * ratio.powi(band as i32);
    let high = (MIN_HZ * ratio.powi(band as i32 + 1)).min(MAX_HZ);
    let first = (low / bin_hz).ceil() as usize;
    let last = ((high / bin_hz).ceil() as usize).saturating_sub(1);
    if first <= last {
        (first.clamp(1, max_bin), last.clamp(1, max_bin))
    } else {
        let centre = (low * high).sqrt() / bin_hz;
        let bin = (centre.round() as usize).clamp(1, max_bin);
        (bin, bin)
    }
}

/// Band that holds `hz`. Clamps to the first and last band outside the range.
///
/// The band table is built from band edges in [`band_bins`]; tests use this
/// function to state which band a known tone must land in.
#[cfg(test)]
pub fn hz_to_band(hz: f32) -> usize {
    if hz <= MIN_HZ {
        return 0;
    }
    let index = (hz / MIN_HZ).ln() / band_ratio().ln();
    (index.floor() as usize).min(BANDS - 1)
}

/// Full-scale amplitude to dB, clamped to `[FLOOR_DB, 0]`.
pub fn amp_to_db(amplitude: f32) -> f32 {
    if amplitude <= 0.0 {
        FLOOR_DB
    } else {
        (20.0 * amplitude.log10()).clamp(FLOOR_DB, 0.0)
    }
}

/// dB to a level in `[0, 1]`, where 0 is [`FLOOR_DB`] and 1 is 0 dB.
pub fn db_to_level(db: f32) -> f32 {
    ((db - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0)
}

/// Level in `[0, 1]` back to dB.
pub fn level_to_db(level: f32) -> f32 {
    level.clamp(0.0, 1.0) * -FLOOR_DB + FLOOR_DB
}

/// One analysis result.
#[derive(Clone, Debug)]
pub struct Levels {
    /// Smoothed level per band, 0..1, where 1 is 0 dB.
    pub bands: [f32; BANDS],
    /// Smoothed loudness, 0..1. A full-scale sine reads about 1.0.
    pub loudness: f32,
    /// Linear RMS of the newest block.
    pub rms: f32,
    /// True when the newest block is below [`SILENCE_RMS`].
    pub silent: bool,
}

impl Default for Levels {
    fn default() -> Self {
        Self {
            bands: [0.0; BANDS],
            loudness: 0.0,
            rms: 0.0,
            silent: true,
        }
    }
}

/// FFT analyzer with fixed buffers. `process` does not allocate.
pub struct Analyzer {
    fft: Arc<dyn Fft<f32>>,
    window: [f32; FFT_SIZE],
    window_sum: f32,
    history: [f32; FFT_SIZE],
    cursor: usize,
    buffer: Vec<Complex32>,
    scratch: Vec<Complex32>,
    ranges: [(usize, usize); BANDS],
    bands: [Smoother; BANDS],
    loudness: Smoother,
}

impl Default for Analyzer {
    fn default() -> Self {
        Self::new()
    }
}

impl Analyzer {
    /// Build the FFT plan, the Hann window and the band table once.
    pub fn new() -> Self {
        let fft = FftPlanner::<f32>::new().plan_fft_forward(FFT_SIZE);
        let mut window = [0.0f32; FFT_SIZE];
        let mut window_sum = 0.0f32;
        for (n, w) in window.iter_mut().enumerate() {
            *w = 0.5 - 0.5 * (2.0 * PI * n as f32 / FFT_SIZE as f32).cos();
            window_sum += *w;
        }
        let scratch = vec![Complex32::new(0.0, 0.0); fft.get_inplace_scratch_len()];
        Self {
            fft,
            window,
            window_sum,
            history: [0.0; FFT_SIZE],
            cursor: 0,
            buffer: vec![Complex32::new(0.0, 0.0); FFT_SIZE],
            scratch,
            ranges: std::array::from_fn(band_bins),
            bands: [Smoother::new(ATTACK, RELEASE); BANDS],
            loudness: Smoother::new(ATTACK, RELEASE),
        }
    }

    /// Forget audio in the window and clear the smoothing. Call on a new stream.
    pub fn reset(&mut self) {
        self.history = [0.0; FFT_SIZE];
        self.cursor = 0;
        for band in &mut self.bands {
            band.reset();
        }
        self.loudness.reset();
    }

    /// Analyze one 512-sample mono block and return the smoothed levels.
    pub fn process(&mut self, block: &[f32; BLOCK]) -> Levels {
        let mut sum_sq = 0.0f64;
        for &sample in block {
            sum_sq += f64::from(sample) * f64::from(sample);
        }
        let rms = (sum_sq / BLOCK as f64).sqrt() as f32;

        // Append the block to the history and window the newest FFT_SIZE samples.
        let start = self.cursor;
        self.history[start..start + BLOCK].copy_from_slice(block);
        self.cursor = (start + BLOCK) % FFT_SIZE;
        let mask = FFT_SIZE - 1;
        for (i, (bin, window)) in self.buffer.iter_mut().zip(&self.window).enumerate() {
            let sample = self.history[(self.cursor + i) & mask];
            *bin = Complex32::new(sample * window, 0.0);
        }
        self.fft
            .process_with_scratch(&mut self.buffer, &mut self.scratch);

        let scale = 2.0 / self.window_sum;
        let mut bands = [0.0f32; BANDS];
        for ((slot, smoother), &(first, last)) in bands
            .iter_mut()
            .zip(self.bands.iter_mut())
            .zip(&self.ranges)
        {
            let peak = self.buffer[first..=last]
                .iter()
                .map(|bin| bin.norm())
                .fold(0.0f32, f32::max);
            let level = db_to_level(amp_to_db(peak * scale));
            *slot = smoother.next(level);
        }

        let loudness = self
            .loudness
            .next((rms * std::f32::consts::SQRT_2).clamp(0.0, 1.0));
        Levels {
            bands,
            loudness,
            rms,
            silent: rms < SILENCE_RMS,
        }
    }
}

#[cfg(test)]
mod tests;
