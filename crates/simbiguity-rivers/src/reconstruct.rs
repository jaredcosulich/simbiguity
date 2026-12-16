//! Audusse et al. (2004) hydrostatic reconstruction for well-balanced shallow water.
//!
//! At every cell interface between left state `(z_L, h_L, u_L, v_L)` and right
//! state `(z_R, h_R, u_R, v_R)`, the shared interface bed elevation is
//! `z* = max(z_L, z_R)` and the reconstructed water depths are
//! `h_L* = max(0, h_L + z_L - z*)` and `h_R* = max(0, h_R + z_R - z*)`.
//!
//! Paired with the hydrostatic bed-slope correction `0.5 * g * (h^2 - (h*)^2)`
//! added to each side's numerical momentum flux, this scheme preserves both
//! non-negativity of depth and exact lake-at-rest equilibrium (`h + z = const`,
//! `u = v = 0`) over arbitrary bumpy beds and dry islands.

use simbiguity_math::float::{abs, copysign};

use crate::wetdry::GRAVITY;

/// Reconstructed left and right depths at a single cell interface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReconstructedInterface {
    /// Shared interface bed elevation `z* = max(z_L, z_R)`.
    pub z_star: f64,
    /// Non-negative reconstructed depth on the left side of the interface.
    pub h_l: f64,
    /// Non-negative reconstructed depth on the right side of the interface.
    pub h_r: f64,
}

/// Performs Audusse et al. (2004) hydrostatic reconstruction at an interface.
#[inline]
pub fn hydrostatic_reconstruct(z_l: f64, h_l: f64, z_r: f64, h_r: f64) -> ReconstructedInterface {
    let z_star = if z_l > z_r { z_l } else { z_r };
    let hl_star = (h_l + z_l - z_star).max(0.0);
    let hr_star = (h_r + z_r - z_star).max(0.0);
    ReconstructedInterface {
        z_star,
        h_l: hl_star,
        h_r: hr_star,
    }
}

/// Well-balanced hydrostatic bed-slope momentum correction `0.5 * g * (h^2 - (h*)^2)`.
///
/// Added to the normal momentum flux component leaving a cell across a face:
/// `F_{face, side}.mom_n = F_hll.mom_n + bed_slope_correction(h_cell, h_star)`.
#[inline]
pub fn bed_slope_correction(h_cell: f64, h_star: f64) -> f64 {
    0.5 * GRAVITY * (h_cell * h_cell - h_star * h_star)
}

/// Minmod slope limiter for second-order MUSCL reconstruction without oscillations.
#[inline]
pub fn minmod(a: f64, b: f64) -> f64 {
    if ((a.to_bits() ^ b.to_bits()) as i64) < 0 {
        0.0
    } else {
        copysign(abs(a).min(abs(b)), a)
    }
}

/// Centered second-order bed-slope source term (Audusse et al. 2004, Eq. 3.6):
/// `-0.5 * g * (h_l + h_r) * (z_r - z_l)`.
///
/// Exactly balances `0.5 * g * (h_r^2 - h_l^2)` whenever `h_l + z_l == h_r + z_r`.
#[inline]
pub fn centered_bed_source(h_l: f64, h_r: f64, z_l: f64, z_r: f64) -> f64 {
    -0.5 * GRAVITY * (h_l + h_r) * (z_r - z_l)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lake at rest over two different bed heights reconstructs equal interface depths.
    #[test]
    fn lake_at_rest_reconstructs_equal_depths() {
        let eta = 10.0;
        let z_l = 2.5;
        let z_r = 6.2;
        let r = hydrostatic_reconstruct(z_l, eta - z_l, z_r, eta - z_r);
        assert_eq!(r.z_star, 6.2);
        assert!((r.h_l - 3.8).abs() < 1e-14);
        assert!((r.h_r - 3.8).abs() < 1e-14);
        assert!((r.h_l - r.h_r).abs() < 1e-14);
    }

    /// A wet cell beside a dry island above water level reconstructs zero depth on both sides.
    #[test]
    fn wet_beside_dry_island_reconstructs_zero_interface_depth() {
        let r = hydrostatic_reconstruct(1.0, 2.0, 5.0, 0.0);
        assert_eq!(r.z_star, 5.0);
        assert_eq!(r.h_l, 0.0);
        assert_eq!(r.h_r, 0.0);
    }

    /// Bed-slope correction cancels hydrostatic pressure imbalance exactly for a lake at rest.
    #[test]
    fn bed_slope_correction_cancels_lake_at_rest_pressure() {
        let h_cell = 4.0;
        let h_star = 1.5;
        let hll_p = 0.5 * GRAVITY * h_star * h_star;
        let corrected = hll_p + bed_slope_correction(h_cell, h_star);
        let exact_cell_p = 0.5 * GRAVITY * h_cell * h_cell;
        assert!((corrected - exact_cell_p).abs() < 1e-13);
    }

    /// Minmod returns zero at extrema and the smaller-magnitude slope when signs match.
    #[test]
    fn minmod_limits_slopes_without_overshoot() {
        assert_eq!(minmod(1.0, -0.5), 0.0);
        assert_eq!(minmod(-1.0, 2.0), 0.0);
        assert_eq!(minmod(0.0, 3.0), 0.0);
        assert_eq!(minmod(1.5, 3.0), 1.5);
        assert_eq!(minmod(-3.0, -1.2), -1.2);
    }

    /// Centered bed-slope source term cancels face hydrostatic pressure difference for a lake at rest.
    #[test]
    fn centered_bed_source_preserves_lake_at_rest() {
        let eta = 5.0;
        let h_l = 2.2;
        let h_r = 1.4;
        let z_l = eta - h_l;
        let z_r = eta - h_r;
        let face_diff = 0.5 * GRAVITY * (h_r * h_r - h_l * h_l);
        let s_c = centered_bed_source(h_l, h_r, z_l, z_r);
        assert!((s_c - face_diff).abs() < 1e-13);
    }
}
