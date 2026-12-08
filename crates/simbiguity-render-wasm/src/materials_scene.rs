//! The materials demo's scene: rough wood, polished brass and plaster under
//! real light bulbs, built in metres, lumens and lux.
//!
//! A bulb hangs `distance` metres above the two spheres; move it twice as
//! far away and every surface gets a quarter of the light (the
//! inverse-square law), so the picture darkens by two photographic stops.
//! The eight-light mode rings the spheres with eight coloured bulbs, the
//! most one PBR draw takes.

use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::brdf::{exposure, PI};
use simbiguity_render::tonemap::{srgb_encode, tonemap};
use simbiguity_render::{LightSource, Material, Mesh, Scene, MAX_LIGHTS};

pub use crate::glass_scenes::{
    bottle_scene, frosted_window_scene, glass_of_water_scene, prism_scene, underwater_scene,
    DEFAULT_GLASS_IOR, DEFAULT_GLASS_ROUGHNESS, DEFAULT_GLASS_TINT, PRESET_BOTTLE, PRESET_FROSTED,
    PRESET_GLASS, PRESET_PRISM, PRESET_UNDERWATER,
};

/// Preset `0`: the standard materials scene (oak, brass, plaster, bulbs).
pub const PRESET_MATERIALS: u32 = 0;
/// Preset `1`: a glossy metal sphere right next to a small bright lamp (MIS).
pub const PRESET_MIS: u32 = 1;
/// Preset `2`: an empty sky-only scene whose photo equals the uniform sky colour.
pub const PRESET_SKY: u32 = 2;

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

/// The scene: plaster floor and back wall, a wooden and a brass sphere, and
/// either one bulb `distance` metres above the spheres or (`lights = 8`) a
/// ring of coloured bulbs. `lights` is clamped to `1..=MAX_LIGHTS`.
pub fn materials_scene(distance: f64, lights: u32) -> Scene {
    let mut s = Scene::new();
    s.ev100 = EV100;
    s.ambient_lux = AMBIENT_LUX;
    s.clear = [0.02, 0.02, 0.025, 1.0];
    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let ball = s.add_mesh(Mesh::sphere(SPHERE_Y, 32, 48));
    let bulb = s.add_mesh(Mesh::sphere(0.035, 12, 16));
    let plaster = Material::pbr(PLASTER, 0.9, 0.0);
    let place = |p: Vec3, size: Vec3| Mat4::translation(p) * Mat4::scale(size);
    s.add_node(
        slab,
        place(Vec3::new(0.0, -0.01, 0.5), Vec3::new(8.0, 0.02, 5.0)),
        plaster,
    );
    s.add_node(
        slab,
        place(Vec3::new(0.0, 1.5, -1.0), Vec3::new(8.0, 3.0, 0.04)),
        plaster,
    );
    s.add_node(
        ball,
        Mat4::translation(Vec3::new(-0.6, SPHERE_Y, 0.0)),
        Material::pbr(WOOD, 0.75, 0.0),
    );
    s.add_node(
        ball,
        Mat4::translation(Vec3::new(0.6, SPHERE_Y, 0.0)),
        Material::pbr(BRASS, 0.2, 1.0),
    );

    let n = lights.clamp(1, MAX_LIGHTS as u32);
    if n == 1 {
        let at = bulb_position(distance);
        s.lights.push(LightSource::Point {
            position: at,
            lumens: BULB_LUMENS,
            range: f64::INFINITY,
            color: TUNGSTEN,
        });
        s.add_node(bulb, Mat4::translation(at), Material::unlit(TUNGSTEN));
    } else {
        for i in 0..n {
            let a = i as f64 / f64::from(n) * core::f64::consts::TAU;
            let at = Vec3::new(1.3 * a.cos(), 0.7, 0.6 + 0.9 * a.sin());
            let c = ring_colour(i);
            s.lights.push(LightSource::Point {
                position: at,
                lumens: RING_LUMENS,
                range: 6.0,
                color: c,
            });
            s.add_node(bulb, Mat4::translation(at), Material::unlit(c));
        }
    }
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
pub fn mis_scene() -> Scene {
    let mut s = Scene::new();
    s.ev100 = 5.0;
    s.ambient_lux = 12.0;
    s.clear = [0.02, 0.02, 0.025, 1.0];
    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let ball = s.add_mesh(Mesh::sphere(0.36, 32, 48));
    let bulb = s.add_mesh(Mesh::sphere(0.025, 12, 16));
    let plaster = Material::pbr(PLASTER, 0.9, 0.0);
    let place = |p: Vec3, size: Vec3| Mat4::translation(p) * Mat4::scale(size);
    s.add_node(
        slab,
        place(Vec3::new(0.0, -0.01, 0.5), Vec3::new(8.0, 0.02, 5.0)),
        plaster,
    );
    s.add_node(
        slab,
        place(Vec3::new(0.0, 1.5, -1.0), Vec3::new(8.0, 3.0, 0.04)),
        plaster,
    );
    s.add_node(
        ball,
        Mat4::translation(Vec3::new(0.0, 0.36, 0.0)),
        Material::pbr([0.92, 0.93, 0.95], 0.14, 1.0),
    );
    let lamp_pos = Vec3::new(-0.42, 0.72, 0.38);
    s.lights.push(LightSource::Point {
        position: lamp_pos,
        lumens: 1600.0,
        range: f64::INFINITY,
        color: TUNGSTEN,
    });
    s.add_node(bulb, Mat4::translation(lamp_pos), Material::unlit(TUNGSTEN));
    s
}

/// Empty sky-only scene with no geometry or lamps: every ray sees the uniform
/// sky radiance (`ambient_lux / π`), so the photo equals the sky colour.
pub fn sky_scene() -> Scene {
    let mut s = Scene::new();
    s.ev100 = EV100;
    s.ambient_lux = AMBIENT_LUX;
    let rad = AMBIENT_LUX / PI * exposure(EV100);
    let mapped = tonemap([rad; 3]);
    let srgb = mapped.map(|c| srgb_encode(c) as f32);
    s.clear = [srgb[0], srgb[1], srgb[2], 1.0];
    s
}

/// Builds the scene for `preset` (`0` = materials, `1` = glossy MIS, `2` = sky,
/// `3` = glass of water, `4` = green bottle, `5` = frosted vs clear,
/// `6` = prism, `7` = underwater TIR).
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
    match preset {
        PRESET_MIS => mis_scene(),
        PRESET_SKY => sky_scene(),
        PRESET_GLASS => glass_of_water_scene(ior, roughness, tint),
        PRESET_BOTTLE => bottle_scene(),
        PRESET_FROSTED => frosted_window_scene(),
        PRESET_PRISM => prism_scene(),
        PRESET_UNDERWATER => underwater_scene(),
        _ => materials_scene(distance, lights),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
