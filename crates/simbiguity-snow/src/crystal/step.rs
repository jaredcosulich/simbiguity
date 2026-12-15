//! Reiter (2005) and Gravner–Griffeath (2009) cellular automaton update steps
//! and morphological habit classification.

use super::lattice::{symmetric_sum6, OUT_OF_BOUNDS};
use super::types::{CrystalHabit, CrystalModel};
use super::Crystal;

impl Crystal {
    pub(super) fn step_reiter(&mut self, next_step_num: u32) {
        let n = self.lattice.coords.len();
        let alpha = self.alpha;
        let beta = self.beta;
        let gamma = self.gamma;

        // 1. Identify receptive cells (frozen or adjacent to a frozen cell).
        for i in 0..n {
            let mut rec = self.reiter_s[i] >= 1.0;
            if !rec {
                for &nb in &self.lattice.neighbors[i] {
                    if nb != OUT_OF_BOUNDS && self.reiter_s[nb as usize] >= 1.0 {
                        rec = true;
                        break;
                    }
                }
            }
            self.reiter_receptive[i] = rec;
        }

        // 2. Diffuse non-receptive vapor with exact 60°-invariant 6-neighbor sum,
        //    and add constant background `gamma` to receptive cells.
        let center_w = 1.0 - 0.5 * alpha;
        let nb_w = alpha / 12.0;

        for i in 0..n {
            let rec = self.reiter_receptive[i];
            let s_i = self.reiter_s[i];
            let u_next = if rec { s_i + gamma } else { 0.0 };
            let v_center = if rec { 0.0 } else { s_i };

            let nbs = self.lattice.neighbors[i];
            let mut v_nbs = [0.0; 6];
            for k in 0..6 {
                let nb = nbs[k];
                v_nbs[k] = if nb == OUT_OF_BOUNDS {
                    beta
                } else if self.reiter_receptive[nb as usize] {
                    0.0
                } else {
                    self.reiter_s[nb as usize]
                };
            }
            let v_sum = symmetric_sum6(v_nbs);
            let v_next = center_w * v_center + nb_w * v_sum;
            let s_next = (u_next + v_next).max(0.0);
            self.reiter_next[i] = s_next;

            if self.frozen_step[i] == 0 && s_next >= 1.0 {
                self.frozen_step[i] = next_step_num;
            }
        }

        core::mem::swap(&mut self.reiter_s, &mut self.reiter_next);
    }

    pub(super) fn step_gravner_griffeath(&mut self, next_step_num: u32) {
        self.gg_diffuse_vapor();
        self.gg_freeze_boundary();
        self.gg_attach_and_melt(next_step_num);
    }

    fn gg_diffuse_vapor(&mut self) {
        let n = self.lattice.coords.len();
        let rho = self.gg.rho;
        for i in 0..n {
            if self.gg_attached[i] {
                self.gg_vapor_next[i] = 0.0;
                continue;
            }
            let d_self = self.gg_vapor[i];
            let nbs = self.lattice.neighbors[i];
            let mut d_nbs = [0.0; 6];
            for k in 0..6 {
                let nb = nbs[k];
                d_nbs[k] = if nb == OUT_OF_BOUNDS {
                    rho
                } else if self.gg_attached[nb as usize] {
                    d_self
                } else {
                    self.gg_vapor[nb as usize]
                };
            }
            let d_sum = symmetric_sum6(d_nbs);
            self.gg_vapor_next[i] = ((d_self + d_sum) / 7.0).max(0.0);
        }
        core::mem::swap(&mut self.gg_vapor, &mut self.gg_vapor_next);
    }

    fn gg_freeze_boundary(&mut self) {
        let n = self.lattice.coords.len();
        let kappa = self.gg.kappa;
        for i in 0..n {
            if self.gg_attached[i] {
                continue;
            }
            let mut has_att = false;
            for &nb in &self.lattice.neighbors[i] {
                if nb != OUT_OF_BOUNDS && self.gg_attached[nb as usize] {
                    has_att = true;
                    break;
                }
            }
            if has_att {
                let d_i = self.gg_vapor[i];
                self.gg_crystal[i] += kappa * d_i;
                self.gg_boundary[i] += (1.0 - kappa) * d_i;
                self.gg_vapor[i] = 0.0;
            }
        }
    }

    fn gg_attach_and_melt(&mut self, next_step_num: u32) {
        let n = self.lattice.coords.len();
        let p = self.gg;

        for i in 0..n {
            if self.gg_attached[i] {
                self.gg_attached_next[i] = true;
                continue;
            }
            let mut n_att = 0u32;
            let mut d_nbs = [0.0; 6];
            let nbs = self.lattice.neighbors[i];
            for k in 0..6 {
                let nb = nbs[k];
                if nb == OUT_OF_BOUNDS {
                    d_nbs[k] = p.rho;
                } else if self.gg_attached[nb as usize] {
                    n_att += 1;
                    d_nbs[k] = 0.0;
                } else {
                    d_nbs[k] = self.gg_vapor[nb as usize];
                }
            }
            let b_i = self.gg_boundary[i];
            let attach = match n_att {
                0 => false,
                1 | 2 => b_i >= p.beta,
                3 => b_i >= 1.0 || (b_i >= p.alpha && symmetric_sum6(d_nbs) < p.theta),
                _ => true,
            };
            self.gg_attached_next[i] = attach;
        }

        for i in 0..n {
            if !self.gg_attached[i] && self.gg_attached_next[i] {
                self.gg_attached[i] = true;
                self.gg_crystal[i] += self.gg_boundary[i];
                self.gg_boundary[i] = 0.0;
                if self.frozen_step[i] == 0 {
                    self.frozen_step[i] = next_step_num;
                }
            }
        }

        for i in 0..n {
            if self.gg_attached[i] {
                continue;
            }
            let mut has_att = false;
            for &nb in &self.lattice.neighbors[i] {
                if nb != OUT_OF_BOUNDS && self.gg_attached[nb as usize] {
                    has_att = true;
                    break;
                }
            }
            if has_att {
                let b_i = self.gg_boundary[i];
                let c_i = self.gg_crystal[i];
                self.gg_vapor[i] += p.mu * b_i + p.gamma * c_i;
                self.gg_boundary[i] = b_i * (1.0 - p.mu);
                self.gg_crystal[i] = c_i * (1.0 - p.gamma);
            }
        }

        if p.sigma > 0.0 {
            for i in 0..n {
                if !self.gg_attached[i] {
                    let sign = if self.rng.chance(0.5) { 1.0 } else { -1.0 };
                    self.gg_vapor[i] = (self.gg_vapor[i] * (1.0 + sign * p.sigma)).max(0.0);
                }
            }
        }
    }

    pub(super) fn refresh_metrics(&mut self) {
        let mut frozen_cells = 0usize;
        let mut boundary_cells = 0usize;
        let mut tip_cells = 0usize;
        let mut max_radius = 0i32;

        for (i, &(q, r)) in self.lattice.coords.iter().enumerate() {
            let frozen = match self.model {
                CrystalModel::Reiter => self.reiter_s[i] >= 1.0,
                CrystalModel::GravnerGriffeath => self.gg_attached[i],
            };
            if frozen {
                frozen_cells += 1;
                let dist = q.abs().max(r.abs()).max((q + r).abs());
                if dist > max_radius {
                    max_radius = dist;
                }
                let mut fn_count = 0u32;
                for &nb in &self.lattice.neighbors[i] {
                    if nb != OUT_OF_BOUNDS {
                        let nb_frozen = match self.model {
                            CrystalModel::Reiter => self.reiter_s[nb as usize] >= 1.0,
                            CrystalModel::GravnerGriffeath => self.gg_attached[nb as usize],
                        };
                        if nb_frozen {
                            fn_count += 1;
                        }
                    }
                }
                if fn_count < 6 {
                    boundary_cells += 1;
                }
                if fn_count <= 2 {
                    tip_cells += 1;
                }
            }
        }

        let full_hex = (1 + 3 * max_radius * (max_radius + 1)) as f64;
        let denom = frozen_cells.max(1) as f64;
        self.state.frozen_cells = frozen_cells;
        self.state.max_radius = max_radius;
        self.state.fill_ratio = (frozen_cells as f64 / full_hex.max(1.0)).clamp(0.0, 1.0);
        self.boundary_ratio = boundary_cells as f64 / denom;
        self.tip_ratio = tip_cells as f64 / denom;
        self.state.habit = self.classify_habit();
    }

    pub(super) fn classify_habit(&self) -> CrystalHabit {
        if self.state.c_to_a_ratio >= 3.0 {
            return CrystalHabit::Needle;
        }
        if self.state.c_to_a_ratio >= 1.25 {
            return CrystalHabit::Column;
        }
        if self.state.max_radius >= 4
            && self.state.fill_ratio < 0.62
            && (self.boundary_ratio > 0.48 || self.tip_ratio > 0.04)
        {
            CrystalHabit::Dendrite
        } else {
            CrystalHabit::Plate
        }
    }
}
