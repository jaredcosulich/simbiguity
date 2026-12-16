//! Mean-motion orbital resonances: period ratios, resonant arguments
//! `φ = (p + q)λ' − pλ − qϖ`, and libration-vs-circulation classification.

use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_math::float::sqrt;

use crate::error::OrbitsError;
use crate::kepler::wrap_two_pi;

/// Classification of a sampled resonant-angle time series.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ResonanceBehaviour {
    /// The resonant angle oscillates (librates) around `center_rad` without
    /// sweeping all the way around `[0, 2π)`, with measured half-amplitude
    /// `half_amplitude_rad` (radians).
    Librating {
        /// Estimated libration centre in `[0, 2π)` radians.
        center_rad: f64,
        /// Half-width of the occupied angular arc, radians (`< π`).
        half_amplitude_rad: f64,
    },
    /// The resonant angle sweeps across the full circle (non-resonant circulation).
    Circulating,
}

/// Keplerian orbital period ratio `T_b / T_a = (a_b / a_a)^(3/2)` for two
/// orbits around the same central mass.
pub fn period_ratio(a_outer: f64, a_inner: f64) -> Result<f64, OrbitsError> {
    if !a_outer.is_finite() || a_outer <= 0.0 {
        return Err(OrbitsError::InvalidSemiMajorAxis(a_outer));
    }
    if !a_inner.is_finite() || a_inner <= 0.0 {
        return Err(OrbitsError::InvalidSemiMajorAxis(a_inner));
    }
    let r = a_outer / a_inner;
    Ok(r * sqrt(r))
}

/// Evaluates the `(p + q) : p` mean-motion resonant argument
/// `φ = (p + q) λ_outer − p λ_inner − q ϖ_outer` wrapped to `[0, 2π)` radians.
///
/// For Neptune–Pluto 3:2 (`p = 2, q = 1`), this gives `φ = 3λ♇ − 2λ♆ − ϖ♇`,
/// which librates around `π` (`180°`) with a half-amplitude near `80°–90°`.
#[inline]
pub fn resonant_angle(
    p: i32,
    q: i32,
    lambda_inner: f64,
    lambda_outer: f64,
    varpi_outer: f64,
) -> f64 {
    let raw =
        f64::from(p + q) * lambda_outer - f64::from(p) * lambda_inner - f64::from(q) * varpi_outer;
    wrap_two_pi(raw)
}

/// Classifies a time series of resonant angles (radians) as either
/// [`ResonanceBehaviour::Librating`] or [`ResonanceBehaviour::Circulating`].
///
/// Finds the largest unoccupied circular gap on `S¹`: a series that leaves a
/// persistent empty arc wider than `30°` (`π / 6` rad) is classified as
/// librating with `half_amplitude_rad = (2π − max_gap) / 2` about the midpoint
/// of the occupied arc.
pub fn classify_resonance(angles_rad: &[f64]) -> Result<ResonanceBehaviour, OrbitsError> {
    if angles_rad.len() < 3 {
        return Err(OrbitsError::EmptySystem);
    }
    let mut wrapped = Vec::with_capacity(angles_rad.len());
    for &a in angles_rad {
        if !a.is_finite() {
            return Err(OrbitsError::InvalidParameter {
                name: "angle_rad",
                value: a,
            });
        }
        wrapped.push(wrap_two_pi(a));
    }
    wrapped.sort_by(f64::total_cmp);

    let mut max_gap = 0.0_f64;
    let mut gap_end = wrapped[0];
    for w in wrapped.windows(2) {
        let gap = w[1] - w[0];
        if gap > max_gap {
            max_gap = gap;
            gap_end = w[1];
        }
    }
    let wrap_gap = TAU - wrapped[wrapped.len() - 1] + wrapped[0];
    if wrap_gap > max_gap {
        max_gap = wrap_gap;
        gap_end = wrapped[0];
    }

    let occupied_arc = (TAU - max_gap).max(0.0);
    // Require a clear excluded sector (> 30° / π/6 rad) to declare libration.
    if max_gap > core::f64::consts::FRAC_PI_6 {
        let half_amplitude_rad = 0.5 * occupied_arc;
        let center_rad = wrap_two_pi(gap_end + half_amplitude_rad);
        Ok(ResonanceBehaviour::Librating {
            center_rad,
            half_amplitude_rad,
        })
    } else {
        Ok(ResonanceBehaviour::Circulating)
    }
}
