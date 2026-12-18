//! Per-material surface weather participation (`MaterialWeather`) and
//! `simbiguity-materials` open-porosity mapping.

use simbiguity_materials::find as find_material;
use simbiguity_math::float::{clamp_f32, clamp_f64, exp};

/// Per-material response to [`super::SurfaceWeather`]. Defaults to
/// [`MaterialWeather::NONE`] (`exposure = 0`) so interior or opt-out materials
/// stay untouched.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MaterialWeather {
    /// Optical darkening porosity (`0..=1`): `0.0` for sealed glass, metal and
    /// polished stone; up to `1.0` for highly porous sandstone, wood and soil.
    pub porosity: f32,
    /// Sky and weather exposure (`0..=1`): `0.0` = sheltered/indoor, `1.0` =
    /// fully open to rain, snow and drying wind.
    pub exposure: f32,
    /// Standing-water pooling capacity (`0..=1`): `1.0` for streets, paving and
    /// flat ledges; `0.0` for walls, steep roofs and draining mesh.
    pub puddle_capacity: f32,
    /// Dust and crevice grime retention (`0..=1`).
    pub dust_retention: f32,
    /// Raindrops and streaking sensitivity on transparent panes (`0..=1`).
    pub glass_rain: f32,
    /// When `true`, upward faces at `puddle_level = 1` form a continuous mirror
    /// sheet without hollow noise (useful for explicit puddles and reference
    /// path-tracer parity).
    pub full_puddle_sheet: bool,
}

impl MaterialWeather {
    /// No weather participation (sheltered interior default).
    pub const NONE: MaterialWeather = MaterialWeather {
        porosity: 0.0,
        exposure: 0.0,
        puddle_capacity: 0.0,
        dust_retention: 0.0,
        glass_rain: 0.0,
        full_puddle_sheet: false,
    };

    /// Exposed outdoor material with the given optical `porosity` (`0..=1`).
    pub fn outdoor(porosity: f32) -> MaterialWeather {
        MaterialWeather {
            porosity: clamp_f32(porosity, 0.0, 1.0),
            exposure: 1.0,
            puddle_capacity: 0.0,
            dust_retention: 0.7,
            glass_rain: 0.0,
            full_puddle_sheet: false,
        }
    }

    /// Builds outdoor weather response from a `simbiguity-materials` catalog
    /// id, reading its cited open porosity via [`catalog_porosity`].
    #[inline(never)]
    pub fn for_catalog(material_id: &str, exposure: f32) -> MaterialWeather {
        MaterialWeather {
            porosity: catalog_porosity(material_id) as f32,
            exposure: clamp_f32(exposure, 0.0, 1.0),
            puddle_capacity: 0.0,
            dust_retention: 0.7,
            glass_rain: 0.0,
            full_puddle_sheet: false,
        }
    }

    /// Rain-exposed transparent window glass carrying droplets and streaks.
    pub fn wet_glass(exposure: f32) -> MaterialWeather {
        MaterialWeather {
            porosity: 0.0,
            exposure: clamp_f32(exposure, 0.0, 1.0),
            puddle_capacity: 0.0,
            dust_retention: 0.0,
            glass_rain: 1.0,
            full_puddle_sheet: false,
        }
    }

    /// Sets puddle pooling capacity (`0..=1`).
    pub fn with_puddle_capacity(mut self, capacity: f32) -> MaterialWeather {
        self.puddle_capacity = clamp_f32(capacity, 0.0, 1.0);
        self
    }

    /// Sets dust and crevice grime retention (`0..=1`).
    pub fn with_dust_retention(mut self, retention: f32) -> MaterialWeather {
        self.dust_retention = clamp_f32(retention, 0.0, 1.0);
        self
    }

    /// Sets glass rain-streak intensity multiplier (`0..=1`).
    pub fn with_glass_rain(mut self, strength: f32) -> MaterialWeather {
        self.glass_rain = clamp_f32(strength, 0.0, 1.0);
        self
    }

    /// Enables or disables continuous mirror-sheet puddles (bypassing hollow
    /// noise when `puddle_level` fills the surface).
    pub const fn with_full_puddle_sheet(mut self, full: bool) -> MaterialWeather {
        self.full_puddle_sheet = full;
        self
    }

    /// `true` when this material participates in surface weather or glass rain.
    pub fn is_active(&self) -> bool {
        self.exposure > 0.0 || self.dust_retention > 0.0 || self.glass_rain > 0.0
    }
}

impl Default for MaterialWeather {
    fn default() -> MaterialWeather {
        MaterialWeather::NONE
    }
}

/// Maps a `simbiguity-materials` catalog entry's cited open porosity `φ` onto
/// the optical darkening porosity scale `0..=1` (`1 - exp(-φ / 0.25)`).
///
/// Sealed non-porous materials (`glass`, `marble`, `granite`, `slate`,
/// `porcelain`) and all metals return strictly `0.0`. Strictly monotonic in
/// physical open porosity `φ`.
#[inline(never)]
pub fn catalog_porosity(material_id: &str) -> f64 {
    let Ok(entry) = find_material(material_id) else {
        return 0.0;
    };
    if entry.metal {
        return 0.0;
    }
    match entry.porous {
        Some(p) if p.porosity.value > 0.0 => {
            clamp_f64(1.0 - exp(-p.porosity.value / 0.25), 0.0, 1.0)
        }
        _ => 0.0,
    }
}
