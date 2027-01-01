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
        for (((m, sw), ss), ms) in self
            .state
            .moisture
            .iter_mut()
            .zip(self.state.surface_water.iter_mut())
            .zip(self.state.surface_solute.iter_mut())
            .zip(self.state.mobile_solute.iter_mut())
        {
            let surf_depth = *sw;
            if surf_depth > 0.0 && *m < theta_sat {
                let avail_theta = surf_depth / thickness;
                let room = theta_sat - *m;
                let take_theta = avail_theta.min(room);
                let frac = take_theta / avail_theta;
                let dm = *ss * frac;
                *sw = (surf_depth - take_theta * thickness).max(0.0);
                *ss = (*ss - dm).max(0.0);
                *m += take_theta;
                *ms += dm;
            }
        }
    }

    fn diffuse_and_advect(&mut self, dt: f64) {
        let n = self.state.moisture.len();
        let _ = self.scratch.snapshot_theta(&self.state.moisture);
        let model = DiffusivityModel::from_sorptivity(
            self.material.sorptivity,
            self.material.saturated_moisture,
        );
        step_diffusion(
            &mut self.state.moisture,
            self.state.width,
            self.state.height,
            self.state.cell_size,
            self.material.grain_anisotropy,
            model,
            self.boundary,
            dt,
            &mut self.scratch,
        );
        let adv = self.scratch.advect_slices_mut(n);
        advect_solute(
            &mut self.state.mobile_solute,
            adv.theta_buf,
            adv.flux_x,
            adv.flux_y,
            adv.out_sum,
            adv.old_mobile,
            self.state.width,
            self.state.height,
        );
    }

    fn evaporate_surface_beads(&mut self, flux_m_s: f64, dt: f64) {
        for ((sw, ss), st) in self
            .state
            .surface_water
            .iter_mut()
            .zip(self.state.surface_solute.iter_mut())
            .zip(self.state.stain.iter_mut())
        {
            let depth = *sw;
            if depth > 0.0 {
                let new_depth = depth - (flux_m_s * dt).min(depth);
                if new_depth <= 1e-12 {
                    *st += *ss;
                    *ss = 0.0;
                    *sw = 0.0;
                } else {
                    *sw = new_depth;
                }
            }
        }
    }

    fn evaporate_pores(&mut self, flux_m_s: f64, dt: f64) {
        let theta_sat = self.material.saturated_moisture;
        let base_rate = flux_m_s / self.material.thickness;
        let w = self.state.width;
        let h = self.state.height;
        let theta_snap = self.scratch.snapshot_theta(&self.state.moisture);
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
                let edge = perimeter_exposure(theta_snap, w, h, x, y, theta_sat);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::linear::SolverScratch;
    use crate::material::SheetMaterial;
    use crate::solver::Boundary;
    use simbiguity_math::Vec2;

    /// `Sheet::last_diffusion_stats` reports Newton and PCG iteration counts for
    /// 2D porous steps, zero PCG iterations for 1D Thomas, and zero for glass.
    #[test]
    fn last_diffusion_stats_reports_solver_iterations() {
        let mut paper = Sheet::from_catalog(11, 11, 1.6e-3, 0.12e-3, "paper").unwrap();
        let (pw, ph) = paper.physical_size();
        paper
            .drip_solute(Vec2::new(pw * 0.5, ph * 0.5), 6.0e-9, 1.0, 4.0e-3)
            .unwrap();
        paper.step_seconds(0.1);
        let stats_2d = paper.last_diffusion_stats();
        assert!(stats_2d.newton_iters >= 1);
        assert!(stats_2d.pcg_iters >= 1);

        let mat = SheetMaterial::porous(0.40, 0.1e-3, 0.35, 1.0e-3).unwrap();
        let mut col = Sheet::new(16, 1, 0.5e-3, mat)
            .unwrap()
            .with_boundary(Boundary::SaturatedLeft);
        col.step_seconds(0.5);
        let stats_1d = col.last_diffusion_stats();
        assert!(stats_1d.newton_iters >= 1);
        assert_eq!(stats_1d.pcg_iters, 0);

        let mut glass = Sheet::from_catalog(9, 9, 1.5e-3, 0.4e-3, "glass").unwrap();
        glass.step_seconds(0.1);
        assert_eq!(glass.last_diffusion_stats().newton_iters, 0);
        assert_eq!(glass.last_diffusion_stats().pcg_iters, 0);
    }

    /// `SolverScratch` ignores transient scratch contents in equality checks and
    /// resizes cleanly when `ensure_len` is called with a larger grid.
    #[test]
    fn solver_scratch_equality_ignores_transient_contents() {
        let mut a = SolverScratch::new(4);
        let mut b = SolverScratch::new(1);
        assert_eq!(a.snapshot_theta(&[0.5, 0.0, 0.0, 0.0])[0], 0.5);
        assert_eq!(a, b);
        let adv = b.advect_slices_mut(4);
        assert_eq!(adv.flux_x.len(), 4);
        assert_eq!(adv.flux_y.len(), 4);
        assert_eq!(adv.theta_buf.len(), 4);
        assert_eq!(adv.out_sum.len(), 4);
        assert_eq!(adv.old_mobile.len(), 4);
    }

    /// Prints per-phase wall timings (infiltrate, diffuse, solute advection,
    /// evaporation) and Newton/PCG iteration counts for a 37x37 paper sheet.
    #[test]
    #[ignore = "perf_breakdown"]
    fn moisture_sheet_phase_breakdown() {
        use std::time::Instant;
        let catalog_mat = simbiguity_materials::find("paper").unwrap();
        let mat = SheetMaterial::from_material(catalog_mat, 0.12e-3)
            .unwrap()
            .with_grain_anisotropy(3.2, 0.55)
            .unwrap();
        let mut sheet = Sheet::new(37, 37, 1.6e-3, mat)
            .unwrap()
            .with_air(crate::evaporation::AmbientAir::ROOM)
            .unwrap();
        let (pw, ph) = sheet.physical_size();
        sheet
            .drip_solute(Vec2::new(pw * 0.5, ph * 0.5), 6.0e-9, 2.0, 4.2e-3)
            .unwrap();
        for _ in 0..5 {
            sheet.step_seconds(0.1);
        }

        let iters = 200usize;
        let dt = 0.1;
        let mut t_infiltrate_ns = 0u128;
        let mut t_diffuse_ns = 0u128;
        let mut t_advect_ns = 0u128;
        let mut t_evap_ns = 0u128;
        let mut total_newton = 0usize;
        let mut total_pcg = 0usize;

        let model = DiffusivityModel::from_sorptivity(
            sheet.material.sorptivity,
            sheet.material.saturated_moisture,
        );
        let flux_m_s = evaporation_flux_m_per_s(sheet.air);
        let n = sheet.state.moisture.len();
        sheet.scratch.ensure_len(n);

        for _ in 0..iters {
            let t0 = Instant::now();
            sheet.infiltrate_surface();
            t_infiltrate_ns += t0.elapsed().as_nanos();

            let _ = sheet.scratch.snapshot_theta(&sheet.state.moisture);
            let t1 = Instant::now();
            step_diffusion(
                &mut sheet.state.moisture,
                sheet.state.width,
                sheet.state.height,
                sheet.state.cell_size,
                sheet.material.grain_anisotropy,
                model,
                sheet.boundary,
                dt,
                &mut sheet.scratch,
            );
            t_diffuse_ns += t1.elapsed().as_nanos();
            total_newton += sheet.scratch.last_stats.newton_iters;
            total_pcg += sheet.scratch.last_stats.pcg_iters;

            let t2 = Instant::now();
            let adv = sheet.scratch.advect_slices_mut(n);
            advect_solute(
                &mut sheet.state.mobile_solute,
                adv.theta_buf,
                adv.flux_x,
                adv.flux_y,
                adv.out_sum,
                adv.old_mobile,
                sheet.state.width,
                sheet.state.height,
            );
            t_advect_ns += t2.elapsed().as_nanos();

            let t3 = Instant::now();
            sheet.evaporate_surface_beads(flux_m_s, dt);
            sheet.evaporate_pores(flux_m_s, dt);
            t_evap_ns += t3.elapsed().as_nanos();
        }

        let scale = (iters as f64) * 1_000_000.0;
        std::eprintln!(
            "SHEET_PHASE_BREAKDOWN paper (37x37, dt=0.1s, {iters} steps): infiltrate={:.4}ms diffuse={:.4}ms advect={:.4}ms evap={:.4}ms | avg newton={:.2} avg pcg={:.2}",
            t_infiltrate_ns as f64 / scale,
            t_diffuse_ns as f64 / scale,
            t_advect_ns as f64 / scale,
            t_evap_ns as f64 / scale,
            total_newton as f64 / iters as f64,
            total_pcg as f64 / iters as f64,
        );
    }
}
