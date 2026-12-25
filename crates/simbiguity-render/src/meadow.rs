//! Shared procedural meadow builder: curved multi-blade clumps, clumped spatial
//! scatter, and Beer–Lambert ground-cover sizing.
//!
//! ## Ground cover and the Beer–Lambert gap fraction
//!
//! Looking into a random field of grass blades at elevation angle `θ` above the
//! horizontal, each blade of width `w` and height `h` presents a projected area
//! `a_proj = w · h · cos(θ)` perpendicular to the sightline. For a field with
//! `n` blades per square metre, the probability that a random sightline slips
//! between every blade and hits bare soil (the **gap fraction**) follows the
//! Beer–Lambert exponential law:
//!
//! ```text
//! P_gap(θ) = exp(−n · a_proj)
//! cover(θ) = 1 − exp(−n · a_proj)
//! ```
//!
//! Inverting that relation gives the blade density required to achieve a target
//! ground cover `c ∈ (0, 1)` at camera elevation `θ`:
//!
//! ```text
//! n(c, θ) = −ln(1 − c) / (w · h · cos(θ))
//! ```
//!
//! ## Why clumped placement looks natural
//!
//! Real meadow grasses grow from tillering tussocks rather than uniform grids
//! or independent Poisson darts. Scattering parent clump centres first and then
//! placing jittered child clumps around each parent (a Thomas-process cluster
//! field) produces organic tufts, subtle shadow pockets, and natural patch-scale
//! colour variation while preserving deterministic reproducibility from a single
//! seed.

mod cover;
mod mesh;
mod scatter;

#[cfg(test)]
mod tests;

use simbiguity_math::float::{clamp_f64, cos, exp, ln, round};

pub use cover::estimate_meadow_cover;
pub use mesh::{build_blade_clump_mesh, build_blade_clump_mesh_shaped};
pub use scatter::scatter_meadow;

/// Default distance (metres) at which width-compensated distance thinning begins
/// on a [`crate::GrassLayer`].
pub const DEFAULT_GRASS_THIN_START: f64 = 28.0;

/// Default base blade width divided by blade height (`w / h`) baked into
/// [`build_blade_clump_mesh`].
pub const DEFAULT_BLADE_WIDTH_RATIO: f64 = 0.082;

/// Default horizontal clump fan radius divided by blade height baked into
/// [`build_blade_clump_mesh`].
pub const DEFAULT_CLUMP_RADIUS_RATIO: f64 = 0.55;

/// Circular ground exclusion zone (such as a tree trunk collar) where grass
/// clumps are not placed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeadowExclusion {
    /// Centre `(x, z)` in world metres.
    pub center_xz: [f64; 2],
    /// Exclusion radius in metres.
    pub radius: f64,
}

impl MeadowExclusion {
    /// Creates a circular exclusion centred at `(x, z)` with `radius` metres.
    pub const fn new(x: f64, z: f64, radius: f64) -> Self {
        Self {
            center_xz: [x, z],
            radius,
        }
    }

    /// Returns `true` when world point `(x, z)` lies strictly inside this circle.
    #[inline]
    pub fn contains(&self, x: f64, z: f64) -> bool {
        let dx = x - self.center_xz[0];
        let dz = z - self.center_xz[1];
        dx * dx + dz * dz < self.radius * self.radius
    }
}

/// Physical specification of a clumped, Beer–Lambert-sized grass meadow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeadowSpec {
    /// World-space minimum corner `(min_x, min_z)` of the meadow rectangle, metres.
    pub origin_xz: [f64; 2],
    /// World-space extent `(span_x, span_z)` of the meadow rectangle, metres.
    pub span_xz: [f64; 2],
    /// Target fractional ground cover `∈ (0, 1)` at [`Self::view_elevation_rad`].
    pub target_cover: f64,
    /// Typical camera elevation angle above horizontal, radians.
    pub view_elevation_rad: f64,
    /// Blade base width range `[min, max]`, metres.
    pub blade_width_m: [f64; 2],
    /// Blade height range `[min, max]`, metres.
    pub blade_height_m: [f64; 2],
    /// Number of blades baked into each clump mesh.
    pub blades_per_clump: u32,
    /// Characteristic scatter radius of children around each parent tussock, metres.
    /// Set to `0.0` for unclustered Poisson scatter.
    pub clump_radius_m: f64,
    /// Number of child clump instances spawned per parent tussock.
    pub children_per_parent: u32,
    /// Hard upper bound on generated clump instances.
    pub max_instances: usize,
    /// Base linear RGB grass albedo before per-clump shade and dry-tip variation.
    pub base_tint: [f32; 3],
    /// Fraction `∈ [0, 1]` of clumps blended toward sun-cured golden-straw tones.
    pub dry_tip_fraction: f32,
    /// Deterministic RNG seed.
    pub seed: u64,
}

impl MeadowSpec {
    /// Ground area covered by the meadow rectangle, square metres.
    #[inline]
    pub fn area_m2(&self) -> f64 {
        self.span_xz[0].max(0.0) * self.span_xz[1].max(0.0)
    }

    /// Mean blade base width across `[min, max]`, metres.
    #[inline]
    pub fn mean_blade_width_m(&self) -> f64 {
        0.5 * (self.blade_width_m[0] + self.blade_width_m[1])
    }

    /// Mean blade height across `[min, max]`, metres.
    #[inline]
    pub fn mean_blade_height_m(&self) -> f64 {
        0.5 * (self.blade_height_m[0] + self.blade_height_m[1])
    }

    /// Mean blade area projected along a sightline at `elevation_rad` above the
    /// horizontal: `a_proj = w · h · cos(elevation_rad)` (square metres).
    #[inline]
    pub fn blade_projected_area(&self, elevation_rad: f64) -> f64 {
        let el = clamp_f64(elevation_rad, 0.0, core::f64::consts::FRAC_PI_2 - 1e-4);
        let c = cos(el).max(1e-4);
        self.mean_blade_width_m().max(0.0) * self.mean_blade_height_m().max(0.0) * c
    }

    /// Analytic Beer–Lambert ground cover `1 − exp(−n · a_proj)` for `blades_per_m2`
    /// viewed at `elevation_rad` above the horizontal.
    #[inline]
    pub fn beer_lambert_cover(&self, blades_per_m2: f64, elevation_rad: f64) -> f64 {
        let n = blades_per_m2.max(0.0);
        let a = self.blade_projected_area(elevation_rad);
        1.0 - exp(-n * a)
    }

    /// Inverts Beer–Lambert (`cover = 1 − exp(−n · a_proj)`) to return the blade
    /// density `n` (blades per square metre) needed to reach `cover` at
    /// `elevation_rad` above the horizontal.
    #[inline]
    pub fn density_for_cover(&self, cover: f64, elevation_rad: f64) -> f64 {
        let a = self.blade_projected_area(elevation_rad);
        if a <= 1e-12 || cover <= 0.0 {
            return 0.0;
        }
        let c = clamp_f64(cover, 0.0, 0.9999);
        -ln(1.0 - c) / a
    }

    /// Number of clump instances required to hit [`Self::target_cover`] over
    /// [`Self::area_m2`], clamped to [`Self::max_instances`].
    #[inline]
    pub fn clump_count(&self) -> usize {
        let area = self.area_m2();
        if area <= 0.0 || self.max_instances == 0 {
            return 0;
        }
        let n_blades = self.density_for_cover(self.target_cover, self.view_elevation_rad);
        let per_clump = f64::from(self.blades_per_clump.max(1));
        let desired = round((n_blades * area) / per_clump).max(0.0) as usize;
        desired.min(self.max_instances)
    }
}
