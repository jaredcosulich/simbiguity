//! Analytic solution parameters and profile evaluation for Thacker's (1981)
//! 1D planar-surface oscillation in a parabolic bowl (SWASHES §4.2.1).

use simbiguity_rivers::GRAVITY;

pub const THACKER_NX: usize = 400;
pub const THACKER_NZ: usize = 4;
pub const THACKER_X_MIN: f64 = -2.0;
pub const THACKER_DX: f64 = 0.01;
pub const THACKER_H0: f64 = 0.5;
pub const THACKER_A: f64 = 1.0;
pub const THACKER_AMPLITUDE: f64 = 0.5;

/// Derived frequency and period for the 1D Thacker planar bowl oscillation.
#[derive(Debug, Clone, Copy)]
pub struct ThackerParams {
    /// Angular oscillation frequency `omega = sqrt(2 * g * h0) / a` (rad/s).
    pub omega: f64,
    /// Oscillation period `T = 2 * pi / omega` (s).
    pub period: f64,
}

impl ThackerParams {
    /// Computes `omega` and `period` from `GRAVITY`, `THACKER_H0`, and `THACKER_A`.
    pub fn compute() -> Self {
        let omega = (2.0 * GRAVITY * THACKER_H0).sqrt() / THACKER_A;
        let period = 2.0 * std::f64::consts::PI / omega;
        Self { omega, period }
    }

    /// Exact lens center `x*(t) = -A * cos(omega * t)` in metres.
    pub fn x_star(&self, t: f64) -> f64 {
        -THACKER_AMPLITUDE * (self.omega * t).cos()
    }

    /// Exact water depth `h(x, t) = max(0, h0 * (1 - ((x - x*(t)) / a)^2))` in metres.
    pub fn exact_depth(&self, x: f64, t: f64) -> f64 {
        let rel = (x - self.x_star(t)) / THACKER_A;
        (THACKER_H0 * (1.0 - rel * rel)).max(0.0)
    }
}

/// Cell-center x coordinate for column index `i` in `0..THACKER_NX`.
pub fn thacker_cell_x(i: usize) -> f64 {
    THACKER_X_MIN + (i as f64 + 0.5) * THACKER_DX
}

/// Parabolic bed elevation `z(x) = h0 * ((x / a)^2 - 1)` in metres.
pub fn thacker_bed_z(x: f64) -> f64 {
    THACKER_H0 * ((x / THACKER_A).powi(2) - 1.0)
}

/// Analytic Thacker frequency, period, and peak speed match SWASHES §4.2.1
/// table values (`omega = 3.132092 rad/s`, `T = 2.006067 s`) to 1e-6.
#[test]
fn thacker_params_matches_analytic_table() {
    let p = ThackerParams::compute();
    assert!((p.omega - 3.132_092).abs() <= 1e-6, "omega={:.9}", p.omega);
    assert!((p.period - 2.006_067).abs() <= 1e-6, "T={:.9}", p.period);
    assert!((THACKER_AMPLITUDE * p.omega - 1.566_046).abs() <= 1e-6);
}

/// Analytic Thacker lens peaks at `h0` at `x*(t)`, vanishes at and beyond the
/// moving shorelines `x*(t) +/- a`, and returns to its initial position after `T`.
#[test]
fn thacker_exact_depth_tracks_moving_lens_and_dry_shores() {
    let p = ThackerParams::compute();
    assert!((p.x_star(0.0) + THACKER_AMPLITUDE).abs() <= 1e-14);
    assert!(p.x_star(0.25 * p.period).abs() <= 1e-14);
    assert!((p.x_star(0.5 * p.period) - THACKER_AMPLITUDE).abs() <= 1e-14);
    assert!((p.x_star(p.period) + THACKER_AMPLITUDE).abs() <= 1e-14);

    assert!((p.exact_depth(-0.5, 0.0) - THACKER_H0).abs() <= 1e-14);
    assert_eq!(p.exact_depth(-1.5, 0.0), 0.0);
    assert_eq!(p.exact_depth(0.5, 0.0), 0.0);
    assert_eq!(p.exact_depth(1.2, 0.0), 0.0);
    assert!((p.exact_depth(0.5, 0.5 * p.period) - THACKER_H0).abs() <= 1e-14);
    assert_eq!(p.exact_depth(-1.0, 0.5 * p.period), 0.0);
}
