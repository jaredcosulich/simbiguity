use alloc::vec;

use simbiguity_core::Rng;
use simbiguity_geometry::Ray;
use simbiguity_math::{Mat4, Vec3};

use crate::brdf::{beer_lambert, exposure, fresnel_dielectric_exact, refract, PI};
use crate::camera::OrbitCamera;
use crate::mesh::Mesh;
use crate::scene::{LightSource, Material, Scene};
use crate::tonemap::{srgb_encode, tonemap};
use crate::trace::integrator::trace_radiance_stratified;
use crate::trace::{
    balance_heuristic, ggx_vndf_aniso_pdf, ggx_vndf_pdf, pixel_seed, power_heuristic,
    sample_dielectric, sample_ggx_vndf, sample_ggx_vndf_aniso, smith_g1, smith_g1_aniso,
    trace_radiance, trace_radiance_with, wavelength_rgb, Bsdf, DirectStrategy, PhotoRenderer,
    SphereLight, TraceMaterial, TraceScene, TraceTriangle,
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
        spot: None,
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
#[ignore = "realtime_budget"]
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

    // Uniform hemisphere sampling produces unit vectors in the upper hemisphere around n.
    let mut hemi_rng = Rng::new(77);
    let d1 = crate::trace::vndf::uniform_hemisphere(n, &mut hemi_rng);
    let d2 = crate::trace::vndf::uniform_hemisphere(n, &mut hemi_rng);
    assert!((d1.length() - 1.0).abs() < 1e-12 && d1.dot(n) >= 0.0);
    assert!((d2.length() - 1.0).abs() < 1e-12 && d2.dot(n) >= 0.0);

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

/// Clear glass slab (n = 1.5, zero absorption, two air-glass interfaces at 4%
/// Fresnel each) transmits `(1 − 0.04)² = 0.9216 ± 0.002` at normal incidence.
#[test]
fn clear_glass_slab_transmits_92_percent() {
    let mut s = Scene::new();
    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(4.0, 4.0, 0.2)));
    let glass = Material::pbr([1.0; 3], 0.0, 0.0)
        .with_transmission(1.0)
        .with_ior(1.5)
        .with_attenuation([1.0; 3], 1.0);
    s.add_node(slab, Mat4::IDENTITY, glass);
    // Unit-radiance backdrop behind the slab; front sky is dark so only
    // transmitted rays contribute.
    let wall = s.add_mesh(Mesh::cuboid(Vec3::new(10.0, 10.0, 0.1)));
    s.add_node(
        wall,
        Mat4::translation(Vec3::new(0.0, 0.0, -2.0)),
        Material::unlit([1.0; 3]),
    );
    let mut trace = TraceScene::from_scene(&s);
    trace.sky = [0.0; 3];
    // Give the backdrop exact unit emission so transmittance == measured radiance.
    trace.materials[1].emission = [1.0; 3];

    let ray = Ray::new(Vec3::new(0.0, 0.0, 2.0), Vec3::new(0.0, 0.0, -1.0));
    let spp = 16_384usize;
    let mut rng = Rng::new(0x61A5_51AB);
    let mut sum = 0.0;
    for _ in 0..spp {
        // 3 bounces: front face -> back face -> backdrop (two 4% interfaces).
        sum += trace_radiance(&trace, ray, 3, &mut rng)[0];
    }
    let mean = sum / spp as f64;
    assert!(
        (mean - 0.9216).abs() <= 0.002,
        "expected 0.9216 ± 0.002, got {mean:.5}"
    );
    // Analytic two-face Fresnel cross-check.
    let r = fresnel_dielectric_exact(1.0, 1.0, 1.5);
    assert!(((1.0 - r) * (1.0 - r) - 0.9216).abs() < 1e-12);
}

/// Rough dielectric white-furnace test: a clear rough glass sphere (`roughness =
/// 0.5`, `ior = 1.5`, zero absorption) inside a uniform unit sky must conserve
/// energy to `1.0 ± 0.02` via Heitz (2016) multiple-scattering microfacets.
#[test]
fn rough_dielectric_furnace_conserves_energy() {
    let scene = furnace_sphere(
        Bsdf::Dielectric {
            ior: 1.5,
            roughness: 0.5,
            sigma_a: [0.0; 3],
            dispersion: 0.0,
        },
        [1.0; 3],
    );
    let ray = Ray::new(Vec3::new(0.0, 0.0, 3.0), Vec3::new(0.0, 0.0, -1.0));
    let mut rng = Rng::new(0xD1E1_EC70);
    let spp = 4096usize;
    let mut sum = [0.0; 3];
    for _ in 0..spp {
        let rad = trace_radiance(&scene, ray, 16, &mut rng);
        for c in 0..3 {
            sum[c] += rad[c];
        }
    }
    for (c, total) in sum.iter().enumerate() {
        let mean = total / spp as f64;
        assert!(
            (mean - 1.0).abs() <= 0.02,
            "channel {c}: expected 1.0 ± 0.02, got {mean:.5}"
        );
    }
}

/// Advisory comparison (`≤ 5%` mean pixel difference): verifies that the live
/// screen-space transmission model (exact Fresnel reflection + Snell-refracted
/// Beer–Lambert attenuated background) agrees closely with the path-traced
/// reference on a glass-of-water test slab viewed over a lit backdrop.
#[test]
fn live_refraction_matches_reference() {
    let ior = 1.333;
    let atten_color = [0.84, 0.94, 0.87];
    let atten_dist = 0.15;
    let thickness = 0.20;

    let mut s = Scene::new();
    s.ev100 = 4.0;
    s.ambient_lux = 0.0;
    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(4.0, 4.0, thickness)));
    let water = Material::pbr([1.0; 3], 0.01, 0.0)
        .with_transmission(1.0)
        .with_ior(ior as f32)
        .with_attenuation(atten_color, atten_dist as f32);
    s.add_node(slab, Mat4::IDENTITY, water);
    let wall = s.add_mesh(Mesh::cuboid(Vec3::new(12.0, 12.0, 0.1)));
    s.add_node(
        wall,
        Mat4::translation(Vec3::new(0.0, 0.0, -2.0)),
        Material::unlit([1.0; 3]),
    );
    let mut trace = TraceScene::from_scene(&s);
    trace.sky = [0.4, 0.45, 0.5];
    trace.materials[1].emission = [3.0, 2.4, 1.8];

    // Path-traced reference image over a small central grid.
    let camera = OrbitCamera {
        target: Vec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        distance: 2.0,
        ..OrbitCamera::default()
    };
    let mut photo = PhotoRenderer::new(trace.clone(), &camera, 16, 16);
    for _ in 0..64 {
        photo.step_tiles(photo.total_tiles());
    }
    let ref_px = photo.pixels();

    // Live transmission model (mirrors `site/js/shaders/transmission.frag`):
    // F * sky_reflect + (1 - F) * exp(-sigma_a * thickness) * bg_radiance.
    let sigma_a = water.sigma_a();
    let exp_factor = exposure(s.ev100);
    let bg = trace.materials[1].emission;
    let sky = trace.sky;
    let mut abs_diff_sum = 0.0;
    let mut count = 0usize;
    for y in 4..12 {
        for x in 4..12 {
            // Compute view ray cosine for this pixel (near normal incidence).
            let ndc_x = ((x as f64 + 0.5) / 16.0 - 0.5) * 0.6;
            let ndc_y = ((y as f64 + 0.5) / 16.0 - 0.5) * 0.6;
            let v = Vec3::new(-ndc_x, -ndc_y, 1.0).normalize().unwrap();
            let n = Vec3::Z;
            let cos_i = n.dot(v).clamp(0.0, 1.0);
            let t_dir = refract(v, n, 1.0 / ior).unwrap();
            let path_len = thickness / (-t_dir.z).max(0.1);
            let f = fresnel_dielectric_exact(cos_i, 1.0, ior);
            let absorb = beer_lambert(sigma_a, path_len);
            let live_rad = [
                (f * sky[0] + (1.0 - f) * absorb[0] * bg[0]) * exp_factor,
                (f * sky[1] + (1.0 - f) * absorb[1] * bg[1]) * exp_factor,
                (f * sky[2] + (1.0 - f) * absorb[2] * bg[2]) * exp_factor,
            ];
            let mapped = tonemap(live_rad);
            let idx = (y * 16 + x) * 4;
            for c in 0..3 {
                let live_srgb = srgb_encode(mapped[c]).clamp(0.0, 1.0);
                let ref_srgb = f64::from(ref_px[idx + c]) / 255.0;
                abs_diff_sum += (live_srgb - ref_srgb).abs();
                count += 1;
            }
        }
    }
    let mean_diff = abs_diff_sum / count as f64;
    assert!(
        mean_diff <= 0.05,
        "live vs reference mean pixel difference {:.2}% exceeded 5%",
        mean_diff * 100.0
    );
}

/// Dielectric BSDF conversion, rough eval/pdf, sampling, Beer–Lambert interior
/// attenuation, and Cauchy spectral wavelength weighting all behave consistently.
#[test]
fn dielectric_bsdf_absorption_and_dispersion_work() {
    let mat = Material::pbr([0.9, 1.0, 0.9], 0.35, 0.0)
        .with_transmission(1.0)
        .with_ior(1.52)
        .with_attenuation([0.2, 0.8, 0.2], 0.1)
        .with_dispersion(0.015);
    let bsdf = Bsdf::from_material(&mat);
    assert!(matches!(bsdf, Bsdf::Dielectric { .. }));

    let n = Vec3::Y;
    let v = Vec3::new(0.25, 0.96, 0.0).normalize().unwrap();
    let l_refl = Vec3::new(-0.25, 0.96, 0.0).normalize().unwrap();
    let l_trans = refract(v, n, 1.0 / 1.52).unwrap();
    assert!(bsdf.eval(n, v, l_refl)[0] > 0.0);
    assert!(bsdf.eval(n, v, l_trans)[0] > 0.0);
    assert!(bsdf.pdf(n, v, l_refl) > 0.0);
    assert!(bsdf.pdf(n, v, l_trans) > 0.0);

    let mut rng = Rng::new(0x5A11_E001);
    let sample = bsdf.sample(n, v, &mut rng).expect("dielectric sample");
    assert!(sample.dir.length() > 0.99);
    let (dir, _) = sample_dielectric(n, v, 1.0, 1.52, 0.01, &mut rng).expect("smooth sample");
    assert!(dir.length() > 0.99);

    // Wavelength weighting spans 400..700 nm and averages close to neutral white.
    let mut sum = [0.0; 3];
    let steps = 600;
    for i in 0..steps {
        let u = (i as f64 + 0.5) / steps as f64;
        let (lam, rgb) = wavelength_rgb(u);
        assert!((400.0..=700.0).contains(&lam));
        for c in 0..3 {
            sum[c] += rgb[c];
        }
    }
    for c in sum {
        let mean = c / steps as f64;
        assert!(
            (mean - 1.0).abs() < 0.08,
            "wavelength_rgb average should be ~1.0, got {mean:.4}"
        );
    }

    // Stratified wavelength path tracing and spherical spotlight cone attenuation.
    let mut disp_scene = furnace_sphere(
        Bsdf::Dielectric {
            ior: 1.65,
            roughness: 0.01,
            sigma_a: [0.0; 3],
            dispersion: 0.05,
        },
        [1.0; 3],
    );
    disp_scene.sky = [1.0; 3];
    let ray = Ray::new(Vec3::new(0.0, 0.0, 3.0), Vec3::new(0.0, 0.0, -1.0));
    let rad_red = trace_radiance_stratified(&disp_scene, ray, 8, 0.9, &mut rng);
    let rad_blue = trace_radiance_stratified(&disp_scene, ray, 8, 0.1, &mut rng);
    assert!(rad_red[0] > rad_red[2] && rad_blue[2] > rad_blue[0]);

    let spot = SphereLight::from_spot(
        Vec3::new(0.0, 2.0, 0.0),
        0.1,
        -Vec3::Y,
        1000.0,
        20.0_f64.to_radians(),
        35.0_f64.to_radians(),
        [1.0; 3],
        f64::INFINITY,
    );
    assert!(spot.radiance_toward(-Vec3::Y)[0] > 0.0);
    assert_eq!(spot.radiance_toward(Vec3::Y), [0.0; 3]);
}

/// Plan acceptance test: a fully rough (`roughness = 1`) white metal with
/// Kulla–Conty multiple-scattering energy compensation inside a uniform unit
/// white furnace conserves energy (`1.0 ± 0.02`) when path-traced.
#[test]
fn multiscatter_white_furnace_is_energy_conserving() {
    let mut s = Scene::new();
    s.enable_energy_lut();
    let ball = s.add_mesh(Mesh::sphere(1.0, 24, 32));
    s.add_node(
        ball,
        Mat4::IDENTITY,
        Material::pbr([1.0; 3], 1.0, 1.0).with_multiscatter(true),
    );
    let mut trace = TraceScene::from_scene(&s);
    trace.sky = [1.0; 3];
    let ray = Ray::new(Vec3::new(0.0, 0.0, 3.0), Vec3::new(0.0, 0.0, -1.0));
    let mut rng = Rng::new(0x4570_0001);
    let spp = 32_768usize;
    let mean: f64 = (0..spp)
        .map(|_| trace_radiance(&trace, ray, 4, &mut rng)[0])
        .sum::<f64>()
        / spp as f64;
    assert!(
        (mean - 1.0).abs() <= 0.02,
        "multiscatter white furnace expected 1.0 ± 0.02, got {mean:.5}"
    );
}

/// Plan acceptance test: without multiple-scattering compensation, a fully
/// rough (`roughness = 1`) single-scattering white metal loses substantial
/// energy (`<= 0.8`) in the white furnace test, motivating compensation.
#[test]
fn rough_metal_without_compensation_loses_light() {
    let scene = furnace_sphere(
        Bsdf::Ggx {
            color: [1.0; 3],
            roughness: 1.0,
            metallic: 1.0,
        },
        [1.0; 3],
    );
    let ray = Ray::new(Vec3::new(0.0, 0.0, 3.0), Vec3::new(0.0, 0.0, -1.0));
    let mut rng = Rng::new(0x4570_0002);
    let spp = 4096usize;
    let mean: f64 = (0..spp)
        .map(|_| trace_radiance(&scene, ray, 4, &mut rng)[0])
        .sum::<f64>()
        / spp as f64;
    assert!(
        mean <= 0.8,
        "rough single-scattering white metal should lose light (<= 0.8), got {mean:.5}"
    );
}

/// Anisotropic VNDF sampling and PDF reduce to isotropic GGX when `at == ab`,
/// and every layered BSDF variant (`Clearcoat`, `Sheen`, `AnisoGgx`, `Layered`)
/// maps cleanly from `Material`, preserves reciprocity, and samples valid lobes.
#[test]
fn layered_bsdf_variants_and_aniso_vndf_work() {
    let (n, t, b) = (Vec3::Y, Vec3::X, Vec3::Z);
    let v = Vec3::new(0.3, 0.9, 0.2).normalize().unwrap();
    let l = Vec3::new(-0.2, 0.85, 0.4).normalize().unwrap();

    // Anisotropic G1 and VNDF PDF match isotropic when at == ab.
    assert!((smith_g1_aniso(v, n, t, b, 0.3, 0.3) - smith_g1(n.dot(v), 0.3)).abs() < 1e-12);
    assert_eq!(smith_g1_aniso(-Vec3::Y, n, t, b, 0.3, 0.3), 0.0);
    assert!(
        (ggx_vndf_aniso_pdf(n, t, b, v, l, 0.3, 0.3) - ggx_vndf_pdf(n, v, l, 0.3)).abs() < 1e-12
    );
    assert_eq!(ggx_vndf_aniso_pdf(n, t, b, v, -Vec3::Y, 0.3, 0.3), 0.0);
    let h = sample_ggx_vndf_aniso(n, t, b, v, 0.4, 0.1, 0.41, 0.73);
    assert!(n.dot(h) > 0.0);
    assert_eq!(
        sample_ggx_vndf_aniso(n, t, b, -Vec3::Y, 0.4, 0.1, 0.5, 0.5),
        n
    );

    // Bsdf::from_material selects the specialised layered variants.
    let coat_mat = Material::pbr([0.4, 0.25, 0.15], 0.65, 0.0).with_clearcoat(1.0, 0.1);
    let sheen_mat = Material::pbr([0.2, 0.03, 0.05], 0.9, 0.0).with_sheen([0.9, 0.3, 0.4], 0.35);
    let aniso_mat = Material::pbr([0.7, 0.72, 0.75], 0.35, 1.0).with_anisotropy(0.8, 0.5);
    let aniso_ms_mat = aniso_mat.with_multiscatter(true);
    let layered_mat = coat_mat
        .with_sheen([0.6, 0.7, 0.8], 0.4)
        .with_anisotropy(0.4, 0.2);

    assert!(matches!(
        Bsdf::from_material(&coat_mat),
        Bsdf::Clearcoat { .. }
    ));
    assert!(matches!(
        Bsdf::from_material(&sheen_mat),
        Bsdf::Sheen { .. }
    ));
    assert!(matches!(
        Bsdf::from_material(&aniso_mat),
        Bsdf::AnisoGgx { .. }
    ));
    assert!(matches!(
        Bsdf::from_material(&aniso_ms_mat),
        Bsdf::AnisoGgx {
            multiscatter: true,
            ..
        }
    ));
    assert!(matches!(
        Bsdf::from_material(&layered_mat),
        Bsdf::Layered { .. }
    ));

    // Multiscatter boosts rough specular above single-scattering.
    let f_ss = Bsdf::from_material(&aniso_mat).eval_in_frame(n, t, b, v, l, None);
    let f_ms = Bsdf::from_material(&aniso_ms_mat).eval_in_frame(n, t, b, v, l, None);
    assert!(f_ms[0] >= f_ss[0]);

    let mut rng = Rng::new(0xBEEF_1234);
    for mat in [coat_mat, sheen_mat, aniso_mat, layered_mat] {
        let bsdf = Bsdf::from_material(&mat);
        let f_vl = bsdf.eval_in_frame(n, t, b, v, l, None);
        let f_lv = bsdf.eval_in_frame(n, t, b, l, v, None);
        for c in 0..3 {
            assert!((f_vl[c] - f_lv[c]).abs() < 1e-12);
        }
        assert!(bsdf.pdf_in_frame(n, t, b, v, l) > 0.0);
        let mut got_sample = false;
        for _ in 0..16 {
            if let Some(sample) = bsdf.sample_in_frame(n, t, b, v, None, &mut rng) {
                assert!(n.dot(sample.dir) > 0.0);
                assert!(sample.pdf > 0.0);
                got_sample = true;
                break;
            }
        }
        assert!(got_sample, "expected valid importance sample");
    }
}

/// Path-space roughness regularization raises microfacet roughness floors while
/// preserving Lambertian surfaces and reporting each BSDF's primary roughness.
#[test]
fn bsdf_primary_roughness_and_regularization_raise_floor() {
    let ggx = Bsdf::from_material(&Material::pbr([0.8; 3], 0.12, 0.9));
    assert!((ggx.primary_roughness() - 0.12).abs() < 1e-6);
    let reg = ggx.regularized(0.35);
    assert!((reg.primary_roughness() - 0.35).abs() < 1e-6);
    // Regularizing with a smaller floor leaves a rougher surface unchanged.
    assert!((reg.regularized(0.2).primary_roughness() - 0.35).abs() < 1e-6);

    let lambert = Bsdf::Lambert { albedo: [0.5; 3] };
    assert_eq!(lambert.primary_roughness(), 1.0);
    assert_eq!(lambert.regularized(0.4), lambert);
}

/// `PhotoRenderer::with_seed` decorrelates per-pixel seeds via `pixel_seed_with`,
/// exposes its `exposure_scale`, and traces individual samples deterministically
/// via `trace_pixel_sample`.
#[test]
fn photo_renderer_with_seed_exposure_and_pixel_samples() {
    let mut s = Scene::new();
    s.ambient_lux = 20.0;
    s.ev100 = 4.0;
    let trace_scene = TraceScene::from_scene(&s);
    let camera = OrbitCamera {
        target: Vec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        distance: 2.0,
        ..OrbitCamera::default()
    };

    assert_ne!(
        super::photo::pixel_seed_with(0, 0, 0),
        super::photo::pixel_seed_with(0, 0, 1)
    );
    assert_eq!(super::photo::pixel_seed_with(5, 3, 0), pixel_seed(5, 3));

    let r0 = PhotoRenderer::with_seed(trace_scene.clone(), &camera, 8, 8, 0);
    let r1 = PhotoRenderer::with_seed(trace_scene, &camera, 8, 8, 1);
    assert!((r0.exposure_scale() - exposure(4.0)).abs() < 1e-12);
    let sample_a = r0.trace_pixel_sample(3, 3, 0);
    let sample_b = r1.trace_pixel_sample(3, 3, 0);
    assert!(sample_a.iter().all(|v| v.is_finite() && *v >= 0.0));
    assert_eq!(sample_a, sample_b);
}

/// Unlit emissive luminaire housings (bulbs and translucent drum shades) remain
/// visible to primary rays via `TraceScene::intersect` while allowing direct
/// shadow rays (`TraceScene::occluded`) to pass unblocked, whereas opaque PBR
/// blockers still cast shadows.
#[test]
fn unlit_emissive_shells_remain_visible_without_blocking_shadow_rays() {
    let mut s = Scene::new();
    let box_mesh = s.add_mesh(Mesh::cuboid(Vec3::new(0.4, 0.4, 0.4)));
    // Glowing unlit shade sitting between y=0 and y=2 along the +Y ray.
    s.add_node(
        box_mesh,
        Mat4::translation(Vec3::new(0.0, 1.0, 0.0)),
        Material::unlit([0.96, 0.86, 0.68]).with_emissive(1.0),
    );
    // Opaque PBR blocker sitting along the +X ray.
    s.add_node(
        box_mesh,
        Mat4::translation(Vec3::new(1.0, 0.0, 0.0)),
        Material::pbr([0.5, 0.5, 0.5], 0.8, 0.0),
    );
    let ts = TraceScene::from_scene(&s);

    // Primary ray still hits the glowing shade so it renders visibly.
    let hit = ts
        .intersect(&Ray::new(Vec3::ZERO, Vec3::Y), 5.0)
        .expect("camera ray must still intersect unlit emissive shade");
    assert!(hit.distance > 0.7 && hit.distance < 0.9);
    // Shadow ray passes straight through the unlit emissive shade...
    assert!(!ts.occluded(Vec3::ZERO, Vec3::Y, 2.0));
    // ...but is still blocked by the opaque PBR cuboid.
    assert!(ts.occluded(Vec3::ZERO, Vec3::X, 2.0));
}
