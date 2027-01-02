//! Closed-form analytical acceptance tests for `simbiguity_anim::Spring`.
//!
//! Pins `Spring::step` and `Spring::settling_time` in all three damping
//! regimes against the exact solutions of `x'' = −ω²(x − target) − 2ζω·x'`
//! released from rest with initial error `e₀ = 1` at `ω = 9 rad/s`:
//!
//! - Under-damped (`ζ < 1`): `e(t) = e^(−ζωt)·(cos(ω_d·t) + (ζω/ω_d)·sin(ω_d·t))`,
//!   `ω_d = ω·√(1 − ζ²)`.
//! - Critically damped (`ζ = 1`): `e(t) = (1 + ωt)·e^(−ωt)`, `v(t) = −ω²t·e^(−ωt)`.
//! - Over-damped (`ζ > 1`): `e(t) = c₁·e^(r₁t) + c₂·e^(r₂t)`,
//!   `r₁,₂ = −ω·(ζ ∓ √(ζ² − 1))`, `c₂ = −r₁/(r₂ − r₁)`, `c₁ = 1 − c₂`.

use std::f64::consts::{E, PI};

use simbiguity_anim::Spring;

const OMEGA: f64 = 9.0;

/// Releases a spring with stiffness `ω = 9 rad/s` and damping ratio `zeta`
/// from rest at `1.0` toward target `0.0`.
fn released(zeta: f64) -> Spring {
    let mut s = Spring::new(1.0, OMEGA, zeta);
    s.target = 0.0;
    s
}

/// Damped angular frequency `ω_d = ω·√(1 − ζ²)` for an under-damped spring.
fn damped_omega(zeta: f64) -> f64 {
    OMEGA * (1.0 - zeta * zeta).sqrt()
}

/// Envelope decay factor `e^(−half_cycles·πζ / √(1 − ζ²))` across `half_cycles`
/// half-periods of an under-damped spring.
fn under_damped_decay(zeta: f64, half_cycles: f64) -> f64 {
    (-half_cycles * PI * zeta / (1.0 - zeta * zeta).sqrt()).exp()
}

/// Advances `spring` over `total_t` seconds in `steps` equal increments.
fn step_many(spring: &mut Spring, total_t: f64, steps: usize) {
    let dt = total_t / steps as f64;
    for _ in 0..steps {
        spring.step(dt);
    }
}

/// Closed-form over-damped error `e(t) = c₁·e^(r₁t) + c₂·e^(r₂t)` released
/// from rest with unit initial error.
fn over_damped_error(zeta: f64, t: f64) -> f64 {
    let root = (zeta * zeta - 1.0).sqrt();
    let r1 = -OMEGA * (zeta - root);
    let r2 = -OMEGA * (zeta + root);
    let c2 = -r1 / (r2 - r1);
    let c1 = 1.0 - c2;
    c1 * (r1 * t).exp() + c2 * (r2 * t).exp()
}

/// Independently solves `(1 + x)·e^(−x) = tol` for `x > 0` by bisection.
fn critical_crossing_x(tol: f64) -> f64 {
    let mut lo = 0.0_f64;
    let mut hi = 32.0_f64;
    for _ in 0..100 {
        let mid = 0.5 * (lo + hi);
        if (1.0 + mid) * (-mid).exp() > tol {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// An under-damped spring (`ω = 9`, `ζ = 0.2`) stepped once to `π / ω_d = 0.356264 s`
/// overshoots to the exact `−e^(−πζ / √(1 − ζ²)) = −0.526621` within `±1e-9`.
#[test]
fn under_damped_spring_first_overshoot_is_exact() {
    let zeta = 0.2;
    let wd = damped_omega(zeta);
    let t_peak = PI / wd;
    let expected = -under_damped_decay(zeta, 1.0);

    assert!(
        (t_peak - 0.356264).abs() < 1e-6,
        "unexpected peak time {t_peak:.6}"
    );
    assert!(
        (expected - (-0.526621)).abs() < 1e-6,
        "unexpected closed-form overshoot {expected:.6}"
    );

    let mut s = released(zeta);
    s.step(t_peak);

    assert!(
        (s.value() - expected).abs() <= 1e-9,
        "expected {expected:.12}, got {:.12}",
        s.value()
    );
    assert!(
        s.velocity().abs() <= 1e-9,
        "velocity at turning point should vanish, got {:.12}",
        s.velocity()
    );
}

/// Stepping `π / ω_d` in 1000 small steps yields the exact same `−0.526621`
/// first overshoot as a single closed-form step within `±1e-9`.
#[test]
fn under_damped_overshoot_is_the_same_in_small_steps() {
    let zeta = 0.2;
    let wd = damped_omega(zeta);
    let t_peak = PI / wd;
    let expected = -under_damped_decay(zeta, 1.0);

    assert!(
        (expected - (-0.526621)).abs() < 1e-6,
        "unexpected closed-form overshoot {expected:.6}"
    );

    let mut single = released(zeta);
    single.step(t_peak);

    let mut many = released(zeta);
    step_many(&mut many, t_peak, 1000);

    assert!(
        (many.value() - expected).abs() <= 1e-9,
        "1000-step value {:.12} differed from closed form {expected:.12}",
        many.value()
    );
    assert!(
        (many.value() - single.value()).abs() <= 1e-9,
        "1000-step value {:.12} differed from single step {:.12}",
        many.value(),
        single.value()
    );
}

/// One full damped period later (`2π / ω_d = 0.712528 s`), the error returns
/// on the starting side reduced by the exact logarithmic-decrement ratio
/// `e^(−2πζ / √(1 − ζ²)) = 0.277329` within `±1e-9`.
#[test]
fn under_damped_peaks_shrink_by_the_logarithmic_decrement() {
    let zeta = 0.2;
    let wd = damped_omega(zeta);
    let t_period = 2.0 * PI / wd;
    let expected = under_damped_decay(zeta, 2.0);

    assert!(
        (t_period - 0.712528).abs() < 1e-6,
        "unexpected damped period {t_period:.6}"
    );
    assert!(
        (expected - 0.277329).abs() < 1e-5,
        "unexpected logarithmic decrement {expected:.6}"
    );

    let mut s = released(zeta);
    let initial_error = s.value();
    s.step(t_period);
    let ratio = s.value() / initial_error;

    assert!(
        (ratio - expected).abs() <= 1e-9,
        "expected ratio {expected:.12}, got {ratio:.12}"
    );
}

/// A critically damped spring (`ζ = 1`, `ω = 9`) at `t = 1 / ω` reads
/// `e = 2 / e = 0.735759` (±1e-9) and `v = −ω / e = −3.31091 s⁻¹` (±1e-8).
#[test]
fn critical_spring_reads_two_over_e_at_one_over_omega() {
    let t = 1.0 / OMEGA;
    let expected_value = 2.0 / E;
    let expected_velocity = -OMEGA / E;

    assert!(
        (expected_value - 0.735759).abs() < 1e-6,
        "unexpected 2/e = {expected_value:.6}"
    );
    assert!(
        (expected_velocity - (-3.31091)).abs() < 1e-5,
        "unexpected -omega/e = {expected_velocity:.5}"
    );

    let mut s = released(1.0);
    s.step(t);

    assert!(
        (s.value() - expected_value).abs() <= 1e-9,
        "expected value {expected_value:.12}, got {:.12}",
        s.value()
    );
    assert!(
        (s.velocity() - expected_velocity).abs() <= 1e-8,
        "expected velocity {expected_velocity:.12}, got {:.12}",
        s.velocity()
    );
}

/// For a critically damped spring (`ω = 9`), `settling_time(0.01)` returns the
/// exact crossing `x / ω = 0.737595 s` (±1e-6 s) where `(1 + x)·e^(−x) = 0.01`,
/// and stepping to that time lands on error `0.0100000` (±1e-9).
#[test]
fn critical_settling_time_is_the_exact_crossing() {
    let tol = 0.01;
    let expected_t = critical_crossing_x(tol) / OMEGA;

    assert!(
        (expected_t - 0.737595).abs() < 1e-6,
        "unexpected critical crossing time {expected_t:.6}"
    );

    let mut s = released(1.0);
    let t_settle = s.settling_time(tol);
    assert!(
        (t_settle - expected_t).abs() <= 1e-6,
        "expected settling_time {expected_t:.9} s, got {t_settle:.9} s"
    );

    s.step(t_settle);
    assert!(
        (s.value().abs() - tol).abs() <= 1e-9,
        "expected error {tol:.12} at settling_time, got {:.12}",
        s.value()
    );
}

/// An over-damped spring (`ω = 9`, `ζ = 2`) matches its two-exponential closed
/// form `c₁·e^(r₁t) + c₂·e^(r₂t)` at `0.5 s` (`0.322624`) and `1.0 s`
/// (`0.0966134`) within `±1e-9`.
#[test]
fn over_damped_spring_matches_the_two_exponentials() {
    let zeta = 2.0;
    let expected_half = over_damped_error(zeta, 0.5);
    let expected_one = over_damped_error(zeta, 1.0);

    assert!(
        (expected_half - 0.322624).abs() < 1e-6,
        "unexpected over-damped 0.5 s value {expected_half:.6}"
    );
    assert!(
        (expected_one - 0.0966134).abs() < 1e-6,
        "unexpected over-damped 1.0 s value {expected_one:.7}"
    );

    let mut half = released(zeta);
    half.step(0.5);
    assert!(
        (half.value() - expected_half).abs() <= 1e-9,
        "at 0.5 s: expected {expected_half:.12}, got {:.12}",
        half.value()
    );

    let mut full = released(zeta);
    full.step(1.0);
    assert!(
        (full.value() - expected_one).abs() <= 1e-9,
        "at 1.0 s: expected {expected_one:.12}, got {:.12}",
        full.value()
    );
}

/// Stepping an over-damped spring (`ω = 9`, `ζ = 2`) to `1.0 s` in 600 steps
/// of `1/600 s` agrees with a single `1.0 s` step and the closed-form value
/// `0.0966134` within `±1e-9`.
#[test]
fn over_damped_small_steps_match_one_step() {
    let zeta = 2.0;
    let expected = over_damped_error(zeta, 1.0);

    assert!(
        (expected - 0.0966134).abs() < 1e-6,
        "unexpected over-damped 1.0 s value {expected:.7}"
    );

    let mut single = released(zeta);
    single.step(1.0);

    let mut many = released(zeta);
    step_many(&mut many, 1.0, 600);

    assert!(
        (many.value() - expected).abs() <= 1e-9,
        "600-step value {:.12} differed from closed form {expected:.12}",
        many.value()
    );
    assert!(
        (many.value() - single.value()).abs() <= 1e-9,
        "600-step value {:.12} differed from single step {:.12}",
        many.value(),
        single.value()
    );
}
