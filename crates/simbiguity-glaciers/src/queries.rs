//! Field accessors, aggregate metrics, terminus location, and bilinear point
//! queries for [`crate::Glacier`].

use simbiguity_math::float::{clamp_f64, floor, sqrt};
use simbiguity_math::{Vec2, Vec3};

use crate::glacier::Glacier;
use crate::params::GlacierParams;
use crate::sia::{H_DRY, SECONDS_PER_YEAR};
use crate::state::Terminus;

impl Glacier {
    /// Grid width in cells.
    #[inline]
    pub fn width(&self) -> usize {
        self.state.width
    }

    /// Grid height in cells.
    #[inline]
    pub fn height(&self) -> usize {
        self.state.height
    }

    /// Horizontal cell spacing in metres.
    #[inline]
    pub fn cell_size(&self) -> f64 {
        self.state.cell_size
    }

    /// Active physical parameters.
    #[inline]
    pub fn params(&self) -> &GlacierParams {
        &self.params
    }

    /// Effective Glen flow-law rate factor `A` (`Pa⁻³ s⁻¹`).
    #[inline]
    pub fn rate_factor(&self) -> f64 {
        self.params.effective_rate_factor_a()
    }

    /// Effective equilibrium-line altitude (`ela_m + temp_offset_c / lapse_rate`), `m`.
    #[inline]
    pub fn effective_ela(&self) -> f64 {
        self.params.balance.effective_ela()
    }

    /// Elapsed simulated time in seconds.
    #[inline]
    pub fn elapsed_seconds(&self) -> f64 {
        self.state.time_s
    }

    /// Elapsed simulated time in Julian years.
    #[inline]
    pub fn elapsed_years(&self) -> f64 {
        self.state.time_s / SECONDS_PER_YEAR
    }

    /// Per-cell bedrock elevation slice `b`, metres.
    #[inline]
    pub fn bed(&self) -> &[f64] {
        &self.state.bed
    }

    /// Per-cell ice thickness slice `H`, metres.
    #[inline]
    pub fn thickness(&self) -> &[f64] {
        &self.state.thickness
    }

    /// Per-cell bedrock abrasion rate slice `ė = K_a · u_b`, in `m/s`.
    #[inline]
    pub fn abrasion_rate(&self) -> &[f64] {
        &self.state.abrasion_rate
    }

    /// Per-cell basal sliding speed slice `u_b`, in `m/s`.
    #[inline]
    pub fn basal_sliding(&self) -> &[f64] {
        &self.state.basal_sliding
    }

    /// Per-cell climatic mass-balance rate slice `b(z)`, in `m/s`.
    #[inline]
    pub fn mass_balance(&self) -> &[f64] {
        &self.state.mass_balance
    }

    /// Bilinearly interpolated ice thickness `H(x, z)` at world coordinates
    /// `(x, z)` in metres. Coordinates outside the grid clamp to the edge.
    pub fn thickness_at(&self, x: f64, z: f64) -> f64 {
        self.sample_bilinear(&self.state.thickness, x, z)
    }

    /// Bilinearly interpolated bedrock elevation `b(x, z)` at `(x, z)`, metres.
    pub fn bed_at(&self, x: f64, z: f64) -> f64 {
        self.sample_bilinear(&self.state.bed, x, z)
    }

    /// Bilinearly interpolated ice surface elevation `b(x, z) + H(x, z)`, metres.
    pub fn surface_elevation_at(&self, x: f64, z: f64) -> f64 {
        self.bed_at(x, z) + self.thickness_at(x, z)
    }

    /// Bilinearly interpolated horizontal ice surface velocity `(u_x, u_z)` at
    /// world coordinates `(x, z)`, in `m/s`.
    pub fn surface_velocity_at(&self, x: f64, z: f64) -> Vec2 {
        let vx = self.sample_bilinear(&self.state.surface_vx, x, z);
        let vz = self.sample_bilinear(&self.state.surface_vz, x, z);
        Vec2::new(vx, vz)
    }

    /// Bilinearly interpolated 3D surface velocity tangent to the ice surface
    /// at `(x, z)`, in `m/s` (`y` is vertical elevation).
    pub fn surface_velocity_3d_at(&self, x: f64, z: f64) -> Vec3 {
        let horiz = self.surface_velocity_at(x, z);
        let dx = self.state.cell_size;
        let ds_dx = (self.surface_elevation_at(x + 0.5 * dx, z)
            - self.surface_elevation_at(x - 0.5 * dx, z))
            / dx;
        let ds_dz = (self.surface_elevation_at(x, z + 0.5 * dx)
            - self.surface_elevation_at(x, z - 0.5 * dx))
            / dx;
        let vy = horiz.x * ds_dx + horiz.y * ds_dz;
        Vec3::new(horiz.x, vy, horiz.y)
    }

    /// Bilinearly interpolated bedrock abrasion rate `ė(x, z)` at `(x, z)`, `m/s`.
    pub fn abrasion_rate_at(&self, x: f64, z: f64) -> f64 {
        self.sample_bilinear(&self.state.abrasion_rate, x, z)
    }

    /// Total ice volume integrated over the grid (`∑ H · Δx²`), in `m³`.
    pub fn total_volume(&self) -> f64 {
        let cell_area = self.state.cell_size * self.state.cell_size;
        let mut sum = 0.0;
        for &h in &self.state.thickness {
            sum += h;
        }
        sum * cell_area
    }

    /// Total glaciated area (cells with `H >= terminus_min_thickness`), `m²`.
    pub fn glaciated_area(&self) -> f64 {
        let cell_area = self.state.cell_size * self.state.cell_size;
        let min_h = self.params.terminus_min_thickness.max(H_DRY);
        let mut count = 0usize;
        for &h in &self.state.thickness {
            if h >= min_h {
                count += 1;
            }
        }
        count as f64 * cell_area
    }

    /// Maximum ice thickness across the grid, metres.
    pub fn max_thickness(&self) -> f64 {
        let mut max_h = 0.0;
        for &h in &self.state.thickness {
            if h > max_h {
                max_h = h;
            }
        }
        max_h
    }

    /// Maximum surface speed `|u_s|` across the grid, in `m/s`.
    pub fn max_surface_speed(&self) -> f64 {
        let mut max_sq = 0.0;
        for (&vx, &vz) in self
            .state
            .surface_vx
            .iter()
            .zip(self.state.surface_vz.iter())
        {
            let sq = vx * vx + vz * vz;
            if sq > max_sq {
                max_sq = sq;
            }
        }
        sqrt(max_sq)
    }

    /// Maximum bedrock abrasion rate across the grid, in `m/s`.
    pub fn max_abrasion_rate(&self) -> f64 {
        let mut max_e = 0.0;
        for &e in &self.state.abrasion_rate {
            if e > max_e {
                max_e = e;
            }
        }
        max_e
    }

    /// Cumulative realized surface mass-balance volume integrated since start
    /// (or last `set_thickness`), in `m³`.
    #[inline]
    pub fn cumulative_mass_balance_volume(&self) -> f64 {
        self.state.cumulative_mass_balance_m3
    }

    /// Cumulative ice volume lost through open-boundary calving, in `m³`.
    #[inline]
    pub fn calving_outflow_volume(&self) -> f64 {
        self.state.calving_outflow_volume_m3
    }

    /// Initial ice volume at construction or last `set_thickness`, in `m³`.
    #[inline]
    pub fn initial_volume(&self) -> f64 {
        self.state.initial_volume_m3
    }

    /// Locates the glacier terminus: the ice-covered cell
    /// (`H >= params.terminus_min_thickness`) at the lowest bedrock elevation.
    ///
    /// Returns `None` if no cell meets the terminus thickness threshold.
    pub fn terminus(&self) -> Option<Terminus> {
        let w = self.state.width;
        let h_rows = self.state.height;
        let dx = self.state.cell_size;
        let min_h = self.params.terminus_min_thickness.max(H_DRY);

        let mut best: Option<Terminus> = None;
        for iz in 0..h_rows {
            let row = iz * w;
            for ix in 0..w {
                let idx = row + ix;
                let thick = self.state.thickness[idx];
                if thick < min_h {
                    continue;
                }
                let bed_z = self.state.bed[idx];
                let replace = match best {
                    None => true,
                    Some(cur) => {
                        bed_z < cur.bed_elevation
                            || (bed_z == cur.bed_elevation
                                && (ix > cur.ix || (ix == cur.ix && iz > cur.iz)))
                    }
                };
                if replace {
                    best = Some(Terminus {
                        ix,
                        iz,
                        x: ix as f64 * dx,
                        z: iz as f64 * dx,
                        bed_elevation: bed_z,
                        surface_elevation: bed_z + thick,
                        thickness: thick,
                    });
                }
            }
        }
        best
    }

    fn sample_bilinear(&self, field: &[f64], x: f64, z: f64) -> f64 {
        let w = self.state.width;
        let h = self.state.height;
        let inv_dx = 1.0 / self.state.cell_size;
        let gx = clamp_f64(x * inv_dx, 0.0, (w - 1) as f64);
        let gz = clamp_f64(z * inv_dx, 0.0, (h - 1) as f64);

        let ix0 = (floor(gx) as usize).min(w - 1);
        let iz0 = (floor(gz) as usize).min(h - 1);
        let ix1 = (ix0 + 1).min(w - 1);
        let iz1 = (iz0 + 1).min(h - 1);

        let tx = gx - ix0 as f64;
        let tz = gz - iz0 as f64;

        let v00 = field[iz0 * w + ix0];
        let v10 = field[iz0 * w + ix1];
        let v01 = field[iz1 * w + ix0];
        let v11 = field[iz1 * w + ix1];

        let top = v00 + (v10 - v00) * tx;
        let bot = v01 + (v11 - v01) * tx;
        top + (bot - top) * tz
    }
}
