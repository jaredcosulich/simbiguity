//! The materials demo's scene: rough wood, polished brass and plaster under
//! real light bulbs, built in metres, lumens and lux.
//!
//! A bulb hangs `distance` metres above the two spheres; move it twice as
//! far away and every surface gets a quarter of the light (the
//! inverse-square law), so the picture darkens by two photographic stops.
//! The eight-light mode rings the spheres with eight coloured bulbs, the
//! most one PBR draw takes.

use simbiguity_math::Vec3;
use simbiguity_render::brdf::{exposure, PI};
use simbiguity_render::tonemap::{srgb_encode, tonemap};
use simbiguity_render::{ensure_auto_reflection_probes, Material, Mesh, Scene, MAX_LIGHTS};

pub use crate::glass_scenes::{
    bottle_scene, frosted_window_scene, glass_min_deviation_deg, glass_of_water_scene,
    measured_deviation_deg_from_rgb, prism_scene, spectroscope_camera, spectroscope_scene,
    underwater_scene, BK7_CAUCHY_B, BK7_IOR_D, DEFAULT_GLASS_IOR, DEFAULT_GLASS_ROUGHNESS,
    DEFAULT_GLASS_TINT, PRESET_BOTTLE, PRESET_FROSTED, PRESET_GLASS, PRESET_PRISM,
    PRESET_SPECTROSCOPE, PRESET_UNDERWATER, SF11_CAUCHY_B, SF11_IOR_D,
};
pub use crate::lighting_scenes::{
    area_lights_scene, sky_brass_scene, wet_street_scene, PRESET_AREA_LIGHTS, PRESET_SKY_BRASS,
    PRESET_WET_STREET,
};
pub use crate::metal_scenes::{
    brass_tarnish_scene, metal_temper_scene, metals_scene, thin_film_scene,
    DEFAULT_FILM_THICKNESS_NM, DEFAULT_METAL_INDEX, PRESET_METALS, PRESET_TARNISH, PRESET_TEMPER,
    PRESET_THINFILM, TEMPER_MAX_THICKNESS_NM,
};
pub use crate::sss_scenes::{
    backlit_skin_scene, candle_scene, marble_bust_scene, milk_vs_water_scene, PRESET_BACKLIT,
    PRESET_CANDLE, PRESET_MARBLE, PRESET_MILK,
};
use crate::surface_weather_scenes::{
    add_at, add_cyl, add_placed, add_point_light, add_sphere, add_unit_cube, build_studio_room,
    cat_raw,
};
pub use crate::surface_weather_scenes::{
    first_snow_scene, night_puddle_scene, rain_window_scene, street_rain_scene, StreetRainPhase,
    PRESET_FIRST_SNOW, PRESET_NIGHT_PUDDLE, PRESET_RAIN_WINDOW, PRESET_STREET_AFTER,
    PRESET_STREET_BEFORE, PRESET_STREET_DURING,
};

/// Preset `0`: the standard materials scene (oak, brass, plaster, bulbs).
pub const PRESET_MATERIALS: u32 = 0;
/// Preset `1`: a glossy metal sphere right next to a small bright lamp (MIS).
pub const PRESET_MIS: u32 = 1;
/// Preset `2`: an empty sky-only scene whose photo equals the uniform sky colour.
pub const PRESET_SKY: u32 = 2;
/// Preset `8`: raw oak vs varnished oak (clearcoat) under identical lighting.
pub const PRESET_CLEARCOAT: u32 = 8;
/// Preset `9`: velvet and satin cushions at grazing light (Charlie/Neubelt sheen).
pub const PRESET_SHEEN: u32 = 9;
/// Preset `10`: brushed-steel kettle with stretched highlights and rotated anisotropy.
pub const PRESET_ANISO: u32 = 10;
/// Preset `11`: rough gold sphere before and after Kulla–Conty energy compensation.
pub const PRESET_MULTISCATTER: u32 = 11;

/// Flux of the single bulb: about a 60 W tungsten lamp.
pub const BULB_LUMENS: f64 = 800.0;
/// Flux of each bulb in the eight-light ring.
pub const RING_LUMENS: f64 = 150.0;
/// Camera exposure, EV₁₀₀: a dim living room.
pub const EV100: f64 = 4.0;
/// Light bounced off the plaster walls, reaching everything evenly, lux.
/// Roughly a third of what the bulb puts on the floor directly below it:
/// pale walls return most of the light they get.
pub const AMBIENT_LUX: f64 = 18.0;
/// Height of the sphere centres above the floor, metres.
pub const SPHERE_Y: f64 = 0.25;

/// Rough wood: warm, diffuse, a broad dull sheen.
pub const WOOD: [f32; 3] = [0.42, 0.26, 0.14];
/// Polished brass: a yellow metal (its colour is its reflectance).
pub const BRASS: [f32; 3] = [0.91, 0.78, 0.42];
/// Lime plaster: bright, almost white, matte.
pub const PLASTER: [f32; 3] = [0.82, 0.8, 0.75];
/// Warm tungsten light, normalised so its brightest channel is 1.
pub const TUNGSTEN: [f32; 3] = [1.0, 0.8, 0.58];

#[inline(never)]
fn add_sphere_pair(s: &mut Scene, radius: f64, x: f64, left: Material, right: Material) {
    let ball = add_sphere(s, radius, 32, 48);
    add_at(s, ball, Vec3::new(-x, radius, 0.0), left);
    add_at(s, ball, Vec3::new(x, radius, 0.0), right);
}

/// The scene: plaster floor and back wall, a wooden and a brass sphere, and
/// either one bulb `distance` metres above the spheres or (`lights = 8`) a
/// ring of coloured bulbs. `lights` is clamped to `1..=MAX_LIGHTS`.
#[inline(never)]
pub fn materials_scene(distance: f64, lights: u32) -> Scene {
    let mut s = studio_room(EV100, AMBIENT_LUX);
    add_sphere_pair(
        &mut s,
        SPHERE_Y,
        0.6,
        cat_raw("oak", 0.75),
        cat_raw("brass", 0.2),
    );
    let bulb = add_sphere(&mut s, 0.035, 12, 16);

    let n = lights.clamp(1, MAX_LIGHTS as u32);
    for i in 0..n {
        let (at, lumens, range, c) = if n == 1 {
            (
                bulb_position(distance),
                BULB_LUMENS,
                f64::INFINITY,
                TUNGSTEN,
            )
        } else {
            let a = i as f64 / f64::from(n) * core::f64::consts::TAU;
            (
                Vec3::new(1.3 * a.cos(), 0.7, 0.6 + 0.9 * a.sin()),
                RING_LUMENS,
                6.0,
                ring_colour(i),
            )
        };
        add_point_light(&mut s, at, lumens, range, c);
        add_at(
            &mut s,
            bulb,
            at,
            crate::surface_weather_scenes::unlit_glow(c),
        );
    }
    crate::surface_weather_scenes::apply_look(&mut s, 0.0);
    ensure_auto_reflection_probes(&mut s, None);
    s
}

/// The single bulb sits `distance` metres straight above the point midway
/// between the two spheres' centres.
pub fn bulb_position(distance: f64) -> Vec3 {
    Vec3::new(0.0, SPHERE_Y + distance.max(0.05), 0.0)
}

/// The colour of bulb `i` in the eight-light ring: a rainbow, so each
/// light's contribution can be told apart on the spheres.
pub fn ring_colour(i: u32) -> [f32; 3] {
    const C: [[f32; 3]; 8] = [
        [1.0, 0.35, 0.3],
        [1.0, 0.7, 0.3],
        [0.95, 1.0, 0.4],
        [0.4, 1.0, 0.45],
        [0.35, 0.95, 1.0],
        [0.4, 0.5, 1.0],
        [0.75, 0.4, 1.0],
        [1.0, 0.45, 0.8],
    ];
    C[i as usize % 8]
}

/// Glossy metal sphere next to a small bright lamp: the case that relies on
/// multiple importance sampling (MIS) between light sampling and GGX VNDF
/// sampling for fast, noise-free convergence.
#[inline(never)]
pub fn mis_scene() -> Scene {
    let mut s = studio_room(5.0, 12.0);
    let ball = add_sphere(&mut s, 0.36, 32, 48);
    let bulb = add_sphere(&mut s, 0.025, 12, 16);
    add_at(
        &mut s,
        ball,
        Vec3::new(0.0, 0.36, 0.0),
        cat_raw("silver", 0.14),
    );
    crate::metal_scenes::add_point_lamps(&mut s, bulb, &[([-0.42, 0.72, 0.38], 1600.0, TUNGSTEN)]);
    s
}

/// Empty sky-only scene with no geometry or lamps: every ray sees the uniform
/// sky radiance (`ambient_lux / π`), so the photo equals the sky colour.
#[inline(never)]
pub fn sky_scene() -> Scene {
    let rad = AMBIENT_LUX / PI * exposure(EV100);
    let mapped = tonemap([rad; 3]);
    let srgb = mapped.map(|c| srgb_encode(c) as f32);
    let mut s = crate::surface_weather_scenes::scene_with(
        EV100,
        AMBIENT_LUX,
        [srgb[0], srgb[1], srgb[2], 1.0],
    );
    crate::surface_weather_scenes::apply_look(&mut s, 0.0);
    s
}

/// Builds the scene for `preset` (`0` = materials, `1` = glossy MIS, `2` = sky,
/// `3` = glass of water, `4` = green bottle, `5` = frosted vs clear,
/// `6` = prism, `7` = underwater TIR, `8` = clearcoat oak, `9` = velvet/satin sheen,
/// `10` = brushed-steel anisotropy, `11` = rough gold multiscatter).
pub fn photo_preset_scene(preset: u32, distance: f64, lights: u32) -> Scene {
    photo_preset_scene_with_glass(
        preset,
        distance,
        lights,
        DEFAULT_GLASS_IOR,
        DEFAULT_GLASS_ROUGHNESS,
        DEFAULT_GLASS_TINT,
    )
}

fn temper_default_scene() -> Scene {
    metal_temper_scene(DEFAULT_METAL_INDEX, DEFAULT_FILM_THICKNESS_NM)
}
fn spectroscope_sf11_scene() -> Scene {
    spectroscope_scene("sf11")
}

/// Like [`photo_preset_scene`], passing the interactive glass sliders
/// `(ior, roughness, tint)` for [`PRESET_GLASS`].
pub fn photo_preset_scene_with_glass(
    preset: u32,
    distance: f64,
    lights: u32,
    ior: f64,
    roughness: f64,
    tint: f64,
) -> Scene {
    if preset == PRESET_GLASS {
        return glass_of_water_scene(ior, roughness, tint);
    }
    if (PRESET_STREET_BEFORE..=PRESET_STREET_AFTER).contains(&preset) {
        let phase = match preset {
            PRESET_STREET_BEFORE => StreetRainPhase::Before,
            PRESET_STREET_DURING => StreetRainPhase::During,
            _ => StreetRainPhase::AfterOneHour,
        };
        return street_rain_scene(phase);
    }
    const TABLE: [Option<fn() -> Scene>; 30] = [
        None,
        Some(mis_scene),
        Some(sky_scene),
        None,
        Some(bottle_scene),
        Some(frosted_window_scene),
        Some(prism_scene),
        Some(underwater_scene),
        Some(clearcoat_scene),
        Some(sheen_scene),
        Some(aniso_scene),
        Some(multiscatter_scene),
        Some(metals_scene),
        Some(temper_default_scene),
        Some(thin_film_scene),
        Some(brass_tarnish_scene),
        Some(marble_bust_scene),
        Some(candle_scene),
        Some(backlit_skin_scene),
        Some(milk_vs_water_scene),
        Some(sky_brass_scene),
        Some(area_lights_scene),
        Some(wet_street_scene),
        None,
        None,
        None,
        Some(night_puddle_scene),
        Some(first_snow_scene),
        Some(rain_window_scene),
        Some(spectroscope_sf11_scene),
    ];
    if let Some(Some(build)) = TABLE.get(preset as usize) {
        return build();
    }
    materials_scene(distance, lights)
}

/// Shared studio room shell: plaster floor and back wall.
fn studio_room(ev100: f64, ambient_lux: f64) -> Scene {
    let plaster = cat_raw("lime-plaster", 0.9);
    build_studio_room(
        ev100,
        ambient_lux,
        [0.02, 0.02, 0.025, 1.0],
        plaster,
        plaster,
        -1.0,
    )
}

/// Raw oak (left) vs varnished oak (right) under the same 1100 lm tungsten lamp:
/// clearcoat adds a crisp dielectric specular layer over the matte wood base.
#[inline(never)]
pub fn clearcoat_scene() -> Scene {
    let mut s = studio_room(EV100, AMBIENT_LUX);
    let raw_oak = cat_raw("oak", 0.65);
    let mut coated_oak = raw_oak;
    coated_oak.clearcoat = 1.0;
    coated_oak.clearcoat_roughness = 0.11;
    add_sphere_pair(&mut s, 0.32, 0.58, raw_oak, coated_oak);
    let bulb = add_sphere(&mut s, 0.035, 12, 16);
    crate::metal_scenes::add_point_lamps(&mut s, bulb, &[([0.0, 1.25, 0.65], 1100.0, TUNGSTEN)]);
    s
}

/// Velvet (left) and satin (right) cushions lit at grazing angles to highlight
/// the Charlie / Neubelt microfibre sheen rim.
#[inline(never)]
pub fn sheen_scene() -> Scene {
    let mut s = crate::surface_weather_scenes::scene_with(4.2, 10.0, [0.02, 0.02, 0.025, 1.0]);
    let slab = add_unit_cube(&mut s);
    let backdrop = cat_raw("slate", 0.92);
    let cushion = add_sphere(&mut s, 0.38, 32, 48);
    let bulb = add_sphere(&mut s, 0.03, 12, 16);
    let mut velvet = cat_raw("velvet", 0.90);
    velvet.sheen_color = [0.92, 0.34, 0.40];
    velvet.sheen_roughness = 0.35;
    let mut satin = cat_raw("satin", 0.42);
    satin.sheen_color = [0.65, 0.78, 1.0];
    satin.sheen_roughness = 0.30;
    satin.anisotropy = 0.60;
    satin.anisotropy_rotation = 0.0;
    const NODES: &[([f32; 3], [f32; 3], u8, u8)] = &[
        ([0.0, -0.01, 0.5], [8.0, 0.02, 5.0], 0, 0),
        ([0.0, 1.5, -1.0], [8.0, 3.0, 0.04], 0, 0),
        ([-0.56, 0.26, 0.0], [1.15, 0.68, 0.95], 1, 1),
        ([0.56, 0.26, 0.0], [1.15, 0.68, 0.95], 1, 2),
    ];
    add_placed(
        &mut s,
        &[slab, cushion],
        &[backdrop, velvet, satin],
        Vec3::ZERO,
        NODES,
    );
    // Low grazing rim lights on either side + soft front fill.
    const LAMPS: &[([f32; 3], f32, [f32; 3])] = &[
        ([-1.35, 0.62, -0.25], 950.0, [1.0, 0.92, 0.82]),
        ([1.35, 0.62, -0.25], 950.0, [0.85, 0.92, 1.0]),
        ([0.0, 1.05, 1.25], 400.0, TUNGSTEN),
    ];
    crate::metal_scenes::add_point_lamps(&mut s, bulb, LAMPS);
    s
}

#[inline(never)]
fn sweep_pipe(path: &[Vec3], r: f64) -> Mesh {
    let mut prof = [[0.0; 2]; 12];
    for (i, slot) in prof.iter_mut().enumerate() {
        let a = (i as f64) * (core::f64::consts::TAU / 12.0);
        let (s, c) = simbiguity_math::float::sin_cos(a);
        *slot = [r * c, r * s];
    }
    Mesh::from_trimesh(&simbiguity_geometry::TriMesh::sweep(&prof, path))
}

/// Brushed-steel kettle (left, horizontal lathe brushing) next to a rotated
/// brushed-steel cylinder (right, 90° rotated anisotropy) showing perpendicular
/// stretched specular streaks.
#[inline(never)]
pub fn aniso_scene() -> Scene {
    let mut s = studio_room(4.5, 16.0);
    s.enable_energy_lut();
    let body = add_cyl(&mut s, 0.28, 0.40, 48);
    let dome = add_sphere(&mut s, 0.27, 24, 48);
    let knob = add_sphere(&mut s, 0.045, 12, 16);
    let spout = s.add_mesh(sweep_pipe(
        &[
            Vec3::new(0.22, 0.14, 0.0),
            Vec3::new(0.36, 0.26, 0.0),
            Vec3::new(0.41, 0.40, 0.0),
        ],
        0.032,
    ));
    let handle = s.add_mesh(sweep_pipe(
        &[
            Vec3::new(-0.26, 0.36, 0.0),
            Vec3::new(-0.40, 0.32, 0.0),
            Vec3::new(-0.40, 0.12, 0.0),
            Vec3::new(-0.26, 0.08, 0.0),
        ],
        0.022,
    ));
    let bulb = add_sphere(&mut s, 0.032, 12, 16);

    let mut brushed_h = cat_raw("brushed-steel", 0.36);
    brushed_h.anisotropy = 0.85;
    brushed_h.anisotropy_rotation = 0.0;
    brushed_h.multiscatter = true;
    let mut brushed_v = brushed_h;
    brushed_v.anisotropy_rotation = core::f32::consts::FRAC_PI_2;
    let grip = cat_raw("rubber", 0.55);

    const PARTS: &[([f32; 3], [f32; 3], u8, u8)] = &[
        ([-0.52, 0.20, 0.0], [1.0, 1.0, 1.0], 0, 0),
        ([-0.52, 0.40, 0.0], [1.0, 0.42, 1.0], 1, 0),
        ([-0.52, 0.54, 0.0], [1.0, 1.0, 1.0], 2, 2),
        ([-0.52, 0.0, 0.0], [1.0, 1.0, 1.0], 3, 0),
        ([-0.52, 0.0, 0.0], [1.0, 1.0, 1.0], 4, 2),
        ([0.58, 0.20, 0.0], [1.0, 1.0, 1.0], 0, 1),
        ([0.58, 0.40, 0.0], [1.0, 0.42, 1.0], 1, 1),
    ];
    add_placed(
        &mut s,
        &[body, dome, knob, spout, handle],
        &[brushed_h, brushed_v, grip],
        Vec3::ZERO,
        PARTS,
    );

    crate::metal_scenes::add_point_lamps(
        &mut s,
        bulb,
        &[([0.05, 1.15, 0.95], 1500.0, [1.0, 0.96, 0.90])],
    );
    s
}

/// Two identical rough gold spheres (`roughness = 0.95`, `metallic = 1.0`):
/// single-scattering GGX on the left (too dark) vs Kulla–Conty multiple-scattering
/// energy compensation on the right (keeps its brightness and saturation).
#[inline(never)]
pub fn multiscatter_scene() -> Scene {
    let mut s = studio_room(4.6, 10.0);
    s.enable_energy_lut();
    let mut single = cat_raw("gold", 0.95);
    single.multiscatter = false;
    let mut multi = single;
    multi.multiscatter = true;
    add_sphere_pair(&mut s, 0.34, 0.56, single, multi);
    let bulb = add_sphere(&mut s, 0.035, 12, 16);
    const LAMPS: &[([f32; 3], f32, [f32; 3])] = &[
        ([0.0, 1.35, 0.85], 2200.0, [1.0, 0.96, 0.90]),
        ([-1.2, 0.85, 0.9], 700.0, [0.92, 0.95, 1.0]),
        ([1.2, 0.85, 0.9], 700.0, [1.0, 0.90, 0.78]),
    ];
    crate::metal_scenes::add_point_lamps(&mut s, bulb, LAMPS);
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_render::LightSource;

    /// The one-bulb scene carries exactly one light: an 800 lm tungsten
    /// bulb, about what a 60 W household lamp gives.
    #[test]
    fn one_bulb_scene_has_one_800_lumen_light() {
        let s = materials_scene(1.0, 1);
        assert_eq!(s.lights.len(), 1);
        match s.lights[0] {
            LightSource::Point { lumens, color, .. } => {
                assert_eq!(lumens, BULB_LUMENS);
                assert_eq!(color, TUNGSTEN);
            }
            other => panic!("expected a point light, got {other:?}"),
        }
    }

    /// Asking for eight lights gives a ring of eight; asking for more is
    /// clamped to eight, the most one PBR draw can carry.
    #[test]
    fn ring_holds_eight_lights_and_never_more() {
        assert_eq!(materials_scene(1.0, 8).lights.len(), 8);
        assert_eq!(materials_scene(1.0, 20).lights.len(), MAX_LIGHTS);
        assert_eq!(materials_scene(1.0, 0).lights.len(), 1);
    }

    /// Every scene has the same four solid objects (floor, wall, two
    /// spheres) plus one visible bulb per light.
    #[test]
    fn scene_has_room_spheres_and_one_bulb_per_light() {
        assert_eq!(materials_scene(1.0, 1).nodes.len(), 4 + 1);
        assert_eq!(materials_scene(1.0, 8).nodes.len(), 4 + 8);
    }

    /// The bulb hangs `distance` metres above the sphere centres, so moving
    /// it from 1 m to 2 m raises it by exactly one metre.
    #[test]
    fn bulb_hangs_distance_above_the_spheres() {
        assert!((bulb_position(1.0).y - (SPHERE_Y + 1.0)).abs() < 1e-12);
        assert!((bulb_position(2.0).y - bulb_position(1.0).y - 1.0).abs() < 1e-12);
        assert_eq!(bulb_position(2.0).x, 0.0);
    }

    /// A zero or negative distance would put the bulb inside the spheres
    /// (and make the inverse-square law blow up), so it is held at 5 cm.
    #[test]
    fn bulb_never_sits_inside_the_spheres() {
        assert!((bulb_position(0.0).y - (SPHERE_Y + 0.05)).abs() < 1e-12);
        assert!((bulb_position(-3.0).y - (SPHERE_Y + 0.05)).abs() < 1e-12);
    }

    /// The eight ring colours are all different, so a learner can match
    /// each coloured highlight on the brass ball to its bulb; the ninth
    /// wraps round to the first.
    #[test]
    fn ring_colours_are_distinct_and_wrap() {
        for i in 0..8 {
            for j in (i + 1)..8 {
                assert_ne!(ring_colour(i), ring_colour(j));
            }
        }
        assert_eq!(ring_colour(8), ring_colour(0));
    }

    /// The glossy MIS preset holds one glossy metallic sphere and one bright
    /// tungsten lamp, while the sky preset holds no geometry or lights.
    #[test]
    fn mis_and_sky_presets_build_expected_scenes() {
        let mis = mis_scene();
        assert_eq!(mis.lights.len(), 1);
        assert_eq!(mis.nodes.len(), 4);

        let sky = sky_scene();
        assert!(sky.lights.is_empty());
        assert!(sky.nodes.is_empty());

        assert_eq!(photo_preset_scene(PRESET_MIS, 1.0, 1).lights.len(), 1);
        assert!(photo_preset_scene(PRESET_SKY, 1.0, 1).nodes.is_empty());
        assert_eq!(photo_preset_scene(PRESET_MATERIALS, 1.0, 1).nodes.len(), 5);
    }

    /// Layered-surface presets build the clearcoat, sheen, anisotropy and
    /// multiscatter showcases with the expected layered materials and LUTs.
    #[test]
    fn layered_surface_presets_build_expected_scenes() {
        let coat = clearcoat_scene();
        assert!(coat.nodes.iter().any(|n| n.material.clearcoat > 0.5));
        assert!(coat.nodes.iter().any(|n| n.material.clearcoat == 0.0));
        assert_eq!(
            photo_preset_scene(PRESET_CLEARCOAT, 1.0, 1).nodes.len(),
            coat.nodes.len()
        );

        let sheen = sheen_scene();
        assert!(sheen.nodes.iter().any(|n| n.material.sheen_color[0] > 0.5));
        assert!(sheen.nodes.iter().any(|n| n.material.anisotropy > 0.0));
        assert_eq!(
            photo_preset_scene(PRESET_SHEEN, 1.0, 1).nodes.len(),
            sheen.nodes.len()
        );

        let aniso = aniso_scene();
        assert!(aniso.energy_lut.is_some());
        assert!(aniso
            .nodes
            .iter()
            .any(|n| n.material.anisotropy > 0.5 && n.material.anisotropy_rotation == 0.0));
        assert!(aniso
            .nodes
            .iter()
            .any(|n| n.material.anisotropy > 0.5 && n.material.anisotropy_rotation > 1.0));
        assert_eq!(
            photo_preset_scene(PRESET_ANISO, 1.0, 1).nodes.len(),
            aniso.nodes.len()
        );

        let ms = multiscatter_scene();
        assert!(ms.energy_lut.is_some());
        assert!(ms.nodes.iter().any(|n| n.material.multiscatter));
        assert!(ms
            .nodes
            .iter()
            .any(|n| !n.material.multiscatter && n.material.metallic > 0.9));
        assert_eq!(
            photo_preset_scene(PRESET_MULTISCATTER, 1.0, 1).nodes.len(),
            ms.nodes.len()
        );

        let temper = temper_default_scene();
        assert!(!temper.nodes.is_empty());
    }
}
