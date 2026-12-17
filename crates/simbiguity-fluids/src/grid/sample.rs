//! Scalar and two-lane SIMD trilinear interpolation on [`Grid`] cell and face fields.

use alloc::vec::Vec;
use simbiguity_math::{float, F64x2};

use super::Grid;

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

    /// The velocity at `p`: each component interpolated from its own faces.
    pub fn velocity_at(&self, u: &[Vec<f64>; 3], p: [f64; 3]) -> [f64; 3] {
        [
            self.sample_face(0, &u[0], p),
            self.sample_face(1, &u[1], p),
            self.sample_face(2, &u[2], p),
        ]
    }

    /// Two-lane SIMD [`Self::sample_face`], bit-identical to calling
    /// [`Self::sample_face`] on each lane independently.
    #[inline]
    pub fn sample_face_x2(&self, a: usize, field: &[f64], p: [F64x2; 3]) -> F64x2 {
        let mut offset = [0.5; 3];
        offset[a] = 0.0;
        self.sample_x2(field, self.face_dims(a), offset, p)
    }

    /// Two-lane SIMD [`Self::sample_cell`], bit-identical to calling
    /// [`Self::sample_cell`] on each lane independently.
    #[inline]
    pub fn sample_cell_x2(&self, field: &[f64], p: [F64x2; 3]) -> F64x2 {
        self.sample_x2(field, self.n, [0.5; 3], p)
    }

    /// Two-lane SIMD [`Self::velocity_at`], bit-identical to calling
    /// [`Self::velocity_at`] on each lane independently.
    #[inline]
    pub fn velocity_at_x2(&self, u: &[Vec<f64>; 3], p: [F64x2; 3]) -> [F64x2; 3] {
        [
            self.sample_face_x2(0, &u[0], p),
            self.sample_face_x2(1, &u[1], p),
            self.sample_face_x2(2, &u[2], p),
        ]
    }

    /// Computes the two-lane lower/upper grid indices and fractional weight
    /// along active axis `a`, matching [`Self::sample`] bit for bit.
    #[inline(always)]
    fn axis_bounds_x2(
        &self,
        a: usize,
        len_a: usize,
        offset_a: f64,
        p_a: F64x2,
    ) -> ([usize; 2], [usize; 2], F64x2) {
        let g = p_a / F64x2::splat(self.h) - F64x2::splat(offset_a);
        if self.periodic(a) {
            let na = self.n[a];
            let n = F64x2::splat(na as f64);
            let w = g - n * (g / n).floor();
            let [w0, w1] = w.to_array();
            let i0_a = (w0 as usize).min(na - 1);
            let i0_b = (w1 as usize).min(na - 1);
            (
                [i0_a, (i0_a + 1) % na],
                [i0_b, (i0_b + 1) % na],
                w - F64x2::new(i0_a as f64, i0_b as f64),
            )
        } else {
            let last = len_a - 1;
            let gc = g.clamp(F64x2::splat(0.0), F64x2::splat(last as f64));
            let [g0, g1] = gc.to_array();
            let cap = last.saturating_sub(1);
            let i0_a = (g0 as usize).min(cap);
            let i0_b = (g1 as usize).min(cap);
            (
                [i0_a, (i0_a + 1).min(last)],
                [i0_b, (i0_b + 1).min(last)],
                gc - F64x2::new(i0_a as f64, i0_b as f64),
            )
        }
    }

    /// Two-lane SIMD trilinear interpolation matching [`Self::sample`] bit for bit.
    #[inline]
    fn sample_x2(&self, field: &[f64], len: [usize; 3], offset: [f64; 3], p: [F64x2; 3]) -> F64x2 {
        let zero = F64x2::splat(0.0);
        let one = F64x2::splat(1.0);
        let neg_zero = F64x2::splat(-0.0);
        let mut idx0 = [[0usize; 2]; 3];
        let mut idx1 = [[0usize; 2]; 3];
        let mut t = [zero; 3];
        for a in 0..3 {
            if self.active(a) {
                let (i0, i1, ta) = self.axis_bounds_x2(a, len[a], offset[a], p[a]);
                idx0[a] = i0;
                idx1[a] = i1;
                t[a] = ta;
            }
        }
        let l0 = len[0];
        let l1 = len[1];
        let at0 = |di: usize, dj: usize, dk: usize| {
            field[idx0[0][di] + l0 * (idx0[1][dj] + l1 * idx0[2][dk])]
        };
        let at1 = |di: usize, dj: usize, dk: usize| {
            field[idx1[0][di] + l0 * (idx1[1][dj] + l1 * idx1[2][dk])]
        };
        let wx = [one - t[0], t[0]];
        let wy = [one - t[1], t[1]];
        let wz = [one - t[2], t[2]];
        let mut total = zero;
        let k_count = if self.active(2) { 2 } else { 1 };
        for (dk, &wk) in wz.iter().enumerate().take(k_count) {
            let mk = wk.ne(zero);
            if !mk.any() {
                continue;
            }
            for (dj, &wj) in wy.iter().enumerate() {
                let mjk = mk & wj.ne(zero);
                if !mjk.any() {
                    continue;
                }
                for (di, &wi) in wx.iter().enumerate() {
                    let m = mjk & wi.ne(zero);
                    if !m.any() {
                        continue;
                    }
                    let val = F64x2::new(at0(di, dj, dk), at1(di, dj, dk));
                    let term = ((wi * wj) * wk) * val;
                    total += F64x2::select(m, term, neg_zero);
                }
            }
        }
        total
    }

    /// Trilinear interpolation on a grid of `len` samples per axis, sample
    /// `idx` sitting at `(idx + offset)·h`. Outside the grid the nearest
    /// edge value is used (a periodic axis wraps around instead).
    fn sample(&self, field: &[f64], len: [usize; 3], offset: [f64; 3], p: [f64; 3]) -> f64 {
        // Per axis: the two sample indices and the weight of the second.
        let mut idx = [[0usize; 2]; 3];
        let mut t = [0.0; 3];
        for a in 0..3 {
            if !self.active(a) {
                continue;
            }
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
        let at = |i: usize, j: usize, k: usize| field[i + len[0] * (j + len[1] * k)];
        let mut total = 0.0;
        for (dk, wk) in [(0, 1.0 - t[2]), (1, t[2])] {
            if wk == 0.0 {
                continue;
            }
            for (dj, wj) in [(0, 1.0 - t[1]), (1, t[1])] {
                if wj == 0.0 {
                    continue;
                }
                for (di, wi) in [(0, 1.0 - t[0]), (1, t[0])] {
                    if wi == 0.0 {
                        continue;
                    }
                    total += wi * wj * wk * at(idx[0][di], idx[1][dj], idx[2][dk]);
                }
            }
        }
        total
    }
}
