//! Plain-data grid, sample, state, input, and snapshot types for [`crate::Wildfire`].

use alloc::collections::BinaryHeap;
use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::Vec3;

use crate::error::{check_finite, check_positive, WildfireError};
use crate::mtt::{CellBurnState, HeapEntry};
use crate::rothermel::FuelMoisture;

/// Plain-data elevation grid passed to [`crate::Wildfire::new`].
#[derive(Debug, Clone, PartialEq)]
pub struct TerrainGrid {
    /// Grid columns (`>= 2`).
    pub width: usize,
    /// Grid rows (`>= 2`).
    pub height: usize,
    /// Horizontal spacing between adjacent cell centres (m, `> 0`).
    pub cell_size_m: f64,
    /// Row-major surface elevations (`row * width + col`, m).
    pub heights: Vec<f64>,
}

impl TerrainGrid {
    /// Creates a validated terrain grid from caller-supplied elevation data.
    pub fn new(
        width: usize,
        height: usize,
        cell_size_m: f64,
        heights: Vec<f64>,
    ) -> Result<Self, WildfireError> {
        if width < 2 || height < 2 {
            return Err(WildfireError::InvalidDimensions { width, height });
        }
        check_positive("cell_size_m", cell_size_m)?;
        let expected = width.saturating_mul(height);
        if heights.len() != expected {
            return Err(WildfireError::SliceLengthMismatch {
                field: "heights",
                expected,
                actual: heights.len(),
            });
        }
        for &h in &heights {
            check_finite("height", h)?;
        }
        Ok(Self {
            width,
            height,
            cell_size_m,
            heights,
        })
    }

    /// Creates a flat (`0 m`) elevation grid of `width × height` cells.
    pub fn flat(width: usize, height: usize, cell_size_m: f64) -> Result<Self, WildfireError> {
        if width < 2 || height < 2 {
            return Err(WildfireError::InvalidDimensions { width, height });
        }
        check_positive("cell_size_m", cell_size_m)?;
        let expected = width.saturating_mul(height);
        Ok(Self {
            width,
            height,
            cell_size_m,
            heights: vec![0.0; expected],
        })
    }

    /// Creates a uniform tilted plane rising along `+X` at slope `tan_slope` (`rise / run`).
    pub fn tilted_x(
        width: usize,
        height: usize,
        cell_size_m: f64,
        tan_slope: f64,
    ) -> Result<Self, WildfireError> {
        if width < 2 || height < 2 {
            return Err(WildfireError::InvalidDimensions { width, height });
        }
        check_positive("cell_size_m", cell_size_m)?;
        check_finite("tan_slope", tan_slope)?;
        let mut heights = vec![0.0; width * height];
        for row in 0..height {
            for col in 0..width {
                heights[row * width + col] = (col as f64) * cell_size_m * tan_slope;
            }
        }
        Ok(Self {
            width,
            height,
            cell_size_m,
            heights,
        })
    }
}

/// Point-query sample returned by [`crate::Wildfire::burn_state_at`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BurnSample {
    /// Cell burn status (`Unburned`, `Burning`, or `Burned`).
    pub state: CellBurnState,
    /// Fuel model code at the queried cell (`0` = non-burnable / firebreak).
    pub fuel_code: u16,
    /// Fire arrival time in seconds (`None` if unburned and unreached).
    pub arrival_s: Option<f64>,
    /// Local head spread rate recorded when burning or evaluated at the cell (m/s).
    pub spread_rate_m_s: f64,
    /// Byram fireline intensity (kW/m, zero if unburned).
    pub intensity_kw_m: f64,
    /// Byram flame length (m, zero if unburned).
    pub flame_length_m: f64,
    /// Instantaneous surface heat release rate for `simbiguity-thermal` (kW/m²).
    pub heat_release_kw_m2: f64,
    /// Instantaneous smoke mass emission rate for `simbiguity-fluids` (kg/(m²·s)).
    pub smoke_rate_kg_m2_s: f64,
}

/// Active flaming-front cell reported by [`crate::Wildfire::front`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrontCell {
    /// Grid column index.
    pub col: usize,
    /// Grid row index.
    pub row: usize,
    /// World-space 3D position `(x, elevation, z)` in metres.
    pub position_m: Vec3,
    /// Head spread rate at this cell (m/s).
    pub spread_rate_m_s: f64,
    /// Byram fireline intensity at this cell (kW/m).
    pub intensity_kw_m: f64,
    /// Byram flame length at this cell (m).
    pub flame_length_m: f64,
}

/// Observable summary state of a [`crate::Wildfire`] returned by [`simbiguity_core::Simulation::state`].
#[derive(Debug, Clone, PartialEq)]
pub struct WildfireState {
    /// Elapsed simulation time (seconds).
    pub elapsed_s: f64,
    /// Number of currently active flaming cells.
    pub burning_cells: usize,
    /// Number of completely burned-out cells.
    pub burned_cells: usize,
    /// Total burned + burning area in square metres.
    pub affected_area_m2: f64,
    /// Peak head spread rate observed among active front cells (m/s).
    pub peak_spread_rate_m_s: f64,
    /// Peak Byram fireline intensity among active front cells (kW/m).
    pub peak_intensity_kw_m: f64,
    /// Peak Byram flame length among active front cells (m).
    pub peak_flame_length_m: f64,
    /// Cumulative number of wind-borne spot ignitions triggered.
    pub spot_ignitions: usize,
}

/// Inputs accepted by [`crate::Wildfire`] via [`simbiguity_core::Simulation::apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum WildfireInput {
    /// Ignites the fuel at world coordinates `(x_m, z_m)`.
    Ignite {
        /// East coordinate (m).
        x_m: f64,
        /// South coordinate (m).
        z_m: f64,
    },
    /// Sets a uniform horizontal midflame wind vector `(wind_x, wind_z)` (m/s).
    SetUniformWind {
        /// Eastward wind component (m/s).
        wind_x: f64,
        /// Southward wind component (m/s).
        wind_z: f64,
    },
    /// Sets uniform fuel moisture across the grid.
    SetUniformMoisture(FuelMoisture),
    /// Cuts a non-burnable mineral-earth firebreak segment between `(x0, z0)` and `(x1, z1)`.
    CutFirebreak {
        /// Segment start East coordinate (m).
        x0_m: f64,
        /// Segment start South coordinate (m).
        z0_m: f64,
        /// Segment end East coordinate (m).
        x1_m: f64,
        /// Segment end South coordinate (m).
        z1_m: f64,
        /// Half-width of cleared strip (m).
        half_width_m: f64,
    },
    /// Drops water/retardant in a circle, raising dead fuel moisture by `moisture_boost`.
    DropWater {
        /// Centre East coordinate (m).
        x_m: f64,
        /// Centre South coordinate (m).
        z_m: f64,
        /// Drop radius (m).
        radius_m: f64,
        /// Moisture fraction added to dead fuel classes (e.g. `0.40`).
        moisture_boost: f64,
    },
    /// Enables or disables wind-driven ember spotting.
    SetSpottingEnabled(bool),
}

/// Bit-exact save/restore snapshot of a [`crate::Wildfire`] simulation.
#[derive(Debug, Clone)]
pub struct WildfireSnapshot {
    pub(crate) fuel_codes: Vec<u16>,
    pub(crate) moisture: Vec<FuelMoisture>,
    pub(crate) wind_x: Vec<f64>,
    pub(crate) wind_z: Vec<f64>,
    pub(crate) burn_state: Vec<CellBurnState>,
    pub(crate) arrival_s: Vec<f64>,
    pub(crate) burnout_s: Vec<f64>,
    pub(crate) spread_rate_map: Vec<f64>,
    pub(crate) intensity_map: Vec<f64>,
    pub(crate) flame_length_map: Vec<f64>,
    pub(crate) heat_release_map: Vec<f64>,
    pub(crate) active_burning: Vec<usize>,
    pub(crate) frontier_touched: Vec<usize>,
    pub(crate) frontier: BinaryHeap<HeapEntry>,
    pub(crate) env_epoch: u32,
    pub(crate) spotting_enabled: bool,
    pub(crate) rng: Rng,
    pub(crate) state: WildfireState,
}
