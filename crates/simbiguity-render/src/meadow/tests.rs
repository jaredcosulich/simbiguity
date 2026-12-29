//! Acceptance and unit tests for the Beer–Lambert procedural meadow builder,
//! width-compensated distance thinning, and per-frame pack cost.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::Vec3;

use crate::camera::OrbitCamera;
use crate::cull::Frustum;
use crate::frame_outdoor::pack_grass_instances;
use crate::meadow::{
    build_blade_clump_mesh, build_blade_clump_mesh_shaped, estimate_meadow_cover, scatter_meadow,
    MeadowExclusion, MeadowSpec, DEFAULT_BLADE_WIDTH_RATIO, DEFAULT_GRASS_THIN_START,
};
use crate::scene::{GrassLayer, InstanceTransform, Material, MeshId};

fn beer_lambert_worked_spec() -> MeadowSpec {
    MeadowSpec {
        origin_xz: [0.0, 0.0],
        span_xz: [3.0, 3.0],
        target_cover: 0.727_206,
        view_elevation_rad: 30.0_f64.to_radians(),
        blade_width_m: [0.005, 0.005],
        blade_height_m: [0.30, 0.30],
        blades_per_clump: 1,
        clump_radius_m: 0.0,
        children_per_parent: 1,
        max_instances: 20_000,
        base_tint: [0.20, 0.45, 0.14],
        dry_tip_fraction: 0.0,
        seed: 0xBEE2_1A01,
    }
}

/// Acceptance test (required): `n = 1000` blades/m², `5 mm × 0.30 m` blades at
/// 30° view elevation gives Monte Carlo cover `0.727 ± 0.03`, matching
/// `1 - exp(-1000 * 0.005 * 0.30 * cos(30°))`.
#[test]
fn meadow_gap_fraction_matches_beer_lambert() {
    let spec = beer_lambert_worked_spec();
    let el = 30.0_f64.to_radians();
    let expected = spec.beer_lambert_cover(1000.0, el);
    assert!(
        (expected - 0.727).abs() < 0.002,
        "analytic Beer-Lambert cover {expected} should match 0.727"
    );

    let transforms = scatter_meadow(&spec, |_, _| 0.0, &[]);
    assert!(
        (transforms.len() as isize - 9_000).abs() <= 10,
        "expected ~9000 blades over 9 m^2, got {}",
        transforms.len()
    );

    let mesh = build_blade_clump_mesh_shaped(1, 3, 0.005 / 0.30, 0.0);
    let measured = estimate_meadow_cover(
        &mesh,
        &transforms,
        spec.origin_xz,
        spec.span_xz,
        el,
        4_000,
        0xC0AE_2026,
    );
    assert!(
        (measured - 0.727).abs() <= 0.03,
        "Monte Carlo cover {measured:.4} differed from Beer-Lambert 0.727 by more than 0.03"
    );
}

/// Acceptance test (required): `MeadowSpec::density_for_cover` inverts the
/// Beer–Lambert relation (`0.727` at 30° for `5 mm × 0.30 m` -> `1000 ± 1`
/// blades/m²) and round-trips across densities and edge cases.
#[test]
fn density_for_cover_inverts_beer_lambert() {
    let spec = beer_lambert_worked_spec();
    let el = 30.0_f64.to_radians();
    let n = spec.density_for_cover(0.727, el);
    assert!(
        (n - 1000.0).abs() <= 1.0,
        "density_for_cover(0.727, 30 deg) = {n:.3}, expected 1000 ± 1"
    );

    for &density in &[100.0_f64, 500.0, 1200.0, 2500.0] {
        for &deg in &[10.0_f64, 30.0, 60.0] {
            let rad = deg.to_radians();
            let c = spec.beer_lambert_cover(density, rad);
            let round_trip = spec.density_for_cover(c, rad);
            assert!(
                (round_trip - density).abs() < 1e-6,
                "round-trip density failed: {density} -> {c} -> {round_trip}"
            );
        }
    }

    assert_eq!(spec.density_for_cover(0.0, el), 0.0);
    assert_eq!(spec.density_for_cover(-0.2, el), 0.0);
    let zero_spec = MeadowSpec {
        blade_width_m: [0.0, 0.0],
        ..spec
    };
    assert_eq!(zero_spec.density_for_cover(0.5, el), 0.0);
}

/// Acceptance test (required): two runs of `scatter_meadow` with the same seed
/// produce bit-identical `InstanceTransform` lists (0 diffs), while distinct
/// seeds diverge.
#[test]
fn meadow_scatter_bit_identical_for_same_seed() {
    let spec = MeadowSpec {
        origin_xz: [-10.0, -10.0],
        span_xz: [20.0, 20.0],
        target_cover: 0.85,
        view_elevation_rad: 0.25,
        blade_width_m: [0.025, 0.04],
        blade_height_m: [0.30, 0.50],
        blades_per_clump: 9,
        clump_radius_m: 0.75,
        children_per_parent: 3,
        max_instances: 2_500,
        base_tint: [0.21, 0.46, 0.13],
        dry_tip_fraction: 0.22,
        seed: 0x5EED_1234,
    };
    let exclusions = [
        MeadowExclusion::new(0.0, 0.0, 1.2),
        MeadowExclusion::new(4.5, -3.0, 0.8),
    ];
    let height = |x: f64, z: f64| 0.05 * (x * 0.2).sin() + 0.03 * (z * 0.3).cos();

    let a = scatter_meadow(&spec, height, &exclusions);
    let b = scatter_meadow(&spec, height, &exclusions);
    assert_eq!(a.len(), b.len());
    assert!(!a.is_empty());

    let diffs = a
        .iter()
        .zip(b.iter())
        .filter(|(ta, tb)| {
            ta.translation.x.to_bits() != tb.translation.x.to_bits()
                || ta.translation.y.to_bits() != tb.translation.y.to_bits()
                || ta.translation.z.to_bits() != tb.translation.z.to_bits()
                || ta.rotation.x.to_bits() != tb.rotation.x.to_bits()
                || ta.rotation.y.to_bits() != tb.rotation.y.to_bits()
                || ta.rotation.z.to_bits() != tb.rotation.z.to_bits()
                || ta.rotation.w.to_bits() != tb.rotation.w.to_bits()
                || ta.scale.to_bits() != tb.scale.to_bits()
                || ta.tint.map(f32::to_bits) != tb.tint.map(f32::to_bits)
        })
        .count();
    assert_eq!(diffs, 0, "expected 0 differing transforms for same seed");

    let c = scatter_meadow(
        &MeadowSpec {
            seed: spec.seed ^ 1,
            ..spec
        },
        height,
        &exclusions,
    );
    assert_ne!(a[0].translation.x.to_bits(), c[0].translation.x.to_bits());
}

/// Acceptance test (target): width-compensated thinning in `pack_grass_instances`
/// holds Monte Carlo ground cover within `<= 0.05` between 20 m (near field)
/// and 80 m (inside the thinning band) while dropping distant instances.
#[test]
fn thinning_band_keeps_cover() {
    let patch_span = 12.0;
    let spec = MeadowSpec {
        origin_xz: [-0.5 * patch_span, -20.0 - 0.5 * patch_span],
        span_xz: [patch_span, patch_span],
        target_cover: 0.92,
        view_elevation_rad: 0.30,
        blade_width_m: [
            0.40 * DEFAULT_BLADE_WIDTH_RATIO,
            0.55 * DEFAULT_BLADE_WIDTH_RATIO,
        ],
        blade_height_m: [0.40, 0.55],
        blades_per_clump: 9,
        clump_radius_m: 0.65,
        children_per_parent: 2,
        max_instances: 3_000,
        base_tint: [0.21, 0.46, 0.13],
        dry_tip_fraction: 0.10,
        seed: 0x7410_8020,
    };
    let near_transforms = scatter_meadow(&spec, |_, _| 0.0, &[]);
    assert!(near_transforms.len() > 1_000);

    let far_transforms: Vec<InstanceTransform> = near_transforms
        .iter()
        .map(|t| InstanceTransform {
            translation: Vec3::new(t.translation.x, t.translation.y, t.translation.z - 60.0),
            ..*t
        })
        .collect();

    // Camera sitting at eye (0, 2, 0) looking down -Z so both 20 m and 80 m
    // patches sit squarely inside the view frustum.
    let cam = OrbitCamera {
        target: Vec3::new(0.0, 2.0, -50.0),
        yaw: 0.0,
        pitch: 0.0,
        distance: 50.0,
        fov_y: 60.0_f64.to_radians(),
        near: 0.2,
        far: 200.0,
        ..OrbitCamera::default()
    };
    let vp = cam.projection(1.6) * cam.view();
    let frustum = Frustum::from_view_projection(&vp);
    let eye = cam.eye();

    let unpack = |rows: &[[f32; 12]]| -> Vec<InstanceTransform> {
        rows.iter()
            .map(|r| InstanceTransform::unpack(r, Vec3::ZERO))
            .collect()
    };

    let make_layer = |origin_z: f64, transforms: Vec<InstanceTransform>| GrassLayer {
        mesh: MeshId(0),
        material: Material::lit([0.2, 0.5, 0.1]),
        origin_xz: [-0.5 * patch_span, origin_z],
        span_xz: [60.0, 120.0],
        max_bend: 0.5,
        thin_start: DEFAULT_GRASS_THIN_START,
        grid_width: 2,
        grid_height: 2,
        bend_texels: vec![0xFF00_8080; 4],
        transforms,
    };

    let near_layer = make_layer(-26.0, near_transforms);
    let far_layer = make_layer(-86.0, far_transforms);
    let mut near_packed = Vec::new();
    let mut far_packed = Vec::new();
    let (near_thin, _) =
        pack_grass_instances(&near_layer, &frustum, eye, Vec3::ZERO, &mut near_packed);
    let (far_thin, _) =
        pack_grass_instances(&far_layer, &frustum, eye, Vec3::ZERO, &mut far_packed);
    assert!(near_thin && far_thin);
    assert!(
        far_packed.len() < (near_packed.len() * 3) / 4,
        "expected 80 m thinning to drop >25% of instances: near={} far={}",
        near_packed.len(),
        far_packed.len()
    );
    assert!(
        near_packed.iter().all(|r| (r[11] - 1.0).abs() < 1e-6),
        "near-field clumps must carry width_scale = 1.0"
    );
    assert!(
        far_packed.iter().all(|r| r[11] > 1.3 && r[11] <= 3.0),
        "80 m surviving clumps must carry compensated width_scale in (1.3, 3.0]"
    );

    let mesh = build_blade_clump_mesh(9, 3);
    let near_out = unpack(&near_packed);
    let far_out = unpack(&far_packed);
    let cover_near = estimate_meadow_cover(
        &mesh,
        &near_out,
        [-0.5 * patch_span, -20.0 - 0.5 * patch_span],
        [patch_span, patch_span],
        0.30,
        3_000,
        0x1111_2222,
    );
    let cover_far = estimate_meadow_cover(
        &mesh,
        &far_out,
        [-0.5 * patch_span, -80.0 - 0.5 * patch_span],
        [patch_span, patch_span],
        0.30,
        3_000,
        0x1111_2222,
    );
    assert!(
        (cover_far - cover_near).abs() <= 0.05,
        "thinning band cover drifted by {:.4} (near={cover_near:.4}, far={cover_far:.4})",
        (cover_far - cover_near).abs()
    );
}

/// Acceptance test (advisory): interleaved ratio guard for `pack_grass_instances`
/// at the garden meadow's 38,000-clump instance count.
#[test]
#[ignore = "same_run_ratio"]
fn pack_grass_instances_ratio() {
    let spec = MeadowSpec {
        origin_xz: [-28.0, -32.0],
        span_xz: [56.0, 52.0],
        target_cover: 0.96,
        view_elevation_rad: 0.24,
        blade_width_m: [
            0.40 * DEFAULT_BLADE_WIDTH_RATIO,
            0.62 * DEFAULT_BLADE_WIDTH_RATIO,
        ],
        blade_height_m: [0.40, 0.62],
        blades_per_clump: 9,
        clump_radius_m: 0.85,
        children_per_parent: 2,
        max_instances: 38_000,
        base_tint: [0.21, 0.46, 0.13],
        dry_tip_fraction: 0.14,
        seed: 42_u64.wrapping_add(0x6772_6173),
    };
    let transforms = scatter_meadow(&spec, |_, _| 0.0, &[]);
    let grass = GrassLayer {
        mesh: MeshId(0),
        material: Material::lit([0.21, 0.46, 0.13]),
        origin_xz: spec.origin_xz,
        span_xz: spec.span_xz,
        max_bend: 0.92,
        thin_start: 34.0,
        grid_width: 24,
        grid_height: 24,
        bend_texels: vec![0xFF00_8080; 24 * 24],
        transforms,
    };
    let cam = OrbitCamera {
        target: Vec3::new(0.0, 1.3, 0.0),
        yaw: 0.28,
        pitch: 0.24,
        distance: 12.6,
        fov_y: 46.0_f64.to_radians(),
        near: 0.2,
        far: 260.0,
        ..OrbitCamera::default()
    };
    let vp = cam.projection(1.6) * cam.view();
    let frustum = Frustum::from_view_projection(&vp);
    let eye = cam.eye();

    let mut packed = Vec::with_capacity(grass.transforms.len());
    // Warm up capacity before timing.
    let _ = pack_grass_instances(&grass, &frustum, eye, Vec3::ZERO, &mut packed);
    assert!(!packed.is_empty());

    const SAMPLES: u32 = 4;
    const REF_ITERS: u32 = 6_000_000;
    const MAX_RATIO: f64 = 1.5;
    let measurement = simbiguity_core::timing::measure_interleaved_ratio(
        5,
        || {
            for _ in 0..SAMPLES {
                let _ = pack_grass_instances(&grass, &frustum, eye, Vec3::ZERO, &mut packed);
            }
        },
        || {
            let _ = simbiguity_core::timing::reference_work_loop(REF_ITERS);
        },
    );
    if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
        &measurement,
        MAX_RATIO,
        cfg!(not(coverage)),
        "pack_grass_instances_ratio",
    ) {
        panic!("{msg}");
    }
}

/// Verifies `build_blade_clump_mesh` and `build_blade_clump_mesh_shaped` enforce
/// valid UV height ranges, triangle counts, and clamped edge-case inputs.
#[test]
fn blade_clump_mesh_geometry_invariants() {
    let clump = build_blade_clump_mesh(9, 3);
    // 9 blades * (3*2 + 1) = 63 vertices; 9 * (2*2 + 1) = 45 triangles = 135 indices.
    assert_eq!(clump.vertices.len(), 63 * 6);
    assert_eq!(clump.indices.len(), 135);
    assert_eq!(clump.surface.len(), 63 * 6);
    for i in 0..63 {
        let pos = clump.position(i);
        let uv_v = clump.surface[i * 6 + 1];
        assert!(
            pos.y >= -1e-6 && pos.y <= 1.0001,
            "blade y out of [0,1]: {}",
            pos.y
        );
        assert!((0.0..=1.0).contains(&uv_v), "uv.y out of [0,1]: {uv_v}");
    }

    // Zero blades/segments clamp safely to 1 blade, 1 segment (3 vertices, 1 tri).
    let minimal = build_blade_clump_mesh_shaped(0, 0, -1.0, -2.0);
    assert_eq!(minimal.vertices.len(), 3 * 6);
    assert_eq!(minimal.indices.len(), 3);
}

/// Verifies exclusion circles, terrain height grounding, dry-tip fraction
/// bounds, and zero-area/zero-budget edge cases in `scatter_meadow` and
/// `estimate_meadow_cover`.
#[test]
fn meadow_exclusions_grounding_and_edge_cases() {
    let excl = MeadowExclusion::new(1.0, 2.0, 1.5);
    assert!(excl.contains(1.0, 2.0));
    assert!(excl.contains(2.0, 2.0));
    assert!(!excl.contains(3.0, 2.0));

    let spec = MeadowSpec {
        origin_xz: [-4.0, -4.0],
        span_xz: [8.0, 8.0],
        target_cover: 0.70,
        view_elevation_rad: 0.30,
        blade_width_m: [0.02, 0.03],
        blade_height_m: [0.30, 0.40],
        blades_per_clump: 5,
        clump_radius_m: 0.5,
        children_per_parent: 2,
        max_instances: 400,
        base_tint: [0.18, 0.42, 0.12],
        dry_tip_fraction: 1.0,
        seed: 77,
    };
    let placed = scatter_meadow(&spec, |x, z| 1.25 + 0.1 * x - 0.05 * z, &[excl]);
    assert!(!placed.is_empty());
    for t in &placed {
        assert!(!excl.contains(t.translation.x, t.translation.z));
        let expected_y = 1.25 + 0.1 * t.translation.x - 0.05 * t.translation.z;
        assert!((t.translation.y - expected_y).abs() < 1e-9);
        assert_eq!(t.tint[3], 1.0);
    }

    // Zero area or zero budget yields empty scatter without panicking.
    let empty_area = MeadowSpec {
        span_xz: [0.0, 8.0],
        ..spec
    };
    assert!(scatter_meadow(&empty_area, |_, _| 0.0, &[]).is_empty());
    let zero_budget = MeadowSpec {
        max_instances: 0,
        ..spec
    };
    assert!(scatter_meadow(&zero_budget, |_, _| 0.0, &[]).is_empty());

    let mesh = build_blade_clump_mesh(5, 3);
    assert_eq!(
        estimate_meadow_cover(&mesh, &[], [0.0, 0.0], [4.0, 4.0], 0.3, 100, 1),
        0.0
    );
    assert_eq!(
        estimate_meadow_cover(&mesh, &placed, [-4.0, -4.0], [8.0, 8.0], 0.3, 0, 1),
        0.0
    );
}
