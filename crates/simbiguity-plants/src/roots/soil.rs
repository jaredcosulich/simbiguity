//! Plain-data 3D soil-moisture grid sampled by [`crate::RootSystem`].

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::Vec3;

use super::retention::{clamp_f64, SoilRetention};
use crate::error::PlantError;

/// Plain-data 3D soil-moisture grid passed to [`crate::RootSystem::grow`] and
/// [`crate::RootSystem::uptake`].
///
/// Cells are indexed `(iz * ny + iy) * nx + ix`, spanning `origin` to
/// `origin + (nx, ny, nz) * cell_size` in metres (`y <= 0` underground).
#[derive(Debug, Clone, PartialEq)]
pub struct SoilGrid {
    origin: Vec3,
    cell_size: f64,
    nx: usize,
    ny: usize,
    nz: usize,
    retention: SoilRetention,
    water_content: Vec<f64>,
    water_potential_mpa: Vec<f64>,
}

impl SoilGrid {
    /// Builds a [`SoilGrid`] from a plain slice of volumetric water contents `θ`
    /// (`m³/m³`), deriving matric potential `ψ` via `retention`.
    pub fn from_water_content(
        origin: Vec3,
        cell_size: f64,
        nx: usize,
        ny: usize,
        nz: usize,
        water_content: &[f64],
        retention: SoilRetention,
    ) -> Result<SoilGrid, PlantError> {
        let len = validate_grid_dims(origin, cell_size, nx, ny, nz, retention)?;
        if water_content.len() != len {
            return Err(PlantError::InvalidParameter(
                "water_content slice length does not match nx * ny * nz",
            ));
        }
        let mut content = Vec::with_capacity(len);
        let mut potential = Vec::with_capacity(len);
        for &theta in water_content {
            if !theta.is_finite() || theta < 0.0 {
                return Err(PlantError::InvalidParameter(
                    "water_content values must be finite and >= 0",
                ));
            }
            let clamped = clamp_f64(theta, 0.0, retention.theta_saturated);
            content.push(clamped);
            potential.push(retention.potential_from_content(clamped));
        }
        Ok(SoilGrid {
            origin,
            cell_size,
            nx,
            ny,
            nz,
            retention,
            water_content: content,
            water_potential_mpa: potential,
        })
    }

    /// Builds a [`SoilGrid`] from a plain slice of soil matric water potentials
    /// `ψ` (`MPa`, `<= 0`), deriving volumetric water content `θ` via `retention`.
    pub fn from_water_potential(
        origin: Vec3,
        cell_size: f64,
        nx: usize,
        ny: usize,
        nz: usize,
        water_potential_mpa: &[f64],
        retention: SoilRetention,
    ) -> Result<SoilGrid, PlantError> {
        let len = validate_grid_dims(origin, cell_size, nx, ny, nz, retention)?;
        if water_potential_mpa.len() != len {
            return Err(PlantError::InvalidParameter(
                "water_potential_mpa slice length does not match nx * ny * nz",
            ));
        }
        let mut content = Vec::with_capacity(len);
        let mut potential = Vec::with_capacity(len);
        for &psi in water_potential_mpa {
            if !psi.is_finite() || psi > 0.0 {
                return Err(PlantError::InvalidParameter(
                    "water_potential_mpa values must be finite and <= 0",
                ));
            }
            potential.push(psi);
            content.push(retention.content_from_potential(psi));
        }
        Ok(SoilGrid {
            origin,
            cell_size,
            nx,
            ny,
            nz,
            retention,
            water_content: content,
            water_potential_mpa: potential,
        })
    }

    /// Convenience constructor for a uniformly moist loam soil grid.
    pub fn uniform_wet(
        origin: Vec3,
        cell_size: f64,
        nx: usize,
        ny: usize,
        nz: usize,
        water_content: f64,
    ) -> Result<SoilGrid, PlantError> {
        let retention = SoilRetention::loam();
        let len = validate_grid_dims(origin, cell_size, nx, ny, nz, retention)?;
        if !water_content.is_finite() || water_content < 0.0 {
            return Err(PlantError::InvalidParameter(
                "water_content must be finite and >= 0",
            ));
        }
        let clamped = clamp_f64(water_content, 0.0, retention.theta_saturated);
        let psi = retention.potential_from_content(clamped);
        Ok(SoilGrid {
            origin,
            cell_size,
            nx,
            ny,
            nz,
            retention,
            water_content: vec![clamped; len],
            water_potential_mpa: vec![psi; len],
        })
    }

    /// Convenience constructor for a loam soil grid at uniform matric potential `psi_mpa` (`<= 0`).
    pub fn uniform_potential(
        origin: Vec3,
        cell_size: f64,
        nx: usize,
        ny: usize,
        nz: usize,
        psi_mpa: f64,
    ) -> Result<SoilGrid, PlantError> {
        let retention = SoilRetention::loam();
        let len = validate_grid_dims(origin, cell_size, nx, ny, nz, retention)?;
        if !psi_mpa.is_finite() || psi_mpa > 0.0 {
            return Err(PlantError::InvalidParameter(
                "psi_mpa must be finite and <= 0",
            ));
        }
        let theta = retention.content_from_potential(psi_mpa);
        Ok(SoilGrid {
            origin,
            cell_size,
            nx,
            ny,
            nz,
            retention,
            water_content: vec![theta; len],
            water_potential_mpa: vec![psi_mpa; len],
        })
    }

    /// Minimum corner `(min_x, min_y, min_z)` of the soil volume, metres.
    pub fn origin(&self) -> Vec3 {
        self.origin
    }

    /// Cubic cell spacing `Δx`, metres.
    pub fn cell_size(&self) -> f64 {
        self.cell_size
    }

    /// Volume of one soil cell (`Δx³`), cubic metres.
    pub fn cell_volume(&self) -> f64 {
        self.cell_size * self.cell_size * self.cell_size
    }

    /// Grid cell counts `(nx, ny, nz)`.
    pub fn dimensions(&self) -> (usize, usize, usize) {
        (self.nx, self.ny, self.nz)
    }

    /// Total number of cells (`nx * ny * nz`).
    pub fn len(&self) -> usize {
        self.water_content.len()
    }

    /// True if the grid contains zero cells.
    pub fn is_empty(&self) -> bool {
        self.water_content.is_empty()
    }

    /// Soil water retention parameters used to map between `θ` and `ψ`.
    pub fn retention(&self) -> SoilRetention {
        self.retention
    }

    /// Flat slice of volumetric water content `θ` per cell (`m³/m³`).
    pub fn water_content(&self) -> &[f64] {
        &self.water_content
    }

    /// Flat slice of matric water potential `ψ` per cell (`MPa`, `<= 0`).
    pub fn water_potential_mpa(&self) -> &[f64] {
        &self.water_potential_mpa
    }

    /// Replaces volumetric water contents from an external solver slice and
    /// updates every cell's water potential accordingly.
    pub fn set_water_content_slice(&mut self, values: &[f64]) -> Result<(), PlantError> {
        if values.len() != self.water_content.len() {
            return Err(PlantError::InvalidParameter(
                "water_content slice length mismatch",
            ));
        }
        for (i, &theta) in values.iter().enumerate() {
            if !theta.is_finite() || theta < 0.0 {
                return Err(PlantError::InvalidParameter(
                    "water_content values must be finite and >= 0",
                ));
            }
            let clamped = clamp_f64(theta, 0.0, self.retention.theta_saturated);
            self.water_content[i] = clamped;
            self.water_potential_mpa[i] = self.retention.potential_from_content(clamped);
        }
        Ok(())
    }

    /// Subtracts per-cell root water uptake volumes (`m³`) from the grid,
    /// returning the total water volume (`m³`) removed.
    pub fn apply_uptake(&mut self, removed_volume_m3: &[f64]) -> Result<f64, PlantError> {
        if removed_volume_m3.len() != self.water_content.len() {
            return Err(PlantError::InvalidParameter(
                "removed_volume_m3 slice length mismatch",
            ));
        }
        let cell_vol = self.cell_volume();
        let mut total = 0.0;
        for (i, &vol) in removed_volume_m3.iter().enumerate() {
            if !vol.is_finite() || vol < 0.0 {
                return Err(PlantError::InvalidParameter(
                    "removed_volume_m3 values must be finite and >= 0",
                ));
            }
            if vol == 0.0 {
                continue;
            }
            let d_theta = (vol / cell_vol).min(self.water_content[i]);
            let next = (self.water_content[i] - d_theta).max(0.0);
            self.water_content[i] = next;
            self.water_potential_mpa[i] = self.retention.potential_from_content(next);
            total += d_theta * cell_vol;
        }
        Ok(total)
    }

    /// Adds liquid water volume (`m³`) smoothly within a sphere around `center`
    /// of radius `radius_m` (for watering-can irrigation), clamping at saturation.
    pub fn add_water_sphere(&mut self, center: Vec3, radius_m: f64, volume_m3: f64) {
        if !(center.is_finite()
            && radius_m.is_finite()
            && radius_m > 0.0
            && volume_m3.is_finite()
            && volume_m3 > 0.0)
        {
            return;
        }
        let r2 = radius_m * radius_m;
        let mut weights = Vec::new();
        let mut w_sum = 0.0;
        for iz in 0..self.nz {
            for iy in 0..self.ny {
                for ix in 0..self.nx {
                    let c = self.cell_center(ix, iy, iz);
                    let diff = c - center;
                    let d2 = diff.dot(diff);
                    if d2 <= r2 {
                        let w = 1.0 - 0.65 * (d2 / r2);
                        let idx = self.flat_index(ix, iy, iz);
                        weights.push((idx, w));
                        w_sum += w;
                    }
                }
            }
        }
        if w_sum <= 0.0 {
            if let Some(idx) = self.cell_index(center) {
                weights.push((idx, 1.0));
                w_sum = 1.0;
            } else {
                return;
            }
        }
        let cell_vol = self.cell_volume();
        for (idx, w) in weights {
            let add_theta = (volume_m3 * (w / w_sum)) / cell_vol;
            let next = clamp_f64(
                self.water_content[idx] + add_theta,
                0.0,
                self.retention.theta_saturated,
            );
            self.water_content[idx] = next;
            self.water_potential_mpa[idx] = self.retention.potential_from_content(next);
        }
    }

    /// Converts `(ix, iy, iz)` into a flat slice index.
    #[inline]
    pub fn flat_index(&self, ix: usize, iy: usize, iz: usize) -> usize {
        (iz * self.ny + iy) * self.nx + ix
    }

    /// World-space centre of cell `(ix, iy, iz)`, metres.
    #[inline]
    pub fn cell_center(&self, ix: usize, iy: usize, iz: usize) -> Vec3 {
        Vec3::new(
            self.origin.x + (ix as f64 + 0.5) * self.cell_size,
            self.origin.y + (iy as f64 + 0.5) * self.cell_size,
            self.origin.z + (iz as f64 + 0.5) * self.cell_size,
        )
    }

    /// Returns the flat cell index containing `pos`, or `None` if outside the grid.
    pub fn cell_index(&self, pos: Vec3) -> Option<usize> {
        let rx = (pos.x - self.origin.x) / self.cell_size;
        let ry = (pos.y - self.origin.y) / self.cell_size;
        let rz = (pos.z - self.origin.z) / self.cell_size;
        if !(rx.is_finite() && ry.is_finite() && rz.is_finite()) {
            return None;
        }
        if rx < 0.0 || ry < 0.0 || rz < 0.0 {
            return None;
        }
        let ix = rx as usize;
        let iy = ry as usize;
        let iz = rz as usize;
        if ix >= self.nx || iy >= self.ny || iz >= self.nz {
            return None;
        }
        Some(self.flat_index(ix, iy, iz))
    }

    /// Cheap point query: trilinearly interpolated volumetric water content `θ` at `pos`.
    pub fn water_content_at(&self, pos: Vec3) -> f64 {
        self.sample_trilinear(&self.water_content, pos)
    }

    /// Cheap point query: trilinearly interpolated matric water potential `ψ` (`MPa`) at `pos`.
    pub fn water_potential_at(&self, pos: Vec3) -> f64 {
        self.sample_trilinear(&self.water_potential_mpa, pos)
    }

    /// Cheap point query: smooth central-difference moisture gradient `∇θ` (`m⁻¹`) at `pos`.
    pub fn moisture_gradient_at(&self, pos: Vec3) -> Vec3 {
        let h1 = self.cell_size;
        let g1 = self.central_grad_at(pos, h1);
        if self.nx >= 4 || self.ny >= 4 || self.nz >= 4 {
            let g2 = self.central_grad_at(pos, h1 * 2.0);
            g1 * 0.6 + g2 * 0.4
        } else {
            g1
        }
    }

    pub(crate) fn bounds_max(&self) -> Vec3 {
        Vec3::new(
            self.origin.x + self.nx as f64 * self.cell_size,
            self.origin.y + self.ny as f64 * self.cell_size,
            self.origin.z + self.nz as f64 * self.cell_size,
        )
    }

    pub(crate) fn fallback_single_cell(origin: Vec3) -> SoilGrid {
        let retention = SoilRetention::loam();
        SoilGrid {
            origin,
            cell_size: 0.2,
            nx: 1,
            ny: 1,
            nz: 1,
            retention,
            water_content: vec![0.34],
            water_potential_mpa: vec![retention.potential_from_content(0.34)],
        }
    }

    fn central_grad_at(&self, pos: Vec3, h: f64) -> Vec3 {
        let inv = 0.5 / h;
        let gx = if self.nx > 1 {
            (self.water_content_at(pos + Vec3::new(h, 0.0, 0.0))
                - self.water_content_at(pos - Vec3::new(h, 0.0, 0.0)))
                * inv
        } else {
            0.0
        };
        let gy = if self.ny > 1 {
            (self.water_content_at(pos + Vec3::new(0.0, h, 0.0))
                - self.water_content_at(pos - Vec3::new(0.0, h, 0.0)))
                * inv
        } else {
            0.0
        };
        let gz = if self.nz > 1 {
            (self.water_content_at(pos + Vec3::new(0.0, 0.0, h))
                - self.water_content_at(pos - Vec3::new(0.0, 0.0, h)))
                * inv
        } else {
            0.0
        };
        Vec3::new(gx, gy, gz)
    }

    fn sample_trilinear(&self, field: &[f64], pos: Vec3) -> f64 {
        let fx = clamp_f64(
            (pos.x - self.origin.x) / self.cell_size - 0.5,
            0.0,
            (self.nx - 1) as f64,
        );
        let fy = clamp_f64(
            (pos.y - self.origin.y) / self.cell_size - 0.5,
            0.0,
            (self.ny - 1) as f64,
        );
        let fz = clamp_f64(
            (pos.z - self.origin.z) / self.cell_size - 0.5,
            0.0,
            (self.nz - 1) as f64,
        );

        let x0 = fx as usize;
        let y0 = fy as usize;
        let z0 = fz as usize;
        let x1 = (x0 + 1).min(self.nx - 1);
        let y1 = (y0 + 1).min(self.ny - 1);
        let z1 = (z0 + 1).min(self.nz - 1);

        let tx = fx - x0 as f64;
        let ty = fy - y0 as f64;
        let tz = fz - z0 as f64;

        let c000 = field[self.flat_index(x0, y0, z0)];
        let c100 = field[self.flat_index(x1, y0, z0)];
        let c010 = field[self.flat_index(x0, y1, z0)];
        let c110 = field[self.flat_index(x1, y1, z0)];
        let c001 = field[self.flat_index(x0, y0, z1)];
        let c101 = field[self.flat_index(x1, y0, z1)];
        let c011 = field[self.flat_index(x0, y1, z1)];
        let c111 = field[self.flat_index(x1, y1, z1)];

        let c00 = c000 + (c100 - c000) * tx;
        let c10 = c010 + (c110 - c010) * tx;
        let c01 = c001 + (c101 - c001) * tx;
        let c11 = c011 + (c111 - c011) * tx;
        let c0 = c00 + (c10 - c00) * ty;
        let c1 = c01 + (c11 - c01) * ty;
        c0 + (c1 - c0) * tz
    }
}

fn validate_grid_dims(
    origin: Vec3,
    cell_size: f64,
    nx: usize,
    ny: usize,
    nz: usize,
    retention: SoilRetention,
) -> Result<usize, PlantError> {
    if !origin.is_finite() {
        return Err(PlantError::InvalidParameter("soil origin must be finite"));
    }
    if !(cell_size.is_finite() && cell_size > 0.0) {
        return Err(PlantError::InvalidParameter(
            "soil cell_size must be finite and > 0",
        ));
    }
    if nx == 0 || ny == 0 || nz == 0 {
        return Err(PlantError::InvalidParameter(
            "soil grid dimensions must all be > 0",
        ));
    }
    retention.validate()?;
    nx.checked_mul(ny)
        .and_then(|n| n.checked_mul(nz))
        .ok_or(PlantError::InvalidParameter("soil grid size overflow"))
}
