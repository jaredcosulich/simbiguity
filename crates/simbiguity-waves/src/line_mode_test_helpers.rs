//! Shared standing-mode seeding and zero-crossing frequency measurement helpers
//! used by both [`super::line_dispersion_tests`] and
//! [`super::line_damping_tests`].

use alloc::vec::Vec;
use core::f64::consts::PI;

use super::{End, Line, LineParams};

pub(super) const LENGTH: f64 = 1.0;
pub(super) const WAVE_SPEED: f64 = 100.0;

/// Sets `line.prev` to the zero-velocity leapfrog previous time level
/// `y⁻ = y + ½ (C²·Δ²y − μ²·Δ⁴y)` matching `line.cur` on a fixed-fixed grid.
fn seed_zero_velocity_prev(line: &mut Line) {
    let segments = line.params().segments;
    let stiffness = line.params().stiffness;
    let c2 = line.courant() * line.courant();
    let mu = stiffness * line.params().dt / (line.dx() * line.dx());
    let mu2 = mu * mu;
    let n = segments as isize;
    line.prev[0] = 0.0;
    line.prev[segments] = 0.0;
    for i in 1..n {
        let iu = i as usize;
        let at = |idx: isize| Line::at(&line.cur, idx, n, End::Fixed, End::Fixed);
        let here = line.cur[iu];
        let lap = at(i + 1) - 2.0 * here + at(i - 1);
        let bend = if stiffness > 0.0 {
            at(i + 2) - 4.0 * at(i + 1) + 6.0 * here - 4.0 * at(i - 1) + at(i - 2)
        } else {
            0.0
        };
        line.prev[iu] = here + 0.5 * (c2 * lap - mu2 * bend);
    }
}

/// Builds a fixed-fixed [`Line`] with optional bending stiffness seeded with
/// pure standing mode `mode` (`sin(n·π·x/L)`) and the matching zero-velocity
/// leapfrog previous step `y⁻ = y + ½ (C²·Δ²y − μ²·Δ⁴y)`.
pub(super) fn seed_pure_mode_with_stiffness(
    length: f64,
    wave_speed: f64,
    stiffness: f64,
    segments: usize,
    dt: f64,
    mode: u32,
) -> Line {
    let mut line = Line::new(LineParams {
        length,
        wave_speed,
        segments,
        dt,
        damping: 0.0,
        stiffness,
        left: End::Fixed,
        right: End::Fixed,
    })
    .unwrap_or_else(|e| panic!("{e}"));

    let dx = line.dx();
    let k = f64::from(mode) * PI / length;
    for i in 0..=segments {
        line.cur[i] = if i == 0 || i == segments {
            0.0
        } else {
            (k * i as f64 * dx).sin()
        };
    }
    seed_zero_velocity_prev(&mut line);
    line
}

/// Closed-form leapfrog discrete dispersion relation
/// `ω_num = (2/dt) · asin(√(C²·sin²(k·dx/2) + 4μ²·sin⁴(k·dx/2)))`.
pub(super) fn discrete_omega(line: &Line, mode: u32) -> f64 {
    let p = line.params();
    let k = f64::from(mode) * PI / p.length;
    let s = (0.5 * k * line.dx()).sin();
    let s2 = s * s;
    let c = line.courant();
    let mu = if p.stiffness > 0.0 {
        p.stiffness * p.dt / (line.dx() * line.dx())
    } else {
        0.0
    };
    let arg = (c * c * s2 + 4.0 * mu * mu * s2 * s2)
        .sqrt()
        .clamp(-1.0, 1.0);
    (2.0 / p.dt) * arg.asin()
}

/// Measures the angular frequency `ω` of a pure-mode [`Line`] from linearly
/// interpolated upward zero crossings at the first antinode `x = L / (2n)`,
/// returning `(omega, periods_timed)`.
pub(super) fn measure_mode_omega(line: &mut Line, mode: u32, min_periods: usize) -> (f64, usize) {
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

/// `seed_pure_mode_with_stiffness` pins both ends at zero, places the first
/// antinode at unit displacement, and sets `prev` to the exact zero-velocity
/// leapfrog step so advancing once mirrors `prev` on an undamped line.
#[test]
fn seed_pure_mode_sets_symmetric_zero_velocity_previous_step() {
    let segments = 32;
    let dx = LENGTH / segments as f64;
    let dt = 0.5 * dx / WAVE_SPEED;
    for stiffness in [0.0, 0.05] {
        let mut line =
            seed_pure_mode_with_stiffness(LENGTH, WAVE_SPEED, stiffness, segments, dt, 1);
        assert_eq!(line.cur[0], 0.0);
        assert_eq!(line.cur[segments], 0.0);
        assert_eq!(line.prev[0], 0.0);
        assert_eq!(line.prev[segments], 0.0);
        assert!((line.cur[segments / 2] - 1.0).abs() < 1e-12);
        let prev_before = line.prev.clone();
        line.advance();
        for (i, (&cur_val, &prev_val)) in line.cur.iter().zip(&prev_before).enumerate() {
            assert!(
                (cur_val - prev_val).abs() < 1e-12,
                "stiffness={stiffness}, node {i}: next={cur_val} vs prev={prev_val}"
            );
        }
    }
}
