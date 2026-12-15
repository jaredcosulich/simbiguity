#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-terrain
//!
//! Landscapes carved by water: tectonic uplift, Braun–Willett implicit
//! stream-power river incision, Priority-Flood lakes, D8 and multiple-flow-
//! direction drainage accumulation, hillslope diffusion, talus slumping,
//! layered bedrock from `simbiguity-materials`, and shallow-water virtual-pipe
//! storm gullies.
//!
//! # Quickstart
//!
//! See `examples/terrain_quickstart.rs` for the full stepped `LandscapeSim`
//! Priority-Flood and D8 drainage conservation example
//! (`cargo run -p simbiguity-terrain --example terrain_quickstart`).
//!
//! ```
//! use simbiguity_core::Simulation;
//! use simbiguity_terrain::{
//!     boundary_outlet_sum, count_pits, FlowWorkspace, LandscapePreset, LandscapeSim,
//! };
//!
//! let sim = LandscapeSim::preset(LandscapePreset::Plateau, 16, 42).unwrap();
//! let st = sim.state();
//! let mut ws = FlowWorkspace::new(st.width, st.height);
//! ws.route_d8(&st.heights);
//! assert_eq!(count_pits(st.width, st.height, &ws.filled), 0);
//! assert_eq!(boundary_outlet_sum(st.width, st.height, &ws.area_cells), 256.0);
//! ```
//!
//! The engine produces plain numbers only (`Heightfield`: elevations, drainage
//! areas, lake depth, storm water depth, suspended sediment, exposed rock layer
//! index per cell) and implements `simbiguity_core::Simulation` and `Snapshot`
//! so a program or demo can compose it with the clipmap renderer or weather on
//! one lockstep clock.
//!
//! `#![no_std]` with `alloc`; enable the `std` feature for `std::error::Error`.
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;

#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod error;
pub mod flow;
pub mod hillslope;
pub mod layers;
pub mod noise;
pub mod pipe;
mod presets;
mod priority_flood;
mod state;
pub mod stream_power;

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};

pub use error::TerrainError;
pub use flow::{
    boundary_outlet_sum, compute_mfd_accumulation, count_pits, priority_flood, FlowWorkspace,
};
pub use hillslope::{max_slope_angle, relax_talus, step_hillslope_diffusion, DiffusionBoundary};
pub use layers::{Layers, RockKind, RockLayer};
pub use pipe::{PipeState, StormParams};
pub use state::{
    EvolutionMode, Heightfield, LandscapeInput, LandscapeParams, LandscapePreset, SECONDS_PER_YEAR,
};
pub use stream_power::{measure_slope_area_exponent, step_stream_power, StreamPowerParams};

/// Complete landscape evolution simulation implementing [`Simulation`] and
/// [`Snapshot`].
#[derive(Debug, Clone)]
pub struct LandscapeSim {
    state: Heightfield,
    layers: Layers,
    params: LandscapeParams,
    uplift_field: Option<Vec<f64>>,
    flow: FlowWorkspace,
    pipe: PipeState,
    scratch: Vec<f64>,
    seed: u64,
    mfd_dirty: bool,
}

impl LandscapeSim {
    /// Creates a new noisy uplifted plateau landscape on a `width × height`
    /// grid with spacing `cell_size` metres from deterministic `seed`.
    pub fn new(
        width: usize,
        height: usize,
        cell_size: f64,
        seed: u64,
    ) -> Result<LandscapeSim, TerrainError> {
        let mut state = Heightfield::new(width, height, cell_size)?;
        let layers = Layers::uniform(RockKind::Sandstone);
        let mut rng = Rng::new(seed);

        // Flat noisy plateau (~80 m) sloping down to 0 m on perimeter outlets.
        let wf = (width - 1) as f64;
        let hf = (height - 1) as f64;
        for y in 0..height {
            for x in 0..width {
                let i = y * width + x;
                if x == 0 || y == 0 || x + 1 == width || y + 1 == height {
                    state.heights[i] = 0.0;
                } else {
                    let u = x as f64 / wf;
                    let v = y as f64 / hf;
                    let edge = u.min(1.0 - u).min(v).min(1.0 - v);
                    let ramp = (edge * 10.0).min(1.0);
                    let n_macro = noise::fbm_2d(u * 4.5, v * 4.5, 4, seed);
                    let jitter = rng.range(-0.4, 0.4);
                    state.heights[i] = (65.0 + 35.0 * n_macro + jitter) * ramp;
                }
            }
        }

        let mut sim = Self::from_parts(state, layers, LandscapeParams::default(), seed);
        sim.sync_flow_and_layers();
        Ok(sim)
    }

    /// Creates a landscape from explicit initial `heights`, rock `layers`, and
    /// `params`.
    pub fn from_heights(
        width: usize,
        height: usize,
        cell_size: f64,
        heights: Vec<f64>,
        layers: Layers,
        params: LandscapeParams,
        seed: u64,
    ) -> Result<LandscapeSim, TerrainError> {
        let mut state = Heightfield::new(width, height, cell_size)?;
        if heights.len() != state.len() {
            return Err(TerrainError::LengthMismatch);
        }
        state.heights = heights;
        let mut sim = Self::from_parts(state, layers, params, seed);
        sim.sync_flow_and_layers();
        Ok(sim)
    }

    /// Builds one of the four curated [`LandscapePreset`] scenarios on a square
    /// `size × size` grid.
    pub fn preset(
        preset: LandscapePreset,
        size: usize,
        seed: u64,
    ) -> Result<LandscapeSim, TerrainError> {
        presets::build_preset(preset, size, seed)
    }

    fn from_parts(
        state: Heightfield,
        layers: Layers,
        params: LandscapeParams,
        seed: u64,
    ) -> LandscapeSim {
        let n = state.len();
        let flow = FlowWorkspace::new(state.width, state.height);
        let pipe = PipeState::new(n);
        LandscapeSim {
            state,
            layers,
            params,
            uplift_field: None,
            flow,
            pipe,
            scratch: vec![0.0; n],
            seed,
            mfd_dirty: true,
        }
    }

    /// Current rock stratigraphy.
    pub fn layers(&self) -> &Layers {
        &self.layers
    }

    /// Mutable access to rock stratigraphy.
    pub fn layers_mut(&mut self) -> &mut Layers {
        &mut self.layers
    }

    /// Current simulation parameters.
    pub fn params(&self) -> &LandscapeParams {
        &self.params
    }

    /// Mutable access to simulation parameters.
    pub fn params_mut(&mut self) -> &mut LandscapeParams {
        &mut self.params
    }

    /// Read-only access to the latest D8 routing / Priority-Flood workspace.
    pub fn flow_workspace(&self) -> &FlowWorkspace {
        &self.flow
    }

    /// Deterministic seed used to build this landscape.
    pub fn seed(&self) -> u64 {
        self.seed
    }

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
            let _ = relax_talus(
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

    /// Runs `steps` geological steps of `dt_years` each, then refreshes
    /// observable flow, lake, and layer arrays in [`Heightfield`].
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
    /// and (optionally) MFD flow accumulation so every array on [`Heightfield`]
    /// reflects the latest `heights`.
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

impl Simulation for LandscapeSim {
    type State = Heightfield;
    type Input = LandscapeInput;

    fn step(&mut self, dt: Seconds) {
        let s = dt.get();
        if !s.is_finite() || s <= 0.0 {
            return;
        }
        match self.params.mode {
            EvolutionMode::Geological => {
                self.step_years(s * self.params.years_per_sim_second);
                self.sync_flow_and_layers();
            }
            EvolutionMode::Storm => {
                self.step_storm(s);
            }
        }
    }

    fn apply(&mut self, input: LandscapeInput) {
        match input {
            LandscapeInput::SetUpliftRate(u) if u.is_finite() => {
                self.params.stream_power.uplift_rate = u;
            }
            LandscapeInput::SetUpliftField(Some(field)) if field.len() == self.state.len() => {
                self.uplift_field = Some(field);
            }
            LandscapeInput::SetUpliftField(None) => {
                self.uplift_field = None;
            }
            LandscapeInput::SetDiffusivity(d) if d.is_finite() && d >= 0.0 => {
                self.params.diffusivity = d;
            }
            LandscapeInput::SetMode(mode) => {
                self.params.mode = mode;
            }
            LandscapeInput::SetRainRate(r) if r.is_finite() && r >= 0.0 => {
                self.params.storm.rain_rate = r;
            }
            LandscapeInput::SetErodibilityScale(k) if k.is_finite() && k >= 0.0 => {
                self.params.stream_power.erodibility_scale = k;
            }
            _ => {}
        }
    }

    fn state(&self) -> &Heightfield {
        &self.state
    }
}

impl Snapshot for LandscapeSim {
    type Snapshot = LandscapeSim;

    fn snapshot(&self) -> LandscapeSim {
        self.clone()
    }

    fn restore(&mut self, snapshot: &LandscapeSim) {
        *self = snapshot.clone();
    }
}
