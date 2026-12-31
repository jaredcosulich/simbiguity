//! Geological and storm stepping methods for [`LandscapeSim`], plus the
//! per-stage timing diagnostic [`TerrainStageNanos`].

use crate::hillslope::{self, step_hillslope_diffusion, DiffusionBoundary};
use crate::mfd::compute_mfd_accumulation;
use crate::state::EvolutionMode;
use crate::stream_power::{measure_slope_area_exponent, step_stream_power};
use crate::LandscapeSim;

/// Per-stage wall-clock durations (nanoseconds) for a single
/// [`LandscapeSim::step_years_timed`] call.
#[doc(hidden)]
#[cfg(any(test, feature = "std"))]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TerrainStageNanos {
    /// Raw D8 steepest-descent scan plus topological stack and area accumulation.
    pub routing: u64,
    /// Priority-Flood depression filling and local receiver updates.
    pub flood: u64,
    /// Implicit O(n) Braun–Willett stream-power incision and uplift.
    pub stream_power: u64,
    /// Linear hillslope diffusion (`step_hillslope_diffusion`).
    pub diffusion: u64,
    /// Mass-conserving talus relaxation sweeps.
    pub talus: u64,
}

impl LandscapeSim {
    /// Advances geological landscape evolution by `years` (one Braun–Willett
    /// implicit stream-power step + hillslope diffusion + optional talus
    /// slumping).
    ///
    /// Designed to perform zero heap allocations per call.
    pub fn step_years(&mut self, years: f64) {
        if !years.is_finite() || years <= 0.0 {
            return;
        }

        // 1. D8 steepest descent + Priority-Flood lakes + topological stack + area.
        self.flow.route_d8(&self.state.heights);

        // 2. Implicit O(n) Braun–Willett stream-power incision + uplift.
        step_stream_power(
            &mut self.state.heights,
            &mut self.state.layer_index,
            &self.flow,
            &self.layers,
            self.state.cell_size,
            &self.params.stream_power,
            self.uplift_field.as_deref(),
            years,
        );

        // 3. Linear hillslope diffusion ∂h/∂t = D·∇²h.
        if self.params.diffusivity > 0.0 {
            step_hillslope_diffusion(
                self.state.width,
                self.state.height,
                self.state.cell_size,
                self.params.diffusivity,
                years,
                DiffusionBoundary::FixedBaseLevel,
                &mut self.state.heights,
                &mut self.scratch,
            );
        }

        // 4. Mass-conserving talus relaxation toward rock angle of repose.
        if self.params.talus_enabled && self.params.talus_iterations > 0 {
            let _ = hillslope::relax_talus_sweeps(
                self.state.width,
                self.state.height,
                self.state.cell_size,
                &self.layers,
                self.params.talus_rate,
                self.params.talus_iterations,
                true,
                &mut self.state.heights,
                &mut self.scratch,
            );
        }

        self.state.elapsed_years += years;
        self.mfd_dirty = true;
    }

    /// Diagnostic twin of [`Self::step_years`] that performs the exact same
    /// geological step while recording per-stage wall-clock durations in
    /// nanoseconds.
    #[doc(hidden)]
    #[cfg(any(test, feature = "std"))]
    pub fn step_years_timed(&mut self, years: f64) -> TerrainStageNanos {
        if !years.is_finite() || years <= 0.0 {
            return TerrainStageNanos::default();
        }

        // 1. D8 steepest descent + Priority-Flood lakes + topological stack + area.
        let (routing, flood) = self.flow.route_d8_timed(&self.state.heights);

        // 2. Implicit O(n) Braun–Willett stream-power incision + uplift.
        let t_sp = std::time::Instant::now();
        step_stream_power(
            &mut self.state.heights,
            &mut self.state.layer_index,
            &self.flow,
            &self.layers,
            self.state.cell_size,
            &self.params.stream_power,
            self.uplift_field.as_deref(),
            years,
        );
        let stream_power = t_sp.elapsed().as_nanos() as u64;

        // 3. Linear hillslope diffusion ∂h/∂t = D·∇²h.
        let t_diff = std::time::Instant::now();
        if self.params.diffusivity > 0.0 {
            step_hillslope_diffusion(
                self.state.width,
                self.state.height,
                self.state.cell_size,
                self.params.diffusivity,
                years,
                DiffusionBoundary::FixedBaseLevel,
                &mut self.state.heights,
                &mut self.scratch,
            );
        }
        let diffusion = t_diff.elapsed().as_nanos() as u64;

        // 4. Mass-conserving talus relaxation toward rock angle of repose.
        let t_talus = std::time::Instant::now();
        if self.params.talus_enabled && self.params.talus_iterations > 0 {
            let _ = hillslope::relax_talus_sweeps(
                self.state.width,
                self.state.height,
                self.state.cell_size,
                &self.layers,
                self.params.talus_rate,
                self.params.talus_iterations,
                true,
                &mut self.state.heights,
                &mut self.scratch,
            );
        }
        let talus = t_talus.elapsed().as_nanos() as u64;

        self.state.elapsed_years += years;
        self.mfd_dirty = true;

        TerrainStageNanos {
            routing,
            flood,
            stream_power,
            diffusion,
            talus,
        }
    }

    /// Runs `steps` geological steps of `dt_years` each, then refreshes
    /// observable flow, lake, and layer arrays in [`crate::Heightfield`].
    pub fn erode_years(&mut self, total_years: f64, steps: usize) {
        if !total_years.is_finite() || total_years <= 0.0 || steps == 0 {
            return;
        }
        let dt = total_years / steps as f64;
        for _ in 0..steps {
            self.step_years(dt);
        }
        self.sync_flow_and_layers();
    }

    /// Advances the shallow-water virtual-pipe storm solver by `seconds` and
    /// updates surface water, sediment, and rock layer masks.
    pub fn step_storm(&mut self, seconds: f64) {
        if !seconds.is_finite() || seconds <= 0.0 {
            return;
        }
        self.pipe.step(
            self.state.width,
            self.state.height,
            self.state.cell_size,
            &self.params.storm,
            &self.layers,
            &mut self.state.heights,
            &mut self.state.water_depth,
            &mut self.state.sediment,
            &mut self.state.layer_index,
            seconds,
        );
        self.state.elapsed_storm_seconds += seconds;
        self.mfd_dirty = true;
    }

    /// Recomputes D8 routing, Priority-Flood lake depths, rock layer indices,
    /// and (optionally) MFD flow accumulation so every array on
    /// [`crate::Heightfield`] reflects the latest `heights`.
    pub fn sync_flow_and_layers(&mut self) {
        self.flow.route_d8(&self.state.heights);
        let cell_area = self.state.cell_size * self.state.cell_size;
        for i in 0..self.state.len() {
            self.state.flow_d8[i] = self.flow.area_cells[i] * cell_area;
            self.state.lake_depth[i] = self.flow.lake_depth[i];
            if self.params.mode == EvolutionMode::Geological {
                self.state.water_depth[i] = self.flow.lake_depth[i];
            }
            self.state.layer_index[i] = self.layers.at_elevation(self.state.heights[i]).0;
        }
        self.mfd_dirty = true;
    }

    /// Refreshes both D8/lake masks and the Multiple-Flow-Direction (`flow_mfd`)
    /// accumulation field used for smooth river-width masks in rendering.
    pub fn refresh_masks(&mut self) {
        self.sync_flow_and_layers();
        if self.mfd_dirty {
            compute_mfd_accumulation(
                self.state.width,
                self.state.height,
                &self.flow.filled,
                1.1,
                &mut self.state.flow_mfd,
            );
            let cell_area = self.state.cell_size * self.state.cell_size;
            for a in &mut self.state.flow_mfd {
                *a *= cell_area;
            }
            self.mfd_dirty = false;
        }
    }

    /// Measures the current fluvial slope–area scaling exponent (`S ∝ A^θ`).
    pub fn slope_area_exponent(&mut self, min_area_cells: f64) -> f64 {
        self.flow.route_d8(&self.state.heights);
        measure_slope_area_exponent(
            &self.state.heights,
            &self.flow,
            self.state.cell_size,
            min_area_cells,
        )
    }
}

#[cfg(test)]
mod tests {
    use simbiguity_core::Simulation;

    use crate::{LandscapePreset, LandscapeSim};

    use super::TerrainStageNanos;

    /// `step_years_timed` produces bit-identical heights to `step_years` across
    /// presets, ignores non-positive/NaN steps with zero timings, and records
    /// non-zero total stage time on valid geological steps.
    #[test]
    fn step_years_timed_matches_step_years_and_handles_invalid_dt() {
        for preset in [LandscapePreset::Plateau, LandscapePreset::LakeBasin] {
            let mut plain = LandscapeSim::preset(preset, 32, 42).unwrap();
            let mut timed = LandscapeSim::preset(preset, 32, 42).unwrap();

            assert_eq!(timed.step_years_timed(0.0), TerrainStageNanos::default());
            assert_eq!(timed.step_years_timed(-10.0), TerrainStageNanos::default());
            assert_eq!(
                timed.step_years_timed(f64::NAN),
                TerrainStageNanos::default()
            );

            let mut total_ns = 0u64;
            for _ in 0..3 {
                plain.step_years(1_000.0);
                let dt_ns = timed.step_years_timed(1_000.0);
                total_ns = total_ns
                    .saturating_add(dt_ns.routing)
                    .saturating_add(dt_ns.flood)
                    .saturating_add(dt_ns.stream_power)
                    .saturating_add(dt_ns.diffusion)
                    .saturating_add(dt_ns.talus);
            }

            assert_eq!(
                plain.state().height_hash(),
                timed.state().height_hash(),
                "step_years_timed must be bit-identical to step_years on {preset:?}"
            );
            assert_eq!(plain.state().elapsed_years, timed.state().elapsed_years);
            assert!(
                total_ns > 0,
                "timed geological steps must record positive duration"
            );
        }
    }
}
