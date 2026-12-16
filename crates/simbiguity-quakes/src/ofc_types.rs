//! Configuration, state, and input types for [`crate::ofc::OfcFault`].

use alloc::vec::Vec;

use crate::error::{require_positive, require_range, QuakesError};
use crate::magnitude::QuakeEvent;

/// Boundary condition for stress redistribution at the edges of an [`crate::ofc::OfcFault`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfcBoundary {
    /// Stress redistributed beyond the grid edge is absorbed (standard SOC boundary).
    Open,
    /// Stress wraps toroidally across opposite edges (strictly conservative at `alpha = 0.25`).
    Periodic,
}

/// Configuration for an [`crate::ofc::OfcFault`] cellular fault simulator.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OfcConfig {
    /// Number of fault patches along the strike (`x`) axis (`>= 3`).
    pub width: usize,
    /// Number of fault patches along the dip (`y`) axis (`>= 3`).
    pub height: usize,
    /// Stress-transfer fraction per neighbour (`0.0 <= alpha <= 0.25`; `0.20` gives `b ≈ 1`).
    pub alpha: f64,
    /// Failure stress threshold `F_th` (`> 0`, typically `1.0`).
    pub threshold: f64,
    /// Uniform tectonic loading rate in stress units per second (`> 0`).
    pub loading_rate: f64,
    /// Edge boundary condition ([`OfcBoundary::Open`] or [`OfcBoundary::Periodic`]).
    pub boundary: OfcBoundary,
    /// Physical side length of one fault patch in kilometres (`> 0`).
    pub cell_size_km: f64,
    /// Depth of the fault plane in kilometres (`>= 0`).
    pub fault_depth_km: f64,
    /// Seismic moment in N·m released by one unit of toppled stress on one patch.
    pub moment_per_unit_slip_nm: f64,
    /// Maximum number of recent [`QuakeEvent`]s retained in the catalogue.
    pub max_catalog_events: usize,
    /// Safety cap on synchronous toppling waves per avalanche.
    pub max_relaxation_waves: usize,
}

impl Default for OfcConfig {
    fn default() -> Self {
        Self {
            width: 36,
            height: 36,
            alpha: 0.20,
            threshold: 1.0,
            loading_rate: 1.0,
            boundary: OfcBoundary::Open,
            cell_size_km: 1.5,
            fault_depth_km: 8.0,
            moment_per_unit_slip_nm: 1.0e15,
            max_catalog_events: 40_000,
            max_relaxation_waves: 50_000,
        }
    }
}

impl OfcConfig {
    /// Validates every configuration parameter.
    pub fn validate(&self) -> Result<(), QuakesError> {
        if self.width < 3 || self.height < 3 {
            return Err(QuakesError::InvalidGrid {
                reason: "OFC grid width and height must each be at least 3",
            });
        }
        require_range("alpha", self.alpha, 0.0, 0.25)?;
        require_positive("threshold", self.threshold)?;
        require_positive("loading_rate", self.loading_rate)?;
        require_positive("cell_size_km", self.cell_size_km)?;
        if !self.fault_depth_km.is_finite() || self.fault_depth_km < 0.0 {
            return Err(QuakesError::NegativeParameter {
                name: "fault_depth_km",
            });
        }
        require_positive("moment_per_unit_slip_nm", self.moment_per_unit_slip_nm)?;
        if self.max_relaxation_waves == 0 {
            return Err(QuakesError::InvalidGrid {
                reason: "max_relaxation_waves must be at least 1",
            });
        }
        Ok(())
    }
}

/// Observable state of an [`crate::ofc::OfcFault`] simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct OfcState {
    /// Grid width in cells.
    pub width: usize,
    /// Grid height in cells.
    pub height: usize,
    /// Elapsed simulation time in seconds (tectonic time units).
    pub time_s: f64,
    /// Row-major shear stress per patch (`stress[y * width + x]`).
    pub stress: Vec<f64>,
    /// Number of times each patch slipped during the most recent earthquake.
    pub last_rupture_counts: Vec<u32>,
    /// Total earthquakes triggered since initialization.
    pub total_events: u64,
    /// Cumulative tectonic stress added across all cells by driving.
    pub cumulative_drive_stress: f64,
    /// Catalogue of recorded [`QuakeEvent`]s.
    pub events: Vec<QuakeEvent>,
}

/// External inputs that can be applied to an [`crate::ofc::OfcFault`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OfcInput {
    /// Updates the neighbour stress-transfer fraction `alpha` in `[0.0, 0.25]`.
    SetAlpha(f64),
    /// Updates the uniform tectonic loading rate (`> 0`).
    SetLoadingRate(f64),
    /// Injects extra stress into a single patch `(x, y)` and immediately relaxes any avalanche.
    AddCellStress {
        /// Column index (`0..width`).
        x: usize,
        /// Row index (`0..height`).
        y: usize,
        /// Stress increment to add.
        delta: f64,
    },
    /// Jumps tectonic time directly to the next failure threshold and relaxes one earthquake.
    TriggerNextEvent,
    /// Clears the retained catalogue (e.g. after transient burn-in).
    ClearCatalog,
}
