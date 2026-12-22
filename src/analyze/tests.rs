use std::f32::consts::PI;

use super::*;

/// A continuous sine wave, `BLOCK` samples at a time.
fn sine_block(hz: f32, amplitude: f32, start: &mut usize) -> [f32; BLOCK] {
    let mut block = [0.0f32; BLOCK];
    for (i, sample) in block.iter_mut().enumerate() {
        let n = *start + i;
        *sample = amplitude * (2.0 * PI * hz * n as f32 / SAMPLE_RATE as f32).sin();
    }
    *start += BLOCK;
    block
}

/// Run the analyzer long enough for the smoothing to settle.
fn settle(analyzer: &mut Analyzer, hz: f32, amplitude: f32) -> Levels {
    let mut start = 0usize;
    let mut levels = Levels::default();
    for _ in 0..80 {
        levels = analyzer.process(&sine_block(hz, amplitude, &mut start));
    }
    levels
}

#[test]
fn band_mapping_orders_bins_from_low_to_high() {
    assert_eq!(hz_to_band(0.0), 0);
    assert_eq!(hz_to_band(30.0), 0);
    assert_eq!(hz_to_band(MAX_HZ), BANDS - 1);
    assert_eq!(hz_to_band(30_000.0), BANDS - 1);

    let max_bin = FFT_SIZE / 2 - 1;
    let mut previous = 1;
    for band in 0..BANDS {
        let (first, last) = band_bins(band);
        assert!(
            first >= 1 && last <= max_bin,
            "band {band}: {first}..={last}"
        );
        assert!(first <= last, "band {band}: {first}..={last}");
        assert!(
            first >= previous,
            "band {band} starts before band {}",
            band - 1
        );
        previous = first;
    }
}

#[test]
fn sine_lands_in_expected_band() {
    // Each tone sits well inside its band, away from the band edges.
    for &(hz, expected) in &[
        (250.0f32, 10usize),
        (1000.0, 17),
        (4000.0, 24),
        (8000.0, 28),
    ] {
        assert_eq!(hz_to_band(hz), expected, "band table for {hz} Hz");

        let mut analyzer = Analyzer::new();
        let levels = settle(&mut analyzer, hz, 1.0);
        let peak = (0..BANDS)
            .max_by(|&a, &b| levels.bands[a].total_cmp(&levels.bands[b]))
            .expect("32 bands");
        assert_eq!(peak, expected, "{hz} Hz sine peaked in band {peak}");
        assert!(
            levels.bands[expected] > 0.95,
            "{hz} Hz sine should nearly fill its band, got {}",
            levels.bands[expected]
        );
        assert_eq!(
            (0..BANDS)
                .filter(|&b| levels.bands[b] == levels.bands[peak])
                .count(),
            1,
            "{hz} Hz sine should have one clear peak band"
        );
    }
}

#[test]
fn db_scaling_maps_amplitude_and_levels() {
    assert!((db_to_level(0.0) - 1.0).abs() < 1e-6);
    assert!((db_to_level(FLOOR_DB) - 0.0).abs() < 1e-6);
    assert!((db_to_level(-40.0) - 0.5).abs() < 1e-6);
    assert_eq!(db_to_level(-120.0), 0.0);
    assert_eq!(db_to_level(6.0), 1.0);
    assert!((level_to_db(0.5) - -40.0).abs() < 1e-6);
    assert!((level_to_db(1.0) - 0.0).abs() < 1e-6);
    assert!((level_to_db(0.0) - FLOOR_DB).abs() < 1e-6);

    assert!((amp_to_db(1.0) - 0.0).abs() < 1e-5);
    assert!((amp_to_db(0.1) - -20.0).abs() < 1e-4);
    assert!((amp_to_db(0.5) - -6.02).abs() < 0.01);
    assert_eq!(amp_to_db(0.0), FLOOR_DB);
    assert_eq!(amp_to_db(1e-9), FLOOR_DB);
    assert_eq!(amp_to_db(4.0), 0.0);
}

#[test]
fn full_scale_sine_reads_near_zero_db() {
    let band = hz_to_band(1000.0);

    let mut loud = Analyzer::new();
    let levels = settle(&mut loud, 1000.0, 1.0);
    let db = level_to_db(levels.bands[band]);
    assert!(db > -2.0 && db <= 0.001, "full scale sine read {db} dB");
    assert!(
        levels.loudness > 0.98,
        "full scale sine loudness {}",
        levels.loudness
    );
    assert!(!levels.silent);

    let mut half = Analyzer::new();
    let levels = settle(&mut half, 1000.0, 0.5);
    let db = level_to_db(levels.bands[band]);
    assert!(db > -8.0 && db < -4.0, "half amplitude sine read {db} dB");
    assert!(
        levels.rms > 0.34 && levels.rms < 0.37,
        "half amplitude RMS {}",
        levels.rms
    );
}

#[test]
fn smoothing_attacks_fast_and_releases_slow() {
    let mut up = Smoother::new(ATTACK, RELEASE);
    let rise = up.next(1.0);
    assert!(
        (rise - ATTACK).abs() < 1e-6,
        "first step from zero must use attack"
    );

    let mut down = Smoother::new(ATTACK, RELEASE);
    for _ in 0..200 {
        down.next(1.0);
    }
    let before = down.value;
    assert!(
        (before - 1.0).abs() < 1e-3,
        "attack should settle near the target"
    );
    let after = down.next(0.0);
    let fall = before - after;
    assert!(
        (after - before * (1.0 - RELEASE)).abs() < 1e-5,
        "fall step must use release"
    );
    assert!(fall > 0.0);
    assert!(
        rise > fall,
        "attack step {rise} must be larger than release step {fall}"
    );

    // The release is slower, so the value stays between the target and the old value.
    let mut held = Smoother::new(ATTACK, RELEASE);
    for target in [0.8f32, 0.3, 0.9, 0.0, 0.5] {
        let prev = held.value;
        let next = held.next(target);
        assert!(next >= prev.min(target) - 1e-6 && next <= prev.max(target) + 1e-6);
    }
}

#[test]
fn silence_detection_with_empty_blocks() {
    let mut analyzer = Analyzer::new();
    settle(&mut analyzer, 1000.0, 1.0);

    let empty = [0.0f32; BLOCK];
    let mut levels = Levels::default();
    for _ in 0..200 {
        levels = analyzer.process(&empty);
    }
    assert!(levels.silent, "a zero block is silence");
    assert_eq!(levels.rms, 0.0);
    assert!(
        levels.loudness < 0.01,
        "loudness must decay, got {}",
        levels.loudness
    );
    assert!(
        levels.bands.iter().all(|&band| band < 0.01),
        "all bands must decay, got {:?}",
        levels.bands
    );

    // One loud block wakes the meter again, even after a long silence.
    let mut start = 0usize;
    let loud = analyzer.process(&sine_block(1000.0, 1.0, &mut start));
    assert!(!loud.silent);
    assert!(loud.rms > 0.5, "loud block RMS {}", loud.rms);
    assert!(
        loud.loudness > 0.5,
        "loudness must rise fast, got {}",
        loud.loudness
    );
}

#[test]
fn reset_clears_state() {
    let mut analyzer = Analyzer::new();
    settle(&mut analyzer, 1000.0, 1.0);
    analyzer.reset();
    let levels = analyzer.process(&[0.0f32; BLOCK]);
    assert!(levels.silent);
    assert!(levels.loudness.abs() < 1e-6);
    assert!(levels.bands.iter().all(|&band| band.abs() < 1e-6));
}
