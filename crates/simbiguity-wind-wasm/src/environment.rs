//! Outdoor atmosphere, layered terrain heightfield adapter, forest stand
//! attachment, and meadow grass layer setup for `simbiguity-wind-wasm`.

#[cfg(not(target_arch = "wasm32"))]
use core::cell::RefCell;
use std::vec::Vec;

use simbiguity_math::float::{clamp_f64, cos, sin, sin_cos, sqrt};
use simbiguity_math::Vec3;
use simbiguity_plants::{GrassBlade, GrassField};
use simbiguity_render::{
    apply_outdoor_atmosphere, eval_ground_layers, GrassLayer, GroundFieldSample,
    GroundLayerWeights, Heightfield, InstanceSet, InstanceTransform, Maps, Material, MeshId, Scene,
};
use simbiguity_sky::atmosphere::{aerosol_depth, rayleigh_depth, sunlight, WAVELENGTHS};
use simbiguity_sky::sun::solar_position;
use simbiguity_sky::{Place, UtcDateTime};
use simbiguity_wind::WindField;

use crate::geometry::{
    build_tree_canopy_mesh, build_tree_trunk_mesh, collect_forest_instances,
    project_grass_instances,
};
use crate::presets::{
    render_xz_to_world, PresetTerrain, SceneKind, CELL_SIZE_M, GRID_N, METRES_PER_UNIT,
    VERTICAL_EXAGGERATION, WORLD_SPAN_M,
};

#[cfg(not(target_arch = "wasm32"))]
const HEIGHT_CACHE_SIZE: usize = 2048;
#[cfg(not(target_arch = "wasm32"))]
const HEIGHT_CACHE_MASK: usize = HEIGHT_CACHE_SIZE - 1;

/// Layered terrain clipmap heightfield adapter over a [`WindField`] and its
/// [`PresetTerrain`] land-cover map, with a tiny direct-mapped height cache on
/// native targets so finite-difference slope queries reuse neighbor heights
/// evaluated across the clipmap scan.
pub(crate) struct WindGroundHeightfield<'a> {
    pub wind_field: &'a WindField,
    pub terrain: &'a PresetTerrain,
    pub kind: SceneKind,
    #[cfg(not(target_arch = "wasm32"))]
    height_cache: RefCell<Vec<(u64, u64, f64)>>,
}

impl<'a> WindGroundHeightfield<'a> {
    pub(crate) fn new(
        wind_field: &'a WindField,
        terrain: &'a PresetTerrain,
        kind: SceneKind,
    ) -> Self {
        Self {
            wind_field,
            terrain,
            kind,
            #[cfg(not(target_arch = "wasm32"))]
            height_cache: RefCell::new(std::vec![(u64::MAX, u64::MAX, 0.0); HEIGHT_CACHE_SIZE]),
        }
    }

    #[inline]
    fn eval_height(&self, rx: f64, rz: f64) -> f64 {
        #[cfg(not(target_arch = "wasm32"))]
        let (kx, kz, slot) = {
            let kx = rx.to_bits();
            let kz = rz.to_bits();
            let slot = ((kx.wrapping_mul(0x9E37_79B9_7F4A_7C15)
                ^ kz.wrapping_mul(0xBF58_476D_1CE4_E5B9))
                >> 53) as usize
                & HEIGHT_CACHE_MASK;
            let cache = self.height_cache.borrow();
            let entry = cache[slot];
            if entry.0 == kx && entry.1 == kz {
                return entry.2;
            }
            (kx, kz, slot)
        };
        let (wx, wz) = render_xz_to_world(rx, rz);
        let inside = (0.0..=WORLD_SPAN_M).contains(&wx) && (0.0..=WORLD_SPAN_M).contains(&wz);
        let cx = clamp_f64(wx, 0.0, WORLD_SPAN_M);
        let cz = clamp_f64(wz, 0.0, WORLD_SPAN_M);
        let h_m = self.wind_field.terrain_height_at(cx, cz);
        let base_y = (h_m * VERTICAL_EXAGGERATION) / METRES_PER_UNIT;
        let y = if !inside {
            let ox = (wx - cx) / METRES_PER_UNIT;
            let oz = (wz - cz) / METRES_PER_UNIT;
            let d2 = ox * ox + oz * oz;
            let fade = if d2 >= 64.0 {
                1.0
            } else {
                clamp_f64(sqrt(d2) / 8.0, 0.0, 1.0)
            };
            let hills =
                (1.8 * sin(rx * 0.032 + rz * 0.025) + 1.1 * cos(rx * 0.058 - rz * 0.044)) * fade;
            (base_y + hills).clamp(-3.0, 22.0)
        } else {
            base_y
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.height_cache.borrow_mut()[slot] = (kx, kz, y);
        }
        y
    }

    fn sample_world(&self, rx: f64, rz: f64, need_moisture: bool) -> (f64, f32) {
        let y = self.eval_height(rx, rz);
        if !need_moisture {
            return (y, 0.46);
        }
        let (wx, wz) = render_xz_to_world(rx, rz);
        if !((0.0..=WORLD_SPAN_M).contains(&wx) && (0.0..=WORLD_SPAN_M).contains(&wz)) {
            return (y, 0.44);
        }
        let ix = clamp_f64(wx / CELL_SIZE_M - 0.5, 0.0, (GRID_N - 1) as f64) as usize;
        let iz = clamp_f64(wz / CELL_SIZE_M - 0.5, 0.0, (GRID_N - 1) as f64) as usize;
        let z0 = self.terrain.base_z0[iz * GRID_N + ix];
        let forest_floor = if z0 > 0.25 { 0.62 } else { 0.46 };
        (y, forest_floor)
    }
}

impl Heightfield for WindGroundHeightfield<'_> {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        self.sample_world(x, z, false).0
    }

    fn ground_layers_at(&self, x: f64, z: f64, spacing: f64) -> Option<GroundLayerWeights> {
        let s = spacing.max(0.1);
        let (y, moist) = self.sample_world(x, z, true);
        let hx = (self.height_at(x + s, z) - self.height_at(x - s, z)) / (2.0 * s);
        let hz = (self.height_at(x, z + s) - self.height_at(x, z - s)) / (2.0 * s);
        let n = Vec3::new(-hx, 1.0, -hz).normalize().unwrap_or(Vec3::Y);
        let slope = sqrt((1.0 - n.y * n.y).max(0.0)) as f32;
        let elev_m = (y as f32) * 24.0 + 38.0;
        let ridge_dry = if self.kind == SceneKind::WindOverRidge && elev_m > 95.0 {
            0.22
        } else {
            moist
        };
        Some(eval_ground_layers(&GroundFieldSample {
            elevation: elev_m,
            slope: (slope * 1.4).clamp(0.0, 1.0),
            moisture: ridge_dry,
            ..GroundFieldSample::default()
        }))
    }
}

/// Updates the scene's layered terrain clipmap from `wind_field` and `terrain`,
/// optionally invalidating existing levels first (needed after roughness edits).
pub(crate) fn update_wind_clipmap(
    scene: &mut Scene,
    wind_field: &WindField,
    terrain: &PresetTerrain,
    kind: SceneKind,
    invalidate: bool,
) {
    let hf = WindGroundHeightfield::new(wind_field, terrain, kind);
    if let Some(t) = scene.terrain.as_mut() {
        if invalidate {
            t.clipmap.invalidate();
        }
        t.clipmap.update_layered(0.0, 0.0, &hf);
    }
}

/// Configures the outdoor sky dome, sun light, and atmospheric optical depths
/// for `kind`.
pub(crate) fn apply_wind_sky(scene: &mut Scene, kind: SceneKind) {
    let (hour, turb, sky_col) = match kind {
        SceneKind::CalmMorning => (8.8, 2.0, [0.34f32, 0.58, 0.96]),
        SceneKind::GustyAfternoon => (14.4, 2.5, [0.28f32, 0.54, 0.95]),
        SceneKind::WindOverRidge => (15.6, 2.3, [0.30f32, 0.54, 0.94]),
        SceneKind::ForestEdge => (10.5, 2.1, [0.26f32, 0.55, 0.96]),
    };
    let (elev, azim) = match (Place::new(45.0, 0.0), UtcDateTime::new(2025, 4, 15, hour)) {
        (Ok(place), Ok(dt)) => match solar_position(&dt, &place) {
            Ok(p) => (p.elevation.max(18.0), p.azimuth),
            Err(_) => (38.0, 165.0),
        },
        _ => (38.0, 165.0),
    };
    let (se, ce) = sin_cos(elev.to_radians());
    let (sa, ca) = sin_cos((azim - 125.0).to_radians());
    let sun_dir = Vec3::new(ce * sa, se, ce * ca)
        .normalize()
        .unwrap_or(Vec3::Y);
    let sun = sunlight(elev, turb).ok();
    let sun_color = sun.map_or([1.0, 0.96, 0.88], |s| {
        [s.color[0] as f32, s.color[1] as f32, s.color[2] as f32]
    });
    let sun_lux = sun.map_or(62_000.0, |s| s.lux.clamp(42_000.0, 88_000.0));
    let sky_lux = 8_400.0;
    let tau_r = [
        rayleigh_depth(WAVELENGTHS[0]),
        rayleigh_depth(WAVELENGTHS[1]),
        rayleigh_depth(WAVELENGTHS[2]),
    ];
    let tau_a = [
        aerosol_depth(WAVELENGTHS[0], turb),
        aerosol_depth(WAVELENGTHS[1], turb),
        aerosol_depth(WAVELENGTHS[2], turb),
    ];
    apply_outdoor_atmosphere(
        scene, sun_dir, sun_lux, sun_color, sky_lux, sky_col, tau_r, tau_a, turb, 13.45, 1,
    );
}

/// Attaches instanced conifer trunks and canopies to `scene` when `terrain`
/// contains forest cells.
pub(crate) fn attach_forest_stand(scene: &mut Scene, terrain: &PresetTerrain) {
    let forest_instances = collect_forest_instances(terrain);
    if forest_instances.is_empty() {
        return;
    }
    let canopy_mesh = scene.add_mesh(build_tree_canopy_mesh());
    let trunk_mesh = scene.add_mesh(build_tree_trunk_mesh());
    let trunk_instances: Vec<_> = forest_instances
        .iter()
        .map(|t| InstanceTransform {
            tint: [0.24, 0.16, 0.10, 1.0],
            ..*t
        })
        .collect();
    scene.add_instance_set(InstanceSet {
        mesh: trunk_mesh,
        material: Material::textured(Maps::NONE, 0.90, 0.0),
        transforms: trunk_instances,
        lods: Vec::new(),
        impostor: None,
        casts_shadow: false,
    });
    scene.add_instance_set(InstanceSet {
        mesh: canopy_mesh,
        material: Material::textured(Maps::NONE, 0.78, 0.0),
        transforms: forest_instances,
        lods: Vec::new(),
        impostor: None,
        casts_shadow: false,
    });
}

/// Builds the GPU-instanced [`GrassLayer`] projected onto `terrain` with an
/// initial packed bend texture.
pub(crate) fn build_grass_layer(
    grass_mesh: MeshId,
    grass_field: &GrassField,
    grass_blades: &[GrassBlade],
    wind_field: &WindField,
    terrain: &PresetTerrain,
) -> GrassLayer {
    let grass_transforms = project_grass_instances(grass_blades, wind_field, terrain);
    let cfg = grass_field.config();
    let mut bend_texels = Vec::with_capacity(cfg.cols * cfg.rows);
    grass_field.pack_bend_rgba8(&mut bend_texels);
    GrassLayer {
        mesh: grass_mesh,
        material: Material::textured(Maps::NONE, 0.60, 0.0).with_transmission_diffuse(0.32),
        origin_xz: [cfg.origin_xz.x, cfg.origin_xz.y],
        span_xz: [cfg.span_xz.x, cfg.span_xz.y],
        max_bend: 0.92,
        thin_start: 28.0,
        grid_width: cfg.cols as u32,
        grid_height: cfg.rows as u32,
        bend_texels,
        transforms: grass_transforms,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::build_grass_tuft_mesh;
    use crate::presets::{build_preset_terrain, build_wind_field};
    use simbiguity_math::Vec2;
    use simbiguity_plants::GrassConfig;

    /// Verifies `WindGroundHeightfield` samples finite terrain heights and
    /// ground layers both inside and outside the simulated landscape bounds.
    #[test]
    fn wind_ground_heightfield_samples_inside_and_outside_bounds() {
        let terrain = build_preset_terrain(SceneKind::WindOverRidge, 0.03);
        let wf =
            build_wind_field(SceneKind::WindOverRidge, &terrain, 11.0, 270.0).expect("ridge field");
        let hf = WindGroundHeightfield::new(&wf, &terrain, SceneKind::WindOverRidge);
        let y_crest = hf.height_at(0.0, 0.0);
        let y_outer = hf.height_at(60.0, 60.0);
        assert!(y_crest.is_finite() && y_crest > 0.0);
        assert!(y_outer.is_finite());
        assert!(hf.ground_layers_at(0.0, 0.0, 1.0).is_some());
        assert!(hf.ground_layers_at(60.0, 60.0, 0.01).is_some());
    }

    /// Verifies `apply_wind_sky`, `attach_forest_stand`, and `build_grass_layer`
    /// populate scene atmosphere, forest instances only on forested presets,
    /// and a packed grass layer matching the grid dimensions.
    #[test]
    fn environment_helpers_populate_sky_forest_and_grass_layer() {
        for kind in [
            SceneKind::CalmMorning,
            SceneKind::GustyAfternoon,
            SceneKind::WindOverRidge,
            SceneKind::ForestEdge,
        ] {
            let mut scene = Scene::new();
            apply_wind_sky(&mut scene, kind);
            let terrain = build_preset_terrain(kind, kind.default_roughness_m());
            attach_forest_stand(&mut scene, &terrain);
            if kind == SceneKind::ForestEdge {
                assert_eq!(scene.instance_sets.len(), 2);
            } else {
                assert!(scene.instance_sets.is_empty());
            }
        }

        let terrain = build_preset_terrain(SceneKind::CalmMorning, 0.03);
        let wf =
            build_wind_field(SceneKind::CalmMorning, &terrain, 3.0, 265.0).expect("calm field");
        let cfg = GrassConfig {
            cols: 4,
            rows: 4,
            origin_xz: Vec2::new(-10.0, -10.0),
            span_xz: Vec2::new(20.0, 20.0),
            blade_frequency_hz: 2.2,
            damping_ratio: 0.36,
            drag_sensitivity: 0.016,
        };
        let grass = GrassField::new(cfg).expect("grass");
        let blades = grass.generate_blades(1, 101, [0.22, 0.48, 0.14], &[]);
        let mut scene = Scene::new();
        let mesh_id = scene.add_mesh(build_grass_tuft_mesh());
        let layer = build_grass_layer(mesh_id, &grass, &blades, &wf, &terrain);
        assert_eq!(layer.grid_width, 4);
        assert_eq!(layer.grid_height, 4);
        assert_eq!(layer.bend_texels.len(), 16);
        assert!(!layer.transforms.is_empty());

        // `update_wind_clipmap` is a safe no-op without terrain and refreshes when attached.
        update_wind_clipmap(&mut scene, &wf, &terrain, SceneKind::CalmMorning, true);
    }
}
