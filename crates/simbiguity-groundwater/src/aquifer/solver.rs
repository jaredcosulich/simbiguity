//! Finite-volume Darcy linear-system assembly, steady/transient stepping,
//! sparse-LU solve, seepage-face active-set updates, and water-balance accounting.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::sparse::{SparseLu, SparseMatrix, SymbolicLu};

use crate::error::{check_positive, GroundwaterError};
use crate::springs::{SpringOutflow, WaterBalance};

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

        let well_rhs = self.collect_well_rhs();

        // Fast path for confined steady state without seepage surfaces:
        // reuse cached face conductances and skip Picard copies.
        if !has_surface && matches!(self.mode, AquiferMode::Confined { .. }) {
            let (cx, cy) = self.take_or_compute_confined_conductances();
            let next_head = self.solve_linear_system(&cx, &cy, &well_rhs, None)?;
            self.head = next_head;
            self.update_accounting(&cx, &cy, &well_rhs);
            self.cached_confined_c = Some((cx, cy));
            return Ok(());
        }

        for _spring_iter in 0..max_spring_iters {
            let mut prev_head = self.head.clone();
            let mut converged = false;
            let mut last_delta = 0.0;

            for picard in 0..max_picard_iters {
                let (cx, cy) = self.face_conductances(&self.head);
                let next_head = self.solve_linear_system(&cx, &cy, &well_rhs, None)?;

                last_delta = 0.0;
                for i in 0..n {
                    let d = (next_head[i] - prev_head[i]).abs();
                    if d > last_delta {
                        last_delta = d;
                    }
                }

                // Under-relax only if oscillating late in Picard iteration.
                let omega = if picard > 25 { 0.65 } else { 1.0 };
                for i in 0..n {
                    self.head[i] = (1.0 - omega) * prev_head[i] + omega * next_head[i];
                    prev_head[i] = self.head[i];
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

            let (cx, cy) = self.face_conductances(&self.head);
            let changed = if has_surface {
                self.update_spring_active_set(has_fixed, &cx, &cy, &well_rhs, None)
            } else {
                false
            };

            if !changed {
                self.update_accounting(&cx, &cy, &well_rhs);
                return Ok(());
            }
        }

        let (cx, cy) = self.face_conductances(&self.head);
        self.update_accounting(&cx, &cy, &well_rhs);
        Ok(())
    }

    fn take_or_compute_confined_conductances(&mut self) -> (Vec<f64>, Vec<f64>) {
        if !self.k_dirty {
            if let Some(pair) = self.cached_confined_c.take() {
                return pair;
            }
        }
        self.face_conductances(&self.head)
    }

    /// Advances the aquifer by one backward-Euler transient step of `dt_s` seconds.
    pub fn step_transient(&mut self, dt_s: f64) -> Result<(), GroundwaterError> {
        check_positive("dt_s", dt_s)?;
        let well_rhs = self.collect_well_rhs();

        let old_head = self.head.clone();
        let storage_coeff = self.storativity * self.dx * self.dy / dt_s;
        let has_surface = self.ground_surface.iter().any(Option::is_some);
        let max_iters = if has_surface { 8 } else { 1 };

        for _ in 0..max_iters {
            let (cx, cy) = self.face_conductances(&self.head);
            let next_head =
                self.solve_linear_system(&cx, &cy, &well_rhs, Some((storage_coeff, &old_head)))?;
            self.head = next_head;

            let changed = if has_surface {
                let (cx2, cy2) = self.face_conductances(&self.head);
                self.update_spring_active_set(
                    true,
                    &cx2,
                    &cy2,
                    &well_rhs,
                    Some((storage_coeff, &old_head)),
                )
            } else {
                false
            };
            if !changed {
                break;
            }
        }

        let (cx, cy) = self.face_conductances(&self.head);
        self.update_accounting(&cx, &cy, &well_rhs);
        Ok(())
    }

    fn collect_well_rhs(&self) -> Vec<f64> {
        let mut well_rhs = vec![0.0; self.cell_count()];
        for w in &self.wells {
            well_rhs[w.row * self.nx + w.col] += w.rate_m3_s;
        }
        well_rhs
    }

    fn activate_lowest_surface_spring(&mut self) {
        if let Some((min_idx, _)) = self
            .ground_surface
            .iter()
            .enumerate()
            .filter_map(|(i, z)| z.map(|zv| (i, zv)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
        {
            self.active_springs[min_idx] = true;
        }
    }

    fn update_spring_active_set(
        &mut self,
        has_fixed: bool,
        cx: &[f64],
        cy: &[f64],
        well_rhs: &[f64],
        transient: Option<(f64, &[f64])>,
    ) -> bool {
        let n = self.cell_count();
        let mut changed = false;
        for i in 0..n {
            if self.fixed_head[i].is_some() {
                self.active_springs[i] = false;
                continue;
            }
            let Some(z_surf) = self.ground_surface[i] else {
                self.active_springs[i] = false;
                continue;
            };
            if self.active_springs[i] {
                let storage_term =
                    transient.map_or(0.0, |(s_coeff, old_h)| s_coeff * (self.head[i] - old_h[i]));
                let out = self.cell_net_outflow(i, cx, cy, well_rhs) - storage_term;
                if out < -1e-15 {
                    self.active_springs[i] = false;
                    changed = true;
                }
            } else if self.head[i] > z_surf + 1e-9 {
                self.active_springs[i] = true;
                self.head[i] = z_surf;
                changed = true;
            }
        }
        if !has_fixed && !self.active_springs.iter().any(|&a| a) {
            self.activate_lowest_surface_spring();
        }
        changed
    }

    /// Computes horizontal (`cx`, length `(nx-1)*ny`) and vertical (`cy`, length `nx*(ny-1)`)
    /// face conductances ($\text{m}^2/\text{s}$).
    fn face_conductances(&self, heads: &[f64]) -> (Vec<f64>, Vec<f64>) {
        let nx = self.nx;
        let ny = self.ny;
        let mut cx = vec![0.0; (nx - 1) * ny];
        let mut cy = vec![0.0; nx * ny.saturating_sub(1)];

        let aspect_x = self.dy / self.dx;
        let aspect_y = self.dx / self.dy;

        match self.mode {
            AquiferMode::Confined { thickness_m } => {
                for r in 0..ny {
                    for c in 0..(nx - 1) {
                        let a = r * nx + c;
                        let b = a + 1;
                        let t_face = harmonic_mean(
                            self.conductivity[a] * thickness_m,
                            self.conductivity[b] * thickness_m,
                        );
                        cx[r * (nx - 1) + c] = t_face * aspect_x;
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
                        cy[r * nx + c] = t_face * aspect_y;
                    }
                }
            }
            AquiferMode::Unconfined => {
                // Harmonic-mean conductivity × arithmetic-mean saturated thickness:
                // reproduces exact Dupuit ∇·(½ K ∇h²) = -R in homogeneous media.
                for r in 0..ny {
                    for c in 0..(nx - 1) {
                        let a = r * nx + c;
                        let b = a + 1;
                        let k_face = harmonic_mean(self.conductivity[a], self.conductivity[b]);
                        let sat_a =
                            (heads[a] - self.base_elevation[a]).max(MIN_SATURATED_THICKNESS_M);
                        let sat_b =
                            (heads[b] - self.base_elevation[b]).max(MIN_SATURATED_THICKNESS_M);
                        cx[r * (nx - 1) + c] = k_face * 0.5 * (sat_a + sat_b) * aspect_x;
                    }
                }
                for r in 0..ny.saturating_sub(1) {
                    for c in 0..nx {
                        let a = r * nx + c;
                        let b = a + nx;
                        let k_face = harmonic_mean(self.conductivity[a], self.conductivity[b]);
                        let sat_a =
                            (heads[a] - self.base_elevation[a]).max(MIN_SATURATED_THICKNESS_M);
                        let sat_b =
                            (heads[b] - self.base_elevation[b]).max(MIN_SATURATED_THICKNESS_M);
                        cy[r * nx + c] = k_face * 0.5 * (sat_a + sat_b) * aspect_y;
                    }
                }
            }
        }
        (cx, cy)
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

    fn solve_linear_system(
        &mut self,
        cx: &[f64],
        cy: &[f64],
        well_rhs: &[f64],
        transient: Option<(f64, &[f64])>,
    ) -> Result<Vec<f64>, GroundwaterError> {
        if self.use_sparse_lu() {
            self.solve_with_sparse_lu(cx, cy, well_rhs, transient)
        } else {
            self.solve_with_mgcg(cx, cy, well_rhs, transient)
        }
    }

    fn solve_with_sparse_lu(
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

        let mut rhs = vec![0.0; n];
        for i in 0..n {
            if let Some(h_fix) = self.constrained_head(i) {
                rhs[i] = h_fix;
            } else {
                rhs[i] = self.recharge[i] * cell_area - well_rhs[i];
                if let Some((s_coeff, old_h)) = transient {
                    rhs[i] += s_coeff * old_h[i];
                }
            }
        }

        // Reuse cached steady confined factorization when K & constraints are unchanged.
        let mask_hash = self.constraint_mask_hash();
        let can_reuse = transient.is_none()
            && matches!(self.mode, AquiferMode::Confined { .. })
            && !self.k_dirty
            && self.cached_mask_hash == mask_hash
            && self.cached_lu.is_some();

        if can_reuse {
            let lu = self.cached_lu.as_ref().unwrap();
            return lu.solve(&rhs).map_err(|_| GroundwaterError::SingularSystem);
        }

        let mut mat = SparseMatrix::new(n, n);
        for r in 0..ny {
            for c in 0..nx {
                let i = r * nx + c;
                if self.constrained_head(i).is_some() {
                    mat.add(i, i, 1.0);
                    continue;
                }
                let mut diag = transient.map_or(0.0, |(s, _)| s);
                if c > 0 {
                    let g = cx[r * (nx - 1) + (c - 1)];
                    diag += g;
                    mat.add(i, i - 1, -g);
                }
                if c + 1 < nx {
                    let g = cx[r * (nx - 1) + c];
                    diag += g;
                    mat.add(i, i + 1, -g);
                }
                if r > 0 {
                    let g = cy[(r - 1) * nx + c];
                    diag += g;
                    mat.add(i, i - nx, -g);
                }
                if r + 1 < ny {
                    let g = cy[r * nx + c];
                    diag += g;
                    mat.add(i, i + nx, -g);
                }
                mat.add(i, i, diag);
            }
        }

        if transient.is_none() && matches!(self.mode, AquiferMode::Confined { .. }) {
            let sym = if self.cached_mask_hash == mask_hash {
                self.cached_sym
                    .take()
                    .unwrap_or_else(|| SymbolicLu::new(&mat))
            } else {
                SymbolicLu::new(&mat)
            };
            let lu = SparseLu::factor(&sym, &mat).map_err(|_| GroundwaterError::SingularSystem)?;
            let sol = lu
                .solve(&rhs)
                .map_err(|_| GroundwaterError::SingularSystem)?;
            self.cached_sym = Some(sym);
            self.cached_lu = Some(lu);
            self.cached_mask_hash = mask_hash;
            self.k_dirty = false;
            Ok(sol)
        } else {
            let sym = SymbolicLu::new(&mat);
            let lu = SparseLu::factor(&sym, &mat).map_err(|_| GroundwaterError::SingularSystem)?;
            lu.solve(&rhs).map_err(|_| GroundwaterError::SingularSystem)
        }
    }

    fn cell_net_outflow(&self, i: usize, cx: &[f64], cy: &[f64], well_rhs: &[f64]) -> f64 {
        let nx = self.nx;
        let ny = self.ny;
        let r = i / nx;
        let c = i % nx;
        let hi = self.head[i];
        let mut inflow_from_neighbors = 0.0;
        if c > 0 {
            inflow_from_neighbors += cx[r * (nx - 1) + (c - 1)] * (self.head[i - 1] - hi);
        }
        if c + 1 < nx {
            inflow_from_neighbors += cx[r * (nx - 1) + c] * (self.head[i + 1] - hi);
        }
        if r > 0 {
            inflow_from_neighbors += cy[(r - 1) * nx + c] * (self.head[i - nx] - hi);
        }
        if r + 1 < ny {
            inflow_from_neighbors += cy[r * nx + c] * (self.head[i + nx] - hi);
        }
        self.recharge[i] * self.dx * self.dy - well_rhs[i] + inflow_from_neighbors
    }

    fn update_accounting(&mut self, cx: &[f64], cy: &[f64], well_rhs: &[f64]) {
        let n = self.cell_count();
        let cell_area = self.dx * self.dy;
        let mut total_recharge = 0.0;
        let mut total_wells = 0.0;
        let mut total_springs = 0.0;
        let mut total_boundary = 0.0;

        self.spring_outflows.clear();
        for i in 0..n {
            total_recharge += self.recharge[i] * cell_area;
            total_wells += well_rhs[i];
            if self.fixed_head[i].is_some() {
                total_boundary += self.cell_net_outflow(i, cx, cy, well_rhs);
            } else if self.active_springs[i] {
                let q = self.cell_net_outflow(i, cx, cy, well_rhs);
                total_springs += q;
                if q > 0.0 {
                    self.spring_outflows.push(SpringOutflow {
                        col: i % self.nx,
                        row: i / self.nx,
                        elevation_m: self.ground_surface[i].unwrap_or(self.head[i]),
                        discharge_m3_s: q,
                    });
                }
            }
        }
        self.water_balance =
            WaterBalance::from_flows(total_recharge, total_springs, total_wells, total_boundary);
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
