use core::f64::consts::{FRAC_1_SQRT_2, PI};

use simbiguity_math::float;

use crate::{filtfilt, rms, sample_sine, Cascade};

/// Deterministic integer power for `no_std` closed-form Butterworth checks.
fn pow_usize(mut base: f64, mut exp: usize) -> f64 {
    let mut acc = 1.0;
    while exp > 0 {
        if exp & 1 == 1 {
            acc *= base;
        }
        base *= base;
        exp >>= 1;
    }
    acc
}

/// Butterworth magnitude `1 / sqrt(1 + ratio^(2 * order))` from a pre-warped
/// tangent frequency ratio.
fn butterworth_gain_from_ratio(ratio: f64, order: usize) -> f64 {
    1.0 / float::sqrt(1.0 + pow_usize(ratio, 2 * order))
}

/// Exact bilinear-transform magnitude `|H(f)|` of an order-`N` Butterworth low-pass
/// pre-warped to `cutoff_hz` at sample rate `rate_hz`:
/// `1 / sqrt(1 + (tan(pi * f / fs) / tan(pi * fc / fs))^(2N))`.
fn bilinear_butterworth_low_pass_gain(
    freq_hz: f64,
    cutoff_hz: f64,
    rate_hz: f64,
    order: usize,
) -> f64 {
    let ratio = float::tan(PI * freq_hz / rate_hz) / float::tan(PI * cutoff_hz / rate_hz);
    butterworth_gain_from_ratio(ratio, order)
}

/// Exact bilinear-transform magnitude `|H(f)|` of an order-`N` Butterworth high-pass
/// pre-warped to `cutoff_hz` at sample rate `rate_hz`:
/// `1 / sqrt(1 + (tan(pi * fc / fs) / tan(pi * f / fs))^(2N))`.
fn bilinear_butterworth_high_pass_gain(
    freq_hz: f64,
    cutoff_hz: f64,
    rate_hz: f64,
    order: usize,
) -> f64 {
    let ratio = float::tan(PI * cutoff_hz / rate_hz) / float::tan(PI * freq_hz / rate_hz);
    butterworth_gain_from_ratio(ratio, order)
}

/// Worst relative magnitude error of `cascade.gain_at(f, rate_hz)` against
/// `expected(f)` across `freqs`.
fn worst_cascade_rel_err(
    cascade: &Cascade,
    freqs: &[f64],
    rate_hz: f64,
    expected: impl Fn(f64) -> f64,
) -> f64 {
    let mut worst = 0.0_f64;
    for &freq in freqs {
        let gain = cascade.gain_at(freq, rate_hz).expect("valid gain");
        let target = expected(freq);
        let rel_err = float::abs(gain - target) / target;
        worst = worst.max(rel_err);
    }
    worst
}

/// Steady-state sinusoid peak amplitude estimated from a trimmed slice as `rms * sqrt(2)`.
fn steady_state_sine_amplitude(samples: &[f64]) -> f64 {
    rms(samples).expect("valid rms") * float::sqrt(2.0)
}

/// Acceptance value: Butterworth low-pass cascades of orders 2, 4 and 6 match the exact bilinear-transform magnitude at 15, 30, 60 and 90 Hz (worst relative error <= 1e-9).
#[test]
fn butterworth_low_pass_matches_bilinear_closed_form() {
    let rate = 200.0;
    let cutoff = 30.0;
    let freqs = [15.0_f64, 30.0, 60.0, 90.0];
    let mut worst_rel_err = 0.0_f64;

    for order in [2usize, 4, 6] {
        let cascade = Cascade::butterworth_low_pass(rate, cutoff, order)
            .expect("valid butterworth low-pass cascade");
        let err = worst_cascade_rel_err(&cascade, &freqs, rate, |f| {
            bilinear_butterworth_low_pass_gain(f, cutoff, rate, order)
        });
        worst_rel_err = worst_rel_err.max(err);
    }

    assert!(
        worst_rel_err <= 1e-9,
        "expected worst relative error <= 1e-9 across orders 2/4/6, got {worst_rel_err}"
    );

    // Cross-check the documented twice-cutoff (60 Hz) table values against the closed form.
    let exp_2 = bilinear_butterworth_low_pass_gain(60.0, cutoff, rate, 2);
    let exp_4 = bilinear_butterworth_low_pass_gain(60.0, cutoff, rate, 4);
    let exp_6 = bilinear_butterworth_low_pass_gain(60.0, cutoff, rate, 6);
    assert!(
        float::abs(exp_2 - 0.135773) <= 1e-6,
        "order-2 closed form at 60 Hz = {exp_2}"
    );
    assert!(
        float::abs(exp_4 - 0.0187772) <= 1e-7,
        "order-4 closed form at 60 Hz = {exp_4}"
    );
    assert!(
        float::abs(exp_6 - 0.00257371) <= 1e-7,
        "order-6 closed form at 60 Hz = {exp_6}"
    );
}

/// Acceptance value: a 4th-order Butterworth low-pass at 30 Hz (fs = 200 Hz) has gain 0.0187772 +- 1e-7 at twice the cutoff (60 Hz).
#[test]
fn butterworth_order4_attenuates_twice_cutoff() {
    let rate = 200.0;
    let cutoff = 30.0;
    let freq = 60.0;
    let cascade =
        Cascade::butterworth_low_pass(rate, cutoff, 4).expect("valid 4th-order butterworth lp");
    let gain = cascade.gain_at(freq, rate).expect("valid gain");
    let expected = bilinear_butterworth_low_pass_gain(freq, cutoff, rate, 4);

    assert!(
        float::abs(expected - 0.0187772) <= 1e-7,
        "closed form at 60 Hz should match 0.0187772 +- 1e-7, got {expected}"
    );
    assert!(
        float::abs(gain - 0.0187772) <= 1e-7,
        "expected order-4 gain 0.0187772 +- 1e-7 at 60 Hz, got {gain}"
    );
    assert!(
        float::abs(gain - expected) <= 1e-9,
        "expected order-4 gain to match closed form {expected} within 1e-9, got {gain}"
    );
}

/// Acceptance value: Butterworth low-pass cascades of orders 2, 4, 6 and 8 all have cutoff gain 1/sqrt(2) (~0.7071068) within 1e-9.
#[test]
#[allow(clippy::approx_constant)]
fn butterworth_cutoff_is_half_power_at_every_order() {
    let rate = 200.0;
    let cutoff = 30.0;

    for order in [2usize, 4, 6, 8] {
        let cascade = Cascade::butterworth_low_pass(rate, cutoff, order)
            .expect("valid butterworth low-pass cascade");
        let gain = cascade.gain_at(cutoff, rate).expect("valid cutoff gain");
        let expected = bilinear_butterworth_low_pass_gain(cutoff, cutoff, rate, order);

        assert!(
            float::abs(expected - 0.7071068) <= 1e-7,
            "order-{order} closed form at cutoff should match 0.7071068 +- 1e-7, got {expected}"
        );
        assert!(
            float::abs(gain - expected) <= 1e-9,
            "order-{order} cutoff gain {gain} differed from closed form {expected}"
        );
        assert!(
            float::abs(gain - FRAC_1_SQRT_2) <= 1e-9,
            "order-{order} cutoff gain {gain} differed from 1/sqrt(2)"
        );
    }
}

/// Acceptance value: filtering a unit 60 Hz sine through a 4th-order 30 Hz Butterworth low-pass yields steady-state amplitude 0.0187772 +- 1%.
#[test]
fn butterworth_order4_time_domain_matches_closed_form() {
    let rate = 200.0;
    let cutoff = 30.0;
    let freq = 60.0;
    let n = 4000usize; // 20 s at 200 Hz; second half is 600 exact 60 Hz cycles.

    let cascade =
        Cascade::butterworth_low_pass(rate, cutoff, 4).expect("valid 4th-order butterworth lp");
    let sig = sample_sine(freq, 1.0, 0.0, rate, n).expect("valid 60 Hz sine");
    let out = cascade.apply(&sig).expect("valid apply");
    let steady_amp = steady_state_sine_amplitude(&out[n / 2..]);
    let expected = bilinear_butterworth_low_pass_gain(freq, cutoff, rate, 4);

    assert!(
        float::abs(expected - 0.0187772) <= 1e-7,
        "closed form at 60 Hz should match 0.0187772 +- 1e-7, got {expected}"
    );
    let rel_err = float::abs(steady_amp - expected) / expected;
    assert!(
        rel_err <= 0.01,
        "expected steady-state amplitude {expected} +- 1%, got {steady_amp} (rel_err = {rel_err})"
    );
}

/// Acceptance value: zero-phase filtfilt with a 4th-order 30 Hz Butterworth low-pass passes a unit 30 Hz sine at amplitude 0.5000 +- 0.5%.
#[test]
fn filtfilt_order4_passes_half_amplitude_at_cutoff() {
    let rate = 200.0;
    let cutoff = 30.0;
    let n = 4000usize; // 20 s at 200 Hz; middle half excludes odd-reflection edge transients.

    let cascade =
        Cascade::butterworth_low_pass(rate, cutoff, 4).expect("valid 4th-order butterworth lp");
    let sig = sample_sine(cutoff, 1.0, 0.0, rate, n).expect("valid 30 Hz sine");
    let out = filtfilt(&cascade, &sig).expect("valid filtfilt");
    let steady_amp = steady_state_sine_amplitude(&out[n / 4..3 * n / 4]);
    let single = bilinear_butterworth_low_pass_gain(cutoff, cutoff, rate, 4);
    let expected = single * single;

    assert!(
        float::abs(expected - 0.5) <= 1e-7,
        "squared cutoff gain should match 0.5000 +- 1e-7, got {expected}"
    );
    let rel_err = float::abs(steady_amp - expected) / expected;
    assert!(
        rel_err <= 0.005,
        "expected filtfilt cutoff amplitude {expected} +- 0.5%, got {steady_amp} (rel_err = {rel_err})"
    );
}

/// Acceptance value: a 4th-order Butterworth high-pass matches the bilinear closed form with the tan ratio inverted across 15, 30, 60 and 90 Hz (worst relative error <= 1e-9).
#[test]
fn butterworth_high_pass_mirrors_low_pass() {
    let rate = 200.0;
    let cutoff = 30.0;
    let order = 4usize;
    let freqs = [15.0_f64, 30.0, 60.0, 90.0];

    let cascade = Cascade::butterworth_high_pass(rate, cutoff, order)
        .expect("valid 4th-order butterworth hp");
    let worst_rel_err = worst_cascade_rel_err(&cascade, &freqs, rate, |f| {
        bilinear_butterworth_high_pass_gain(f, cutoff, rate, order)
    });

    assert!(
        worst_rel_err <= 1e-9,
        "expected worst high-pass relative error <= 1e-9, got {worst_rel_err}"
    );
}
