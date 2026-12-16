//! Configuration, mode, solver selection, and snapshot types for [`super::Aquifer`].

use alloc::vec::Vec;

use crate::springs::{SpringOutflow, WaterBalance};
use crate::wells::Well;

/// Confined vs. unconfined aquifer formulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AquiferMode {
    /// Confined aquifer of uniform thickness `thickness_m` ($T = K \cdot b$).
    Confined {
        /// Saturated thickness $b$ (m).
        thickness_m: f64,
    },
    /// Unconfined water-table aquifer under the Dupuit–Forchheimer
    /// approximation ($T = K \cdot \max(h - z_{\text{base}}, b_{\min})$).
    Unconfined,
}

/// Linear solver selection for the 5-point Darcy system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SolverMethod {
    /// Direct `SparseLu` for `nx * ny <= 1024`; geometric multigrid-preconditioned
    /// CG for larger grids.
    #[default]
    Auto,
    /// Always use `simbiguity_math::sparse::{SparseMatrix, SymbolicLu, SparseLu}`.
    SparseLu,
    /// Always use geometric multigrid-preconditioned Conjugate Gradient.
    MultigridCg,
}

/// Configuration for constructing an [`super::Aquifer`].
#[derive(Debug, Clone, PartialEq)]
pub struct AquiferConfig {
    /// Number of grid columns (`>= 2`).
    pub nx: usize,
    /// Number of grid rows (`>= 1`).
    pub ny: usize,
    /// Cell width along `x` (m).
    pub dx: f64,
    /// Cell width along `y` (m).
    pub dy: f64,
    /// Confined or unconfined flow mode.
    pub mode: AquiferMode,
    /// Initial uniform hydraulic conductivity $K$ (m/s).
    pub conductivity_m_s: f64,
    /// Specific yield $S_y$ (unconfined) or storativity $S$ (confined), dimensionless.
    pub storativity: f64,
    /// Initial uniform hydraulic head (m).
    pub initial_head_m: f64,
    /// Base elevation $z_{\text{base}}$ (m) used by unconfined saturated thickness.
    pub base_elevation_m: f64,
    /// Linear solver preference.
    pub solver: SolverMethod,
}

impl AquiferConfig {
    /// Convenience constructor for a square-cell aquifer with sensible defaults.
    pub fn new(
        nx: usize,
        ny: usize,
        cell_size_m: f64,
        mode: AquiferMode,
        conductivity_m_s: f64,
    ) -> Self {
        Self {
            nx,
            ny,
            dx: cell_size_m,
            dy: cell_size_m,
            mode,
            conductivity_m_s,
            storativity: match mode {
                AquiferMode::Confined { .. } => 1e-4,
                AquiferMode::Unconfined => 0.15,
            },
            initial_head_m: 10.0,
            base_elevation_m: 0.0,
            solver: SolverMethod::Auto,
        }
    }
}

/// Serializable state snapshot of an [`super::Aquifer`] for deterministic save/restore.
#[derive(Debug, Clone, PartialEq)]
pub struct AquiferSnapshot {
    pub(super) nx: usize,
    pub(super) ny: usize,
    pub(super) dx: f64,
    pub(super) dy: f64,
    pub(super) mode: AquiferMode,
    pub(super) storativity: f64,
    pub(super) solver: SolverMethod,
    pub(super) conductivity: Vec<f64>,
    pub(super) base_elevation: Vec<f64>,
    pub(super) ground_surface: Vec<Option<f64>>,
    pub(super) fixed_head: Vec<Option<f64>>,
    pub(super) recharge: Vec<f64>,
    pub(super) wells: Vec<Well>,
    pub(super) head: Vec<f64>,
    pub(super) active_springs: Vec<bool>,
    pub(super) spring_outflows: Vec<SpringOutflow>,
    pub(super) water_balance: WaterBalance,
}
