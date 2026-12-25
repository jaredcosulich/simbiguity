//! Dielectric breakdown growth steps, bond sampling, and return-stroke current weighting.

use alloc::vec;
use simbiguity_math::{float, Vec3};

use super::config::BranchSegment;
use super::helpers::{
    cell_to_world, enqueue_neighbours, flat_idx, unflatten_idx, CELL_DISCHARGE, CELL_TARGET,
};
use super::{Discharge, SolverStorage};

impl Discharge {
    /// Performs a single dielectric breakdown growth step.
    ///
    /// Returns `true` if a new breakdown cell was added, or `false` if contact was
    /// already made or no candidates remain.
    pub fn grow_step(&mut self) -> bool {
        if self.state.contacted || self.candidates.is_empty() {
            return false;
        }

        let w = self.state.width;
        let h = self.state.height;
        let d = self.state.depth;
        let eta = self.state.eta;

        // 1. Sample one perimeter candidate with probability proportional to |E|^η = φ^η
        let chosen_pos = self.pick_candidate_index(eta);
        let chosen_idx = self.candidates.swap_remove(chosen_pos);
        self.in_candidates[chosen_idx] = 0;

        let [cx, cy, cz] = unflatten_idx(chosen_idx, w, h);

        // 2. Connect to an adjacent discharge cell (preferring orthogonal neighbours)
        let (parent_cell, parent_seg) = self.pick_parent_discharge_cell(cx, cy, cz);

        // 3. Promote candidate to discharge (φ = 0)
        self.cell_kind[chosen_idx] = CELL_DISCHARGE;
        match &mut self.solver {
            SolverStorage::TwoD(g) => {
                let _ = g.set_fixed(cx, cy, 0.0);
            }
            SolverStorage::ThreeD(g) => {
                let _ = g.set_fixed(cx, cy, cz, 0.0);
            }
        }

        let seg_index = self.state.segments.len();
        self.cell_segment[chosen_idx] = seg_index;
        self.state.steps_grown += 1;
        self.active_min_x = self.active_min_x.min(cx);
        self.active_max_x = self.active_max_x.max(cx);
        self.active_min_y = self.active_min_y.min(cy);
        self.active_max_y = self.active_max_y.max(cy);

        let from = cell_to_world(parent_cell, self.state.cell_size);
        let to = cell_to_world([cx, cy, cz], self.state.cell_size);
        self.state.segments.push(BranchSegment {
            from,
            to,
            from_cell: parent_cell,
            to_cell: [cx, cy, cz],
            current: 0.25,
            parent: parent_seg,
            step_index: self.state.steps_grown,
            is_main_channel: false,
        });

        // 4. Check for contact with any adjacent target cell
        if let Some(target_cell) = self.find_adjacent_target(cx, cy, cz) {
            let target_world = cell_to_world(target_cell, self.state.cell_size);
            self.state.segments.push(BranchSegment {
                from: to,
                to: target_world,
                from_cell: [cx, cy, cz],
                to_cell: target_cell,
                current: 1.0,
                parent: Some(seg_index),
                step_index: self.state.steps_grown,
                is_main_channel: true,
            });
            self.state.contacted = true;
            self.state.strike_point = Some(target_world);
            self.state.strike_cell = Some(target_cell);
            self.recompute_current_weights();
            return true;
        }

        // 5. Enqueue new empty neighbours of the newly broken-down cell
        enqueue_neighbours(
            cx,
            cy,
            cz,
            w,
            h,
            d,
            &self.cell_kind,
            &mut self.bond_count,
            &mut self.in_candidates,
            &mut self.candidates,
        );

        // 6. Update Laplace potential around the new discharge cell (skip when η == 0
        // because every candidate has uniform weight |E|^0 = 1).
        if eta > 0.0 {
            self.relax_after_growth(cx, cy, cz);
        }

        true
    }

    /// Grows up to `max_steps` cells, stopping early on contact, and refreshes current weights.
    pub fn grow_steps(&mut self, max_steps: usize) -> usize {
        let mut count = 0usize;
        for _ in 0..max_steps {
            if !self.grow_step() {
                break;
            }
            count += 1;
        }
        if count > 0 && !self.state.contacted {
            self.recompute_current_weights();
        }
        count
    }

    /// Incrementally advances dielectric breakdown growth by up to `n` steps,
    /// reusing the warm-started Laplace potential field from prior steps.
    ///
    /// Repeated calls to `step_growth(n)` until `is_contacted()` produce the
    /// exact bit-identical segment tree, strike point, and potential field as
    /// [`Self::grow_until_contact`] for the same seed and grid configuration.
    pub fn step_growth(&mut self, n: usize) -> usize {
        self.grow_steps(n)
    }

    /// Grows the discharge until it contacts a grounded target cell (or exhausts all cells).
    ///
    /// Returns the world-space strike point in metres if contact occurred.
    pub fn grow_until_contact(&mut self) -> Option<Vec3> {
        let limit = self.cell_kind.len();
        for _ in 0..limit {
            if self.state.contacted || !self.grow_step() {
                break;
            }
        }
        if !self.state.contacted {
            self.recompute_current_weights();
        }
        self.state.strike_point
    }

    /// Recomputes per-segment current weights from the discharge tree topology.
    ///
    /// Main-channel segments (root-to-strike path) carry full return-stroke current (`1.0`);
    /// side branches scale with their subtree discharge size so secondary forks glow dimmer
    /// and taper naturally toward their tips.
    pub fn recompute_current_weights(&mut self) {
        let n = self.state.segments.len();
        if n == 0 {
            return;
        }

        // Count descendant segments (bottom-up because parent index < child index)
        let mut subtree = vec![1u32; n];
        for i in (0..n).rev() {
            if let Some(p) = self.state.segments[i].parent {
                if p < n {
                    subtree[p] = subtree[p].saturating_add(subtree[i]);
                }
            }
        }

        for seg in &mut self.state.segments {
            seg.is_main_channel = false;
        }

        if self.state.contacted {
            let mut cur = Some(n - 1);
            while let Some(idx) = cur {
                self.state.segments[idx].is_main_channel = true;
                cur = self.state.segments[idx].parent;
            }
        }

        let max_side = self
            .state
            .segments
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.is_main_channel)
            .map(|(i, _)| subtree[i])
            .max()
            .unwrap_or(1)
            .max(1) as f64;

        let max_all = subtree.iter().copied().max().unwrap_or(1).max(1) as f64;

        for (i, seg) in self.state.segments.iter_mut().enumerate() {
            if seg.is_main_channel {
                seg.current = 1.0;
            } else if self.state.contacted {
                let frac = float::sqrt(subtree[i] as f64 / max_side);
                seg.current = float::clamp_f64(0.10 + 0.42 * frac, 0.08, 0.55);
            } else {
                let frac = float::sqrt(subtree[i] as f64 / max_all);
                seg.current = float::clamp_f64(0.15 + 0.85 * frac, 0.15, 1.0);
            }
        }
    }

    fn pick_candidate_index(&mut self, eta: f64) -> usize {
        let n = self.candidates.len();
        if n <= 1 {
            return 0;
        }

        let potentials = match &self.solver {
            SolverStorage::TwoD(g) => g.potentials(),
            SolverStorage::ThreeD(g) => g.potentials(),
        };
        let bond_count = &self.bond_count;
        self.weight_scratch.resize(n, 0.0);
        let weights = &mut self.weight_scratch[..n];

        // Exact Niemeyer–Pietronero–Wiesmann (1984) bond probability:
        // each bond connecting a discharge cell to a candidate cell carries
        // weight |E|^η = φ^η, so a candidate touching `k` discharge neighbours
        // has total breakdown weight `k * φ^η`.
        let mut total = 0.0_f64;
        #[cfg(not(target_arch = "wasm32"))]
        let handled_eta3 = if eta == 3.0 {
            for (&idx, out) in self.candidates.iter().zip(weights.iter_mut()) {
                let p = potentials[idx];
                if p > 0.0 {
                    let k = f64::from(bond_count[idx].max(1));
                    total += k * (p * p * p);
                }
                *out = total;
            }
            true
        } else {
            false
        };
        #[cfg(target_arch = "wasm32")]
        let handled_eta3 = false;

        if !handled_eta3 {
            let mode = if eta == 0.0 {
                0u8
            } else if eta == 1.0 {
                1
            } else if eta == 2.0 {
                2
            } else if eta == 3.0 {
                3
            } else if eta == 4.0 {
                4
            } else {
                5
            };
            for (&idx, out) in self.candidates.iter().zip(weights.iter_mut()) {
                let k = f64::from(bond_count[idx].max(1));
                if mode == 0 {
                    total += k;
                } else {
                    let p = potentials[idx];
                    if p > 0.0 {
                        let pe = match mode {
                            1 => p,
                            2 => p * p,
                            3 => p * p * p,
                            4 => {
                                let p2 = p * p;
                                p2 * p2
                            }
                            _ => float::powf(p, eta),
                        };
                        total += k * pe;
                    }
                }
                *out = total;
            }
        }

        if total <= 0.0 || !total.is_finite() {
            return self.rng.range_u32(0, n as u32) as usize;
        }

        let r = self.rng.next_f64() * total;
        match self.weight_scratch.binary_search_by(|v| v.total_cmp(&r)) {
            Ok(i) | Err(i) => i.min(n - 1),
        }
    }

    fn pick_parent_discharge_cell(
        &mut self,
        cx: usize,
        cy: usize,
        cz: usize,
    ) -> ([usize; 3], Option<usize>) {
        let w = self.state.width;
        let h = self.state.height;
        let d = self.state.depth;

        let mut ortho = [[0usize; 3]; 6];
        let mut ortho_len = 0usize;

        if cx > 0 && self.cell_kind[flat_idx(cx - 1, cy, cz, w, h)] == CELL_DISCHARGE {
            ortho[ortho_len] = [cx - 1, cy, cz];
            ortho_len += 1;
        }
        if cx + 1 < w && self.cell_kind[flat_idx(cx + 1, cy, cz, w, h)] == CELL_DISCHARGE {
            ortho[ortho_len] = [cx + 1, cy, cz];
            ortho_len += 1;
        }
        if cy > 0 && self.cell_kind[flat_idx(cx, cy - 1, cz, w, h)] == CELL_DISCHARGE {
            ortho[ortho_len] = [cx, cy - 1, cz];
            ortho_len += 1;
        }
        if cy + 1 < h && self.cell_kind[flat_idx(cx, cy + 1, cz, w, h)] == CELL_DISCHARGE {
            ortho[ortho_len] = [cx, cy + 1, cz];
            ortho_len += 1;
        }
        if d > 1 {
            if cz > 0 && self.cell_kind[flat_idx(cx, cy, cz - 1, w, h)] == CELL_DISCHARGE {
                ortho[ortho_len] = [cx, cy, cz - 1];
                ortho_len += 1;
            }
            if cz + 1 < d && self.cell_kind[flat_idx(cx, cy, cz + 1, w, h)] == CELL_DISCHARGE {
                ortho[ortho_len] = [cx, cy, cz + 1];
                ortho_len += 1;
            }
        }

        if ortho_len > 0 {
            let pick = if ortho_len == 1 {
                0
            } else {
                self.rng.range_u32(0, ortho_len as u32) as usize
            };
            let cell = ortho[pick];
            let seg = self.cell_segment[flat_idx(cell[0], cell[1], cell[2], w, h)];
            let parent_seg = if seg == usize::MAX { None } else { Some(seg) };
            return (cell, parent_seg);
        }

        // Diagonal fallback in 2D
        let mut diag = [[0usize; 3]; 4];
        let mut diag_len = 0usize;
        for (dx, dy) in [(-1isize, -1isize), (1, -1), (-1, 1), (1, 1)] {
            let nx = cx as isize + dx;
            let ny = cy as isize + dy;
            if nx >= 0 && nx < w as isize && ny >= 0 && ny < h as isize {
                let ux = nx as usize;
                let uy = ny as usize;
                if self.cell_kind[flat_idx(ux, uy, cz, w, h)] == CELL_DISCHARGE {
                    diag[diag_len] = [ux, uy, cz];
                    diag_len += 1;
                }
            }
        }

        if diag_len > 0 {
            let pick = if diag_len == 1 {
                0
            } else {
                self.rng.range_u32(0, diag_len as u32) as usize
            };
            let cell = diag[pick];
            let seg = self.cell_segment[flat_idx(cell[0], cell[1], cell[2], w, h)];
            let parent_seg = if seg == usize::MAX { None } else { Some(seg) };
            return (cell, parent_seg);
        }

        ([cx, cy, cz], None)
    }

    fn find_adjacent_target(&self, cx: usize, cy: usize, cz: usize) -> Option<[usize; 3]> {
        let w = self.state.width;
        let h = self.state.height;
        let d = self.state.depth;

        // Prefer downward contact first so cloud-to-ground leaders strike cleanly onto tips
        if cy > 0 && self.cell_kind[flat_idx(cx, cy - 1, cz, w, h)] == CELL_TARGET {
            return Some([cx, cy - 1, cz]);
        }
        if cx > 0 && self.cell_kind[flat_idx(cx - 1, cy, cz, w, h)] == CELL_TARGET {
            return Some([cx - 1, cy, cz]);
        }
        if cx + 1 < w && self.cell_kind[flat_idx(cx + 1, cy, cz, w, h)] == CELL_TARGET {
            return Some([cx + 1, cy, cz]);
        }
        if cy + 1 < h && self.cell_kind[flat_idx(cx, cy + 1, cz, w, h)] == CELL_TARGET {
            return Some([cx, cy + 1, cz]);
        }
        if d > 1 {
            if cz > 0 && self.cell_kind[flat_idx(cx, cy, cz - 1, w, h)] == CELL_TARGET {
                return Some([cx, cy, cz - 1]);
            }
            if cz + 1 < d && self.cell_kind[flat_idx(cx, cy, cz + 1, w, h)] == CELL_TARGET {
                return Some([cx, cy, cz + 1]);
            }
        }
        None
    }

    fn relax_after_growth(&mut self, cx: usize, cy: usize, cz: usize) {
        let r = self.local_box_radius;
        let w = self.state.width;
        let h = self.state.height;
        let d = self.state.depth;
        let x0 = cx.saturating_sub(r);
        let y0 = cy.saturating_sub(r);
        let x1 = (cx + r + 1).min(w);
        let y1 = (cy + r + 1).min(h);

        match &mut self.solver {
            SolverStorage::TwoD(g) => {
                let is_large = self.cell_kind.len() >= 20_000;
                if is_large && !self.config.radial {
                    g.red_black_sor_box(x0, y0, x1, y1, 1.65, 1);
                    if self.state.steps_grown % 48 == 0 {
                        let pad = 12usize;
                        g.red_black_sor_box(
                            self.active_min_x.saturating_sub(pad),
                            self.active_min_y.saturating_sub(pad + 8),
                            (self.active_max_x + pad + 1).min(w),
                            (self.active_max_y + pad + 1).min(h),
                            1.70,
                            2,
                        );
                    }
                    if self.state.steps_grown % self.mg_refresh_interval == 0 {
                        g.multigrid_v_cycle();
                    }
                } else {
                    let sweeps = if self.config.radial { 12 } else { 5 };
                    let omega = if self.config.radial { 1.65 } else { 1.60 };
                    g.red_black_sor_box(x0, y0, x1, y1, omega, sweeps);
                    if self.state.steps_grown % self.mg_refresh_interval == 0 {
                        g.multigrid_v_cycle();
                        if self.config.radial {
                            g.red_black_sor_sweep(1.7);
                            g.red_black_sor_sweep(1.7);
                        }
                    }
                }
            }
            SolverStorage::ThreeD(g) => {
                let z0 = cz.saturating_sub(r);
                let z1 = (cz + r + 1).min(d);
                g.red_black_sor_box(x0, y0, z0, x1, y1, z1, 1.45, 5);
                if self.state.steps_grown % 12 == 0 {
                    let omega = g.optimal_sor_omega();
                    g.red_black_sor_sweep(omega);
                    g.red_black_sor_sweep(omega);
                }
            }
        }
    }
}
