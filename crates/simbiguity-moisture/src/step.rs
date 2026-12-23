//! Stepping logic and `Simulation` / `Snapshot` trait implementations for [`Sheet`].

use simbiguity_core::{Seconds, Simulation, Snapshot};

use crate::evaporation::{evaporation_flux_m_per_s, perimeter_exposure, surface_availability};
use crate::sheet::{MoistureInput, Sheet, SheetState};
use crate::solute::{advect_solute, precipitate_cell};
use crate::solver::{step_diffusion, DiffusivityModel};

impl Sheet {
    /// Advances the sheet by `dt` seconds (implicit capillary diffusion,
    /// upwind solute advection, surface-bead infiltration, and evaporation).
    #[inline(never)]
    pub fn step_seconds(&mut self, dt: f64) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        self.state.time_s += dt;
        if self.material.is_porous() {
            self.infiltrate_surface();
            self.diffuse_and_advect(dt);
        }
        if self.evaporation_enabled {
            let flux_m_s = evaporation_flux_m_per_s(self.air);
            if flux_m_s > 0.0 {
                self.evaporate_surface_beads(flux_m_s, dt);
                if self.material.is_porous() {
                    self.evaporate_pores(flux_m_s, dt);
                }
            }
        }
    }

    fn infiltrate_surface(&mut self) {
        let thickness = self.material.thickness;
        let theta_sat = self.material.saturated_moisture;
        for i in 0..self.state.moisture.len() {
            let surf_depth = self.state.surface_water[i];
            if surf_depth > 0.0 && self.state.moisture[i] < theta_sat {
                let avail_theta = surf_depth / thickness;
                let room = theta_sat - self.state.moisture[i];
                let take_theta = avail_theta.min(room);
                let frac = take_theta / avail_theta;
                let dm = self.state.surface_solute[i] * frac;
                self.state.surface_water[i] = (surf_depth - take_theta * thickness).max(0.0);
                self.state.surface_solute[i] = (self.state.surface_solute[i] - dm).max(0.0);
                self.state.moisture[i] += take_theta;
                self.state.mobile_solute[i] += dm;
            }
        }
    }

    fn diffuse_and_advect(&mut self, dt: f64) {
        let theta_before = self.state.moisture.clone();
        let model = DiffusivityModel::from_sorptivity(
            self.material.sorptivity,
            self.material.saturated_moisture,
        );
        let fluxes = step_diffusion(
            &mut self.state.moisture,
            self.state.width,
            self.state.height,
            self.state.cell_size,
            self.material.grain_anisotropy,
            model,
            self.boundary,
            dt,
        );
        advect_solute(
            &mut self.state.mobile_solute,
            &theta_before,
            &fluxes.flux_x,
            &fluxes.flux_y,
            self.state.width,
            self.state.height,
        );
    }

    fn evaporate_surface_beads(&mut self, flux_m_s: f64, dt: f64) {
        for i in 0..self.state.surface_water.len() {
            let depth = self.state.surface_water[i];
            if depth > 0.0 {
                let new_depth = depth - (flux_m_s * dt).min(depth);
                if new_depth <= 1e-12 {
                    self.state.stain[i] += self.state.surface_solute[i];
                    self.state.surface_solute[i] = 0.0;
                    self.state.surface_water[i] = 0.0;
                } else {
                    self.state.surface_water[i] = new_depth;
                }
            }
        }
    }

    fn evaporate_pores(&mut self, flux_m_s: f64, dt: f64) {
        let theta_sat = self.material.saturated_moisture;
        let base_rate = flux_m_s / self.material.thickness;
        let w = self.state.width;
        let h = self.state.height;
        let theta_snap = self.state.moisture.clone();
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                let i = row + x;
                let t = theta_snap[i];
                if t <= 1e-12 {
                    self.state.moisture[i] = 0.0;
                    precipitate_cell(
                        0.0,
                        &mut self.state.mobile_solute[i],
                        &mut self.state.stain[i],
                        self.jamming_concentration,
                    );
                    continue;
                }
                let sat = t / theta_sat;
                let edge = perimeter_exposure(&theta_snap, w, h, x, y, theta_sat);
                let avail = surface_availability(sat);
                let rate = base_rate * avail * (1.0 + self.edge_evaporation_boost * edge);
                let t_new = t - (rate * dt).min(t);
                self.state.moisture[i] = t_new;
                precipitate_cell(
                    t_new,
                    &mut self.state.mobile_solute[i],
                    &mut self.state.stain[i],
                    self.jamming_concentration,
                );
            }
        }
    }
}

impl Simulation for Sheet {
    type State = SheetState;
    type Input = MoistureInput;

    fn step(&mut self, dt: Seconds) {
        self.step_seconds(dt.get());
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            MoistureInput::WetAt { point, volume } => {
                let _ = self.wet_at(point, volume);
            }
            MoistureInput::DripSolute {
                point,
                volume,
                concentration,
                radius,
            } => {
                let _ = self.drip_solute(point, volume, concentration, radius);
            }
            MoistureInput::SetAir(air) => {
                let _ = self.set_air(air);
            }
            MoistureInput::SetEvaporation(enabled) => {
                self.set_evaporation(enabled);
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for Sheet {
    type Snapshot = Sheet;

    fn snapshot(&self) -> Self::Snapshot {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.clone();
    }
}
