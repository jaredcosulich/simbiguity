//! Seepage-face active-set spring updates and water-balance accounting for [`super::Aquifer`].

use crate::springs::{SpringOutflow, WaterBalance};

use super::Aquifer;

impl Aquifer {
    pub(super) fn activate_lowest_surface_spring(&mut self) {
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

    pub(super) fn update_spring_active_set(
        &mut self,
        has_fixed: bool,
        transient: Option<f64>,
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
                let storage_term = transient.map_or(0.0, |s_coeff| {
                    s_coeff * (self.head[i] - self.scratch.prev_head[i])
                });
                let out = self.cell_net_outflow(i) - storage_term;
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

    pub(super) fn cell_net_outflow(&self, i: usize) -> f64 {
        let nx = self.nx;
        let ny = self.ny;
        let r = i / nx;
        let c = i % nx;
        let hi = self.head[i];
        let mut inflow_from_neighbors = 0.0;
        if c > 0 {
            inflow_from_neighbors +=
                self.scratch.cx[r * (nx - 1) + (c - 1)] * (self.head[i - 1] - hi);
        }
        if c + 1 < nx {
            inflow_from_neighbors += self.scratch.cx[r * (nx - 1) + c] * (self.head[i + 1] - hi);
        }
        if r > 0 {
            inflow_from_neighbors += self.scratch.cy[(r - 1) * nx + c] * (self.head[i - nx] - hi);
        }
        if r + 1 < ny {
            inflow_from_neighbors += self.scratch.cy[r * nx + c] * (self.head[i + nx] - hi);
        }
        self.recharge[i] * self.dx * self.dy - self.scratch.well_rhs[i] + inflow_from_neighbors
    }

    pub(super) fn update_accounting(&mut self) {
        let n = self.cell_count();
        let cell_area = self.dx * self.dy;
        let mut total_recharge = 0.0;
        let mut total_wells = 0.0;
        let mut total_springs = 0.0;
        let mut total_boundary = 0.0;

        self.spring_outflows.clear();
        for i in 0..n {
            total_recharge += self.recharge[i] * cell_area;
            total_wells += self.scratch.well_rhs[i];
            if self.fixed_head[i].is_some() {
                total_boundary += self.cell_net_outflow(i);
            } else if self.active_springs[i] {
                let q = self.cell_net_outflow(i);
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
