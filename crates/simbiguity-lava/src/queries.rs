//! Bilinear point queries on [`crate::LavaFlow`].

use simbiguity_math::Vec2;

use crate::bingham::H_DRY;
use crate::cooling::total_heat_flux;
use crate::LavaFlow;

impl LavaFlow {
    /// Cheap bilinearly interpolated lava thickness in metres at world position
    /// `(x, z)` (metres). Returns `0.0` on dry ground.
    #[inline]
    pub fn thickness_at(&self, x: f64, z: f64) -> f64 {
        self.state
            .sample_bilinear(&self.state.thickness, x, z)
            .max(0.0)
    }

    /// Cheap bilinearly interpolated lava core temperature in Kelvin at world
    /// position `(x, z)` (metres).
    #[inline]
    pub fn temperature_at(&self, x: f64, z: f64) -> f64 {
        self.state.sample_bilinear(&self.state.temperature, x, z)
    }

    /// Cheap bilinearly interpolated surface crust thickness in metres at world
    /// position `(x, z)` (metres).
    #[inline]
    pub fn crust_at(&self, x: f64, z: f64) -> f64 {
        self.state.sample_bilinear(&self.state.crust, x, z).max(0.0)
    }

    /// Bilinearly interpolated bed elevation in metres at `(x, z)`.
    #[inline]
    pub fn bed_at(&self, x: f64, z: f64) -> f64 {
        self.state.sample_bilinear(&self.state.bed, x, z)
    }

    /// Bilinearly interpolated free-surface elevation (`bed + thickness`) in
    /// metres at `(x, z)`.
    #[inline]
    pub fn surface_at(&self, x: f64, z: f64) -> f64 {
        self.bed_at(x, z) + self.thickness_at(x, z)
    }

    /// Bilinearly interpolated depth-averaged horizontal velocity `(vx, vz)` in
    /// m/s at world position `(x, z)`.
    #[inline]
    pub fn velocity_at(&self, x: f64, z: f64) -> Vec2 {
        Vec2::new(
            self.state.sample_bilinear(&self.state.vx, x, z),
            self.state.sample_bilinear(&self.state.vz, x, z),
        )
    }

    /// Total thermal power per unit area (W/m²) emitted at `(x, z)` (for
    /// caller-side coupling to `simbiguity-thermal` without a crate dependency).
    #[inline]
    pub fn heat_flux_at(&self, x: f64, z: f64) -> f64 {
        let h = self.thickness_at(x, z);
        if h <= H_DRY {
            return 0.0;
        }
        let temp = self.temperature_at(x, z);
        let crust = self.crust_at(x, z);
        total_heat_flux(temp, h, crust, &self.params)
    }
}
