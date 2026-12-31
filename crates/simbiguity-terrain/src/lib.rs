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

mod d8;
pub mod error;
pub mod flow;
pub mod hillslope;
pub mod layers;
mod mfd;
pub mod noise;
pub mod pipe;
mod presets;
mod priority_flood;
#[cfg(any(test, not(target_arch = "wasm32")))]
mod priority_flood_local;
#[cfg(any(test, not(target_arch = "wasm32")))]
mod priority_flood_region;
mod state;
mod step;
pub mod stream_power;
mod talus;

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
#[cfg(any(test, feature = "std"))]
pub use step::TerrainStageNanos;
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
