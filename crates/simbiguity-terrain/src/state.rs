//! Observable heightfield state, parameter types, modes, and inputs for
//! [`crate::LandscapeSim`].

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{GridField2, ScalarField2};

use crate::error::TerrainError;
use crate::pipe::StormParams;
use crate::stream_power::StreamPowerParams;

/// Seconds in one Julian year (`365.25 * 86400`), used to convert SI `Seconds`
/// in `Simulation::step` to geological years.
pub const SECONDS_PER_YEAR: f64 = 31_557_600.0;

/// Time-scale mode of [`crate::LandscapeSim`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvolutionMode {
    /// Geological landscape evolution (`∂h/∂t = U − K·A^m·S^n + D·∇²h` plus
    /// talus slumping and Priority-Flood lakes), stepping in years.
    Geological,
    /// Short-duration cloudburst gully erosion by the Mei–Decaudin–Hu (2007)
    /// shallow-water virtual-pipe solver, stepping in seconds.
    Storm,
}

/// Built-in landscape presets demonstrating each geomorphological regime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LandscapePreset {
    /// Noisy uplifted plateau eroding into a branching river valley network.
    Plateau,
    /// Hard granite caprock over soft sandstone and soil forming flat-topped mesas.
    Mesa,
    /// Closed topographic basin whose lake fills, overflows its rim notch, and
    /// cuts an outlet gorge.
    LakeBasin,
    /// Bare tilted slope ready for shallow-water storm-mode gullies.
    StormSlope,
}

/// Simulation parameters controlling geological and storm evolution.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LandscapeParams {
    /// Stream-power parameters (`m`, `n`, `uplift_rate`, `erodibility_scale`).
    pub stream_power: StreamPowerParams,
    /// Linear hillslope diffusivity `D`, `m²/yr` (default `0.05`).
    pub diffusivity: f64,
    /// Whether mass-conserving talus slumping runs after each geological step.
    pub talus_enabled: bool,
    /// Talus relaxation fraction per pass (`0..=0.5`, default `0.35`).
    pub talus_rate: f64,
    /// Number of talus relaxation passes per geological step (default `2`).
    pub talus_iterations: usize,
    /// Active time-scale mode (`Geological` or `Storm`).
    pub mode: EvolutionMode,
    /// Shallow-water pipe parameters used in [`EvolutionMode::Storm`].
    pub storm: StormParams,
    /// Conversion factor from `Simulation::step(Seconds(dt))` to geological
    /// years when in [`EvolutionMode::Geological`]. Defaults to
    /// `1.0 / SECONDS_PER_YEAR` (pure SI seconds); callers stepping geological
    /// time via `Simulation::step` can raise this (or call [`crate::LandscapeSim::step_years`]).
    pub years_per_sim_second: f64,
}

impl Default for LandscapeParams {
    fn default() -> LandscapeParams {
        LandscapeParams {
            stream_power: StreamPowerParams::default(),
            diffusivity: 0.05,
            talus_enabled: true,
            talus_rate: 0.35,
            talus_iterations: 2,
            mode: EvolutionMode::Geological,
            storm: StormParams::default(),
            years_per_sim_second: 1.0 / SECONDS_PER_YEAR,
        }
    }
}

/// Per-cell observable state of a landscape heightfield.
///
/// Every array is stored in row-major order (`y * width + x`) of length
/// `width * height`.
#[derive(Debug, Clone, PartialEq)]
pub struct Heightfield {
    /// Grid columns (`>= 3`).
    pub width: usize,
    /// Grid rows (`>= 3`).
    pub height: usize,
    /// Horizontal distance between adjacent cell centres, metres.
    pub cell_size: f64,
    /// Bedrock + regolith surface elevation `h`, metres.
    pub heights: Vec<f64>,
    /// D8 contributing drainage area `A`, square metres (`m²`).
    pub flow_d8: Vec<f64>,
    /// Multiple-flow-direction contributing drainage area, square metres (`m²`),
    /// refreshed on demand via [`crate::LandscapeSim::refresh_masks`].
    pub flow_mfd: Vec<f64>,
    /// Standing lake depth from Priority-Flood depression filling, metres.
    pub lake_depth: Vec<f64>,
    /// Active surface water depth (lake depth in geological mode, or shallow-
    /// water runoff depth in storm mode), metres.
    pub water_depth: Vec<f64>,
    /// Suspended / mobile sediment thickness, metres.
    pub sediment: Vec<f64>,
    /// Exposed rock layer code per cell (`RockKind::code`).
    pub layer_index: Vec<u8>,
    /// Cumulative geological time elapsed, years.
    pub elapsed_years: f64,
    /// Cumulative storm-mode time elapsed, seconds.
    pub elapsed_storm_seconds: f64,
}

impl Heightfield {
    /// Creates a flat zero-elevation heightfield of `width × height` cells.
    pub fn new(width: usize, height: usize, cell_size: f64) -> Result<Heightfield, TerrainError> {
        if width < 3 || height < 3 {
            return Err(TerrainError::InvalidGridSize);
        }
        let n = width
            .checked_mul(height)
            .ok_or(TerrainError::InvalidGridSize)?;
        if !cell_size.is_finite() || cell_size <= 0.0 {
            return Err(TerrainError::InvalidParameter("cell_size"));
        }
        let cell_area = cell_size * cell_size;
        Ok(Heightfield {
            width,
            height,
            cell_size,
            heights: vec![0.0; n],
            flow_d8: vec![cell_area; n],
            flow_mfd: vec![cell_area; n],
            lake_depth: vec![0.0; n],
            water_depth: vec![0.0; n],
            sediment: vec![0.0; n],
            layer_index: vec![0; n],
            elapsed_years: 0.0,
            elapsed_storm_seconds: 0.0,
        })
    }

    /// Number of grid cells (`width * height`).
    #[inline]
    pub fn len(&self) -> usize {
        self.heights.len()
    }

    /// Returns `true` if the heightfield has zero cells.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.heights.is_empty()
    }

    /// Reads elevation at `(x, y)` clamped to the grid bounds.
    #[inline]
    pub fn get(&self, x: usize, y: usize) -> f64 {
        let cx = x.min(self.width - 1);
        let cy = y.min(self.height - 1);
        self.heights[cy * self.width + cx]
    }

    /// Deterministic 64-bit FNV-1a hash of the exact IEEE-754 bit patterns of
    /// all cell elevations (`heights`), used to assert bit-identical native vs
    /// WASM reproducibility.
    pub fn height_hash(&self) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for &h in &self.heights {
            // Canonicalize -0.0 to +0.0 so both hash identically.
            let bits = if h == 0.0 { 0u64 } else { h.to_bits() };
            for byte in bits.to_le_bytes() {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        hash
    }

    /// Minimum and maximum bedrock elevations `(min_h, max_h)` in metres.
    pub fn elevation_range(&self) -> (f64, f64) {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for &h in &self.heights {
            if h < lo {
                lo = h;
            }
            if h > hi {
                hi = h;
            }
        }
        if lo.is_finite() && hi.is_finite() {
            (lo, hi)
        } else {
            (0.0, 0.0)
        }
    }

    /// Number of cells covered by standing lake water (`lake_depth > 0.05 m`).
    pub fn lake_cell_count(&self) -> usize {
        self.lake_depth.iter().filter(|&&d| d > 0.05).count()
    }

    /// Maximum D8 contributing drainage area in the grid, square metres.
    pub fn max_flow_area(&self) -> f64 {
        let mut m = 0.0f64;
        for &a in &self.flow_d8 {
            if a > m {
                m = a;
            }
        }
        m
    }
}

impl ScalarField2 for Heightfield {
    #[inline]
    fn sample(&self, x_m: f64, z_m: f64) -> f64 {
        match GridField2::new(self.width, self.height, self.cell_size, &self.heights) {
            Ok(grid) => grid.sample(x_m, z_m),
            Err(_) => 0.0,
        }
    }
}

/// Inputs accepted by [`crate::LandscapeSim`] through `Simulation::apply`.
#[derive(Debug, Clone, PartialEq)]
pub enum LandscapeInput {
    /// Sets the uniform tectonic uplift rate `U` (`m/yr`).
    SetUpliftRate(f64),
    /// Sets a per-cell tectonic uplift field (`m/yr`), or `None` to revert to
    /// uniform uplift.
    SetUpliftField(Option<Vec<f64>>),
    /// Sets hillslope diffusivity `D` (`m²/yr`).
    SetDiffusivity(f64),
    /// Switches between [`EvolutionMode::Geological`] and [`EvolutionMode::Storm`].
    SetMode(EvolutionMode),
    /// Sets storm rainfall intensity (`m/s`).
    SetRainRate(f64),
    /// Sets the stream-power erodibility multiplier.
    SetErodibilityScale(f64),
}

#[cfg(test)]
mod tests {
    use simbiguity_core::ScalarField2;

    use super::Heightfield;

    /// Verifies Heightfield implements ScalarField2 with exact cell-centre
    /// lookups and bilinear midpoint interpolation matching GridField2.
    #[test]
    fn heightfield_implements_scalar_field2() {
        let mut hf = Heightfield::new(3, 3, 10.0).expect("valid 3x3 heightfield");
        hf.heights = alloc::vec![
            10.0, 20.0, 30.0, // row 0
            30.0, 40.0, 50.0, // row 1
            50.0, 60.0, 70.0, // row 2
        ];
        assert_eq!(hf.sample(5.0, 5.0), 10.0);
        assert_eq!(hf.sample(15.0, 5.0), 20.0);
        assert_eq!(hf.sample(5.0, 15.0), 30.0);
        assert_eq!(hf.sample(15.0, 15.0), 40.0);
        assert_eq!(hf.sample(25.0, 25.0), 70.0);
        assert!((hf.sample(10.0, 10.0) - 25.0).abs() <= 1e-12);
        // Out-of-bounds clamps to edge cell centre.
        assert_eq!(hf.sample(-50.0, -50.0), 10.0);
        assert_eq!(hf.sample(500.0, 500.0), 70.0);
    }
}
