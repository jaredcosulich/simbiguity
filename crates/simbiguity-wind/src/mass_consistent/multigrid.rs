//! Horizontal semi-coarsening geometric multigrid hierarchy for the Sherman
//! elliptic operator with 2-stage Chebyshev vertical-line Thomas smoothing.

use alloc::vec;
use alloc::vec::Vec;

use super::level::ShermanLevel;

/// Pre- and post-smoothing weights for 2D horizontal 2-stage Chebyshev damped
/// vertical-line Jacobi on `[1/2, 2]`: roots `c ± d/√2` with `c = 5/4`, `d = 3/4`.
const OMEGA_2D: [f64; 2] = [0.561_693_614_658_930_3, 1.389_525_897_536_191_6];

/// Strictly-under-1 damping weight for coarsest-grid vertical-line Jacobi so
/// the coarsest solve is unconditionally SPD.
const COARSE_OMEGA: f64 = 4.0 / 5.0;

/// Fixed damped vertical-line Jacobi sweeps on the coarsest horizontal grid.
const COARSE_SWEEPS: usize = 16;

/// Precomputed 1D open-boundary (`λ = 0`) bilinear prolongation/restriction
/// weights mapping fine index `i` to up to two coarse indices `(c0, c1)`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct HorizInterp {
    c0: usize,
    w0: f64,
    c1: usize,
    w1: f64,
}

/// Reusable per-level scratch buffers for allocation-free V-cycles inside CG.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MgScratch {
    x: Vec<Vec<f64>>,
    tmp: Vec<Vec<f64>>,
    b: Vec<Vec<f64>>,
    res: Vec<Vec<f64>>,
}

/// Horizontal semi-coarsening geometric multigrid hierarchy for the Sherman
/// Poisson equation.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ShermanMultigrid {
    levels: Vec<ShermanLevel>,
    interp_x: Vec<Vec<HorizInterp>>,
    interp_z: Vec<Vec<HorizInterp>>,
    cell_size: f64,
    k_v: f64,
    fine_j_col: Vec<f64>,
}

impl ShermanMultigrid {
    /// Builds the semi-coarsening hierarchy from the fine grid down to a
    /// coarsest horizontal grid of at most 16 columns (or min side <= 2).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn build(
        nx: usize,
        ny: usize,
        nz: usize,
        cell_size: f64,
        eta_centers: &[f64],
        d_eta: &[f64],
        j_col: &[f64],
        k_v: f64,
    ) -> Self {
        let mut levels = Vec::new();
        let mut interp_x = Vec::new();
        let mut interp_z = Vec::new();

        let mut cur_nx = nx;
        let mut cur_nz = nz;
        let mut cur_dx = cell_size;
        let mut cur_j = j_col.to_vec();

        levels.push(ShermanLevel::build(
            cur_nx,
            ny,
            cur_nz,
            cur_dx,
            eta_centers,
            d_eta,
            &cur_j,
            k_v,
        ));

        while cur_nx.min(cur_nz) > 2 && cur_nx * cur_nz > 16 {
            let cnx = cur_nx.div_ceil(2);
            let cnz = cur_nz.div_ceil(2);
            interp_x.push(build_open_interp(cur_nx, cnx));
            interp_z.push(build_open_interp(cur_nz, cnz));
            cur_j = coarsen_j_col(&cur_j, cur_nx, cur_nz, cnx, cnz);
            cur_nx = cnx;
            cur_nz = cnz;
            cur_dx *= 2.0;
            levels.push(ShermanLevel::build(
                cur_nx,
                ny,
                cur_nz,
                cur_dx,
                eta_centers,
                d_eta,
                &cur_j,
                k_v,
            ));
        }

        Self {
            levels,
            interp_x,
            interp_z,
            cell_size,
            k_v,
            fine_j_col: j_col.to_vec(),
        }
    }

    /// Returns true if this cached hierarchy matches the requested grid geometry
    /// and column thicknesses (allowing zero-allocation reuse across solves).
    pub(crate) fn matches(
        &self,
        nx: usize,
        ny: usize,
        nz: usize,
        cell_size: f64,
        k_v: f64,
        j_col: &[f64],
    ) -> bool {
        let f = &self.levels[0];
        f.nx == nx
            && f.ny == ny
            && f.nz == nz
            && self.cell_size.to_bits() == cell_size.to_bits()
            && self.k_v.to_bits() == k_v.to_bits()
            && self.fine_j_col == j_col
    }

    /// Borrows the finest grid level.
    pub(crate) fn fine(&self) -> &ShermanLevel {
        &self.levels[0]
    }

    /// Allocates reusable per-level scratch storage for [`Self::v_cycle`].
    pub(crate) fn new_scratch(&self) -> MgScratch {
        let mut x = Vec::with_capacity(self.levels.len());
        let mut tmp = Vec::with_capacity(self.levels.len());
        let mut b = Vec::with_capacity(self.levels.len());
        let mut res = Vec::with_capacity(self.levels.len());
        for (i, lvl) in self.levels.iter().enumerate() {
            let n = lvl.len();
            x.push(if i == 0 { Vec::new() } else { vec![0.0; n] });
            b.push(if i == 0 { Vec::new() } else { vec![0.0; n] });
            tmp.push(vec![0.0; n]);
            res.push(vec![0.0; n]);
        }
        MgScratch { x, tmp, b, res }
    }

    /// Applies one symmetric SPD multigrid V-cycle: `out ≈ A⁻¹ r`.
    pub(crate) fn v_cycle(&self, r: &[f64], out: &mut [f64], sc: &mut MgScratch) {
        if self.levels.len() == 1 {
            self.levels[0].line_solve_scaled(r, out, 1.0);
            return;
        }
        let last = self.levels.len() - 1;

        for l in 0..last {
            let lvl = &self.levels[l];
            let (rhs_l, x_l) = if l == 0 {
                (r, &mut *out)
            } else {
                (sc.b[l].as_slice(), sc.x[l].as_mut_slice())
            };
            pre_smooth_and_residual(lvl, rhs_l, x_l, &mut sc.tmp[l], &mut sc.res[l]);
            restrict_horiz(
                lvl,
                &self.levels[l + 1],
                &self.interp_x[l],
                &self.interp_z[l],
                &sc.res[l],
                &mut sc.b[l + 1],
            );
        }

        solve_coarsest(
            &self.levels[last],
            &sc.b[last],
            &mut sc.x[last],
            &mut sc.tmp[last],
            &mut sc.res[last],
        );

        for l in (0..last).rev() {
            let lvl = &self.levels[l];
            if l == 0 {
                prolong_add_horiz(
                    lvl,
                    &self.levels[1],
                    &self.interp_x[0],
                    &self.interp_z[0],
                    &sc.x[1],
                    out,
                );
                post_smooth(lvl, r, out, &mut sc.tmp[0], &mut sc.res[0]);
            } else {
                let (x_lo, x_hi) = sc.x.split_at_mut(l + 1);
                prolong_add_horiz(
                    lvl,
                    &self.levels[l + 1],
                    &self.interp_x[l],
                    &self.interp_z[l],
                    &x_hi[0],
                    &mut x_lo[l],
                );
                post_smooth(lvl, &sc.b[l], &mut x_lo[l], &mut sc.tmp[l], &mut sc.res[l]);
            }
        }
    }
}

/// Runs the 2-stage Chebyshev vertical-line pre-smoother from zero and writes
/// `res = b - A out`.
fn pre_smooth_and_residual(
    lvl: &ShermanLevel,
    b: &[f64],
    out: &mut [f64],
    tmp: &mut [f64],
    res: &mut [f64],
) {
    lvl.line_solve_scaled(b, tmp, OMEGA_2D[0]);
    lvl.smooth_step(tmp, b, out, res, OMEGA_2D[1]);
    lvl.compute_residual(out, b, res);
}

/// Runs the 2-stage Chebyshev post-smoother in reverse weight order so the
/// V-cycle operator is symmetric.
fn post_smooth(lvl: &ShermanLevel, b: &[f64], out: &mut [f64], tmp: &mut [f64], res: &mut [f64]) {
    lvl.smooth_step(out, b, tmp, res, OMEGA_2D[1]);
    lvl.smooth_step(tmp, b, out, res, OMEGA_2D[0]);
}

/// Fixed even count of damped vertical-line Jacobi sweeps on the coarsest grid.
fn solve_coarsest(
    lvl: &ShermanLevel,
    b: &[f64],
    out: &mut [f64],
    tmp: &mut [f64],
    res: &mut [f64],
) {
    lvl.line_solve_scaled(b, tmp, COARSE_OMEGA);
    lvl.smooth_step(tmp, b, out, res, COARSE_OMEGA);
    for _ in 0..((COARSE_SWEEPS - 2) / 2) {
        lvl.smooth_step(out, b, tmp, res, COARSE_OMEGA);
        lvl.smooth_step(tmp, b, out, res, COARSE_OMEGA);
    }
}

/// Builds 1D open-boundary (`λ = 0`) bilinear prolongation weights (`3/4`, `1/4`
/// interior; `3/4`, `0` at open edges so `λ` vanishes linearly at the boundary).
fn build_open_interp(nf: usize, nc: usize) -> Vec<HorizInterp> {
    let mut out = Vec::with_capacity(nf);
    for i in 0..nf {
        let parent = (i / 2).min(nc - 1);
        let (c1, w0, w1) = if i % 2 == 0 {
            if parent > 0 {
                (parent - 1, 0.75, 0.25)
            } else {
                (0, 0.75, 0.0)
            }
        } else if parent + 1 < nc {
            (parent + 1, 0.75, 0.25)
        } else {
            (parent, 0.75, 0.0)
        };
        out.push(HorizInterp {
            c0: parent,
            w0,
            c1,
            w1,
        });
    }
    out
}

/// Coarsens the horizontal column thickness `J(ix, iz)` by `2×2` cell averaging.
fn coarsen_j_col(j_fine: &[f64], fnx: usize, fnz: usize, cnx: usize, cnz: usize) -> Vec<f64> {
    let mut out = vec![0.0; cnx * cnz];
    for cz in 0..cnz {
        let fz_lo = cz * 2;
        let fz_hi = (fz_lo + 2).min(fnz);
        for cx in 0..cnx {
            let fx_lo = cx * 2;
            let fx_hi = (fx_lo + 2).min(fnx);
            let mut sum = 0.0;
            let mut cnt = 0.0;
            for fz in fz_lo..fz_hi {
                for fx in fx_lo..fx_hi {
                    sum += j_fine[fz * fnx + fx];
                    cnt += 1.0;
                }
            }
            out[cz * cnx + cx] = sum / cnt;
        }
    }
    out
}

/// Exact algebraic transpose restriction `b_coarse = Pᵀ r_fine` in `(x, z)`
/// preserving all `ny` vertical layers.
fn restrict_horiz(
    fine: &ShermanLevel,
    coarse: &ShermanLevel,
    ix_tbl: &[HorizInterp],
    iz_tbl: &[HorizInterp],
    r_fine: &[f64],
    b_coarse: &mut [f64],
) {
    b_coarse.fill(0.0);
    let ny = fine.ny;
    let cnx = coarse.nx;
    for (fz, kz) in iz_tbl.iter().enumerate() {
        for (fx, kx) in ix_tbl.iter().enumerate() {
            let fbase = (fz * fine.nx + fx) * ny;
            let fslice = &r_fine[fbase..fbase + ny];
            let pairs = [
                (kz.c0, kx.c0, kz.w0 * kx.w0),
                (kz.c0, kx.c1, kz.w0 * kx.w1),
                (kz.c1, kx.c0, kz.w1 * kx.w0),
                (kz.c1, kx.c1, kz.w1 * kx.w1),
            ];
            for (cz, cx, w) in pairs {
                if w == 0.0 {
                    continue;
                }
                let cbase = (cz * cnx + cx) * ny;
                for iy in 0..ny {
                    b_coarse[cbase + iy] += w * fslice[iy];
                }
            }
        }
    }
}

/// Bilinear horizontal prolongation `x_fine += P x_coarse` preserving all `ny`
/// vertical layers.
fn prolong_add_horiz(
    fine: &ShermanLevel,
    coarse: &ShermanLevel,
    ix_tbl: &[HorizInterp],
    iz_tbl: &[HorizInterp],
    x_coarse: &[f64],
    x_fine: &mut [f64],
) {
    let ny = fine.ny;
    let cnx = coarse.nx;
    for (fz, kz) in iz_tbl.iter().enumerate() {
        for (fx, kx) in ix_tbl.iter().enumerate() {
            let fbase = (fz * fine.nx + fx) * ny;
            let fslice = &mut x_fine[fbase..fbase + ny];
            let pairs = [
                (kz.c0, kx.c0, kz.w0 * kx.w0),
                (kz.c0, kx.c1, kz.w0 * kx.w1),
                (kz.c1, kx.c0, kz.w1 * kx.w0),
                (kz.c1, kx.c1, kz.w1 * kx.w1),
            ];
            for (cz, cx, w) in pairs {
                if w == 0.0 {
                    continue;
                }
                let cbase = (cz * cnx + cx) * ny;
                for iy in 0..ny {
                    fslice[iy] += w * x_coarse[cbase + iy];
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::stretched_eta_faces;

    /// Verifies that the horizontal semi-coarsening V-cycle preconditioner is
    /// symmetric positive-definite (`<u, M⁻¹ v> == <M⁻¹ u, v>` and `<u, M⁻¹ u> > 0`),
    /// which conjugate gradient strictly requires for convergence.
    #[test]
    fn sherman_multigrid_v_cycle_is_symmetric_positive_definite() {
        let (nx, ny, nz) = (16, 8, 12);
        let faces = stretched_eta_faces(ny, 1.75);
        let eta_centers: Vec<f64> = (0..ny).map(|i| 0.5 * (faces[i] + faces[i + 1])).collect();
        let d_eta: Vec<f64> = (0..ny).map(|i| faces[i + 1] - faces[i]).collect();
        let j_col: Vec<f64> = (0..(nx * nz))
            .map(|i| 250.0 - 40.0 * (((i as f64) * 0.21).sin().abs()))
            .collect();

        let mg = ShermanMultigrid::build(nx, ny, nz, 25.0, &eta_centers, &d_eta, &j_col, 0.64);
        assert!(mg.levels.len() >= 2, "expected multiple horizontal levels");

        let n = nx * ny * nz;
        let u: Vec<f64> = (0..n).map(|i| ((i as f64) * 0.37).sin()).collect();
        let v: Vec<f64> = (0..n).map(|i| ((i as f64) * 0.73).cos()).collect();
        let mut mu = vec![0.0; n];
        let mut mv = vec![0.0; n];
        let mut scratch = mg.new_scratch();
        mg.v_cycle(&u, &mut mu, &mut scratch);
        mg.v_cycle(&v, &mut mv, &mut scratch);

        let u_mv = simbiguity_math::cg::dot(&u, &mv);
        let mu_v = simbiguity_math::cg::dot(&mu, &v);
        let u_mu = simbiguity_math::cg::dot(&u, &mu);
        let scale = u_mv.abs().max(mu_v.abs()).max(1.0);
        assert!(
            (u_mv - mu_v).abs() / scale < 1e-12,
            "V-cycle symmetry broken: <u,Mv>={u_mv:.6e}, <Mu,v>={mu_v:.6e}"
        );
        assert!(u_mu > 0.0, "V-cycle must be positive definite, got {u_mu}");
    }
}
