//! Public state and reusable scratch storage for [`super::Fluid`].

use alloc::vec;
use alloc::vec::Vec;

use crate::grid::Grid;
use crate::poisson::SolveStats;

/// What an observer can read: the fields and how the last step went.
#[derive(Debug, Clone, PartialEq)]
pub struct FluidState {
    /// Velocity on the faces, m/s: `u[0]` along x, `u[1]` along y,
    /// `u[2]` along z (see [`crate::grid`] for the layout).
    pub u: [Vec<f64>; 3],
    /// Smoke density per cell.
    pub smoke: Vec<f64>,
    /// Temperature per cell, °C.
    pub temperature: Vec<f64>,
    /// `φ = p·dt/ρ` per cell from the last projection (m²/s), kept to
    /// warm-start the next solve.
    pub pressure: Vec<f64>,
    /// Simulated time, seconds.
    pub time: f64,
    /// Steps taken.
    pub steps: u64,
    /// How the last pressure solve went.
    pub last_solve: SolveStats,
}

/// Reusable scratch buffers for stable fluid simulation steps so they allocate
/// zero heap memory.
#[derive(Debug, Clone, Default)]
pub struct FluidScratch {
    /// Velocity from the start of the step for advection backtracing.
    pub old_u: [Vec<f64>; 3],
    /// Velocity buffer for advection.
    pub moved_u: Vec<f64>,
    /// Backward-trace buffer for MacCormack advection (faces or cells).
    pub maccormack_bwd: Vec<f64>,
    /// Smoke advection buffer.
    pub smoke: Vec<f64>,
    /// Temperature advection buffer.
    pub temperature: Vec<f64>,
    /// Cell-centred velocity for vorticity confinement.
    pub uc: Vec<[f64; 3]>,
    /// Vorticity vector field.
    pub omega: Vec<[f64; 3]>,
    /// Vorticity magnitude.
    pub mag: Vec<f64>,
    /// Vorticity confinement force.
    pub force: Vec<[f64; 3]>,
    /// Reusable cell index buffer for emitter/injection footprints.
    pub emitter_cells: Vec<usize>,
}

impl FluidScratch {
    /// Allocates reusable scratch storage sized for `grid`.
    pub fn new(grid: &Grid) -> Self {
        let cells = grid.cell_count();
        let max_faces = (0..3).map(|a| grid.face_kinds(a).len()).max().unwrap_or(0);
        Self {
            old_u: [
                vec![0.0; grid.face_dims(0).iter().product()],
                vec![0.0; grid.face_dims(1).iter().product()],
                vec![0.0; grid.face_dims(2).iter().product()],
            ],
            moved_u: vec![0.0; max_faces],
            maccormack_bwd: vec![0.0; max_faces],
            smoke: vec![0.0; cells],
            temperature: vec![0.0; cells],
            uc: vec![[0.0; 3]; cells],
            omega: vec![[0.0; 3]; cells],
            mag: vec![0.0; cells],
            force: vec![[0.0; 3]; cells],
            emitter_cells: Vec::with_capacity(cells.min(64)),
        }
    }
}

impl PartialEq for FluidScratch {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}
