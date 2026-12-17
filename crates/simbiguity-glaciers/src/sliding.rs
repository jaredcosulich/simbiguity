//! Weertman (1957) basal sliding law and Hallet (1979) / Humphrey & Raymond
//! (1994) sliding-proportional glacial abrasion rate.

use simbiguity_math::float::{powf, sqrt};
use simbiguity_math::F64x2;

use crate::error::GlacierError;
use crate::sia::{driving_stress, sin_slope, GRAVITY, H_DRY, ICE_DENSITY};

/// Default temperate Weertman basal sliding coefficient `C_s`, `m s⁻¹ Pa⁻²`.
///
/// For `H = 100 m` on a `5°` slope (`τ_d ≈ 78.4 kPa`), `C_s = 4 × 10⁻¹⁷` yields
/// `u_b ≈ 7.8 m/yr`, matching typical temperate alpine valley glaciers.
pub const DEFAULT_SLIDING_COEFF: f64 = 4.0e-17;

/// Default Weertman sliding exponent `m` (Weertman 1957).
pub const DEFAULT_WEERTMAN_M: f64 = 2.0;

/// Default glacial abrasion coefficient `K_a` (dimensionless ratio
/// `abrasion_rate / sliding_speed`, Humphrey & Raymond 1994 order `10⁻⁴`).
pub const DEFAULT_ABRASION_COEFF: f64 = 1.0e-4;

/// Parameters governing Weertman basal sliding and glacial bedrock abrasion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlidingParams {
    /// Weertman sliding coefficient `C_s` (`m s⁻¹ Pa⁻ᵐ`). Set to `0.0` for
    /// frozen-bed / pure-deformation SIA.
    pub sliding_coeff: f64,
    /// Weertman basal shear-stress exponent `m` (typically `2.0` or `3.0`).
    pub weertman_m: f64,
    /// Dimensionless glacial abrasion proportionality `K_a` (`ė = K_a · u_b`).
    pub abrasion_coeff: f64,
}

impl Default for SlidingParams {
    fn default() -> Self {
        Self {
            sliding_coeff: DEFAULT_SLIDING_COEFF,
            weertman_m: DEFAULT_WEERTMAN_M,
            abrasion_coeff: DEFAULT_ABRASION_COEFF,
        }
    }
}

impl SlidingParams {
    /// Zero-sliding configuration for frozen-bed or pure-SIA benchmarks.
    pub const fn none() -> Self {
        Self {
            sliding_coeff: 0.0,
            weertman_m: DEFAULT_WEERTMAN_M,
            abrasion_coeff: 0.0,
        }
    }

    /// Validates parameter finiteness and non-negativity.
    pub fn validate(&self) -> Result<(), GlacierError> {
        if !(self.sliding_coeff.is_finite() && self.sliding_coeff >= 0.0) {
            return Err(GlacierError::InvalidParameter {
                name: "sliding_coeff",
                value: self.sliding_coeff,
            });
        }
        if !(self.weertman_m.is_finite() && self.weertman_m >= 1.0) {
            return Err(GlacierError::InvalidParameter {
                name: "weertman_m",
                value: self.weertman_m,
            });
        }
        if !(self.abrasion_coeff.is_finite() && self.abrasion_coeff >= 0.0) {
            return Err(GlacierError::InvalidParameter {
                name: "abrasion_coeff",
                value: self.abrasion_coeff,
            });
        }
        Ok(())
    }
}

/// Weertman basal sliding speed `u_b = C_s · (ρ g H sin α)^m`, in `m/s`.
#[inline]
pub fn basal_sliding_speed(thickness_m: f64, sin_alpha: f64, params: &SlidingParams) -> f64 {
    if thickness_m <= H_DRY || sin_alpha <= 0.0 || params.sliding_coeff <= 0.0 {
        return 0.0;
    }
    let tau = driving_stress(thickness_m, sin_alpha);
    if (params.weertman_m - 2.0).abs() < 1e-12 {
        params.sliding_coeff * tau * tau
    } else if (params.weertman_m - 3.0).abs() < 1e-12 {
        params.sliding_coeff * tau * tau * tau
    } else {
        params.sliding_coeff * powf(tau, params.weertman_m)
    }
}

/// Effective sliding diffusivity `D_s` (`m²/s`) such that the sliding ice flux
/// is `q_b = H u_b (-∇s / |∇s|) = -D_s ∇s`.
#[inline]
pub fn sliding_diffusivity(thickness_m: f64, grad_sq: f64, params: &SlidingParams) -> f64 {
    if thickness_m <= H_DRY || grad_sq <= 0.0 || params.sliding_coeff <= 0.0 {
        return 0.0;
    }
    let grad = sqrt(grad_sq);
    if (params.weertman_m - 2.0).abs() < 1e-12 {
        let rg = ICE_DENSITY * GRAVITY;
        let h3 = thickness_m * thickness_m * thickness_m;
        params.sliding_coeff * (rg * rg) * h3 * (grad / (1.0 + grad_sq))
    } else {
        let sin_a = sin_slope(grad);
        let ub = basal_sliding_speed(thickness_m, sin_a, params);
        thickness_m * ub / grad
    }
}

/// Two-lane SIMD [`sliding_diffusivity`], bit-identical per lane.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn sliding_diffusivity_x2(
    thickness_m: F64x2,
    grad_sq: F64x2,
    params: &SlidingParams,
) -> F64x2 {
    let zero = F64x2::splat(0.0);
    if params.sliding_coeff <= 0.0 {
        return zero;
    }
    if (params.weertman_m - 2.0).abs() < 1e-12 {
        let active = thickness_m.gt(F64x2::splat(H_DRY)) & grad_sq.gt(zero);
        let safe_g2 = F64x2::select(active, grad_sq, zero);
        let grad = safe_g2.sqrt();
        let rg = ICE_DENSITY * GRAVITY;
        let coeff = F64x2::splat(params.sliding_coeff * (rg * rg));
        let h3 = thickness_m * thickness_m * thickness_m;
        let val = coeff * h3 * (grad / (F64x2::splat(1.0) + safe_g2));
        F64x2::select(active, val, zero)
    } else {
        let [h0, h1] = thickness_m.to_array();
        let [g0, g1] = grad_sq.to_array();
        F64x2::new(
            sliding_diffusivity(h0, g0, params),
            sliding_diffusivity(h1, g1, params),
        )
    }
}

/// Instantaneous glacial bedrock abrasion rate `ė = K_a · u_b`, in `m/s`.
///
/// Strictly proportional to the basal sliding speed `sliding_speed_m_s` so
/// callers can couple erosion to any terrain heightfield without creating a
/// crate dependency on `simbiguity-terrain`.
#[inline]
pub fn abrasion_rate(sliding_speed_m_s: f64, params: &SlidingParams) -> f64 {
    if sliding_speed_m_s <= 0.0 || params.abrasion_coeff <= 0.0 {
        return 0.0;
    }
    params.abrasion_coeff * sliding_speed_m_s
}
