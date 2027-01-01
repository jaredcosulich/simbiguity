//! Second-order MacCormack advection with the Selle et al. (2008) min/max
//! limiter for cell-centred fields and staggered MAC velocity faces.

use alloc::vec;
use alloc::vec::Vec;

use crate::grid::Grid;

#[cfg(not(target_arch = "wasm32"))]
use super::backtrace_x2;
use super::{backtrace, face_position};
#[cfg(not(target_arch = "wasm32"))]
use simbiguity_math::F64x2;

/// Applies the MacCormack error correction `fwd + ½(orig − bwd)` and reverts
/// to the unconditionally stable semi-Lagrangian sample `fwd` whenever the
/// corrected value would lie outside the upstream stencil range `[lo, hi]`.
#[inline]
pub(crate) fn limit_maccormack(orig: f64, fwd: f64, bwd: f64, lo: f64, hi: f64) -> f64 {
    let corrected = fwd + 0.5 * (orig - bwd);
    if corrected < lo || corrected > hi {
        fwd
    } else {
        corrected
    }
}

/// Second-order MacCormack advection of a cell-centred field `q` by flow `u`
/// with the Selle et al. (2008) min/max limiter, writing into `out` without
/// allocating.
///
/// `fwd` and `bwd` are caller-provided scratch slices of length at least
/// `grid.cell_count()`. Wherever the error-corrected value falls outside the
/// min/max of the upstream interpolation stencil, it falls back to the
/// first-order semi-Lagrangian value in `fwd`, keeping the scheme
/// unconditionally stable.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn advect_maccormack_into(
    grid: &Grid,
    u: &[Vec<f64>; 3],
    q: &[f64],
    dt: f64,
    fwd: &mut [f64],
    bwd: &mut [f64],
    out: &mut [f64],
) {
    let cells = grid.cell_count();
    let fwd = &mut fwd[..cells];
    let bwd = &mut bwd[..cells];
    let out = &mut out[..cells];
    let solids = grid.solids();
    // Pass 1: forward backtrace once per fluid cell, storing (fwd, lo, hi) across
    // the caller-provided scratch slices without allocating.
    for c in 0..cells {
        if solids[c] {
            fwd[c] = q[c];
            bwd[c] = q[c];
            out[c] = q[c];
            continue;
        }
        let from = backtrace(grid, u, grid.cell_centre(grid.cell_ijk(c)), dt);
        let (val, lo, hi) = grid.sample_cell_with_bounds(q, from);
        fwd[c] = val;
        bwd[c] = lo;
        out[c] = hi;
    }
    // Pass 2: backward backtrace once per fluid cell and apply the min/max limiter.
    for c in 0..cells {
        if solids[c] {
            out[c] = q[c];
            continue;
        }
        let lo = bwd[c];
        let hi = out[c];
        let bwd_from = backtrace(grid, u, grid.cell_centre(grid.cell_ijk(c)), -dt);
        let bwd_val = grid.sample_cell(fwd, bwd_from);
        out[c] = limit_maccormack(q[c], fwd[c], bwd_val, lo, hi);
    }
}

/// Allocating wrapper around [`advect_maccormack_into`].
pub fn advect_maccormack(grid: &Grid, u: &[Vec<f64>; 3], q: &[f64], dt: f64) -> Vec<f64> {
    let cells = grid.cell_count();
    let mut fwd = vec![0.0; cells];
    let mut bwd = vec![0.0; cells];
    let mut out = vec![0.0; cells];
    advect_maccormack_into(grid, u, q, dt, &mut fwd, &mut bwd, &mut out);
    out
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn face_trace_clamped(grid: &Grid, a: usize, p: [f64; 3]) -> bool {
    let d = grid.face_dims(a);
    let h = grid.spacing();
    (0..3).any(|b| {
        if !grid.active(b) || grid.periodic(b) {
            return false;
        }
        let off = if b == a { 0.0 } else { 0.5 };
        let g = p[b] / h - off;
        g < 0.0 || g > (d[b] - 1) as f64
    })
}

/// Second-order MacCormack advection of velocity component `a` by flow `u`
/// with the Selle et al. (2008) min/max limiter, writing into `out` without
/// allocating.
///
/// `fwd` and `bwd` are caller-provided scratch slices of length at least
/// `grid.face_dims(a).iter().product()`. Wherever the error-corrected value
/// falls outside the min/max of the upstream interpolation stencil, it falls
/// back to the first-order semi-Lagrangian value in `fwd`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn advect_faces_maccormack_into(
    grid: &Grid,
    u: &[Vec<f64>; 3],
    a: usize,
    dt: f64,
    fwd: &mut [f64],
    bwd: &mut [f64],
    out: &mut [f64],
) {
    let d = grid.face_dims(a);
    let count = d[0] * d[1] * d[2];
    let fwd = &mut fwd[..count];
    let bwd = &mut bwd[..count];
    let out = &mut out[..count];
    let kinds = grid.face_kinds(a);
    #[cfg(not(target_arch = "wasm32"))]
    if grid.dims()[2] == 1 {
        advect_faces_maccormack_2d_x2(grid, u, a, dt, fwd, bwd, out);
        return;
    }
    // Pass 1: forward backtrace once per free face, storing (fwd, lo/NaN, hi).
    for f in 0..count {
        if let crate::grid::Face::Fixed(v) = kinds[f] {
            fwd[f] = v;
            bwd[f] = f64::NAN;
            out[f] = v;
            continue;
        }
        let p = face_position(grid, a, grid.face_ijk(a, f));
        let from = backtrace(grid, u, p, dt);
        let (val, lo, hi) = grid.sample_face_with_bounds(a, &u[a], from);
        fwd[f] = val;
        bwd[f] = if face_trace_clamped(grid, a, from) {
            f64::NAN
        } else {
            lo
        };
        out[f] = hi;
    }
    grid.impose(a, fwd);
    // Pass 2: backward backtrace once per unclamped free face and apply limiter.
    for f in 0..count {
        let lo = bwd[f];
        let hi = out[f];
        if lo.is_nan() {
            out[f] = fwd[f];
            continue;
        }
        let p = face_position(grid, a, grid.face_ijk(a, f));
        let bwd_from = backtrace(grid, u, p, -dt);
        if face_trace_clamped(grid, a, bwd_from) {
            out[f] = fwd[f];
        } else {
            let bwd_val = grid.sample_face(a, fwd, bwd_from);
            out[f] = limit_maccormack(u[a][f], fwd[f], bwd_val, lo, hi);
        }
    }
}

/// Returns `true` when 2D point `(px, py)` falls outside the unclamped face range.
#[cfg(not(target_arch = "wasm32"))]
#[inline]
fn is_face_clamped_2d(grid: &Grid, a: usize, px: f64, py: f64) -> bool {
    let d = grid.face_dims(a);
    let inv_h = 1.0 / grid.spacing();
    let ox = if a == 0 { 0.0 } else { 0.5 };
    let oy = if a == 1 { 0.0 } else { 0.5 };
    let cx = if grid.periodic(0) {
        false
    } else {
        let g = px * inv_h - ox;
        g < 0.0 || g > (d[0] - 1) as f64
    };
    let cy = if grid.periodic(1) {
        false
    } else {
        let g = py * inv_h - oy;
        g < 0.0 || g > (d[1] - 1) as f64
    };
    cx || cy
}

/// Pass 1 of 2D SIMD MacCormack face advection: forward backtrace + `(fwd, lo/NaN, hi)`.
#[cfg(not(target_arch = "wasm32"))]
fn maccormack_faces_2d_forward_x2(
    grid: &Grid,
    u: &[Vec<f64>; 3],
    a: usize,
    dt: f64,
    fwd: &mut [f64],
    bwd: &mut [f64],
    out: &mut [f64],
) {
    let d = grid.face_dims(a);
    let h = grid.spacing();
    let ox = if a == 0 { 0.0 } else { 0.5 };
    let oy = if a == 1 { 0.0 } else { 0.5 };
    let pz = F64x2::splat(0.5 * h);
    let kinds = grid.face_kinds(a);
    let ua = &u[a];
    for j in 0..d[1] {
        let row = j * d[0];
        let py_s = (j as f64 + oy) * h;
        let py = F64x2::splat(py_s);
        let mut i = 0;
        while i + 2 <= d[0] {
            let f0 = row + i;
            let f1 = f0 + 1;
            let fixed0 = matches!(kinds[f0], crate::grid::Face::Fixed(_));
            let fixed1 = matches!(kinds[f1], crate::grid::Face::Fixed(_));
            if fixed0 && fixed1 {
                if let crate::grid::Face::Fixed(v) = kinds[f0] {
                    fwd[f0] = v;
                    bwd[f0] = f64::NAN;
                    out[f0] = v;
                }
                if let crate::grid::Face::Fixed(v) = kinds[f1] {
                    fwd[f1] = v;
                    bwd[f1] = f64::NAN;
                    out[f1] = v;
                }
                i += 2;
                continue;
            }
            let px = F64x2::new((i as f64 + ox) * h, ((i + 1) as f64 + ox) * h);
            let from = backtrace_x2(grid, u, [px, py, pz], dt);
            let (val, lo, hi) = grid.sample_face_with_bounds_2d_x2(a, ua, [from[0], from[1]]);
            let [fx0, fx1] = from[0].to_array();
            let [fy0, fy1] = from[1].to_array();
            let [v0, v1] = val.to_array();
            let [lo0, lo1] = lo.to_array();
            let [hi0, hi1] = hi.to_array();
            for (f, fx, fy, v, l, hi_v) in
                [(f0, fx0, fy0, v0, lo0, hi0), (f1, fx1, fy1, v1, lo1, hi1)]
            {
                if let crate::grid::Face::Fixed(fv) = kinds[f] {
                    fwd[f] = fv;
                    bwd[f] = f64::NAN;
                    out[f] = fv;
                } else {
                    fwd[f] = v;
                    bwd[f] = if is_face_clamped_2d(grid, a, fx, fy) {
                        f64::NAN
                    } else {
                        l
                    };
                    out[f] = hi_v;
                }
            }
            i += 2;
        }
        while i < d[0] {
            let f = row + i;
            if let crate::grid::Face::Fixed(v) = kinds[f] {
                fwd[f] = v;
                bwd[f] = f64::NAN;
                out[f] = v;
            } else {
                let from = backtrace(grid, u, [(i as f64 + ox) * h, py_s, 0.5 * h], dt);
                let (v, lo, hi) = grid.sample_face_with_bounds(a, ua, from);
                fwd[f] = v;
                bwd[f] = if is_face_clamped_2d(grid, a, from[0], from[1]) {
                    f64::NAN
                } else {
                    lo
                };
                out[f] = hi;
            }
            i += 1;
        }
    }
}

/// Pass 2 of 2D SIMD MacCormack face advection: backward backtrace + min/max limiter.
#[cfg(not(target_arch = "wasm32"))]
fn maccormack_faces_2d_backward_x2(
    grid: &Grid,
    u: &[Vec<f64>; 3],
    a: usize,
    dt: f64,
    fwd: &[f64],
    bwd: &[f64],
    out: &mut [f64],
) {
    let d = grid.face_dims(a);
    let h = grid.spacing();
    let ox = if a == 0 { 0.0 } else { 0.5 };
    let oy = if a == 1 { 0.0 } else { 0.5 };
    let pz = F64x2::splat(0.5 * h);
    let ua = &u[a];
    for j in 0..d[1] {
        let row = j * d[0];
        let py_s = (j as f64 + oy) * h;
        let py = F64x2::splat(py_s);
        let mut i = 0;
        while i + 2 <= d[0] {
            let f0 = row + i;
            let f1 = f0 + 1;
            let (lo0, lo1) = (bwd[f0], bwd[f1]);
            let (hi0, hi1) = (out[f0], out[f1]);
            if lo0.is_nan() && lo1.is_nan() {
                out[f0] = fwd[f0];
                out[f1] = fwd[f1];
                i += 2;
                continue;
            }
            let px = F64x2::new((i as f64 + ox) * h, ((i + 1) as f64 + ox) * h);
            let bfrom = backtrace_x2(grid, u, [px, py, pz], -dt);
            let bval = grid.sample_face_x2(a, fwd, bfrom);
            let [bx0, bx1] = bfrom[0].to_array();
            let [by0, by1] = bfrom[1].to_array();
            let [bv0, bv1] = bval.to_array();
            out[f0] = if lo0.is_nan() || is_face_clamped_2d(grid, a, bx0, by0) {
                fwd[f0]
            } else {
                limit_maccormack(ua[f0], fwd[f0], bv0, lo0, hi0)
            };
            out[f1] = if lo1.is_nan() || is_face_clamped_2d(grid, a, bx1, by1) {
                fwd[f1]
            } else {
                limit_maccormack(ua[f1], fwd[f1], bv1, lo1, hi1)
            };
            i += 2;
        }
        while i < d[0] {
            let f = row + i;
            let (lo, hi) = (bwd[f], out[f]);
            if lo.is_nan() {
                out[f] = fwd[f];
            } else {
                let bfrom = backtrace(grid, u, [(i as f64 + ox) * h, py_s, 0.5 * h], -dt);
                out[f] = if is_face_clamped_2d(grid, a, bfrom[0], bfrom[1]) {
                    fwd[f]
                } else {
                    limit_maccormack(ua[f], fwd[f], grid.sample_face(a, fwd, bfrom), lo, hi)
                };
            }
            i += 1;
        }
    }
}

/// Two-lane SIMD 2D MacCormack face advection (`nz == 1`), matching the scalar
/// path while reusing `backtrace_x2` and `sample_face_with_bounds_2d_x2`.
#[cfg(not(target_arch = "wasm32"))]
fn advect_faces_maccormack_2d_x2(
    grid: &Grid,
    u: &[Vec<f64>; 3],
    a: usize,
    dt: f64,
    fwd: &mut [f64],
    bwd: &mut [f64],
    out: &mut [f64],
) {
    maccormack_faces_2d_forward_x2(grid, u, a, dt, fwd, bwd, out);
    grid.impose(a, fwd);
    maccormack_faces_2d_backward_x2(grid, u, a, dt, fwd, bwd, out);
}

/// Allocating wrapper around [`advect_faces_maccormack_into`].
pub fn advect_faces_maccormack(grid: &Grid, u: &[Vec<f64>; 3], a: usize, dt: f64) -> Vec<f64> {
    let d = grid.face_dims(a);
    let count = d[0] * d[1] * d[2];
    let mut fwd = vec![0.0; count];
    let mut bwd = vec![0.0; count];
    let mut out = vec![0.0; count];
    advect_faces_maccormack_into(grid, u, a, dt, &mut fwd, &mut bwd, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::{Boundaries, Boundary};
    use alloc::vec;
    use core::f64::consts::PI;

    fn wrapped(nx: usize, ny: usize) -> Grid {
        let mut b = Boundaries::closed();
        b.x = [Boundary::Periodic; 2];
        b.y = [Boundary::Periodic; 2];
        Grid::new(nx, ny, 1, 1.0, b).expect("valid periodic grid")
    }

    fn uniform(g: &Grid, vx: f64) -> [Vec<f64>; 3] {
        [
            vec![vx; g.face_dims(0).iter().product()],
            vec![0.0; g.face_dims(1).iter().product()],
            vec![0.0; g.face_dims(2).iter().product()],
        ]
    }

    /// `limit_maccormack` returns the error-corrected value when it stays
    /// inside `[lo, hi]` and reverts to the semi-Lagrangian sample `fwd`
    /// whenever the correction overshoots above `hi` or undershoots below `lo`.
    #[test]
    fn limit_maccormack_accepts_interior_and_falls_back_on_overshoot() {
        // Interior correction: 0.5 + 0.5 * (0.8 - 0.6) = 0.6 inside [0.0, 1.0].
        assert!((limit_maccormack(0.8, 0.5, 0.6, 0.0, 1.0) - 0.6).abs() < 1e-12);
        // Overshoot above hi = 1.0: 0.9 + 0.5 * (1.0 - 0.2) = 1.3 -> falls back to fwd = 0.9.
        assert_eq!(limit_maccormack(1.0, 0.9, 0.2, 0.0, 1.0), 0.9);
        // Undershoot below lo = 0.0: 0.1 + 0.5 * (0.0 - 0.8) = -0.3 -> falls back to fwd = 0.1.
        assert_eq!(limit_maccormack(0.0, 0.1, 0.8, 0.0, 1.0), 0.1);
        // Exact boundary hit is accepted without falling back.
        assert_eq!(limit_maccormack(1.0, 0.8, 0.6, 0.0, 1.0), 1.0);
    }

    /// A constant scalar field has zero gradient, so MacCormack advection
    /// preserves it identically everywhere.
    #[test]
    fn maccormack_leaves_a_uniform_field_unchanged() {
        let g = wrapped(6, 6);
        let u = uniform(&g, 0.7);
        let q = vec![3.5; g.cell_count()];
        let moved = advect_maccormack(&g, &u, &q, 0.4);
        assert!(moved.iter().all(|&v| (v - 3.5).abs() < 1e-12));
    }

    /// Shifting a puff by an exact integer cell width moves it without blur
    /// under MacCormack just as under semi-Lagrangian advection.
    #[test]
    fn maccormack_whole_cell_shift_moves_a_puff_exactly() {
        let g = wrapped(8, 4);
        let u = uniform(&g, 1.0);
        let mut q = vec![0.0; g.cell_count()];
        q[g.cell(2, 1, 0)] = 1.0;
        let mut fwd = vec![0.0; g.cell_count()];
        let mut bwd = vec![0.0; g.cell_count()];
        let mut moved = vec![0.0; g.cell_count()];
        advect_maccormack_into(&g, &u, &q, 1.0, &mut fwd, &mut bwd, &mut moved);
        assert_eq!(moved[g.cell(3, 1, 0)], 1.0);
        assert_eq!(moved[g.cell(2, 1, 0)], 0.0);
        assert_eq!(moved.iter().sum::<f64>(), 1.0);
    }

    /// The Selle et al. (2008) min/max limiter guarantees MacCormack advection
    /// of a sharp step or single-cell spike never creates a new minimum below
    /// `0` or a new maximum above `1`, keeping the scheme unconditionally stable.
    #[test]
    fn maccormack_clamp_never_creates_a_new_extreme() {
        let g = wrapped(16, 8);
        let u = uniform(&g, 0.43);
        let mut q = vec![0.0; g.cell_count()];
        // Sharp top-hat step + isolated spike.
        for j in 2..6 {
            for i in 3..8 {
                q[g.cell(i, j, 0)] = 1.0;
            }
        }
        q[g.cell(12, 4, 0)] = 1.0;
        let mut cur = q;
        for _ in 0..20 {
            cur = advect_maccormack(&g, &u, &cur, 1.0);
            for &v in &cur {
                assert!(
                    (-1e-12..=1.0 + 1e-12).contains(&v),
                    "MacCormack created out-of-range extreme {v}"
                );
            }
        }
    }

    /// On a smooth sine wave transported by a uniform flow, MacCormack
    /// preserves substantially more amplitude than first-order semi-Lagrangian
    /// advection because the backward trace cancels the leading interpolation error.
    #[test]
    fn maccormack_preserves_smooth_wave_better_than_semi_lagrangian() {
        let g = wrapped(32, 4);
        let u = uniform(&g, 0.5);
        let q0: Vec<f64> = (0..g.cell_count())
            .map(|c| {
                let x = g.cell_centre(g.cell_ijk(c))[0];
                (2.0 * PI * x / 32.0).sin()
            })
            .collect();
        let mut sl = q0.clone();
        let mut mc = q0.clone();
        for _ in 0..40 {
            sl = crate::advect::advect(&g, &u, &sl, 1.0);
            mc = advect_maccormack(&g, &u, &mc, 1.0);
        }
        let energy = |f: &[f64]| f.iter().map(|v| v * v).sum::<f64>();
        assert!(
            energy(&mc) > energy(&sl),
            "expected MacCormack energy {} > semi-Lagrangian {}",
            energy(&mc),
            energy(&sl)
        );
    }

    /// Solid cells remain untouched during MacCormack scalar advection.
    #[test]
    fn maccormack_keeps_solid_cells_unchanged() {
        let mut g = wrapped(6, 6);
        g.set_solid([2, 2, 0], true).expect("in range");
        let u = uniform(&g, 0.5);
        let mut q = vec![0.0; g.cell_count()];
        q[g.cell(2, 2, 0)] = 7.25;
        let moved = advect_maccormack(&g, &u, &q, 0.5);
        assert_eq!(moved[g.cell(2, 2, 0)], 7.25);
    }

    /// Face-velocity MacCormack advection preserves a uniform wind identically,
    /// matches `advect_faces_maccormack_into`, and never creates new extrema
    /// on a sharp shear profile.
    #[test]
    fn maccormack_faces_preserve_uniform_wind_and_stay_bounded() {
        let g = wrapped(12, 12);
        let u = uniform(&g, 0.8);
        let moved = advect_faces_maccormack(&g, &u, 0, 0.5);
        assert!(moved.iter().all(|&v| (v - 0.8).abs() < 1e-12));

        // Sharp shear profile carried sideways: no new extreme may appear.
        let mut shear = uniform(&g, 0.0);
        let d0 = g.face_dims(0);
        for j in 0..d0[1] {
            for i in 0..d0[0] {
                shear[0][g.face(0, i, j, 0)] = if (3..7).contains(&j) { 1.0 } else { 0.0 };
            }
        }
        shear[1].fill(0.45);
        let count = d0[0] * d0[1] * d0[2];
        let mut fwd = vec![0.0; count];
        let mut bwd = vec![0.0; count];
        let mut out = vec![0.0; count];
        advect_faces_maccormack_into(&g, &shear, 0, 1.0, &mut fwd, &mut bwd, &mut out);
        assert_eq!(out, advect_faces_maccormack(&g, &shear, 0, 1.0));
        for &v in &out {
            assert!(
                (-1e-12..=1.0 + 1e-12).contains(&v),
                "face MacCormack created out-of-range extreme {v}"
            );
        }
    }

    /// On a non-periodic box, faces whose forward or backward trace exits the
    /// interior face range revert to the semi-Lagrangian sample `fwd` (Selle et
    /// al. 2008 boundary fallback) so clamped traces cannot inject spurious
    /// MacCormack corrections near walls.
    #[test]
    fn maccormack_faces_reverts_to_semi_lagrangian_when_trace_clamps_at_wall() {
        let g = Grid::new(6, 6, 1, 1.0, Boundaries::closed()).expect("closed 6x6 grid");
        let mut u = uniform(&g, 0.0);
        let d0 = g.face_dims(0);
        for j in 0..d0[1] {
            for i in 1..d0[0] - 1 {
                // Non-linear shear in y so MacCormack differs from semi-Lagrangian.
                u[0][g.face(0, i, j, 0)] = ((j as f64) * 0.25).powi(2);
            }
        }
        // Upward flow pushes the backward (-dt) trace of top-row faces past y = ny - 0.5h.
        let d1 = g.face_dims(1);
        for j in 1..d1[1] - 1 {
            for i in 0..d1[0] {
                u[1][g.face(1, i, j, 0)] = 0.6;
            }
        }
        let sl = crate::advect::advect_faces(&g, &u, 0, 1.0);
        let mc = advect_faces_maccormack(&g, &u, 0, 1.0);
        let top_face = g.face(0, 3, 5, 0);
        assert_eq!(mc[top_face].to_bits(), sl[top_face].to_bits());
    }
}
