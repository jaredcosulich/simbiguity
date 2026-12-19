//! Finite-volume Darcy linear-system assembly, steady/transient stepping,
//! and allocation-free sparse-LU solving.

use simbiguity_math::sparse::SymbolicLu;

use crate::error::{check_positive, GroundwaterError};

use super::types::{AquiferMode, SolverMethod};
use super::{Aquifer, MIN_SATURATED_THICKNESS_M, SPARSE_LU_MAX_CELLS};

impl Aquifer {
    /// Solves the steady-state Darcy head field (including Dupuit Picard
    /// iteration for unconfined aquifers and seepage-face active-set iteration
    /// for springs) and updates [`Self::spring_outflows`] and [`Self::water_balance`].
    pub fn solve_steady(&mut self) -> Result<(), GroundwaterError> {
        let n = self.cell_count();
        let has_fixed = self.fixed_head.iter().any(Option::is_some);
        let has_surface = self.ground_surface.iter().any(Option::is_some);
        if !has_fixed && !has_surface {
            return Err(GroundwaterError::SingularSystem);
        }

        // Seed active springs if no fixed-head cells exist (pure seepage-face hillside).
        if !has_fixed && !self.active_springs.iter().any(|&a| a) {
            self.activate_lowest_surface_spring();
        }

        let max_spring_iters = if has_surface { 24 } else { 1 };
        let max_picard_iters = match self.mode {
            AquiferMode::Confined { .. } => 1,
            AquiferMode::Unconfined => 60,
        };

        self.collect_well_rhs();

        // Fast path for confined steady state without seepage surfaces:
        // reuse cached face conductances and skip Picard copies.
        if !has_surface && matches!(self.mode, AquiferMode::Confined { .. }) {
            self.compute_face_conductances();
            self.solve_linear_system(None)?;
            self.head.copy_from_slice(&self.scratch.next_head);
            self.update_accounting();
            return Ok(());
        }

        for _spring_iter in 0..max_spring_iters {
            self.scratch.prev_head.copy_from_slice(&self.head);
            let mut converged = false;
            let mut last_delta = 0.0;

            for picard in 0..max_picard_iters {
                self.compute_face_conductances();
                self.solve_linear_system(None)?;

                last_delta = 0.0;
                #[allow(clippy::needless_range_loop)]
                for i in 0..n {
                    let d = (self.scratch.next_head[i] - self.scratch.prev_head[i]).abs();
                    if d > last_delta {
                        last_delta = d;
                    }
                }

                // Under-relax only if oscillating late in Picard iteration.
                let omega = if picard > 25 { 0.65 } else { 1.0 };
                #[allow(clippy::needless_range_loop)]
                for i in 0..n {
                    self.head[i] = (1.0 - omega) * self.scratch.prev_head[i]
                        + omega * self.scratch.next_head[i];
                    self.scratch.prev_head[i] = self.head[i];
                }

                if matches!(self.mode, AquiferMode::Confined { .. }) || last_delta < 1e-10 {
                    converged = true;
                    break;
                }
            }

            if !converged && last_delta > 1e-5 {
                return Err(GroundwaterError::DidNotConverge {
                    phase: "unconfined Dupuit Picard iteration",
                    residual: last_delta,
                });
            }

            self.compute_face_conductances();
            let changed = if has_surface {
                self.update_spring_active_set(has_fixed, None)
            } else {
                false
            };

            if !changed {
                self.update_accounting();
                return Ok(());
            }
        }

        self.compute_face_conductances();
        self.update_accounting();
        Ok(())
    }

    /// Advances the aquifer by one backward-Euler transient step of `dt_s` seconds.
    pub fn step_transient(&mut self, dt_s: f64) -> Result<(), GroundwaterError> {
        check_positive("dt_s", dt_s)?;
        self.collect_well_rhs();

        self.scratch.prev_head.copy_from_slice(&self.head);
        let storage_coeff = self.storativity * self.dx * self.dy / dt_s;
        let has_surface = self.ground_surface.iter().any(Option::is_some);
        let max_iters = if has_surface { 8 } else { 1 };

        for _ in 0..max_iters {
            self.compute_face_conductances();
            self.solve_linear_system(Some(storage_coeff))?;
            self.head.copy_from_slice(&self.scratch.next_head);

            let changed = if has_surface {
                self.compute_face_conductances();
                self.update_spring_active_set(true, Some(storage_coeff))
            } else {
                false
            };
            if !changed {
                break;
            }
        }

        self.compute_face_conductances();
        self.update_accounting();
        Ok(())
    }

    fn collect_well_rhs(&mut self) {
        self.scratch.well_rhs.fill(0.0);
        for w in &self.wells {
            self.scratch.well_rhs[w.row * self.nx + w.col] += w.rate_m3_s;
        }
    }

    /// Computes horizontal (`cx`, length `(nx-1)*ny`) and vertical (`cy`, length `nx*(ny-1)`)
    /// face conductances ($\text{m}^2/\text{s}$) into reusable scratch buffers.
    fn compute_face_conductances(&mut self) {
        if matches!(self.mode, AquiferMode::Confined { .. })
            && !self.k_dirty
            && self.confined_c_ready
        {
            return;
        }
        match self.mode {
            AquiferMode::Confined { thickness_m } => {
                self.compute_confined_conductances(thickness_m);
                self.confined_c_ready = true;
            }
            AquiferMode::Unconfined => self.compute_unconfined_conductances(),
        }
    }

    fn compute_confined_conductances(&mut self, thickness_m: f64) {
        let nx = self.nx;
        let ny = self.ny;
        let aspect_x = self.dy / self.dx;
        let aspect_y = self.dx / self.dy;
        for r in 0..ny {
            for c in 0..(nx - 1) {
                let a = r * nx + c;
                let b = a + 1;
                let t_face = harmonic_mean(
                    self.conductivity[a] * thickness_m,
                    self.conductivity[b] * thickness_m,
                );
                self.scratch.cx[r * (nx - 1) + c] = t_face * aspect_x;
            }
        }
        for r in 0..ny.saturating_sub(1) {
            for c in 0..nx {
                let a = r * nx + c;
                let b = a + nx;
                let t_face = harmonic_mean(
                    self.conductivity[a] * thickness_m,
                    self.conductivity[b] * thickness_m,
                );
                self.scratch.cy[r * nx + c] = t_face * aspect_y;
            }
        }
    }

    fn compute_unconfined_conductances(&mut self) {
        let nx = self.nx;
        let ny = self.ny;
        let aspect_x = self.dy / self.dx;
        let aspect_y = self.dx / self.dy;
        // Harmonic-mean conductivity × arithmetic-mean saturated thickness:
        // reproduces exact Dupuit ∇·(½ K ∇h²) = -R in homogeneous media.
        for r in 0..ny {
            for c in 0..(nx - 1) {
                let a = r * nx + c;
                let b = a + 1;
                let k_face = harmonic_mean(self.conductivity[a], self.conductivity[b]);
                let sat_a = (self.head[a] - self.base_elevation[a]).max(MIN_SATURATED_THICKNESS_M);
                let sat_b = (self.head[b] - self.base_elevation[b]).max(MIN_SATURATED_THICKNESS_M);
                self.scratch.cx[r * (nx - 1) + c] = k_face * 0.5 * (sat_a + sat_b) * aspect_x;
            }
        }
        for r in 0..ny.saturating_sub(1) {
            for c in 0..nx {
                let a = r * nx + c;
                let b = a + nx;
                let k_face = harmonic_mean(self.conductivity[a], self.conductivity[b]);
                let sat_a = (self.head[a] - self.base_elevation[a]).max(MIN_SATURATED_THICKNESS_M);
                let sat_b = (self.head[b] - self.base_elevation[b]).max(MIN_SATURATED_THICKNESS_M);
                self.scratch.cy[r * nx + c] = k_face * 0.5 * (sat_a + sat_b) * aspect_y;
            }
        }
    }

    #[inline]
    pub(super) fn constrained_head(&self, i: usize) -> Option<f64> {
        if let Some(h) = self.fixed_head[i] {
            return Some(h);
        }
        if self.active_springs[i] {
            return self.ground_surface[i];
        }
        None
    }

    pub(super) fn constraint_mask_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for i in 0..self.cell_count() {
            let bit = u64::from(self.constrained_head(i).is_some());
            h ^= bit;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        h
    }

    fn use_sparse_lu(&self) -> bool {
        match self.solver {
            SolverMethod::SparseLu => true,
            SolverMethod::MultigridCg => false,
            SolverMethod::Auto => self.cell_count() <= SPARSE_LU_MAX_CELLS || self.ny == 1,
        }
    }

    fn solve_linear_system(&mut self, transient: Option<f64>) -> Result<(), GroundwaterError> {
        if self.use_sparse_lu() {
            self.solve_with_sparse_lu(transient)
        } else {
            self.solve_with_mgcg(transient)
        }
    }

    fn build_sparse_rhs(&mut self, transient: Option<f64>) {
        let n = self.nx * self.ny;
        let cell_area = self.dx * self.dy;
        self.scratch.rhs.fill(0.0);
        for i in 0..n {
            if let Some(h_fix) = self.constrained_head(i) {
                self.scratch.rhs[i] = h_fix;
            } else {
                self.scratch.rhs[i] = self.recharge[i] * cell_area - self.scratch.well_rhs[i];
                if let Some(s_coeff) = transient {
                    self.scratch.rhs[i] += s_coeff * self.scratch.prev_head[i];
                }
            }
        }
    }

    fn assemble_sparse_system(&mut self, transient: Option<f64>) {
        let nx = self.nx;
        let ny = self.ny;
        let n = nx * ny;
        self.scratch.sparse_mat.reset(n, n);
        for r in 0..ny {
            for c in 0..nx {
                let i = r * nx + c;
                if self.constrained_head(i).is_some() {
                    self.scratch.sparse_mat.add(i, i, 1.0);
                    continue;
                }
                let mut diag = transient.unwrap_or(0.0);
                if c > 0 {
                    let g = self.scratch.cx[r * (nx - 1) + (c - 1)];
                    diag += g;
                    self.scratch.sparse_mat.add(i, i - 1, -g);
                }
                if c + 1 < nx {
                    let g = self.scratch.cx[r * (nx - 1) + c];
                    diag += g;
                    self.scratch.sparse_mat.add(i, i + 1, -g);
                }
                if r > 0 {
                    let g = self.scratch.cy[(r - 1) * nx + c];
                    diag += g;
                    self.scratch.sparse_mat.add(i, i - nx, -g);
                }
                if r + 1 < ny {
                    let g = self.scratch.cy[r * nx + c];
                    diag += g;
                    self.scratch.sparse_mat.add(i, i + nx, -g);
                }
                self.scratch.sparse_mat.add(i, i, diag);
            }
        }
    }

    fn solve_with_sparse_lu(&mut self, transient: Option<f64>) -> Result<(), GroundwaterError> {
        let n = self.nx * self.ny;
        let s_coeff = transient.unwrap_or(0.0);
        self.build_sparse_rhs(transient);

        let mask_hash = self.constraint_mask_hash();
        let is_confined = matches!(self.mode, AquiferMode::Confined { .. });
        let can_reuse = is_confined
            && !self.k_dirty
            && self.cached_lu_valid
            && self.cached_mask_hash == mask_hash
            && self.cached_lu_s_coeff.to_bits() == s_coeff.to_bits();

        if can_reuse {
            return self
                .scratch
                .work_lu
                .solve_into(
                    &self.scratch.rhs,
                    &mut self.scratch.next_head,
                    &mut self.scratch.lu_scratch,
                )
                .map_err(|_| GroundwaterError::SingularSystem);
        }

        self.assemble_sparse_system(transient);

        let reuse_sym = self.cached_mask_hash == mask_hash
            && self.cached_sym.as_ref().is_some_and(|s| s.n == n);
        if !reuse_sym {
            self.cached_sym = Some(SymbolicLu::new(&self.scratch.sparse_mat));
            self.cached_mask_hash = mask_hash;
        }
        let Some(sym) = self.cached_sym.as_ref() else {
            return Err(GroundwaterError::SingularSystem);
        };

        self.scratch
            .work_lu
            .factor_into(sym, &self.scratch.sparse_mat, &mut self.scratch.lu_scratch)
            .map_err(|_| GroundwaterError::SingularSystem)?;
        self.scratch
            .work_lu
            .solve_into(
                &self.scratch.rhs,
                &mut self.scratch.next_head,
                &mut self.scratch.lu_scratch,
            )
            .map_err(|_| GroundwaterError::SingularSystem)?;

        if is_confined {
            self.cached_lu_valid = true;
            self.cached_lu_s_coeff = s_coeff;
            self.k_dirty = false;
        } else {
            self.cached_lu_valid = false;
        }
        Ok(())
    }
}

/// Harmonic mean of two non-negative scalars (`0.0` if either is `<= 0.0`).
#[inline]
pub fn harmonic_mean(a: f64, b: f64) -> f64 {
    if a <= 0.0 || b <= 0.0 {
        0.0
    } else {
        2.0 * a * b / (a + b)
    }
}
