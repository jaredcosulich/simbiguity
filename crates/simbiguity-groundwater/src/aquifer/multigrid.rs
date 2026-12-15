//! Geometric multigrid-preconditioned Conjugate Gradient (MGCG) solver for
//! large structured 2D 5-point finite-volume Darcy systems (`nx * ny > 1024`).

use alloc::vec;
use alloc::vec::Vec;

use crate::error::GroundwaterError;

use super::mg_level::{v_cycle, MgLevel};
use super::types::AquiferMode;
use super::Aquifer;

/// Cached multigrid hierarchy and reusable CG/V-cycle scratch buffers.
#[derive(Debug, Clone)]
pub(super) struct MgCache {
    mask_hash: u64,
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
        while levels.last().unwrap().nx > 4 && levels.last().unwrap().ny > 4 {
            let coarse = levels.last().unwrap().coarsen();
            levels.push(coarse);
        }
        let r_c: Vec<Vec<f64>> = levels[1..].iter().map(|l| vec![0.0; l.nx * l.ny]).collect();
        let e_c: Vec<Vec<f64>> = levels[1..].iter().map(|l| vec![0.0; l.nx * l.ny]).collect();
        Self {
            mask_hash,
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
}

impl Aquifer {
    /// Geometric multigrid-preconditioned Conjugate Gradient (MGCG) solver for
    /// large structured 5-point finite-volume Darcy systems (`nx * ny > 1024`).
    pub(super) fn solve_with_mgcg(
        &mut self,
        cx: &[f64],
        cy: &[f64],
        well_rhs: &[f64],
        transient: Option<(f64, &[f64])>,
    ) -> Result<Vec<f64>, GroundwaterError> {
        let nx = self.nx;
        let ny = self.ny;
        let n = nx * ny;
        let cell_area = self.dx * self.dy;
        let s_coeff = transient.map_or(0.0, |(s, _)| s);

        let mut h = self.head.clone();
        let mask_hash = self.constraint_mask_hash();
        let cacheable = transient.is_none() && matches!(self.mode, AquiferMode::Confined { .. });
        let can_reuse = cacheable
            && !self.k_dirty
            && self
                .cached_mg
                .as_ref()
                .is_some_and(|c| c.mask_hash == mask_hash);

        let mut mg = if can_reuse {
            self.cached_mg.take().unwrap()
        } else {
            let mut fixed = vec![false; n];
            for (i, f) in fixed.iter_mut().enumerate() {
                if self.constrained_head(i).is_some() {
                    *f = true;
                }
            }
            MgCache::build(nx, ny, cx, cy, &fixed, s_coeff, mask_hash)
        };

        for (i, hi) in h.iter_mut().enumerate() {
            if let Some(hf) = self.constrained_head(i) {
                *hi = hf;
            }
        }

        // Build fine-level RHS (eliminating constrained Dirichlet boundary values).
        {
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
                    let mut b = self.recharge[i] * cell_area - well_rhs[i];
                    if let Some((s, old_h)) = transient {
                        b += s * old_h[i];
                    }
                    if c > 0 && fixed[i - 1] {
                        b += cx[r * (nx - 1) + (c - 1)] * h[i - 1];
                    }
                    if c + 1 < nx && fixed[i + 1] {
                        b += cx[r * (nx - 1) + c] * h[i + 1];
                    }
                    if r > 0 && fixed[i - nx] {
                        b += cy[(r - 1) * nx + c] * h[i - nx];
                    }
                    if r + 1 < ny && fixed[i + nx] {
                        b += cy[r * nx + c] * h[i + nx];
                    }
                    mg.rhs[i] = b;
                    mg.x[i] = h[i];
                }
            }
        }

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
        if res_norm2 > tol2 {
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

        let fixed = &mg.levels[0].fixed;
        for i in 0..n {
            if !fixed[i] {
                h[i] = mg.x[i];
            }
        }

        if cacheable {
            self.cached_mg = Some(mg);
            self.cached_mask_hash = mask_hash;
            self.k_dirty = false;
        }
        Ok(h)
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
