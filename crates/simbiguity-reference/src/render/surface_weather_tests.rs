//! Acceptance tests for the unified surface weather layer comparing the live
//! renderer against the deterministic path tracer (`PhotoRenderer`).

use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::brdf::exposure;
use simbiguity_render::camera::OrbitCamera;
use simbiguity_render::probes::GiScene;
use simbiguity_render::scene::{Material, Scene};
use simbiguity_render::{
    MaterialWeather, Mesh, ReflectionProbeSpec, ReflectionProbes, SkyIbl, SurfaceWeather,
};

use super::{render_live, render_reference_with_seed};
use crate::flip;

/// Exact directional radiance of the `±100 m` enclosing night skybox so both
/// the path tracer and the 256×256 [`SkyIbl`] share identical sky illumination.
fn night_sky_color(dir: Vec3) -> [f32; 3] {
    if dir.y >= 0.0 {
        [0.04, 0.06, 0.14]
    } else {
        [0.015, 0.02, 0.03]
    }
}

fn add_night_window_facade(scene: &mut Scene) {
    let slab = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let half = 60.0;
    let span = half * 2.0 + 2.0;
    let thick = 1.0;
    let sky_walls = [
        (
            Vec3::new(0.0, half + 0.5, 0.0),
            Vec3::new(span, thick, span),
            [0.04, 0.06, 0.14],
        ),
        (
            Vec3::new(0.0, -(half + 0.5), 0.0),
            Vec3::new(span, thick, span),
            [0.015, 0.02, 0.03],
        ),
        (
            Vec3::new(half + 0.5, 0.0, 0.0),
            Vec3::new(thick, span, span),
            [0.04, 0.06, 0.14],
        ),
        (
            Vec3::new(-(half + 0.5), 0.0, 0.0),
            Vec3::new(thick, span, span),
            [0.04, 0.06, 0.14],
        ),
        (
            Vec3::new(0.0, 0.0, half + 0.5),
            Vec3::new(span, span, thick),
            [0.04, 0.06, 0.14],
        ),
        (
            Vec3::new(0.0, 0.0, -(half + 0.5)),
            Vec3::new(span, span, thick),
            [0.04, 0.06, 0.14],
        ),
    ];
    for (pos, size, color) in sky_walls {
        scene.add_node(
            slab,
            Mat4::translation(pos) * Mat4::scale(size),
            Material::unlit(color),
        );
    }

    // Nearby facade behind the puddle with a warm golden lit window (`#scene=nightpuddle`).
    scene.add_node(
        slab,
        Mat4::translation(Vec3::new(0.0, 2.2, -3.6)) * Mat4::scale(Vec3::new(10.0, 4.4, 0.4)),
        Material::pbr([0.16, 0.10, 0.08], 0.85, 0.0),
    );
    scene.add_node(
        slab,
        Mat4::translation(Vec3::new(0.0, 1.35, -3.38)) * Mat4::scale(Vec3::new(2.2, 1.5, 0.06)),
        Material::unlit([1.0, 0.68, 0.24]),
    );
}

/// Plan acceptance test (`puddle_mirror_vs_reference`, target `<= 0.08` FLIP):
/// a calm standing puddle sheet (`ior = 1.333`, `roughness = 0.015`, driven by
/// `SurfaceWeather` + `MaterialWeather::with_full_puddle_sheet(true)`) viewed
/// at a grazing street angle reflects a warm golden lit window via live SSR,
/// reflection probes, and sky IBL in close agreement with the unbiased path
/// tracer (`PhotoRenderer`).
#[test]
fn puddle_mirror_vs_reference() {
    let ev100 = 4.0;
    let exp = exposure(ev100).max(1e-12);

    let build_scene = || {
        let mut s = Scene::new();
        s.ev100 = ev100;
        s.ambient_lux = 0.0;
        s.surface_weather = SurfaceWeather {
            rain_rate_mm_h: 0.0,
            time_since_rain_s: 900.0,
            soak: 1.0,
            puddle_level: 1.0,
            dust: 0.0,
            ..SurfaceWeather::NONE
        };
        add_night_window_facade(&mut s);
        let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let puddle = Material::pbr([0.14, 0.16, 0.20], 0.72, 0.0).with_weather(
            MaterialWeather::outdoor(0.6)
                .with_puddle_capacity(1.0)
                .with_full_puddle_sheet(true),
        );
        s.add_node(
            slab,
            Mat4::translation(Vec3::new(0.0, -0.05, 0.0)) * Mat4::scale(Vec3::new(8.0, 0.1, 8.0)),
            puddle,
        );
        s
    };

    let ref_scene = build_scene();
    let mut live_scene = build_scene();
    live_scene.screen_gi.reflections = true;
    live_scene.screen_gi.reflection_distance = 12.0;
    live_scene.sky_ibl = Some(
        SkyIbl::from_radiance(24, |d| night_sky_color(d).map(|c| f64::from(c) / exp), 77)
            .with_outdoor(true),
    );
    let spec = ReflectionProbeSpec {
        position: Vec3::new(0.0, 0.85, -1.2),
        box_min: Vec3::new(-4.5, 0.0, -3.5),
        box_max: Vec3::new(4.5, 4.4, 3.5),
        blend_distance: 1.0,
    };
    let mut rp = ReflectionProbes::from_specs(&[spec]);
    let gi = GiScene::from_scene(&live_scene);
    rp.capture_all_gi(&gi, &live_scene);
    live_scene.reflection_probes = Some(rp);

    let camera = OrbitCamera {
        target: Vec3::new(0.0, 0.55, -2.4),
        yaw: 0.0,
        pitch: 9.0_f64.to_radians(),
        distance: 4.4,
        fov_y: 42.0_f64.to_radians(),
        ..OrbitCamera::default()
    };

    let ref_img = render_reference_with_seed(&ref_scene, &camera, 48, 36, 48, 0x5EED_0026);
    let (live_img, _) = render_live(&live_scene, &camera, 48, 36);
    let (mean_flip, _) = flip(&ref_img, &live_img);

    // Ensure the puddle actually mirrors the warm golden window (not blank).
    let mut max_puddle_red = 0.0_f64;
    for y in (live_img.height / 2 + 2)..live_img.height {
        let idx = (y * live_img.width + live_img.width / 2) as usize;
        max_puddle_red = max_puddle_red.max(live_img.pixels[idx][0]);
    }
    assert!(
        max_puddle_red > 0.15,
        "expected visible reflected golden window in calm puddle, max red = {max_puddle_red:.3}"
    );
    assert!(
        mean_flip <= 0.08,
        "calm puddle mirror live vs path tracer FLIP = {mean_flip:.4} (must be <= 0.08)"
    );
}
