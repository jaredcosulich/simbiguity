//! Voellmy-Salm basal rheology, terminal velocity, slab stability, and
//! exact stick-stop Coulomb + implicit turbulent friction updates.
//!
//! The Voellmy-Salm basal shear resistance combines rate-independent dry
//! Coulomb friction `μ` with velocity-squared Chézy/Voellmy collisional drag `ξ`:
//!
//! ```text
//! τ_b = μ ρ g h cos(θ) + ρ g ‖u‖² / ξ
//! ```
//!
//! On an infinite uniform chute of slope angle `θ` and flow depth `h`, balance
//! of downslope gravity `ρ g h sin(θ)` against `τ_b` yields the analytical
//! terminal speed:
//!
//! ```text
//! v_∞ = sqrt(ξ h (sin(θ) - μ cos(θ)))   for tan(θ) > μ,   else 0
//! ```

use simbiguity_math::float::{atan, cos, sin, sqrt, tan};
use simbiguity_math::F64x2;

use crate::error::AvalancheError;

/// Standard Earth gravitational acceleration, m/s².
pub const GRAVITY: f64 = 9.806_65;

/// Degrees-to-radians conversion factor.
pub const DEG_TO_RAD: f64 = core::f64::consts::PI / 180.0;

/// Minimum mobile flow depth treated as wet/active, metres.
pub const DRY_DEPTH_EPS: f64 = 1.0e-5;

/// Physical rheology, entrainment, and powder-suspension parameters for a
/// Voellmy-Salm / Savage-Hutter granular flow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoellmyParams {
    /// Coulomb dry basal friction coefficient `μ` (dimensionless, `>= 0`).
    pub mu: f64,
    /// Voellmy turbulent collisional drag coefficient `ξ` (`m/s²`, `> 0`).
    pub xi: f64,
    /// Bulk flowing snow/debris density `ρ` (`kg/m³`, `> 0`).
    pub density: f64,
    /// Internal angle of friction `φ` for Rankine active/passive pressure (degrees, `0..=60`).
    pub internal_friction_deg: f64,
    /// Basal snowpack entrainment rate coefficient (dimensionless erosion factor, `>= 0`).
    pub entrainment_rate: f64,
    /// Minimum flow speed required to erode basal snowpack (`m/s`, `>= 0`).
    pub entrainment_threshold_speed: f64,
    /// Coupling coefficient lifting fine snow into the overlying powder cloud (`>= 0`).
    pub powder_entrainment: f64,
    /// Weak-layer shear cohesion `τ_c` for slab release stability checks (`Pa`, `>= 0`).
    pub weak_layer_cohesion_pa: f64,
    /// Weak-layer friction angle `φ_w` for slab stability factor of safety (degrees, `0..=60`).
    pub weak_layer_friction_deg: f64,
}

impl VoellmyParams {
    /// Dry-snow alpine slab avalanche: low friction, high turbulent drag `ξ`,
    /// strong powder-cloud suspension, and active snowpack entrainment.
    pub const fn dry_snow() -> Self {
        Self {
            mu: 0.155,
            xi: 2000.0,
            density: 280.0,
            internal_friction_deg: 28.0,
            entrainment_rate: 0.018,
            entrainment_threshold_speed: 3.5,
            powder_entrainment: 0.24,
            weak_layer_cohesion_pa: 650.0,
            weak_layer_friction_deg: 26.0,
        }
    }

    /// Wet-snow / slush gully flow: high friction, dense heavy tongues, slow
    /// lobate runout, and negligible airborne powder cloud.
    pub const fn wet_snow() -> Self {
        Self {
            mu: 0.38,
            xi: 550.0,
            density: 480.0,
            internal_friction_deg: 32.0,
            entrainment_rate: 0.008,
            entrainment_threshold_speed: 4.5,
            powder_entrainment: 0.0,
            weak_layer_cohesion_pa: 1100.0,
            weak_layer_friction_deg: 29.0,
        }
    }

    /// Rocky granular debris landslide: very high friction and density, steep
    /// lateral levees, and short heavy runout without a snow powder cloud.
    pub const fn rocky_debris() -> Self {
        Self {
            mu: 0.48,
            xi: 340.0,
            density: 1850.0,
            internal_friction_deg: 38.0,
            entrainment_rate: 0.0,
            entrainment_threshold_speed: 6.0,
            powder_entrainment: 0.0,
            weak_layer_cohesion_pa: 2400.0,
            weak_layer_friction_deg: 34.0,
        }
    }

    /// Validates that every parameter is finite and within physical bounds.
    pub fn validate(&self) -> Result<(), AvalancheError> {
        let check_nonneg = |name: &'static str, v: f64| {
            if !v.is_finite() || v < 0.0 {
                Err(AvalancheError::InvalidParameter { name, value: v })
            } else {
                Ok(())
            }
        };
        let check_pos = |name: &'static str, v: f64| {
            if !v.is_finite() || v <= 0.0 {
                Err(AvalancheError::InvalidParameter { name, value: v })
            } else {
                Ok(())
            }
        };
        check_nonneg("mu", self.mu)?;
        check_pos("xi", self.xi)?;
        check_pos("density", self.density)?;
        if !self.internal_friction_deg.is_finite()
            || self.internal_friction_deg < 0.0
            || self.internal_friction_deg > 60.0
        {
            return Err(AvalancheError::InvalidParameter {
                name: "internal_friction_deg",
                value: self.internal_friction_deg,
            });
        }
        check_nonneg("entrainment_rate", self.entrainment_rate)?;
        check_nonneg(
            "entrainment_threshold_speed",
            self.entrainment_threshold_speed,
        )?;
        check_nonneg("powder_entrainment", self.powder_entrainment)?;
        check_nonneg("weak_layer_cohesion_pa", self.weak_layer_cohesion_pa)?;
        if !self.weak_layer_friction_deg.is_finite()
            || self.weak_layer_friction_deg < 0.0
            || self.weak_layer_friction_deg > 60.0
        {
            return Err(AvalancheError::InvalidParameter {
                name: "weak_layer_friction_deg",
                value: self.weak_layer_friction_deg,
            });
        }
        Ok(())
    }

    /// Basal friction angle `δ = atan(μ)` in radians.
    #[inline]
    pub fn basal_friction_rad(&self) -> f64 {
        atan(self.mu)
    }

    /// Internal friction angle `φ` in radians.
    #[inline]
    pub fn internal_friction_rad(&self) -> f64 {
        self.internal_friction_deg * DEG_TO_RAD
    }
}

impl Default for VoellmyParams {
    fn default() -> Self {
        Self::dry_snow()
    }
}

/// Evaluates the Voellmy-Salm basal shear stress `τ_b` in Pascals:
/// `μ ρ g h cos(θ) + ρ g v² / ξ`.
#[inline]
pub fn voellmy_basal_stress(
    params: &VoellmyParams,
    depth_m: f64,
    cos_theta: f64,
    speed_mps: f64,
) -> f64 {
    if depth_m <= 0.0 {
        return 0.0;
    }
    let coulomb = params.mu * params.density * GRAVITY * depth_m * cos_theta.max(0.0);
    let turbulent = params.density * GRAVITY * speed_mps * speed_mps / params.xi;
    coulomb + turbulent
}

/// Analytical Voellmy-Salm steady terminal velocity on an infinite uniform chute
/// of slope angle `slope_rad` and flow depth `depth_m`:
/// `v_∞ = sqrt(ξ h (sin(θ) - μ cos(θ)))` when `sin(θ) > μ cos(θ)`, else `0.0`.
#[inline]
pub fn voellmy_terminal_velocity(mu: f64, xi: f64, depth_m: f64, slope_rad: f64) -> f64 {
    if depth_m <= 0.0 || xi <= 0.0 || slope_rad <= 0.0 {
        return 0.0;
    }
    let net = sin(slope_rad) - mu * cos(slope_rad);
    if net <= 0.0 {
        0.0
    } else {
        sqrt(xi * depth_m * net)
    }
}

/// Returns `true` when the slope is gentle enough (`tan(θ) <= μ`) that Coulomb
/// basal friction arrests a uniform flow to rest.
#[inline]
pub fn will_arrest(mu: f64, slope_rad: f64) -> bool {
    tan(slope_rad.abs()) <= mu
}

/// Slab stability factor of safety on a planar slope:
/// `F_s = (τ_c + ρ g h cos(θ) tan(φ_w)) / (ρ g h sin(θ))`.
///
/// Values `F_s < 1.0` indicate unstable snowpack prone to crown fracture release.
#[inline]
pub fn slab_factor_of_safety(
    cohesion_pa: f64,
    density: f64,
    depth_m: f64,
    slope_rad: f64,
    weak_layer_friction_deg: f64,
) -> f64 {
    let s = sin(slope_rad.abs());
    if depth_m <= DRY_DEPTH_EPS || density <= 0.0 || s <= 1.0e-12 {
        return f64::INFINITY;
    }
    let driving = density * GRAVITY * depth_m * s;
    let normal = density * GRAVITY * depth_m * cos(slope_rad.abs()).max(0.0);
    let resisting =
        cohesion_pa.max(0.0) + normal * tan(weak_layer_friction_deg * DEG_TO_RAD).max(0.0);
    resisting / driving
}

/// Dynamic impact pressure `p = ½ ρ v²` in Pascals.
#[inline]
pub fn impact_pressure_pa(density: f64, speed_mps: f64) -> f64 {
    0.5 * density.max(0.0) * speed_mps * speed_mps
}

/// Applies downslope gravity acceleration, exact stick-stop Coulomb basal
/// friction, and exact implicit quadratic Voellmy turbulent drag to cell
/// discharge `(qx, qz)` over time step `dt`.
///
/// Because the Coulomb impulse clamps `‖q‖` to exact zero whenever
/// `‖q_pre‖ <= μ g h cos(θ) Δt`, lobes arrest cleanly on runout fans (`tan θ < μ`)
/// with zero artificial creep. Solving the quadratic turbulent update implicitly
/// ensures unconditional stability and exact reproduction of `v_∞` on steady chutes.
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn apply_voellmy_friction(
    qx: f64,
    qz: f64,
    depth_m: f64,
    gx: f64,
    gz: f64,
    cos_theta: f64,
    mu: f64,
    xi: f64,
    dt: f64,
) -> (f64, f64) {
    if depth_m <= DRY_DEPTH_EPS {
        return (0.0, 0.0);
    }

    // Add bed-parallel gravitational impulse: S_g = (gx, gz) * h.
    let qx_pre = qx + dt * depth_m * gx;
    let qz_pre = qz + dt * depth_m * gz;
    let q_mag = sqrt(qx_pre * qx_pre + qz_pre * qz_pre);
    if q_mag <= 1.0e-15 {
        return (0.0, 0.0);
    }

    // Exact Coulomb stick-stop check: if candidate momentum cannot overcome
    // static friction impulse μ g h cos(θ) Δt, the flow sticks to exact rest.
    let j_coulomb = mu * GRAVITY * depth_m * cos_theta * dt;
    if q_mag <= j_coulomb {
        return (0.0, 0.0);
    }

    let q_after_coulomb = q_mag - j_coulomb;

    // Exact implicit Voellmy turbulent drag:
    //   q_new + (g Δt / (ξ h²)) q_new² = q_after_coulomb
    // Rationalized positive root avoids cancellation as a -> 0.
    let a = GRAVITY * dt / (xi * depth_m * depth_m);
    let q_new = (2.0 * q_after_coulomb) / (1.0 + sqrt(1.0 + 4.0 * a * q_after_coulomb));

    let scale = q_new / q_mag;
    (qx_pre * scale, qz_pre * scale)
}

/// Two-lane SIMD [`apply_voellmy_friction`], bit-identical per lane.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_voellmy_friction_x2(
    qx: F64x2,
    qz: F64x2,
    depth_m: F64x2,
    gx: F64x2,
    gz: F64x2,
    cos_theta: F64x2,
    mu: f64,
    xi: f64,
    dt: f64,
) -> (F64x2, F64x2) {
    let zero = F64x2::splat(0.0);
    let one = F64x2::splat(1.0);
    let two = F64x2::splat(2.0);
    let four = F64x2::splat(4.0);
    let dt_v = F64x2::splat(dt);

    let active = depth_m.gt(F64x2::splat(DRY_DEPTH_EPS));
    let qx_pre = qx + dt_v * depth_m * gx;
    let qz_pre = qz + dt_v * depth_m * gz;
    let q_mag = (qx_pre * qx_pre + qz_pre * qz_pre).sqrt();

    let j_coulomb = F64x2::splat(mu) * F64x2::splat(GRAVITY) * depth_m * cos_theta * dt_v;
    let moving = active & q_mag.gt(F64x2::splat(1.0e-15)) & q_mag.gt(j_coulomb);
    if !moving.any() {
        return (zero, zero);
    }

    let safe_h = F64x2::select(moving, depth_m, one);
    let safe_qm = F64x2::select(moving, q_mag, one);
    let q_after = F64x2::select(moving, q_mag - j_coulomb, zero);

    let a = F64x2::splat(GRAVITY * dt) / (F64x2::splat(xi) * safe_h * safe_h);
    let q_new = (two * q_after) / (one + (one + four * a * q_after).sqrt());
    let scale = q_new / safe_qm;

    (
        F64x2::select(moving, qx_pre * scale, zero),
        F64x2::select(moving, qz_pre * scale, zero),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exercises `voellmy_basal_stress` through an opaque call so coverage tracks its body.
    #[test]
    fn voellmy_basal_stress_combines_coulomb_and_turbulent_drag() {
        let f: fn(&VoellmyParams, f64, f64, f64) -> f64 = voellmy_basal_stress;
        let dry = VoellmyParams::dry_snow();
        assert_eq!(core::hint::black_box(f)(&dry, 0.0, 1.0, 10.0), 0.0);
        let tau = core::hint::black_box(f)(&dry, 2.0, 0.8, 15.0);
        let expected = dry.mu * dry.density * GRAVITY * 2.0 * 0.8
            + dry.density * GRAVITY * 15.0 * 15.0 / dry.xi;
        assert!((tau - expected).abs() < 1e-6);

        let arrest: fn(f64, f64) -> bool = will_arrest;
        assert!(core::hint::black_box(arrest)(0.3, 0.2));
        assert!(!core::hint::black_box(arrest)(0.3, 0.5));
    }
}
