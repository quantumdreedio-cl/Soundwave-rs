//! Soundwave: a circular soundwave widget for Windows.
//!
//! Run `soundwave` to show the ring window, which reacts to the system audio.
//! Run `soundwave --meter` to print the 32 band values and the loudness in the
//! terminal.

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod render;
#[cfg(windows)]
mod win;

mod analyze;
mod audio;

use std::io::{self, Write};
use std::thread;
use std::time::{Duration, Instant};

use analyze::{Analyzer, BANDS, BLOCK, Levels, level_to_db};
use audio::{Capture, IDLE_AFTER, SilenceWatch};

/// Shortest time between two printed meter lines.
const PRINT_EVERY: Duration = Duration::from_millis(125);
/// Most blocks read from the ring in one pass (about 0.68 s of audio).
const MAX_BLOCKS: usize = 64;

fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    if std::env::args().skip(1).any(|arg| arg == "--meter") {
        return meter();
    }
    run_widget()
}

/// Show the transparent ring window and follow the system audio.
#[cfg(windows)]
fn run_widget() -> anyhow::Result<()> {
    println!("Soundwave ring: click-through and always on top. Ctrl+C stops it.");
    app::run()
}

/// There is no ring window on other systems.
#[cfg(not(windows))]
fn run_widget() -> anyhow::Result<()> {
    anyhow::bail!("soundwave shows its ring on Windows only")
}

/// Print 32 band values in dB and the loudness of the system audio.
fn meter() -> anyhow::Result<()> {
    println!(
        "Soundwave metering: play system audio. Prints {BANDS} bands in dB and the loudness. Ctrl+C stops it."
    );

    let mut capture = Capture::start()?;
    let mut analyzer = Analyzer::new();
    let mut watch = SilenceWatch::new(IDLE_AFTER);
    let mut blocks = [[0.0f32; BLOCK]; MAX_BLOCKS];
    let mut levels = Levels::default();
    let mut last_print: Option<Instant> = None;
    let mut idle = false;
    let mut restarts = capture.restarts();
    let mut out = io::stdout().lock();

    loop {
        let read = capture.read_blocks(&mut blocks);
        for block in &blocks[..read] {
            levels = analyzer.process(block);
        }
        let now = Instant::now();

        let current_restarts = capture.restarts();
        if current_restarts != restarts {
            restarts = current_restarts;
            analyzer.reset();
            writeln!(out, "loopback reopened (count {restarts})")?;
            out.flush()?;
        }

        if watch.is_idle(capture.packets(), now) {
            if !idle {
                idle = true;
                writeln!(out, "idle: no sound for {} ms", IDLE_AFTER.as_millis())?;
                out.flush()?;
            }
            thread::sleep(Duration::from_millis(30));
            continue;
        }
        if idle {
            idle = false;
            writeln!(out, "sound is back")?;
        }

        let due = last_print.is_none_or(|t| now.duration_since(t) >= PRINT_EVERY);
        if read > 0 && due {
            last_print = Some(now);
            print_levels(&mut out, &levels)?;
            out.flush()?;
        }
        thread::sleep(Duration::from_millis(5));
    }
}

/// Print 32 band values in dB (low to high, two rows of 16) and the loudness.
fn print_levels(out: &mut impl Write, levels: &Levels) -> io::Result<()> {
    const HALF: usize = BANDS / 2;
    for (row, chunk) in levels.bands.chunks_exact(HALF).enumerate() {
        if row == 0 {
            write!(out, "bands dB:")?;
        } else {
            write!(out, "         ")?;
        }
        for band in chunk {
            write!(out, " {:>3}", level_to_db(*band).round() as i32)?;
        }
        writeln!(out)?;
    }
    let filled = ((levels.loudness * 20.0).round() as usize).min(20);
    let bar = "#".repeat(filled);
    let pad = " ".repeat(20 - filled);
    let state = if levels.silent { "  (silent)" } else { "" };
    writeln!(
        out,
        "loudness {:.2}  rms {:.3}  [{bar}{pad}]{state}",
        levels.loudness, levels.rms
    )
}
