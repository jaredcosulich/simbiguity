//! Numerical dispersion verification for [`Line`]'s explicit leapfrog solver.
//!
//! For an ideal fixed-fixed 1D medium of length `L`, wave speed `c`, spacing
//! `dx`, and Courant number `C = c·dt/dx`, a standing mode with wavenumber
//! `k = n·π/L` oscillates under the centred second-order leapfrog update at
//!
//! ```text
//! ω_num = (2/dt) · asin(C · sin(k·dx/2))
//! ```
//!
//! Its relative error against the exact continuum frequency `ω = c·k` is
//! `−(1 − C²)(k·dx)²/24 + O(dx⁴)`: second-order convergent in `dx` for fixed
//! `C < 1`, and exact at the magic time step `C = 1`.

use alloc::vec::Vec;
use core::f64::consts::PI;

use super::{End, Line, LineParams};

const LENGTH: f64 = 1.0;
const WAVE_SPEED: f64 = 100.0;
const MIN_PERIODS: usize = 24;

/// Builds an ideal fixed-fixed [`Line`] seeded with pure standing mode `mode`
/// (`sin(n·π·x/L)`) and the matching zero-velocity leapfrog previous step
/// `y⁻ = y + ½ C² (y[i+1] − 2y[i] + y[i−1])`.
fn seed_pure_mode(segments: usize, courant: f64, mode: u32) -> Line {
    let dx = LENGTH / segments as f64;
    let dt = courant * dx / WAVE_SPEED;
    let mut line = Line::new(LineParams {
        length: LENGTH,
        wave_speed: WAVE_SPEED,
        segments,
        dt,
        damping: 0.0,
        stiffness: 0.0,
        left: End::Fixed,
        right: End::Fixed,
    })
    .unwrap_or_else(|e| panic!("{e}"));

    let k = f64::from(mode) * PI / LENGTH;
    for i in 0..=segments {
        line.cur[i] = if i == 0 || i == segments {
            0.0
        } else {
            (k * i as f64 * dx).sin()
        };
    }
    let c2 = line.courant() * line.courant();
    line.prev[0] = 0.0;
    line.prev[segments] = 0.0;
    for i in 1..segments {
        let lap = line.cur[i + 1] - 2.0 * line.cur[i] + line.cur[i - 1];
        line.prev[i] = line.cur[i] + 0.5 * c2 * lap;
    }
    line
}

/// Exact continuum angular frequency `ω = n·π·c/L` for standing mode `mode`.
fn exact_omega(mode: u32) -> f64 {
    f64::from(mode) * PI * WAVE_SPEED / LENGTH
}

/// Closed-form leapfrog discrete dispersion relation
/// `ω_num = (2/dt) · asin(C · sin(k·dx/2))`.
fn discrete_omega(line: &Line, mode: u32) -> f64 {
    let k = f64::from(mode) * PI / line.params().length;
    let arg = (line.courant() * (0.5 * k * line.dx()).sin()).clamp(-1.0, 1.0);
    (2.0 / line.params().dt) * arg.asin()
}

/// Measures the angular frequency `ω` of a pure-mode [`Line`] from linearly
/// interpolated upward zero crossings at the first antinode `x = L / (2n)`,
/// returning `(omega, periods_timed)`.
fn measure_mode_omega(line: &mut Line, mode: u32, min_periods: usize) -> (f64, usize) {
    let x_probe = line.params().length / (2.0 * f64::from(mode));
    let dt = line.params().dt;
    let period_est = 2.0 * PI / discrete_omega(line, mode);
    let total_steps = (((min_periods + 3) as f64 * period_est) / dt).ceil() as usize;

    let mut prev_y = line.sample(x_probe).unwrap_or_else(|e| panic!("{e}"));
    let mut crossings = Vec::with_capacity(min_periods + 4);
    for step in 1..=total_steps {
        line.advance();
        let y = line.sample(x_probe).unwrap_or_else(|e| panic!("{e}"));
        if prev_y < 0.0 && y >= 0.0 {
            let frac = -prev_y / (y - prev_y);
            crossings.push(((step - 1) as f64 + frac) * dt);
        }
        prev_y = y;
    }

    assert!(
        crossings.len() > min_periods,
        "expected more than {min_periods} crossings, got {}",
        crossings.len()
    );
    let periods = crossings.len() - 1;
    let avg_period = (crossings[periods] - crossings[0]) / periods as f64;
    (2.0 * PI / avg_period, periods)
}

/// At `N = 32`, `C = 0.5`, both mode 1 and mode 4 oscillate at the closed-form
/// leapfrog frequency `(2/dt) · asin(C · sin(k·dx/2))` to within 1e-3 relative
/// error, measured over at least 20 periods.
#[test]
fn leapfrog_mode_frequency_matches_discrete_dispersion() {
    for mode in [1, 4] {
        let mut line = seed_pure_mode(32, 0.5, mode);
        let expected = discrete_omega(&line, mode);
        let (measured, periods) = measure_mode_omega(&mut line, mode, MIN_PERIODS);
        assert!(periods >= 20, "mode {mode}: only {periods} periods timed");
        let rel_gap = (measured - expected) / expected;
        assert!(
            (rel_gap - 0.0).abs() < 1e-3,
            "mode {mode}: measured ω={measured:.8} vs discrete ω={expected:.8} (rel gap {rel_gap:.3e})"
        );
    }
}

/// At fixed `C = 0.5`, refining the grid through `N = 16, 32, 64` reduces the
/// relative frequency error against `n·π·c/L` at second order in `dx`: both
/// `log2(e₁₆ / e₃₂)` and `log2(e₃₂ / e₆₄)` land within `2.0 ± 0.1`.
#[test]
fn leapfrog_converges_at_second_order_in_dx() {
    let exact = exact_omega(1);
    let mut errors = [0.0; 3];
    for (idx, segments) in [16, 32, 64].into_iter().enumerate() {
        let mut line = seed_pure_mode(segments, 0.5, 1);
        let (measured, periods) = measure_mode_omega(&mut line, 1, MIN_PERIODS);
        assert!(periods >= 20, "N={segments}: only {periods} periods timed");
        assert!(
            measured < exact,
            "N={segments}: expected flat numerical dispersion ({measured} < {exact})"
        );
        errors[idx] = (measured - exact).abs() / exact;
    }

    let order_16_32 = (errors[0] / errors[1]).log2();
    let order_32_64 = (errors[1] / errors[2]).log2();
    assert!(
        (order_16_32 - 2.0).abs() <= 0.1,
        "observed order 16→32 = {order_16_32:.4} (errors: {errors:?})"
    );
    assert!(
        (order_32_64 - 2.0).abs() <= 0.1,
        "observed order 32→64 = {order_32_64:.4} (errors: {errors:?})"
    );
}

/// At the magic time step `C = 1` (`N = 32`), the leapfrog scheme has zero
/// numerical dispersion: the measured frequency matches `n·π·c/L` to round-off
/// (relative error `< 1e-9`).
#[test]
fn leapfrog_is_exact_at_courant_one() {
    for mode in [1, 4] {
        let mut line = seed_pure_mode(32, 1.0, mode);
        let exact = exact_omega(mode);
        let (measured, periods) = measure_mode_omega(&mut line, mode, MIN_PERIODS);
        assert!(periods >= 20, "mode {mode}: only {periods} periods timed");
        let rel_err = (measured - exact) / exact;
        assert!(
            (rel_err - 0.0).abs() < 1e-9,
            "mode {mode}: measured ω={measured:.12} vs exact ω={exact:.12} (rel err {rel_err:.3e})"
        );
    }
}
