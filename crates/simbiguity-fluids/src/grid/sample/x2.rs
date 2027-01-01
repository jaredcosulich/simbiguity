//! Two-lane SIMD (`F64x2`) trilinear interpolation on [`Grid`] cell and face
//! fields, bit-identical to scalar [`Grid::sample`].

use alloc::vec::Vec;
use simbiguity_math::F64x2;

use crate::grid::Grid;

/// Precomputed two-lane 1D interpolation indices and fractional weight.
#[derive(Clone, Copy)]
struct AxisBoundsX2 {
    a0: usize,
    a1: usize,
    b0: usize,
    b1: usize,
    t: F64x2,
}

impl Grid {
    /// Two-lane SIMD [`Self::sample_face_with_bounds`] for 2D grids (`nz == 1`).
    #[cfg(not(target_arch = "wasm32"))]
    #[inline]
    pub(crate) fn sample_face_with_bounds_2d_x2(
        &self,
        a: usize,
        field: &[f64],
        p: [F64x2; 2],
    ) -> (F64x2, F64x2, F64x2) {
        let hv = F64x2::splat(self.h);
        let ox = if a == 0 { 0.0 } else { 0.5 };
        let oy = if a == 1 { 0.0 } else { 0.5 };
        let d = self.face_dims(a);
        let bx = self.axis_bounds_from_g_x2(0, d[0], p[0] / hv - F64x2::splat(ox));
        let by = self.axis_bounds_from_g_x2(1, d[1], p[1] / hv - F64x2::splat(oy));
        Self::bilerp_with_bounds_2d_x2(field, d[0], bx, by)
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

    /// Two-lane SIMD sampling of two cell-centred fields at the same positions
    /// `p`, computing the interpolation bounds once.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    #[cfg_attr(not(target_arch = "wasm32"), inline)]
    pub fn sample_cell_pair_x2(&self, q0: &[f64], q1: &[f64], p: [F64x2; 3]) -> [F64x2; 2] {
        let hv = F64x2::splat(self.h);
        let half = F64x2::splat(0.5);
        let bx = self.axis_bounds_from_g_x2(0, self.n[0], p[0] / hv - half);
        let by = self.axis_bounds_from_g_x2(1, self.n[1], p[1] / hv - half);
        if self.n[2] > 1 {
            let bz = self.axis_bounds_from_g_x2(2, self.n[2], p[2] / hv - half);
            [
                Self::trilerp_3d_x2(q0, self.n[0], self.n[1], bx, by, bz),
                Self::trilerp_3d_x2(q1, self.n[0], self.n[1], bx, by, bz),
            ]
        } else {
            [
                Self::bilerp_2d_x2(q0, self.n[0], bx, by),
                Self::bilerp_2d_x2(q1, self.n[0], bx, by),
            ]
        }
    }

    /// Two-lane SIMD 2D velocity interpolation (`u[0]` and `u[1]` only) for
    /// `nz == 1` advection backtraces where `u[2]` has no effect.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn velocity_xy_x2(&self, u: &[Vec<f64>; 3], p: [F64x2; 2]) -> [F64x2; 2] {
        let hv = F64x2::splat(self.h);
        let half = F64x2::splat(0.5);
        let [nx, ny, _] = self.n;
        let gx = p[0] / hv;
        let gy = p[1] / hv;
        let bx_f = self.axis_bounds_from_g_x2(0, nx + 1, gx);
        let bx_c = self.axis_bounds_from_g_x2(0, nx, gx - half);
        let by_f = self.axis_bounds_from_g_x2(1, ny + 1, gy);
        let by_c = self.axis_bounds_from_g_x2(1, ny, gy - half);
        [
            Self::bilerp_2d_x2(&u[0], nx + 1, bx_f, by_c),
            Self::bilerp_2d_x2(&u[1], nx, bx_c, by_f),
        ]
    }

    /// Two-lane SIMD [`Self::velocity_at`], bit-identical to calling
    /// [`Self::velocity_at`] on each lane independently. Computes `p / h` and
    /// shared staggered-grid axis bounds once across all three components.
    #[inline(never)]
    pub fn velocity_at_x2(&self, u: &[Vec<f64>; 3], p: [F64x2; 3]) -> [F64x2; 3] {
        let [nx, ny, nz] = self.n;
        if nz > 1 {
            let hv = F64x2::splat(self.h);
            let half = F64x2::splat(0.5);
            let gx = p[0] / hv;
            let gy = p[1] / hv;
            let gz = p[2] / hv;
            let bx_f = self.axis_bounds_from_g_x2(0, nx + 1, gx);
            let bx_c = self.axis_bounds_from_g_x2(0, nx, gx - half);
            let by_f = self.axis_bounds_from_g_x2(1, ny + 1, gy);
            let by_c = self.axis_bounds_from_g_x2(1, ny, gy - half);
            let bz_f = self.axis_bounds_from_g_x2(2, nz + 1, gz);
            let bz_c = self.axis_bounds_from_g_x2(2, nz, gz - half);
            [
                Self::trilerp_3d_x2(&u[0], nx + 1, ny, bx_f, by_c, bz_c),
                Self::trilerp_3d_x2(&u[1], nx, ny + 1, bx_c, by_f, bz_c),
                Self::trilerp_3d_x2(&u[2], nx, ny, bx_c, by_c, bz_f),
            ]
        } else {
            let [vx, vy] = self.velocity_xy_x2(u, [p[0], p[1]]);
            [vx, vy, self.sample_cell_x2(&u[2], p)]
        }
    }

    /// Computes two-lane lower/upper grid indices and fractional weight along
    /// active axis `a` from pre-shifted grid coordinate `g = p_a / h - offset_a`.
    #[inline(always)]
    fn axis_bounds_from_g_x2(&self, a: usize, len_a: usize, g: F64x2) -> AxisBoundsX2 {
        if self.periodic(a) {
            let na = self.n[a];
            let n = F64x2::splat(na as f64);
            let w = g - n * (g / n).floor();
            let [w0, w1] = w.to_array();
            let a0 = (w0 as usize).min(na - 1);
            let b0 = (w1 as usize).min(na - 1);
            AxisBoundsX2 {
                a0,
                a1: (a0 + 1) % na,
                b0,
                b1: (b0 + 1) % na,
                t: w - F64x2::new(a0 as f64, b0 as f64),
            }
        } else {
            let last = len_a - 1;
            let gc = g.clamp(F64x2::splat(0.0), F64x2::splat(last as f64));
            let [g0, g1] = gc.to_array();
            let cap = last.saturating_sub(1);
            let a0 = (g0 as usize).min(cap);
            let b0 = (g1 as usize).min(cap);
            AxisBoundsX2 {
                a0,
                a1: (a0 + 1).min(last),
                b0,
                b1: (b0 + 1).min(last),
                t: gc - F64x2::new(a0 as f64, b0 as f64),
            }
        }
    }

    /// Branchless 2D bilinear interpolation matching [`Self::sample`] bit for
    /// bit on all finite fields.
    #[inline]
    fn bilerp_2d_x2(field: &[f64], l0: usize, bx: AxisBoundsX2, by: AxisBoundsX2) -> F64x2 {
        let one = F64x2::splat(1.0);
        let w0x = one - bx.t;
        let w1x = bx.t;
        let w0y = one - by.t;
        let w1y = by.t;
        let ay0 = by.a0 * l0;
        let ay1 = by.a1 * l0;
        let by0 = by.b0 * l0;
        let by1 = by.b1 * l0;
        let mut total = F64x2::splat(0.0);
        total += (w0x * w0y) * F64x2::new(field[bx.a0 + ay0], field[bx.b0 + by0]);
        total += (w1x * w0y) * F64x2::new(field[bx.a1 + ay0], field[bx.b1 + by0]);
        total += (w0x * w1y) * F64x2::new(field[bx.a0 + ay1], field[bx.b0 + by1]);
        total += (w1x * w1y) * F64x2::new(field[bx.a1 + ay1], field[bx.b1 + by1]);
        total
    }

    /// Branchless 2D bilinear interpolation returning `(value, min, max)` of
    /// the four stencil corners for both SIMD lanes simultaneously.
    #[cfg(not(target_arch = "wasm32"))]
    #[inline]
    fn bilerp_with_bounds_2d_x2(
        field: &[f64],
        l0: usize,
        bx: AxisBoundsX2,
        by: AxisBoundsX2,
    ) -> (F64x2, F64x2, F64x2) {
        let one = F64x2::splat(1.0);
        let w0x = one - bx.t;
        let w1x = bx.t;
        let w0y = one - by.t;
        let w1y = by.t;
        let ay0 = by.a0 * l0;
        let ay1 = by.a1 * l0;
        let by0 = by.b0 * l0;
        let by1 = by.b1 * l0;
        let v00 = F64x2::new(field[bx.a0 + ay0], field[bx.b0 + by0]);
        let v10 = F64x2::new(field[bx.a1 + ay0], field[bx.b1 + by0]);
        let v01 = F64x2::new(field[bx.a0 + ay1], field[bx.b0 + by1]);
        let v11 = F64x2::new(field[bx.a1 + ay1], field[bx.b1 + by1]);
        let mut total = F64x2::splat(0.0);
        total += (w0x * w0y) * v00;
        total += (w1x * w0y) * v10;
        total += (w0x * w1y) * v01;
        total += (w1x * w1y) * v11;
        let lo = v00.min(v10).min(v01.min(v11));
        let hi = v00.max(v10).max(v01.max(v11));
        (total, lo, hi)
    }

    /// Branchless 3D trilinear interpolation matching [`Self::sample`] bit for
    /// bit on all finite fields.
    #[inline(never)]
    fn trilerp_3d_x2(
        field: &[f64],
        l0: usize,
        l1: usize,
        bx: AxisBoundsX2,
        by: AxisBoundsX2,
        bz: AxisBoundsX2,
    ) -> F64x2 {
        let one = F64x2::splat(1.0);
        let w0x = one - bx.t;
        let w1x = bx.t;
        let w0y = one - by.t;
        let w1y = by.t;
        let w0z = one - bz.t;
        let w1z = bz.t;
        let l01 = l0 * l1;
        let a_y0 = by.a0 * l0;
        let a_y1 = by.a1 * l0;
        let b_y0 = by.b0 * l0;
        let b_y1 = by.b1 * l0;
        let a_z0 = bz.a0 * l01;
        let a_z1 = bz.a1 * l01;
        let b_z0 = bz.b0 * l01;
        let b_z1 = bz.b1 * l01;

        let a00 = a_y0 + a_z0;
        let a10 = a_y1 + a_z0;
        let a01 = a_y0 + a_z1;
        let a11 = a_y1 + a_z1;
        let b00 = b_y0 + b_z0;
        let b10 = b_y1 + b_z0;
        let b01 = b_y0 + b_z1;
        let b11 = b_y1 + b_z1;

        let w00 = w0x * w0y;
        let w10 = w1x * w0y;
        let w01 = w0x * w1y;
        let w11 = w1x * w1y;

        let mut total = F64x2::splat(0.0);
        total += (w00 * w0z) * F64x2::new(field[bx.a0 + a00], field[bx.b0 + b00]);
        total += (w10 * w0z) * F64x2::new(field[bx.a1 + a00], field[bx.b1 + b00]);
        total += (w01 * w0z) * F64x2::new(field[bx.a0 + a10], field[bx.b0 + b10]);
        total += (w11 * w0z) * F64x2::new(field[bx.a1 + a10], field[bx.b1 + b10]);
        total += (w00 * w1z) * F64x2::new(field[bx.a0 + a01], field[bx.b0 + b01]);
        total += (w10 * w1z) * F64x2::new(field[bx.a1 + a01], field[bx.b1 + b01]);
        total += (w01 * w1z) * F64x2::new(field[bx.a0 + a11], field[bx.b0 + b11]);
        total += (w11 * w1z) * F64x2::new(field[bx.a1 + a11], field[bx.b1 + b11]);
        total
    }

    /// Two-lane SIMD trilinear interpolation matching [`Self::sample`] bit for bit.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    #[cfg_attr(not(target_arch = "wasm32"), inline)]
    fn sample_x2(&self, field: &[f64], len: [usize; 3], offset: [f64; 3], p: [F64x2; 3]) -> F64x2 {
        let hv = F64x2::splat(self.h);
        let bx = self.axis_bounds_from_g_x2(0, len[0], p[0] / hv - F64x2::splat(offset[0]));
        let by = self.axis_bounds_from_g_x2(1, len[1], p[1] / hv - F64x2::splat(offset[1]));
        if self.n[2] > 1 {
            let bz = self.axis_bounds_from_g_x2(2, len[2], p[2] / hv - F64x2::splat(offset[2]));
            Self::trilerp_3d_x2(field, len[0], len[1], bx, by, bz)
        } else {
            Self::bilerp_2d_x2(field, len[0], bx, by)
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;
    use simbiguity_math::F64x2;

    use crate::grid::{Boundaries, Grid};

    /// Verifies `Grid::sample_cell_pair_x2` matches scalar `Grid::sample_cell`
    /// bit-for-bit across both lanes on 2D and 3D grids.
    #[test]
    fn sample_cell_pair_x2_matches_scalar_sample_cell() {
        for (nx, ny, nz) in [(6, 5, 1), (5, 4, 4)] {
            let g = Grid::new(nx, ny, nz, 0.1, Boundaries::closed()).expect("valid grid");
            let count = g.cell_count();
            let q0: Vec<f64> = (0..count).map(|i| (i as f64 * 0.37).sin()).collect();
            let q1: Vec<f64> = (0..count).map(|i| (i as f64 * 0.53).cos() + 1.5).collect();
            let p0 = [0.17, 0.23, 0.12];
            let p1 = [0.34, 0.11, 0.27];
            let [r0, r1] = g.sample_cell_pair_x2(
                &q0,
                &q1,
                [
                    F64x2::new(p0[0], p1[0]),
                    F64x2::new(p0[1], p1[1]),
                    F64x2::new(p0[2], p1[2]),
                ],
            );
            let mut out0 = [0.0; 2];
            let mut out1 = [0.0; 2];
            r0.store(&mut out0);
            r1.store(&mut out1);
            assert_eq!(out0[0].to_bits(), g.sample_cell(&q0, p0).to_bits());
            assert_eq!(out0[1].to_bits(), g.sample_cell(&q0, p1).to_bits());
            assert_eq!(out1[0].to_bits(), g.sample_cell(&q1, p0).to_bits());
            assert_eq!(out1[1].to_bits(), g.sample_cell(&q1, p1).to_bits());
        }
    }
}
