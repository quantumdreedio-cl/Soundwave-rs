//! Stub for systems other than Windows. Soundwave is a Windows app.

use anyhow::{Result, bail};

use super::super::BLOCK;

/// Cannot be created: this build has no audio capture.
pub struct Capture {
    _never: (),
}

impl Capture {
    /// Always fails with a clear message.
    pub fn start(_wake: impl Fn() + Send + 'static) -> Result<Self> {
        bail!("soundwave captures system audio on Windows only (WASAPI loopback)")
    }

    /// Always zero.
    pub fn packets(&self) -> u64 {
        0
    }

    /// Always zero.
    pub fn restarts(&self) -> u64 {
        0
    }

    /// Always zero.
    pub fn read_blocks(&mut self, _out: &mut [[f32; BLOCK]]) -> usize {
        0
    }
}
