//! Aging, weathering and parallax-grout showcase scenes for the material
//! library demo.
//!
//! - **Aging** (`Mode::Aging`): an oak armchair, a brass table lamp and a
//!   cast-iron skillet aged from `0` to `100` years in a dry room, damp cellar
//!   or outdoors. Every wear mask comes from `simbiguity_texture::weathering`
//!   driven by surface up-normals, cavity AO and per-vertex mean curvature
//!   from `simbiguity_geometry::TriMesh::vertex_curvature`.
//! - **Focus views** inside Aging zoom onto the hero subjects:
//!   - `All` — oak armchair, brass lamp and cast-iron pan together
//!   - `Chair` — oak armchair close-up showing worn varnish on curved arms
//!   - `Lamp` — brass table lamp showing fingerprints and crevice tarnish
//!   - `Pan` — two cast-iron pans side by side: dry room (ISO C1) vs damp
//!     cellar (ISO C4) / chosen environment
//!   - `Shelf` — oak/walnut shelf showing dusty upward-facing top vs clean
//!     vertical sides
//! - **Parallax** (`Mode::Parallax`): Carrara marble tiles and speckled
//!   granite tiles with parallax occlusion mapping on recessed mortar grout,
//!   alongside slate, leather, linen, brushed steel and rust swatches.

use std::vec::Vec;

use simbiguity_math::{float, Mat4, Vec3};
use simbiguity_render::{Maps, Material, MeshId, NodeId, Scene, Texture, TextureId};
use simbiguity_texture::maps::{MaterialMaps, Sample};
use simbiguity_texture::weathering::{
    apply_weathering, dust, edge_wear, fingerprints, rust_spread, scuffs_along, Environment,
    WearMasks, WearState,
};
use simbiguity_texture::{metal, wood, Noise, Preset, TextureError};

use crate::gallery_scene::{Baked, AMBIENT_LUX, BULB_LUMENS, EV100, TUNGSTEN};
use crate::surface_weather_scenes::{
    add_boxes, add_cyl, add_placed, add_point_light, add_sphere, cat_raw_tinted,
};

#[inline(never)]
fn wear_sample(out: WearState) -> Sample {
    Sample {
        albedo: out.albedo,
        roughness: out.roughness,
        metallic: out.metallic,
        height: out.height,
    }
}

#[inline(never)]
fn push_baked(
    baked: &mut Vec<Baked>,
    preset: Preset,
    seed: u64,
    maps: Maps,
    tile_metres: f64,
    albedo_hash: u64,
) {
    baked.push(Baked {
        preset,
        seed,
        maps,
        tile_metres,
        albedo_hash,
    });
}

#[inline(never)]
fn finish_aging_lights(
    s: &mut Scene,
    bulb_mesh: MeshId,
    lights: &[([f32; 3], f32, [f32; 3])],
) -> NodeId {
    let bulb = s.add_node(
        bulb_mesh,
        Mat4::IDENTITY,
        crate::surface_weather_scenes::unlit_glow(TUNGSTEN),
    );
    for &(pos, lumens, color) in lights {
        add_point_light(
            s,
            Vec3::new(f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2])),
            f64::from(lumens),
            f64::INFINITY,
            color,
        );
    }
    crate::surface_weather_scenes::apply_look(s, 0.0);
    bulb
}

#[inline(never)]
fn scaled_mat(maps: Maps, u: f32, v: f32, metallic: f32) -> Material {
    Material::textured(
        Maps {
            uv_scale: [u, v],
            ..maps
        },
        1.0,
        metallic,
    )
}

/// Which hero subject the aging view frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum AgingFocus {
    /// Chair, brass lamp and cast-iron pan together.
    All = 0,
    /// Close-up on the oak armchair (varnish worn on curved arms).
    Chair = 1,
    /// Close-up on the brass lamp (fingerprints and crevice tarnish).
    Lamp = 2,
    /// Side-by-side cast-iron pans: dry room vs damp cellar (or outdoors).
    Pan = 3,
    /// Dusty shelf top versus its clean vertical sides.
    Shelf = 4,
}

impl AgingFocus {
    /// Maps a bridge integer to an [`AgingFocus`], defaulting to `All`.
    pub fn from_id(id: u32) -> AgingFocus {
        match id {
            1 => AgingFocus::Chair,
            2 => AgingFocus::Lamp,
            3 => AgingFocus::Pan,
            4 => AgingFocus::Shelf,
            _ => AgingFocus::All,
        }
    }
}

/// Parameters controlling an aging showcase scene.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AgingConfig {
    /// Age in years (`0..=100`).
    pub age_years: f64,
    /// Ambient environment (dry room, damp cellar, outdoors).
    pub env: Environment,
    /// Which hero subject to frame.
    pub focus: AgingFocus,
}

impl Default for AgingConfig {
    fn default() -> AgingConfig {
        AgingConfig {
            age_years: 25.0,
            env: Environment::DryRoom,
            focus: AgingFocus::All,
        }
    }
}

fn to_texture(img: &simbiguity_texture::Image, srgb: bool) -> Texture {
    Texture {
        width: img.width,
        height: img.height,
        pixels: img.pixels.clone(),
        srgb,
    }
}

/// Uploads albedo, ORM, normal and height maps to `s` and returns [`Maps`]
/// with `parallax_scale` enabled.
pub fn upload_maps_with_height(s: &mut Scene, m: &MaterialMaps, parallax_scale: f32) -> Maps {
    let albedo: TextureId = s.add_texture(to_texture(&m.albedo, true));
    let metal_rough = s.add_texture(to_texture(&m.metal_rough, false));
    let normal = s.add_texture(to_texture(&m.normal, false));
    let height = s.add_texture(to_texture(&m.height, false));
    Maps {
        albedo: Some(albedo),
        metal_rough: Some(metal_rough),
        normal: Some(normal),
        height: Some(height),
        uv_scale: [1.0, 1.0],
        normal_strength: 1.0,
        parallax_scale,
        ..Maps::NONE
    }
}

/// Bakes `preset` with its height map enabled for parallax occlusion mapping.
pub fn bake_with_height(
    s: &mut Scene,
    preset: Preset,
    seed: u64,
    size: u32,
    parallax_scale: f32,
) -> Result<Baked, TextureError> {
    let m = preset.bake(seed, size)?;
    let maps = upload_maps_with_height(s, &m, parallax_scale);
    Ok(Baked {
        preset,
        seed,
        maps,
        tile_metres: m.tile_metres,
        albedo_hash: m.albedo.hash(),
    })
}

/// Precomputed mean positive curvature of the constant chair armrest cylinder
/// (`Mesh::cylinder(0.038, 0.46, 24).to_trimesh().vertex_curvature()`), verified
/// bit-for-bit by unit tests so WASM builds avoid linking `TriMesh::vertex_curvature`
/// solely for one compile-time-constant cylinder.
#[cfg(any(target_arch = "wasm32", test))]
const ARM_CURV_CYLINDER: f64 = 14.508_738_130_471_828;

#[cfg(not(target_arch = "wasm32"))]
/// Mean positive curvature of a curved armrest cylinder, computed via
/// `TriMesh::vertex_curvature` so wear follows real mesh geometry.
fn mean_positive_curvature(ks: &[f64]) -> f64 {
    let (mut sum, mut count) = (0.0, 0usize);
    for &k in ks {
        if k > 0.25 {
            sum += k;
            count += 1;
        }
    }
    if count > 0 {
        sum / count as f64
    } else {
        0.0
    }
}

/// Bakes weathered varnished oak with optional curved-arm edge wear, seat
/// scuffs and upward-facing dust. Returns `(maps, effective_clearcoat,
/// effective_clearcoat_roughness)`.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn bake_weathered_oak(
    s: &mut Scene,
    species: &wood::Species,
    seed: u64,
    size: u32,
    cfg: AgingConfig,
    normal: [f32; 3],
    curvature: f64,
    handling: f64,
    with_scuffs: bool,
) -> Result<(Maps, f32, f32, u64), TextureError> {
    let normal = [
        f64::from(normal[0]),
        f64::from(normal[1]),
        f64::from(normal[2]),
    ];
    let (age_years, env) = (cfg.age_years, cfg.env);
    let noise = Noise::new(seed);
    let wear_noise = Noise::new(seed.wrapping_add(101));
    let bare_oak = [0.64, 0.48, 0.30];
    let scuff_path = [[0.18, 0.25], [0.50, 0.50], [0.82, 0.72]];
    let mut coat_sum = 0.0;
    let mut coat_r_sum = 0.0;
    let mut count = 0u64;

    let maps = MaterialMaps::bake(size, 0.5, |u, v| {
        let g = wood::grain(&noise, species, u, v, wood::Figure::STRAIGHT);
        // Varnished dark-honey oak base before wear.
        let base = WearState {
            albedo: [g.albedo[0] * 0.88, g.albedo[1] * 0.82, g.albedo[2] * 0.76],
            roughness: g.roughness,
            metallic: 0.0,
            height: g.height,
            clearcoat: 0.92,
            clearcoat_roughness: 0.08,
            anisotropy: 0.0,
        };
        // Arms wear hardest along the middle crown where hands and elbows rest.
        let arm_zone = if curvature > 0.5 {
            let edge_band = 1.0 - (2.0 * (u - 0.5)).abs().powi(2);
            (0.45 + 0.55 * edge_band.max(0.0)).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let ew = edge_wear(curvature * arm_zone, age_years, handling, &wear_noise, u, v);
        let d = dust(normal, 0.55, age_years, env, &wear_noise, u, v);
        let sc = if with_scuffs {
            scuffs_along(&scuff_path, u, v, 0.26, age_years, &wear_noise)
        } else {
            0.0
        };
        let out = apply_weathering(
            base,
            WearMasks {
                dust: d,
                edge_wear: ew,
                rust: 0.0,
                fingerprints: fingerprints(handling * 0.4, &wear_noise, u, v) * (1.0 - ew),
                scuffs: sc,
            },
            bare_oak,
        );
        coat_sum += out.clearcoat;
        coat_r_sum += out.clearcoat_roughness;
        count += 1;
        wear_sample(out)
    })?;
    let inv = 1.0 / (count.max(1) as f64);
    let gpu = upload_maps_with_height(s, &maps, 0.0);
    Ok((
        gpu,
        (coat_sum * inv) as f32,
        (coat_r_sum * inv) as f32,
        maps.albedo.hash(),
    ))
}

/// Bakes weathered brass with fingerprints on handled stems and dark oxide /
/// verdigris tarnish concentrated in concave crevices.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn bake_weathered_brass(
    s: &mut Scene,
    seed: u64,
    size: u32,
    cfg: AgingConfig,
    normal: [f32; 3],
    crevice: f64,
    handling: f64,
) -> Result<(Maps, u64), TextureError> {
    let normal = [
        f64::from(normal[0]),
        f64::from(normal[1]),
        f64::from(normal[2]),
    ];
    let (age_years, env) = (cfg.age_years, cfg.env);
    let noise = Noise::new(seed.wrapping_add(17));
    let wear_noise = Noise::new(seed.wrapping_add(211));
    let hum = env.humidity();
    let age_t = 1.0 - float::exp(-age_years * (0.015 + 0.055 * hum));
    let tarnish = (age_t * (0.35 + 0.65 * crevice)).clamp(0.0, 1.0);
    let maps = MaterialMaps::bake(size, 0.25, |u, v| {
        let brushed = noise.fbm(u, v, 1, 160, 2, 0.5);
        let film = noise.warped(u, v, 3, 3, 3, 0.55, 0.35);
        let spots = noise.warped(u + 0.5, v + 0.5, 5, 5, 3, 0.5, 0.45);
        let oxide = tarnish
            * simbiguity_texture::smoothstep(0.30 - 0.65 * tarnish, 0.65 - 0.45 * tarnish, film);
        let green =
            simbiguity_texture::smoothstep(0.72 - 0.55 * tarnish, 0.88 - 0.48 * tarnish, spots)
                * simbiguity_texture::smoothstep(0.15, 0.45, tarnish)
                * (0.35 + 0.65 * crevice);
        let metal_col = simbiguity_texture::mix3(metal::BRASS, metal::OXIDE, oxide);
        let albedo = simbiguity_texture::mix3(
            simbiguity_texture::scale3(metal_col, 1.0 + 0.025 * brushed),
            metal::VERDIGRIS,
            green,
        );
        let base = WearState {
            albedo,
            roughness: ((0.14 + 0.04 * brushed + 0.36 * oxide) * (1.0 - green) + 0.90 * green)
                .clamp(0.08, 0.96),
            metallic: 1.0 - green,
            height: 0.000_02 * brushed + 0.00038 * green,
            clearcoat: 0.0,
            clearcoat_roughness: 0.0,
            anisotropy: 0.25,
        };
        // Fingerprints accumulate with handling & age on smooth non-verdigris brass.
        let fp_strength = handling
            * (1.0 - float::exp(-age_years / 4.0)).max(if age_years > 0.0 { 0.45 } else { 0.0 });
        let fp = fingerprints(fp_strength, &wear_noise, u, v) * (1.0 - green);
        let d = dust(normal, 0.6, age_years, env, &wear_noise, u, v) * 0.65;
        let out = apply_weathering(
            base,
            WearMasks {
                dust: d,
                edge_wear: 0.0,
                rust: 0.0,
                fingerprints: fp,
                scuffs: 0.0,
            },
            metal::BRASS,
        );
        wear_sample(out)
    })?;
    let gpu = upload_maps_with_height(s, &maps, 0.0);
    Ok((gpu, maps.albedo.hash()))
}

/// Bakes weathered cast iron driven by ISO 9223 corrosion depth (`rust_spread`),
/// crevice curvature and ambient dust.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn bake_weathered_iron(
    s: &mut Scene,
    seed: u64,
    size: u32,
    age_years: f64,
    env: Environment,
    normal: [f32; 3],
    curvature: f64,
    ao: f64,
) -> Result<(Maps, u64), TextureError> {
    let normal = [
        f64::from(normal[0]),
        f64::from(normal[1]),
        f64::from(normal[2]),
    ];
    let noise = Noise::new(seed.wrapping_add(31));
    let wear_noise = Noise::new(seed.wrapping_add(307));
    let maps = MaterialMaps::bake(size, 0.25, |u, v| {
        let grit = noise.fbm(u, v, 18, 18, 3, 0.5);
        let base = WearState {
            albedo: simbiguity_texture::scale3([0.16, 0.16, 0.17], 1.0 + 0.10 * grit),
            roughness: (0.44 + 0.08 * grit).clamp(0.28, 0.65),
            metallic: 0.88,
            height: 0.00012 * grit,
            clearcoat: 0.0,
            clearcoat_roughness: 0.0,
            anisotropy: 0.0,
        };
        // Concentric crevice bias near edges of the pan floor (v near 0 or 1).
        let rim_crevice = 1.0 - simbiguity_texture::smoothstep(0.08, 0.35, v.min(1.0 - v));
        let local_curv = curvature - 12.0 * rim_crevice;
        let local_ao = (ao - 0.35 * rim_crevice).clamp(0.1, 1.0);
        let rust_m = rust_spread(local_curv, local_ao, age_years, env, &wear_noise, u, v);
        // Modulate rust crust between deep ferric brown and bright orange ochre so
        // heavily rusted cellar pans still show organic mottled flaking and pitted crevices.
        let flake = wear_noise.fbm(u + 0.37, v + 0.61, 8, 8, 3, 0.55) * 0.5 + 0.5;
        let d = dust(normal, local_ao, age_years, env, &wear_noise, u, v) * 0.45;
        let mut out = apply_weathering(
            base,
            WearMasks {
                dust: d,
                edge_wear: 0.0,
                rust: rust_m * (0.62 + 0.38 * flake),
                fingerprints: 0.0,
                scuffs: 0.0,
            },
            [0.24, 0.24, 0.25],
        );
        if rust_m > 0.05 {
            let tone = simbiguity_texture::mix3(metal::RUST_DARK, metal::RUST_ORANGE, flake);
            out.albedo = simbiguity_texture::mix3(out.albedo, tone, 0.55 * rust_m);
        }
        wear_sample(out)
    })?;
    let gpu = upload_maps_with_height(s, &maps, 0.015);
    Ok((gpu, maps.albedo.hash()))
}

/// Adds an oak armchair centred at `origin` (standing on `y = origin.y`).
#[inline(never)]
fn add_chair(
    s: &mut Scene,
    slab: MeshId,
    cyl: MeshId,
    origin: Vec3,
    frame_mat: Material,
    seat_mat: Material,
    arm_mat: Material,
) {
    const PARTS: &[([f32; 3], [f32; 3], u8, u8)] = &[
        ([-0.22, 0.46, -0.20], [0.052, 0.92, 0.052], 0, 0),
        ([0.22, 0.46, -0.20], [0.052, 0.92, 0.052], 0, 0),
        ([-0.22, 0.32, 0.20], [0.052, 0.64, 0.052], 0, 0),
        ([0.22, 0.32, 0.20], [0.052, 0.64, 0.052], 0, 0),
        ([0.0, 0.44, 0.0], [0.50, 0.048, 0.46], 0, 1),
        ([0.0, 0.39, 0.20], [0.44, 0.055, 0.03], 0, 0),
        ([0.0, 0.62, -0.20], [0.44, 0.075, 0.032], 0, 0),
        ([0.0, 0.74, -0.20], [0.44, 0.075, 0.032], 0, 0),
        ([0.0, 0.87, -0.20], [0.44, 0.075, 0.032], 0, 0),
        ([-0.225, 0.665, 0.24], [0.068, 0.048, 0.08], 0, 2),
        ([0.225, 0.665, 0.24], [0.068, 0.048, 0.08], 0, 2),
    ];
    add_placed(s, &[slab], &[frame_mat, seat_mat, arm_mat], origin, PARTS);
    // Two rounded armrests (high curvature → varnish wears through first!).
    for &ax in &[-0.225, 0.225] {
        let arm_xf = Mat4::translation(origin + Vec3::new(ax, 0.665, 0.02))
            * crate::surface_weather_scenes::rot_axis(Vec3::X, core::f64::consts::FRAC_PI_2)
            * Mat4::scale(Vec3::new(0.044, 0.48, 0.032));
        s.add_node(cyl, arm_xf, arm_mat);
    }
}

/// Adds a brass table lamp standing on `origin` (`y = origin.y`).
#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn add_lamp(
    s: &mut Scene,
    cyl: MeshId,
    ball: MeshId,
    origin: Vec3,
    handled_brass: Material,
    crevice_brass: Material,
    shade_mat: Material,
) {
    const PARTS: &[([f32; 3], [f32; 3], u8, u8)] = &[
        ([0.0, 0.015, 0.0], [0.13, 0.03, 0.13], 0, 0),
        ([0.0, 0.042, 0.0], [0.095, 0.026, 0.095], 0, 1),
        ([0.0, 0.066, 0.0], [0.055, 0.024, 0.055], 0, 1),
        ([0.0, 0.22, 0.0], [0.026, 0.30, 0.026], 0, 0),
        ([0.0, 0.22, 0.0], [0.22, 0.22, 0.22], 1, 0),
        ([0.0, 0.37, 0.0], [0.034, 0.045, 0.034], 0, 1),
        ([0.0, 0.49, 0.0], [0.16, 0.20, 0.16], 0, 2),
        ([0.0, 0.61, 0.0], [0.09, 0.09, 0.09], 1, 0),
    ];
    add_placed(
        s,
        &[cyl, ball],
        &[handled_brass, crevice_brass, shade_mat],
        origin,
        PARTS,
    );
}

/// Adds a cast-iron skillet resting at `origin` (`y = origin.y`), tilted
/// slightly toward `+z` by `tilt_rad` so the rusted cooking bowl is clearly visible.
#[inline(never)]
fn add_pan(
    s: &mut Scene,
    slab: MeshId,
    cyl: MeshId,
    origin: Vec3,
    tilt_rad: f64,
    floor_mat: Material,
    rim_mat: Material,
) {
    let base_xf =
        Mat4::translation(origin) * crate::surface_weather_scenes::rot_axis(Vec3::X, tilt_rad);
    // Heavy flat base disc.
    s.add_node(
        cyl,
        base_xf
            * Mat4::translation(Vec3::new(0.0, 0.012, 0.0))
            * Mat4::scale(Vec3::new(0.155, 0.024, 0.155)),
        floor_mat,
    );
    // Raised skillet rim built from 12 thick bevelled wall segments so the bowl reads clearly.
    let segs = 12usize;
    let rim_r = 0.148;
    for i in 0..segs {
        let a = core::f64::consts::TAU * (i as f64) / (segs as f64);
        let (sa, ca) = float::sin_cos(a);
        let seg_xf = base_xf
            * Mat4::translation(Vec3::new(rim_r * sa, 0.042, rim_r * ca))
            * crate::surface_weather_scenes::rot_axis(Vec3::Y, a)
            * Mat4::scale(Vec3::new(0.086, 0.056, 0.022));
        s.add_node(slab, seg_xf, rim_mat);
    }
    // Forged handle extending right (+x) with slight upward cant.
    let handle_xf = base_xf
        * Mat4::translation(Vec3::new(0.245, 0.058, 0.0))
        * crate::surface_weather_scenes::rot_axis(Vec3::Z, 0.14)
        * Mat4::scale(Vec3::new(0.21, 0.016, 0.044));
    s.add_node(slab, handle_xf, rim_mat);
}

#[inline(never)]
fn bake_pan_mats(
    s: &mut Scene,
    seed: u64,
    size: u32,
    age_years: f64,
    env: Environment,
) -> Result<(Maps, Material, Material, u64), TextureError> {
    let (floor, hash) =
        bake_weathered_iron(s, seed, size, age_years, env, [0.0, 1.0, 0.0], -4.0, 0.65)?;
    let (rim, _) = bake_weathered_iron(
        s,
        seed.wrapping_add(5),
        size,
        age_years,
        env,
        [0.0, 0.6, 0.8],
        -18.0,
        0.30,
    )?;
    Ok((
        floor,
        Material::textured(floor, 1.0, 1.0),
        Material::textured(rim, 1.0, 1.0),
        hash,
    ))
}

/// Builds the room-context prop group: oak armchair, brass lamp on side table,
/// and cast-iron skillet, aged according to `cfg`.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn build_aging_room_props(
    s: &mut Scene,
    baked: &mut Vec<Baked>,
    slab: MeshId,
    cyl: MeshId,
    ball: MeshId,
    cfg: AgingConfig,
    seed: u64,
    prop_size: u32,
    arm_curv: f64,
) -> Result<(), TextureError> {
    let oak_specs = [
        (0u64, [0.0, 0.2, 0.98], 1.5, 0.35, false),
        (2, [0.0, 1.0, 0.0], 0.5, 0.65, true),
        (3, [0.0, 0.85, 0.52], arm_curv, 0.95, false),
    ];
    let mut oak_mats = [Material::textured(Maps::NONE, 1.0, 0.0); 3];
    let mut frame_maps = Maps::NONE;
    let mut hash_oak = 0u64;
    for (i, (off, n, curv, wear, uv_fade)) in oak_specs.into_iter().enumerate() {
        let (maps, c, cr, h) = bake_weathered_oak(
            s,
            &wood::Species::OAK,
            seed.wrapping_add(off),
            prop_size,
            cfg,
            n,
            curv,
            wear,
            uv_fade,
        )?;
        oak_mats[i] = Material::textured(maps, 1.0, 0.0).with_clearcoat(c, cr);
        if i == 0 {
            frame_maps = maps;
            hash_oak = h;
        }
    }
    let [frame_mat, seat_mat, arm_mat] = oak_mats;

    let mut brass_mats = [Material::textured(Maps::NONE, 1.0, 1.0); 2];
    let mut brass_h_maps = Maps::NONE;
    let mut hash_brass = 0u64;
    for (i, (off, n, ao, wear)) in [
        (0u64, [0.0, 0.4, 0.9], 0.25, 0.95),
        (4, [0.0, 0.9, 0.4], 1.0, 0.4),
    ]
    .into_iter()
    .enumerate()
    {
        let (maps, h) =
            bake_weathered_brass(s, seed.wrapping_add(off), prop_size, cfg, n, ao, wear)?;
        brass_mats[i] = scaled_mat(maps, 2.0, 2.0, 1.0).with_multiscatter(true);
        if i == 0 {
            brass_h_maps = maps;
            hash_brass = h;
        }
    }
    let [handled_brass, crevice_brass] = brass_mats;
    let linen_b = bake_with_height(s, Preset::Linen, seed, prop_size, 0.008)?;
    let shade_mat = scaled_mat(linen_b.maps, 4.0, 2.0, 0.0).with_sheen([0.85, 0.80, 0.72], 0.45);

    let (iron_floor_maps, iron_floor, iron_rim, hash_iron) =
        bake_pan_mats(s, seed, prop_size, cfg.age_years, cfg.env)?;

    const SIDE_TABLE: &[([f32; 3], [f32; 3], u8)] = &[
        ([0.45, 0.28, -0.10], [0.95, 0.04, 0.56], 0),
        ([0.02, 0.14, -0.34], [0.045, 0.28, 0.045], 0),
        ([0.88, 0.14, -0.34], [0.045, 0.28, 0.045], 0),
        ([0.02, 0.14, 0.14], [0.045, 0.28, 0.045], 0),
        ([0.88, 0.14, 0.14], [0.045, 0.28, 0.045], 0),
    ];
    add_boxes(s, slab, &[frame_mat], SIDE_TABLE);

    add_chair(
        s,
        slab,
        cyl,
        Vec3::new(-0.55, 0.0, -0.10),
        frame_mat,
        seat_mat,
        arm_mat,
    );
    add_lamp(
        s,
        cyl,
        ball,
        Vec3::new(0.24, 0.30, -0.12),
        handled_brass,
        crevice_brass,
        shade_mat,
    );
    add_pan(
        s,
        slab,
        cyl,
        Vec3::new(0.68, 0.32, 0.02),
        0.34,
        iron_floor,
        iron_rim,
    );

    push_baked(baked, Preset::Oak, seed, frame_maps, 0.5, hash_oak);
    push_baked(baked, Preset::Brass, seed, brass_h_maps, 0.25, hash_brass);
    push_baked(baked, Preset::Rust, seed, iron_floor_maps, 0.25, hash_iron);
    Ok(())
}

/// Builds the side-by-side cast-iron skillet comparison: dry room (ISO C1) on
/// the left vs damp cellar (ISO C4) or outdoors (C5) on the right.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn build_aging_pan_comparison(
    s: &mut Scene,
    baked: &mut Vec<Baked>,
    slab: MeshId,
    cyl: MeshId,
    cfg: AgingConfig,
    seed: u64,
    size: u32,
) -> Result<(), TextureError> {
    let right_env = match cfg.env {
        Environment::Outdoors => Environment::Outdoors,
        _ => Environment::DampCellar,
    };
    let slate_b = bake_with_height(s, Preset::Slate, seed, size, 0.015)?;
    let bench_mat = scaled_mat(slate_b.maps, 1.5, 0.8, 0.0);
    crate::surface_weather_scenes::add_block(
        s,
        slab,
        Vec3::new(0.0, 0.24, 0.0),
        Vec3::new(1.25, 0.06, 0.62),
        bench_mat,
    );
    for (env, x) in [(Environment::DryRoom, -0.34), (right_env, 0.24)] {
        let (floor, floor_mat, rim_mat, hash) = bake_pan_mats(s, seed, size, cfg.age_years, env)?;
        add_pan(
            s,
            slab,
            cyl,
            Vec3::new(x, 0.30, 0.04),
            0.42,
            floor_mat,
            rim_mat,
        );
        push_baked(baked, Preset::Rust, seed, floor, 0.25, hash);
    }
    Ok(())
}

/// Builds the walnut shelf showcase: dusty upward-facing top vs clean vertical
/// front and side faces, with leather-bound books and a brass vessel.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn build_aging_shelf(
    s: &mut Scene,
    baked: &mut Vec<Baked>,
    slab: MeshId,
    cyl: MeshId,
    cfg: AgingConfig,
    seed: u64,
    size: u32,
) -> Result<(), TextureError> {
    let shelf_cfg = AgingConfig {
        age_years: cfg.age_years.max(15.0),
        ..cfg
    };
    let (top_maps, top_c, top_cr, hash_top) = bake_weathered_oak(
        s,
        &wood::Species::WALNUT,
        seed,
        size,
        shelf_cfg,
        [0.0, 1.0, 0.0],
        0.0,
        0.0,
        false,
    )?;
    let (side_maps, side_c, side_cr, hash_side) = bake_weathered_oak(
        s,
        &wood::Species::WALNUT,
        seed,
        size,
        shelf_cfg,
        [0.0, 0.0, 1.0],
        0.0,
        0.0,
        false,
    )?;
    let top_mat = scaled_mat(top_maps, 2.0, 0.7, 0.0).with_clearcoat(top_c, top_cr);
    let side_mat = scaled_mat(side_maps, 2.0, 0.3, 0.0).with_clearcoat(side_c, side_cr);

    let leather_b = bake_with_height(s, Preset::Leather, seed, size, 0.008)?;
    let book_mat = Material::textured(leather_b.maps, 1.0, 0.0);
    let (brass_maps, _) = bake_weathered_brass(s, seed, size, cfg, [0.0, 0.5, 0.85], 0.45, 0.7)?;
    const SHELF_NODES: &[([f32; 3], [f32; 3], u8, u8)] = &[
        ([0.0, 0.62, -0.10], [0.92, 0.08, 0.34], 0, 0),
        ([0.0, 0.662, -0.10], [0.918, 0.008, 0.338], 0, 1),
        ([-0.44, 0.45, -0.10], [0.045, 0.34, 0.34], 0, 0),
        ([0.44, 0.45, -0.10], [0.045, 0.34, 0.34], 0, 0),
        ([-0.24, 0.77, -0.11], [0.05, 0.21, 0.16], 0, 2),
        ([-0.18, 0.76, -0.11], [0.05, 0.19, 0.16], 0, 2),
        ([0.22, 0.74, -0.09], [0.055, 0.15, 0.055], 1, 3),
    ];
    add_placed(
        s,
        &[slab, cyl],
        &[
            side_mat,
            top_mat,
            book_mat,
            Material::textured(brass_maps, 1.0, 1.0),
        ],
        Vec3::ZERO,
        SHELF_NODES,
    );
    push_baked(baked, Preset::Walnut, seed, top_maps, 0.5, hash_top);
    push_baked(baked, Preset::Walnut, seed, side_maps, 0.5, hash_side);
    Ok(())
}

/// Builds the `Mode::Aging` scene for `cfg`, returning `(Scene, baked, bulb)`.
#[inline(never)]
pub fn build_aging_scene(
    cfg: AgingConfig,
    seed: u64,
    size: u32,
) -> Result<(Scene, Vec<Baked>, NodeId), TextureError> {
    let mut s = crate::surface_weather_scenes::scene_with(
        EV100,
        AMBIENT_LUX * 1.4,
        [0.022, 0.022, 0.026, 1.0],
    );

    let slab = crate::surface_weather_scenes::add_unit_cube(&mut s);
    let cyl = add_cyl(&mut s, 1.0, 1.0, 32);
    let ball = add_sphere(&mut s, 0.22, 32, 48);
    let bulb_mesh = add_sphere(&mut s, 0.03, 12, 16);

    // Measure true geometric curvature of a chair armrest cylinder via simbiguity-geometry.
    #[cfg(not(target_arch = "wasm32"))]
    let arm_curv = mean_positive_curvature(
        &simbiguity_render::Mesh::cylinder(0.038, 0.46, 24)
            .to_trimesh()
            .vertex_curvature(),
    );
    #[cfg(target_arch = "wasm32")]
    let arm_curv = ARM_CURV_CYLINDER;

    let mut baked = Vec::new();
    // Keep interactive aging-slider rebuilds responsive (< 400 ms in WASM) by
    // baking multi-object weathered maps at up to 128×128 while preserving
    // requested smaller sizes for unit tests.
    let prop_size = size.min(128);

    // Room floor (floorboards) and back wall (plaster) for grounded context.
    let floor_b = bake_with_height(&mut s, Preset::Floorboards, seed, prop_size, 0.0)?;
    let wall_b = bake_with_height(&mut s, Preset::Plaster, seed, prop_size, 0.0)?;
    let floor_mat = scaled_mat(floor_b.maps, 2.0, 2.0, 0.0);
    let wall_mat = scaled_mat(wall_b.maps, 3.0, 2.0, 0.0).with_tint([0.92, 0.90, 0.86]);
    const ROOM_WALLS: &[([f32; 3], [f32; 3], u8, u8)] = &[
        ([0.0, -0.025, 0.0], [4.4, 0.05, 4.4], 0, 0),
        ([0.0, 1.3, -1.35], [4.4, 2.7, 0.05], 0, 1),
        ([-2.15, 1.3, 0.4], [0.05, 2.7, 4.4], 0, 1),
    ];
    add_placed(
        &mut s,
        &[slab],
        &[floor_mat, wall_mat],
        Vec3::ZERO,
        ROOM_WALLS,
    );

    match cfg.focus {
        AgingFocus::All | AgingFocus::Chair | AgingFocus::Lamp => {
            build_aging_room_props(
                &mut s, &mut baked, slab, cyl, ball, cfg, seed, prop_size, arm_curv,
            )?;
        }
        AgingFocus::Pan => {
            build_aging_pan_comparison(&mut s, &mut baked, slab, cyl, cfg, seed, prop_size)?;
        }
        AgingFocus::Shelf => {
            build_aging_shelf(&mut s, &mut baked, slab, cyl, cfg, seed, prop_size)?;
        }
    }

    let bulb = finish_aging_lights(
        &mut s,
        bulb_mesh,
        &[
            ([0.4, 1.35, 0.85], (BULB_LUMENS * 1.15) as f32, TUNGSTEN),
            ([-1.3, 1.1, 0.9], 260.0, [0.82, 0.90, 1.0]),
        ],
    );
    Ok((s, baked, bulb))
}

/// Builds the `Mode::Parallax` scene: Carrara marble tiles and speckled
/// granite tiles with parallax occlusion mapping on recessed mortar grout,
/// plus swatch medallions of slate, leather, linen, brushed steel and rust.
#[inline(never)]
pub fn build_parallax_scene(
    seed: u64,
    size: u32,
) -> Result<(Scene, Vec<Baked>, NodeId), TextureError> {
    let mut s = crate::surface_weather_scenes::scene_with(
        EV100,
        AMBIENT_LUX * 1.3,
        [0.02, 0.022, 0.028, 1.0],
    );

    let slab = crate::surface_weather_scenes::add_unit_cube(&mut s);
    let ball = add_sphere(&mut s, 0.11, 32, 48);
    let bulb_mesh = add_sphere(&mut s, 0.025, 12, 16);

    let marble = bake_with_height(&mut s, Preset::Marble, seed, size, 0.042)?;
    let granite = bake_with_height(&mut s, Preset::Granite, seed, size, 0.042)?;

    let marble_mat = scaled_mat(marble.maps, 1.5, 1.5, 0.0).with_clearcoat(0.35, 0.09);
    let granite_mat = scaled_mat(granite.maps, 1.5, 1.5, 0.0).with_clearcoat(0.25, 0.14);

    let plinth = cat_raw_tinted("slate", 0.9, [0.35, 0.35, 0.40]);
    const SLABS: &[([f32; 3], [f32; 3], u8)] = &[
        ([-0.46, 0.0, 0.0], [0.84, 0.05, 0.84], 0),
        ([0.46, 0.0, 0.0], [0.84, 0.05, 0.84], 1),
        ([0.0, -0.05, 0.0], [2.6, 0.05, 1.8], 2),
    ];
    add_boxes(&mut s, slab, &[marble_mat, granite_mat, plinth], SLABS);

    let mut baked = Vec::new();
    baked.push(marble);
    baked.push(granite);

    // Five material spheres along the back edge showcasing the remaining new
    // procedural recipes: slate, leather, linen, brushed steel and rust.
    let extras = [
        (Preset::Slate, 0.0, 0.024, 0.0),
        (Preset::Leather, 0.0, 0.015, 0.0),
        (Preset::Linen, 0.0, 0.018, 0.0),
        (Preset::BrushedSteel, 1.0, 0.008, 0.65),
        (Preset::Rust, 1.0, 0.028, 0.0),
    ];
    for (i, (preset, metallic, pom, aniso)) in extras.into_iter().enumerate() {
        let b = bake_with_height(&mut s, preset, seed, size, pom)?;
        let x = -0.68 + 0.34 * (i as f64);
        let mut mat = scaled_mat(b.maps, 2.5, 1.5, metallic);
        if aniso > 0.0 {
            mat = mat.with_anisotropy(aniso, 0.0).with_multiscatter(true);
        }
        s.add_node(ball, Mat4::translation(Vec3::new(x, 0.135, -0.32)), mat);
        baked.push(b);
    }

    let bulb = finish_aging_lights(
        &mut s,
        bulb_mesh,
        &[
            ([0.0, 0.55, 0.55], 380.0, TUNGSTEN),
            ([-0.9, 0.75, 0.6], 140.0, [0.85, 0.92, 1.0]),
        ],
    );
    Ok((s, baked, bulb))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `ARM_CURV_CYLINDER` matches `TriMesh::vertex_curvature()` bit-for-bit.
    #[test]
    fn arm_curv_constant_matches_vertex_curvature() {
        let exact = mean_positive_curvature(
            &simbiguity_render::Mesh::cylinder(0.038, 0.46, 24)
                .to_trimesh()
                .vertex_curvature(),
        );
        assert_eq!(
            ARM_CURV_CYLINDER.to_bits(),
            exact.to_bits(),
            "exact = {exact:?} (0x{:016x})",
            exact.to_bits()
        );
    }

    /// `AgingFocus::from_id` maps 0..=4 to each hero focus and defaults
    /// out-of-range ids to `All`.
    #[test]
    fn aging_focus_from_id_maps_every_variant() {
        assert_eq!(AgingFocus::from_id(0), AgingFocus::All);
        assert_eq!(AgingFocus::from_id(1), AgingFocus::Chair);
        assert_eq!(AgingFocus::from_id(2), AgingFocus::Lamp);
        assert_eq!(AgingFocus::from_id(3), AgingFocus::Pan);
        assert_eq!(AgingFocus::from_id(4), AgingFocus::Shelf);
        assert_eq!(AgingFocus::from_id(99), AgingFocus::All);
    }

    /// `build_aging_scene` builds valid scenes for every focus; dry vs damp pan
    /// comparisons and dusty top vs clean side shelves produce distinct hashes.
    #[test]
    fn build_aging_scene_covers_every_focus_and_differentiates_weathering() {
        for focus in [
            AgingFocus::All,
            AgingFocus::Chair,
            AgingFocus::Lamp,
            AgingFocus::Pan,
            AgingFocus::Shelf,
        ] {
            let cfg = AgingConfig {
                age_years: 50.0,
                env: Environment::DampCellar,
                focus,
            };
            let Ok((scene, baked, _bulb)) = build_aging_scene(cfg, 1, 16) else {
                panic!("aging scene failed for {focus:?}")
            };
            assert!(!scene.nodes.is_empty());
            assert!(baked.len() >= 2);
            if matches!(focus, AgingFocus::Pan | AgingFocus::Shelf) {
                assert_ne!(
                    baked[0].albedo_hash, baked[1].albedo_hash,
                    "comparison surfaces in {focus:?} must weather differently"
                );
            }
        }
    }

    /// `build_parallax_scene` bakes all seven new procedural recipes with
    /// height maps attached and positive `parallax_scale`, and `bake_with_height`
    /// and `upload_maps_with_height` upload all four maps with the requested scale.
    #[test]
    fn build_parallax_scene_attaches_height_maps_for_all_seven_new_recipes() {
        let mut s = Scene::new();
        let Ok(raw) = Preset::Marble.bake(1, 16) else {
            panic!("marble bake failed")
        };
        let uploaded = upload_maps_with_height(&mut s, &raw, 0.03);
        assert!(uploaded.height.is_some());
        assert!((uploaded.parallax_scale - 0.03).abs() < 1e-6);
        let Ok(baked_one) = bake_with_height(&mut s, Preset::Slate, 2, 16, 0.02) else {
            panic!("bake_with_height failed")
        };
        assert_eq!(baked_one.preset, Preset::Slate);
        assert!(baked_one.maps.height.is_some());
        assert!((baked_one.maps.parallax_scale - 0.02).abs() < 1e-6);

        let Ok((scene, baked, _bulb)) = build_parallax_scene(2, 16) else {
            panic!("parallax scene failed")
        };
        assert_eq!(baked.len(), 7);
        assert!(baked
            .iter()
            .all(|b| b.maps.height.is_some() && b.maps.parallax_scale > 0.0));
        assert!(scene.textures.len() >= 28);
    }
}
