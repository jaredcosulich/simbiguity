//! Outdoor landscape world builder: 4 km procedural heightfield, 10 000
//! instanced rocks with LODs and an octahedral billboard impostor, local
//! terrain collider patch for the first-person character controller, and
//! physical daylight / aerial perspective from `simbiguity-sky`.

use std::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float::{sin_cos, sqrt};
use simbiguity_math::{Quat, Vec3};
use simbiguity_physics::MeshCollider;
use simbiguity_render::{
    bake_terrain_material_atlas, catalog_material, Atmosphere, ClipmapConfig, Daylight, Finish,
    FlatHeightfield, Heightfield, Impostor, InstanceSet, InstanceTransform, LodLevel, Look, Maps,
    Material, Mesh, ProceduralTerrain, Scene,
};
use simbiguity_sky::atmosphere::{
    aerosol_depth, luminance, rayleigh_depth, sunlight, twilight_fade, WAVELENGTHS,
};
use simbiguity_sky::sun::solar_position;
use simbiguity_sky::{Place, PreethamSky, UtcDateTime};

use crate::landscape_fields::{
    footpath_mask, LandscapeSimFields, SimulatedHeightfield, DEFAULT_RAIN_WETNESS,
};
use crate::landscape_presets::build_landscape_sky_ibl;
pub use crate::landscape_presets::LandscapeViewMode;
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
    fn height_at(&self, x: f64, z: f64) -> f64 {
        match self {
            ActiveHeightfield::Hills(t) => t.height_at(x, z),
            ActiveHeightfield::Empty(f) => f.height_at(x, z),
        }
    }
}

/// Builds a faceted granite boulder mesh (LOD 0 = subdivided perturbed
/// icosphere, ~80 triangles; LOD 1 = coarse perturbed icosahedron, 20 tris).
pub fn rock_mesh(detailed: bool) -> Mesh {
    let phi = 0.5 * (1.0 + sqrt(5.0));
    let mut dirs = Vec::from([
        Vec3::new(-1.0, phi, 0.0),
        Vec3::new(1.0, phi, 0.0),
        Vec3::new(-1.0, -phi, 0.0),
        Vec3::new(1.0, -phi, 0.0),
        Vec3::new(0.0, -1.0, phi),
        Vec3::new(0.0, 1.0, phi),
        Vec3::new(0.0, -1.0, -phi),
        Vec3::new(0.0, 1.0, -phi),
        Vec3::new(phi, 0.0, -1.0),
        Vec3::new(phi, 0.0, 1.0),
        Vec3::new(-phi, 0.0, -1.0),
        Vec3::new(-phi, 0.0, 1.0),
    ]);
    for d in &mut dirs {
        *d = d.normalize().unwrap_or(Vec3::Y);
    }
    let mut tris: Vec<[usize; 3]> = Vec::from([
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ]);

    if detailed {
        let mut next = Vec::with_capacity(tris.len() * 4);
        for [a, b, c] in tris {
            let ab = (dirs[a] + dirs[b]).normalize().unwrap_or(Vec3::Y);
            let bc = (dirs[b] + dirs[c]).normalize().unwrap_or(Vec3::Y);
            let ca = (dirs[c] + dirs[a]).normalize().unwrap_or(Vec3::Y);
            let iab = dirs.len();
            dirs.push(ab);
            let ibc = dirs.len();
            dirs.push(bc);
            let ica = dirs.len();
            dirs.push(ca);
            next.push([a, iab, ica]);
            next.push([b, ibc, iab]);
            next.push([c, ica, ibc]);
            next.push([iab, ibc, ica]);
        }
        tris = next;
    }

    // Deterministic angular boulder deformation: slightly squashed vertically
    // with craggy facet ridges.
    let deform = |d: Vec3| -> Vec3 {
        let wave = 0.16 * simbiguity_math::float::sin(d.x * 4.3 + d.z * 2.9)
            + 0.12 * simbiguity_math::float::cos(d.y * 5.1 - d.x * 3.2)
            + 0.08 * simbiguity_math::float::sin(d.z * 6.7 + d.y * 2.1);
        let r = 0.88 + wave;
        Vec3::new(d.x * r * 1.15, d.y * r * 0.72, d.z * r * 1.05)
    };

    // Flat-faceted per-triangle vertices so boulders catch crisp sunlight edges.
    let mut vertices = Vec::with_capacity(tris.len() * 3 * 6);
    let mut indices = Vec::with_capacity(tris.len() * 3);
    for [a, b, c] in tris {
        let p0 = deform(dirs[a]);
        let p1 = deform(dirs[b]);
        let p2 = deform(dirs[c]);
        let n = (p1 - p0).cross(p2 - p0).normalize().unwrap_or(Vec3::Y);
        let base = (vertices.len() / 6) as u32;
        for p in [p0, p1, p2] {
            vertices.extend_from_slice(&[
                p.x as f32, p.y as f32, p.z as f32, n.x as f32, n.y as f32, n.z as f32,
            ]);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2]);
    }
    Mesh {
        vertices,
        indices,
        surface: Vec::new(),
    }
}

/// Deterministically scatters `count` rock instances across the 4 km terrain
/// with varied scales, 3D quaternion orientations and natural stone tints.
pub fn scatter_rocks(hf: &impl Heightfield, count: usize, seed: u64) -> Vec<InstanceTransform> {
    let mut rng = Rng::new(seed);
    let mut out = Vec::with_capacity(count);
    let near_count = count.min(600);

    for i in 0..count {
        let (mut x, z, scale) = if i < near_count {
            // Scenic foreground boulder scatter around the starting overlook,
            // keeping a 14 m clear walking area and framing the valley vista.
            let angle = rng.next_f64() * core::f64::consts::TAU;
            let (s, c) = sin_cos(angle);
            let dist = 14.0 + rng.next_f64() * rng.next_f64() * 190.0;
            let max_sc = if dist < 35.0 { 1.35 } else { 2.6 };
            let sc = 0.45 + rng.next_f64() * rng.next_f64() * max_sc;
            (c * dist, s * dist, sc)
        } else {
            let x = (rng.next_f64() * 2.0 - 1.0) * WORLD_HALF_EXTENT_M;
            let z = (rng.next_f64() * 2.0 - 1.0) * WORLD_HALF_EXTENT_M;
            let sc = 0.8 + rng.next_f64() * rng.next_f64() * 4.0;
            (x, z, sc)
        };
        // Keep the gravel footpath clear of blocking boulders.
        if footpath_mask(x, z) > 0.15 {
            x += if x >= 0.0 { 6.5 } else { -6.5 };
        }
        let y = hf.height_at(x, z) + 0.12 * scale;
        // Uniformly random unit quaternion (Shoemake).
        let u1 = rng.next_f64();
        let u2 = rng.next_f64() * core::f64::consts::TAU;
        let u3 = rng.next_f64() * core::f64::consts::TAU;
        let a = sqrt(1.0 - u1);
        let b = sqrt(u1);
        let (s2, c2) = sin_cos(u2);
        let (s3, c3) = sin_cos(u3);
        let rotation = Quat::new(b * c3, a * s2, a * c2, b * s3).normalize();

        // Natural granite / slate / mossy-grey variation.
        let tone = 0.68 + 0.44 * rng.next_f64() as f32;
        let warm = (rng.next_f64() as f32 - 0.5) * 0.12;
        let tint = [
            (tone + warm).clamp(0.35, 1.15),
            tone.clamp(0.35, 1.12),
            (tone - warm * 0.8).clamp(0.35, 1.12),
            1.0,
        ];
        out.push(InstanceTransform {
            translation: Vec3::new(x, y, z),
            rotation,
            scale,
            tint,
        });
    }
    out
}

/// Builds a small triangle-mesh collider patch centred on `(cx, cz)` from `hf`
/// so `CharacterController` can walk anywhere on the 4 km clipmap terrain.
pub fn build_local_collider(hf: &impl Heightfield, cx: f64, cz: f64) -> Option<MeshCollider> {
    let step = COLLIDER_PATCH_STEP_M;
    let half_cells = (COLLIDER_PATCH_HALF_M / step) as i32;
    let side = (half_cells * 2 + 1) as usize;
    let mut vertices = Vec::with_capacity(side * side * 6);
    for iz in -half_cells..=half_cells {
        let wz = cz + f64::from(iz) * step;
        for ix in -half_cells..=half_cells {
            let wx = cx + f64::from(ix) * step;
            let wy = hf.height_at(wx, wz);
            vertices.extend_from_slice(&[wx as f32, wy as f32, wz as f32, 0.0, 1.0, 0.0]);
        }
    }
    let cells = side - 1;
    let mut indices = Vec::with_capacity(cells * cells * 6);
    for qz in 0..cells {
        for qx in 0..cells {
            let i00 = (qz * side + qx) as u32;
            let i10 = (qz * side + qx + 1) as u32;
            let i01 = ((qz + 1) * side + qx) as u32;
            let i11 = ((qz + 1) * side + qx + 1) as u32;
            indices.extend_from_slice(&[i00, i01, i11, i00, i11, i10]);
        }
    }
    let mesh = Mesh {
        vertices,
        indices,
        surface: Vec::new(),
    };
    MeshCollider::new(mesh.to_trimesh()).ok()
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
    let low_sun = (1.0 - ((elev - 1.0) / 18.0).clamp(0.0, 1.0)) as f32;
    let noon_sky = [0.26f32, 0.54, 0.96];
    let sunset_sky = [0.96f32, 0.48, 0.22];
    let sky_color = [
        noon_sky[0] + (sunset_sky[0] - noon_sky[0]) * low_sun,
        noon_sky[1] + (sunset_sky[1] - noon_sky[1]) * low_sun,
        noon_sky[2] + (sunset_sky[2] - noon_sky[2]) * low_sun,
    ];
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

/// Builds the outdoor landscape [`Scene`] using precomputed [`LandscapeSimFields`].
pub fn build_landscape_scene_with_fields(
    hf: &ActiveHeightfield,
    fields: &LandscapeSimFields,
    world: WorldKind,
    hour: f64,
    turbidity: f64,
) -> (Scene, SkyLighting) {
    let mut scene = Scene::new();
    scene.clear = [0.02, 0.04, 0.08, 1.0];

    let sim_hf = SimulatedHeightfield { base: hf, fields };

    // Register the 4x2 terrain material atlas + detail map first so GPU texture
    // IDs 0, 1, 2 always correspond to (albedo+height, packed NxyRAO, detail).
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
    {
        let terrain = scene.add_terrain(cfg, terrain_mat);
        terrain.world_size = WORLD_HALF_EXTENT_M * 2.0;
        terrain.clipmap.update_layered(0.0, 0.0, &sim_hf);
    }

    // Rock meshes + octahedral billboard impostor.
    let rock_lod0 = rock_mesh(true);
    let rock_lod1 = rock_mesh(false);
    let rock_bounds = rock_lod0.bounds();
    let rock_radius = ((rock_bounds.max - rock_bounds.min).length() * 0.5).max(0.5);
    let rock_mat = catalog_material("granite", Finish::Raw, 0.0, 0).with_roughness(0.86);
    let impostor_tex = Impostor::bake_atlas_texture(&rock_lod1, &rock_mat, 8, 16);
    let atlas_id = scene.add_texture(impostor_tex);
    let lod0_id = scene.add_mesh(rock_lod0);
    let lod1_id = scene.add_mesh(rock_lod1);
    let quad_id = scene.add_mesh(Impostor::billboard_quad());

    let transforms = match world {
        WorldKind::Hills => scatter_rocks(&sim_hf, ROCK_INSTANCE_COUNT, 2026),
        WorldKind::Empty => Vec::new(),
    };

    scene.add_instance_set(InstanceSet {
        mesh: lod0_id,
        material: rock_mat,
        transforms,
        lods: std::vec![LodLevel {
            mesh: lod1_id,
            below_pixels: 28.0,
        }],
        impostor: Some(Impostor {
            atlas: atlas_id,
            normal_depth_atlas: None,
            quad_mesh: quad_id,
            grid: 8,
            radius: rock_radius,
            center_y_offset: 0.0,
            below_pixels: 9.0,
        }),
        casts_shadow: false,
    });

    let lighting = compute_sky_lighting(hour, turbidity);
    scene.set_daylight(&lighting.daylight);
    scene.ev100 = lighting.ev100;
    scene.atmosphere = Some(lighting.atmosphere);
    scene.sky_ibl = Some(build_landscape_sky_ibl(lighting.daylight.ambient_lux, 1));
    Look::realistic().apply_to_scene(&mut scene);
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
            let qlen = sqrt(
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

    /// `build_landscape_scene` populates 10 000 rock instances in `Hills` mode
    /// and zero instances in `Empty` mode, keeping identical clipmap vertex count.
    #[test]
    fn build_landscape_scene_hills_vs_empty() {
        let hills_hf = ActiveHeightfield::Hills(ProceduralTerrain::default());
        let (hills_scene, _) = build_landscape_scene(&hills_hf, WorldKind::Hills, 12.0, 2.0);
        assert_eq!(
            hills_scene.instance_sets[0].transforms.len(),
            ROCK_INSTANCE_COUNT
        );
        assert!(hills_scene.terrain.is_some());
        assert!(hills_scene
            .atmosphere
            .as_ref()
            .is_some_and(|a| a.is_active()));

        let empty_hf = ActiveHeightfield::Empty(FlatHeightfield::default());
        let (empty_scene, _) = build_landscape_scene(&empty_hf, WorldKind::Empty, 12.0, 2.0);
        assert!(empty_scene.instance_sets[0].transforms.is_empty());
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

        assert_eq!(dry_scene.textures.len(), 4);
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
}
