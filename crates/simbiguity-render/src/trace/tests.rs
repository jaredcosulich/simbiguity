use alloc::vec;

use simbiguity_core::Rng;
use simbiguity_geometry::Ray;
use simbiguity_math::{Mat4, Vec3};

use crate::brdf::{exposure, PI};
use crate::camera::OrbitCamera;
use crate::mesh::Mesh;
use crate::scene::{LightSource, Material, Scene};
use crate::tonemap::{srgb_encode, tonemap};
use crate::trace::{
    balance_heuristic, ggx_vndf_pdf, pixel_seed, power_heuristic, sample_ggx_vndf, smith_g1,
    trace_radiance, trace_radiance_with, Bsdf, DirectStrategy, PhotoRenderer, SphereLight,
    TraceMaterial, TraceScene, TraceTriangle,
};

/// Builds a two-triangle horizontal plane at `y = 0` of half-extent `half`
/// with upward normal `+Y`.
fn plane_scene(
    half: f64,
    bsdf: Bsdf,
    lights: alloc::vec::Vec<LightSource>,
    area_lights: alloc::vec::Vec<SphereLight>,
    sky: [f64; 3],
) -> TraceScene {
    let p0 = Vec3::new(-half, 0.0, -half);
    let p1 = Vec3::new(-half, 0.0, half);
    let p2 = Vec3::new(half, 0.0, half);
    let p3 = Vec3::new(half, 0.0, -half);
    let n = Vec3::Y;
    let triangles = vec![
        TraceTriangle {
            p: [p0, p1, p2],
            n: [n; 3],
            face_normal: n,
            material: 0,
        },
        TraceTriangle {
            p: [p0, p2, p3],
            n: [n; 3],
            face_normal: n,
            material: 0,
        },
    ];
    let materials = vec![TraceMaterial {
        bsdf,
        emission: [0.0; 3],
    }];
    TraceScene::from_parts(triangles, materials, lights, area_lights, sky)
}

/// Builds a unit sphere centred at the origin with `bsdf` in a uniform `sky`.
fn furnace_sphere(bsdf: Bsdf, sky: [f64; 3]) -> TraceScene {
    let mut s = Scene::new();
    let ball = s.add_mesh(Mesh::sphere(1.0, 24, 32));
    s.add_node(
        ball,
        Mat4::IDENTITY,
        Material::pbr([1.0, 1.0, 1.0], 0.5, 0.0),
    );
    let mut trace = TraceScene::from_scene(&s);
    trace.materials[0].bsdf = bsdf;
    trace.sky = sky;
    trace
}

/// White-furnace test for Lambertian reflectance: a diffuse white sphere
/// (`albedo = 1`) inside a uniform unit sky (`radiance = 1`) must return
/// `1.0 ± 0.01` across 4096 samples so it disappears against the background.
#[test]
fn lambert_white_furnace_is_invisible() {
    let scene = furnace_sphere(Bsdf::Lambert { albedo: [1.0; 3] }, [1.0; 3]);
    let ray = Ray::new(Vec3::new(0.0, 0.0, 3.0), Vec3::new(0.0, 0.0, -1.0));
    let mut rng = Rng::new(0x1A4B_E871);
    let spp = 4096usize;
    let mut sum = [0.0; 3];
    for _ in 0..spp {
        let rad = trace_radiance(&scene, ray, 8, &mut rng);
        for c in 0..3 {
            sum[c] += rad[c];
        }
    }
    for (c, total) in sum.iter().enumerate() {
        let mean = total / spp as f64;
        assert!(
            (mean - 1.0).abs() <= 0.01,
            "channel {c}: expected 1.0 ± 0.01, got {mean}"
        );
    }
}

/// Hand-computed lit-plane test: a Lambertian plane of albedo `ρ = 0.8` under
/// a point lamp delivering `E = 1 lux` at `(0, 0, 0)` must radiate
/// `L = ρ / π · E = 0.8 / π ≈ 0.254648` nits within 1%.
#[test]
fn lit_plane_matches_rho_over_pi_times_e() {
    let lamp = LightSource::Point {
        position: Vec3::new(0.0, 1.0, 0.0),
        lumens: 4.0 * PI, // 1 candela -> 1 lux at 1 m straight below
        range: f64::INFINITY,
        color: [1.0, 1.0, 1.0],
    };
    let scene = plane_scene(
        50.0,
        Bsdf::Lambert { albedo: [0.8; 3] },
        vec![lamp],
        vec![],
        [0.0; 3],
    );
    let ray = Ray::new(Vec3::new(0.0, 2.0, 0.0), Vec3::new(0.0, -1.0, 0.0));
    let mut rng = Rng::new(0x517E_0801);
    let expected = 0.8 / PI;
    let plan_expected = 0.2546;
    let mut sum = 0.0;
    let spp = 256usize;
    for _ in 0..spp {
        sum += trace_radiance(&scene, ray, 4, &mut rng)[0];
    }
    let mean = sum / spp as f64;
    let rel = (mean - expected).abs() / expected;
    assert!(
        rel <= 0.01 && (mean - plan_expected).abs() / plan_expected <= 0.01,
        "expected {expected:.6} (plan {plan_expected}) ± 1%, got {mean:.6} (rel {rel:.4})"
    );
}

/// White-furnace test for single-scattering GGX metal: a smooth white metal
/// (`roughness = 0.1`) conserves energy to `≥ 0.99`, whereas a very rough
/// metal (`roughness = 0.9`) loses energy strictly below `0.95` because
/// single-scattering microfacets omit multiple inter-microfacet bounces.
#[test]
fn ggx_furnace_loses_energy_only_when_rough() {
    let smooth = furnace_sphere(
        Bsdf::Ggx {
            color: [1.0; 3],
            roughness: 0.1,
            metallic: 1.0,
        },
        [1.0; 3],
    );
    let rough = furnace_sphere(
        Bsdf::Ggx {
            color: [1.0; 3],
            roughness: 0.9,
            metallic: 1.0,
        },
        [1.0; 3],
    );
    let ray = Ray::new(Vec3::new(0.0, 0.0, 3.0), Vec3::new(0.0, 0.0, -1.0));
    let spp = 4096usize;

    let mut rng_s = Rng::new(0x6610_0001);
    let smooth_mean: f64 = (0..spp)
        .map(|_| trace_radiance(&smooth, ray, 4, &mut rng_s)[0])
        .sum::<f64>()
        / spp as f64;

    let mut rng_r = Rng::new(0x6610_0002);
    let rough_mean: f64 = (0..spp)
        .map(|_| trace_radiance(&rough, ray, 4, &mut rng_r)[0])
        .sum::<f64>()
        / spp as f64;

    assert!(
        (0.99..=1.01).contains(&smooth_mean),
        "smooth white metal furnace should be >= 0.99 and <= 1.01, got {smooth_mean:.5}"
    );
    assert!(
        (0.2..0.95).contains(&rough_mean),
        "rough single-scattering GGX should lose energy (< 0.95), got {rough_mean:.5}"
    );
}

/// Multiple importance sampling (`DirectStrategy::Mis`) must be unbiased and
/// agree with `DirectStrategy::LightSamplingOnly` within 1% relative
/// difference on a glossy metal plane under a spherical lamp.
#[test]
fn mis_agrees_with_light_sampling_only() {
    let lamp = SphereLight {
        center: Vec3::new(0.0, 1.0, -1.0),
        radius: 0.25,
        radiance: [12.0; 3],
        range: f64::INFINITY,
    };
    let scene = plane_scene(
        20.0,
        Bsdf::Ggx {
            color: [0.95; 3],
            roughness: 0.3,
            metallic: 1.0,
        },
        vec![],
        vec![lamp],
        [0.0; 3],
    );
    let ray = Ray::new(
        Vec3::new(0.0, 1.0, 1.0),
        Vec3::new(0.0, -1.0, -1.0).normalize().unwrap(),
    );
    let spp = 16_384usize;

    let mut rng_mis = Rng::new(0x1115_0001);
    let mut sum_mis = 0.0;
    let mut sum_sq_mis = 0.0;
    for _ in 0..spp {
        let v = trace_radiance_with(&scene, ray, 4, DirectStrategy::Mis, &mut rng_mis)[0];
        sum_mis += v;
        sum_sq_mis += v * v;
    }

    let mut rng_light = Rng::new(0x1115_0002);
    let mut sum_light = 0.0;
    let mut sum_sq_light = 0.0;
    for _ in 0..spp {
        let v = trace_radiance_with(
            &scene,
            ray,
            4,
            DirectStrategy::LightSamplingOnly,
            &mut rng_light,
        )[0];
        sum_light += v;
        sum_sq_light += v * v;
    }

    let mean_mis = sum_mis / spp as f64;
    let mean_light = sum_light / spp as f64;
    let rel = (mean_mis - mean_light).abs() / mean_light.max(1e-9);
    let var_mis = sum_sq_mis / spp as f64 - mean_mis * mean_mis;
    let var_light = sum_sq_light / spp as f64 - mean_light * mean_light;

    assert!(
        mean_light > 0.1,
        "lamp should illuminate plane, got {mean_light}"
    );
    assert!(
        rel <= 0.01,
        "MIS ({mean_mis:.5}) and light-only ({mean_light:.5}) differed by {:.3}%",
        rel * 100.0
    );
    assert!(
        var_mis <= var_light,
        "MIS variance ({var_mis:.5}) should not exceed light-only variance ({var_light:.5})"
    );
}

/// Stepping the progressive photo renderer at `640 × 400` with a frame budget
/// stays within the 16 ms interactive frame budget and advances progress.
#[test]
fn photo_step_respects_time_budget() {
    let mut s = Scene::new();
    s.ev100 = 4.0;
    s.ambient_lux = 18.0;
    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let ball = s.add_mesh(Mesh::sphere(0.25, 16, 24));
    let bulb = s.add_mesh(Mesh::sphere(0.035, 8, 12));
    s.add_node(
        slab,
        Mat4::translation(Vec3::new(0.0, -0.01, 0.5)) * Mat4::scale(Vec3::new(8.0, 0.02, 5.0)),
        Material::pbr([0.82, 0.8, 0.75], 0.9, 0.0),
    );
    s.add_node(
        ball,
        Mat4::translation(Vec3::new(-0.6, 0.25, 0.0)),
        Material::pbr([0.42, 0.26, 0.14], 0.75, 0.0),
    );
    s.add_node(
        ball,
        Mat4::translation(Vec3::new(0.6, 0.25, 0.0)),
        Material::pbr([0.91, 0.78, 0.42], 0.2, 1.0),
    );
    let lamp_pos = Vec3::new(0.0, 1.25, 0.0);
    s.lights.push(LightSource::Point {
        position: lamp_pos,
        lumens: 800.0,
        range: f64::INFINITY,
        color: [1.0, 0.8, 0.58],
    });
    s.add_node(
        bulb,
        Mat4::translation(lamp_pos),
        Material::unlit([1.0, 0.8, 0.58]),
    );

    let trace = TraceScene::from_scene(&s);
    let camera = OrbitCamera {
        target: Vec3::new(0.0, 0.35, 0.0),
        yaw: 0.0,
        pitch: 18f64.to_radians(),
        distance: 3.2,
        ..OrbitCamera::default()
    };
    let mut photo = PhotoRenderer::new(trace, &camera, 640, 400);
    let start = std::time::Instant::now();
    let tiles = photo.step_until(|| start.elapsed().as_secs_f64() * 1000.0 < 8.0);
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;

    assert!(tiles >= 1);
    assert!(photo.progress() > 0.0);
    assert!(
        elapsed_ms <= 16.0,
        "photo_step took {elapsed_ms:.2} ms (budget <= 16 ms)"
    );
}

/// GGX VNDF sampling, PDF evaluation, MIS heuristics, and reciprocity checks.
#[test]
fn bsdf_sampling_and_heuristics_are_consistent() {
    let n = Vec3::Y;
    let v = Vec3::new(0.3, 0.9, 0.2).normalize().unwrap();
    let l = Vec3::new(-0.2, 0.85, 0.4).normalize().unwrap();

    // Heuristics sum to 1 when both densities are positive, and return 0 at (0, 0).
    assert!((balance_heuristic(0.3, 0.7) + balance_heuristic(0.7, 0.3) - 1.0).abs() < 1e-12);
    assert!((power_heuristic(0.3, 0.7) + power_heuristic(0.7, 0.3) - 1.0).abs() < 1e-12);
    assert_eq!(balance_heuristic(0.0, 0.0), 0.0);
    assert_eq!(power_heuristic(0.0, 0.0), 0.0);

    // Smith G1 is bounded in (0, 1] above the horizon and 0 below.
    assert_eq!(smith_g1(0.0, 0.2), 0.0);
    assert!(smith_g1(0.8, 0.2) > 0.0 && smith_g1(0.8, 0.2) <= 1.0);

    // GGX VNDF samples lie in the upper hemisphere and yield positive PDFs.
    let h = sample_ggx_vndf(n, v, 0.25, 0.37, 0.61);
    assert!(n.dot(h) > 0.0);
    assert!(ggx_vndf_pdf(n, v, l, 0.25) > 0.0);
    assert_eq!(ggx_vndf_pdf(n, v, -Vec3::Y, 0.25), 0.0);

    // BSDF eval is symmetric (Helmholtz reciprocity) and returns zero below horizon.
    let ggx = Bsdf::Ggx {
        color: [0.8, 0.5, 0.3],
        roughness: 0.4,
        metallic: 0.2,
    };
    let f_vl = ggx.eval(n, v, l);
    let f_lv = ggx.eval(n, l, v);
    for c in 0..3 {
        assert!(
            (f_vl[c] - f_lv[c]).abs() < 1e-12,
            "reciprocity failed on channel {c}"
        );
    }
    assert_eq!(ggx.eval(n, v, -Vec3::Y), [0.0; 3]);
    assert!(ggx.sample(n, -Vec3::Y, &mut Rng::new(1)).is_none());

    // `Bsdf::from_material` maps PBR to GGX and Lit/Unlit to Lambert.
    assert!(matches!(
        Bsdf::from_material(&Material::pbr([0.8, 0.4, 0.2], 0.3, 1.0)),
        Bsdf::Ggx { .. }
    ));
    assert!(matches!(
        Bsdf::from_material(&Material::unlit([1.0, 1.0, 1.0])),
        Bsdf::Lambert { .. }
    ));
}

/// Spherical area light solid angle, intersection, and sampling agree, and
/// `TraceScene::from_scene` promotes paired point-light + unlit bulb nodes.
#[test]
fn sphere_light_and_scene_promotion_work_together() {
    let mut s = Scene::new();
    let bulb_mesh = s.add_mesh(Mesh::sphere(0.05, 8, 12));
    let pos = Vec3::new(0.0, 2.0, 0.0);
    s.lights.push(LightSource::Point {
        position: pos,
        lumens: 800.0,
        range: f64::INFINITY,
        color: [1.0, 0.9, 0.8],
    });
    s.add_node(
        bulb_mesh,
        Mat4::translation(pos),
        Material::unlit([1.0, 0.9, 0.8]),
    );

    let trace = TraceScene::from_scene(&s);
    assert!(trace.lights.is_empty(), "point light should be promoted");
    assert_eq!(trace.area_lights.len(), 1);
    assert!(
        trace.triangles.is_empty(),
        "bulb triangles should not occlude light"
    );

    let light = trace.area_lights[0];
    let omega = light.solid_angle(Vec3::ZERO);
    assert!(omega > 0.0 && omega < 0.01);
    let mut rng = Rng::new(99);
    let (dir, dist, pdf) = light
        .sample(Vec3::ZERO, &mut rng)
        .expect("sample should hit");
    assert!(
        dist >= 2.0 - light.radius - 1e-6 && dist <= 2.0 + 1e-6,
        "sphere hit distance should lie in [d-r, d], got {dist}"
    );
    assert!((pdf - 1.0 / omega).abs() < 1e-6);
    assert!((light.pdf(Vec3::ZERO, dir) - pdf).abs() < 1e-6);
    assert_eq!(light.pdf(Vec3::ZERO, -Vec3::Y), 0.0);

    // Direct `SphereLight::from_point`, `TraceScene::intersect_area_light`, and `TraceScene::occluded`.
    let direct_bulb = SphereLight::from_point(pos, 0.05, 800.0, [1.0, 0.9, 0.8], f64::INFINITY);
    assert!((direct_bulb.radiance[0] - light.radiance[0]).abs() / direct_bulb.radiance[0] < 0.15);
    let hit_area = trace.intersect_area_light(&Ray::new(Vec3::ZERO, Vec3::Y), 10.0);
    assert!(hit_area.is_some());
    assert!(!trace.occluded(Vec3::ZERO, Vec3::Y, 1.0));

    let blocker = plane_scene(
        5.0,
        Bsdf::Lambert { albedo: [0.5; 3] },
        vec![],
        vec![],
        [0.0; 3],
    );
    assert!(blocker.occluded(Vec3::new(0.0, 1.0, 0.0), -Vec3::Y, 2.0));
    assert!(!blocker.occluded(Vec3::new(0.0, 1.0, 0.0), Vec3::Y, 2.0));
}

/// Progressive photo rendering is bit-identical across different tile batch
/// sizes because every pixel's `k`-th sample is deterministically seeded, and
/// an empty sky scene reproduces the tone-mapped sky colour on every pixel.
#[test]
fn photo_renderer_is_deterministic_and_empty_sky_matches_sky_colour() {
    let mut sky_scene = TraceScene::empty();
    sky_scene.sky = [18.0 / PI; 3];
    sky_scene.ev100 = 4.0;
    let camera = OrbitCamera::default();

    let mut a = PhotoRenderer::new(sky_scene.clone(), &camera, 16, 16);
    let mut b = PhotoRenderer::new(sky_scene, &camera, 16, 16);

    // Trace one full pass in 1-tile steps vs all-at-once.
    let total = a.total_tiles();
    for _ in 0..total {
        a.step_tiles(1);
    }
    b.step_tiles(total);

    assert_eq!(a.completed_passes(), 1);
    assert_eq!(b.completed_passes(), 1);
    assert_eq!(a.pixels(), b.pixels());
    assert_ne!(pixel_seed(0, 0), pixel_seed(0, 1));
    assert_ne!(pixel_seed(0, 0), pixel_seed(1, 0));

    let expected_rad = [18.0 / PI * exposure(4.0); 3];
    let mapped = tonemap(expected_rad);
    let expected_u8 = (srgb_encode(mapped[0]).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    for px in a.pixels().chunks_exact(4) {
        assert_eq!(px[0], expected_u8);
        assert_eq!(px[1], expected_u8);
        assert_eq!(px[2], expected_u8);
        assert_eq!(px[3], 255);
    }
}
