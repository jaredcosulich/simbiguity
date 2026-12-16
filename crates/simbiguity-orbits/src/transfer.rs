//! Coplanar circular Hohmann orbital transfers and synodic launch windows.

use core::f64::consts::PI;

use simbiguity_math::float::{abs, sqrt};

use crate::error::OrbitsError;

/// Analytic two-impulse coplanar Hohmann transfer between circular radii `r1`
/// and `r2` around gravitational parameter `gm` (all SI units).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HohmannTransfer {
    /// First burn magnitude `Δv₁` at departure radius `r1`, `m/s`.
    pub dv1: f64,
    /// Second burn magnitude `Δv₂` at arrival radius `r2`, `m/s`.
    pub dv2: f64,
    /// Total delta-v `Δv₁ + Δv₂`, `m/s`.
    pub total: f64,
    /// Half-ellipse transfer duration `π √(a_t³ / GM)`, seconds.
    pub transfer_time: f64,
    /// Transfer ellipse semi-major axis `a_t = (r1 + r2) / 2`, metres.
    pub transfer_semi_major_axis: f64,
    /// Required target lead phase angle `φ = π − n₂ t_transfer` at departure, radians.
    pub departure_phase_angle: f64,
}

/// Computes the two-impulse Hohmann transfer between circular coplanar orbits
/// of radii `r1` and `r2` (metres) around central `gm` (`m³/s²`).
pub fn hohmann(r1: f64, r2: f64, gm: f64) -> Result<HohmannTransfer, OrbitsError> {
    if !r1.is_finite() || r1 <= 0.0 {
        return Err(OrbitsError::InvalidParameter {
            name: "r1",
            value: r1,
        });
    }
    if !r2.is_finite() || r2 <= 0.0 {
        return Err(OrbitsError::InvalidParameter {
            name: "r2",
            value: r2,
        });
    }
    if !gm.is_finite() || gm <= 0.0 {
        return Err(OrbitsError::InvalidParameter {
            name: "gm",
            value: gm,
        });
    }

    let a_t = 0.5 * (r1 + r2);
    let v1_circ = sqrt(gm / r1);
    let v2_circ = sqrt(gm / r2);
    let v1_trans = sqrt(gm * (2.0 / r1 - 1.0 / a_t));
    let v2_trans = sqrt(gm * (2.0 / r2 - 1.0 / a_t));

    let dv1 = abs(v1_trans - v1_circ);
    let dv2 = abs(v2_circ - v2_trans);
    let total = dv1 + dv2;
    let transfer_time = PI * a_t * sqrt(a_t / gm);
    let n2 = sqrt(gm / (r2 * r2 * r2));
    let departure_phase_angle = PI - n2 * transfer_time;

    Ok(HohmannTransfer {
        dv1,
        dv2,
        total,
        transfer_time,
        transfer_semi_major_axis: a_t,
        departure_phase_angle,
    })
}

/// Synodic period `S = 1 / |1/T₁ − 1/T₂|` between two orbits with sidereal
/// periods `t1` and `t2` (seconds): the interval between successive launch windows.
pub fn synodic_period(t1: f64, t2: f64) -> Result<f64, OrbitsError> {
    if !t1.is_finite() || t1 <= 0.0 {
        return Err(OrbitsError::InvalidParameter {
            name: "t1",
            value: t1,
        });
    }
    if !t2.is_finite() || t2 <= 0.0 {
        return Err(OrbitsError::InvalidParameter {
            name: "t2",
            value: t2,
        });
    }
    let diff = abs(1.0 / t1 - 1.0 / t2);
    if diff <= 1e-30 {
        return Err(OrbitsError::DegenerateOrbit);
    }
    Ok(1.0 / diff)
}
