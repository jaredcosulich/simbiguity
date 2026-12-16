//! Cheap point queries and read-only grid/summary accessors for [`DuneField`].

use simbiguity_core::field::rasterize;
use simbiguity_core::ScalarField2;
use simbiguity_math::float::floor;
use simbiguity_math::Vec2;

use crate::error::AeolianError;
use crate::field::DuneField;
use crate::transport::{bagnold_flux, GrainMaterial};
use crate::werner::{max_slope_deg, BoundaryMode};

impl DuneField {
    #[inline]
    pub(crate) fn cell_index(&self, ix: isize, iz: isize) -> usize {
        let (cx, cz) = match self.boundary {
            BoundaryMode::Periodic => (
                ix.rem_euclid(self.nx as isize) as usize,
                iz.rem_euclid(self.nz as isize) as usize,
            ),
            BoundaryMode::Closed => (
                ix.clamp(0, (self.nx - 1) as isize) as usize,
                iz.clamp(0, (self.nz - 1) as isize) as usize,
            ),
        };
        cz * self.nx + cx
    }

    fn bilinear_sample<F: Fn(usize) -> f64>(&self, x: f64, z: f64, at: F) -> f64 {
        if !x.is_finite() || !z.is_finite() {
            return 0.0;
        }
        let gx = x / self.cell_size - 0.5;
        let gz = z / self.cell_size - 0.5;
        let ix0 = floor(gx) as isize;
        let iz0 = floor(gz) as isize;
        let fx = (gx - ix0 as f64).clamp(0.0, 1.0);
        let fz = (gz - iz0 as f64).clamp(0.0, 1.0);

        let h00 = at(self.cell_index(ix0, iz0));
        let h10 = at(self.cell_index(ix0 + 1, iz0));
        let h01 = at(self.cell_index(ix0, iz0 + 1));
        let h11 = at(self.cell_index(ix0 + 1, iz0 + 1));
        let h0 = h00 + (h10 - h00) * fx;
        let h1 = h01 + (h11 - h01) * fx;
        h0 + (h1 - h0) * fz
    }

    /// Cheap bilinearly interpolated total surface elevation `bedrock + sand`
    /// (metres) at world coordinates `(x, z)` (metres), without copying grids.
    pub fn height_at(&self, x: f64, z: f64) -> f64 {
        self.bilinear_sample(x, z, |idx| self.bedrock[idx] + self.sand[idx])
    }

    /// Cheap bilinearly interpolated loose sand/snow depth (metres) at `(x, z)`.
    pub fn sand_depth_at(&self, x: f64, z: f64) -> f64 {
        self.bilinear_sample(x, z, |idx| self.sand[idx])
    }

    /// Returns `true` if the cell containing world coordinates `(x, z)` lies
    /// inside the 15° leeward shadow zone.
    pub fn in_shadow_at(&self, x: f64, z: f64) -> bool {
        if !x.is_finite() || !z.is_finite() {
            return false;
        }
        let idx = self.cell_index(
            floor(x / self.cell_size) as isize,
            floor(z / self.cell_size) as isize,
        );
        self.in_shadow[idx] != 0
    }

    /// Returns the local active Bagnold mass flux (kg/(m·s)) at `(x, z)`
    /// (`0.0` in shadow zones or when `u* < u*t`).
    pub fn flux_at(&self, x: f64, z: f64) -> f64 {
        if !x.is_finite() || !z.is_finite() {
            return 0.0;
        }
        let idx = self.cell_index(
            floor(x / self.cell_size) as isize,
            floor(z / self.cell_size) as isize,
        );
        if self.in_shadow[idx] != 0 || self.sand[idx] <= 1e-12 {
            return 0.0;
        }
        bagnold_flux(&self.material, self.u_star[idx])
    }

    /// Grid dimensions `(nx, nz)`.
    pub const fn dimensions(&self) -> (usize, usize) {
        (self.nx, self.nz)
    }

    /// Horizontal cell size (metres).
    pub const fn cell_size(&self) -> f64 {
        self.cell_size
    }

    /// Active [`GrainMaterial`].
    pub const fn material(&self) -> GrainMaterial {
        self.material
    }

    /// Active horizontal [`BoundaryMode`].
    pub const fn boundary(&self) -> BoundaryMode {
        self.boundary
    }

    /// Unit horizontal wind direction vector `(wx, wz)`.
    pub const fn wind_direction(&self) -> Vec2 {
        self.wind_dir
    }

    /// Loose sand/snow depth per cell (`nx * nz`, metres).
    pub fn sand_depths(&self) -> &[f64] {
        &self.sand
    }

    /// Immobile bedrock elevation per cell (`nx * nz`, metres).
    pub fn bedrock(&self) -> &[f64] {
        &self.bedrock
    }

    /// Non-erodible obstacle height per cell (`nx * nz`, metres).
    pub fn obstacles(&self) -> &[f64] {
        &self.obstacles
    }

    /// Per-cell friction velocity `u*` (`nx * nz`, m/s).
    pub fn friction_velocities(&self) -> &[f64] {
        &self.u_star
    }

    /// Per-cell 15° lee shadow mask (`1` = shadowed, `0` = exposed).
    pub fn shadow_mask(&self) -> &[u8] {
        &self.in_shadow
    }

    /// Total conserved loose sand/snow volume across the domain (m³).
    pub fn total_volume_m3(&self) -> f64 {
        self.sand.iter().copied().sum::<f64>() * (self.cell_size * self.cell_size)
    }

    /// Total conserved loose sand/snow mass across the domain (kg).
    pub fn total_mass_kg(&self) -> f64 {
        self.total_volume_m3() * self.material.bulk_density_kg_m3
    }

    /// Steepest D8 slope angle across the surface (degrees).
    pub fn max_slope_deg(&self) -> f64 {
        max_slope_deg(
            self.nx,
            self.nz,
            self.cell_size,
            self.boundary,
            &self.bedrock,
            &self.sand,
        )
    }

    /// Updates per-cell wind friction velocity `u*` (m/s) by sampling any
    /// [`ScalarField2`] at each grid cell centre.
    pub fn set_friction_velocity_from_field(
        &mut self,
        u_star: &impl ScalarField2,
    ) -> Result<(), AeolianError> {
        let values = rasterize(u_star, self.nx, self.nz, self.cell_size);
        self.set_friction_velocity(&values)
    }
}
