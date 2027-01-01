//! Scalar and two-lane SIMD matrix-vector product (`A·x`) kernels for
//! [`super::PressureSystem`].

use core::ops::Range;

use simbiguity_core::parallel::{parallel_for_chunks_mut, Chunks, Executor};
use simbiguity_math::F64x2;

use super::{PressureSystem, NONE};

/// Read-only `Sync` view of [`PressureSystem`] stencil slices used by parallel
/// `apply_on` z-slabs without borrowing the system's `RefCell` scratch fields.
struct ApplyView<'a> {
    dims: [usize; 3],
    diag: &'a [f64],
    plus: [&'a [f64]; 3],
    row_uniform: &'a [bool],
}

impl ApplyView<'_> {
    #[inline(never)]
    fn apply_cell_non_periodic(
        &self,
        x: &[f64],
        c: usize,
        s1: usize,
        s2: usize,
        has_z: bool,
    ) -> f64 {
        let cells = self.diag.len();
        let p0 = self.plus[0];
        let p1 = self.plus[1];
        let p2 = self.plus[2];
        let mut acc = self.diag[c] * x[c];
        if c >= 1 {
            let coeff = p0[c - 1];
            if coeff != 0.0 {
                acc += coeff * x[c - 1];
            }
        }
        if c + 1 < cells {
            let coeff = p0[c];
            if coeff != 0.0 {
                acc += coeff * x[c + 1];
            }
        }
        if c >= s1 {
            let coeff = p1[c - s1];
            if coeff != 0.0 {
                acc += coeff * x[c - s1];
            }
        }
        if c + s1 < cells {
            let coeff = p1[c];
            if coeff != 0.0 {
                acc += coeff * x[c + s1];
            }
        }
        if has_z {
            if c >= s2 {
                let coeff = p2[c - s2];
                if coeff != 0.0 {
                    acc += coeff * x[c - s2];
                }
            }
            if c + s2 < cells {
                let coeff = p2[c];
                if coeff != 0.0 {
                    acc += coeff * x[c + s2];
                }
            }
        }
        acc
    }

    fn apply_row_uniform_3d_range(&self, x: &[f64], out_slab: &mut [f64], k_range: Range<usize>) {
        let [nx, ny, _nz] = self.dims;
        let s1 = nx;
        let s2 = nx * ny;
        let base_cell = k_range.start * s2;
        let six = F64x2::splat(6.0);
        for k in k_range {
            for j in 0..ny {
                let row = nx * (j + ny * k);
                let local_row = row - base_cell;
                if self.row_uniform[j + ny * k] {
                    out_slab[local_row] = self.apply_cell_non_periodic(x, row, s1, s2, true);
                    let x_cur = &x[row..row + nx];
                    let x_lo_y = &x[row - s1..row - s1 + nx];
                    let x_hi_y = &x[row + s1..row + s1 + nx];
                    let x_lo_z = &x[row - s2..row - s2 + nx];
                    let x_hi_z = &x[row + s2..row + s2 + nx];
                    let out_row = &mut out_slab[local_row..local_row + nx];
                    let mut i = 1;
                    while i + 2 < nx {
                        let mut acc = six * F64x2::from_array([x_cur[i], x_cur[i + 1]]);
                        acc -= F64x2::from_array([x_cur[i - 1], x_cur[i]]);
                        acc -= F64x2::from_array([x_cur[i + 1], x_cur[i + 2]]);
                        acc -= F64x2::from_array([x_lo_y[i], x_lo_y[i + 1]]);
                        acc -= F64x2::from_array([x_hi_y[i], x_hi_y[i + 1]]);
                        acc -= F64x2::from_array([x_lo_z[i], x_lo_z[i + 1]]);
                        acc -= F64x2::from_array([x_hi_z[i], x_hi_z[i + 1]]);
                        let [o0, o1] = acc.to_array();
                        out_row[i] = o0;
                        out_row[i + 1] = o1;
                        i += 2;
                    }
                    while i < nx {
                        out_slab[local_row + i] =
                            self.apply_cell_non_periodic(x, row + i, s1, s2, true);
                        i += 1;
                    }
                } else {
                    for i in 0..nx {
                        out_slab[local_row + i] =
                            self.apply_cell_non_periodic(x, row + i, s1, s2, true);
                    }
                }
            }
        }
    }
}

impl PressureSystem {
    fn apply_view(&self) -> ApplyView<'_> {
        ApplyView {
            dims: self.dims,
            diag: &self.diag,
            plus: [&self.plus[0], &self.plus[1], &self.plus[2]],
            row_uniform: &self.row_uniform,
        }
    }

    /// Executor-driven twin of [`Self::apply`], splitting 3D non-periodic grids
    /// into disjoint z-slabs that match [`Self::apply`] bit for bit.
    pub fn apply_on(&self, exec: &dyn Executor, x: &[f64], out: &mut [f64]) {
        let [nx, ny, nz] = self.dims;
        let non_periodic = !self.periodic[0] && !self.periodic[1] && !self.periodic[2];
        if exec.threads() <= 1 || !non_periodic || nz <= 1 {
            self.apply(x, out);
            return;
        }
        let s2 = nx * ny;
        let chunks = Chunks::for_len(nz, 4);
        let view = self.apply_view();
        if nx >= 4 && ny >= 3 && nz >= 3 && view.row_uniform.len() == ny * nz {
            parallel_for_chunks_mut(exec, out, &chunks, s2, view.diag.len(), |_, kr, dst| {
                view.apply_row_uniform_3d_range(x, dst, kr);
            });
            return;
        }
        parallel_for_chunks_mut(exec, out, &chunks, s2, view.diag.len(), |_, kr, dst| {
            let base = kr.start * s2;
            let end = kr.end * s2;
            for c in base..end {
                dst[c - base] = view.apply_cell_non_periodic(x, c, nx, s2, true);
            }
        });
    }
    /// `out = A·x`, vectorised with [`F64x2`] in a single contiguous pass over
    /// non-periodic grids and 2D y-periodic channels, bit-identical to
    /// [`Self::apply_scalar`].
    pub fn apply(&self, x: &[f64], out: &mut [f64]) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.dims[2] == 1 && !self.periodic[0] && self.periodic[1] && self.dims[1] >= 3 {
            let [nx, ny, _] = self.dims;
            let cells = nx * ny;
            self.apply_periodic_y_row(x, out, 0);
            let mut c = self.apply_general_interior(x, out, nx, cells - nx, nx, cells, false);
            while c < cells - nx {
                out[c] = self.apply_cell_non_periodic(x, c, nx, cells, false);
                c += 1;
            }
            self.apply_periodic_y_row(x, out, ny - 1);
            return;
        }
        if self.periodic[0] || self.periodic[1] || self.periodic[2] {
            self.apply_scalar(x, out);
            return;
        }
        let cells = self.diag.len();
        let s1 = self.dims[0];
        let s2 = self.dims[0] * self.dims[1];
        let has_z = self.dims[2] > 1;
        if has_z
            && self.dims[0] >= 4
            && self.dims[1] >= 3
            && self.dims[2] >= 3
            && self.row_uniform.len() == self.dims[1] * self.dims[2]
        {
            self.apply_row_uniform_3d(x, out);
            return;
        }
        let inner_start = if has_z { s2 } else { s1 };
        let inner_end = cells.saturating_sub(inner_start);
        let lo_end = inner_start.min(cells);
        for (c, o) in out.iter_mut().enumerate().take(lo_end) {
            *o = self.apply_cell_non_periodic(x, c, s1, s2, has_z);
        }
        let mut c = self.apply_general_interior(x, out, lo_end, inner_end, s1, s2, has_z);
        while c < cells {
            out[c] = self.apply_cell_non_periodic(x, c, s1, s2, has_z);
            c += 1;
        }
    }

    /// Evaluates one row `j` of `A·x` on a 2D y-periodic grid in the exact
    /// accumulation order of [`Self::apply_scalar`].
    #[cfg(not(target_arch = "wasm32"))]
    fn apply_periodic_y_row(&self, x: &[f64], out: &mut [f64], j: usize) {
        let [nx, ny, _] = self.dims;
        let p0 = &self.plus[0];
        let p1 = &self.plus[1];
        let row = j * nx;
        let lo_row = if j == 0 { (ny - 1) * nx } else { (j - 1) * nx };
        let hi_row = if j + 1 == ny { 0 } else { (j + 1) * nx };
        for i in 0..nx {
            let c = row + i;
            let mut acc = self.diag[c] * x[c];
            if i > 0 {
                let coeff = p0[c - 1];
                if coeff != 0.0 {
                    acc += coeff * x[c - 1];
                }
            }
            if i + 1 < nx {
                let coeff = p0[c];
                if coeff != 0.0 {
                    acc += coeff * x[c + 1];
                }
            }
            let lo_c = lo_row + i;
            let coeff_lo = p1[lo_c];
            let coeff_hi = p1[c];
            // Match `apply_scalar`'s visitation order on row 0, where the
            // upward edge `(0 -> 1)` is accumulated before the wrapped edge
            // `(ny - 1 -> 0)`.
            if j == 0 {
                if coeff_hi != 0.0 {
                    acc += coeff_hi * x[hi_row + i];
                }
                if coeff_lo != 0.0 {
                    acc += coeff_lo * x[lo_c];
                }
            } else {
                if coeff_lo != 0.0 {
                    acc += coeff_lo * x[lo_c];
                }
                if coeff_hi != 0.0 {
                    acc += coeff_hi * x[hi_row + i];
                }
            }
            out[c] = acc;
        }
    }

    /// Evaluates one cell of `A·x` on a non-periodic grid in the exact
    /// accumulation order of [`Self::apply_scalar`].
    #[inline]
    fn apply_cell_non_periodic(
        &self,
        x: &[f64],
        c: usize,
        s1: usize,
        s2: usize,
        has_z: bool,
    ) -> f64 {
        self.apply_view()
            .apply_cell_non_periodic(x, c, s1, s2, has_z)
    }

    /// Compact 7-point [`F64x2`] Laplacian pass using `row_uniform` so
    /// both all-fluid 3D grids and 3D grids with localized solid obstacles
    /// avoid loading stencil arrays on obstacle-free interior rows.
    #[inline(never)]
    fn apply_row_uniform_3d(&self, x: &[f64], out: &mut [f64]) {
        self.apply_view()
            .apply_row_uniform_3d_range(x, out, 0..self.dims[2]);
    }

    /// Vectorised interior Laplacian pass for general non-periodic grids (with
    /// solids, free surfaces, or 2D layouts). Returns the first unvisited cell.
    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn apply_general_interior(
        &self,
        x: &[f64],
        out: &mut [f64],
        start: usize,
        end: usize,
        s1: usize,
        s2: usize,
        has_z: bool,
    ) -> usize {
        let p0 = &self.plus[0];
        let p1 = &self.plus[1];
        let p2 = &self.plus[2];
        let zero = F64x2::splat(0.0);
        let neg_zero = F64x2::splat(-0.0);
        let mut c = start;
        if has_z {
            while c + 2 <= end {
                let mut acc = F64x2::load(&self.diag[c..]) * F64x2::load(&x[c..]);
                acc = add_if_nonzero(
                    acc,
                    F64x2::load(&p0[c - 1..]),
                    F64x2::load(&x[c - 1..]),
                    zero,
                    neg_zero,
                );
                acc = add_if_nonzero(
                    acc,
                    F64x2::load(&p0[c..]),
                    F64x2::load(&x[c + 1..]),
                    zero,
                    neg_zero,
                );
                acc = add_if_nonzero(
                    acc,
                    F64x2::load(&p1[c - s1..]),
                    F64x2::load(&x[c - s1..]),
                    zero,
                    neg_zero,
                );
                acc = add_if_nonzero(
                    acc,
                    F64x2::load(&p1[c..]),
                    F64x2::load(&x[c + s1..]),
                    zero,
                    neg_zero,
                );
                acc = add_if_nonzero(
                    acc,
                    F64x2::load(&p2[c - s2..]),
                    F64x2::load(&x[c - s2..]),
                    zero,
                    neg_zero,
                );
                acc = add_if_nonzero(
                    acc,
                    F64x2::load(&p2[c..]),
                    F64x2::load(&x[c + s2..]),
                    zero,
                    neg_zero,
                );
                acc.store(&mut out[c..c + 2]);
                c += 2;
            }
        } else {
            while c + 2 <= end {
                let mut acc = F64x2::load(&self.diag[c..]) * F64x2::load(&x[c..]);
                acc = add_if_nonzero(
                    acc,
                    F64x2::load(&p0[c - 1..]),
                    F64x2::load(&x[c - 1..]),
                    zero,
                    neg_zero,
                );
                acc = add_if_nonzero(
                    acc,
                    F64x2::load(&p0[c..]),
                    F64x2::load(&x[c + 1..]),
                    zero,
                    neg_zero,
                );
                acc = add_if_nonzero(
                    acc,
                    F64x2::load(&p1[c - s1..]),
                    F64x2::load(&x[c - s1..]),
                    zero,
                    neg_zero,
                );
                acc = add_if_nonzero(
                    acc,
                    F64x2::load(&p1[c..]),
                    F64x2::load(&x[c + s1..]),
                    zero,
                    neg_zero,
                );
                acc.store(&mut out[c..c + 2]);
                c += 2;
            }
        }
        c
    }

    /// Scalar reference twin of [`Self::apply`], used by determinism tests and
    /// SIMD-vs-scalar benchmarks.
    pub fn apply_scalar(&self, x: &[f64], out: &mut [f64]) {
        for ((o, d), xv) in out.iter_mut().zip(&self.diag).zip(x) {
            *o = d * xv;
        }
        for a in 0..3 {
            for (c, &nb) in self.up[a].iter().enumerate() {
                if nb != NONE {
                    let nb = nb as usize;
                    let coeff = self.plus[a][c];
                    out[c] += coeff * x[nb];
                    out[nb] += coeff * x[c];
                }
            }
        }
    }
}

/// Adds `coeff * nb` to `acc` only on lanes where `coeff != 0.0`, preserving
/// IEEE-754 signed-zero bits by adding `-0.0` on skipped lanes.
#[inline(always)]
fn add_if_nonzero(acc: F64x2, coeff: F64x2, nb: F64x2, zero: F64x2, neg_zero: F64x2) -> F64x2 {
    acc + F64x2::select(coeff.ne(zero), coeff * nb, neg_zero)
}
