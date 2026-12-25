//! Flattened cottage site pad heightfield ([`SitePad`]) and combined
//! layered terrain sampler ([`WorldHeightfield`]) for the unified walkable
//! world.

use simbiguity_math::float::sqrt;
use simbiguity_math::Vec3;
use simbiguity_render::{Heightfield, TerrainCellSample};

use crate::landscape_fields::{cliff_escarpment_offset, LandscapeSimFields, SimulatedHeightfield};
use crate::landscape_scene::ActiveHeightfield;

/// Cottage interior dimensions `(width, height, depth)` in metres.
pub const COTTAGE_SIZE: Vec3 = Vec3::new(5.0, 3.0, 4.4);

/// Front doorway opening width, metres.
pub const DOOR_WIDTH: f64 = 0.90;

/// Front doorway opening height, metres.
pub const DOOR_HEIGHT: f64 = 2.08;

/// Flat ground apron around the cottage walls, metres.
pub const SITE_PAD_APRON_M: f64 = 2.0;

/// Smooth transition band blending the flat pad back into the natural hills, metres.
pub const SITE_PAD_BLEND_M: f64 = 6.0;

/// Initial clipmap rings built in the `Core` stage (centre + 2 inner rings).
pub const CORE_CLIPMAP_LEVELS: usize = 3;

/// Total clipmap rings once streaming completes (matching `landscape`).
pub const FULL_CLIPMAP_LEVELS: usize = 7;

/// Atmospheric turbidity used for the walkable world's live sun and sky.
pub const WORLD_TURBIDITY: f64 = 2.0;

/// Half-extents `(x, z)` kept free of scattered boulders around the cottage pad.
pub const ROCK_PAD_EXCLUDE_XZ: (f64, f64) = (5.5, 5.2);

/// Flattened cottage site pad wrapping the procedural hills heightfield.
///
/// Inside the cottage footprint plus [`SITE_PAD_APRON_M`], elevation is
/// strictly constant (`pad_y`). Across [`SITE_PAD_BLEND_M`], a quintic
/// smootherstep blends the pad cleanly back into the underlying hills so
/// clipmap, colliders and surface fields share one exact ground surface.
pub struct SitePad {
    /// Underlying procedural landscape heightfield.
    pub base: ActiveHeightfield,
    /// Pad centre X, metres.
    pub center_x: f64,
    /// Pad centre Z, metres.
    pub center_z: f64,
    /// Cottage footprint half-width in X, metres.
    pub half_x: f64,
    /// Cottage footprint half-depth in Z, metres.
    pub half_z: f64,
    /// Flat apron extending outside the footprint, metres.
    pub apron_m: f64,
    /// Smooth blend distance from the apron edge to natural terrain, metres.
    pub blend_m: f64,
    /// Constant elevation of the cottage floor and apron, metres.
    pub pad_y: f64,
}

impl SitePad {
    /// Builds a site pad centred at `(0, 0)` around the cottage footprint.
    pub fn for_cottage(base: ActiveHeightfield) -> SitePad {
        let base_y = base.height_at(0.0, 0.0) + cliff_escarpment_offset(0.0, 0.0);
        SitePad {
            base,
            center_x: 0.0,
            center_z: 0.0,
            half_x: COTTAGE_SIZE.x * 0.5,
            half_z: COTTAGE_SIZE.z * 0.5,
            apron_m: SITE_PAD_APRON_M,
            blend_m: SITE_PAD_BLEND_M,
            pad_y: base_y,
        }
    }

    /// Distance from `(x, z)` outside the cottage footprint box (`0` inside).
    #[inline]
    pub fn distance_from_footprint(&self, x: f64, z: f64) -> f64 {
        let dx = ((x - self.center_x).abs() - self.half_x).max(0.0);
        let dz = ((z - self.center_z).abs() - self.half_z).max(0.0);
        sqrt(dx * dx + dz * dz)
    }

    /// Blend factor `0` on the flat pad/apron, `1` on untouched hills.
    #[inline]
    pub fn blend_factor(&self, x: f64, z: f64) -> f64 {
        let d = self.distance_from_footprint(x, z);
        if d <= self.apron_m {
            return 0.0;
        }
        let t = ((d - self.apron_m) / self.blend_m.max(1e-6)).clamp(0.0, 1.0);
        t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
    }

    fn base_elevation(&self, x: f64, z: f64) -> f64 {
        let h = self.base.height_at(x, z);
        if matches!(self.base, ActiveHeightfield::Hills(_)) {
            h + cliff_escarpment_offset(x, z)
        } else {
            h
        }
    }
}

impl Heightfield for SitePad {
    #[inline(never)]
    fn height_at(&self, x: f64, z: f64) -> f64 {
        let s = self.blend_factor(x, z);
        if s <= 0.0 {
            self.pad_y
        } else if s >= 1.0 {
            self.base_elevation(x, z)
        } else {
            let h = self.base_elevation(x, z);
            self.pad_y + (h - self.pad_y) * s
        }
    }
}

/// Combined world heightfield pairing [`SitePad`] with optional streamed
/// [`LandscapeSimFields`].
pub struct WorldHeightfield<'a> {
    /// Cottage site pad over procedural hills.
    pub pad: &'a SitePad,
    /// Precomputed watershed/moisture/snow fields once the `Fields` stage lands.
    pub fields: Option<&'a LandscapeSimFields>,
}

impl Heightfield for WorldHeightfield<'_> {
    #[inline(never)]
    fn height_at(&self, x: f64, z: f64) -> f64 {
        self.pad.height_at(x, z)
    }

    #[inline(never)]
    fn terrain_sample_at(&self, x: f64, z: f64, spacing: f64) -> Option<TerrainCellSample> {
        let s = self.pad.blend_factor(x, z);
        let pad_gravel = (1.0 - s) as f32;
        if let Some(fields) = self.fields {
            let sim = SimulatedHeightfield {
                base: &self.pad.base,
                fields,
            };
            let mut sample = sim.terrain_sample_at(x, z, spacing)?;
            sample.elevation = self.pad.height_at(x, z) as f32;
            sample.slope *= s as f32;
            sample.path = sample.path.max(pad_gravel * 0.85);
            Some(sample)
        } else {
            let elev = self.pad.height_at(x, z);
            let step = spacing.max(1.5);
            let hx =
                (self.pad.height_at(x + step, z) - self.pad.height_at(x - step, z)) / (2.0 * step);
            let hz =
                (self.pad.height_at(x, z + step) - self.pad.height_at(x, z - step)) / (2.0 * step);
            let n = Vec3::new(-hx, 1.0, -hz).normalize().unwrap_or(Vec3::Y);
            let slope = sqrt((1.0 - n.y * n.y).max(0.0)) as f32;
            Some(TerrainCellSample {
                elevation: elev as f32,
                slope,
                moisture: 0.45,
                snow: (((elev as f32) - 185.0) / 55.0).clamp(0.0, 1.0),
                flow: 0.0,
                sediment: 0.0,
                path: pad_gravel * 0.85,
                strata: 255,
            })
        }
    }
}
