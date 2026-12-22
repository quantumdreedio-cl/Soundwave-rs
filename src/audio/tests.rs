use std::time::{Duration, Instant};

use super::*;

#[test]
fn silence_watch_needs_300_ms_without_packets() {
    let start = Instant::now();
    let mut watch = SilenceWatch::new_at(start, IDLE_AFTER);
    let ms = Duration::from_millis;

    // No packet at all: idle only after 300 ms.
    assert!(!watch.is_idle(0, start + ms(299)));
    assert!(watch.is_idle(0, start + ms(300)));
    assert!(watch.is_idle(0, start + ms(5000)));

    // A new packet resets the timer.
    assert!(!watch.is_idle(1, start + ms(5000)));
    assert!(!watch.is_idle(1, start + ms(5299)));
    assert!(watch.is_idle(1, start + ms(5300)));

    // Same packet counter again: still idle.
    assert!(watch.is_idle(1, start + ms(6000)));

    // More packets arrive: not idle, timer restarts.
    assert!(!watch.is_idle(9, start + ms(6100)));
    assert!(!watch.is_idle(9, start + ms(6399)));
    assert!(watch.is_idle(9, start + ms(6400)));

    // Time going backwards must not panic or report idle.
    assert!(!watch.is_idle(9, start));
    let mut late = SilenceWatch::new(ms(300));
    assert!(!late.is_idle(0, Instant::now()));
}

#[test]
fn resampler_keeps_a_constant_signal() {
    for rate in [8_000u32, 22_050, 32_000, 44_100, 48_000, 96_000, 192_000] {
        let mut resampler = Resampler::new(rate);
        let mut out = Vec::new();
        for _ in 0..(rate as usize) {
            resampler.process(0.75, |value| out.push(value));
        }
        assert!(!out.is_empty(), "{rate} Hz produced nothing");
        for value in &out {
            assert!(
                (value - 0.75).abs() < 1e-5,
                "{rate} Hz: constant became {value}"
            );
        }
    }
}

#[test]
fn resampler_converts_rates_to_48_khz() {
    // One second in, about 48000 samples out (minus at most one priming sample).
    for rate in [8_000u32, 22_050, 32_000, 44_100, 96_000, 192_000] {
        let mut resampler = Resampler::new(rate);
        let mut count = 0usize;
        for _ in 0..(rate as usize) {
            resampler.process(0.5, |_| count += 1);
        }
        let expected = (RATE as i64) as usize;
        assert!(
            count + 8 >= expected && count <= expected + 1,
            "{rate} Hz gave {count} samples, expected about {expected}"
        );
    }
}

#[test]
fn resampler_passes_a_sine_at_the_right_pitch() {
    // 1 kHz at 96 kHz in, 1 kHz at 48 kHz out: count zero crossings.
    let in_rate = 96_000.0f32;
    let hz = 1_000.0f32;
    let mut resampler = Resampler::new(96_000);
    let mut out = Vec::new();
    for n in 0..96_000 {
        let sample = (2.0 * std::f32::consts::PI * hz * n as f32 / in_rate).sin();
        resampler.process(sample, |value| out.push(value));
    }
    let crossings = out
        .windows(2)
        .filter(|pair| (pair[0] < 0.0) != (pair[1] < 0.0))
        .count();
    // 1 kHz over one second: 2000 sign changes, plus or minus edge effects.
    assert!(
        (1999..=2001).contains(&crossings),
        "1 kHz resampled to 48 kHz had {crossings} zero crossings"
    );
}
