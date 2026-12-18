//! Acceptance tests for high-resolution prefiltered sky IBL, live local
//! reflection probes, and multiple-scattering rough-metal energy conservation.

use simbiguity_geometry::Ray;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::brdf::exposure;
use simbiguity_render::camera::OrbitCamera;
use simbiguity_render::scene::{Material, Scene};
use simbiguity_render::{Mesh, SkyIbl};

use super::{render_live, render_reference_with_seed, trace_live_ray_linear};
use crate::flip;

/// Directional radiance of the 6-wall enclosing studio skybox (`±50 m` cube)
/// used by [`mirror_sphere_matches_reference_env`] so both the path tracer and
/// the 256×256 [`SkyIbl`] evaluate the exact same environment function.
fn studio_skybox_face_color(dir: Vec3) -> [f32; 3] {
    let ax = dir.x.abs();
    let ay = dir.y.abs();
    let az = dir.z.abs();
    if ay >= ax && ay >= az {
        if dir.y >= 0.0 {
            [0.35, 0.62, 0.98] // crisp blue sky zenith (+Y)
        } else {
            [0.14, 0.13, 0.12] // dark slate ground (-Y)
        }
    } else if ax >= ay && ax >= az {
        if dir.x >= 0.0 {
            [1.00, 0.72, 0.36] // warm golden east (+X)
        } else {
            [0.24, 0.36, 0.56] // cool twilight west (-X)
        }
    } else if dir.z >= 0.0 {
        [0.86, 0.42, 0.28] // warm terracotta south (+Z)
    } else {
        [0.32, 0.54, 0.46] // muted sage north (-Z)
    }
}

fn add_enclosing_skybox(scene: &mut Scene) {
    let slab = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let half = 50.0;
    let span = 102.0;
    let thick = 1.0;
    let walls = [
        (
            Vec3::new(0.0, half + 0.5, 0.0),
            Vec3::new(span, thick, span),
            studio_skybox_face_color(Vec3::Y),
        ),
        (
            Vec3::new(0.0, -(half + 0.5), 0.0),
            Vec3::new(span, thick, span),
            studio_skybox_face_color(-Vec3::Y),
        ),
        (
            Vec3::new(half + 0.5, 0.0, 0.0),
            Vec3::new(thick, span, span),
            studio_skybox_face_color(Vec3::X),
        ),
        (
            Vec3::new(-(half + 0.5), 0.0, 0.0),
            Vec3::new(thick, span, span),
            studio_skybox_face_color(-Vec3::X),
        ),
        (
            Vec3::new(0.0, 0.0, half + 0.5),
            Vec3::new(span, span, thick),
            studio_skybox_face_color(Vec3::Z),
        ),
        (
            Vec3::new(0.0, 0.0, -(half + 0.5)),
            Vec3::new(span, span, thick),
            studio_skybox_face_color(-Vec3::Z),
        ),
    ];
    for (pos, size, color) in walls {
        scene.add_node(
            slab,
            Mat4::translation(pos) * Mat4::scale(size),
            Material::unlit(color),
        );
    }
}

/// Plan acceptance test (`mirror_sphere_matches_reference_env`, target `<= 0.05`
/// FLIP): a mirror metallic sphere rendered with our 256×256 prefiltered
/// `SkyIbl` (with SSR disabled so 100% of reflection comes from `SkyIbl`)
/// matches the deterministic path tracer (`PhotoRenderer`) bouncing off the
/// exact same directional environment within `<= 0.05` mean FLIP.
#[test]
fn mirror_sphere_matches_reference_env() {
    let ev100 = 4.0;
    let exp = exposure(ev100).max(1e-12);

    let build_scene = || {
        let mut s = Scene::new();
        s.ev100 = ev100;
        s.ambient_lux = 0.0;
        add_enclosing_skybox(&mut s);
        let ball = s.add_mesh(Mesh::sphere(0.65, 48, 72));
        let mirror = Material::pbr([0.96, 0.96, 0.96], 0.0, 1.0).with_multiscatter(true);
        s.add_node(ball, Mat4::IDENTITY, mirror);
        s
    };

    let ref_scene = build_scene();
    let mut live_scene = build_scene();
    live_scene.screen_gi.reflections = false;
    live_scene.sky_ibl = Some(
        SkyIbl::from_radiance(
            24,
            |d| studio_skybox_face_color(d).map(|c| f64::from(c) / exp),
            1,
        )
        .with_outdoor(true),
    );

    let camera = OrbitCamera {
        target: Vec3::ZERO,
        yaw: 0.45,
        pitch: 0.22,
        distance: 1.85,
        fov_y: 45f64.to_radians(),
        ..OrbitCamera::default()
    };

    let ref_img = render_reference_with_seed(&ref_scene, &camera, 48, 48, 32, 0x5EED_0001);
    let (live_img, _) = render_live(&live_scene, &camera, 48, 48);
    let (mean_flip, _) = flip(&ref_img, &live_img);
    assert!(
        mean_flip <= 0.05,
        "mirror sphere under 256² SkyIbl vs path tracer FLIP = {mean_flip:.4} (must be <= 0.05)"
    );
}

/// Plan acceptance test (`rough_metal_specular_energy`, required `1.0 ± 3%`):
/// white-furnace energy conservation check for a white conductor (`albedo = 1`,
/// `metallic = 1`, `multiscatter = true`) inside a uniform unit-radiance
/// `SkyIbl` (`L = 1`) across the full roughness range `0.0..=1.0`, compared
/// against the exact white-furnace reference (`1.0`).
#[test]
fn rough_metal_specular_energy() {
    let ibl = SkyIbl::uniform([1.0, 1.0, 1.0]).with_outdoor(true);
    let ray = Ray::new(Vec3::new(0.0, 0.0, 2.0), Vec3::new(0.0, 0.0, -1.0));
    let angled = Ray::new(Vec3::new(0.35, 0.20, 2.0), Vec3::new(0.0, 0.0, -1.0));

    for roughness in [0.0, 0.15, 0.35, 0.55, 0.75, 0.90, 1.0] {
        let mut s = Scene::new();
        s.ambient_lux = 0.0;
        s.sky_ibl = Some(ibl.clone());
        s.screen_gi.reflections = false;
        let ball = s.add_mesh(Mesh::sphere(0.8, 32, 48));
        let metal = Material::pbr([1.0, 1.0, 1.0], roughness, 1.0).with_multiscatter(true);
        s.add_node(ball, Mat4::IDENTITY, metal);

        for probe_ray in [&ray, &angled] {
            let rad = trace_live_ray_linear(&s, probe_ray);
            for (c, &val) in rad.iter().enumerate() {
                let err = (val - 1.0).abs();
                assert!(
                    err <= 0.03,
                    "white-furnace rough metal energy r={roughness} ch={c}: got {val:.5}, expected 1.0 ± 0.03 (err={err:.5})"
                );
            }
        }
    }
}
