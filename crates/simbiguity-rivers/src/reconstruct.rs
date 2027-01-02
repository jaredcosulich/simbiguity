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

use alloc::vec;
use alloc::vec::Vec;

#[cfg(not(target_arch = "wasm32"))]
use simbiguity_math::simd::F64x2;

use crate::field::Boundary;
use crate::wetdry::{GRAVITY, H_DRY};

/// Packed MUSCL slopes `[dh, deta, du, dv]` for a single cell.
pub(crate) type Slope4 = [f64; 4];

/// Pre-allocated L1-resident packed row slope and MUSCL-Hancock half-step
/// predictor buffers for zero-allocation second-order stepping.
#[derive(Debug, Clone)]
pub(crate) struct MusclScratch {
    /// Current-row X-direction packed slopes `[dh, deta, du, dv]`.
    pub sx: Vec<Slope4>,
    /// Two-row rolling Z-direction packed slopes `[dh, deta, du, dv]`.
    pub sz: [Vec<Slope4>; 2],
    /// Flat two-row half-step predicted `(h, u, v)` buffer of length `6 * width`
    /// (slot `s` occupies `s * 3 * w .. (s + 1) * 3 * w`, laid out as `[h | u | v]`).
    pub pred: Vec<f64>,
}

impl MusclScratch {
    /// Allocates reusable packed slope and predictor buffers for a grid of width `width`.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn new(width: usize) -> Self {
        Self {
            sx: vec![[0.0; 4]; width],
            sz: [vec![[0.0; 4]; width], vec![[0.0; 4]; width]],
            pred: vec![0.0; 6 * width],
        }
    }

    /// Returns `(h, u, v)` predicted slices for rolling slot `slot` (`0` or `1`).
    #[inline]
    pub fn pred_row(&self, slot: usize, w: usize) -> (&[f64], &[f64], &[f64]) {
        let base = slot * 3 * w;
        (
            &self.pred[base..base + w],
            &self.pred[base + w..base + 2 * w],
            &self.pred[base + 2 * w..base + 3 * w],
        )
    }
}

/// Scalar ghost-cell state at a domain boundary edge.
#[inline]
pub(crate) fn ghost_state(
    boundary: Boundary,
    inward_sign: f64,
    z_edge: f64,
    z_inner: f64,
    h_edge: f64,
    u_edge: f64,
    v_edge: f64,
) -> (f64, f64, f64, f64) {
    match boundary {
        Boundary::Closed => (z_edge, h_edge, -u_edge, v_edge),
        Boundary::Open => (2.0 * z_edge - z_inner, h_edge, u_edge, v_edge),
        Boundary::FixedInflow { depth, velocity } => {
            (z_edge, depth.max(0.0), inward_sign * velocity, 0.0)
        }
        Boundary::FixedDepth { depth } => (z_edge, depth.max(0.0), u_edge, v_edge),
    }
}

#[inline]
fn centered_bed_source_cell(bed: f64, d: f64, slope: Slope4) -> f64 {
    if d > H_DRY {
        let dh = slope[0];
        let deta = slope[1];
        let h_l = d - 0.5 * dh;
        let h_r = d + 0.5 * dh;
        let eta_c = bed + d;
        let z_l = (eta_c - 0.5 * deta) - h_l;
        let z_r = (eta_c + 0.5 * deta) - h_r;
        centered_bed_source(h_l, h_r, z_l, z_r)
    } else {
        0.0
    }
}

/// Adds centered second-order bed-slope source term over `start..end`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn add_centered_bed_source_range(
    start: usize,
    end: usize,
    bed_r: &[f64],
    d_r: &[f64],
    slopes: &[Slope4],
    mom_r: &mut [f64],
) {
    let end = end
        .min(bed_r.len())
        .min(d_r.len())
        .min(slopes.len())
        .min(mom_r.len());
    let (bed_r, d_r, slopes, mom_r) = (
        &bed_r[..end],
        &d_r[..end],
        &slopes[..end],
        &mut mom_r[..end],
    );
    #[cfg(target_arch = "wasm32")]
    for i in start..end {
        mom_r[i] += centered_bed_source_cell(bed_r[i], d_r[i], slopes[i]);
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let v_zero = F64x2::splat(0.0);
        let v_half = F64x2::splat(0.5);
        let v_neg_half_g = F64x2::splat(-0.5 * GRAVITY);
        let v_hdry = F64x2::splat(H_DRY);
        let mut i = start;
        while i + 2 <= end {
            let d = F64x2::new(d_r[i], d_r[i + 1]);
            let bed = F64x2::new(bed_r[i], bed_r[i + 1]);
            let dh = F64x2::new(slopes[i][0], slopes[i + 1][0]);
            let deta = F64x2::new(slopes[i][1], slopes[i + 1][1]);
            let h_l = d - v_half * dh;
            let h_r = d + v_half * dh;
            let eta_c = bed + d;
            let z_l = (eta_c - v_half * deta) - h_l;
            let z_r = (eta_c + v_half * deta) - h_r;
            let src = F64x2::select(
                d.gt(v_hdry),
                v_neg_half_g * (h_l + h_r) * (z_r - z_l),
                v_zero,
            );
            let sa = src.to_array();
            mom_r[i] += sa[0];
            mom_r[i + 1] += sa[1];
            i += 2;
        }
        if i < end {
            mom_r[i] += centered_bed_source_cell(bed_r[i], d_r[i], slopes[i]);
        }
    }
}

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
    a.min(b).max(0.0) + a.max(b).min(0.0)
}

#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
fn minmod_x2(a: F64x2, b: F64x2) -> F64x2 {
    let v_zero = F64x2::splat(0.0);
    a.min(b).max(v_zero) + a.max(b).min(v_zero)
}

/// Centered second-order bed-slope source term (Audusse et al. 2004, Eq. 3.6):
/// `-0.5 * g * (h_l + h_r) * (z_r - z_l)`.
///
/// Exactly balances `0.5 * g * (h_r^2 - h_l^2)` whenever `h_l + z_l == h_r + z_r`.
#[inline]
pub fn centered_bed_source(h_l: f64, h_r: f64, z_l: f64, z_r: f64) -> f64 {
    -0.5 * GRAVITY * (h_l + h_r) * (z_r - z_l)
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn slope_cell_scalar(
    bm: f64,
    bc: f64,
    bp: f64,
    dm: f64,
    dc: f64,
    dp: f64,
    um: f64,
    uc: f64,
    up: f64,
    vm: f64,
    vc: f64,
    vp: f64,
) -> Slope4 {
    let em = bm + dm;
    let ec = bc + dc;
    let ep = bp + dp;
    let se = minmod(ec - em, ep - ec);
    if dc > H_DRY {
        [
            minmod(dc - dm, dp - dc),
            se,
            minmod(uc - um, up - uc),
            minmod(vc - vm, vp - vc),
        ]
    } else {
        [0.0, se, 0.0, 0.0]
    }
}

/// Computes packed minmod MUSCL slopes `[dh, deta, du, dv]` across `n` cells
/// from minus (`_m`), center (`_c`), and plus (`_p`) neighbor slices.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_slopes_3slice(
    bed_m: &[f64],
    bed_c: &[f64],
    bed_p: &[f64],
    d_m: &[f64],
    d_c: &[f64],
    d_p: &[f64],
    u_m: &[f64],
    u_c: &[f64],
    u_p: &[f64],
    v_m: &[f64],
    v_c: &[f64],
    v_p: &[f64],
    out: &mut [Slope4],
) {
    let n = out
        .len()
        .min(bed_m.len())
        .min(bed_c.len())
        .min(bed_p.len())
        .min(d_m.len())
        .min(d_c.len())
        .min(d_p.len())
        .min(u_m.len())
        .min(u_c.len())
        .min(u_p.len())
        .min(v_m.len())
        .min(v_c.len())
        .min(v_p.len());
    let (bed_m, bed_c, bed_p) = (&bed_m[..n], &bed_c[..n], &bed_p[..n]);
    let (d_m, d_c, d_p) = (&d_m[..n], &d_c[..n], &d_p[..n]);
    let (u_m, u_c, u_p) = (&u_m[..n], &u_c[..n], &u_p[..n]);
    let (v_m, v_c, v_p) = (&v_m[..n], &v_c[..n], &v_p[..n]);
    let out = &mut out[..n];

    #[cfg(target_arch = "wasm32")]
    for x in 0..n {
        out[x] = slope_cell_scalar(
            bed_m[x], bed_c[x], bed_p[x], d_m[x], d_c[x], d_p[x], u_m[x], u_c[x], u_p[x], v_m[x],
            v_c[x], v_p[x],
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let v_zero = F64x2::splat(0.0);
        let v_hdry = F64x2::splat(H_DRY);
        let mut x = 0;
        while x + 2 <= n {
            let dm = F64x2::new(d_m[x], d_m[x + 1]);
            let dc = F64x2::new(d_c[x], d_c[x + 1]);
            let dp = F64x2::new(d_p[x], d_p[x + 1]);
            let em = F64x2::new(bed_m[x], bed_m[x + 1]) + dm;
            let ec = F64x2::new(bed_c[x], bed_c[x + 1]) + dc;
            let ep = F64x2::new(bed_p[x], bed_p[x + 1]) + dp;
            let se = minmod_x2(ec - em, ep - ec);
            let wet = dc.gt(v_hdry);
            let sh = F64x2::select(wet, minmod_x2(dc - dm, dp - dc), v_zero);
            let uc = F64x2::new(u_c[x], u_c[x + 1]);
            let su = F64x2::select(
                wet,
                minmod_x2(
                    uc - F64x2::new(u_m[x], u_m[x + 1]),
                    F64x2::new(u_p[x], u_p[x + 1]) - uc,
                ),
                v_zero,
            );
            let vc = F64x2::new(v_c[x], v_c[x + 1]);
            let sv = F64x2::select(
                wet,
                minmod_x2(
                    vc - F64x2::new(v_m[x], v_m[x + 1]),
                    F64x2::new(v_p[x], v_p[x + 1]) - vc,
                ),
                v_zero,
            );
            let (sha, sea, sua, sva) = (sh.to_array(), se.to_array(), su.to_array(), sv.to_array());
            out[x] = [sha[0], sea[0], sua[0], sva[0]];
            out[x + 1] = [sha[1], sea[1], sua[1], sva[1]];
            x += 2;
        }
        if x < n {
            out[x] = slope_cell_scalar(
                bed_m[x], bed_c[x], bed_p[x], d_m[x], d_c[x], d_p[x], u_m[x], u_c[x], u_p[x],
                v_m[x], v_c[x], v_p[x],
            );
        }
    }
}

/// Computes X-direction minmod MUSCL slopes for a single row of length `w`,
/// leaving boundary cells `0` and `w - 1` at zero slope.
#[inline]
pub(crate) fn compute_x_slopes_row(
    bed: &[f64],
    depth: &[f64],
    u: &[f64],
    v: &[f64],
    out: &mut [Slope4],
) {
    let w = depth.len();
    out[0] = [0.0; 4];
    if w <= 2 {
        if w == 2 {
            out[1] = [0.0; 4];
        }
        return;
    }
    let last = w - 1;
    out[last] = [0.0; 4];
    compute_slopes_3slice(
        &bed[..last - 1],
        &bed[1..last],
        &bed[2..w],
        &depth[..last - 1],
        &depth[1..last],
        &depth[2..w],
        &u[..last - 1],
        &u[1..last],
        &u[2..w],
        &v[..last - 1],
        &v[1..last],
        &v[2..w],
        &mut out[1..last],
    );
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

    /// `MusclScratch::pred_row` exposes distinct `(h, u, v)` slices for rolling slots 0 and 1.
    #[test]
    fn muscl_scratch_pred_row_exposes_distinct_rolling_slots() {
        let w = 4;
        let mut scratch = MusclScratch::new(w);
        for (i, val) in scratch.pred.iter_mut().enumerate() {
            *val = i as f64;
        }
        let (h0, u0, v0) = scratch.pred_row(0, w);
        assert_eq!(h0, &[0.0, 1.0, 2.0, 3.0]);
        assert_eq!(u0, &[4.0, 5.0, 6.0, 7.0]);
        assert_eq!(v0, &[8.0, 9.0, 10.0, 11.0]);

        let (h1, u1, v1) = scratch.pred_row(1, w);
        assert_eq!(h1, &[12.0, 13.0, 14.0, 15.0]);
        assert_eq!(u1, &[16.0, 17.0, 18.0, 19.0]);
        assert_eq!(v1, &[20.0, 21.0, 22.0, 23.0]);
    }
}
