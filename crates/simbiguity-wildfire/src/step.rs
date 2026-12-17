//! MTT frontier advancement, environment-epoch rebuild, and [`Simulation`] /
//! [`Snapshot`] trait implementations for [`Wildfire`].

use simbiguity_core::{Seconds, Simulation, Snapshot};

use crate::byram::{fireline_intensity_from_heat_per_area, flame_length};
use crate::mtt::{
    ensure_cell_cache, relax_neighbors, relax_neighbors_scalar, CellBurnState, CellSpreadCache,
    HeapEntry, STENCIL_48,
};
use crate::sim::Wildfire;
use crate::spotting::try_loft_ember;
use crate::types::{WildfireInput, WildfireSnapshot, WildfireState};

/// Minimum flaming residence duration (seconds) so thin fine grass remains
/// visibly active on the flaming front across interactive steps.
const MIN_BURNOUT_DURATION_S: f64 = 12.0;

impl Wildfire {
    pub(crate) fn activate_cell(&mut self, idx: usize, arrival_time: f64, cached: CellSpreadCache) {
        self.activate_cell_impl::<{ simbiguity_math::stencil::HAS_HW_SIMD }>(
            idx,
            arrival_time,
            cached,
        );
    }

    fn activate_cell_impl<const USE_SIMD: bool>(
        &mut self,
        idx: usize,
        arrival_time: f64,
        cached: CellSpreadCache,
    ) {
        self.burn_state[idx] = CellBurnState::Burning;
        self.arrival_s[idx] = arrival_time;
        let res = cached.result;
        let intensity = fireline_intensity_from_heat_per_area(
            res.heat_per_unit_area_kj_m2,
            res.spread_rate_m_s,
        )
        .unwrap_or(0.0);
        let fl = flame_length(intensity).unwrap_or(0.0);
        let crossing_s = if res.spread_rate_m_s > 1e-4 {
            (1.15 * self.cell_size_m / res.spread_rate_m_s).min(420.0)
        } else {
            MIN_BURNOUT_DURATION_S
        };
        let burnout = res
            .residence_time_s
            .max(crossing_s)
            .max(MIN_BURNOUT_DURATION_S);
        self.burnout_s[idx] = arrival_time + burnout;
        self.spread_rate_map[idx] = res.spread_rate_m_s;
        self.intensity_map[idx] = intensity;
        self.flame_length_map[idx] = fl;
        self.heat_release_map[idx] = res.reaction_intensity_kw_m2;
        self.active_burning.push(idx);

        let prev_len = self.frontier.len();
        if USE_SIMD {
            relax_neighbors(
                idx,
                arrival_time,
                self.width,
                self.height,
                self.cell_size_m,
                self.env_epoch,
                self.has_non_burnable,
                &self.heights,
                &self.fuel_codes,
                &self.moisture,
                &self.wind_x,
                &self.wind_z,
                &self.dh_dx,
                &self.dh_dz,
                &self.burn_state,
                &mut self.arrival_s,
                &mut self.cache,
                &mut self.frontier,
            );
        } else {
            relax_neighbors_scalar(
                idx,
                arrival_time,
                self.width,
                self.height,
                self.cell_size_m,
                self.env_epoch,
                &self.heights,
                &self.fuel_codes,
                &self.moisture,
                &self.wind_x,
                &self.wind_z,
                &self.dh_dx,
                &self.dh_dz,
                &self.burn_state,
                &mut self.arrival_s,
                &mut self.cache,
                &mut self.frontier,
            );
        }
        if self.frontier.len() > prev_len {
            self.record_touched_around(idx);
        }

        if self.spotting_enabled {
            if let Some((spot_idx, spot_time)) = try_loft_ember(
                idx,
                arrival_time,
                self.width,
                self.height,
                self.cell_size_m,
                self.env_epoch,
                &self.fuel_codes,
                &self.moisture,
                &self.wind_x,
                &self.wind_z,
                &self.dh_dx,
                &self.dh_dz,
                &self.burn_state,
                &mut self.cache,
                &mut self.rng,
            ) {
                if spot_time < self.arrival_s[spot_idx] {
                    if self.arrival_s[spot_idx].is_infinite() {
                        self.frontier_touched.push(spot_idx);
                    }
                    self.arrival_s[spot_idx] = spot_time;
                    self.frontier.push(HeapEntry {
                        arrival_s: spot_time,
                        cell: spot_idx,
                    });
                    self.state.spot_ignitions += 1;
                }
            }
        }
    }

    pub(crate) fn record_touched_around(&mut self, idx: usize) {
        let col = idx % self.width;
        let row = idx / self.width;
        for &(dx, dz) in &STENCIL_48 {
            let nc = col as i32 + dx;
            let nr = row as i32 + dz;
            if nc < 0 || nr < 0 || nc >= self.width as i32 || nr >= self.height as i32 {
                continue;
            }
            let nidx = (nr as usize) * self.width + (nc as usize);
            if self.burn_state[nidx] == CellBurnState::Unburned && self.arrival_s[nidx].is_finite()
            {
                self.frontier_touched.push(nidx);
            }
        }
    }

    /// Invalidates cached cell spread properties and rebuilds the MTT frontier
    /// from currently active burning cells in O(perimeter) time.
    pub(crate) fn invalidate_and_rebuild_frontier(&mut self) {
        self.env_epoch = self.env_epoch.wrapping_add(1);
        if self.env_epoch == 0 {
            self.env_epoch = 1;
            for entry in &mut self.cache {
                entry.epoch = 0;
            }
        }
        for idx in self.frontier_touched.drain(..) {
            if self.burn_state[idx] == CellBurnState::Unburned {
                self.arrival_s[idx] = f64::INFINITY;
            }
        }
        self.frontier.clear();

        let now = self.state.elapsed_s;
        let mut i = 0;
        while i < self.active_burning.len() {
            let idx = self.active_burning[i];
            let cached = ensure_cell_cache(
                idx,
                self.env_epoch,
                &self.fuel_codes,
                &self.moisture,
                &self.wind_x,
                &self.wind_z,
                &self.dh_dx,
                &self.dh_dz,
                &mut self.cache,
            );
            if self.fuel_codes[idx] == 0 || cached.result.spread_rate_m_s <= 0.0 {
                self.burn_state[idx] = CellBurnState::Burned;
                self.heat_release_map[idx] = 0.0;
                self.state.burned_cells += 1;
                self.active_burning.swap_remove(i);
            } else {
                let intensity = fireline_intensity_from_heat_per_area(
                    cached.result.heat_per_unit_area_kj_m2,
                    cached.result.spread_rate_m_s,
                )
                .unwrap_or(0.0);
                self.spread_rate_map[idx] = cached.result.spread_rate_m_s;
                self.intensity_map[idx] = intensity;
                self.flame_length_map[idx] = flame_length(intensity).unwrap_or(0.0);
                self.heat_release_map[idx] = cached.result.reaction_intensity_kw_m2;
                i += 1;
            }
        }

        let active_copy = self.active_burning.clone();
        for idx in active_copy {
            if simbiguity_math::stencil::HAS_HW_SIMD {
                relax_neighbors(
                    idx,
                    now,
                    self.width,
                    self.height,
                    self.cell_size_m,
                    self.env_epoch,
                    self.has_non_burnable,
                    &self.heights,
                    &self.fuel_codes,
                    &self.moisture,
                    &self.wind_x,
                    &self.wind_z,
                    &self.dh_dx,
                    &self.dh_dz,
                    &self.burn_state,
                    &mut self.arrival_s,
                    &mut self.cache,
                    &mut self.frontier,
                );
            } else {
                relax_neighbors_scalar(
                    idx,
                    now,
                    self.width,
                    self.height,
                    self.cell_size_m,
                    self.env_epoch,
                    &self.heights,
                    &self.fuel_codes,
                    &self.moisture,
                    &self.wind_x,
                    &self.wind_z,
                    &self.dh_dx,
                    &self.dh_dz,
                    &self.burn_state,
                    &mut self.arrival_s,
                    &mut self.cache,
                    &mut self.frontier,
                );
            }
            self.record_touched_around(idx);
        }
        self.refresh_summary();
    }

    pub(crate) fn refresh_summary(&mut self) {
        let mut peak_r = 0.0_f64;
        let mut peak_i = 0.0_f64;
        let mut peak_l = 0.0_f64;
        for &idx in &self.active_burning {
            let r = self.spread_rate_map[idx];
            let i = self.intensity_map[idx];
            let l = self.flame_length_map[idx];
            if r > peak_r {
                peak_r = r;
            }
            if i > peak_i {
                peak_i = i;
            }
            if l > peak_l {
                peak_l = l;
            }
        }
        let cell_area = self.cell_size_m * self.cell_size_m;
        self.state.burning_cells = self.active_burning.len();
        self.state.affected_area_m2 =
            ((self.state.burning_cells + self.state.burned_cells) as f64) * cell_area;
        self.state.peak_spread_rate_m_s = peak_r;
        self.state.peak_intensity_kw_m = peak_i;
        self.state.peak_flame_length_m = peak_l;
    }
    /// Scalar reference twin of [`Simulation::step`], bit-identical to the
    /// SIMD implementation for determinism tests and SIMD-vs-scalar benchmarks.
    pub fn step_scalar(&mut self, dt: Seconds) {
        self.step_impl::<false>(dt);
    }

    fn step_impl<const USE_SIMD: bool>(&mut self, dt: Seconds) {
        let dt_s = dt.get();
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return;
        }
        let target_time = self.state.elapsed_s + dt_s;

        while let Some(&top) = self.frontier.peek() {
            if top.arrival_s > target_time {
                break;
            }
            let Some(entry) = self.frontier.pop() else {
                break;
            };
            let idx = entry.cell;
            if self.burn_state[idx] != CellBurnState::Unburned {
                continue;
            }
            if entry.arrival_s.to_bits() != self.arrival_s[idx].to_bits() {
                continue;
            }
            if self.fuel_codes[idx] == 0 {
                continue;
            }
            let cached = ensure_cell_cache(
                idx,
                self.env_epoch,
                &self.fuel_codes,
                &self.moisture,
                &self.wind_x,
                &self.wind_z,
                &self.dh_dx,
                &self.dh_dz,
                &mut self.cache,
            );
            if cached.result.spread_rate_m_s <= 0.0 {
                continue;
            }
            self.activate_cell_impl::<USE_SIMD>(idx, entry.arrival_s, cached);
        }

        let mut i = 0;
        while i < self.active_burning.len() {
            let idx = self.active_burning[i];
            if target_time >= self.burnout_s[idx] {
                self.burn_state[idx] = CellBurnState::Burned;
                self.heat_release_map[idx] = 0.0;
                self.state.burned_cells += 1;
                self.active_burning.swap_remove(i);
            } else {
                i += 1;
            }
        }

        self.state.elapsed_s = target_time;
        self.refresh_summary();
    }
}

impl Simulation for Wildfire {
    type State = WildfireState;
    type Input = WildfireInput;

    fn step(&mut self, dt: Seconds) {
        self.step_impl::<{ simbiguity_math::stencil::HAS_HW_SIMD }>(dt);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            WildfireInput::Ignite { x_m, z_m } => {
                let _ = self.ignite(x_m, z_m);
            }
            WildfireInput::SetUniformWind { wind_x, wind_z } => {
                let _ = self.set_wind(wind_x, wind_z);
            }
            WildfireInput::SetUniformMoisture(moisture) => {
                let _ = self.set_moisture(moisture);
            }
            WildfireInput::CutFirebreak {
                x0_m,
                z0_m,
                x1_m,
                z1_m,
                half_width_m,
            } => {
                let _ = self.cut_firebreak_line(x0_m, z0_m, x1_m, z1_m, half_width_m);
            }
            WildfireInput::DropWater {
                x_m,
                z_m,
                radius_m,
                moisture_boost,
            } => {
                let _ = self.drop_water(x_m, z_m, radius_m, moisture_boost);
            }
            WildfireInput::SetSpottingEnabled(enabled) => {
                self.set_spotting_enabled(enabled);
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for Wildfire {
    type Snapshot = WildfireSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        WildfireSnapshot {
            fuel_codes: self.fuel_codes.clone(),
            moisture: self.moisture.clone(),
            wind_x: self.wind_x.clone(),
            wind_z: self.wind_z.clone(),
            burn_state: self.burn_state.clone(),
            arrival_s: self.arrival_s.clone(),
            burnout_s: self.burnout_s.clone(),
            spread_rate_map: self.spread_rate_map.clone(),
            intensity_map: self.intensity_map.clone(),
            flame_length_map: self.flame_length_map.clone(),
            heat_release_map: self.heat_release_map.clone(),
            active_burning: self.active_burning.clone(),
            frontier_touched: self.frontier_touched.clone(),
            frontier: self.frontier.clone(),
            env_epoch: self.env_epoch,
            spotting_enabled: self.spotting_enabled,
            rng: self.rng.clone(),
            state: self.state.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        self.fuel_codes.clone_from(&snapshot.fuel_codes);
        self.moisture.clone_from(&snapshot.moisture);
        self.wind_x.clone_from(&snapshot.wind_x);
        self.wind_z.clone_from(&snapshot.wind_z);
        self.burn_state.clone_from(&snapshot.burn_state);
        self.arrival_s.clone_from(&snapshot.arrival_s);
        self.burnout_s.clone_from(&snapshot.burnout_s);
        self.spread_rate_map.clone_from(&snapshot.spread_rate_map);
        self.intensity_map.clone_from(&snapshot.intensity_map);
        self.flame_length_map.clone_from(&snapshot.flame_length_map);
        self.heat_release_map.clone_from(&snapshot.heat_release_map);
        self.active_burning.clone_from(&snapshot.active_burning);
        self.frontier_touched.clone_from(&snapshot.frontier_touched);
        self.frontier = snapshot.frontier.clone();
        self.env_epoch = snapshot.env_epoch;
        self.has_non_burnable = self.fuel_codes.contains(&0);
        self.spotting_enabled = snapshot.spotting_enabled;
        self.rng = snapshot.rng.clone();
        self.state = snapshot.state.clone();
        for entry in &mut self.cache {
            entry.epoch = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use simbiguity_core::{Seconds, Simulation};

    use crate::{TerrainGrid, Wildfire};

    /// Verifies Wildfire::step_scalar matches Simulation::step bit-for-bit on
    /// both uniform interior terrain and sloped terrain with firebreaks.
    #[test]
    fn step_scalar_matches_step_bit_for_bit() {
        let w = 25;
        let h = 25;
        let mut heights = vec![0.0; w * h];
        for r in 0..h {
            for c in 0..w {
                heights[r * w + c] = 0.6 * c as f64 + 0.25 * r as f64;
            }
        }
        let mut sim_uniform = Wildfire::uniform(
            TerrainGrid::new(w, h, 4.0, heights.clone()).expect("grid"),
            1,
            11,
        )
        .expect("uniform");
        sim_uniform.set_wind(2.8, 0.7).expect("wind");
        sim_uniform.ignite_cell(10, 12).expect("ignite");
        let mut sim_uniform_scalar = sim_uniform.clone();

        let mut fuel = vec![1u16; w * h];
        for r in 5..20 {
            fuel[r * w + 15] = 0;
        }
        let mut sim_break = Wildfire::new(
            TerrainGrid::new(w, h, 4.0, heights).expect("grid"),
            &fuel,
            17,
        )
        .expect("firebreak");
        sim_break.set_wind(3.2, -0.4).expect("wind");
        sim_break.ignite_cell(8, 12).expect("ignite");
        let mut sim_break_scalar = sim_break.clone();

        for _ in 0..25 {
            sim_uniform.step(Seconds(1.0));
            sim_uniform_scalar.step_scalar(Seconds(1.0));
            sim_break.step(Seconds(1.0));
            sim_break_scalar.step_scalar(Seconds(1.0));
        }

        for (a, b) in [
            (&sim_uniform, &sim_uniform_scalar),
            (&sim_break, &sim_break_scalar),
        ] {
            assert_eq!(a.burn_states(), b.burn_states());
            for (&ta, &tb) in a.arrival_times().iter().zip(b.arrival_times().iter()) {
                assert_eq!(ta.to_bits(), tb.to_bits());
            }
            for (&ia, &ib) in a.intensity_map().iter().zip(b.intensity_map().iter()) {
                assert_eq!(ia.to_bits(), ib.to_bits());
            }
            for (&fa, &fb) in a.flame_length_map().iter().zip(b.flame_length_map().iter()) {
                assert_eq!(fa.to_bits(), fb.to_bits());
            }
        }
    }
}
