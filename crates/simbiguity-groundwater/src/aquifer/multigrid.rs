//! Geometric multigrid-preconditioned Conjugate Gradient (MGCG) solver for
//! large structured 2D 5-point finite-volume Darcy systems (`nx * ny > 1024`).

use alloc::vec;
use alloc::vec::Vec;

use crate::error::GroundwaterError;

use super::mg_level::MgLevel;
use super::types::AquiferMode;
use super::vcycle::v_cycle;
use super::Aquifer;

/// Cached multigrid hierarchy and reusable CG/V-cycle scratch buffers.
#[derive(Debug, Clone)]
pub(super) struct MgCache {
    valid: bool,
    mask_hash: u64,
    s_coeff: f64,
    levels: Vec<MgLevel>,
    r_c: Vec<Vec<f64>>,
    e_c: Vec<Vec<f64>>,
    rhs: Vec<f64>,
    x: Vec<f64>,
    ax: Vec<f64>,
    res: Vec<f64>,
    z: Vec<f64>,
    p: Vec<f64>,
    ap: Vec<f64>,
}

impl MgCache {
    pub(super) fn invalidate(&mut self) {
        self.valid = false;
    }

    fn build(
        nx: usize,
        ny: usize,
        cx: &[f64],
        cy: &[f64],
        fixed: &[bool],
        s_coeff: f64,
        mask_hash: u64,
    ) -> Self {
        let n = nx * ny;
        let mut levels = Vec::new();
        levels.push(MgLevel::from_fine(nx, ny, cx, cy, fixed, s_coeff));
        while levels.last().is_some_and(|lvl| lvl.nx > 4 && lvl.ny > 4) {
            if let Some(last) = levels.last() {
                let coarse = last.coarsen();
                levels.push(coarse);
            }
        }
        let r_c: Vec<Vec<f64>> = levels[1..].iter().map(|l| vec![0.0; l.nx * l.ny]).collect();
        let e_c: Vec<Vec<f64>> = levels[1..].iter().map(|l| vec![0.0; l.nx * l.ny]).collect();
        Self {
            valid: true,
            mask_hash,
            s_coeff,
            levels,
            r_c,
            e_c,
            rhs: vec![0.0; n],
            x: vec![0.0; n],
            ax: vec![0.0; n],
            res: vec![0.0; n],
            z: vec![0.0; n],
            p: vec![0.0; n],
            ap: vec![0.0; n],
        }
    }

    /// Rebuilds every multigrid level's stencil coefficients in place without allocating.
    fn rebuild_in_place(
        &mut self,
        cx: &[f64],
        cy: &[f64],
        fixed: &[bool],
        s_coeff: f64,
        mask_hash: u64,
    ) {
        self.levels[0].update_from_fine(cx, cy, fixed, s_coeff);
        for l in 1..self.levels.len() {
            let (fine_part, coarse_part) = self.levels.split_at_mut(l);
            fine_part[l - 1].coarsen_into(&mut coarse_part[0]);
        }
        self.mask_hash = mask_hash;
        self.s_coeff = s_coeff;
        self.valid = true;
    }
}

/// Builds fine-level RHS `mg.rhs` and initial guess `mg.x`, eliminating
/// Dirichlet boundary cells from `h_init`.
#[allow(clippy::too_many_arguments)]
fn build_fine_rhs(
    nx: usize,
    ny: usize,
    cell_area: f64,
    transient: Option<f64>,
    recharge: &[f64],
    well_rhs: &[f64],
    prev_head: &[f64],
    cx: &[f64],
    cy: &[f64],
    h_init: &[f64],
    mg: &mut MgCache,
) {
    let fixed = &mg.levels[0].fixed;
    for r in 0..ny {
        let row = r * nx;
        for c in 0..nx {
            let i = row + c;
            if fixed[i] {
                mg.rhs[i] = 0.0;
                mg.x[i] = 0.0;
                continue;
            }
            let mut b = recharge[i] * cell_area - well_rhs[i];
            if let Some(s) = transient {
                b += s * prev_head[i];
            }
            if c > 0 && fixed[i - 1] {
                b += cx[r * (nx - 1) + (c - 1)] * h_init[i - 1];
            }
            if c + 1 < nx && fixed[i + 1] {
                b += cx[r * (nx - 1) + c] * h_init[i + 1];
            }
            if r > 0 && fixed[i - nx] {
                b += cy[(r - 1) * nx + c] * h_init[i - nx];
            }
            if r + 1 < ny && fixed[i + nx] {
                b += cy[r * nx + c] * h_init[i + nx];
            }
            mg.rhs[i] = b;
            mg.x[i] = h_init[i];
        }
    }
}

/// Runs V-cycle-preconditioned Conjugate Gradient iterations inside `mg`.
fn run_mgcg_iterations(n: usize, mg: &mut MgCache) {
    mg.levels[0].apply(&mg.x, &mut mg.ax);

    let mut rhs_norm2 = 0.0;
    let mut res_norm2 = 0.0;
    for i in 0..n {
        let ri = if mg.levels[0].fixed[i] {
            0.0
        } else {
            mg.rhs[i] - mg.ax[i]
        };
        mg.res[i] = ri;
        rhs_norm2 += mg.rhs[i] * mg.rhs[i];
        res_norm2 += ri * ri;
    }

    let tol2 = (1e-9_f64 * 1e-9_f64) * rhs_norm2.max(1e-30);
    if res_norm2 <= tol2 {
        return;
    }

    mg.z.fill(0.0);
    v_cycle(&mg.levels, 0, &mg.res, &mut mg.z, &mut mg.r_c, &mut mg.e_c);
    mg.p.copy_from_slice(&mg.z);
    let mut rz = dot(&mg.res, &mg.z);

    for _iter in 0..40 {
        mg.levels[0].apply(&mg.p, &mut mg.ap);
        let pap = dot(&mg.p, &mg.ap);
        if pap <= 0.0 || !pap.is_finite() {
            break;
        }
        let alpha = rz / pap;
        let mut new_res2 = 0.0;
        for i in 0..n {
            mg.x[i] += alpha * mg.p[i];
            let ri = mg.res[i] - alpha * mg.ap[i];
            mg.res[i] = ri;
            new_res2 += ri * ri;
        }
        if new_res2 <= tol2 {
            break;
        }
        mg.z.fill(0.0);
        v_cycle(&mg.levels, 0, &mg.res, &mut mg.z, &mut mg.r_c, &mut mg.e_c);
        let rz_new = dot(&mg.res, &mg.z);
        let beta = if rz.abs() > 1e-300 { rz_new / rz } else { 0.0 };
        for i in 0..n {
            mg.p[i] = mg.z[i] + beta * mg.p[i];
        }
        rz = rz_new;
    }
}

impl Aquifer {
    /// Geometric multigrid-preconditioned Conjugate Gradient (MGCG) solver for
    /// large structured 5-point finite-volume Darcy systems (`nx * ny > 1024`),
    /// writing the solved head into `self.scratch.next_head` without allocating.
    pub(super) fn solve_with_mgcg(
        &mut self,
        transient: Option<f64>,
    ) -> Result<(), GroundwaterError> {
        let nx = self.nx;
        let ny = self.ny;
        let n = nx * ny;
        let cell_area = self.dx * self.dy;
        let s_coeff = transient.unwrap_or(0.0);

        self.scratch.next_head.copy_from_slice(&self.head);
        let mask_hash = self.constraint_mask_hash();
        let is_confined = matches!(self.mode, AquiferMode::Confined { .. });
        let can_reuse = is_confined
            && !self.k_dirty
            && self.cached_mg.as_ref().is_some_and(|c| {
                c.valid && c.mask_hash == mask_hash && c.s_coeff.to_bits() == s_coeff.to_bits()
            });

        let mut mg = if let Some(mut existing) = self.cached_mg.take() {
            if !can_reuse {
                for i in 0..n {
                    self.scratch.fixed[i] = self.constrained_head(i).is_some();
                }
                existing.rebuild_in_place(
                    &self.scratch.cx,
                    &self.scratch.cy,
                    &self.scratch.fixed,
                    s_coeff,
                    mask_hash,
                );
            }
            existing
        } else {
            for i in 0..n {
                self.scratch.fixed[i] = self.constrained_head(i).is_some();
            }
            MgCache::build(
                nx,
                ny,
                &self.scratch.cx,
                &self.scratch.cy,
                &self.scratch.fixed,
                s_coeff,
                mask_hash,
            )
        };

        for i in 0..n {
            if let Some(hf) = self.constrained_head(i) {
                self.scratch.next_head[i] = hf;
            }
        }

        build_fine_rhs(
            nx,
            ny,
            cell_area,
            transient,
            &self.recharge,
            &self.scratch.well_rhs,
            &self.scratch.prev_head,
            &self.scratch.cx,
            &self.scratch.cy,
            &self.scratch.next_head,
            &mut mg,
        );

        run_mgcg_iterations(n, &mut mg);

        let fixed = &mg.levels[0].fixed;
        for (i, &is_fixed) in fixed.iter().enumerate().take(n) {
            if !is_fixed {
                self.scratch.next_head[i] = mg.x[i];
            }
        }

        if is_confined {
            self.cached_mask_hash = mask_hash;
            self.k_dirty = false;
        } else {
            mg.valid = false;
        }
        self.cached_mg = Some(mg);
        Ok(())
    }
}

#[inline]
fn dot(a: &[f64], b: &[f64]) -> f64 {
    let mut sum = 0.0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        sum += x * y;
    }
    sum
}
