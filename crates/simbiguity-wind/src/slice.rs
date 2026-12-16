//! Horizontal 2D field-sampling view over a [`WindField`].

use simbiguity_core::VectorField2;
use simbiguity_math::{Vec2, Vec3};

use crate::WindField;

/// Borrowed horizontal 2D slice of a [`WindField`]'s steady base flow at a
/// fixed height above local ground level (`agl_m`), implementing [`VectorField2`].
#[derive(Debug, Clone, Copy)]
pub struct WindSlice<'a> {
    field: &'a WindField,
    agl_m: f64,
}

impl WindSlice<'_> {
    /// Height above local terrain surface (metres) at which this slice samples.
    #[inline]
    pub const fn height_agl_m(&self) -> f64 {
        self.agl_m
    }
}

impl VectorField2 for WindSlice<'_> {
    #[inline]
    fn sample(&self, x_m: f64, z_m: f64) -> Vec2 {
        let y_m = self.field.terrain_height_at(x_m, z_m) + self.agl_m;
        let v = self.field.mean_wind_at(Vec3::new(x_m, y_m, z_m));
        Vec2::new(v.x, v.z)
    }
}

impl WindField {
    /// Returns a [`VectorField2`] view of the steady base horizontal wind
    /// `(vx, vz)` at height `agl_m` metres above local terrain elevation.
    #[inline]
    pub fn horizontal_at_height(&self, agl_m: f64) -> WindSlice<'_> {
        WindSlice { field: self, agl_m }
    }
}
