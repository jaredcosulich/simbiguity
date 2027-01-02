//! Single-stage MUSCL-Hancock half-step predictor for well-balanced shallow water.
//!
//! Evolves cell primitive states `(h, u, v)` by `0.5 * dt` using the limited
//! X/Z minmod slopes so the single-pass Audusse-HLL update is second-order
//! accurate and linearly stable in both space and time while remaining
//! identically zero-delta for lake at rest, dry cells, and thin runoff films.

use simbiguity_math::float::abs;
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
use simbiguity_math::simd::F64x2;

use crate::reconstruct::{compute_slopes_3slice, compute_x_slopes_row, MusclScratch, Slope4};
use crate::wetdry::{GRAVITY, H_DRY};

#[inline]
fn hancock_cell_scalar(
    half_scale: f64,
    h: f64,
    ux: f64,
    vx: f64,
    sx: Slope4,
    sz: Slope4,
) -> (f64, f64, f64) {
    if h > H_DRY {
        let [sh_x, se_x, su_x, sv_x] = sx;
        let [sh_z, se_z, su_z, sv_z] = sz;
        if abs(se_x) < h && abs(se_z) < h {
            let dh_raw = (-half_scale) * (ux * sh_x + h * su_x + vx * sh_z + h * sv_z);
            let dh_p = dh_raw.max(-0.25 * h).min(0.25 * h);
            let oh = h + dh_p;
            let ou = ux - half_scale * (ux * su_x + vx * su_z + GRAVITY * se_x);
            let ov = vx - half_scale * (ux * sv_x + vx * sv_z + GRAVITY * se_z);
            (oh, ou, ov)
        } else {
            (h, ux, vx)
        }
    } else {
        (h, 0.0, 0.0)
    }
}

/// Computes single-stage MUSCL-Hancock half-step predicted primitive states
/// `(h^{n+1/2}, u^{n+1/2}, v^{n+1/2})` for one row from `half_scale = 0.5 * dt / dx`
/// and the limited X/Z slopes `(sx, sz)`.
///
/// Identically zero-delta for lake at rest (`u = v = 0`, `deta = 0`), dry cells,
/// and thin runoff films on steep slopes (`|deta| >= h`), while clamping `|dh_p| <= 0.25 * h`
/// so all four reconstructed face depths stay strictly positive and volume-conserving.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_hancock_predicted_row(
    half_scale: f64,
    depth: &[f64],
    u: &[f64],
    v: &[f64],
    sx: &[Slope4],
    sz: &[Slope4],
    out_h: &mut [f64],
    out_u: &mut [f64],
    out_v: &mut [f64],
) {
    let w = depth
        .len()
        .min(u.len())
        .min(v.len())
        .min(sx.len())
        .min(sz.len())
        .min(out_h.len())
        .min(out_u.len())
        .min(out_v.len());
    let (depth, u, v, sx, sz) = (&depth[..w], &u[..w], &v[..w], &sx[..w], &sz[..w]);
    let (out_h, out_u, out_v) = (&mut out_h[..w], &mut out_u[..w], &mut out_v[..w]);

    #[cfg(all(target_arch = "wasm32", not(target_feature = "simd128")))]
    for x in 0..w {
        let (oh, ou, ov) = hancock_cell_scalar(half_scale, depth[x], u[x], v[x], sx[x], sz[x]);
        out_h[x] = oh;
        out_u[x] = ou;
        out_v[x] = ov;
    }

    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    {
        let v_zero = F64x2::splat(0.0);
        let v_hdry = F64x2::splat(H_DRY);
        let v_hs = F64x2::splat(half_scale);
        let v_neg_hs = F64x2::splat(-half_scale);
        let v_quarter = F64x2::splat(0.25);
        let v_neg_quarter = F64x2::splat(-0.25);
        let v_g = F64x2::splat(GRAVITY);

        let mut x = 0;
        while x + 2 <= w {
            let h = F64x2::new(depth[x], depth[x + 1]);
            let ux = F64x2::new(u[x], u[x + 1]);
            let vx = F64x2::new(v[x], v[x + 1]);
            let [sh_x0, se_x0, su_x0, sv_x0] = sx[x];
            let [sh_x1, se_x1, su_x1, sv_x1] = sx[x + 1];
            let [sh_z0, se_z0, su_z0, sv_z0] = sz[x];
            let [sh_z1, se_z1, su_z1, sv_z1] = sz[x + 1];
            let sh_x = F64x2::new(sh_x0, sh_x1);
            let se_x = F64x2::new(se_x0, se_x1);
            let su_x = F64x2::new(su_x0, su_x1);
            let sv_x = F64x2::new(sv_x0, sv_x1);
            let sh_z = F64x2::new(sh_z0, sh_z1);
            let se_z = F64x2::new(se_z0, se_z1);
            let su_z = F64x2::new(su_z0, su_z1);
            let sv_z = F64x2::new(sv_z0, sv_z1);

            let wet = h.gt(v_hdry);
            let smooth_x = h.gt(se_x.abs());
            let smooth_z = h.gt(se_z.abs());
            let dh_raw = v_neg_hs * (ux * sh_x + h * su_x + vx * sh_z + h * sv_z);
            let dh_p = dh_raw.max(v_neg_quarter * h).min(v_quarter * h);
            let h_act = h + dh_p;
            let u_act = ux - v_hs * (ux * su_x + vx * su_z + v_g * se_x);
            let v_act = vx - v_hs * (ux * sv_x + vx * sv_z + v_g * se_z);

            let oh = F64x2::select(
                wet,
                F64x2::select(smooth_x, F64x2::select(smooth_z, h_act, h), h),
                h,
            );
            let ou = F64x2::select(
                wet,
                F64x2::select(smooth_x, F64x2::select(smooth_z, u_act, ux), ux),
                v_zero,
            );
            let ov = F64x2::select(
                wet,
                F64x2::select(smooth_x, F64x2::select(smooth_z, v_act, vx), vx),
                v_zero,
            );
            let (ha, ua, va) = (oh.to_array(), ou.to_array(), ov.to_array());
            out_h[x] = ha[0];
            out_u[x] = ua[0];
            out_v[x] = va[0];
            out_h[x + 1] = ha[1];
            out_u[x + 1] = ua[1];
            out_v[x + 1] = va[1];
            x += 2;
        }
        if x < w {
            let (oh, ou, ov) = hancock_cell_scalar(half_scale, depth[x], u[x], v[x], sx[x], sz[x]);
            out_h[x] = oh;
            out_u[x] = ou;
            out_v[x] = ov;
        }
    }
}

/// Computes X/Z minmod slopes and MUSCL-Hancock half-step predicted states for row `z`
/// into `scratch`, leaving boundary slopes at zero when an axis is inactive or at an edge.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_hancock_row(
    z: usize,
    w: usize,
    h_rows: usize,
    do_x: bool,
    do_z: bool,
    half_scale: f64,
    bed: &[f64],
    depth: &[f64],
    uv_buf: &[f64],
    uv_stride: usize,
    scratch: &mut MusclScratch,
) {
    let cur = z & 1;
    let row = z * w;
    let v_off = w + 8;
    let bed_r = &bed[row..row + w];
    let d_r = &depth[row..row + w];
    let uv_r = &uv_buf[z * uv_stride..z * uv_stride + uv_stride];
    let u_r = &uv_r[..w];
    let v_r = &uv_r[v_off..v_off + w];

    if do_x {
        compute_x_slopes_row(bed_r, d_r, u_r, v_r, &mut scratch.sx);
    } else {
        scratch.sx[..w].fill([0.0; 4]);
    }
    if do_z && z > 0 && z + 1 < h_rows {
        let prev_row = row - w;
        let next_row = row + w;
        let uv_p = &uv_buf[(z - 1) * uv_stride..(z - 1) * uv_stride + uv_stride];
        let uv_n = &uv_buf[(z + 1) * uv_stride..(z + 1) * uv_stride + uv_stride];
        compute_slopes_3slice(
            &bed[prev_row..prev_row + w],
            bed_r,
            &bed[next_row..next_row + w],
            &depth[prev_row..prev_row + w],
            d_r,
            &depth[next_row..next_row + w],
            &uv_p[..w],
            u_r,
            &uv_n[..w],
            &uv_p[v_off..v_off + w],
            v_r,
            &uv_n[v_off..v_off + w],
            &mut scratch.sz[cur][..w],
        );
    } else {
        scratch.sz[cur][..w].fill([0.0; 4]);
    }
    let base = cur * 3 * w;
    let (out_h, rest) = scratch.pred[base..base + 3 * w].split_at_mut(w);
    let (out_u, out_v) = rest.split_at_mut(w);
    compute_hancock_predicted_row(
        half_scale,
        d_r,
        u_r,
        v_r,
        &scratch.sx[..w],
        &scratch.sz[cur][..w],
        out_h,
        out_u,
        out_v,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MUSCL-Hancock half-step predictor is identically zero-delta for lake at rest and dry cells.
    #[test]
    fn hancock_predictor_preserves_lake_at_rest_and_dry_cells() {
        let depth = [0.0, 1.5, 2.0];
        let u = [0.0; 3];
        let v = [0.0; 3];
        let sx = [[0.0; 4], [0.4, 0.0, 0.0, 0.0], [-0.3, 0.0, 0.0, 0.0]];
        let sz = [[0.0; 4], [-0.2, 0.0, 0.0, 0.0], [0.1, 0.0, 0.0, 0.0]];
        let (mut oh, mut ou, mut ov) = ([0.0; 3], [1.0; 3], [1.0; 3]);
        compute_hancock_predicted_row(0.2, &depth, &u, &v, &sx, &sz, &mut oh, &mut ou, &mut ov);
        assert_eq!(oh, depth);
        assert_eq!(ou, [0.0; 3]);
        assert_eq!(ov, [0.0; 3]);
    }

    /// MUSCL-Hancock half-step predictor evolves moving primitive states by the
    /// exact 2D convective and gravity-slope terms and clamps negative depth overshoot.
    #[test]
    fn hancock_predictor_evolves_moving_flow_and_clamps_non_negative_faces() {
        let half_scale = 0.1;
        let depth = [2.0, 0.2];
        let u = [1.5, 2.0];
        let v = [-0.5, 0.0];
        let sx = [[-0.2, -0.1, 0.3, -0.1], [0.1, 0.0, 20.0, 0.0]];
        let sz = [[0.1, 0.05, -0.2, 0.4], [0.0; 4]];
        let (mut oh, mut ou, mut ov) = ([0.0; 2], [0.0; 2], [0.0; 2]);
        compute_hancock_predicted_row(
            half_scale, &depth, &u, &v, &sx, &sz, &mut oh, &mut ou, &mut ov,
        );

        let expected_h0 = 2.0 - half_scale * (1.5 * (-0.2) + 2.0 * 0.3 + (-0.5) * 0.1 + 2.0 * 0.4);
        let expected_u0 = 1.5 - half_scale * (1.5 * 0.3 + (-0.5) * (-0.2) + GRAVITY * (-0.1));
        let expected_v0 = -0.5 - half_scale * (1.5 * (-0.1) + (-0.5) * 0.4 + GRAVITY * 0.05);
        assert!((oh[0] - expected_h0).abs() < 1e-14);
        assert!((ou[0] - expected_u0).abs() < 1e-14);
        assert!((ov[0] - expected_v0).abs() < 1e-14);

        assert!(oh[1] - 0.5 * sx[1][0] > 0.0);
        assert!(oh[1] + 0.5 * sx[1][0] > 0.0);
        assert!((oh[1] - 0.75 * depth[1]).abs() < 1e-14);
    }

    /// MUSCL-Hancock predictor skips thin runoff films where `|deta| >= h` so
    /// steep terrain slopes cannot overshoot CFL and break volume conservation.
    #[test]
    fn hancock_predictor_skips_thin_films_on_steep_slopes() {
        let depth = [0.005, 0.005];
        let u = [0.1, -0.2];
        let v = [0.05, 0.0];
        let sx = [[0.0, -0.5, 0.0, 0.0], [0.0, 0.001, 0.0, 0.0]];
        let sz = [[0.0, 0.0, 0.0, 0.0], [0.0, 0.01, 0.0, 0.0]];
        let (mut oh, mut ou, mut ov) = ([0.0; 2], [0.0; 2], [0.0; 2]);
        compute_hancock_predicted_row(0.2, &depth, &u, &v, &sx, &sz, &mut oh, &mut ou, &mut ov);
        assert_eq!(oh, depth);
        assert_eq!(ou, u);
        assert_eq!(ov, v);
    }

    /// SIMD predictor path matches the scalar cell kernel bit-for-bit across
    /// wet, dry, thin-film, and clamped cells (ensuring native/WASM determinism).
    #[test]
    fn hancock_simd_matches_scalar_bit_for_bit() {
        let depth = [0.0, 1.8, 0.004, 0.25, 2.1];
        let u = [0.0, 2.2, 0.1, -1.3, 0.7];
        let v = [0.0, -0.4, 0.02, 0.8, -0.2];
        let sx = [
            [0.0; 4],
            [-0.1, -0.05, 0.2, -0.05],
            [0.0, -0.2, 0.0, 0.0],
            [0.1, 0.01, 15.0, 0.0],
            [0.05, 0.02, -0.1, 0.03],
        ];
        let sz = [
            [0.0; 4],
            [0.03, 0.01, -0.04, 0.08],
            [0.0; 4],
            [0.0; 4],
            [-0.02, 0.01, 0.05, -0.03],
        ];
        let (mut oh, mut ou, mut ov) = ([0.0; 5], [0.0; 5], [0.0; 5]);
        compute_hancock_predicted_row(0.15, &depth, &u, &v, &sx, &sz, &mut oh, &mut ou, &mut ov);
        for i in 0..5 {
            let (sh, su, sv) = hancock_cell_scalar(0.15, depth[i], u[i], v[i], sx[i], sz[i]);
            assert_eq!(oh[i].to_bits(), sh.to_bits(), "h mismatch at {i}");
            assert_eq!(ou[i].to_bits(), su.to_bits(), "u mismatch at {i}");
            assert_eq!(ov[i].to_bits(), sv.to_bits(), "v mismatch at {i}");
        }
    }
}
