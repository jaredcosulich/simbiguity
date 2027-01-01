//! Stiff-string dispersion relations and audio-rate pre-warp solver for
//! [`crate::WaveString`].
//!
//! A real piano wire has bending stiffness `κ` large enough that a naive
//! audio-rate grid either breaks `C² + 4μ² ≤ 1` or suffers several cents of
//! numerical dispersion at the 10th partial. Pre-warping `(c', κ')` with a
//! small substep count `k` matches Fletcher's continuum partials `f₁` and
//! `f₁₀` exactly on the discrete leapfrog grid at the same node-update budget
//! as a flexible guitar string.

use core::f64::consts::{LN_2, PI};

use simbiguity_math::float::{abs, asin, floor, sin, sqrt};

use crate::error::WaveError;
use crate::string::StringParams;

/// Maximum internal substeps per audio sample searched by
/// [`search_audio_stiff_grid`].
const MAX_AUDIO_SUBSTEPS: usize = 16;

/// Target upper partial anchored by the two-partial pre-warp solve.
const PREWARP_ANCHOR_PARTIAL: u32 = 10;

/// Strict partial-accuracy target in cents while the substep count is small.
const PREWARP_STRICT_CENTS: f64 = 0.15;

/// Substep count up to which [`PREWARP_STRICT_CENTS`] is pursued before
/// relaxing to [`PREWARP_RELAXED_CENTS`].
const PREWARP_STRICT_MAX_SUBSTEPS: usize = 4;

/// Relaxed partial-accuracy target in cents for very stiff treble strings.
const PREWARP_RELAXED_CENTS: f64 = 1.0;

/// Safety margin below `C² + 4μ² = 1` so rounding never trips [`crate::Line::new`].
const STABILITY_SQ_LIMIT: f64 = 1.0 - 1e-6;

/// A candidate pre-warped audio-rate grid at a fixed substep `dt`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct PrewarpedGrid {
    segments: usize,
    c_prime: f64,
    kappa_prime: f64,
    max_err_cents: f64,
}

/// Geometry and two-mode target frequencies for a single pre-warp solve.
#[derive(Debug, Clone, Copy)]
struct PrewarpTarget {
    dx: f64,
    dt: f64,
    f_low: f64,
    f_high: f64,
    s1_sq: f64,
    s2_sq: f64,
}

/// Fletcher's stiff-string partial frequency `n·(c/2L)·√(1 + B·n²)` in Hz,
/// where `B = π²κ²/(c²L²)`.
pub(crate) fn fletcher_frequency(length: f64, wave_speed: f64, stiffness: f64, n: u32) -> f64 {
    let n = f64::from(n);
    let b = PI * PI * stiffness * stiffness / (wave_speed * wave_speed * length * length);
    n * wave_speed / (2.0 * length) * sqrt(1.0 + b * n * n)
}

/// Leapfrog discrete harmonic frequency in Hz for mode `n` on a fixed-fixed
/// grid of `segments` cells with time step `dt`, Courant number `courant`, and
/// stiffness number `mu = κ·dt/dx²`.
pub(crate) fn discrete_mode_frequency(
    segments: usize,
    dt: f64,
    courant: f64,
    mu: f64,
    n: u32,
) -> f64 {
    let theta = f64::from(n) * PI / (2.0 * segments as f64);
    let s = abs(sin(theta));
    let arg = if mu > 0.0 {
        let s2 = s * s;
        sqrt(courant * courant * s2 + 4.0 * mu * mu * s2 * s2)
    } else {
        courant * s
    };
    let clamped = simbiguity_math::clamp_f64(arg, 0.0, 1.0);
    asin(clamped) / (PI * dt)
}

/// Searches `substeps = 1..=MAX_AUDIO_SUBSTEPS` for a pre-warped stable grid
/// whose discrete partials match Fletcher's formula at `sample_rate`.
pub(crate) fn search_audio_stiff_grid(
    length: f64,
    wave_speed: f64,
    stiffness: f64,
    sample_rate: f64,
) -> Result<StringParams, WaveError> {
    let mut best: Option<(f64, StringParams)> = None;
    let mut fallback: Option<StringParams> = None;

    for substeps in 1..=MAX_AUDIO_SUBSTEPS {
        let dt = 1.0 / (substeps as f64 * sample_rate);
        let n_hi = max_stable_segments(length, wave_speed, stiffness, dt).min(1_000_000);
        if n_hi < 2 {
            continue;
        }
        if fallback.is_none() {
            fallback = Some(StringParams {
                length,
                wave_speed,
                damping: 0.0,
                stiffness,
                segments: n_hi,
                dt,
                substeps,
                solver_warp: None,
            });
        }

        if let Some(grid) = find_prewarped_grid(length, wave_speed, stiffness, dt, n_hi) {
            let candidate = StringParams {
                length,
                wave_speed,
                damping: 0.0,
                stiffness,
                segments: grid.segments,
                dt,
                substeps,
                solver_warp: Some((grid.c_prime, grid.kappa_prime)),
            };
            let target_cents = if substeps <= PREWARP_STRICT_MAX_SUBSTEPS {
                PREWARP_STRICT_CENTS
            } else {
                PREWARP_RELAXED_CENTS
            };
            if grid.max_err_cents <= target_cents {
                return Ok(candidate);
            }
            let replace = match &best {
                Some((prev_err, _)) => grid.max_err_cents < *prev_err,
                None => true,
            };
            if replace {
                best = Some((grid.max_err_cents, candidate));
            }
        }
    }

    if let Some((_, params)) = best {
        return Ok(params);
    }
    fallback.ok_or(WaveError::InvalidParameter(
        "segments (string too short or too long for this sample rate)",
    ))
}

/// Largest segment count `N` satisfying `C² + 4μ² ≤ 1` for un-warped
/// `(length, wave_speed, stiffness, dt)`.
fn max_stable_segments(length: f64, wave_speed: f64, stiffness: f64, dt: f64) -> usize {
    let a = (wave_speed * dt / length) * (wave_speed * dt / length);
    let mu_unit = stiffness * dt / (length * length);
    let b = 4.0 * mu_unit * mu_unit;
    let n_sq = 2.0 / (a + sqrt(a * a + 4.0 * b));
    floor(sqrt(n_sq)) as usize
}

/// Finds the finest pre-warped stable segment count `≤ n_hi` for substep `dt`.
fn find_prewarped_grid(
    length: f64,
    wave_speed: f64,
    stiffness: f64,
    dt: f64,
    n_hi: usize,
) -> Option<PrewarpedGrid> {
    let f1 = fletcher_frequency(length, wave_speed, stiffness, 1);
    let nyquist_cap = 0.45 / dt;
    if !(f1 > 0.0 && f1 < nyquist_cap) {
        return None;
    }

    for segments in (3..=n_hi).rev() {
        let mut anchor = PREWARP_ANCHOR_PARTIAL.min((segments - 1) as u32);
        while anchor >= 2
            && fletcher_frequency(length, wave_speed, stiffness, anchor) >= nyquist_cap
        {
            anchor -= 1;
        }
        if anchor < 2 {
            break;
        }
        let f_anchor = fletcher_frequency(length, wave_speed, stiffness, anchor);
        let Some((c_prime, kappa_prime)) =
            solve_prewarp(length, segments, dt, 1, f1, anchor, f_anchor)
        else {
            continue;
        };
        let max_err_cents = max_partial_error_cents(
            length,
            wave_speed,
            stiffness,
            segments,
            dt,
            c_prime,
            kappa_prime,
            anchor,
        );
        return Some(PrewarpedGrid {
            segments,
            c_prime,
            kappa_prime,
            max_err_cents,
        });
    }
    None
}

/// Worst absolute pitch error in cents across partials `1..=anchor` between
/// the pre-warped discrete grid `(c_prime, kappa_prime)` and Fletcher's
/// physical formula, evaluated via the exact `sin(π·f·dt)` dispersion
/// residual linearized around each target partial (no `asin` or `ln`).
#[allow(clippy::too_many_arguments)]
fn max_partial_error_cents(
    length: f64,
    wave_speed: f64,
    stiffness: f64,
    segments: usize,
    dt: f64,
    c_prime: f64,
    kappa_prime: f64,
    anchor: u32,
) -> f64 {
    let dx = length / segments as f64;
    let c2 = (c_prime * dt / dx) * (c_prime * dt / dx);
    let mu4 = 4.0 * (kappa_prime * dt / (dx * dx)) * (kappa_prime * dt / (dx * dx));
    let mut max_err_cents = 0.0_f64;
    for n in 1..=anchor {
        let target = fletcher_frequency(length, wave_speed, stiffness, n);
        let theta = f64::from(n) * PI / (2.0 * segments as f64);
        let s = sin(theta);
        let s2 = s * s;
        let arg = sqrt(c2 * s2 + mu4 * s2 * s2);
        let sin_t = sin(PI * target * dt);
        let cos_t = sqrt((1.0 - sin_t * sin_t).max(1e-12));
        let df_rel = abs(arg - sin_t) / (PI * target * dt * cos_t);
        let cents = (1200.0 / LN_2) * df_rel;
        if cents > max_err_cents {
            max_err_cents = cents;
        }
    }
    max_err_cents
}

/// Solves for pre-warped `(c', κ')` so [`discrete_mode_frequency`] matches
/// `(f_low, f_high)` at modes `(n_low, n_high)` by exact algebraic inversion
/// of `sin²(π·f·dt) = C'²·s² + 4μ'²·s⁴`.
fn solve_prewarp(
    length: f64,
    segments: usize,
    dt: f64,
    n_low: u32,
    f_low: f64,
    n_high: u32,
    f_high: f64,
) -> Option<(f64, f64)> {
    let s1 = sin(f64::from(n_low) * PI / (2.0 * segments as f64));
    let s2 = sin(f64::from(n_high) * PI / (2.0 * segments as f64));
    let s1_sq = s1 * s1;
    let s2_sq = s2 * s2;
    if !(s2_sq > s1_sq && s1_sq > 0.0) {
        return None;
    }

    let target = PrewarpTarget {
        dx: length / segments as f64,
        dt,
        f_low,
        f_high,
        s1_sq,
        s2_sq,
    };
    let (c_p, k_p) = closed_form_prewarp(&target)?;

    let cour = c_p * target.dt / target.dx;
    let mu = k_p * target.dt / (target.dx * target.dx);
    if c_p > 0.0 && k_p > 0.0 && cour * cour + 4.0 * mu * mu <= STABILITY_SQ_LIMIT {
        Some((c_p, k_p))
    } else {
        None
    }
}

/// Exact algebraic inversion of `sin²(π·f·dt) = C'²·s² + 4μ'²·s⁴` at two
/// anchor modes, checking positivity and the stiff CFL bound.
fn closed_form_prewarp(target: &PrewarpTarget) -> Option<(f64, f64)> {
    let sin_y1 = sin(PI * target.f_low * target.dt);
    let sin_y2 = sin(PI * target.f_high * target.dt);
    let y1 = sin_y1 * sin_y1;
    let y2 = sin_y2 * sin_y2;

    let mu4 = (y2 / target.s2_sq - y1 / target.s1_sq) / (target.s2_sq - target.s1_sq);
    let c2 = y1 / target.s1_sq - target.s1_sq * mu4;
    if !(c2.is_finite()
        && mu4.is_finite()
        && c2 > 0.0
        && mu4 > 0.0
        && c2 + mu4 <= STABILITY_SQ_LIMIT)
    {
        return None;
    }

    let c_p = sqrt(c2) * target.dx / target.dt;
    let k_p = sqrt(0.25 * mu4) * target.dx * target.dx / target.dt;
    Some((c_p, k_p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::SAMPLE_RATE;

    const STEEL_C4_LENGTH: f64 = 0.62;
    const STEEL_C4_SPEED: f64 = 324.4212;
    const STEEL_C4_STIFFNESS: f64 = 1.261886;

    /// `discrete_mode_frequency` returns 0 for mode 0, hits the exact Nyquist
    /// frequency `1 / (2·dt)` at `n = segments, C = 1`, clamps out-of-range
    /// `asin` arguments without producing NaN, and raises pitch when `mu > 0`.
    #[test]
    fn discrete_mode_frequency_handles_zero_nyquist_and_stiffness() {
        let dt = 1.0e-3;
        assert_eq!(discrete_mode_frequency(32, dt, 0.5, 0.0, 0), 0.0);

        let nyquist = 0.5 / dt;
        let at_nyquist = discrete_mode_frequency(32, dt, 1.0, 0.0, 32);
        assert!(
            (at_nyquist - nyquist).abs() < 1e-12,
            "at_nyquist={at_nyquist} expected={nyquist}"
        );

        let clamped = discrete_mode_frequency(32, dt, 1.0 + 1e-9, 0.0, 32);
        assert!(
            clamped.is_finite() && (clamped - nyquist).abs() < 1e-12,
            "clamped={clamped}"
        );

        let flex = discrete_mode_frequency(32, dt, 0.5, 0.0, 4);
        let stiff = discrete_mode_frequency(32, dt, 0.5, 0.2, 4);
        assert!(stiff > flex, "stiff={stiff} should exceed flex={flex}");
    }

    /// Fletcher's stiff-string formula reproduces the published middle-C steel
    /// wire partials (f1 = 261.6808 Hz, f5 = 1314.4866 Hz, f10 = 2666.6313 Hz,
    /// f15 = 4092.3601 Hz) and collapses to `n·c/2L` when stiffness is zero.
    #[test]
    fn fletcher_frequency_matches_steel_c4_reference_partials() {
        let f1 = fletcher_frequency(STEEL_C4_LENGTH, STEEL_C4_SPEED, STEEL_C4_STIFFNESS, 1);
        let f5 = fletcher_frequency(STEEL_C4_LENGTH, STEEL_C4_SPEED, STEEL_C4_STIFFNESS, 5);
        let f10 = fletcher_frequency(STEEL_C4_LENGTH, STEEL_C4_SPEED, STEEL_C4_STIFFNESS, 10);
        let f15 = fletcher_frequency(STEEL_C4_LENGTH, STEEL_C4_SPEED, STEEL_C4_STIFFNESS, 15);
        assert!((f1 - 261.6808).abs() < 5e-4, "f1={f1}");
        assert!((f5 - 1314.4866).abs() < 5e-4, "f5={f5}");
        assert!((f10 - 2666.6313).abs() < 5e-4, "f10={f10}");
        assert!((f15 - 4092.3601).abs() < 5e-4, "f15={f15}");

        let cents_10 = 1200.0 * (f10 / (10.0 * f1)).log2();
        assert!((cents_10 - 32.65).abs() < 0.01, "cents_10={cents_10}");
        assert!((fletcher_frequency(0.65, 143.0, 0.0, 5) - 550.0).abs() < 1e-12);
    }

    /// `max_stable_segments` returns the largest segment count satisfying
    /// `C² + 4μ² ≤ 1` and ensures `N + 1` exceeds the stability bound.
    #[test]
    fn max_stable_segments_stays_within_stiff_cfl_limit() {
        for substeps in [1_usize, 2, 4] {
            let dt = 1.0 / (substeps as f64 * SAMPLE_RATE);
            let n = max_stable_segments(STEEL_C4_LENGTH, STEEL_C4_SPEED, STEEL_C4_STIFFNESS, dt);
            assert!(n >= 2);
            let check = |segs: usize| {
                let dx = STEEL_C4_LENGTH / segs as f64;
                let c = STEEL_C4_SPEED * dt / dx;
                let mu = STEEL_C4_STIFFNESS * dt / (dx * dx);
                c * c + 4.0 * mu * mu
            };
            assert!(check(n) <= 1.0 + 1e-12, "substeps={substeps} n={n}");
            assert!(check(n + 1) > 1.0, "substeps={substeps} n+1={}", n + 1);
        }
    }

    /// `solve_prewarp` pins both anchor partials (1 and 10) of the steel C4
    /// string to Fletcher's continuum values within sub-nanohertz accuracy on
    /// `N = 100, k = 2`, while rejecting degenerate mode pairs.
    #[test]
    fn solve_prewarp_pins_low_and_high_partials_within_stability_limit() {
        let dt = 1.0 / (2.0 * SAMPLE_RATE);
        let f1 = fletcher_frequency(STEEL_C4_LENGTH, STEEL_C4_SPEED, STEEL_C4_STIFFNESS, 1);
        let f10 = fletcher_frequency(STEEL_C4_LENGTH, STEEL_C4_SPEED, STEEL_C4_STIFFNESS, 10);
        let (c_p, k_p) = solve_prewarp(STEEL_C4_LENGTH, 100, dt, 1, f1, 10, f10)
            .unwrap_or_else(|| panic!("expected pre-warp solution at N=100, k=2"));

        let dx = STEEL_C4_LENGTH / 100.0;
        let cour = c_p * dt / dx;
        let mu = k_p * dt / (dx * dx);
        assert!(cour * cour + 4.0 * mu * mu <= 1.0);
        let got_f1 = discrete_mode_frequency(100, dt, cour, mu, 1);
        let got_f10 = discrete_mode_frequency(100, dt, cour, mu, 10);
        assert!((got_f1 - f1).abs() < 1e-6, "got_f1={got_f1} vs {f1}");
        assert!((got_f10 - f10).abs() < 1e-6, "got_f10={got_f10} vs {f10}");

        // Equal modes have zero denominator and must return None.
        assert_eq!(solve_prewarp(STEEL_C4_LENGTH, 100, dt, 1, f1, 1, f1), None);
    }

    /// `find_prewarped_grid` selects `N = 100` at `k = 2` for the steel C4
    /// piano string with max partial error well below 0.15 cents across
    /// partials 1..=10, and returns `None` when the fundamental exceeds Nyquist.
    #[test]
    fn find_prewarped_grid_picks_steel_c4_within_point_one_five_cents() {
        let dt = 1.0 / (2.0 * SAMPLE_RATE);
        let n_hi = max_stable_segments(STEEL_C4_LENGTH, STEEL_C4_SPEED, STEEL_C4_STIFFNESS, dt);
        let grid = find_prewarped_grid(
            STEEL_C4_LENGTH,
            STEEL_C4_SPEED,
            STEEL_C4_STIFFNESS,
            dt,
            n_hi,
        )
        .unwrap_or_else(|| panic!("expected pre-warped grid for steel C4"));
        assert_eq!(grid.segments, 100);
        assert!(
            grid.max_err_cents < 0.15,
            "max_err_cents={}",
            grid.max_err_cents
        );
        assert_eq!(
            find_prewarped_grid(
                STEEL_C4_LENGTH,
                STEEL_C4_SPEED,
                STEEL_C4_STIFFNESS,
                0.01,
                50
            ),
            None
        );
    }

    /// `max_partial_error_cents` is zero for an exact Courant-1 flexible grid
    /// and strictly positive when solver parameters are detuned.
    #[test]
    fn max_partial_error_cents_is_zero_for_exact_ideal_grid() {
        let dt = 0.01 / 100.0;
        let zero_err = max_partial_error_cents(1.0, 100.0, 0.0, 100, dt, 100.0, 0.0, 10);
        assert!(zero_err < 1e-10, "zero_err={zero_err}");
        let detuned = max_partial_error_cents(1.0, 100.0, 0.0, 100, dt, 99.0, 0.0, 10);
        assert!(
            detuned > 10.0,
            "expected noticeable detuning, got {detuned}"
        );
    }
}
