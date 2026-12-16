//! 2D habitat grid geometry and per-cell ecological properties.

use crate::error::LifeError;

/// Dimensions and world-space placement of a 2D rectangular habitat grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HabitatGrid {
    /// Number of cells along the X axis (`>= 1`).
    pub nx: usize,
    /// Number of cells along the Z axis (`>= 1`).
    pub nz: usize,
    /// Width and depth of each square cell in world units (`> 0`).
    pub cell_size: f64,
    /// World X coordinate of the minimum corner of cell `(0, 0)`.
    pub origin_x: f64,
    /// World Z coordinate of the minimum corner of cell `(0, 0)`.
    pub origin_z: f64,
}

impl HabitatGrid {
    /// Creates a new `nx × nz` grid with square cells of edge `cell_size`,
    /// anchored at world origin `(0.0, 0.0)`.
    pub fn new(nx: usize, nz: usize, cell_size: f64) -> Result<Self, LifeError> {
        if nx == 0 {
            return Err(LifeError::InvalidParameter("nx"));
        }
        if nz == 0 {
            return Err(LifeError::InvalidParameter("nz"));
        }
        if !cell_size.is_finite() || cell_size <= 0.0 {
            return Err(LifeError::InvalidParameter("cell_size"));
        }
        if nx.checked_mul(nz).is_none() {
            return Err(LifeError::InvalidParameter("grid_size"));
        }
        Ok(Self {
            nx,
            nz,
            cell_size,
            origin_x: 0.0,
            origin_z: 0.0,
        })
    }

    /// Sets the world-space origin `(origin_x, origin_z)` of the grid.
    pub fn with_origin(mut self, origin_x: f64, origin_z: f64) -> Result<Self, LifeError> {
        if !origin_x.is_finite() || !origin_z.is_finite() {
            return Err(LifeError::InvalidParameter("origin"));
        }
        self.origin_x = origin_x;
        self.origin_z = origin_z;
        Ok(self)
    }

    /// Total number of cells (`nx * nz`).
    pub const fn len(&self) -> usize {
        self.nx * self.nz
    }

    /// Returns `true` if the grid has zero cells.
    pub const fn is_empty(&self) -> bool {
        self.nx == 0 || self.nz == 0
    }

    /// Area of a single grid cell (`cell_size²`).
    pub fn cell_area(&self) -> f64 {
        self.cell_size * self.cell_size
    }

    /// World-space extent along X (`nx * cell_size`).
    pub fn width(&self) -> f64 {
        (self.nx as f64) * self.cell_size
    }

    /// World-space extent along Z (`nz * cell_size`).
    pub fn depth(&self) -> f64 {
        (self.nz as f64) * self.cell_size
    }

    /// Flat row-major cell index for `(ix, iz)`, or `None` if out of bounds.
    pub fn index(&self, ix: usize, iz: usize) -> Option<usize> {
        if ix < self.nx && iz < self.nz {
            Some(iz * self.nx + ix)
        } else {
            None
        }
    }

    /// World-space center `(x, z)` of cell `(ix, iz)`.
    pub fn cell_center(&self, ix: usize, iz: usize) -> (f64, f64) {
        (
            self.origin_x + (ix as f64 + 0.5) * self.cell_size,
            self.origin_z + (iz as f64 + 0.5) * self.cell_size,
        )
    }

    /// Maps a world coordinate `(x, z)` to its enclosing cell `(ix, iz)`,
    /// returning `None` if outside the grid bounds or non-finite.
    pub fn world_to_cell(&self, x: f64, z: f64) -> Option<(usize, usize)> {
        if !x.is_finite() || !z.is_finite() {
            return None;
        }
        let fx = (x - self.origin_x) / self.cell_size;
        let fz = (z - self.origin_z) / self.cell_size;
        if fx < 0.0 || fz < 0.0 || fx >= self.nx as f64 || fz >= self.nz as f64 {
            return None;
        }
        let ix = (fx as usize).min(self.nx - 1);
        let iz = (fz as usize).min(self.nz - 1);
        Some((ix, iz))
    }
}

/// Plain-data ecological properties for a single cell of the habitat grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HabitatCell {
    /// Local carrying capacity / grazing quality `K >= 0` (also drives migration).
    pub carrying_capacity: f64,
    /// Movement resistance `>= 1.0` (`1.0` = open terrain, `f64::INFINITY` = impassable).
    pub movement_cost: f64,
}

impl HabitatCell {
    /// Creates a validated habitat cell with given carrying capacity and movement cost.
    pub fn new(carrying_capacity: f64, movement_cost: f64) -> Result<Self, LifeError> {
        if !carrying_capacity.is_finite() || carrying_capacity < 0.0 {
            return Err(LifeError::InvalidParameter("carrying_capacity"));
        }
        if movement_cost.is_nan() || movement_cost < 1.0 {
            return Err(LifeError::InvalidParameter("movement_cost"));
        }
        Ok(Self {
            carrying_capacity,
            movement_cost,
        })
    }

    /// Open terrain (`movement_cost = 1.0`) with carrying capacity `carrying_capacity`.
    pub const fn uniform(carrying_capacity: f64) -> Self {
        Self {
            carrying_capacity,
            movement_cost: 1.0,
        }
    }

    /// Impassable barrier cell (zero carrying capacity, infinite movement cost).
    pub const fn barrier() -> Self {
        Self {
            carrying_capacity: 0.0,
            movement_cost: f64::INFINITY,
        }
    }

    /// Returns `true` if this cell cannot be entered or inhabited.
    pub fn is_barrier(&self) -> bool {
        self.movement_cost.is_infinite()
    }

    pub(crate) fn validate(self) -> Result<Self, LifeError> {
        Self::new(self.carrying_capacity, self.movement_cost)
    }
}

/// Harmonic conductance across the shared face between two adjacent habitat cells.
pub(crate) fn face_conductance(a: HabitatCell, b: HabitatCell) -> f64 {
    if a.is_barrier() || b.is_barrier() {
        0.0
    } else {
        2.0 / (a.movement_cost + b.movement_cost)
    }
}
