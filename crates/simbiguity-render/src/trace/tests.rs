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
        measured: None,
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
///
/// The full headless-Chromium WebGL2 shader test exercising the unmodified
/// `WebGL2Executor` + `site/js/shaders/transmission.frag` pipeline on the
/// glass-of-water cylinder against `PhotoRenderer` lives in
/// `site/integration/refraction-parity.test.js` (`live_refraction_matches_reference`).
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

/// `TraceScene::from_scene` flattens `InstanceSet` (with tints and shadow flags),
/// `Instances`, wind-bent `GrassLayer`, `Terrain` clipmaps, `OceanLayer` rings,
/// and alpha-tested foliage cutouts, and `pack_gpu_scene` encodes `alpha_cutoff`
/// into `Material.v7.y`.
#[test]
#[cfg(feature = "trace-outdoor")]
fn trace_scene_flattens_outdoor_instances_foliage_terrain_and_ocean() {
    use crate::clipmap::{
        build_center_mesh, build_ring_mesh, Clipmap, ClipmapConfig, FlatHeightfield, Terrain,
    };
    use crate::ocean::OceanLayer;
    use crate::scene::{
        GrassLayer, Impostor, InstanceSet, InstanceTransform, Instances, Maps, Texture,
    };
    use simbiguity_math::Quat;

    let mut s = Scene::new();
    let cube = s.add_mesh(Mesh::cuboid(Vec3::new(0.5, 0.5, 0.5)));

    // 1. InstanceSet with per-instance tint and shadow casting.
    s.add_instance_set(InstanceSet {
        mesh: cube,
        material: Material::pbr([0.4, 0.7, 0.3], 0.7, 0.0),
        transforms: alloc::vec![
            InstanceTransform {
                translation: Vec3::new(2.0, 0.5, 0.0),
                rotation: Quat::IDENTITY,
                scale: 1.0,
                tint: [1.0, 0.8, 0.6, 1.0],
            },
            InstanceTransform {
                translation: Vec3::new(-2.0, 0.5, 0.0),
                rotation: Quat::IDENTITY,
                scale: 1.0,
                tint: [0.5, 0.9, 0.5, 1.0],
            },
        ],
        lods: alloc::vec![],
        impostor: None,
        casts_shadow: true,
    });

    // 2. Alpha-tested foliage quad (left half opaque, right half transparent).
    let mut foliage_px = alloc::vec![0u8; 4 * 4 * 4];
    for y in 0..4 {
        for x in 0..2 {
            let idx = (y * 4 + x) * 4;
            foliage_px[idx] = 60;
            foliage_px[idx + 1] = 160;
            foliage_px[idx + 2] = 50;
            foliage_px[idx + 3] = 255;
        }
    }
    let foliage_tex = s.add_texture(Texture {
        width: 4,
        height: 4,
        pixels: foliage_px,
        srgb: true,
    });
    let quad = s.add_mesh(Impostor::billboard_quad());
    s.add_node(
        quad,
        Mat4::translation(Vec3::new(0.0, 1.0, -3.0)),
        Material::textured(
            Maps {
                albedo: Some(foliage_tex),
                ..Maps::NONE
            },
            0.8,
            0.0,
        ),
    );

    // 3. Particle Instances.
    s.instances.push(Instances {
        mesh: cube,
        material: Material::pbr([0.9, 0.9, 0.9], 0.5, 0.0),
        scale: 0.25,
        offsets: alloc::vec![Vec3::new(0.0, 3.0, 0.0)],
    });

    // 4. Wind-bent GrassLayer.
    let blade = s.add_mesh(Mesh::cuboid(Vec3::new(0.08, 1.0, 0.02)));
    s.grass = Some(GrassLayer {
        mesh: blade,
        material: Material::pbr([0.2, 0.6, 0.15], 0.65, 0.0),
        origin_xz: [-4.0, -4.0],
        span_xz: [8.0, 8.0],
        max_bend: 0.3,
        thin_start: 28.0,
        grid_width: 2,
        grid_height: 2,
        bend_texels: alloc::vec![0xFF00_80C0; 4],
        transforms: alloc::vec![InstanceTransform {
            translation: Vec3::new(0.0, 0.0, 2.0),
            rotation: Quat::IDENTITY,
            scale: 1.0,
            tint: [1.0; 4],
        }],
    });

    // 5. Terrain clipmap at y = -1.0.
    let tcfg = ClipmapConfig {
        grid_size: 8,
        levels: 2,
        base_spacing: 1.0,
        min_height: -5.0,
        max_height: 5.0,
    };
    let mut tclip = Clipmap::new(tcfg);
    tclip.update(0.0, 0.0, &FlatHeightfield { height: -1.0 });
    let t_center = s.add_mesh(build_center_mesh(tcfg.validated_grid_size()));
    let (t_ring_m, _) = build_ring_mesh(tcfg.validated_grid_size());
    let t_ring = s.add_mesh(t_ring_m);
    s.terrain = Some(Terrain {
        clipmap: tclip,
        center_mesh: t_center,
        ring_mesh: t_ring,
        material: Material::pbr([0.45, 0.4, 0.3], 0.9, 0.0),
        world_size: 64.0,
        debug_rings: false,
        visible: true,
    });

    // 6. OceanLayer at y ~ 0.0.
    let ocfg = ClipmapConfig {
        grid_size: 8,
        levels: 2,
        base_spacing: 1.0,
        min_height: -5.0,
        max_height: 5.0,
    };
    let mut oclip = Clipmap::new(ocfg);
    oclip.update(0.0, 0.0, &FlatHeightfield::default());
    let o_center = s.add_mesh(build_center_mesh(ocfg.validated_grid_size()));
    let (o_ring_m, _) = build_ring_mesh(ocfg.validated_grid_size());
    let o_ring = s.add_mesh(o_ring_m);
    let o_atlas = s.add_texture(Texture {
        width: 12,
        height: 8,
        pixels: alloc::vec![128u8; 12 * 8 * 4],
        srgb: false,
    });
    s.ocean = Some(OceanLayer {
        clipmap: oclip,
        center_mesh: o_center,
        ring_mesh: o_ring,
        material: Material::pbr([0.05, 0.2, 0.3], 0.12, 0.0),
        atlas_texture: o_atlas,
        cascade_sizes: [64.0, 24.0, 8.0],
        atlas_res: 4,
        max_disp_xz: 1.0,
        max_height: 1.0,
        choppiness: 1.0,
        foam_strength: 1.0,
        water_color: [0.03, 0.15, 0.28],
        depth: 30.0,
        visible: true,
        detail: crate::ocean::OceanDetail::default(),
    });

    let ts = TraceScene::from_scene(&s);
    assert!(ts.triangles.len() > 100);
    assert_eq!(ts.alpha_cutoffs().len(), ts.materials.len());
    // Foliage node (material 0) must carry alpha_cutoff > 0.0.
    assert!(
        ts.alpha_cutoffs()[0] > 0.4,
        "alpha-tested foliage must set alpha_cutoff, got {:?}",
        ts.alpha_cutoffs()
    );

    // Rays hit the instanced cube, the ocean/terrain below, and the particle instance above.
    assert!(ts
        .intersect(&Ray::new(Vec3::new(2.0, 2.0, 0.0), -Vec3::Y), 5.0)
        .is_some());
    assert!(ts
        .intersect(&Ray::new(Vec3::new(0.0, 5.0, 0.0), -Vec3::Y), 10.0)
        .is_some());
    assert!(ts
        .intersect(&Ray::new(Vec3::new(3.5, 2.0, 3.5), -Vec3::Y), 10.0)
        .is_some());

    // Alpha-tested foliage quad at z = -3: left half (x = -0.5) is opaque and
    // blocks both primary and shadow rays; right half (x = +0.5) is transparent
    // and lets both primary and shadow rays pass straight through.
    let opaque_ray = Ray::new(Vec3::new(-0.5, 1.0, -1.0), -Vec3::Z);
    assert!(
        ts.intersect(&opaque_ray, 4.0).is_some(),
        "opaque half of alpha-tested foliage must intersect"
    );
    assert!(
        ts.occluded(Vec3::new(-0.5, 1.0, -1.0), -Vec3::Z, 4.0),
        "opaque half of alpha-tested foliage must cast shadows"
    );
    let clear_ray = Ray::new(Vec3::new(0.5, 1.0, -1.0), -Vec3::Z);
    assert!(
        ts.intersect(&clear_ray, 4.0).is_none(),
        "transparent half of alpha-tested foliage must pass rays through"
    );
    assert!(
        !ts.occluded(Vec3::new(0.5, 1.0, -1.0), -Vec3::Z, 4.0),
        "transparent half of alpha-tested foliage must not block shadow rays"
    );

    // Directly exercise `alpha_mask_passes` against opaque, transparent, and
    // zero-cutoff cells (matching `triangle_alpha_passes` in `pathtrace.wgsl`).
    let opaque_mask = ts
        .alpha_masks()
        .iter()
        .copied()
        .find(|&m| m != 0)
        .unwrap_or(crate::trace::outdoor::TRI_ALPHA_MASK_BIT | (7 << 2));
    assert!(crate::trace::outdoor::alpha_mask_passes(0, 0.45, 0.2, 0.2));
    assert!(crate::trace::outdoor::alpha_mask_passes(
        crate::trace::outdoor::TRI_ALPHA_MASK_BIT | (7 << 2),
        0.45,
        0.05,
        0.05
    ));
    assert!(!crate::trace::outdoor::alpha_mask_passes(
        crate::trace::outdoor::TRI_ALPHA_MASK_BIT,
        0.45,
        0.05,
        0.05
    ));
    assert!(crate::trace::outdoor::alpha_mask_passes(
        opaque_mask,
        0.0,
        0.05,
        0.05
    ));

    // GPU WGPT packing writes alpha_cutoff into Material.v7.y (word offset 29).
    let bin = ts.pack_gpu_scene();
    let mat_off = u32::from_le_bytes(bin[48..52].try_into().unwrap()) as usize;
    let packed_cutoff =
        f32::from_le_bytes(bin[mat_off + 29 * 4..mat_off + 30 * 4].try_into().unwrap());
    assert!((packed_cutoff - 0.45).abs() < 1e-5);
}

/// Flattens a 4-cascade half-float (`RGBA16F`) `OceanLayer` through `TraceScene`
/// and verifies vertical displacement decodes accurately via `f16_to_f32`.
#[cfg(feature = "trace-outdoor")]
#[test]
fn trace_scene_flattens_four_cascade_half_float_ocean() {
    use crate::clipmap::{
        build_center_mesh, build_ring_mesh, Clipmap, ClipmapConfig, FlatHeightfield,
    };
    use crate::ocean::{f32_to_f16, OceanDetail, OceanLayer};
    use crate::scene::Texture;

    let mut s = Scene::new();
    let cfg = ClipmapConfig {
        grid_size: 16,
        levels: 2,
        base_spacing: 0.5,
        min_height: -4.0,
        max_height: 4.0,
    };
    let mut clip = Clipmap::new(cfg);
    clip.update(0.0, 0.0, &FlatHeightfield::default());
    let center = s.add_mesh(build_center_mesh(cfg.validated_grid_size()));
    let (ring_m, _) = build_ring_mesh(cfg.validated_grid_size());
    let ring = s.add_mesh(ring_m);

    // 4 cascades of N=4 => 16 x 8 half-float atlas (8 bytes/texel).
    // Top half carries (Dx=0, h=0.25 m per cascade => ~1.0 m total near origin, Dz=0, foam=0).
    let n = 4usize;
    let w = n * 4;
    let h = n * 2;
    let mut pixels = alloc::vec![0u8; w * h * 8];
    let h_half = f32_to_f16(0.25_f32).to_le_bytes();
    for y in 0..n {
        for x in 0..w {
            let base = (y * w + x) * 8;
            pixels[base + 2] = h_half[0];
            pixels[base + 3] = h_half[1];
        }
    }
    let atlas = s.add_texture(Texture {
        width: w as u32,
        height: h as u32,
        pixels,
        srgb: false,
    });
    s.ocean = Some(OceanLayer {
        clipmap: clip,
        center_mesh: center,
        ring_mesh: ring,
        material: Material::pbr([0.02, 0.12, 0.24], 0.06, 0.0),
        atlas_texture: atlas,
        cascade_sizes: [500.0, 131.0, 37.0],
        atlas_res: n as u32,
        max_disp_xz: 4.0,
        max_height: 4.0,
        choppiness: 1.1,
        foam_strength: 1.2,
        water_color: [0.02, 0.12, 0.24],
        depth: 80.0,
        visible: true,
        detail: OceanDetail {
            cascade4_size: 9.3,
            float_atlas: true,
            ..OceanDetail::default()
        },
    });

    let ts = TraceScene::from_scene(&s);
    let hit = ts
        .intersect(&Ray::new(Vec3::new(0.0, 5.0, 0.0), -Vec3::Y), 10.0)
        .expect("downward ray must hit 4-cascade half-float ocean");
    let hit_y = hit.point.y;
    assert!(
        (hit_y - 1.0).abs() < 0.05,
        "4 cascades x 0.25 m should elevate water near origin to ~1.0 m, got {hit_y}"
    );
}

/// Verifies `TraceScene::sky_radiance` samples physical outdoor `SkyIbl`
/// environments, falls back to uniform `self.sky` when absent or uncalibrated,
/// and updates cleanly via `update_lights_from_scene`.
#[test]
fn trace_scene_sky_radiance_uses_physical_outdoor_ibl_and_falls_back() {
    use crate::ibl::SkyIbl;

    let mut s = Scene::new();
    s.ambient_lux = 1_000.0;
    let mut ts = TraceScene::from_scene(&s);
    let uniform_rad = 1_000.0 / core::f64::consts::PI;
    assert!((ts.sky_radiance(Vec3::Y)[0] - uniform_rad).abs() < 1e-6);

    // Physical outdoor SkyIbl (matching ambient_lux scale) is sampled directly.
    s.sky_ibl = Some(
        SkyIbl::from_radiance_sized(
            8,
            32,
            |d| {
                let up = d.y.clamp(0.0, 1.0);
                [200.0 + 400.0 * (1.0 - up), 250.0, 350.0 + 300.0 * up]
            },
            1,
        )
        .with_outdoor(true),
    );
    ts.update_lights_from_scene(&s);
    let hor = ts.sky_radiance(Vec3::X);
    let zen = ts.sky_radiance(Vec3::Y);
    assert!(
        hor[0] > zen[0] + 100.0,
        "horizon should be warmer than zenith"
    );
    assert!(
        zen[2] > hor[2] + 100.0,
        "zenith should be bluer than horizon"
    );

    // Uncalibrated unit-scale SkyIbl against bright ambient_lux falls back safely.
    s.ambient_lux = 15_000.0;
    s.sky_ibl = Some(SkyIbl::from_radiance_sized(8, 16, |_| [1.0, 1.0, 1.0], 2).with_outdoor(true));
    let ts_fallback = TraceScene::from_scene(&s);
    assert!((ts_fallback.sky_radiance(Vec3::Y)[0] - 15_000.0 / core::f64::consts::PI).abs() < 1e-3);

    // SH-only outdoor SkyIbl (empty specular mip pyramid, e.g. forest canopy) falls back safely.
    let mut sh_only =
        SkyIbl::from_radiance_sized(8, 16, |_| [15_000.0 / core::f64::consts::PI; 3], 3)
            .with_outdoor(true);
    sh_only.mip_count = 0;
    sh_only.texels.clear();
    s.sky_ibl = Some(sh_only);
    let ts_sh_only = TraceScene::from_scene(&s);
    assert!((ts_sh_only.sky_radiance(Vec3::Y)[0] - 15_000.0 / core::f64::consts::PI).abs() < 1e-3);
}

/// Acceptance test: Hero-wavelength white/grey furnace matches RGB mode within `1.0 ± 0.01`
/// over 4096 seeded samples.
#[test]
fn hero_white_furnace_matches_rgb() {
    let mut s = Scene::new();
    s.ambient_lux = core::f64::consts::PI;
    let sphere = s.add_mesh(Mesh::sphere(1.0, 24, 16));
    s.add_node(
        sphere,
        Mat4::IDENTITY,
        Material::pbr([0.75, 0.75, 0.75], 0.65, 0.0),
    );
    let ts_rgb = TraceScene::from_scene(&s);
    let mut ts_hero = ts_rgb.clone();
    ts_hero.spectral = crate::trace::SpectralMode::Hero;

    let ray = Ray::new(Vec3::new(0.0, 0.0, 3.0), -Vec3::Z);
    let spp = 4096usize;
    let mut sum_rgb = [0.0; 3];
    let mut sum_hero = [0.0; 3];
    let mut rng_rgb = Rng::new(0x51A0_0001);
    let mut rng_hero = Rng::new(0x51A0_0001);
    for i in 0..spp {
        let wave_u = ((i & 3) as f64 + 0.5) * 0.25;
        let c_rgb = crate::trace::integrator::trace_radiance_stratified(
            &ts_rgb,
            ray,
            4,
            wave_u,
            &mut rng_rgb,
        );
        let c_hero = crate::trace::integrator::trace_radiance_stratified(
            &ts_hero,
            ray,
            4,
            wave_u,
            &mut rng_hero,
        );
        for c in 0..3 {
            sum_rgb[c] += c_rgb[c];
            sum_hero[c] += c_hero[c];
        }
    }
    let luma = |v: [f64; 3]| 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2];
    let ratio = luma(sum_hero) / luma(sum_rgb);
    assert!(
        (ratio - 1.0).abs() <= 0.01,
        "Hero/RGB furnace luminance ratio = {ratio:.5}, expected 1.0 ± 0.01"
    );
}

/// Acceptance test: fixed-wavelength monochrome stripes at 450, 520, and 600 nm
/// read back on the CIE 1931 spectral locus within xy distance `<= 0.005`.
#[test]
fn hero_monochrome_chromaticity_on_locus() {
    use simbiguity_colour::cie::{cmf_at, Xyz};

    let mut s = Scene::new();
    let quad = s.add_mesh(Mesh::cuboid(Vec3::new(4.0, 4.0, 0.1)));
    s.add_node(
        quad,
        Mat4::translation(Vec3::new(0.0, 0.0, -2.0)),
        Material::unlit([1.0, 1.0, 1.0]),
    );
    let ray = Ray::new(Vec3::ZERO, -Vec3::Z);

    for nm in [450.0, 520.0, 600.0] {
        let mut ts = TraceScene::from_scene(&s);
        ts.spectral = crate::trace::SpectralMode::Hero;
        ts.fixed_wavelength_nm = Some(nm);
        let mut rng = Rng::new(42);
        let rgb = trace_radiance(&ts, ray, 2, &mut rng);
        // Convert unclamped linear sRGB back to CIE 1931 xy.
        let xyz = Xyz::from_linear_srgb(rgb);
        let sum = xyz.x + xyz.y + xyz.z;
        assert!(sum > 0.0, "monochrome {nm} nm produced zero XYZ");
        let (x, y) = (xyz.x / sum, xyz.y / sum);

        let bar = cmf_at(nm);
        let bsum = bar[0] + bar[1] + bar[2];
        let (ex, ey) = (bar[0] / bsum, bar[1] / bsum);
        let dist = ((x - ex) * (x - ex) + (y - ey) * (y - ey)).sqrt();
        assert!(
            dist <= 0.005,
            "{nm} nm xy=({x:.4}, {y:.4}) vs locus ({ex:.4}, {ey:.4}), dist={dist:.5}"
        );
    }
}

/// Fixed-wavelength smooth dispersive `Dielectric` interface refracts according to
/// Snell's law `n1 * sin(theta1) = n2(λ) * sin(theta2)`.
#[test]
fn fixed_wavelength_dielectric_slab_obeys_snell() {
    use crate::brdf::dispersed_ior;

    let n_d = 1.78472_f64;
    let b_um2 = 0.01600_f64;
    let mut s = Scene::new();
    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(4.0, 0.5, 4.0)));
    // Top face at y = 0.25, bottom face at y = -0.25.
    s.add_node(
        slab,
        Mat4::IDENTITY,
        Material::pbr([0.95, 0.95, 0.95], 0.0, 0.0)
            .with_transmission(1.0)
            .with_ior(n_d as f32)
            .with_dispersion(b_um2 as f32),
    );
    // Small glowing marker below the slab placed exactly along the Snell refracted exit ray.
    let theta_i = 30.0_f64.to_radians();
    let lam = 486.13;
    let n = dispersed_ior(n_d, b_um2, lam);
    let sin_t = theta_i.sin() / n;
    let cos_t = (1.0 - sin_t * sin_t).sqrt();
    let thickness = 0.5;
    let dx_inside = thickness * (sin_t / cos_t);
    let drop_after = 1.0;
    let dx_after = drop_after * theta_i.tan();
    let target_x = dx_inside + dx_after;

    let marker = s.add_mesh(Mesh::cuboid(Vec3::new(0.06, 0.04, 0.4)));
    s.add_node(
        marker,
        Mat4::translation(Vec3::new(target_x, -0.25 - drop_after, 0.0)),
        Material::unlit([1.0, 1.0, 1.0]),
    );

    let mut ts = TraceScene::from_scene(&s);
    ts.spectral = crate::trace::SpectralMode::Hero;
    ts.fixed_wavelength_nm = Some(lam);

    let dir = Vec3::new(theta_i.sin(), -theta_i.cos(), 0.0)
        .normalize()
        .unwrap();
    let origin = Vec3::new(-0.5 * theta_i.tan(), 0.25 + 0.5, 0.0);
    let ray = Ray::new(origin, dir);

    let mut hits = 0usize;
    let mut rng = Rng::new(77);
    for _ in 0..64 {
        let rgb = trace_radiance(&ts, ray, 6, &mut rng);
        let luma = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
        if luma > 0.05 {
            hits += 1;
        }
    }
    assert!(
        hits >= 40,
        "expected refracted rays at {lam} nm to hit Snell marker (got {hits}/64)"
    );
}

/// Packed WGPT v2 spectral LUT matches `simbiguity_colour::uplift` values and
/// `LiveGpuScene::from_scene_spectral` encodes `SpectralMode::Hero` + `fixed_wavelength_nm`.
#[test]
fn gpu_pack_spectral_table_matches_uplift() {
    use crate::trace::{
        pack_trace_scene, LiveGpuScene, SpectralMode, WGPT_HEADER_BYTES, WGPT_MAGIC, WGPT_VERSION,
    };
    use simbiguity_colour::spectrum::SAMPLES;
    use simbiguity_colour::uplift::{
        d65_norm_sample, observer_srgb_weight_sample, SRGB_REFLECTANCE_BASIS,
    };

    let mut s = Scene::new();
    let cube = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    s.add_node(
        cube,
        Mat4::IDENTITY,
        Material::pbr([0.5, 0.5, 0.5], 0.5, 0.0),
    );
    let live = LiveGpuScene::from_scene_spectral(&s, SpectralMode::Hero);
    let mut ts = TraceScene::from_scene(&s);
    ts.spectral = SpectralMode::Hero;
    ts.fixed_wavelength_nm = Some(589.3);

    let bytes = pack_trace_scene(&s, &ts);
    assert!(bytes.len() > WGPT_HEADER_BYTES);
    let u32_at = |off: usize| u32::from_le_bytes(bytes[off..off + 4].try_into().unwrap());
    assert_eq!(u32_at(0), WGPT_MAGIC);
    assert_eq!(u32_at(4), WGPT_VERSION);
    let spectral_off = u32_at(76) as usize;
    let spectral_mode = u32_at(80);
    let fixed_bits = u32_at(84);
    assert_eq!(spectral_mode, 1);
    assert!((f32::from_bits(fixed_bits) - 589.3f32).abs() < 1e-4);
    assert!(spectral_off + SAMPLES * 7 * 4 <= bytes.len());

    for (i, &bas) in SRGB_REFLECTANCE_BASIS.iter().enumerate().take(SAMPLES) {
        let base = spectral_off + i * 7 * 4;
        let read_f = |k: usize| {
            f32::from_le_bytes(bytes[base + k * 4..base + (k + 1) * 4].try_into().unwrap())
        };
        let obs = observer_srgb_weight_sample(i);
        let d65 = d65_norm_sample(i);
        for c in 0..3 {
            assert!((read_f(c) - obs[c] as f32).abs() <= 1e-6);
            assert!((read_f(3 + c) - bas[c] as f32).abs() <= 1e-6);
        }
        assert!((read_f(6) - d65 as f32).abs() <= 1e-6);
    }

    // Exercise LiveGpuScene::from_scene_spectral full pack path.
    let live_pack = live.pack_full();
    assert_eq!(u32::from_le_bytes(live_pack[80..84].try_into().unwrap()), 1);
}

/// Target speed guard (`hero_cpu_trace_ratio <= 1.15`): Hero spectral path tracing
/// adds at most 15% CPU cost over RGB mode on the same tile via interleaved ratios.
#[test]
#[ignore = "same_run_ratio"]
fn hero_cpu_trace_ratio() {
    let mut s = Scene::new();
    s.ambient_lux = 120.0;
    let sphere = s.add_mesh(Mesh::sphere(0.6, 24, 16));
    let floor = s.add_mesh(Mesh::cuboid(Vec3::new(6.0, 0.1, 6.0)));
    s.add_node(
        floor,
        Mat4::translation(Vec3::new(0.0, -0.65, 0.0)),
        Material::pbr([0.7, 0.65, 0.6], 0.85, 0.0),
    );
    s.add_node(
        sphere,
        Mat4::translation(Vec3::new(-0.7, 0.0, 0.0)),
        Material::pbr([0.75, 0.25, 0.2], 0.4, 0.0),
    );
    s.add_node(
        sphere,
        Mat4::translation(Vec3::new(0.7, 0.0, 0.0)),
        Material::pbr([0.85, 0.72, 0.35], 0.25, 1.0),
    );
    s.lights.push(LightSource::Point {
        position: Vec3::new(0.5, 2.5, 1.5),
        lumens: 1200.0,
        range: f64::INFINITY,
        color: [1.0, 0.96, 0.9],
    });
    let cam = OrbitCamera {
        target: Vec3::ZERO,
        yaw: 0.2,
        pitch: 0.25,
        distance: 3.4,
        ..OrbitCamera::default()
    };

    let ts_rgb = TraceScene::from_scene(&s);
    let mut ts_hero = ts_rgb.clone();
    ts_hero.spectral = crate::trace::SpectralMode::Hero;

    let r_rgb = PhotoRenderer::with_seed(ts_rgb, &cam, 32, 32, 0);
    let r_hero = PhotoRenderer::with_seed(ts_hero, &cam, 32, 32, 0);

    let trace_tile = |r: &PhotoRenderer| {
        let mut acc = 0.0f64;
        for pass in 0..8u32 {
            for y in 0..32u32 {
                for x in 0..32u32 {
                    let c = r.trace_pixel_sample(x, y, pass);
                    acc += c[0] + c[1] + c[2];
                }
            }
        }
        core::hint::black_box(acc)
    };
    let _ = trace_tile(&r_rgb);
    let _ = trace_tile(&r_hero);

    let measurement = simbiguity_core::timing::measure_interleaved_ratio(
        7,
        || {
            let _ = trace_tile(&r_hero);
        },
        || {
            let _ = trace_tile(&r_rgb);
        },
    );
    if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
        &measurement,
        1.15,
        cfg!(not(coverage)),
        "hero_cpu_trace_ratio",
    ) {
        panic!("{msg}");
    }
}

/// `trace_radiance_qmc` agrees with analytical direct Lambertian radiance in Hero spectral mode.
#[test]
fn trace_radiance_qmc_matches_lambert_radiance_in_hero_mode() {
    use crate::trace::integrator::{trace_radiance_qmc, BounceQmc};
    use crate::trace::SpectralMode;

    let mut s = Scene::new();
    let plane = s.add_mesh(Mesh::cuboid(Vec3::new(10.0, 0.2, 10.0)));
    s.add_node(
        plane,
        Mat4::translation(Vec3::new(0.0, -0.1, 0.0)),
        Material::lit([0.6, 0.4, 0.2]),
    );
    s.lights.push(LightSource::Sun {
        direction: Vec3::Y,
        lux: core::f64::consts::PI,
        color: [1.0, 1.0, 1.0],
    });
    let mut ts = TraceScene::from_scene(&s);
    ts.spectral = SpectralMode::Hero;

    let ray = Ray::new(Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, -1.0, 0.0));
    let mut rng = Rng::new(7);
    let mut mean = [0.0f64; 3];
    let n = 64;
    for i in 0..n {
        let u = (i as f64 + 0.5) / n as f64;
        let qmc = BounceQmc {
            bounce0: ((u, u), u),
            bounce1: ((u, u), u),
        };
        let c = trace_radiance_qmc(&ts, ray, 2, u, qmc, &mut rng);
        for ch in 0..3 {
            mean[ch] += c[ch] / n as f64;
        }
    }
    let expected: [f64; 3] = [0.6, 0.4, 0.2];
    for ch in 0..3 {
        assert!(
            (mean[ch] - expected[ch]).abs() < 0.02,
            "channel {ch} got {:.4}, expected {:.4}",
            mean[ch],
            expected[ch]
        );
    }
}

/// A `LightSource::Projector` modulates direct radiance by its slide texture and
/// blur disc and respects BVH shadow occlusion in both `SpectralMode::Rgb` and
/// `SpectralMode::Hero` (including with a measured `light_spectra` entry).
#[test]
fn trace_projector_renders_picture_blur_and_shadows_in_rgb_and_hero() {
    use crate::scene::Texture;
    use crate::trace::integrator::trace_radiance_stratified;
    use crate::trace::SpectralMode;

    let build_scene = |blur: f64, with_occluder: bool| {
        let mut s = Scene::new();
        // 4×1 slide: left half red, right half blue.
        let slide = s.add_texture(Texture {
            width: 4,
            height: 1,
            pixels: alloc::vec![255, 0, 0, 255, 255, 0, 0, 255, 0, 0, 255, 255, 0, 0, 255, 255,],
            srgb: false,
        });
        // White diffuse wall at z = -2 facing +Z.
        let wall = s.add_mesh(Mesh::cuboid(Vec3::new(10.0, 6.0, 0.2)));
        s.add_node(
            wall,
            Mat4::translation(Vec3::new(0.0, 0.0, -2.1)),
            Material::lit([1.0, 1.0, 1.0]),
        );
        if with_occluder {
            // Small cube between projector at origin and the left wall point (-0.5, 0, -2).
            let box_mesh = s.add_mesh(Mesh::cuboid(Vec3::new(0.4, 0.4, 0.2)));
            s.add_node(
                box_mesh,
                Mat4::translation(Vec3::new(-0.25, 0.0, -1.0)),
                Material::lit([0.2, 0.2, 0.2]),
            );
        }
        s.lights.push(LightSource::Projector {
            position: Vec3::ZERO,
            direction: -Vec3::Z,
            lux: core::f64::consts::PI,
            throw: 2.0,
            half_width: 0.5,
            half_height: 0.5,
            image: slide,
            blur,
            range: f64::INFINITY,
            color: [1.0, 1.0, 1.0],
        });
        s
    };

    let sample_wall = |ts: &TraceScene, x: f64| -> [f64; 3] {
        let ray = Ray::new(Vec3::new(x, 0.0, -1.5), -Vec3::Z);
        let mut rng = Rng::new(42);
        let n = if ts.spectral == SpectralMode::Hero {
            48
        } else {
            1
        };
        let mut acc = [0.0; 3];
        for i in 0..n {
            let u = (i as f64 + 0.5) / n as f64;
            let c = trace_radiance_stratified(ts, ray, 1, u, &mut rng);
            for ch in 0..3 {
                acc[ch] += c[ch] / n as f64;
            }
        }
        acc
    };

    let sharp_scene = build_scene(0.0, false);
    let ts_rgb = TraceScene::from_scene(&sharp_scene);
    let mut ts_hero = ts_rgb.clone();
    ts_hero.spectral = SpectralMode::Hero;
    let mut ts_hero_spec = ts_hero.clone();
    #[cfg(not(target_arch = "wasm32"))]
    {
        ts_hero_spec.light_spectra = alloc::vec![Some(simbiguity_colour::Spectrum::d65())];
    }

    for (label, ts) in [
        ("rgb", &ts_rgb),
        ("hero", &ts_hero),
        ("hero+d65", &ts_hero_spec),
    ] {
        let left = sample_wall(ts, -0.5);
        let right = sample_wall(ts, 0.5);
        let outside = sample_wall(ts, 3.0);
        assert!(
            left[0] > 0.5 && left[0] > left[2] * 5.0,
            "{label} left must be red: {left:?}"
        );
        assert!(
            right[2] > 0.5 && right[2] > right[0] * 5.0,
            "{label} right must be blue: {right:?}"
        );
        assert!(
            outside[0].abs() < 1e-9 && outside[1].abs() < 1e-9 && outside[2].abs() < 1e-9,
            "{label} outside frustum must be black: {outside:?}"
        );
    }

    // Blur blends red and blue near the seam (x = -0.35 -> u = 0.325, within blur=0.35 of u=0.5).
    let blurred_scene = build_scene(0.35, false);
    let ts_blur = TraceScene::from_scene(&blurred_scene);
    let sharp_near = sample_wall(&ts_rgb, -0.35);
    let blur_near = sample_wall(&ts_blur, -0.35);
    assert!(
        blur_near[2] > sharp_near[2] + 0.05 && blur_near[0] < sharp_near[0] - 0.05,
        "blur must bleed blue into red side: sharp={sharp_near:?} blur={blur_near:?}"
    );

    // Shadow occlusion blocks the projector ray on the left half while keeping the right half lit.
    let occ_scene = build_scene(0.0, true);
    let ts_occ = TraceScene::from_scene(&occ_scene);
    let shadowed = sample_wall(&ts_occ, -0.5);
    let unshadowed = sample_wall(&ts_occ, 0.5);
    assert!(
        shadowed[0].abs() < 1e-9 && shadowed[2].abs() < 1e-9,
        "occluder must shadow projector: {shadowed:?}"
    );
    assert!(
        unshadowed[2] > 0.5,
        "unoccluded side stays lit: {unshadowed:?}"
    );
}
