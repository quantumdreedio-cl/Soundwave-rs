//! Turns the loopback stream into the 32 smoothed band levels of the ring.

use std::time::Instant;

use anyhow::Result;

use crate::analyze::{Analyzer, BANDS, BLOCK};
use crate::audio::{Capture, IDLE_AFTER, SilenceWatch};

/// Most blocks read from the ring in one pass (about 0.68 s of audio).
const MAX_BLOCKS: usize = 64;
/// A silent block that lets the bars fall to rest when no packets arrive.
const SILENCE: [f32; BLOCK] = [0.0; BLOCK];

/// Owns the loopback capture and the analyzer.
pub struct Listener {
    capture: Capture,
    analyzer: Analyzer,
    watch: SilenceWatch,
    blocks: [[f32; BLOCK]; MAX_BLOCKS],
    bands: [f32; BANDS],
    restarts: u64,
}

impl Listener {
    /// Start the loopback capture. `wake` is called when packets arrive again
    /// after 300 ms without packets, so the event loop can leave its block.
    pub fn start(wake: impl Fn() + Send + 'static) -> Result<Self> {
        let capture = Capture::start(wake)?;
        let restarts = capture.restarts();
        Ok(Self {
            capture,
            analyzer: Analyzer::new(),
            watch: SilenceWatch::new(IDLE_AFTER),
            blocks: [[0.0; BLOCK]; MAX_BLOCKS],
            bands: [0.0; BANDS],
            restarts,
        })
    }

    /// True when no packets arrived for 300 ms.
    pub fn is_idle(&mut self, now: Instant) -> bool {
        self.watch.is_idle(self.capture.packets(), now)
    }

    /// Read new audio and return the 32 band levels, 0 to 1.
    ///
    /// When the stream is idle, one silent block lets the bars fall to rest.
    /// The analyzer keeps its own smoothing, so this never allocates.
    pub fn bands(&mut self, idle: bool) -> [f32; BANDS] {
        let read = self.capture.read_blocks(&mut self.blocks);
        let restarts = self.capture.restarts();
        if restarts != self.restarts {
            self.restarts = restarts;
            self.analyzer.reset();
        }
        for block in &self.blocks[..read] {
            self.bands = self.analyzer.process(block).bands;
        }
        if idle {
            self.bands = self.analyzer.process(&SILENCE).bands;
        }
        self.bands
    }
}
