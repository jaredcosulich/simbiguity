//! Reusable scratch storage for [`super::Liquid`] simulation steps.

use alloc::vec;
use alloc::vec::Vec;

use crate::grid::Grid;

use super::narrow_band::MotionScratch;

/// Reusable scratch buffers for FLIP/PIC liquid simulation steps so warmed-up
/// steps perform zero heap allocations.
#[derive(Debug, Clone, Default)]
pub struct FlipScratch {
    /// Working MAC face velocities (`u[0]`, `u[1]`, `u[2]`).
    pub u: [Vec<f64>; 3],
    /// Accumulated particle-to-grid transfer weights per face axis.
    pub weight: [Vec<f64>; 3],
    /// Pre-projection grid velocities saved for the FLIP delta update.
    pub saved: [Vec<f64>; 3],
    /// Face validity mask for velocity extrapolation (`max_faces`).
    pub valid: Vec<bool>,
    /// Next-layer validity mask for velocity extrapolation (`max_faces`).
    pub next: Vec<bool>,
    /// Extrapolation output scratch buffer (`max_faces`).
    pub out: Vec<f64>,
    /// Crowding density scratch per cell (`cells`).
    pub crowd: Vec<f64>,
    /// Divergence source scratch per cell (`cells`).
    pub sources: Vec<f64>,
    /// Ghost-fluid level set scratch per cell (`cells`).
    pub level: Vec<f64>,
    /// Particle-count scratch per cell for level set computation (`cells`).
    pub level_counts: Vec<usize>,
    /// Narrow-band motion, rebalancing, and culling scratch buffers.
    pub motion: MotionScratch,
}

impl FlipScratch {
    /// Allocates reusable scratch storage sized for `grid`.
    pub fn new(grid: &Grid, narrow_band: bool) -> Self {
        let cells = grid.cell_count();
        let max_faces = (0..3).map(|a| grid.face_kinds(a).len()).max().unwrap_or(0);
        let face_zeros = || {
            [
                vec![0.0; grid.face_dims(0).iter().product()],
                vec![0.0; grid.face_dims(1).iter().product()],
                vec![0.0; grid.face_dims(2).iter().product()],
            ]
        };
        Self {
            u: face_zeros(),
            weight: face_zeros(),
            saved: face_zeros(),
            valid: vec![false; max_faces],
            next: vec![false; max_faces],
            out: vec![0.0; max_faces],
            crowd: vec![0.0; cells],
            sources: vec![0.0; cells],
            level: vec![0.0; cells],
            level_counts: vec![0usize; cells],
            motion: if narrow_band {
                MotionScratch::new(cells)
            } else {
                MotionScratch::default()
            },
        }
    }
}

impl PartialEq for FlipScratch {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}
