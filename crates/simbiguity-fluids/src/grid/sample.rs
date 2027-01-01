//! Scalar trilinear interpolation and stencil-bounds lookup on [`Grid`] cell
//! and face fields. Two-lane SIMD twins live in [`x2`].

use alloc::vec::Vec;
use simbiguity_math::float;

use super::Grid;

mod x2;

/// Precomputed per-axis lower/upper stencil indices, fractional weights, and
/// active flags for scalar interpolation on [`Grid`].
#[derive(Clone, Copy)]
struct ScalarStencil {
    idx: [[usize; 2]; 3],
    t: [f64; 3],
    active: [bool; 3],
}

impl Grid {
    /// Interpolates a velocity component at position `p` (metres).
    pub fn sample_face(&self, a: usize, field: &[f64], p: [f64; 3]) -> f64 {
        let mut offset = [0.5; 3];
        offset[a] = 0.0;
        self.sample(field, self.face_dims(a), offset, p)
    }

    /// Interpolates a cell-centred field at position `p` (metres).
    pub fn sample_cell(&self, field: &[f64], p: [f64; 3]) -> f64 {
        self.sample(field, self.n, [0.5; 3], p)
    }

    /// Minimum and maximum values across the interpolation stencil used by
    /// [`Self::sample_cell`] at position `p` (metres).
    #[cfg(test)]
    pub(crate) fn sample_cell_bounds(&self, field: &[f64], p: [f64; 3]) -> (f64, f64) {
        let (_, lo, hi) = self.sample_cell_with_bounds(field, p);
        (lo, hi)
    }

    /// Minimum and maximum values across the interpolation stencil used by
    /// [`Self::sample_face`] for component `a` at position `p` (metres).
    #[cfg(test)]
    pub(crate) fn sample_face_bounds(&self, a: usize, field: &[f64], p: [f64; 3]) -> (f64, f64) {
        let (_, lo, hi) = self.sample_face_with_bounds(a, field, p);
        (lo, hi)
    }

    /// Interpolates a cell-centred field and returns `(value, stencil_min, stencil_max)`
    /// in a single stencil lookup.
    pub(crate) fn sample_cell_with_bounds(&self, field: &[f64], p: [f64; 3]) -> (f64, f64, f64) {
        self.sample_and_bounds(field, self.n, [0.5; 3], p)
    }

    /// Interpolates velocity component `a` and returns `(value, stencil_min, stencil_max)`
    /// in a single stencil lookup.
    pub(crate) fn sample_face_with_bounds(
        &self,
        a: usize,
        field: &[f64],
        p: [f64; 3],
    ) -> (f64, f64, f64) {
        let mut offset = [0.5; 3];
        offset[a] = 0.0;
        self.sample_and_bounds(field, self.face_dims(a), offset, p)
    }

    /// The velocity at `p`: each component interpolated from its own faces.
    pub fn velocity_at(&self, u: &[Vec<f64>; 3], p: [f64; 3]) -> [f64; 3] {
        [
            self.sample_face(0, &u[0], p),
            self.sample_face(1, &u[1], p),
            self.sample_face(2, &u[2], p),
        ]
    }

    /// Computes the 2^d interpolation stencil indices and weights at position
    /// `p` for a field of shape `len` with sample `idx` sitting at
    /// `(idx + offset)·h`.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn scalar_stencil(&self, len: [usize; 3], offset: [f64; 3], p: [f64; 3]) -> ScalarStencil {
        let mut idx = [[0usize; 2]; 3];
        let mut t = [0.0; 3];
        let mut active = [false; 3];
        for a in 0..3 {
            if !self.active(a) {
                continue;
            }
            active[a] = true;
            let g = p[a] / self.h - offset[a];
            // For a non-negative number, truncating to an integer *is*
            // rounding down, and it is exact, so these casts are cheap,
            // deterministic floors.
            if self.periodic(a) {
                // n distinct samples along a wrapping axis (the extra face
                // is a copy of the first).
                let n = self.n[a] as f64;
                let w = g - n * float::floor(g / n);
                let i0 = (w as usize).min(self.n[a] - 1);
                idx[a] = [i0, (i0 + 1) % self.n[a]];
                t[a] = w - i0 as f64;
            } else {
                let last = len[a] - 1;
                let g = simbiguity_math::clamp_f64(g, 0.0, last as f64);
                let i0 = (g as usize).min(last.saturating_sub(1));
                idx[a] = [i0, (i0 + 1).min(last)];
                t[a] = g - i0 as f64;
            }
        }
        ScalarStencil { idx, t, active }
    }

    /// Trilinear interpolation on a grid of `len` samples per axis, sample
    /// `idx` sitting at `(idx + offset)·h`. Outside the grid the nearest
    /// edge value is used (a periodic axis wraps around instead).
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn sample(&self, field: &[f64], len: [usize; 3], offset: [f64; 3], p: [f64; 3]) -> f64 {
        #[cfg(target_arch = "wasm32")]
        {
            self.sample_and_bounds(field, len, offset, p).0
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let s = self.scalar_stencil(len, offset, p);
            let at = |i: usize, j: usize, k: usize| field[i + len[0] * (j + len[1] * k)];
            let mut total = 0.0;
            for (dk, wk) in [(0, 1.0 - s.t[2]), (1, s.t[2])] {
                if wk == 0.0 {
                    continue;
                }
                for (dj, wj) in [(0, 1.0 - s.t[1]), (1, s.t[1])] {
                    if wj == 0.0 {
                        continue;
                    }
                    for (di, wi) in [(0, 1.0 - s.t[0]), (1, s.t[0])] {
                        if wi == 0.0 {
                            continue;
                        }
                        total += wi * wj * wk * at(s.idx[0][di], s.idx[1][dj], s.idx[2][dk]);
                    }
                }
            }
            total
        }
    }

    /// Trilinear interpolation and stencil `(min, max)` computed in a single
    /// pass over the 2^d stencil corners.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn sample_and_bounds(
        &self,
        field: &[f64],
        len: [usize; 3],
        offset: [f64; 3],
        p: [f64; 3],
    ) -> (f64, f64, f64) {
        let s = self.scalar_stencil(len, offset, p);
        let at = |i: usize, j: usize, k: usize| field[i + len[0] * (j + len[1] * k)];
        let mut total = 0.0;
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        let ks = if s.active[2] { 2 } else { 1 };
        let js = if s.active[1] { 2 } else { 1 };
        let is = if s.active[0] { 2 } else { 1 };
        let wk_arr = [1.0 - s.t[2], s.t[2]];
        let wj_arr = [1.0 - s.t[1], s.t[1]];
        let wi_arr = [1.0 - s.t[0], s.t[0]];
        for (dk, &wk) in wk_arr.iter().enumerate().take(ks) {
            for (dj, &wj) in wj_arr.iter().enumerate().take(js) {
                let wjk = wk * wj;
                for (di, &wi) in wi_arr.iter().enumerate().take(is) {
                    let v = at(s.idx[0][di], s.idx[1][dj], s.idx[2][dk]);
                    if v < lo {
                        lo = v;
                    }
                    if v > hi {
                        hi = v;
                    }
                    total += wi * wjk * v;
                }
            }
        }
        (total, lo, hi)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use crate::grid::{Boundaries, Boundary, Grid};

    /// `sample_cell_bounds` returns the exact min and max of the 4 (2D) or 8
    /// (3D) interpolation stencil corners, always bracketing `sample_cell`.
    #[test]
    fn sample_cell_bounds_brackets_interpolated_value_in_2d_and_3d() {
        for (nx, ny, nz) in [(5, 5, 1), (4, 4, 4)] {
            let g = Grid::new(nx, ny, nz, 0.2, Boundaries::closed()).expect("valid grid");
            let q: Vec<f64> = (0..g.cell_count())
                .map(|c| (c as f64 * 0.73).sin() * 3.0)
                .collect();
            for p in [[0.35, 0.45, 0.25], [0.01, 0.99, 0.79], [-0.5, 2.5, 0.1]] {
                let v = g.sample_cell(&q, p);
                let (lo, hi) = g.sample_cell_bounds(&q, p);
                assert!(lo <= hi, "lo={lo} > hi={hi}");
                assert!(
                    v >= lo - 1e-12 && v <= hi + 1e-12,
                    "v={v} not in [{lo}, {hi}]"
                );
            }
        }
    }

    /// On a periodic grid, `sample_face_bounds` wraps across the seam so a
    /// sample near `x = 0` or `x = L` brackets the exact wrapped faces.
    #[test]
    fn sample_face_bounds_wraps_across_periodic_seam() {
        let mut b = Boundaries::closed();
        b.x = [Boundary::Periodic; 2];
        b.y = [Boundary::Periodic; 2];
        let g = Grid::new(4, 4, 1, 1.0, b).expect("valid periodic grid");
        let u0: Vec<f64> = (0..g.face_dims(0).iter().product())
            .map(|f| (f as f64 * 1.1).cos())
            .collect();
        let p = [3.75, 0.25, 0.5];
        let v = g.sample_face(0, &u0, p);
        let (lo, hi) = g.sample_face_bounds(0, &u0, p);
        assert!(
            lo <= v + 1e-12 && v <= hi + 1e-12,
            "v={v} not in [{lo}, {hi}]"
        );
        // The 4 corners around x in [3, 0] (wrapping) and y cell centres 3 and 0:
        let corners = [
            u0[g.face(0, 3, 3, 0)],
            u0[g.face(0, 0, 3, 0)],
            u0[g.face(0, 3, 0, 0)],
            u0[g.face(0, 0, 0, 0)],
        ];
        let expected_lo = corners.iter().copied().fold(f64::INFINITY, f64::min);
        let expected_hi = corners.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        assert_eq!(lo, expected_lo);
        assert_eq!(hi, expected_hi);
    }
}
