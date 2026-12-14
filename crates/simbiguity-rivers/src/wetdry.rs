//! Wetting and drying helpers, physical constants, and velocity recovery.

use simbiguity_math::float::sqrt;

/// Standard gravitational acceleration in m/s^2.
pub const GRAVITY: f64 = 9.81;

/// Depth threshold (metres) below which a cell is treated as dry for velocity
/// recovery and wave-speed calculations.
///
/// Water depths smaller than `H_DRY` are retained in the depth buffer so mass
/// is conserved exactly, while their velocity is zeroed to prevent division by
/// tiny depths.
pub const H_DRY: f64 = 1e-10;

/// Recovers horizontal velocity `(vx, vz)` from conservative depth `h` and
/// discharges `(hu, hv)`, returning `(0.0, 0.0)` when the cell is dry.
#[inline]
pub fn recover_velocity(h: f64, hu: f64, hv: f64) -> (f64, f64) {
    if h <= H_DRY {
        (0.0, 0.0)
    } else {
        (hu / h, hv / h)
    }
}

/// Computes shallow-water gravity wave celerity `c = sqrt(g * h)` in m/s.
///
/// Returns `0.0` for dry or non-positive depths.
#[inline]
pub fn wave_celerity(h: f64) -> f64 {
    if h <= H_DRY {
        0.0
    } else {
        sqrt(GRAVITY * h)
    }
}

/// Computes the local Froude number `Fr = |u| / sqrt(g * h)`.
///
/// Returns `0.0` on dry cells (`h <= H_DRY`). Values below `1.0` are
/// subcritical (tranquil flow); values above `1.0` are supercritical (rapid
/// flow that can transition across a hydraulic jump).
#[inline]
pub fn froude_number(h: f64, vx: f64, vz: f64) -> f64 {
    if h <= H_DRY {
        return 0.0;
    }
    let speed = sqrt(vx * vx + vz * vz);
    let c = sqrt(GRAVITY * h);
    if c <= 0.0 {
        0.0
    } else {
        speed / c
    }
}

/// Clamps tiny negative round-off depths to zero and zeroes momentum on dry cells.
#[inline]
pub fn sanitize_cell(h: f64, hu: f64, hv: f64) -> (f64, f64, f64) {
    if h <= 0.0 {
        (0.0, 0.0, 0.0)
    } else if h <= H_DRY {
        (h, 0.0, 0.0)
    } else {
        (h, hu, hv)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dry cells recover exact zero velocity and wet cells divide discharge by depth.
    #[test]
    fn recover_velocity_handles_dry_and_wet_cells() {
        assert_eq!(recover_velocity(0.0, 5.0, -3.0), (0.0, 0.0));
        assert_eq!(recover_velocity(H_DRY * 0.5, 1.0, 1.0), (0.0, 0.0));
        let (u, v) = recover_velocity(2.0, 6.0, -4.0);
        assert!((u - 3.0).abs() < 1e-15);
        assert!((v + 2.0).abs() < 1e-15);
    }

    /// Wave celerity equals sqrt(g*h) when wet and zero when dry.
    #[test]
    fn wave_celerity_matches_analytic_formula() {
        assert_eq!(wave_celerity(0.0), 0.0);
        assert_eq!(wave_celerity(-1.0), 0.0);
        let c = wave_celerity(1.0);
        assert!((c - sqrt(GRAVITY)).abs() < 1e-15);
    }

    /// Froude number classifies dry, subcritical, critical, and supercritical states.
    #[test]
    fn froude_number_classifies_regimes() {
        assert_eq!(froude_number(0.0, 10.0, 0.0), 0.0);
        let c = sqrt(GRAVITY * 1.0);
        assert!((froude_number(1.0, c, 0.0) - 1.0).abs() < 1e-14);
        assert!((froude_number(1.0, 3.0 * c, 0.0) - 3.0).abs() < 1e-14);
        assert!(froude_number(2.0, 0.5, 0.5) < 1.0);
    }

    /// Cell sanitization preserves small positive depth for mass conservation while zeroing momentum.
    #[test]
    fn sanitize_cell_preserves_tiny_positive_depth_and_zeros_negative() {
        assert_eq!(sanitize_cell(-1e-12, 1.0, 1.0), (0.0, 0.0, 0.0));
        let (h, hu, hv) = sanitize_cell(H_DRY * 0.25, 0.1, -0.2);
        assert_eq!(h, H_DRY * 0.25);
        assert_eq!(hu, 0.0);
        assert_eq!(hv, 0.0);
        assert_eq!(sanitize_cell(1.5, 3.0, -1.5), (1.5, 3.0, -1.5));
    }
}
