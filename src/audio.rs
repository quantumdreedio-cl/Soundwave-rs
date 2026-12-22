//! Loopback capture of the default audio output.
//!
//! On Windows this uses WASAPI loopback through `cpal`: the default output
//! device is opened as an input stream. Two facts about loopback shape this
//! module:
//!
//! - Loopback sends no packets while nothing plays. That is the idle signal,
//!   see [`SilenceWatch`].
//! - Loopback captures before the system volume and mute. The widget still
//!   reacts when the speakers are turned down.

use std::time::{Duration, Instant};

/// Rate of the mono blocks that leave this module.
#[cfg(any(windows, test))]
pub const RATE: u32 = crate::analyze::SAMPLE_RATE;
/// Samples per mono block that leaves this module.
pub const BLOCK: usize = crate::analyze::BLOCK;
/// No packet for this long means that the system is idle.
pub const IDLE_AFTER: Duration = Duration::from_millis(300);

mod capture;
pub use capture::Capture;

/// Tells when the loopback stream has gone quiet.
///
/// Feed it the packet counter of the capture and the current time.
#[derive(Debug)]
pub struct SilenceWatch {
    last_packet: Instant,
    seen: u64,
    idle_after: Duration,
}

impl SilenceWatch {
    /// Start watching now; no packet is treated as "seen" yet.
    pub fn new(idle_after: Duration) -> Self {
        Self::new_at(Instant::now(), idle_after)
    }

    /// Start watching from a given instant. Useful for tests.
    pub fn new_at(start: Instant, idle_after: Duration) -> Self {
        Self {
            last_packet: start,
            seen: 0,
            idle_after,
        }
    }

    /// Pass the packet counter of the capture and the current time.
    ///
    /// Returns `true` when no new packet arrived for `idle_after`.
    pub fn is_idle(&mut self, packets: u64, now: Instant) -> bool {
        if packets != self.seen {
            self.seen = packets;
            self.last_packet = now;
            return false;
        }
        now.saturating_duration_since(self.last_packet) >= self.idle_after
    }
}

/// Streaming linear resampler: mono samples in at one rate, mono samples out at [`RATE`].
///
/// It keeps one sample of state and needs no allocation, so the audio callback
/// can use it for any device rate (44.1, 48, 96 or 192 kHz).
#[cfg(any(windows, test))]
pub struct Resampler {
    /// Input frames per output frame.
    step: f64,
    /// Position of the next output frame inside the current input interval.
    pos: f64,
    prev: f32,
    primed: bool,
}

#[cfg(any(windows, test))]
impl Resampler {
    /// Make a resampler that converts from `in_rate` to [`RATE`].
    pub fn new(in_rate: u32) -> Self {
        Self {
            step: f64::from(in_rate) / f64::from(RATE),
            pos: 0.0,
            prev: 0.0,
            primed: false,
        }
    }

    /// Feed one mono input sample. `emit` gets each output sample in order.
    pub fn process(&mut self, sample: f32, mut emit: impl FnMut(f32)) {
        if !self.primed {
            self.prev = sample;
            self.pos = 0.0;
            self.primed = true;
            return;
        }
        while self.pos < 1.0 {
            emit(self.prev + (sample - self.prev) * self.pos as f32);
            self.pos += self.step;
        }
        self.pos -= 1.0;
        self.prev = sample;
    }
}

#[cfg(test)]
mod tests;
