//! Second-order MacCormack advection with the Selle et al. (2008) min/max
//! limiter for cell-centred fields and staggered MAC velocity faces.

use alloc::vec;
use alloc::vec::Vec;

use crate::grid::Grid;

use super::cells::advect_into;
use super::faces::advect_face_field_into;
use super::{backtrace, face_position};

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
    advect_into(grid, u, q, dt, fwd);
    advect_into(grid, u, fwd, -dt, bwd);
    let solids = grid.solids();
    for c in 0..cells {
        if solids[c] {
            out[c] = q[c];
            continue;
        }
        let from = backtrace(grid, u, grid.cell_centre(grid.cell_ijk(c)), dt);
        let (lo, hi) = grid.sample_cell_bounds(q, from);
        out[c] = limit_maccormack(q[c], fwd[c], bwd[c], lo, hi);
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
    advect_face_field_into(grid, u, a, &u[a], dt, fwd);
    grid.impose(a, fwd);
    advect_face_field_into(grid, u, a, fwd, -dt, bwd);
    let h = grid.spacing();
    let clamped = |p: [f64; 3]| -> bool {
        (0..3).any(|b| {
            if !grid.active(b) || grid.periodic(b) {
                return false;
            }
            let off = if b == a { 0.0 } else { 0.5 };
            let g = p[b] / h - off;
            g < 0.0 || g > (d[b] - 1) as f64
        })
    };
    for f in 0..count {
        let p = face_position(grid, a, grid.face_ijk(a, f));
        let from = backtrace(grid, u, p, dt);
        let bwd_from = backtrace(grid, u, p, -dt);
        if clamped(from) || clamped(bwd_from) {
            out[f] = fwd[f];
        } else {
            let (lo, hi) = grid.sample_face_bounds(a, &u[a], from);
            out[f] = limit_maccormack(u[a][f], fwd[f], bwd[f], lo, hi);
        }
    }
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
