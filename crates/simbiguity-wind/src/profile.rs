//! Neutral logarithmic atmospheric boundary-layer wind profile and stretched
//! terrain-following vertical coordinates.
//!
//! Under neutral atmospheric stability, horizontal wind speed increases
//! logarithmically with height above ground `z` (Stull 1988, Eq. 9.6.1):
//!
//! ```text
//! u(z) = (u* / κ) · ln((z − d) / z₀)
//! ```
//!
//! where `u*` is the friction velocity (m/s), `κ = 0.41` is the von Kármán
//! constant, `z₀` is the aerodynamic roughness length (m), and `d` is the
//! zero-plane displacement height (m).

use alloc::vec::Vec;

use simbiguity_math::float::{ln, powf};

/// Von Kármán constant `κ` for neutral atmospheric surface layers (Högström 1996).
pub const VON_KARMAN: f64 = 0.41;

/// Computes wind speed `u(z)` (m/s) from the neutral logarithmic law
/// `u(z) = (u* / κ) · ln((z − d) / z₀)`.
///
/// Returns `0.0` inside or below the roughness sublayer (`z − d ≤ z₀`) or if
/// any input is invalid (`u* ≤ 0`, `z₀ ≤ 0`).
pub fn log_law_speed(height_agl: f64, friction_velocity: f64, z0: f64, displacement: f64) -> f64 {
    if !(height_agl.is_finite()
        && friction_velocity.is_finite()
        && z0.is_finite()
        && displacement.is_finite())
    {
        return 0.0;
    }
    if friction_velocity <= 0.0 || z0 <= 0.0 {
        return 0.0;
    }
    let effective_z = height_agl - displacement;
    if effective_z <= z0 {
        return 0.0;
    }
    (friction_velocity / VON_KARMAN) * ln(effective_z / z0)
}

/// Solves the log-law for friction velocity `u*` (m/s) given a known speed
/// `ref_speed` (m/s) at `ref_height` (m) over roughness `z₀` and displacement `d`.
///
/// If `ref_height − d ≤ z₀` (for example, when a tall forest displacement
/// approaches the reference height), the effective height is safely clamped to
/// at least `2 · z₀` so `u*` stays finite and well-conditioned.
pub fn friction_velocity_from_speed(
    ref_speed: f64,
    ref_height: f64,
    z0: f64,
    displacement: f64,
) -> f64 {
    if !(ref_speed.is_finite()
        && ref_height.is_finite()
        && z0.is_finite()
        && displacement.is_finite())
    {
        return 0.0;
    }
    if ref_speed <= 0.0 || z0 <= 0.0 {
        return 0.0;
    }
    let effective_z = (ref_height - displacement).max(z0 * 2.0);
    ref_speed * VON_KARMAN / ln(effective_z / z0)
}

/// Computes local friction velocity `u*` over roughness `z₀` matched to a
/// blended upper-layer wind speed `u_blend` at blending height `z_blend`
/// (typically `60–100 m`, Wieringa 1986).
///
/// Matching at the blending height rather than at `10 m` captures the physical
/// forest-edge slowdown: when wind moves from open grass (`z₀ = 0.03 m`) into a
/// forest (`z₀ = 1.0 m`), the aloft wind at the blending height stays nearly
/// constant while near-surface wind slows sharply due to higher surface drag.
pub fn blended_friction_velocity(
    ref_speed: f64,
    ref_height: f64,
    ref_z0: f64,
    local_z0: f64,
    local_displacement: f64,
    blending_height: f64,
) -> f64 {
    let z_b = blending_height
        .max(ref_height)
        .max(local_displacement + local_z0 * 4.0);
    let u_star_ref = friction_velocity_from_speed(ref_speed, ref_height, ref_z0, 0.0);
    let u_blend = log_law_speed(z_b, u_star_ref, ref_z0, 0.0);
    friction_velocity_from_speed(u_blend, z_b, local_z0, local_displacement)
}

/// Generates `ny + 1` monotonically increasing normalized terrain-following
/// layer interfaces `η ∈ [0, 1]` stretched quadratically/power-law toward the
/// ground so near-surface shear is finely resolved.
///
/// `stretch > 1.0` clusters layers near `η = 0` (`stretch = 1.8` places the
/// lowest cell center around ~1–2 % of `domain_height`).
pub fn stretched_eta_faces(ny: usize, stretch: f64) -> Vec<f64> {
    let mut faces = Vec::with_capacity(ny + 1);
    let p = if stretch.is_finite() && stretch >= 1.0 {
        stretch
    } else {
        1.0
    };
    faces.push(0.0);
    for k in 1..ny {
        let t = k as f64 / ny as f64;
        faces.push(powf(t, p));
    }
    faces.push(1.0);
    faces
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies the exact textbook neutral log-law value at 10 m for u* = 0.5 m/s,
    /// κ = 0.41 and z₀ = 0.03 m: u(10) = (0.5 / 0.41) · ln(10 / 0.03) ≈ 7.084 m/s.
    #[test]
    fn log_law_textbook_value_and_inverse() {
        let u10 = log_law_speed(10.0, 0.5, 0.03, 0.0);
        assert!(
            (u10 - 7.084).abs() <= 0.005,
            "expected 7.084 ± 0.005 m/s, got {u10:.6}"
        );
        let u_star = friction_velocity_from_speed(u10, 10.0, 0.03, 0.0);
        assert!((u_star - 0.5).abs() < 1e-12, "round-trip u* = {u_star}");
    }

    /// Confirms wind speed is zero inside the roughness/displacement layer and
    /// slows sharply near the ground when roughness jumps from grass to forest.
    #[test]
    fn forest_roughness_slows_near_ground_wind() {
        assert_eq!(log_law_speed(0.02, 0.5, 0.03, 0.0), 0.0);
        assert_eq!(log_law_speed(8.5, 0.5, 1.0, 8.0), 0.0);

        let u_star_grass = blended_friction_velocity(10.0, 10.0, 0.03, 0.03, 0.0, 80.0);
        let u_star_forest = blended_friction_velocity(10.0, 10.0, 0.03, 1.0, 6.0, 80.0);

        let u_grass_10 = log_law_speed(10.0, u_star_grass, 0.03, 0.0);
        let u_forest_10 = log_law_speed(10.0, u_star_forest, 1.0, 6.0);
        assert!(
            u_forest_10 < 0.55 * u_grass_10,
            "forest wind ({u_forest_10:.2}) should be sharply slower than open grass ({u_grass_10:.2})"
        );
        assert!(
            u_star_forest > u_star_grass,
            "rougher forest has higher friction velocity u* ({u_star_forest:.3} > {u_star_grass:.3})"
        );
    }

    /// Checks that stretched vertical interfaces start at 0, end at 1, and cluster
    /// finer layers near the ground.
    #[test]
    fn stretched_eta_clusters_near_ground() {
        let faces = stretched_eta_faces(16, 1.8);
        assert_eq!(faces.len(), 17);
        assert_eq!(faces[0], 0.0);
        assert_eq!(faces[16], 1.0);
        let bottom_dz = faces[1] - faces[0];
        let top_dz = faces[16] - faces[15];
        assert!(
            bottom_dz < top_dz * 0.2,
            "bottom {bottom_dz} vs top {top_dz}"
        );
    }
}
