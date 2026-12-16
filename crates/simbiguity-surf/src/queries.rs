//! Bilinear point queries and slice accessors on [`crate::SurfZone`].

use crate::sim::SurfZone;
use crate::types::SurfParams;

impl SurfZone {
    /// Bilinear interpolation helper on a row-major `width × height` grid.
    pub(crate) fn sample_bilinear(&self, field: &[f64], x_m: f64, z_m: f64) -> f64 {
        let w = self.params.width;
        let h = self.params.height;
        let inv_dx = 1.0 / self.params.cell_size;
        let gx = (x_m * inv_dx - 0.5).clamp(0.0, (w - 1) as f64);
        let gz_raw = z_m * inv_dx - 0.5;
        let hf = h as f64;
        let gz = ((gz_raw % hf) + hf) % hf;

        let ix0 = (gx as usize).min(w - 1);
        let ix1 = (ix0 + 1).min(w - 1);
        let iz0 = (gz as usize) % h;
        let iz1 = (iz0 + 1) % h;

        let tx = gx - ix0 as f64;
        let tz = gz - (gz as usize) as f64;

        let a = field[iz0 * w + ix0];
        let b = field[iz0 * w + ix1];
        let c = field[iz1 * w + ix0];
        let d = field[iz1 * w + ix1];
        let top = a + (b - a) * tx;
        let bot = c + (d - c) * tx;
        top + (bot - top) * tz
    }

    /// Instantaneous free-surface water elevation (`m`) at `(x_m, z_m)`.
    #[inline]
    pub fn elevation_at(&self, x_m: f64, z_m: f64) -> f64 {
        self.sample_bilinear(&self.surface_elevation, x_m, z_m)
    }

    /// Depth-averaged horizontal current `(u_x, u_z)` (`m/s`) at `(x_m, z_m)`.
    /// Negative `u_x` points offshore (rip current); `u_z` is alongshore drift.
    #[inline]
    pub fn velocity_at(&self, x_m: f64, z_m: f64) -> (f64, f64) {
        (
            self.sample_bilinear(&self.vel_x, x_m, z_m),
            self.sample_bilinear(&self.vel_z, x_m, z_m),
        )
    }

    /// Normalized wave-breaking intensity (`0..=1`) at `(x_m, z_m)`.
    #[inline]
    pub fn breaker_intensity_at(&self, x_m: f64, z_m: f64) -> f64 {
        self.sample_bilinear(&self.breaker_intensity, x_m, z_m)
    }

    /// Surface whitewater foam concentration (`0..=1`) at `(x_m, z_m)`.
    #[inline]
    pub fn foam_at(&self, x_m: f64, z_m: f64) -> f64 {
        self.sample_bilinear(&self.foam, x_m, z_m).clamp(0.0, 1.0)
    }

    /// Fluorescent tracer dye concentration (`0..=1`) at `(x_m, z_m)`.
    #[inline]
    pub fn dye_at(&self, x_m: f64, z_m: f64) -> f64 {
        self.sample_bilinear(&self.dye, x_m, z_m).clamp(0.0, 1.0)
    }

    /// Swash-zone beach wetness (`0..=1`) at `(x_m, z_m)`.
    #[inline]
    pub fn wetness_at(&self, x_m: f64, z_m: f64) -> f64 {
        self.sample_bilinear(&self.wetness, x_m, z_m)
            .clamp(0.0, 1.0)
    }

    /// Seabed / sandy beach elevation (`m`) at `(x_m, z_m)`.
    #[inline]
    pub fn bed_at(&self, x_m: f64, z_m: f64) -> f64 {
        self.sample_bilinear(&self.bed, x_m, z_m)
    }

    /// Active simulation parameters.
    #[inline]
    pub fn params(&self) -> &SurfParams {
        &self.params
    }

    /// Seabed / beach elevation slice (`m`, row-major `width × height`).
    #[inline]
    pub fn bed(&self) -> &[f64] {
        &self.bed
    }

    /// Significant local wave height slice (`m`).
    #[inline]
    pub fn wave_height(&self) -> &[f64] {
        &self.wave_height
    }

    /// Wave-averaged setup / setdown elevation slice (`m`).
    #[inline]
    pub fn setup(&self) -> &[f64] {
        &self.setup
    }

    /// Instantaneous free-surface elevation slice (`m`).
    #[inline]
    pub fn surface_elevation(&self) -> &[f64] {
        &self.surface_elevation
    }

    /// Cross-shore current velocity slice `u_x` (`m/s`, negative = offshore rip).
    #[inline]
    pub fn vel_x(&self) -> &[f64] {
        &self.vel_x
    }

    /// Alongshore current velocity slice `u_z` (`m/s`).
    #[inline]
    pub fn vel_z(&self) -> &[f64] {
        &self.vel_z
    }

    /// Spatial wave phase field `φ(x, z)` (`rad`).
    #[inline]
    pub fn phase(&self) -> &[f64] {
        &self.phase
    }

    /// Local wave-breaking intensity slice (`0..=1`).
    #[inline]
    pub fn breaker_intensity(&self) -> &[f64] {
        &self.breaker_intensity
    }

    /// Local plunging curl intensity slice (`0..=1`).
    #[inline]
    pub fn curl_amount(&self) -> &[f64] {
        &self.curl_amount
    }

    /// Aerated whitewater foam concentration slice (`0..=1.5`).
    #[inline]
    pub fn foam(&self) -> &[f64] {
        &self.foam
    }

    /// Fluorescent tracer dye concentration slice (`0..=1.5`).
    #[inline]
    pub fn dye(&self) -> &[f64] {
        &self.dye
    }

    /// Swash-zone sand wetness slice (`0..=1`).
    #[inline]
    pub fn wetness(&self) -> &[f64] {
        &self.wetness
    }
}
