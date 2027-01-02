use alloc::vec::Vec;
use core::f64::consts::{PI, TAU};

use simbiguity_math::float;

use crate::{welch_psd_with_window, Psd, Window};

const RATE_HZ: f64 = 1024.0;
const SEGMENT_LEN: usize = 1024;
const OVERLAP: usize = 512;
const SAMPLE_COUNT: usize = 8192;
const TONE_BIN: usize = 100;

/// Welch PSD of a unit-amplitude cosine at `(100 + bin_offset) * df_hz`
/// with starting phase `phase_rad`, sampled at 1024 Hz for 8192 samples
/// using 1024-sample segments with 50% overlap.
fn tone_psd_with_phase(window: Window, bin_offset: f64, phase_rad: f64) -> Psd {
    let df_hz = RATE_HZ / (SEGMENT_LEN as f64);
    let freq_hz = ((TONE_BIN as f64) + bin_offset) * df_hz;
    let step = TAU * freq_hz / RATE_HZ;
    let samples: Vec<f64> = (0..SAMPLE_COUNT)
        .map(|n| float::cos(step * (n as f64) + phase_rad))
        .collect();
    welch_psd_with_window(&samples, RATE_HZ, SEGMENT_LEN, OVERLAP, window)
        .expect("valid Welch PSD for unit cosine")
}

/// Welch PSD of a zero-phase unit cosine at `(100 + bin_offset) * df_hz`.
fn tone_psd(window: Window, bin_offset: f64) -> Psd {
    tone_psd_with_phase(window, bin_offset, 0.0)
}

/// Integrated bin power `psd.power[bin] * psd.df_hz` (units of `amplitude^2`).
fn bin_power(psd: &Psd, bin: usize) -> f64 {
    psd.power[bin] * psd.df_hz
}

/// Exact analytical equivalent noise bandwidth (in bins) of a periodic
/// generalized cosine window `w[n] = a0 - a1 cos(2*pi*n/N) + a2 cos(4*pi*n/N)`:
/// `ENBW = (a0^2 + a1^2 / 2 + a2^2 / 2) / a0^2`.
fn cosine_window_enbw(a0: f64, a1: f64, a2: f64) -> f64 {
    (a0 * a0 + 0.5 * (a1 * a1 + a2 * a2)) / (a0 * a0)
}

/// Relative error `|actual - expected| / expected` for positive `expected`.
fn rel_err(actual: f64, expected: f64) -> f64 {
    float::abs(actual - expected) / expected
}

/// Acceptance value: a bin-centred unit cosine under a Rectangular window
/// (ENBW = 1) puts peak * df_hz = A^2 / 2 = 0.500000 (<= 1e-9 relative) into
/// its single bin.
#[test]
fn rectangular_tone_fills_one_bin() {
    let psd = tone_psd(Window::Rectangular, 0.0);
    let expected = 0.5;
    let peak_power = bin_power(&psd, TONE_BIN);
    let err = rel_err(peak_power, expected);

    assert!(
        err <= 1e-9,
        "expected rectangular peak*df = {expected} (<= 1e-9 rel), got {peak_power} (rel_err = {err})"
    );
    let left = bin_power(&psd, TONE_BIN - 1);
    let right = bin_power(&psd, TONE_BIN + 1);
    assert!(
        left <= 1e-12 && right <= 1e-12,
        "expected rectangular neighbouring bins to vanish, got left={left}, right={right}"
    );
}

/// Acceptance value: a bin-centred unit cosine under a periodic Hann window
/// (ENBW = 1.5) puts peak * df_hz = (A^2 / 2) / 1.5 = 1/3 (~0.333333, <= 1e-9
/// relative) into its peak bin.
#[test]
fn hann_tone_peak_is_a_squared_over_three() {
    // Periodic Hann: w[n] = 0.5 - 0.5 * cos(2*pi*n/N) => ENBW = 1.5.
    let enbw = cosine_window_enbw(0.5, 0.5, 0.0);
    let expected = 0.5 / enbw;
    assert!(
        float::abs(expected - 0.333333) <= 1e-6,
        "closed-form Hann peak should match 0.333333, got {expected}"
    );

    let psd = tone_psd(Window::Hann, 0.0);
    let peak_power = bin_power(&psd, TONE_BIN);
    let err = rel_err(peak_power, expected);

    assert!(
        err <= 1e-9,
        "expected Hann peak*df = {expected} (<= 1e-9 rel), got {peak_power} (rel_err = {err})"
    );
}

/// Acceptance value: a bin-centred unit cosine under a periodic Hann window
/// leaks A^2 / 12 (~0.0833333, <= 1e-9 relative) into each of bins 99 and 101.
#[test]
fn hann_tone_leaks_a_squared_over_twelve_into_each_neighbour() {
    // Side lobes of periodic Hann have half the main-lobe amplitude (1/4 power):
    // (A^2 / 3) / 4 = A^2 / 12.
    let expected = 1.0 / 12.0;
    assert!(
        float::abs(expected - 0.0833333) <= 1e-7,
        "closed-form Hann neighbour power should match 0.0833333, got {expected}"
    );

    let psd = tone_psd(Window::Hann, 0.0);
    let left = bin_power(&psd, TONE_BIN - 1);
    let right = bin_power(&psd, TONE_BIN + 1);
    let left_err = rel_err(left, expected);
    let right_err = rel_err(right, expected);

    assert!(
        left_err <= 1e-9,
        "expected Hann bin 99 power = {expected} (<= 1e-9 rel), got {left} (rel_err = {left_err})"
    );
    assert!(
        right_err <= 1e-9,
        "expected Hann bin 101 power = {expected} (<= 1e-9 rel), got {right} (rel_err = {right_err})"
    );

    // Confirm the three bins hold A^2 / 2 = 0.5 together.
    let three_bin_sum = left + bin_power(&psd, TONE_BIN) + right;
    let sum_err = rel_err(three_bin_sum, 0.5);
    assert!(
        sum_err <= 1e-9,
        "expected Hann bins 99..=101 to sum to 0.5, got {three_bin_sum} (rel_err = {sum_err})"
    );
}

/// Acceptance value: a bin-centred unit cosine under a periodic Hamming window
/// yields measured ENBW = (A^2 / 2) / (peak * df_hz) = (0.54^2 + 0.46^2 / 2) / 0.54^2
/// (~1.362826, <= 1e-9 relative).
#[test]
fn hamming_tone_peak_matches_its_enbw() {
    let expected_enbw = cosine_window_enbw(0.54, 0.46, 0.0);
    assert!(
        float::abs(expected_enbw - 1.362826) <= 1e-6,
        "closed-form Hamming ENBW should match 1.362826, got {expected_enbw}"
    );

    let psd = tone_psd(Window::Hamming, 0.0);
    let measured_enbw = 0.5 / bin_power(&psd, TONE_BIN);
    let err = rel_err(measured_enbw, expected_enbw);

    assert!(
        err <= 1e-9,
        "expected Hamming ENBW = {expected_enbw} (<= 1e-9 rel), got {measured_enbw} (rel_err = {err})"
    );
}

/// Acceptance value: a bin-centred unit cosine under a periodic Blackman window
/// yields measured ENBW = (A^2 / 2) / (peak * df_hz) = (0.42^2 + 0.5^2 / 2 + 0.08^2 / 2) / 0.42^2
/// (~1.726757, <= 1e-9 relative).
#[test]
fn blackman_tone_peak_matches_its_enbw() {
    let expected_enbw = cosine_window_enbw(0.42, 0.5, 0.08);
    assert!(
        float::abs(expected_enbw - 1.726757) <= 1e-6,
        "closed-form Blackman ENBW should match 1.726757, got {expected_enbw}"
    );

    let psd = tone_psd(Window::Blackman, 0.0);
    let measured_enbw = 0.5 / bin_power(&psd, TONE_BIN);
    let err = rel_err(measured_enbw, expected_enbw);

    assert!(
        err <= 1e-9,
        "expected Blackman ENBW = {expected_enbw} (<= 1e-9 rel), got {measured_enbw} (rel_err = {err})"
    );
}

/// Acceptance value: for all four windows (Rectangular, Hann, Hamming, Blackman),
/// summing bin power over bins 98..=102 recovers the full tone power A^2 / 2 = 0.500000
/// (<= 1e-9 relative).
#[test]
fn tone_power_is_whole_within_its_main_lobe() {
    let expected = 0.5;
    for window in [
        Window::Rectangular,
        Window::Hann,
        Window::Hamming,
        Window::Blackman,
    ] {
        let psd = tone_psd(window, 0.0);
        let lobe_power: f64 = (TONE_BIN - 2..=TONE_BIN + 2)
            .map(|bin| bin_power(&psd, bin))
            .sum();
        let err = rel_err(lobe_power, expected);

        assert!(
            err <= 1e-9,
            "expected {window:?} main-lobe power (bins 98..=102) = {expected} (<= 1e-9 rel), got {lobe_power} (rel_err = {err})"
        );
    }
}

/// Acceptance value: a half-bin Hann tone at bin 100.5 reads 0.720506 (-1.4236 dB,
/// `(sinc(1/2) / (1 - 1/4))^2`, <= 1e-6 relative) of the on-bin Hann peak in each
/// of bins 100 and 101.
#[test]
fn half_bin_hann_tone_loses_the_scalloping_factor() {
    let sinc_half = float::sin(PI * 0.5) / (PI * 0.5);
    let amp_ratio = sinc_half / (1.0 - 0.25);
    let expected_ratio = amp_ratio * amp_ratio;
    assert!(
        float::abs(expected_ratio - 0.720506) <= 1e-6,
        "closed-form Hann scalloping factor should match 0.720506, got {expected_ratio}"
    );

    let on_bin_peak = tone_psd(Window::Hann, 0.0).power[TONE_BIN];

    for phase_rad in [0.0_f64, 0.7] {
        let half_bin = tone_psd_with_phase(Window::Hann, 0.5, phase_rad);
        for bin in [TONE_BIN, TONE_BIN + 1] {
            let ratio = half_bin.power[bin] / on_bin_peak;
            let err = rel_err(ratio, expected_ratio);

            assert!(
                err <= 1e-6,
                "expected half-bin Hann bin {bin} (phase={phase_rad}) ratio = {expected_ratio} (<= 1e-6 rel), got {ratio} (rel_err = {err})"
            );
        }
    }
}
