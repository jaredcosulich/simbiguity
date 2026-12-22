//! Satellite-style Earth coastline heightfield and layered clipmap setup for
//! [`crate::HurricaneView`].

use simbiguity_math::float::{abs, clamp_f64, cos, exp, sin, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::{
    attach_layered_ground, eval_ground_layers, ClipmapConfig, GroundFieldSample,
    GroundLayerWeights, Heightfield, Scene,
};

use crate::coast_scene::{coast_height_at, coast_shore_x};
use crate::presets::COAST_X_PHYS_M;
use crate::scene::{SCENE_HALF_M, SCENE_PER_PHYS};

/// Satellite-style Earth coastline heightfield driven by storm latitude,
/// coastal shelf geometry, vegetation, subtropical desert belts, and highlands.
pub(crate) struct EarthCoastHeightfield {
    pub lat_deg: f64,
}

impl EarthCoastHeightfield {
    #[inline]
    fn biome_color(lat_abs: f64, dist_inland: f64, elev: f64, x: f64, z: f64) -> ([f32; 3], f32) {
        // Multi-octave orbital satellite detail (coastal basins, river valleys, arid plateaus).
        let n1 = 0.5 + 0.5 * sin(x * 0.00055 + z * 0.00041 + 0.8 * cos(z * 0.00027));
        let n2 = 0.5 + 0.5 * cos(x * 0.0014 - z * 0.0011 + 0.6 * sin(x * 0.0007));
        let n3 = 0.5 + 0.5 * sin(x * 0.0031 + z * 0.0027 - 0.5 * cos(z * 0.0019));
        let n4 = 0.5 + 0.5 * cos(x * 0.0062 - z * 0.0054 + 0.4 * sin(x * 0.0041));
        let patch = 0.40 * n1 + 0.30 * n2 + 0.20 * n3 + 0.10 * n4;

        if dist_inland < -20.0 {
            // Shallow turquoise continental shelf (submerged below OceanLayer at y = 0).
            return ([0.03, 0.24, 0.30], 0.35);
        }
        if dist_inland < 320.0 {
            // Golden sandy barrier beaches and coastal dunes.
            let t = clamp_f64(dist_inland / 320.0, 0.0, 1.0);
            let r = 0.48 - 0.16 * t + 0.06 * patch;
            let g = 0.40 - 0.12 * t + 0.05 * patch;
            let b = 0.24 - 0.08 * t + 0.03 * patch;
            return ([r as f32, g as f32, b as f32], 0.78);
        }

        // Latitude-driven Earth biomes: tropical rainforest -> savanna -> subtropical desert -> temperate.
        let desert_band = exp(-((lat_abs - 26.5) / 7.2) * ((lat_abs - 26.5) / 7.2));
        let tropic = 1.0 - clamp_f64((lat_abs - 14.0) / 14.0, 0.0, 1.0);
        let inland_dry = clamp_f64((dist_inland - 900.0) / 5200.0, 0.0, 1.0);
        let aridity = clamp_f64(
            desert_band * (0.42 + 0.58 * inland_dry) + 0.34 * (patch - 0.48),
            0.0,
            1.0,
        );

        // Deep emerald rainforest vs olive woodland vs warm ochre-tan desert with river corridors.
        let river_band = exp(-((n2 - 0.5) / 0.08) * ((n2 - 0.5) / 0.08)) * 0.35;
        let veg_r = (0.025 + 0.055 * (1.0 - tropic) + 0.045 * n3) * (1.0 - river_band);
        let veg_g = (0.090 + 0.055 * tropic + 0.065 * n3) * (1.0 - 0.3 * river_band);
        let veg_b = (0.024 + 0.018 * n4) * (1.0 - 0.2 * river_band);

        let des_r = 0.36 + 0.14 * patch - 0.05 * n4;
        let des_g = 0.25 + 0.10 * patch - 0.04 * n4;
        let des_b = 0.13 + 0.06 * patch - 0.02 * n4;

        let mut r = veg_r * (1.0 - aridity) + des_r * aridity;
        let mut g = veg_g * (1.0 - aridity) + des_g * aridity;
        let mut b = veg_b * (1.0 - aridity) + des_b * aridity;

        // Interior mountain ridges shift toward weathered highland rock & brown foothills.
        let mtn = clamp_f64((elev - 155.0) / 145.0, 0.0, 1.0);
        r = r * (1.0 - mtn * 0.68) + (0.20 + 0.09 * n3) * (mtn * 0.68);
        g = g * (1.0 - mtn * 0.68) + (0.17 + 0.07 * n3) * (mtn * 0.68);
        b = b * (1.0 - mtn * 0.68) + (0.14 + 0.05 * n3) * (mtn * 0.68);

        let rough = (0.76 + 0.14 * aridity) as f32;
        ([r as f32, g as f32, b as f32], rough)
    }
}

impl Heightfield for EarthCoastHeightfield {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        coast_height_at(x, z)
    }

    fn ground_layers_at(&self, x: f64, z: f64, spacing: f64) -> Option<GroundLayerWeights> {
        let s = spacing.max(20.0);
        let h = self.height_at(x, z);
        let hx = (self.height_at(x + s, z) - self.height_at(x - s, z)) / (2.0 * s);
        let hz = (self.height_at(x, z + s) - self.height_at(x, z - s)) / (2.0 * s);
        let n = Vec3::new(-hx, 1.0, -hz).normalize().unwrap_or(Vec3::Y);
        let slope = sqrt((1.0 - n.y * n.y).max(0.0)) as f32;
        let dist_inland = x - coast_shore_x(z);
        // Span ~8 degrees of latitude across the orbital coastline vista.
        let lat_abs = abs(self.lat_deg - z / 3200.0);
        let (rgb, rough) = Self::biome_color(lat_abs, dist_inland, h, x, z);
        let is_beach = (0.0..340.0).contains(&dist_inland);
        let sand_cover = if is_beach {
            1.0
        } else if dist_inland > 340.0 && lat_abs > 21.0 && lat_abs < 34.0 {
            0.45
        } else {
            0.0
        };
        Some(eval_ground_layers(&GroundFieldSample {
            elevation: (h as f32).max(0.0),
            slope: (slope * 3.5).clamp(0.0, 1.0),
            moisture: if lat_abs < 20.0 { 0.68 } else { 0.30 },
            sand_cover,
            custom_tint: Some((rgb, 0.78)),
            custom_roughness: Some(rough),
            ..GroundFieldSample::default()
        }))
    }
}

pub(crate) fn attach_coast_ground(scene: &mut Scene, lat_deg: f64) {
    let cfg = ClipmapConfig {
        grid_size: 40,
        levels: 5,
        base_spacing: 220.0,
        min_height: -80.0,
        max_height: 460.0,
    };
    attach_layered_ground(scene, cfg, SCENE_HALF_M * 3.0, 0.008, 64, 128, 704);
    let hf = EarthCoastHeightfield { lat_deg };
    let cx = COAST_X_PHYS_M * SCENE_PER_PHYS + 1_600.0;
    if let Some(t) = scene.terrain.as_mut() {
        t.clipmap.update_layered(cx, 0.0, &hf);
    }
}
