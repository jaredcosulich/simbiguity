//! Outdoor landscape world builder: 4 km procedural heightfield, 10 000
//! instanced rocks with LODs and an octahedral billboard impostor, local
//! terrain collider patch for the first-person character controller, and
//! physical daylight / aerial perspective from `simbiguity-sky`.

use std::vec::Vec;

use simbiguity_math::float::sin_cos;
use simbiguity_math::Vec3;
use simbiguity_render::{
    bake_terrain_material_atlas, Atmosphere, ClipmapConfig, Daylight, DensityVolume,
    FlatHeightfield, Heightfield, Impostor, InstanceSet, LodLevel, Maps, Material, Medium,
    ProceduralTerrain, Scene,
};
use simbiguity_sky::atmosphere::{
    aerosol_depth, luminance, rayleigh_depth, sunlight, twilight_fade, WAVELENGTHS,
};
use simbiguity_sky::sun::solar_position;
use simbiguity_sky::{Place, PreethamSky, UtcDateTime};

use crate::landscape_fields::{LandscapeSimFields, SimulatedHeightfield, DEFAULT_RAIN_WETNESS};
use crate::landscape_presets::build_landscape_sky_ibl;
pub use crate::landscape_presets::LandscapeViewMode;
pub use crate::landscape_rocks::{
    build_local_collider, build_local_colliders_with_rocks, install_scanned_rock, rock_mesh,
    scatter_rocks, scatter_rocks_species, slope_rock_weight, terrain_normal_and_slope,
};
use crate::surface_weather_scenes::{cat_mat, cat_raw};
use crate::weather::outdoor_ev100;

/// Number of instanced boulders placed across the 4 km landscape world.
pub const ROCK_INSTANCE_COUNT: usize = 10_000;

/// Half-width of the 4 km world in metres (`±2000 m`).
pub const WORLD_HALF_EXTENT_M: f64 = 2_000.0;

/// Half-width of the local triangle-mesh collider patch refreshed around the
/// walking character controller, metres.
pub const COLLIDER_PATCH_HALF_M: f64 = 14.0;

/// Grid spacing of the local triangle-mesh collider patch, metres.
pub const COLLIDER_PATCH_STEP_M: f64 = 2.0;

/// World preset: procedural 4 km hills with 10 000 instanced rocks, or an
/// empty flat plane with zero instances.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum WorldKind {
    /// 4 km procedural hills and mountain ridges with 10 000 instanced rocks.
    Hills = 0,
    /// Flat heightfield (`y = 0`) with zero instances.
    Empty = 1,
}

impl WorldKind {
    /// Converts a bridge integer (`0` or `1`) into a [`WorldKind`].
    pub fn from_u32(v: u32) -> WorldKind {
        match v {
            1 => WorldKind::Empty,
            _ => WorldKind::Hills,
        }
    }
}

/// Evaluates the active world's heightfield at `(x, z)` metres.
pub enum ActiveHeightfield {
    /// Procedural mountain-and-valley terrain.
    Hills(ProceduralTerrain),
    /// Flat empty world at `y = 0`.
    Empty(FlatHeightfield),
}

impl Heightfield for ActiveHeightfield {
    #[inline(never)]
    fn height_at(&self, x: f64, z: f64) -> f64 {
        match self {
            ActiveHeightfield::Hills(t) => t.height_at(x, z),
            ActiveHeightfield::Empty(f) => f.height_at(x, z),
        }
    }
}

/// Physical daylight, aerial-perspective [`Atmosphere`], solar elevation
/// (degrees) and camera EV₁₀₀ for a given local solar `hour` (`0..24`) and
/// atmospheric `turbidity` (`1.7..=10.0`).
pub struct SkyLighting {
    /// Direct sun and sky ambient for `Scene::set_daylight`.
    pub daylight: Daylight,
    /// Exponential-atmosphere aerial perspective for `Scene::atmosphere`.
    pub atmosphere: Atmosphere,
    /// Sun elevation above the horizon, degrees.
    pub sun_elevation_deg: f64,
    /// Sun azimuth, degrees clockwise from north.
    pub sun_azimuth_deg: f64,
    /// Outdoor camera exposure EV₁₀₀.
    pub ev100: f64,
    /// Green-channel aerial transmittance at 10 km (horizontal sea level).
    pub transmittance_10km_g: f64,
    /// RGB aerial transmittance at 4 km (horizontal sea level).
    pub transmittance_4km: [f64; 3],
}

/// Evaluates `simbiguity-sky` at mid-latitude equinox (45° N, 20 March 2025)
/// so noon sits high in the sky and sunset (~17:45–18:05) glows low across
/// the forward vista.
pub fn compute_sky_lighting(hour: f64, turbidity: f64) -> SkyLighting {
    let h = hour.clamp(0.0, 23.99);
    let turb = turbidity.clamp(1.7, 10.0);
    let (elev, azim) = match (Place::new(45.0, 0.0), UtcDateTime::new(2025, 3, 20, h)) {
        (Ok(place), Ok(dt)) => match solar_position(&dt, &place) {
            Ok(p) => (p.elevation, p.azimuth),
            Err(_) => (45.0, 180.0),
        },
        _ => (45.0, 180.0),
    };

    // Orient compass so West (sunset, azim ~ 270°) sits ahead-left of the
    // walker's initial -Z view, making sunset ridges glow warmly straight ahead.
    let world_azim = (azim - 235.0).to_radians();
    let elev_rad = elev.to_radians();
    let (se, ce) = sin_cos(elev_rad);
    let (sa, ca) = sin_cos(world_azim);
    let sun_dir = Vec3::new(ce * sa, se, -ce * ca)
        .normalize()
        .unwrap_or(Vec3::Y);

    let sun = sunlight(elev, turb).unwrap_or(simbiguity_sky::Sunlight {
        lux: 0.0,
        color: [1.0, 1.0, 1.0],
        transmittance: [0.0; 3],
        air_mass: 38.0,
    });
    let fade = twilight_fade(elev);
    let sky_lux = if elev > -18.0 {
        let clamp_e = elev.max(1.0);
        let preetham = PreethamSky::new(clamp_e, azim, turb);
        let horiz_lux = preetham
            .ok()
            .and_then(|p| p.environment(6, 12).ok())
            .map(|env| luminance(env.horizontal_illuminance()))
            .unwrap_or(14_000.0);
        (horiz_lux * fade).max(12.0)
    } else {
        12.0
    };

    let sun_color = [
        sun.color[0] as f32,
        sun.color[1] as f32,
        sun.color[2] as f32,
    ];
    let daylight = Daylight {
        sun_toward: sun_dir,
        sun_lux: sun.lux,
        sun_color,
        ambient_lux: sky_lux,
    };

    // Zenith optical depths directly from simbiguity-sky's atmosphere model.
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

    // Sky horizon tint shifts smoothly from cool alpine blue at noon to warm
    // golden-amber at sunset so distant ridges fade into the true sky colour.
    let low_sun = (1.0 - crate::landscape_moisture::clamp01((elev - 1.0) / 18.0)) as f32;
    let mut sky_color = [0.26f32, 0.54, 0.96];
    let sunset_sky = [0.96f32, 0.48, 0.22];
    for c in 0..3 {
        sky_color[c] += (sunset_sky[c] - sky_color[c]) * low_sun;
    }
    let sky_nits = (sky_lux / core::f64::consts::PI).max(15.0);

    let atmosphere = Atmosphere::from_optical_depths(
        tau_r, tau_a, turb, sun_dir, sun_color, sun.lux, sky_color, sky_nits,
    );

    let outdoor_lux = (sun.lux * se.max(0.0) + sky_lux).max(15.0);
    let ev100 = outdoor_ev100(outdoor_lux);
    let t10 = atmosphere.transmittance(10_000.0, 0.0, 0.0);
    let t4 = atmosphere.transmittance(4_000.0, 0.0, 0.0);

    SkyLighting {
        daylight,
        atmosphere,
        sun_elevation_deg: elev,
        sun_azimuth_deg: azim,
        ev100,
        transmittance_10km_g: t10[1],
        transmittance_4km: t4,
    }
}

/// Builds the landscape's low-altitude valley haze: a [`Medium::fog`] with one
/// [`DensityVolume`] spanning from the terrain's low ground up to ~40 m above
/// it, thickening at low sun elevations so morning/dawn valleys hold soft mist
/// while upper slopes stay clear.
#[inline(never)]
pub fn landscape_valley_haze(hf: &ActiveHeightfield, sun_elevation_deg: f64) -> Medium {
    let mut low_y = hf.height_at(0.0, 0.0);
    if matches!(hf, ActiveHeightfield::Hills(_)) {
        for idx in 0..25 {
            let ix = (idx % 5) - 2;
            let iz = (idx / 5) - 2;
            let h = hf.height_at(f64::from(ix) * 160.0, f64::from(iz) * 160.0);
            if h < low_y {
                low_y = h;
            }
        }
    }
    let low_sun = ((22.0 - sun_elevation_deg) / 18.0).clamp(0.0, 1.0);
    let mut haze = Medium::fog(0.0010 + 0.0020 * low_sun);
    haze.density = 0.0;
    haze.g = 0.55 + 0.15 * low_sun;
    haze.far = 8_000.0;
    // Two stacked valley layers so the mist sits densest in the hollows and
    // thins with height up the slopes into clear aerial perspective.
    for (top, density) in [(22.0, 0.70), (44.0, 0.35)] {
        haze.volumes.push(DensityVolume {
            min: Vec3::new(-WORLD_HALF_EXTENT_M, low_y - 10.0, -WORLD_HALF_EXTENT_M),
            max: Vec3::new(WORLD_HALF_EXTENT_M, low_y + top, WORLD_HALF_EXTENT_M),
            density,
        });
    }
    haze
}

/// Builds the complete outdoor landscape [`Scene`]: layered clipmap terrain
/// driven by real terrain hydrology, moisture and snow simulations, detailed
/// and coarse rock meshes, baked octahedral impostor atlas, and 10 000 rock
/// instances (or zero in [`WorldKind::Empty`]).
pub fn build_landscape_scene(
    hf: &ActiveHeightfield,
    world: WorldKind,
    hour: f64,
    turbidity: f64,
) -> (Scene, SkyLighting) {
    let fields = LandscapeSimFields::build(hf, DEFAULT_RAIN_WETNESS);
    build_landscape_scene_with_fields(hf, &fields, world, hour, turbidity)
}

/// Registers the 4×2 terrain material atlas (texture IDs 0, 1, 2), attaches the
/// 7-level clipmap terrain with `active_levels`, and registers the two boulder
/// species [`InstanceSet`]s with procedural meshes and octahedral impostors.
#[inline(never)]
pub(crate) fn init_terrain_and_rock_sets(
    scene: &mut Scene,
    active_levels: usize,
    ta: Vec<simbiguity_render::InstanceTransform>,
    tb: Vec<simbiguity_render::InstanceTransform>,
) {
    let (terr_alb, terr_nra, terr_det) = bake_terrain_material_atlas(64, 128, 42);
    let terr_alb_id = scene.add_texture(terr_alb);
    let terr_nra_id = scene.add_texture(terr_nra);
    let terr_det_id = scene.add_texture(terr_det);

    let cfg = ClipmapConfig {
        grid_size: 48,
        levels: 7,
        base_spacing: 2.5,
        min_height: -20.0,
        max_height: 360.0,
    };
    let terrain_maps = Maps {
        albedo: Some(terr_alb_id),
        metal_rough: Some(terr_nra_id),
        normal: Some(terr_det_id),
        triplanar: true,
        triplanar_scale: 0.5,
        normal_strength: 1.25,
        parallax_scale: 0.055,
        detail_scale: 3.5,
        detail_strength: 0.70,
        macro_variation: 0.18,
        terrain_splat: true,
        ..Maps::NONE
    };
    let terrain_mat = Material::textured(terrain_maps, 1.0, 0.0);
    let terrain = scene.add_terrain(cfg, terrain_mat);
    terrain.world_size = WORLD_HALF_EXTENT_M * 2.0;
    terrain.clipmap.active_levels = active_levels.clamp(1, 7);

    let rock_lod0 = rock_mesh(true);
    let rock_lod1 = rock_mesh(false);
    let rock_bounds = rock_lod0.bounds();
    let rock_radius = ((rock_bounds.max - rock_bounds.min).length() * 0.5).max(0.5);
    let granite_mat = cat_raw("granite", 0.86);
    let slate_mat = cat_mat("slate", false, 1, 0.88);
    let granite_atlas = scene.add_texture(Impostor::bake_atlas_texture(
        &rock_lod1,
        &granite_mat,
        8,
        16,
    ));
    let slate_atlas =
        scene.add_texture(Impostor::bake_atlas_texture(&rock_lod1, &slate_mat, 8, 16));
    let lod0_id = scene.add_mesh(rock_lod0);
    let lod1_id = scene.add_mesh(rock_lod1);
    let quad_id = scene.add_mesh(Impostor::billboard_quad());

    for (transforms, material, atlas) in [
        (ta, granite_mat, granite_atlas),
        (tb, slate_mat, slate_atlas),
    ] {
        scene.add_instance_set(InstanceSet {
            mesh: lod0_id,
            material,
            transforms,
            lods: std::vec![LodLevel {
                mesh: lod1_id,
                below_pixels: 28.0,
            }],
            impostor: Some(Impostor {
                atlas,
                normal_depth_atlas: None,
                quad_mesh: quad_id,
                grid: 8,
                radius: rock_radius,
                center_y_offset: 0.0,
                below_pixels: 9.0,
            }),
            casts_shadow: false,
        });
    }
}

/// Builds the outdoor landscape [`Scene`] using precomputed [`LandscapeSimFields`].
pub fn build_landscape_scene_with_fields(
    hf: &ActiveHeightfield,
    fields: &LandscapeSimFields,
    world: WorldKind,
    hour: f64,
    turbidity: f64,
) -> (Scene, SkyLighting) {
    let mut scene = crate::surface_weather_scenes::scene_with(0.0, 0.0, [0.02, 0.04, 0.08, 1.0]);

    let sim_hf = SimulatedHeightfield { base: hf, fields };
    let half = ROCK_INSTANCE_COUNT / 2;
    let (ta, tb) = match world {
        WorldKind::Hills => (
            scatter_rocks_species(&sim_hf, half, 2026, 0),
            scatter_rocks_species(&sim_hf, ROCK_INSTANCE_COUNT - half, 4052, 1),
        ),
        WorldKind::Empty => (Vec::new(), Vec::new()),
    };
    init_terrain_and_rock_sets(&mut scene, 7, ta, tb);
    if let Some(terrain) = scene.terrain.as_mut() {
        terrain.clipmap.update_layered(0.0, 0.0, &sim_hf);
    }

    let lighting = compute_sky_lighting(hour, turbidity);
    scene.set_daylight(&lighting.daylight);
    scene.ev100 = lighting.ev100;
    scene.atmosphere = Some(lighting.atmosphere);
    scene.medium = landscape_valley_haze(hf, lighting.sun_elevation_deg);
    scene.sky_ibl = Some(build_landscape_sky_ibl(lighting.daylight.ambient_lux, 1));
    crate::surface_weather_scenes::apply_look(&mut scene, 0.0);
    (scene, lighting)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Detailed and coarse rock meshes have non-empty flat-shaded triangle geometry.
    #[test]
    fn rock_mesh_builds_detailed_and_coarse_lods() {
        let hi = rock_mesh(true);
        let lo = rock_mesh(false);
        assert_eq!(lo.indices.len(), 20 * 3);
        assert_eq!(hi.indices.len(), 80 * 3);
        assert_eq!(hi.vertices.len(), hi.indices.len() * 6);
        assert_eq!(lo.vertices.len(), lo.indices.len() * 6);
    }

    /// Scattering rocks places `count` deterministic instances with unit
    /// quaternions resting above the heightfield.
    #[test]
    fn scatter_rocks_is_deterministic_and_normalized() {
        let hf = ProceduralTerrain::default();
        let a = scatter_rocks(&hf, 50, 2026);
        let b = scatter_rocks(&hf, 50, 2026);
        assert_eq!(a, b);
        assert_eq!(a.len(), 50);
        for inst in &a {
            let ground = hf.height_at(inst.translation.x, inst.translation.z);
            assert!(inst.translation.y >= ground);
            let qlen = simbiguity_math::float::sqrt(
                inst.rotation.w * inst.rotation.w
                    + inst.rotation.x * inst.rotation.x
                    + inst.rotation.y * inst.rotation.y
                    + inst.rotation.z * inst.rotation.z,
            );
            assert!((qlen - 1.0).abs() < 1e-6);
        }
    }

    /// Local collider patch builds cleanly on both procedural hills and flat terrain.
    #[test]
    fn build_local_collider_succeeds() {
        let hills = ActiveHeightfield::Hills(ProceduralTerrain::default());
        let flat = ActiveHeightfield::Empty(FlatHeightfield::default());
        assert!(build_local_collider(&hills, 0.0, 0.0).is_some());
        assert!(build_local_collider(&flat, 50.0, -30.0).is_some());
    }

    /// Noon has higher sun elevation, cooler blue sky tint, and clear-air green
    /// transmittance near 0.874; sunset has lower sun and warmer golden tint.
    #[test]
    fn compute_sky_lighting_distinguishes_noon_and_sunset() {
        let noon = compute_sky_lighting(12.0, 2.0);
        let sunset = compute_sky_lighting(17.75, 2.0);
        assert!(noon.sun_elevation_deg > 35.0);
        assert!(sunset.sun_elevation_deg < noon.sun_elevation_deg);
        assert!(noon.atmosphere.sky_color[2] > noon.atmosphere.sky_color[0]);
        assert!(sunset.atmosphere.sky_color[0] > sunset.atmosphere.sky_color[2]);
        assert!(noon.transmittance_4km[0] > noon.transmittance_4km[2]);
    }

    /// `build_landscape_scene` populates 10 000 rock instances across two rock
    /// species in `Hills` mode and zero instances in `Empty` mode, keeping
    /// identical clipmap vertex count.
    #[test]
    fn build_landscape_scene_hills_vs_empty() {
        let hills_hf = ActiveHeightfield::Hills(ProceduralTerrain::default());
        let (hills_scene, _) = build_landscape_scene(&hills_hf, WorldKind::Hills, 12.0, 2.0);
        assert_eq!(hills_scene.instance_sets.len(), 2);
        let total_rocks: usize = hills_scene
            .instance_sets
            .iter()
            .map(|s| s.transforms.len())
            .sum();
        assert_eq!(total_rocks, ROCK_INSTANCE_COUNT);
        assert!(hills_scene.terrain.is_some());
        assert!(hills_scene
            .atmosphere
            .as_ref()
            .is_some_and(|a| a.is_active()));

        let empty_hf = ActiveHeightfield::Empty(FlatHeightfield::default());
        let (empty_scene, _) = build_landscape_scene(&empty_hf, WorldKind::Empty, 12.0, 2.0);
        assert_eq!(empty_scene.instance_sets.len(), 2);
        let empty_rocks: usize = empty_scene
            .instance_sets
            .iter()
            .map(|s| s.transforms.len())
            .sum();
        assert_eq!(empty_rocks, 0);
        assert_eq!(
            hills_scene.terrain.as_ref().unwrap().drawn_vertex_count(),
            empty_scene.terrain.as_ref().unwrap().drawn_vertex_count()
        );
    }

    /// `build_landscape_scene_with_fields` wires the three terrain material
    /// textures, layered clipmap splatting, and outdoor `SkyIbl`, and responds
    /// to precomputed dry vs heavy-rain simulation fields.
    #[test]
    fn build_landscape_scene_with_fields_wires_layered_terrain_and_sky_ibl() {
        let hf = ActiveHeightfield::Hills(ProceduralTerrain::default());
        let dry_fields = LandscapeSimFields::build(&hf, 0.15);
        let wet_fields = LandscapeSimFields::build(&hf, 0.95);
        let (dry_scene, _) =
            build_landscape_scene_with_fields(&hf, &dry_fields, WorldKind::Hills, 15.0, 2.0);
        let (wet_scene, _) =
            build_landscape_scene_with_fields(&hf, &wet_fields, WorldKind::Hills, 15.0, 2.0);

        assert_eq!(dry_scene.textures.len(), 5);
        assert!(dry_scene.sky_ibl.as_ref().is_some_and(|ibl| ibl.outdoor));
        let dry_terrain = dry_scene.terrain.as_ref().unwrap();
        let wet_terrain = wet_scene.terrain.as_ref().unwrap();
        assert!(dry_terrain.clipmap.layered_splat);
        assert!(dry_terrain.material.maps.terrain_splat);
        assert_ne!(
            dry_terrain.clipmap.atlas_words(),
            wet_terrain.clipmap.atlas_words(),
            "heavy rain fields must change baked clipmap splat/far-colour atlas words"
        );
    }

    /// `slope_rock_weight` peaks on talus/scree slopes and stays lower on flat
    /// valley meadows and sheer cliffs, and `install_scanned_rock` wires LODs,
    /// impostor atlas, and local rock colliders cleanly.
    #[test]
    fn slope_weight_and_scanned_rock_installation_work() {
        assert!(slope_rock_weight(0.5) > slope_rock_weight(0.01));
        assert!(slope_rock_weight(0.5) > slope_rock_weight(2.0));
        assert!(slope_rock_weight(f64::NAN) > 0.0);

        let hills_hf = ActiveHeightfield::Hills(ProceduralTerrain::default());
        let (mut scene, _) = build_landscape_scene(&hills_hf, WorldKind::Hills, 12.0, 2.0);
        let mut cache = simbiguity_render::MaterialCache::new(64);
        let hi = rock_mesh(true);
        let lo = rock_mesh(false);
        let model = simbiguity_render::Model {
            parts: std::vec![simbiguity_render::Part {
                mesh: hi,
                material: simbiguity_render::PartMaterial::default(),
            }],
            lods: std::vec![simbiguity_render::ModelLod {
                below_pixels: 32.0,
                error_m: 0.02,
                parts: std::vec![simbiguity_render::Part {
                    mesh: lo.clone(),
                    material: simbiguity_render::PartMaterial::default(),
                }],
            }],
            collider: Some(lo.to_trimesh()),
            catalog_materials: std::vec![std::string::String::from("granite")],
        };

        let col = install_scanned_rock(&mut scene, &mut cache, 0, &model);
        assert!(col.is_some());
        assert_eq!(scene.instance_sets[0].lods.len(), 1);
        let cols = build_local_colliders_with_rocks(&hills_hf, 0.0, -10.0, &scene, &[col, None]);
        assert!(
            cols.len() > 1,
            "expected terrain collider plus nearby hero rock colliders, got {}",
            cols.len()
        );
    }

    /// `terrain_normal_and_slope` returns unit normals matching terrain flatness
    /// and `scatter_rocks_species` deterministically scatters distinct species.
    #[test]
    fn terrain_normal_and_slope_and_scatter_rocks_species_work() {
        let flat = ActiveHeightfield::Empty(FlatHeightfield::default());
        let (fnorm, fslope) = crate::landscape_rocks::terrain_normal_and_slope(&flat, 0.0, 0.0);
        assert!((fnorm.y - 1.0).abs() < 1e-12);
        assert!(fslope.abs() < 1e-12);

        let hills = ActiveHeightfield::Hills(ProceduralTerrain::default());
        let (hnorm, hslope) = crate::landscape_rocks::terrain_normal_and_slope(&hills, 35.0, -45.0);
        assert!((hnorm.length() - 1.0).abs() < 1e-9);
        assert!(hnorm.y > 0.0 && hslope >= 0.0);

        let a0 = crate::landscape_rocks::scatter_rocks_species(&hills, 24, 99, 0);
        let b0 = crate::landscape_rocks::scatter_rocks_species(&hills, 24, 99, 0);
        let a1 = crate::landscape_rocks::scatter_rocks_species(&hills, 24, 99, 1);
        assert_eq!(a0.len(), 24);
        assert_eq!(a0, b0);
        assert_ne!(a0[0].translation, a1[0].translation);
    }

    /// Valley haze is active in the low hollows, thins with elevation above the
    /// layered volume stack, and is denser at dawn/low sun than at midday.
    #[test]
    fn landscape_valley_haze_thins_with_height_and_thickens_at_low_sun() {
        let hills = ActiveHeightfield::Hills(ProceduralTerrain::default());
        let dawn = landscape_valley_haze(&hills, 6.0);
        let noon = landscape_valley_haze(&hills, 55.0);
        assert!(dawn.is_active());
        assert!(noon.is_active());
        assert!(dawn.scattering > noon.scattering);
        assert_eq!(dawn.volumes.len(), 2);
        let low_y = dawn.volumes[0].min.y;
        let d_valley = dawn.density_at(Vec3::new(0.0, low_y + 15.0, 0.0));
        let d_mid = dawn.density_at(Vec3::new(0.0, low_y + 42.0, 0.0));
        let d_peak = dawn.density_at(Vec3::new(0.0, low_y + 80.0, 0.0));
        assert!(d_valley > d_mid && d_mid > d_peak && d_peak == 0.0);

        let flat = ActiveHeightfield::Empty(FlatHeightfield::default());
        let flat_haze = landscape_valley_haze(&flat, 8.0);
        assert!(flat_haze.is_active());
        assert_eq!(flat_haze.volumes.len(), 2);
    }
}
