//! Point queries, spatial integrals, refuge management, population releases,
//! and habitat updates on [`SpatialPopulations`].

use alloc::vec::Vec;

use simbiguity_math::{clamp_f64, Vec3};

use crate::error::LifeError;

use super::dynamics::SpeciesRole;
use super::habitat::HabitatCell;
use super::SpatialPopulations;

impl SpatialPopulations {
    /// Bilinear point query of `species` density at world position `(x, z)`.
    ///
    /// Returns `0.0` outside the grid or for an invalid species index.
    pub fn density_at(&self, x: f64, z: f64, species: usize) -> f64 {
        let Some(field) = self.state.densities.get(species) else {
            return 0.0;
        };
        if !x.is_finite() || !z.is_finite() {
            return 0.0;
        }
        let g = self.state.grid;
        let fx = (x - g.origin_x) / g.cell_size;
        let fz = (z - g.origin_z) / g.cell_size;
        if fx < 0.0 || fz < 0.0 || fx > g.nx as f64 || fz > g.nz as f64 {
            return 0.0;
        }
        let u = clamp_f64(fx - 0.5, 0.0, (g.nx - 1) as f64);
        let v = clamp_f64(fz - 0.5, 0.0, (g.nz - 1) as f64);
        let x0 = (u as usize).min(g.nx - 1);
        let z0 = (v as usize).min(g.nz - 1);
        let x1 = (x0 + 1).min(g.nx - 1);
        let z1 = (z0 + 1).min(g.nz - 1);
        let tx = u - x0 as f64;
        let tz = v - z0 as f64;

        let d00 = field[z0 * g.nx + x0];
        let d10 = field[z0 * g.nx + x1];
        let d01 = field[z1 * g.nx + x0];
        let d11 = field[z1 * g.nx + x1];
        let top = d00 + (d10 - d00) * tx;
        let bot = d01 + (d11 - d01) * tx;
        top + (bot - top) * tz
    }

    /// Convenience point query taking a 3D [`Vec3`] (samples horizontal `(x, z)`).
    pub fn density_at_vec3(&self, pos: Vec3, species: usize) -> f64 {
        self.density_at(pos.x, pos.z, species)
    }

    /// Total integrated population of `species` across the entire landscape
    /// (`∑ density[i] · cell_area`).
    pub fn total(&self, species: usize) -> f64 {
        let Some(field) = self.state.densities.get(species) else {
            return 0.0;
        };
        let sum: f64 = field.iter().copied().sum();
        sum * self.state.grid.cell_area()
    }

    /// Spatial mean density of `species` across all grid cells.
    pub fn mean_density(&self, species: usize) -> f64 {
        let Some(field) = self.state.densities.get(species) else {
            return 0.0;
        };
        if field.is_empty() {
            return 0.0;
        }
        field.iter().copied().sum::<f64>() / (field.len() as f64)
    }

    /// Integrated population of `species` inside a circular region centered at
    /// `(cx, cz)` with radius `radius` ("how many deer are in this valley").
    pub fn population_in_circle(&self, cx: f64, cz: f64, radius: f64, species: usize) -> f64 {
        let Some(field) = self.state.densities.get(species) else {
            return 0.0;
        };
        if !cx.is_finite() || !cz.is_finite() || !radius.is_finite() || radius <= 0.0 {
            return 0.0;
        }
        let g = self.state.grid;
        let r2 = radius * radius;
        let area = g.cell_area();
        let min_ix = (((cx - radius - g.origin_x) / g.cell_size).max(0.0) as usize).min(g.nx);
        let max_ix = ((((cx + radius - g.origin_x) / g.cell_size).max(0.0) as usize) + 1).min(g.nx);
        let min_iz = (((cz - radius - g.origin_z) / g.cell_size).max(0.0) as usize).min(g.nz);
        let max_iz = ((((cz + radius - g.origin_z) / g.cell_size).max(0.0) as usize) + 1).min(g.nz);

        let mut acc = 0.0;
        for iz in min_iz..max_iz {
            let wz = g.origin_z + (iz as f64 + 0.5) * g.cell_size;
            let dz = wz - cz;
            let row = iz * g.nx;
            for ix in min_ix..max_ix {
                let wx = g.origin_x + (ix as f64 + 0.5) * g.cell_size;
                let dx = wx - cx;
                if dx * dx + dz * dz <= r2 {
                    acc += field[row + ix];
                }
            }
        }
        acc * area
    }

    /// Marks the given `(ix, iz)` grid cells as predator-free prey refuges.
    ///
    /// Predators cannot diffuse or advect into refuge cells and cannot hunt
    /// inside them; any predators currently standing in newly marked refuge
    /// cells are cleared.
    pub fn add_refuge(&mut self, cells: &[(usize, usize)]) {
        let g = self.state.grid;
        let mut changed = false;
        for &(ix, iz) in cells {
            if let Some(idx) = g.index(ix, iz) {
                if !self.state.refuge[idx] {
                    self.state.refuge[idx] = true;
                    changed = true;
                }
                for (sp_idx, sp) in self.state.species.iter().enumerate() {
                    if sp.role != SpeciesRole::Prey {
                        self.state.densities[sp_idx][idx] = 0.0;
                    }
                }
            }
        }
        if changed {
            self.rebuild_faces();
        }
    }

    /// Removes refuge status from the given `(ix, iz)` cells.
    pub fn clear_refuge(&mut self, cells: &[(usize, usize)]) {
        let g = self.state.grid;
        let mut changed = false;
        for &(ix, iz) in cells {
            if let Some(idx) = g.index(ix, iz) {
                if self.state.refuge[idx] {
                    self.state.refuge[idx] = false;
                    changed = true;
                }
            }
        }
        if changed {
            self.rebuild_faces();
        }
    }

    /// Releases `n` individuals of `species` into the cell containing `(x, z)`,
    /// increasing [`SpatialPopulations::total`] by `n` (unless the target cell
    /// is an impassable barrier or a refuge cell for a predator).
    pub fn release(&mut self, x: f64, z: f64, species: usize, n: f64) -> Result<(), LifeError> {
        if species >= self.state.species.len() {
            return Err(LifeError::InvalidParameter("species"));
        }
        if !n.is_finite() || n < 0.0 {
            return Err(LifeError::InvalidParameter("n"));
        }
        let Some((ix, iz)) = self.state.grid.world_to_cell(x, z) else {
            return Err(LifeError::InvalidParameter("position"));
        };
        let idx = iz * self.state.grid.nx + ix;
        if self.state.habitat[idx].is_barrier() {
            return Ok(());
        }
        if self.state.species[species].role != SpeciesRole::Prey && self.state.refuge[idx] {
            return Ok(());
        }
        let add_density = n / self.state.grid.cell_area();
        self.state.densities[species][idx] += add_density;
        Ok(())
    }

    /// Releases `total_amount` individuals smoothly over a circular patch of radius
    /// `radius` centered at `(cx, cz)`.
    pub fn release_patch(
        &mut self,
        cx: f64,
        cz: f64,
        radius: f64,
        species: usize,
        total_amount: f64,
    ) -> Result<(), LifeError> {
        if species >= self.state.species.len() {
            return Err(LifeError::InvalidParameter("species"));
        }
        if !cx.is_finite()
            || !cz.is_finite()
            || !radius.is_finite()
            || radius <= 0.0
            || !total_amount.is_finite()
            || total_amount < 0.0
        {
            return Err(LifeError::InvalidParameter("release_patch"));
        }
        let g = self.state.grid;
        let is_pred = self.state.species[species].role != SpeciesRole::Prey;
        let r2 = radius * radius;
        let mut weight_sum = 0.0;
        for iz in 0..g.nz {
            let wz = g.origin_z + (iz as f64 + 0.5) * g.cell_size;
            let dz = wz - cz;
            for ix in 0..g.nx {
                let wx = g.origin_x + (ix as f64 + 0.5) * g.cell_size;
                let dx = wx - cx;
                let d2 = dx * dx + dz * dz;
                if d2 < r2 {
                    let idx = iz * g.nx + ix;
                    if !self.state.habitat[idx].is_barrier() && !(is_pred && self.state.refuge[idx])
                    {
                        weight_sum += 1.0 - d2 / r2;
                    }
                }
            }
        }
        if weight_sum <= 0.0 {
            return Ok(());
        }
        let scale = total_amount / (weight_sum * g.cell_area());
        for iz in 0..g.nz {
            let wz = g.origin_z + (iz as f64 + 0.5) * g.cell_size;
            let dz = wz - cz;
            for ix in 0..g.nx {
                let wx = g.origin_x + (ix as f64 + 0.5) * g.cell_size;
                let dx = wx - cx;
                let d2 = dx * dx + dz * dz;
                if d2 < r2 {
                    let idx = iz * g.nx + ix;
                    if !self.state.habitat[idx].is_barrier() && !(is_pred && self.state.refuge[idx])
                    {
                        self.state.densities[species][idx] += (1.0 - d2 / r2) * scale;
                    }
                }
            }
        }
        Ok(())
    }

    /// Sets the density of `species` at grid cell `(ix, iz)` directly.
    pub fn set_cell_density(
        &mut self,
        ix: usize,
        iz: usize,
        species: usize,
        density: f64,
    ) -> Result<(), LifeError> {
        if species >= self.state.species.len() {
            return Err(LifeError::InvalidParameter("species"));
        }
        if !density.is_finite() || density < 0.0 {
            return Err(LifeError::InvalidParameter("density"));
        }
        let Some(idx) = self.state.grid.index(ix, iz) else {
            return Err(LifeError::InvalidParameter("cell"));
        };
        if self.state.habitat[idx].is_barrier() {
            self.state.densities[species][idx] = 0.0;
            return Ok(());
        }
        if self.state.species[species].role != SpeciesRole::Prey && self.state.refuge[idx] {
            self.state.densities[species][idx] = 0.0;
            return Ok(());
        }
        self.state.densities[species][idx] = density;
        Ok(())
    }

    /// Replaces the entire habitat array and recomputes face conductances.
    pub fn set_habitat(&mut self, habitat: Vec<HabitatCell>) -> Result<(), LifeError> {
        if habitat.len() != self.state.grid.len() {
            return Err(LifeError::InvalidParameter("habitat"));
        }
        for cell in &habitat {
            cell.validate()?;
        }
        self.state.habitat = habitat;
        for (i, cell) in self.state.habitat.iter().enumerate() {
            if cell.is_barrier() {
                for field in &mut self.state.densities {
                    field[i] = 0.0;
                }
            }
        }
        self.rebuild_faces();
        Ok(())
    }

    /// Updates every habitat cell by invoking closure `f(world_x, world_z)` at
    /// each cell center — convenient for coupling to terrain, vegetation, or
    /// seasonal grazing without a crate dependency.
    pub fn update_habitat_with(
        &mut self,
        mut f: impl FnMut(f64, f64) -> HabitatCell,
    ) -> Result<(), LifeError> {
        let g = self.state.grid;
        let mut next = Vec::with_capacity(g.len());
        for iz in 0..g.nz {
            let wz = g.origin_z + (iz as f64 + 0.5) * g.cell_size;
            for ix in 0..g.nx {
                let wx = g.origin_x + (ix as f64 + 0.5) * g.cell_size;
                let cell = f(wx, wz).validate()?;
                next.push(cell);
            }
        }
        self.set_habitat(next)
    }
}
