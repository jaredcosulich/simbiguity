//! Configuration, observable state, input commands, and snapshot types for [`super::Discharge`].

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::{float, Vec3};

use crate::error::LightningError;

/// 2D or 3D grid geometry for a [`super::Discharge`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridKind {
    /// Two-dimensional `width × height` grid (`y = 0` ground, `y = height - 1` cloud).
    Grid2d {
        /// Grid columns (`x`).
        width: usize,
        /// Grid rows (`y`, vertical up).
        height: usize,
    },
    /// Three-dimensional `width × height × depth` grid.
    Grid3d {
        /// Grid columns (`x`).
        width: usize,
        /// Grid height (`y`, vertical up).
        height: usize,
        /// Grid depth (`z`).
        depth: usize,
    },
}

/// Complete domain configuration for a [`super::Discharge`]: dimensions, scale, seed electrodes, and targets.
#[derive(Debug, Clone, PartialEq)]
pub struct GridConfig {
    /// 2D or 3D grid dimensions.
    pub kind: GridKind,
    /// Physical spacing between adjacent grid cells, in metres.
    pub cell_size: f64,
    /// Initial discharge seed cells held at `φ = 0`.
    pub seed_cells: Vec<[usize; 3]>,
    /// Grounded or counter-electrode target cells held at `φ = 1`.
    pub target_cells: Vec<[usize; 3]>,
    /// Optional non-growing cloud-base boundary cells held at `φ = 0`.
    pub cloud_cells: Vec<[usize; 3]>,
    /// Whether the discharge is radial (Lichtenberg figure) rather than top-down cloud-to-ground.
    pub radial: bool,
}

impl GridConfig {
    /// Builds a 2D cloud-to-ground domain with a cloud-base equipotential along
    /// `y = height - 1` (`φ = 0`), one leader seed at `(width / 2, height - 1)`,
    /// and grounded earth along `y = 0` (`φ = 1`).
    pub fn cloud_to_ground_2d(width: usize, height: usize, cell_size: f64) -> Self {
        let mut target_cells = Vec::with_capacity(width);
        let mut cloud_cells = Vec::with_capacity(width);
        let top_y = height.saturating_sub(1);
        for x in 0..width {
            target_cells.push([x, 0, 0]);
            cloud_cells.push([x, top_y, 0]);
        }
        Self {
            kind: GridKind::Grid2d { width, height },
            cell_size,
            seed_cells: vec![[width / 2, top_y, 0]],
            target_cells,
            cloud_cells,
            radial: false,
        }
    }

    /// Builds a 3D cloud-to-ground domain with a cloud-base equipotential across
    /// `y = height - 1` (`φ = 0`), one leader seed at `(width / 2, height - 1, depth / 2)`,
    /// and grounded earth across `y = 0` (`φ = 1`).
    pub fn cloud_to_ground_3d(width: usize, height: usize, depth: usize, cell_size: f64) -> Self {
        let mut target_cells = Vec::with_capacity(width * depth);
        let mut cloud_cells = Vec::with_capacity(width * depth);
        let top_y = height.saturating_sub(1);
        for z in 0..depth {
            for x in 0..width {
                target_cells.push([x, 0, z]);
                cloud_cells.push([x, top_y, z]);
            }
        }
        Self {
            kind: GridKind::Grid3d {
                width,
                height,
                depth,
            },
            cell_size,
            seed_cells: vec![[width / 2, top_y, depth / 2]],
            target_cells,
            cloud_cells,
            radial: false,
        }
    }

    /// Builds a 2D radial Lichtenberg-figure domain (`size × size`) with a single
    /// central electrode at `(size / 2, size / 2)` and a circular outer counter-electrode.
    pub fn radial_2d(size: usize, cell_size: f64) -> Self {
        let cx = size / 2;
        let cy = size / 2;
        let r_outer = (size.saturating_sub(3) as f64) * 0.5;
        let r2 = r_outer * r_outer;
        let mut target_cells = Vec::new();
        for y in 0..size {
            for x in 0..size {
                let dx = x as f64 - cx as f64;
                let dy = y as f64 - cy as f64;
                if dx * dx + dy * dy >= r2 || x == 0 || x + 1 == size || y == 0 || y + 1 == size {
                    target_cells.push([x, y, 0]);
                }
            }
        }
        Self {
            kind: GridKind::Grid2d {
                width: size,
                height: size,
            },
            cell_size,
            seed_cells: vec![[cx, cy, 0]],
            target_cells,
            cloud_cells: Vec::new(),
            radial: true,
        }
    }

    /// Replaces the initial leader seed cell(s).
    pub fn with_seeds(mut self, seeds: Vec<[usize; 3]>) -> Self {
        self.seed_cells = seeds;
        self
    }

    /// Adds a vertical grounded mast/rod from `y = 0` up to `top_y` (inclusive) at column `x`.
    pub fn add_grounded_column_2d(&mut self, x: usize, top_y: usize) {
        if let GridKind::Grid2d { width, height } = self.kind {
            if x >= width {
                return;
            }
            let max_y = top_y.min(height.saturating_sub(2));
            for y in 0..=max_y {
                self.target_cells.push([x, y, 0]);
            }
        }
    }

    /// Adds a grounded rectangular building or hill covering `x0..=x1`, `0..=top_y`.
    pub fn add_grounded_rect_2d(&mut self, x0: usize, x1: usize, top_y: usize) {
        if let GridKind::Grid2d { width, height } = self.kind {
            let max_x = x1.min(width.saturating_sub(1));
            let max_y = top_y.min(height.saturating_sub(2));
            for x in x0..=max_x {
                for y in 0..=max_y {
                    self.target_cells.push([x, y, 0]);
                }
            }
        }
    }

    /// Adds grounded terrain cells up to `heights[x]` (in metres) for each column `x`.
    pub fn add_terrain_2d(&mut self, heights_m: &[f64]) -> Result<(), LightningError> {
        let GridKind::Grid2d { width, height } = self.kind else {
            return Err(LightningError::TerrainLengthMismatch {
                expected: 0,
                actual: heights_m.len(),
            });
        };
        if heights_m.len() != width {
            return Err(LightningError::TerrainLengthMismatch {
                expected: width,
                actual: heights_m.len(),
            });
        }
        let inv = if self.cell_size > 0.0 {
            1.0 / self.cell_size
        } else {
            1.0
        };
        for (x, &h_m) in heights_m.iter().enumerate() {
            let top = (float::floor((h_m.max(0.0)) * inv) as usize).min(height.saturating_sub(2));
            for y in 0..=top {
                self.target_cells.push([x, y, 0]);
            }
        }
        Ok(())
    }

    /// Returns `(width, height, depth)` of the domain.
    pub fn dimensions(&self) -> (usize, usize, usize) {
        match self.kind {
            GridKind::Grid2d { width, height } => (width, height, 1),
            GridKind::Grid3d {
                width,
                height,
                depth,
            } => (width, height, depth),
        }
    }
}

/// One directed plasma segment in the discharge tree.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BranchSegment {
    /// Start point in world metres (`+Y` up).
    pub from: Vec3,
    /// End point in world metres (`+Y` up).
    pub to: Vec3,
    /// Parent grid cell `[x, y, z]`.
    pub from_cell: [usize; 3],
    /// Newly broken-down grid cell `[x, y, z]`.
    pub to_cell: [usize; 3],
    /// Normalised current weight in `(0, 1]` for glow intensity and stroke width.
    pub current: f64,
    /// Index of the parent segment in `Discharge::segments()`, or `None` for root stems.
    pub parent: Option<usize>,
    /// Growth step index at which this segment formed.
    pub step_index: usize,
    /// `true` once contact is made and this segment lies on the return-stroke main channel.
    pub is_main_channel: bool,
}

/// Observable state of a [`super::Discharge`] exposed through [`simbiguity_core::Simulation::state`].
#[derive(Debug, Clone, PartialEq)]
pub struct LightningState {
    /// Elapsed simulated time in seconds.
    pub time: f64,
    /// Number of stepped-leader breakdown steps performed.
    pub steps_grown: usize,
    /// Current branching exponent `η`.
    pub eta: f64,
    /// Whether the discharge has contacted a grounded target electrode.
    pub contacted: bool,
    /// Strike point in world metres once contacted.
    pub strike_point: Option<Vec3>,
    /// Target grid cell hit once contacted.
    pub strike_cell: Option<[usize; 3]>,
    /// Ordered branch segments forming the discharge tree.
    pub segments: Vec<BranchSegment>,
    /// Grid width in cells.
    pub width: usize,
    /// Grid height in cells.
    pub height: usize,
    /// Grid depth in cells (`1` for 2D).
    pub depth: usize,
    /// Physical spacing per cell in metres.
    pub cell_size: f64,
}

/// External input accepted by [`super::Discharge`] via [`simbiguity_core::Simulation::apply`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LightningInput {
    /// Updates the branching exponent `η` (ignored if negative or non-finite).
    SetEta(f64),
    /// Requests `n` immediate growth steps on the next `step` or immediately.
    GrowSteps(usize),
    /// Grows the discharge all the way to contact on the next `step`.
    GrowUntilContact,
    /// Resets the discharge back to its initial seed electrodes with a new RNG seed.
    ResetWithSeed(u64),
}
