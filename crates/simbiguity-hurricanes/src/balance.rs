//! Planetary rotation, gradient-wind balance, and hydrostatic warm-core
//! pressure reduction.
//!
//! At synoptic and mesoscale tropical-cyclone scales (`L ~ 40–400 km`),
//! Earth's rotation turns radial pressure-gradient flow into a spinning vortex.
//! Neglecting friction, steady circular flow satisfies **gradient-wind
//! balance**:
//!
//! ```text
//! V² / r + |f| V = (1 / ρ) · ∂p / ∂r
//! ```
//!
//! where `f = 2 Ω sin φ` is the Coriolis parameter, `V² / r` is the outward
//! centrifugal acceleration, and `(1 / ρ) ∂p / ∂r` is the inward pressure
//! gradient force.

use core::f64::consts::PI;

use simbiguity_math::float;

use crate::error::HurricaneError;

/// Earth's sidereal angular rotation rate `Ω`, in `rad/s`.
pub const OMEGA_EARTH: f64 = 7.292_115_9e-5;

/// Typical boundary-layer / lower-tropospheric air density `ρ`, in `kg/m³`.
pub const DEFAULT_AIR_DENSITY: f64 = 1.15;

/// Standard gravitational acceleration `g`, in `m/s²`.
pub const DEFAULT_GRAVITY: f64 = 9.81;

/// Specific gas constant of dry air `R_d`, in `J / (kg·K)`.
pub const DRY_AIR_GAS_CONSTANT: f64 = 287.05;

/// Coriolis parameter `f = 2 Ω sin φ` (`s⁻¹`) at latitude `lat_deg` (degrees,
/// positive in the Northern Hemisphere, negative in the Southern Hemisphere).
///
/// Returns `0.0` at the equator (`lat_deg = 0`) and for non-finite inputs.
pub fn coriolis_parameter(lat_deg: f64) -> f64 {
    if !lat_deg.is_finite() {
        return 0.0;
    }
    let lat_rad = lat_deg.clamp(-90.0, 90.0) * (PI / 180.0);
    2.0 * OMEGA_EARTH * float::sin(lat_rad)
}

/// Inertial oscillation period `T_i = 2π / |f|` in seconds at latitude
/// `lat_deg` (degrees).
///
/// Returns `None` at the equator where `|f| < 1e-12 s⁻¹`.
pub fn inertial_period_s(lat_deg: f64) -> Option<f64> {
    let f_abs = float::abs(coriolis_parameter(lat_deg));
    if f_abs < 1e-12 {
        None
    } else {
        Some((2.0 * PI) / f_abs)
    }
}

/// Cyclostrophic wind speed `V_c = √((r / ρ) · ∂p / ∂r)` (`m/s`), balancing
/// only the inward pressure gradient against the outward centrifugal force.
///
/// `dp_dr` is the outward radial pressure gradient in `Pa/m`, `r` is radius in
/// metres, and `rho` is air density in `kg/m³`. Returns `0.0` if any input is
/// non-positive or non-finite.
pub fn cyclostrophic_wind(dp_dr: f64, r: f64, rho: f64) -> f64 {
    if !dp_dr.is_finite()
        || !r.is_finite()
        || !rho.is_finite()
        || dp_dr <= 0.0
        || r <= 0.0
        || rho <= 0.0
    {
        return 0.0;
    }
    float::sqrt((r / rho) * dp_dr)
}

/// Geostrophic wind speed `V_g = (1 / (ρ |f|)) · ∂p / ∂r` (`m/s`), balancing
/// pressure gradient against the Coriolis force alone.
///
/// Returns `None` when `|f| < 1e-12 s⁻¹` (near the equator) or when `rho <= 0`
/// or inputs are non-finite.
pub fn geostrophic_wind(dp_dr: f64, f: f64, rho: f64) -> Option<f64> {
    if !dp_dr.is_finite() || !f.is_finite() || !rho.is_finite() || rho <= 0.0 {
        return None;
    }
    let f_abs = float::abs(f);
    if f_abs < 1e-12 {
        return None;
    }
    Some(dp_dr.max(0.0) / (rho * f_abs))
}

/// Cyclonic gradient-wind speed (`m/s`), the physical non-negative root of
/// `V² / r + |f| V = (1 / ρ) · ∂p / ∂r`:
///
/// ```text
/// V = √((r / ρ) · ∂p / ∂r + r² f² / 4) − r |f| / 2
/// ```
///
/// `dp_dr` is the outward radial pressure gradient (`Pa/m`), `r` is radius
/// (`m`), `f` is the Coriolis parameter (`s⁻¹`), and `rho` is air density
/// (`kg/m³`). Returns `0.0` when `r <= 0`, `dp_dr <= 0`, `rho <= 0`, or any
/// input is non-finite.
pub fn gradient_wind(dp_dr: f64, r: f64, f: f64, rho: f64) -> f64 {
    if !dp_dr.is_finite()
        || !r.is_finite()
        || !f.is_finite()
        || !rho.is_finite()
        || dp_dr <= 0.0
        || r <= 0.0
        || rho <= 0.0
    {
        return 0.0;
    }
    let half_rf = 0.5 * r * float::abs(f);
    let disc = (r / rho) * dp_dr + half_rf * half_rf;
    (float::sqrt(disc) - half_rf).max(0.0)
}

/// Rossby number `Ro = |V| / (r |f|)` measuring the ratio of centrifugal /
/// inertial acceleration to the Coriolis force.
///
/// Near a hurricane eyewall `Ro >> 1` (nearly cyclostrophic); in the outer
/// circulation `Ro ~ 1` (gradient balance). Returns `None` when `r |f| < 1e-12`
/// or inputs are non-finite.
pub fn rossby_number(v: f64, r: f64, f: f64) -> Option<f64> {
    if !v.is_finite() || !r.is_finite() || !f.is_finite() || r <= 0.0 {
        return None;
    }
    let denom = r * float::abs(f);
    if denom < 1e-12 {
        None
    } else {
        Some(float::abs(v) / denom)
    }
}

/// Hydrostatic surface pressure drop (`hPa`) produced by warming an atmospheric
/// column from `p_surface_hpa` to `p_top_hpa` by `warm_anomaly_k` (`K`) above
/// its ambient mean temperature `mean_t_k` (`K`), holding the top-level
/// geopotential height fixed (hypsometric equation).
///
/// Because `z_top = (R_d T̄ / g) ln(p_s / p_t)` is held constant:
///
/// ```text
/// p_s' = p_t · (p_s / p_t)^(T̄ / (T̄ + ΔT))
/// Δp   = p_s − p_s'
/// ```
pub fn hydrostatic_warm_core_pressure_drop(
    p_surface_hpa: f64,
    p_top_hpa: f64,
    mean_t_k: f64,
    warm_anomaly_k: f64,
) -> Result<f64, HurricaneError> {
    if !p_surface_hpa.is_finite() || p_surface_hpa <= 0.0 {
        return Err(HurricaneError::InvalidParameter {
            name: "p_surface_hpa",
            value: p_surface_hpa,
        });
    }
    if !p_top_hpa.is_finite() || p_top_hpa <= 0.0 || p_top_hpa >= p_surface_hpa {
        return Err(HurricaneError::InvalidParameter {
            name: "p_top_hpa",
            value: p_top_hpa,
        });
    }
    if !mean_t_k.is_finite() || mean_t_k <= 0.0 {
        return Err(HurricaneError::InvalidParameter {
            name: "mean_t_k",
            value: mean_t_k,
        });
    }
    if !warm_anomaly_k.is_finite() || mean_t_k + warm_anomaly_k <= 0.0 {
        return Err(HurricaneError::InvalidParameter {
            name: "warm_anomaly_k",
            value: warm_anomaly_k,
        });
    }
    let exponent = mean_t_k / (mean_t_k + warm_anomaly_k);
    let p_new = p_top_hpa * float::powf(p_surface_hpa / p_top_hpa, exponent);
    Ok(p_surface_hpa - p_new)
}
