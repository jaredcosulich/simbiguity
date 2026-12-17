//! MIC(0) preconditioner factorisation, triangular sweeps, and fallback
//! preconditioner construction for [`super::PressureSystem`].

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::{float, F64x2};

use crate::grid::Grid;
use crate::multigrid::MultigridHierarchy;

use super::{PressureSystem, NONE};

impl PressureSystem {
    /// MIC(0): an incomplete Cholesky factor `L` with the same sparsity as
    /// `A`, "modified" so each row of `L·Lᵀ` sums like the row of `A` (which
    /// keeps the smooth, slowly converging error modes in check). Bridson's
    /// tuning: τ = 0.97, and a pivot that would fall below a quarter of the
    /// diagonal is replaced by the diagonal (safety for the singular case).
    pub(super) fn build_preconditioner(&mut self) {
        const TAU: f64 = 0.97;
        const SIGMA: f64 = 0.25;
        for c in 0..self.diag.len() {
            if self.diag[c] == 0.0 {
                continue;
            }
            let mut e = self.diag[c];
            for a in 0..3 {
                let m = self.below[a][c];
                if m == NONE {
                    continue;
                }
                let m = m as usize;
                let coupling = self.plus[a][m] * self.precon[m];
                e -= coupling * coupling;
                // The modification: the fill-in MIC drops, added back
                // to the diagonal.
                let mut others = 0.0;
                for b in 0..3 {
                    if b != a && self.above[b][m] != NONE {
                        others += self.plus[b][m];
                    }
                }
                e -= TAU * self.plus[a][m] * others * self.precon[m] * self.precon[m];
            }
            if e < SIGMA * self.diag[c] {
                e = self.diag[c];
            }
            self.precon[c] = 1.0 / float::sqrt(e);
        }
        for a in 0..3 {
            for c in 0..self.diag.len() {
                self.l_coeff[a][c] = self.plus[a][c] * self.precon[c];
            }
        }
    }

    /// `out ≈ A⁻¹·r` using the configured preconditioner (MIC(0) or a
    /// geometric multigrid V-cycle).
    pub fn precondition(&self, r: &[f64], out: &mut [f64]) {
        if let Some(mg) = &self.multigrid {
            mg.v_cycle(r, out, &mut mg.scratch.borrow_mut());
        } else {
            self.precondition_mic0(r, out);
        }
    }

    /// `out ≈ A⁻¹·r` using the MIC(0) factor: a forward sweep with `L`,
    /// then a backward sweep with `Lᵀ`.
    pub(super) fn precondition_mic0(&self, r: &[f64], out: &mut [f64]) {
        if self.periodic[0] || self.periodic[1] || self.periodic[2] {
            self.precondition_periodic(r, out);
        } else if self.uniform_interior && self.dims[2] > 1 {
            self.precondition_uniform_3d(r, out);
        } else {
            self.precondition_non_periodic(r, out);
        }
    }

    /// MIC(0) sweeps using explicit `below`/`above` tables for periodic grids.
    #[inline]
    fn precondition_periodic(&self, r: &[f64], out: &mut [f64]) {
        let cells = self.diag.len();
        for c in 0..cells {
            if self.diag[c] == 0.0 {
                out[c] = 0.0;
                continue;
            }
            let mut t = r[c];
            for a in 0..3 {
                let m = self.below[a][c];
                if m != NONE {
                    let m = m as usize;
                    t -= self.l_coeff[a][m] * out[m];
                }
            }
            out[c] = t * self.precon[c];
        }
        for c in (0..cells).rev() {
            if self.diag[c] == 0.0 {
                continue;
            }
            let mut t = out[c];
            for a in 0..3 {
                let m = self.above[a][c];
                if m != NONE {
                    t -= self.l_coeff[a][c] * out[m as usize];
                }
            }
            out[c] = t * self.precon[c];
        }
    }

    /// MIC(0) forward/backward sweeps for all-fluid non-periodic 3D grids,
    /// hoisting boundary checks out of the inner x loop and reusing
    /// `l_coeff[a][m] = -precon[m]` on interior faces to halve memory traffic.
    #[inline]
    fn precondition_uniform_3d(&self, r: &[f64], out: &mut [f64]) {
        let [nx, ny, nz] = self.dims;
        let s1 = nx;
        let s2 = nx * ny;
        let precon = &self.precon;
        // Forward sweep L q = r.
        for k in 0..nz {
            for j in 0..ny {
                let row = nx * (j + ny * k);
                let r_row = &r[row..row + nx];
                let p_row = &precon[row..row + nx];
                if j > 0 && k > 0 {
                    let p_lo_y = &precon[row - s1..row - s1 + nx];
                    let p_lo_z = &precon[row - s2..row - s2 + nx];
                    let (prev_out, cur_out) = out.split_at_mut(row);
                    let out_lo_y = &prev_out[row - s1..row - s1 + nx];
                    let out_lo_z = &prev_out[row - s2..row - s2 + nx];
                    let out_row = &mut cur_out[..nx];
                    let mut t = r_row[0] - (-p_lo_y[0]) * out_lo_y[0];
                    t -= (-p_lo_z[0]) * out_lo_z[0];
                    let mut prev = t * p_row[0];
                    out_row[0] = prev;
                    let mut i = 1;
                    while i + 1 < nx {
                        let ly = (-F64x2::from_array([p_lo_y[i], p_lo_y[i + 1]]))
                            * F64x2::from_array([out_lo_y[i], out_lo_y[i + 1]]);
                        let lz = (-F64x2::from_array([p_lo_z[i], p_lo_z[i + 1]]))
                            * F64x2::from_array([out_lo_z[i], out_lo_z[i + 1]]);
                        let [ly0, ly1] = ly.to_array();
                        let [lz0, lz1] = lz.to_array();
                        let t0 = ((r_row[i] - (-p_row[i - 1]) * prev) - ly0) - lz0;
                        let prev0 = t0 * p_row[i];
                        out_row[i] = prev0;
                        let t1 = ((r_row[i + 1] - (-p_row[i]) * prev0) - ly1) - lz1;
                        prev = t1 * p_row[i + 1];
                        out_row[i + 1] = prev;
                        i += 2;
                    }
                    if i < nx {
                        let t = ((r_row[i] - (-p_row[i - 1]) * prev) - (-p_lo_y[i]) * out_lo_y[i])
                            - (-p_lo_z[i]) * out_lo_z[i];
                        out_row[i] = t * p_row[i];
                    }
                } else {
                    let mut prev = 0.0;
                    for i in 0..nx {
                        let c = row + i;
                        let mut t = r_row[i];
                        if i > 0 {
                            t -= (-p_row[i - 1]) * prev;
                        }
                        if j > 0 {
                            t -= (-precon[c - s1]) * out[c - s1];
                        }
                        if k > 0 {
                            t -= (-precon[c - s2]) * out[c - s2];
                        }
                        prev = t * p_row[i];
                        out[c] = prev;
                    }
                }
            }
        }
        // Backward sweep Lᵀ z = q.
        for k in (0..nz).rev() {
            for j in (0..ny).rev() {
                let row = nx * (j + ny * k);
                let p_row = &precon[row..row + nx];
                if j + 1 < ny && k + 1 < nz {
                    let (cur_slice, next_out) = out.split_at_mut(row + nx);
                    let out_row = &mut cur_slice[row..row + nx];
                    let out_hi_y = &next_out[s1 - nx..s1];
                    let out_hi_z = &next_out[s2 - nx..s2];
                    let last = nx - 1;
                    let neg_pl = -p_row[last];
                    let mut t = out_row[last] - neg_pl * out_hi_y[last];
                    t -= neg_pl * out_hi_z[last];
                    let mut next = t * p_row[last];
                    out_row[last] = next;
                    let mut i = last;
                    while i >= 2 {
                        let lo = i - 2;
                        let hi = i - 1;
                        let neg_p = -F64x2::from_array([p_row[lo], p_row[hi]]);
                        let ly = neg_p * F64x2::from_array([out_hi_y[lo], out_hi_y[hi]]);
                        let lz = neg_p * F64x2::from_array([out_hi_z[lo], out_hi_z[hi]]);
                        let [np0, np1] = neg_p.to_array();
                        let [ly0, ly1] = ly.to_array();
                        let [lz0, lz1] = lz.to_array();
                        let t1 = ((out_row[hi] - np1 * next) - ly1) - lz1;
                        let next1 = t1 * p_row[hi];
                        out_row[hi] = next1;
                        let t0 = ((out_row[lo] - np0 * next1) - ly0) - lz0;
                        next = t0 * p_row[lo];
                        out_row[lo] = next;
                        i -= 2;
                    }
                    if i == 1 {
                        let np0 = -p_row[0];
                        let t = ((out_row[0] - np0 * next) - np0 * out_hi_y[0]) - np0 * out_hi_z[0];
                        out_row[0] = t * p_row[0];
                    }
                } else {
                    let mut next = 0.0;
                    for i in (0..nx).rev() {
                        let c = row + i;
                        let np = -p_row[i];
                        let mut t = out[c];
                        if i + 1 < nx {
                            t -= np * next;
                        }
                        if j + 1 < ny {
                            t -= np * out[c + s1];
                        }
                        if k + 1 < nz {
                            t -= np * out[c + s2];
                        }
                        next = t * p_row[i];
                        out[c] = next;
                    }
                }
            }
        }
    }

    /// MIC(0) forward/backward sweeps for general non-periodic grids using
    /// regular index strides without indirection tables.
    #[inline]
    fn precondition_non_periodic(&self, r: &[f64], out: &mut [f64]) {
        let cells = self.diag.len();
        let s1 = self.dims[0];
        let s2 = self.dims[0] * self.dims[1];
        let has_z = self.dims[2] > 1;
        let l0 = &self.l_coeff[0];
        let l1 = &self.l_coeff[1];
        let l2 = &self.l_coeff[2];
        let precon = &self.precon;
        let diag = &self.diag;
        for c in 0..cells {
            if diag[c] == 0.0 {
                out[c] = 0.0;
                continue;
            }
            let mut t = r[c];
            if c >= 1 {
                let lc = l0[c - 1];
                if lc != 0.0 {
                    t -= lc * out[c - 1];
                }
            }
            if c >= s1 {
                let lc = l1[c - s1];
                if lc != 0.0 {
                    t -= lc * out[c - s1];
                }
            }
            if has_z && c >= s2 {
                let lc = l2[c - s2];
                if lc != 0.0 {
                    t -= lc * out[c - s2];
                }
            }
            out[c] = t * precon[c];
        }
        for c in (0..cells).rev() {
            if diag[c] == 0.0 {
                continue;
            }
            let mut t = out[c];
            if c + 1 < cells {
                let lc = l0[c];
                if lc != 0.0 {
                    t -= lc * out[c + 1];
                }
            }
            if c + s1 < cells {
                let lc = l1[c];
                if lc != 0.0 {
                    t -= lc * out[c + s1];
                }
            }
            if has_z && c + s2 < cells {
                let lc = l2[c];
                if lc != 0.0 {
                    t -= lc * out[c + s2];
                }
            }
            out[c] = t * precon[c];
        }
    }

    /// Lazily builds a [`MultigridHierarchy`] when `project_with_preconditioner`
    /// requests multigrid on a system assembled for MIC(0).
    pub(super) fn build_fallback_multigrid(&self, grid: &Grid) -> MultigridHierarchy {
        let has_air = self
            .diag
            .iter()
            .enumerate()
            .any(|(c, &d)| d == 0.0 && !grid.solids()[c]);
        let liquid_mask: Option<Vec<bool>> =
            has_air.then(|| self.diag.iter().map(|&d| d > 0.0).collect());
        MultigridHierarchy::build(grid, &self.diag, &self.plus, liquid_mask.as_deref())
    }

    /// Lazily factors a MIC(0) copy when `project_with_preconditioner` requests
    /// MIC(0) on a system assembled for multigrid.
    pub(super) fn build_fallback_mic0(&self) -> PressureSystem {
        let mut mic = self.clone();
        let cells = mic.diag.len();
        mic.precon = vec![0.0; cells];
        mic.l_coeff = [vec![0.0; cells], vec![0.0; cells], vec![0.0; cells]];
        mic.build_preconditioner();
        mic
    }

    /// Original scalar reference twin of [`Self::precondition`], used by
    /// bit-identity tests and SIMD-vs-scalar projection benchmarks.
    pub fn precondition_scalar(&self, r: &[f64], out: &mut [f64]) {
        let cells = self.diag.len();
        for c in 0..cells {
            if self.diag[c] == 0.0 {
                out[c] = 0.0;
                continue;
            }
            let mut t = r[c];
            for a in 0..3 {
                let m = self.below[a][c];
                if m != NONE {
                    let m = m as usize;
                    t -= self.plus[a][m] * self.precon[m] * out[m];
                }
            }
            out[c] = t * self.precon[c];
        }
        for c in (0..cells).rev() {
            if self.diag[c] == 0.0 {
                continue;
            }
            let mut t = out[c];
            for a in 0..3 {
                let m = self.above[a][c];
                if m != NONE {
                    t -= self.plus[a][c] * self.precon[c] * out[m as usize];
                }
            }
            out[c] = t * self.precon[c];
        }
    }
}
