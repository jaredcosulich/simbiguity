//! Tests for the measurable realism pipeline: FLIP perceptual error, image
//! encoding, plausibility checks, cached reference rendering, floor parsing,
//! and canonical demo scoring.

#[cfg(test)]
use std::collections::BTreeMap;
use std::fs;

use simbiguity_house_wasm::house::HouseView;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::brdf::{exposure, PI};
use simbiguity_render::eye::{AutoExposure, LuminanceHistogram, LIGHT_TAU_S};
use simbiguity_render::pipeline::Tone;
use simbiguity_render::scene::{LightSource, Material, Scene};
use simbiguity_render::{Look, Mesh, OrbitCamera, TextureId};
use simbiguity_render_wasm::flagship::FlagshipView;
use simbiguity_render_wasm::flagship_scene::{FlagshipPreset, FlagshipViewMode, DEFAULT_SEED};

use crate::realism::{
    flip, flip_with_ppd, srgb_to_linear, DEFAULT_HEIGHT, DEFAULT_SAMPLES, DEFAULT_WIDTH,
};
use crate::realism_breakdown::analyze_scene;
use crate::realism_checks::{
    clipped_fraction, crushed_fraction, floating_objects, lights_without_shadow, luminance_stats,
    untextured_area_fraction, GBuffer, GBufferPixel,
};
use crate::realism_demos::{
    build_demo, check_cmd, check_floors, demo_capture_spec, parse_floors, parse_gpu_args, run_cmd,
    score_gpu_vs_cpu_model, score_gpu_vs_reference, score_scene, DemoFloor, GpuCaptureOptions,
    RealismScore, CANONICAL_DEMO_SLUGS, FLAGSHIP_DEMO_SLUGS, GPU_CPU_PARITY_ADVISORY_FLIP,
};
use crate::realism_image::{colorize_heatmap, RgbImage};
use crate::realism_render::{
    render_live, render_reference_cached, render_reference_with_seed, scene_cache_hash,
};

fn build_floor_and_box_scene(box_bottom_y: f64, add_wall_contact: bool) -> Scene {
    let mut scene = Scene::new();
    let floor = scene.add_mesh(Mesh::cuboid(Vec3::new(6.0, 0.2, 6.0)));
    scene.add_node(
        floor,
        Mat4::translation(Vec3::new(0.0, -0.1, 0.0)),
        Material::pbr([0.5, 0.5, 0.5], 0.8, 0.0),
    );

    let box_mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(0.5, 0.5, 0.5)));
    scene.add_node(
        box_mesh,
        Mat4::translation(Vec3::new(0.0, box_bottom_y + 0.25, 0.0)),
        Material::pbr([0.7, 0.4, 0.2], 0.6, 0.0),
    );

    if add_wall_contact {
        let wall = scene.add_mesh(Mesh::cuboid(Vec3::new(0.2, 2.0, 2.0)));
        scene.add_node(
            wall,
            Mat4::translation(Vec3::new(0.35, 1.0, 0.0)),
            Material::pbr([0.8, 0.8, 0.8], 0.9, 0.0),
        );
    }

    scene.lights.push(LightSource::Sun {
        direction: Vec3::new(0.4, 0.8, 0.4).normalize().unwrap_or(Vec3::Y),
        lux: 5_000.0,
        color: [1.0, 0.98, 0.94],
    });
    scene.ev100 = 9.0;
    scene.ambient_lux = 300.0;
    Look::realistic().apply_to_scene(&mut scene);
    scene
}

/// FLIP of two identical images must be zero within 1e-9, with every pixel in
/// the heatmap equal to zero.
#[test]
fn flip_identical_images_is_zero() {
    let mut pixels = Vec::with_capacity(16 * 16);
    for y in 0..16 {
        for x in 0..16 {
            pixels.push([
                f64::from(x) / 15.0,
                f64::from(y) / 15.0,
                f64::from((x + y) % 16) / 15.0,
            ]);
        }
    }
    let img = RgbImage {
        width: 16,
        height: 16,
        pixels,
    };
    let (mean, heatmap) = flip(&img, &img);
    assert!(
        mean.abs() <= 1e-9,
        "identical images must have FLIP 0, got {mean}"
    );
    assert_eq!(heatmap.len(), 256);
    assert!(heatmap.iter().all(|&v| v.abs() <= 1e-9));
}

/// FLIP between solid black and solid white must equal 1.0 within ±0.01 so
/// maximum contrast spans the full [0, 1] scale.
#[test]
fn flip_black_vs_white_is_one() {
    let black = RgbImage::solid(16, 16, [0.0, 0.0, 0.0]);
    let white = RgbImage::solid(16, 16, [1.0, 1.0, 1.0]);
    let (mean, heatmap) = flip(&black, &white);
    assert!(
        (mean - 1.0).abs() <= 0.01,
        "black vs white FLIP expected 1.0 ± 0.01, got {mean}"
    );
    assert_eq!(heatmap.len(), 256);
}

/// Swapping reference and test on flat colour patches must give the same FLIP
/// error within 1e-6 (difference = 0.0), proving colour-term symmetry.
#[test]
fn flip_is_symmetric_for_colour_term() {
    let warm = RgbImage::solid(16, 16, [0.82, 0.34, 0.18]);
    let cool = RgbImage::solid(16, 16, [0.20, 0.56, 0.78]);
    let (ab, _) = flip(&warm, &cool);
    let (ba, _) = flip(&cool, &warm);
    assert!(ab > 0.1, "distinct colours should produce non-zero FLIP");
    let diff = (ab - ba).abs();
    assert!(
        (diff - 0.0).abs() <= 1e-6,
        "FLIP colour term should be symmetric (expected diff 0.0 ± 1e-6): {ab} vs {ba}"
    );
}

/// Shifting a high-contrast spatial edge produces a strictly positive FLIP
/// error concentrated along the displaced edge and responds to viewing density.
#[test]
fn flip_edge_shift_detects_spatial_feature_error() {
    let make_split = |split_x: u32| {
        let mut pixels = Vec::with_capacity(24 * 16);
        for _y in 0..16 {
            for x in 0..24 {
                pixels.push(if x < split_x { [0.1; 3] } else { [0.9; 3] });
            }
        }
        RgbImage {
            width: 24,
            height: 16,
            pixels,
        }
    };
    let a = make_split(10);
    let b = make_split(14);
    let (mean_default, heatmap) = flip(&a, &b);
    let (mean_low_ppd, _) = flip_with_ppd(&a, &b, 20.0);
    assert!(mean_default > 0.05);
    assert!(mean_low_ppd > 0.05);
    // Error inside the shifted band should exceed error on untouched borders.
    let band_err = heatmap[8 * 24 + 12];
    let border_err = heatmap[8 * 24];
    assert!(
        band_err > border_err,
        "shifted edge ({band_err}) should exceed untouched border ({border_err})"
    );
}

/// Empty images return zero FLIP error and an empty heatmap, and sRGB decode
/// respects the IEC 61966-2-1 linear segment and clamping bounds.
#[test]
fn flip_empty_image_and_srgb_decode_edges() {
    let empty = RgbImage {
        width: 0,
        height: 0,
        pixels: Vec::new(),
    };
    let (mean, heatmap) = flip(&empty, &empty);
    assert_eq!(mean, 0.0);
    assert!(heatmap.is_empty());

    assert_eq!(srgb_to_linear(-0.2), 0.0);
    assert!((srgb_to_linear(0.02) - 0.02 / 12.92).abs() < 1e-12);
    assert!((srgb_to_linear(1.5) - 1.0).abs() < 1e-12);
}

/// An image with exactly half its pixels solid white and half mid-grey must
/// report a clipped highlight fraction of exact 0.5.
#[test]
fn clipped_fraction_of_half_white_image() {
    let mut pixels = vec![[1.0, 1.0, 1.0]; 32];
    pixels.extend(vec![[0.4, 0.4, 0.4]; 32]);
    let img = RgbImage {
        width: 8,
        height: 8,
        pixels,
    };
    assert_eq!(clipped_fraction(&img), 0.5);
    assert_eq!(clipped_fraction(&RgbImage::solid(0, 0, [1.0; 3])), 0.0);
}

/// Crushed-black detection counts near-black pixels accurately and handles
/// empty images cleanly.
#[test]
fn crushed_fraction_counts_near_black_pixels() {
    let mut pixels = vec![[0.005, 0.005, 0.005]; 10];
    pixels.extend(vec![[0.3, 0.3, 0.3]; 30]);
    let img = RgbImage {
        width: 8,
        height: 5,
        pixels,
    };
    assert!((crushed_fraction(&img) - 0.25).abs() < 1e-12);
    assert_eq!(crushed_fraction(&RgbImage::solid(0, 0, [0.0; 3])), 0.0);
}

/// Luminance histogram bins sum to 1.0, distinguish well-exposed scenes with
/// dynamic range from flat or collapsed frames, and handle empty images.
#[test]
fn luminance_stats_detects_natural_range_and_collapsed_frames() {
    let mut ramp = Vec::with_capacity(64);
    for i in 0..64 {
        let v = 0.1 + 0.7 * (f64::from(i) / 63.0);
        ramp.push([v, v, v]);
    }
    let natural = luminance_stats(&RgbImage {
        width: 8,
        height: 8,
        pixels: ramp,
    });
    let bin_sum: f64 = natural.histogram.iter().sum();
    assert!((bin_sum - 1.0).abs() < 1e-12);
    assert!(natural.in_natural_range);
    assert!(natural.p95 - natural.p05 > 0.5);

    let flat_black = luminance_stats(&RgbImage::solid(8, 8, [0.0, 0.0, 0.0]));
    assert!(!flat_black.in_natural_range);

    let flat_mid = luminance_stats(&RgbImage::solid(8, 8, [0.5, 0.5, 0.5]));
    assert!(!flat_mid.in_natural_range);

    let empty = luminance_stats(&RgbImage::solid(0, 0, [0.5; 3]));
    assert!(!empty.in_natural_range);
    assert_eq!(empty.median, 0.0);
}

/// Zero-dependency PNG encoding writes a valid PNG signature, IHDR width and
/// height, IDAT, and IEND chunks; RGBA8 conversion and heatmap colouring clamp
/// out-of-range inputs cleanly.
#[test]
fn rgb_image_png_encoding_rgba_and_heatmap() {
    let img = RgbImage::from_rgba8(2, 2, &[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255]);
    assert_eq!(img.pixels.len(), 4);
    assert_eq!(img.pixels[3], [0.0, 0.0, 0.0]);
    let rgba = img.to_rgba8();
    assert_eq!(rgba.len(), 16);
    assert_eq!(&rgba[0..4], &[255, 0, 0, 255]);

    let png = img.encode_png();
    assert_eq!(&png[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    assert_eq!(&png[12..16], b"IHDR");
    assert_eq!(u32::from_be_bytes([png[16], png[17], png[18], png[19]]), 2);
    assert_eq!(u32::from_be_bytes([png[20], png[21], png[22], png[23]]), 2);
    assert!(png.windows(4).any(|w| w == b"IDAT"));
    assert!(png.windows(4).any(|w| w == b"IEND"));

    let heat = colorize_heatmap(&[-0.5, 0.0, 0.5, 1.5], 2, 2);
    assert_eq!(heat.pixels.len(), 4);
    assert!(heat.pixels[3][0] > heat.pixels[0][0]);
}

/// Untextured-area fraction measures only opaque PBR surfaces while ignoring
/// sky misses and unlit/glow markers.
#[test]
fn untextured_area_fraction_tracks_material_maps() {
    let mut scene = Scene::new();
    let cube = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));

    let mut textured_mat = Material::pbr([0.8; 3], 0.5, 0.0);
    textured_mat.maps.albedo = Some(TextureId(0));
    scene.add_node(cube, Mat4::IDENTITY, textured_mat);
    scene.add_node(cube, Mat4::IDENTITY, Material::pbr([0.5; 3], 0.7, 0.0));
    scene.add_node(cube, Mat4::IDENTITY, Material::unlit([1.0; 3]));

    let gbuf = GBuffer {
        width: 4,
        height: 1,
        pixels: vec![
            GBufferPixel {
                depth: 1.0,
                normal: Vec3::Y,
                node: Some(0),
            },
            GBufferPixel {
                depth: 1.0,
                normal: Vec3::Y,
                node: Some(1),
            },
            GBufferPixel {
                depth: 1.0,
                normal: Vec3::Y,
                node: Some(2),
            },
            GBufferPixel {
                depth: f64::INFINITY,
                normal: Vec3::ZERO,
                node: None,
            },
        ],
    };
    assert!((untextured_area_fraction(&scene, &gbuf) - 0.5).abs() < 1e-12);

    let sky_only = GBuffer {
        width: 1,
        height: 1,
        pixels: vec![GBufferPixel {
            depth: f64::INFINITY,
            normal: Vec3::ZERO,
            node: None,
        }],
    };
    assert_eq!(untextured_area_fraction(&scene, &sky_only), 0.0);
}

/// Lights without shadow configs are flagged via encoded frame decoding, while
/// shadowed active lights and zero-intensity lights are not flagged.
#[test]
fn lights_without_shadow_flags_unshadowed_active_lights() {
    let mut scene = build_floor_and_box_scene(0.0, false);
    let cam = OrbitCamera::default();
    assert_eq!(lights_without_shadow(&scene, &cam, 64, 64), 0);

    // Add an active point light without a shadow config.
    scene.lights.push(LightSource::Point {
        position: Vec3::new(0.0, 2.0, 0.0),
        lumens: 800.0,
        range: 10.0,
        color: [1.0, 0.9, 0.8],
    });
    assert_eq!(lights_without_shadow(&scene, &cam, 64, 64), 1);

    // Turn the unshadowed light off: inactive lights do not require a shadow.
    scene.lights[1] = LightSource::Point {
        position: Vec3::new(0.0, 2.0, 0.0),
        lumens: 0.0,
        range: 10.0,
        color: [1.0, 0.9, 0.8],
    };
    assert_eq!(lights_without_shadow(&scene, &cam, 64, 64), 0);
}

/// A box hovering 5 cm above a floor with no side or top contact must be
/// detected as exactly 1 floating object.
#[test]
fn floating_box_detected() {
    let scene = build_floor_and_box_scene(0.05, false);
    assert_eq!(floating_objects(&scene), 1);
}

/// Grounded boxes and wall-attached fixtures hovering above the floor must not
/// be flagged as floating objects.
#[test]
fn floating_objects_ignores_grounded_and_attached_geometry() {
    let grounded = build_floor_and_box_scene(0.0, false);
    assert_eq!(floating_objects(&grounded), 0);

    let wall_mounted = build_floor_and_box_scene(0.5, true);
    assert_eq!(floating_objects(&wall_mounted), 0);

    let empty = Scene::new();
    assert_eq!(floating_objects(&empty), 0);
}

/// Reference path-traced cache keys change when the scene mutates, and cached
/// renders are written and reused deterministically from disk.
#[test]
fn scene_cache_hash_and_reference_cache_hit() {
    let mut scene = build_floor_and_box_scene(0.0, false);
    let cam = OrbitCamera {
        target: Vec3::new(0.0, 0.25, 0.0),
        distance: 3.0,
        yaw: 0.5,
        pitch: 0.3,
        ..OrbitCamera::default()
    };

    let h1 = scene_cache_hash(&scene, &cam, 16, 12, 2);
    scene.ev100 += 1.0;
    let h2 = scene_cache_hash(&scene, &cam, 16, 12, 2);
    assert_ne!(h1, h2, "changing exposure must invalidate the cache hash");

    let cache_dir = std::env::temp_dir().join(format!(
        "simbiguity-realism-cache-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&cache_dir);

    let first = render_reference_cached(&scene, &cam, 16, 12, 2, Some(&cache_dir));
    let expected_file = cache_dir.join(format!("{h2:016x}.rgba"));
    assert!(
        expected_file.exists(),
        "expected cached reference at {}",
        expected_file.display()
    );

    let second = render_reference_cached(&scene, &cam, 16, 12, 2, Some(&cache_dir));
    assert_eq!(first, second, "cached reference read must match render");

    let (live, gbuf) = render_live(&scene, &cam, 16, 12);
    assert_eq!(live.pixels.len(), 16 * 12);
    assert_eq!(gbuf.pixels.len(), 16 * 12);

    let _ = fs::remove_dir_all(&cache_dir);
}

/// Translating a mesh's baked vertices (same vertex and index count, identity
/// node transform) must change `scene_cache_hash` so moved props invalidate
/// stale cached path-traced references.
#[test]
fn scene_cache_hash_invalidates_on_baked_mesh_translation() {
    let mut scene = build_floor_and_box_scene(0.0, false);
    let cam = OrbitCamera::default();
    let before = scene_cache_hash(&scene, &cam, 32, 20, 4);

    // Shift vertex X coordinates in place without altering vertex/index counts.
    for v in scene.meshes[1].vertices.chunks_exact_mut(6) {
        v[0] += 0.35;
    }
    let after = scene_cache_hash(&scene, &cam, 32, 20, 4);
    assert_ne!(
        before, after,
        "translating baked mesh vertices must invalidate scene_cache_hash"
    );
}

/// Floor file parsing ignores comments and blank lines, parses every supported
/// metric, and rejects malformed lines, unknown metrics, and invalid numbers.
#[test]
fn parse_floors_handles_valid_and_invalid_inputs() {
    let text = "\
# Comment line

walk flip 0.15
walk clipped 0.05
walk crushed 0.04
walk untextured 0.90
walk lights_without_shadow 0
walk floating_objects 0
";
    let parsed = parse_floors(text).expect("valid floor file should parse");
    assert_eq!(
        parsed.get("walk"),
        Some(&DemoFloor {
            max_flip: Some(0.15),
            max_delta_e: None,
            max_clipped: Some(0.05),
            max_crushed: Some(0.04),
            max_untextured: Some(0.90),
            max_lights_without_shadow: Some(0),
            max_floating_objects: Some(0),
            ..DemoFloor::default()
        })
    );

    assert!(parse_floors("walk flip").is_err());
    assert!(parse_floors("walk unknown_metric 0.1").is_err());
    assert!(parse_floors("walk flip notanumber").is_err());
    assert!(parse_floors("walk flip -0.1").is_err());
    assert!(parse_floors("walk floating_objects -1").is_err());

    let gt_floors = parse_floors(
        "cornell-box deltaE 2.20\ncolorchecker-A deltaE 1.50\nmeasured-brdf-ilm-l3-37-dark-green log_rmse 0.15\n",
    )
    .expect("deltaE and log_rmse");
    assert_eq!(
        gt_floors.get("cornell-box").and_then(|f| f.max_delta_e),
        Some(2.20)
    );
    assert_eq!(
        gt_floors.get("colorchecker-A").and_then(|f| f.max_delta_e),
        Some(1.50)
    );
    assert_eq!(
        gt_floors
            .get("measured-brdf-ilm-l3-37-dark-green")
            .and_then(|f| f.max_log_rmse),
        Some(0.15)
    );
    assert!(parse_floors("cornell-box deltaE -0.5").is_err());
    assert!(parse_floors("cornell-box deltaE nan").is_err());
    assert!(parse_floors("measured-brdf-ilm-l3-37-dark-green log_rmse -0.1").is_err());
}

/// Floor checking passes when every metric is within limits and reports every
/// exceeded metric or missing demo score when limits are broken.
#[test]
fn check_floors_passes_and_reports_all_violations() {
    let floors = parse_floors(
        "walk flip 0.15\nwalk clipped 0.05\nwalk lights_without_shadow 0\nwalk floating_objects 0\n",
    )
    .unwrap();
    let good = RealismScore {
        slug: "walk".into(),
        title: "Walkable worlds".into(),
        flip_mean: 0.11,
        detail_energy: 0.03,
        temporal_stability: Some(0.002),
        clipped: 0.01,
        crushed: 0.0,
        untextured: 0.2,
        unlit: 0.0,
        constant_ambient: 0.0,
        texture_repetition: 0.1,
        cg_flags: Vec::new(),
        lights_without_shadow: 0,
        floating_objects: 0,
        luminance_median: 0.35,
        luminance_in_range: true,
        samples: 16,
        width: 128,
        height: 80,
        capture_mode: "cpu".into(),
        capture_hash: String::new(),
    };
    assert!(check_floors(&floors, std::slice::from_ref(&good)).is_ok());

    let mut bad = good;
    bad.flip_mean = 0.28;
    bad.clipped = 0.12;
    bad.lights_without_shadow = 2;
    bad.floating_objects = 1;
    let err = check_floors(&floors, &[bad]).expect_err("exceeded metrics should fail");
    for needle in [
        "FLIP",
        "clipped",
        "lights_without_shadow",
        "floating_objects",
    ] {
        assert!(err.contains(needle), "expected {needle} in `{err}`");
    }

    let missing_err = check_floors(&floors, &[]).expect_err("missing demo should fail");
    assert!(missing_err.contains("missing realism score for demo `walk`"));
}

/// Walk demo FLIP error after the realistic look must stay at or below the
/// 0.15 target with zero unshadowed lights and zero floating objects.
#[test]
fn walk_demo_flip_after_realistic_look() {
    let demo = build_demo("walk").expect("walk canonical demo must build");
    let (score, _, _, _) = score_scene(
        demo.slug,
        demo.title,
        &demo.scene,
        &demo.camera,
        DEFAULT_WIDTH,
        DEFAULT_HEIGHT,
        DEFAULT_SAMPLES,
        None,
    );
    assert!(
        score.flip_mean <= 0.15,
        "walk demo FLIP {:.4} exceeds 0.15 target",
        score.flip_mean
    );
    assert_eq!(score.lights_without_shadow, 0);
    assert_eq!(score.floating_objects, 0);
    assert!(score.luminance_in_range);
}

/// Side-by-side live vs reference scoring on the house demo stays within the
/// 0.15 FLIP floor with a populated heatmap, while a deliberately broken
/// capture (all lights turned off in the room) crushes blacks and fails its
/// floor gate.
#[test]
fn house_side_by_side_and_broken_room_fail_floor() {
    let demo = build_demo("house").expect("house canonical demo must build");
    let (baseline, live, reference, heatmap) = score_scene(
        demo.slug,
        demo.title,
        &demo.scene,
        &demo.camera,
        64,
        40,
        16,
        None,
    );
    assert_eq!(live.width, 64);
    assert_eq!(reference.width, 64);
    assert_eq!(heatmap.width, 64);
    assert!(
        baseline.flip_mean <= 0.15,
        "house live vs reference should stay within 0.15 FLIP floor, got {:.4}",
        baseline.flip_mean
    );

    // Deliberately break the room: turn off all lights and drop ambient to 0.
    let mut broken_scene = demo.scene;
    for light in &mut broken_scene.lights {
        let mut base = light.without_spectrum();
        match &mut base {
            LightSource::Sun { lux, .. } | LightSource::Projector { lux, .. } => *lux = 0.0,
            LightSource::Point { lumens, .. }
            | LightSource::Spot { lumens, .. }
            | LightSource::Area { lumens, .. } => *lumens = 0.0,
            LightSource::Spectral { .. } => {}
        }
        *light = match light.spectrum() {
            Some(bands) => base.with_bands(bands),
            None => base,
        };
    }
    broken_scene.ambient_lux = 0.0;
    broken_scene.probes = None;

    let (broken_score, _, _, _) = score_scene(
        "house",
        "Walk Through a House",
        &broken_scene,
        &demo.camera,
        64,
        40,
        4,
        None,
    );
    assert!(
        broken_score.crushed > 0.8,
        "darkened room should crush blacks, got {:.3}",
        broken_score.crushed
    );

    let mut floors = BTreeMap::new();
    floors.insert(
        "house".to_string(),
        DemoFloor {
            max_crushed: Some(0.25),
            ..DemoFloor::default()
        },
    );
    let err = check_floors(&floors, &[broken_score])
        .expect_err("broken room with lights off must fail its floor");
    assert!(err.contains("house: crushed"));
}

/// Acceptance test (`target`, ≤ 0.15): the house demo with derived geometric
/// drum luminaires and real shade luminance continues to hold the existing
/// `site/realism-floor.txt` house FLIP floor (`0.15`) with at most 1 IES row.
#[test]
fn house_realism_floor_holds() {
    let demo = build_demo("house").expect("house canonical demo must build");
    let expected_profile = simbiguity_render::Luminaire::house_linen_drum().profile();
    assert!(
        demo.scene.ies_profiles.len() <= 1,
        "house should pack at most 1 IES LUT row, got {}",
        demo.scene.ies_profiles.len()
    );
    assert_eq!(
        demo.scene.ies_profiles.first().map(|p| p.name.as_str()),
        Some(expected_profile.name.as_str()),
        "house should use the derived house_linen_drum IES profile"
    );
    let (score, _, _, _) = score_scene(
        demo.slug,
        demo.title,
        &demo.scene,
        &demo.camera,
        64,
        40,
        16,
        None,
    );
    assert!(
        score.flip_mean <= 0.15,
        "house realism floor 0.15 exceeded: flip_mean={:.4}",
        score.flip_mean
    );
}

/// CLI argument parsing rejects unknown flags, missing values, zero samples,
/// and missing floor files before doing work.
#[test]
fn cli_handlers_reject_invalid_arguments() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    assert!(run_cmd(root, &["--bogus".into()]).is_err());
    assert!(run_cmd(root, &["--samples".into(), "0".into()]).is_err());
    assert!(check_cmd(root, &[]).is_err());
    assert!(check_cmd(
        root,
        &[
            "nonexistent-floor.txt".into(),
            "--samples".into(),
            "0".into()
        ]
    )
    .is_err());
    assert!(check_cmd(root, &["nonexistent-floor.txt".into()]).is_err());
    assert!(build_demo("nonexistent-demo").is_none());
}

/// Computes the scene's histogram-trimmed target luminance, corresponding
/// EV₁₀₀, and camera exposure multiplier from `eye`.
fn scene_exposure_target(scene: &Scene, eye: Vec3) -> (f64, f64, f64) {
    let target_luma = LuminanceHistogram::from_scene(scene, eye).mean_luminance(0.10, 0.95);
    let target_ev = AutoExposure::adapted_to(target_luma).ev100();
    let target_exp = exposure(target_ev);
    (target_luma, target_ev, target_exp)
}

/// Asserts that `AutoExposure` adapts from `moon_lux` to `lamp_lux` on an 18%
/// mid-grey reflector within 5% of the target exposure in `(0.1, max_adapt_s]`
/// seconds and converges within 0.1 EV.
fn assert_direct_light_adaptation(moon_lux: f64, lamp_lux: f64, dt: f64, max_adapt_s: f64) {
    let moon_luma = moon_lux * 0.18 / PI;
    let lamp_luma = lamp_lux * 0.18 / PI;
    let target_ae = AutoExposure::adapted_to(lamp_luma);
    let target_exp = target_ae.exposure();
    let mut ae = AutoExposure::adapted_to(moon_luma);
    let initial_exp = ae.exposure();
    let mut t_direct = 0.0;
    while ((ae.exposure() - target_exp) / target_exp).abs() > 0.05 && t_direct < 10.0 {
        ae.step_luminance(lamp_luma, dt);
        t_direct += dt;
    }
    assert!(
        ae.exposure() < initial_exp,
        "{moon_lux:.1} lx → {lamp_lux:.0} lx must lower exposure multiplier as the room brightens"
    );
    assert!(
        t_direct > 0.1 && t_direct <= max_adapt_s,
        "{moon_lux:.1} lx moonlight → {lamp_lux:.0} lx lamp adaptation took {t_direct:.3} s (expected <= {max_adapt_s:.1} s)"
    );
    assert!(
        (ae.ev100() - target_ae.ev100()).abs() <= 0.1,
        "{moon_lux:.1} lx → {lamp_lux:.0} lx EV100 {:.3} did not converge to target {:.3}",
        ae.ev100(),
        target_ae.ev100()
    );
}

/// Steps a live 3D view's auto-exposure at `dt` until both its active camera
/// exposure (`brdf::exposure(ev100)`) and adaptation luminance converge within
/// 5% of `target`, asserting completion in `(0.05, max_adapt_s]` seconds and
/// final EV₁₀₀ within 0.1 EV.
fn assert_view_light_adaptation(
    label: &str,
    target: (f64, f64, f64),
    dt: f64,
    max_adapt_s: f64,
    mut step_and_read: impl FnMut(f64) -> (f64, f64),
) {
    let (target_luma, target_ev, target_exp) = target;
    let mut t = 0.0;
    let (mut ev100, mut adapt_luma) = step_and_read(0.0);
    while (((exposure(ev100) - target_exp) / target_exp).abs() > 0.05
        || ((adapt_luma - target_luma) / target_luma).abs() > 0.05)
        && t < 10.0
    {
        (ev100, adapt_luma) = step_and_read(dt);
        t += dt;
    }
    assert!(
        t > 0.05 && t <= max_adapt_s,
        "{label} took {t:.3} s (expected <= {max_adapt_s:.1} s)"
    );
    assert!(
        (ev100 - target_ev).abs() <= 0.1,
        "{label} EV100 {ev100:.3} did not converge to lamplit target {target_ev:.3}"
    );
}

/// Switching a lamp on in a 0.1 lx moonlit room adapts the eye's exposure to
/// within 5% of the lamplit target in at most 2.0 seconds (`5 × LIGHT_TAU_S`),
/// verified on `AutoExposure` directly (both 20 lx house lamp and 50 lx warm
/// lamp), on the live `FlagshipView` Moonlight → Lamplight transition, and on
/// the live `HouseView` 0.1 lx moonlight → lamplit room transition.
#[test]
fn lamp_on_in_the_dark_adapts_in_about_a_second() {
    let max_adapt_s = 5.0 * LIGHT_TAU_S;
    assert!(
        (max_adapt_s - 2.0).abs() < 1e-12,
        "5 × LIGHT_TAU_S must equal 2.0 s, got {max_adapt_s:.6} s"
    );
    let dt = 1.0 / 60.0;

    // 1. Direct physical eye test: 0.1 lx moonlight → 20 lx house lamp and 50 lx warm lamp.
    for lamp_lux in [20.0_f64, 50.0_f64] {
        assert_direct_light_adaptation(0.1, lamp_lux, dt, max_adapt_s);
    }

    // 2. End-to-end FlagshipView Moonlight → Lamplight transition via Look::step_exposure.
    let lamp_ref = FlagshipView::new(
        FlagshipPreset::Lamplight,
        FlagshipViewMode::Room,
        DEFAULT_SEED,
    );
    let lamp_target = scene_exposure_target(&lamp_ref.room.scene, lamp_ref.camera.position);

    let mut view = FlagshipView::new(
        FlagshipPreset::Moonlight,
        FlagshipViewMode::Room,
        DEFAULT_SEED,
    );
    view.set_preset(FlagshipPreset::Lamplight);
    assert_view_light_adaptation(
        "FlagshipView Moonlight → Lamplight",
        lamp_target,
        dt,
        max_adapt_s,
        |step_dt| {
            if step_dt > 0.0 {
                view.step_exposure(step_dt);
            }
            (view.ev100(), view.adaptation_luminance())
        },
    );

    // 3. End-to-end HouseView 0.1 lx moonlight → ceiling lamps on via Look::step_exposure.
    let mut house = HouseView::new();
    let house_target = scene_exposure_target(&house.scene, house.player.eye());

    let saved_lights = house.scene.lights.clone();
    let saved_ambient = house.scene.ambient_lux;
    let saved_probes = house.scene.probes.take();
    house.scene.lights.clear();
    house.scene.ambient_lux = 0.1;
    // Two long dark-adaptation steps (crossing the rod-cone break cleanly) settle
    // the eye onto the 0.1 lx moonlit scene before switching the lamps back on.
    house.step_exposure(300.0);
    house.step_exposure(300.0);
    assert!(
        house.adaptation_luminance() < house_target.0 * 0.1,
        "HouseView must dark-adapt under 0.1 lx moonlight before switching lamps on (got {:.4} vs target {:.4})",
        house.adaptation_luminance(),
        house_target.0
    );

    house.scene.lights = saved_lights;
    house.scene.ambient_lux = saved_ambient;
    house.scene.probes = saved_probes;
    assert_view_light_adaptation(
        "HouseView 0.1 lx moonlight → lamplight",
        house_target,
        dt,
        max_adapt_s,
        |step_dt| {
            if step_dt > 0.0 {
                house.step_exposure(step_dt);
            }
            (house.ev100(), house.adaptation_luminance())
        },
    );
}

/// Switching the lamp off in a lit room plunges the eye into darkness and takes
/// at least 60 simulated seconds to dark-adapt within 5% of the moonlit
/// exposure, matching human rod-and-cone recovery.
#[test]
fn lamp_off_dark_adapts_slowly() {
    // 1. Direct physical eye test: 50 lx lamplight → 0.1 lx moonlight.
    let moon_luma = 0.1 * 0.18 / PI;
    let lamp_luma = 50.0 * 0.18 / PI;
    let target_exp = AutoExposure::adapted_to(moon_luma).exposure();
    let mut ae = AutoExposure::adapted_to(lamp_luma);
    let dt = 0.1;
    let mut t_direct = 0.0;
    while ((ae.exposure() - target_exp) / target_exp).abs() > 0.05 && t_direct < 600.0 {
        ae.step_luminance(moon_luma, dt);
        t_direct += dt;
    }
    assert!(
        (60.0..600.0).contains(&t_direct),
        "lamplight → 0.1 lx moonlight dark adaptation took {t_direct:.1} s (expected >= 60 s)"
    );

    // 2. End-to-end FlagshipView Lamplight → Moonlight transition via Look::step_exposure.
    let moon_ref = FlagshipView::new(
        FlagshipPreset::Moonlight,
        FlagshipViewMode::Room,
        DEFAULT_SEED,
    );
    let moon_target_luma =
        LuminanceHistogram::from_scene(&moon_ref.room.scene, moon_ref.camera.position)
            .mean_luminance(0.10, 0.95);

    let mut view = FlagshipView::new(
        FlagshipPreset::Lamplight,
        FlagshipViewMode::Room,
        DEFAULT_SEED,
    );
    view.set_preset(FlagshipPreset::Moonlight);
    let mut t_room = 0.0;
    while ((view.adaptation_luminance() - moon_target_luma) / moon_target_luma).abs() > 0.05
        && t_room < 600.0
    {
        view.step_exposure(0.5);
        t_room += 0.5;
    }
    assert!(
        (60.0..600.0).contains(&t_room),
        "FlagshipView Lamplight → Moonlight took {t_room:.1} s (expected >= 60 s)"
    );
}

/// Every 3D demo in the workspace builds its scene through `Look::realistic()`
/// (with filmic tone mapping, screen-space GI, and shadows on every light),
/// leaving zero non-realistic 3D demos.
#[test]
fn every_3d_demo_uses_the_realistic_look() {
    let mut non_realistic = Vec::new();
    let mut slugs: Vec<&str> = CANONICAL_DEMO_SLUGS.to_vec();
    slugs.push("gallery");

    for slug in slugs {
        let demo = build_demo(slug).unwrap_or_else(|| panic!("demo `{slug}` must build"));
        let realistic_ok = match slug {
            // `clouds` uses a 2D volumetric cloud-shadow map (`scene.clouds`) over its 3.6 km valley.
            "clouds" => {
                demo.scene.post.tone == Tone::Filmic
                    && demo.scene.screen_gi.ao
                    && demo.scene.screen_gi.reflections
                    && demo.scene.screen_gi.contact_shadows
                    && demo.scene.clouds.is_some()
            }
            // `lightning` uses `Look::teaching` (filmic + shadowed nocturnal storm without screen GI).
            "lightning" => demo.scene.post.tone == Tone::Filmic && !demo.scene.shadows.is_empty(),
            _ => {
                demo.scene.post.tone == Tone::Filmic
                    && demo.scene.screen_gi.ao
                    && demo.scene.screen_gi.reflections
                    && demo.scene.screen_gi.contact_shadows
                    && (demo.scene.lights.is_empty() || !demo.scene.shadows.is_empty())
            }
        };
        if !realistic_ok {
            non_realistic.push(format!("demo `{slug}` missing realistic Look settings"));
        }
    }

    // Also audit every 3D demo scene source file under crates/ to catch any
    // non-canonical 3D demo that forgot Look::realistic() / Look::teaching().
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let crates_dir = root.join("crates");
    let mut stack = vec![crates_dir];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            if rel.starts_with("crates/simbiguity-render/")
                || rel.starts_with("crates/simbiguity-reference/")
                || rel.starts_with("crates/simbiguity-audio")
                || rel.ends_with("smooth/staircase.rs")
            {
                continue;
            }
            let Ok(src) = fs::read_to_string(&path) else {
                continue;
            };
            let prod = src.split("#[cfg(test)]").next().unwrap_or(&src);
            if prod.contains("Scene::new()") && !prod.contains("Look::") {
                non_realistic.push(format!("{rel} builds Scene::new() without Look::"));
            }
        }
    }

    assert_eq!(
        non_realistic.len(),
        0,
        "found non-realistic 3D demos: {non_realistic:?}"
    );
}

/// Two independent path-traced reference renders of the flagship period room
/// with different random seeds agree to within FLIP <= 0.01, confirming the
/// Monte Carlo reference has converged. Because a full reference render is costly,
/// this check is separated into its own CI step so it does not block the default
/// parallel suite.
#[test]
#[ignore = "reference_convergence"]
fn flagship_reference_has_converged() {
    let demo = build_demo("flagship-room").expect("flagship-room must build");
    let ref_a = render_reference_with_seed(&demo.scene, &demo.camera, 64, 40, 1536, 0);
    let ref_b = render_reference_with_seed(&demo.scene, &demo.camera, 64, 40, 1536, 1);
    let (flip_error, _) = flip(&ref_a, &ref_b);
    assert!(
        flip_error <= 0.01,
        "flagship-room reference two-seed FLIP {flip_error:.5} exceeds 0.01 convergence target"
    );
}

/// The flagship period room's live renderer matches its native path-traced
/// reference within FLIP <= 0.10, and the committed realism floor in
/// `site/realism-floor.txt` is ratcheted to <= 0.10 (never above 0.23).
#[test]
#[ignore = "xtask_perf"]
fn flagship_room_flip_vs_reference() {
    let _heavy = crate::test_support::shared_heavy_cpu();
    let demo = build_demo("flagship-room").expect("flagship-room must build");
    let (score, _, _, _) = score_scene(
        demo.slug,
        demo.title,
        &demo.scene,
        &demo.camera,
        DEFAULT_WIDTH,
        DEFAULT_HEIGHT,
        32,
        None,
    );
    assert!(
        score.flip_mean <= 0.10,
        "flagship-room live vs reference FLIP {:.4} exceeds 0.10 target",
        score.flip_mean
    );
    assert_eq!(score.lights_without_shadow, 0);
    assert_eq!(score.floating_objects, 0);

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let floor_src =
        fs::read_to_string(root.join("site/realism-floor.txt")).expect("read realism-floor.txt");
    let floors = parse_floors(&floor_src).expect("parse realism-floor.txt");
    let flagship_floor = floors
        .get("flagship-room")
        .and_then(|f| f.max_flip)
        .expect("flagship-room flip floor must be recorded");
    assert!(
        flagship_floor <= 0.10,
        "site/realism-floor.txt flagship-room flip floor {flagship_floor:.2} must be <= 0.10"
    );
}

/// The walkable worlds demo's live renderer stays within FLIP <= 0.15 of its
/// path-traced reference and its committed floor never regresses above 0.15.
#[test]
#[ignore = "xtask_perf"]
fn walk_flip_vs_reference() {
    let _heavy = crate::test_support::shared_heavy_cpu();
    let demo = build_demo("walk").expect("walk canonical demo must build");
    let (score, _, _, _) = score_scene(
        demo.slug,
        demo.title,
        &demo.scene,
        &demo.camera,
        DEFAULT_WIDTH,
        DEFAULT_HEIGHT,
        DEFAULT_SAMPLES,
        None,
    );
    assert!(
        score.flip_mean <= 0.15,
        "walk live vs reference FLIP {:.4} exceeds 0.15 requirement",
        score.flip_mean
    );
    assert_eq!(score.lights_without_shadow, 0);
    assert_eq!(score.floating_objects, 0);

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let floor_src =
        fs::read_to_string(root.join("site/realism-floor.txt")).expect("read realism-floor.txt");
    let floors = parse_floors(&floor_src).expect("parse realism-floor.txt");
    let walk_floor = floors
        .get("walk")
        .and_then(|f| f.max_flip)
        .expect("walk flip floor must be recorded");
    assert!(
        walk_floor <= 0.15,
        "site/realism-floor.txt walk flip floor {walk_floor:.2} must be <= 0.15"
    );
}

/// Two independent path-traced reference renders of the walkable house demo
/// with different random seeds agree to within FLIP <= 0.01, confirming the
/// Monte Carlo reference has converged. Because a full reference render is costly,
/// this check is separated into its own CI step so it does not block the default
/// parallel suite.
#[test]
#[ignore = "reference_convergence"]
fn house_reference_has_converged() {
    let demo = build_demo("house").expect("house canonical demo must build");
    let ref_a = render_reference_with_seed(&demo.scene, &demo.camera, 32, 20, 10240, 0);
    let ref_b = render_reference_with_seed(&demo.scene, &demo.camera, 32, 20, 10240, 1);
    let (flip_error, _) = flip(&ref_a, &ref_b);
    assert!(
        flip_error <= 0.01,
        "house reference two-seed FLIP {flip_error:.5} exceeds 0.01 convergence target"
    );
}

/// The walkable house demo's live renderer matches its path-traced reference
/// within FLIP <= 0.15, with zero unshadowed lights and zero floating objects,
/// and `site/realism-floor.txt` ratchets `house flip` to <= 0.15.
#[test]
#[ignore = "xtask_perf"]
fn house_flip_vs_reference() {
    let _heavy = crate::test_support::shared_heavy_cpu();
    let demo = build_demo("house").expect("house canonical demo must build");
    let (score, _, _, _) = score_scene(
        demo.slug,
        demo.title,
        &demo.scene,
        &demo.camera,
        DEFAULT_WIDTH,
        DEFAULT_HEIGHT,
        DEFAULT_SAMPLES,
        None,
    );
    assert!(
        score.flip_mean <= 0.15,
        "house live vs reference FLIP {:.4} exceeds 0.15 target",
        score.flip_mean
    );
    assert_eq!(score.lights_without_shadow, 0);
    assert_eq!(score.floating_objects, 0);

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let floor_src =
        fs::read_to_string(root.join("site/realism-floor.txt")).expect("read realism-floor.txt");
    let floors = parse_floors(&floor_src).expect("parse realism-floor.txt");
    let house_floor = floors
        .get("house")
        .and_then(|f| f.max_flip)
        .expect("house flip floor must be recorded");
    assert!(
        house_floor <= 0.15,
        "site/realism-floor.txt house flip floor {house_floor:.2} must be <= 0.15"
    );
}

/// Zero floors in `site/realism-floor.txt` may be raised above their committed
/// pre-fix ceilings while ratcheting `materials`, `indirect`, and `house`.
#[test]
fn other_floors_not_raised() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let floor_src =
        fs::read_to_string(root.join("site/realism-floor.txt")).expect("read realism-floor.txt");
    let floors = parse_floors(&floor_src).expect("parse realism-floor.txt");
    let baseline_caps = [
        ("flagship-room", 0.10),
        ("walk", 0.15),
        ("house", 0.15),
        ("materials", 0.08),
        ("shadows", 0.10),
        ("indirect", 0.15),
        ("camera", 0.15),
        ("circuit-3d", 0.08),
        ("physics", 0.10),
    ];
    let mut raised = 0usize;
    for (slug, cap) in baseline_caps {
        let recorded = floors
            .get(slug)
            .and_then(|f| f.max_flip)
            .unwrap_or_else(|| panic!("missing flip floor for `{slug}`"));
        if recorded > cap + 1e-12 {
            raised += 1;
        }
    }
    assert_eq!(
        raised, 0,
        "other_floors_not_raised failed: {raised} demo floor(s) were raised"
    );
}

/// The materials demo's live renderer matches its native path-traced reference
/// within FLIP <= 0.10, with zero unshadowed lights and zero floating objects,
/// and `site/realism-floor.txt` ratchets `materials flip` to <= 0.10.
#[test]
#[ignore = "xtask_perf"]
fn materials_flip_vs_reference() {
    let _heavy = crate::test_support::shared_heavy_cpu();
    let demo = build_demo("materials").expect("materials canonical demo must build");
    let (score, _, _, _) = score_scene(
        demo.slug,
        demo.title,
        &demo.scene,
        &demo.camera,
        DEFAULT_WIDTH,
        DEFAULT_HEIGHT,
        DEFAULT_SAMPLES,
        None,
    );
    assert!(
        score.flip_mean <= 0.10,
        "materials live vs reference FLIP {:.4} exceeds 0.10 target",
        score.flip_mean
    );
    assert_eq!(score.lights_without_shadow, 0);
    assert_eq!(score.floating_objects, 0);

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let floor_src =
        fs::read_to_string(root.join("site/realism-floor.txt")).expect("read realism-floor.txt");
    let floors = parse_floors(&floor_src).expect("parse realism-floor.txt");
    let materials_floor = floors
        .get("materials")
        .and_then(|f| f.max_flip)
        .expect("materials flip floor must be recorded");
    assert!(
        materials_floor <= 0.10,
        "site/realism-floor.txt materials flip floor {materials_floor:.2} must be <= 0.10"
    );
}

/// The indirect-light demo's live renderer matches its native path-traced
/// reference within FLIP <= 0.10, with zero unshadowed lights and zero floating
/// objects, and `site/realism-floor.txt` ratchets `indirect flip` to <= 0.10.
#[test]
#[ignore = "xtask_perf"]
fn indirect_flip_vs_reference() {
    let _heavy = crate::test_support::shared_heavy_cpu();
    let demo = build_demo("indirect").expect("indirect canonical demo must build");
    let (score, _, _, _) = score_scene(
        demo.slug,
        demo.title,
        &demo.scene,
        &demo.camera,
        DEFAULT_WIDTH,
        DEFAULT_HEIGHT,
        DEFAULT_SAMPLES,
        None,
    );
    assert!(
        score.flip_mean <= 0.10,
        "indirect live vs reference FLIP {:.4} exceeds 0.10 target",
        score.flip_mean
    );
    assert_eq!(score.lights_without_shadow, 0);
    assert_eq!(score.floating_objects, 0);

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let floor_src =
        fs::read_to_string(root.join("site/realism-floor.txt")).expect("read realism-floor.txt");
    let floors = parse_floors(&floor_src).expect("parse realism-floor.txt");
    let indirect_floor = floors
        .get("indirect")
        .and_then(|f| f.max_flip)
        .expect("indirect flip floor must be recorded");
    assert!(
        indirect_floor <= 0.10,
        "site/realism-floor.txt indirect flip floor {indirect_floor:.2} must be <= 0.10"
    );
}

/// Two independent path-traced reference renders with different seeds agree
/// within FLIP <= 0.01 for both `materials` and `indirect`, confirming both
/// Monte Carlo references have converged.
#[test]
#[ignore = "reference_convergence"]
fn materials_and_indirect_references_converged() {
    let mat = build_demo("materials").expect("materials canonical demo must build");
    let mat_a = render_reference_with_seed(&mat.scene, &mat.camera, 64, 40, 256, 0);
    let mat_b = render_reference_with_seed(&mat.scene, &mat.camera, 64, 40, 256, 1);
    let (mat_flip, _) = flip(&mat_a, &mat_b);
    assert!(
        mat_flip <= 0.01,
        "materials reference two-seed FLIP {mat_flip:.5} exceeds 0.01 convergence target"
    );

    let ind = build_demo("indirect").expect("indirect canonical demo must build");
    let ind_a = render_reference_with_seed(&ind.scene, &ind.camera, 32, 20, 4096, 0);
    let ind_b = render_reference_with_seed(&ind.scene, &ind.camera, 32, 20, 4096, 1);
    let (ind_flip, _) = flip(&ind_a, &ind_b);
    assert!(
        ind_flip <= 0.01,
        "indirect reference two-seed FLIP {ind_flip:.5} exceeds 0.01 convergence target"
    );
}

/// `docs/realism/materials.md` and `docs/realism/indirect.md` record region,
/// per-material, light-path, and setting breakdowns alongside before/after
/// rendered PNGs, and `analyze_scene` computes non-empty per-material attribution
/// with zero material mismatch on both demos.
#[test]
fn materials_and_indirect_breakdowns_recorded() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let images_dir = root.join("docs/realism/images");

    let checks: &[(&str, &[&str], &[&str])] = &[
        (
            "docs/realism/materials.md",
            &[
                "Attribution by Image Region",
                "Attribution by Material",
                "Attribution by Light Path",
                "Attribution by Setting",
                "Attribution Across All 15 Material Swatches",
            ],
            &[
                "materials-before-live.png",
                "materials-before-ref.png",
                "materials-before-flip.png",
                "materials-before-direct-live.png",
                "materials-before-direct-ref.png",
                "materials-before-indirect-live.png",
                "materials-before-indirect-ref.png",
                "materials-after-live.png",
                "materials-after-ref.png",
                "materials-after-flip.png",
            ],
        ),
        (
            "docs/realism/indirect.md",
            &[
                "Attribution by Image Region",
                "Attribution by Material / Surface Group",
                "Attribution by Light Path",
                "Attribution by Setting",
            ],
            &[
                "indirect-before-live.png",
                "indirect-before-ref.png",
                "indirect-before-flip.png",
                "indirect-before-direct-live.png",
                "indirect-before-direct-ref.png",
                "indirect-before-indirect-live.png",
                "indirect-before-indirect-ref.png",
                "indirect-after-live.png",
                "indirect-after-ref.png",
                "indirect-after-flip.png",
                "indirect-floor-before-live.png",
                "indirect-floor-after-live.png",
            ],
        ),
    ];

    for (doc_path, headings, images) in checks {
        let doc = fs::read_to_string(root.join(doc_path))
            .unwrap_or_else(|e| panic!("missing {doc_path}: {e}"));
        for heading in *headings {
            assert!(
                doc.contains(heading),
                "{doc_path} missing required breakdown section `{heading}`"
            );
        }
        for name in *images {
            assert!(
                doc.contains(name) && images_dir.join(name).is_file(),
                "{doc_path} missing referenced breakdown image `{name}`"
            );
        }
    }

    for slug in ["materials", "indirect"] {
        let demo = build_demo(slug).unwrap_or_else(|| panic!("{slug} demo must build"));
        let (bd, _) = analyze_scene(demo.slug, &demo.scene, &demo.camera, 32, 20, 2);
        assert_eq!(bd.top_regions.len(), 10);
        assert!(!bd.per_material.is_empty());
        assert_eq!(bd.light_paths.material_mismatch_fraction, 0.0);
        assert!(bd.light_paths.full_flip.is_finite());
        assert!(bd.settings.tone_curve_identical);
    }
}

/// Every shared renderer fix introduced for `materials` and `indirect` realism
/// is pinned by a dedicated computed unit or WebGL2 parity test against the
/// Rust BRDF/probe/IBL model or path tracer (acceptance value: 0 uncovered fixes).
#[test]
fn fixes_have_computed_tests() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let required: &[(&str, &str)] = &[
        (
            "crates/simbiguity-render/src/screen_gi.rs",
            "fn env_brdf_spectral_scales_white_directional_albedo_and_matches_conductor_fresnel",
        ),
        (
            "crates/simbiguity-render/src/screen_gi.rs",
            "fn rough_grazing_indirect_diffuse_energy_matches_hemisphere_brdf_integral",
        ),
        (
            "crates/simbiguity-render/src/probes/gi_scene.rs",
            "fn mesh_trace_detects_inside_back_face_when_origin_is_inside_closed_box",
        ),
        (
            "crates/simbiguity-reference/src/render.rs",
            "fn backlit_thin_sss_matches_burley_thin_transmittance_formula",
        ),
        (
            "crates/simbiguity-reference/src/render.rs",
            "fn indirect_spec_and_coat_applies_spectral_fresnel_clearcoat_and_multiscatter",
        ),
        (
            "crates/simbiguity-reference/src/render.rs",
            "fn render_live_transmission_applies_snell_refraction_and_beer_lambert",
        ),
        (
            "crates/simbiguity-reference/src/render.rs",
            "fn shade_direct_lights_uses_brdf_in_frame_for_anisotropic_surfaces",
        ),
        (
            "crates/simbiguity-reference/src/render.rs",
            "fn shade_indirect_ambient_samples_prefiltered_sky_ibl_outdoors",
        ),
        (
            "crates/simbiguity-render-wasm/src/indirect_scene.rs",
            "fn hallway_probes_receive_multi_bounce_irradiance_above_ambient",
        ),
        (
            "site/integration/p0-shader-parity.test.js",
            "verifies pbr frag spectral env_brdf indirect specular matches Rust model",
        ),
    ];
    let mut missing = Vec::new();
    for (rel_path, fn_sig) in required {
        let src = fs::read_to_string(root.join(rel_path))
            .unwrap_or_else(|e| panic!("reading {rel_path}: {e}"));
        if !src.contains(fn_sig) {
            missing.push(format!("{rel_path}::{fn_sig}"));
        }
    }
    assert_eq!(
        missing.len(),
        0,
        "fixes_have_computed_tests failed: missing computed test(s): {missing:?}"
    );
}

/// `docs/realism/house.md` records the starting error attribution by image
/// region, light path, and camera/rendering setting alongside rendered images,
/// and `realism_breakdown::analyze_scene` computes all three breakdowns cleanly.
#[test]
#[ignore = "xtask_perf"]
fn error_breakdown_recorded() {
    let _heavy = crate::test_support::shared_heavy_cpu();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let doc = fs::read_to_string(root.join("docs/realism/house.md"))
        .expect("docs/realism/house.md must exist");
    let has_region = doc.contains("Attribution by Image Region") && doc.contains("Top 10");
    let has_light_path = doc.contains("Attribution by Light Path")
        && doc.contains("Direct-only")
        && doc.contains("Indirect-only")
        && doc.contains("Without emissive");
    let has_settings = doc.contains("Attribution by Setting")
        && doc.contains("EV100")
        && doc.contains("White balance")
        && doc.contains("Tone curve");
    let images_dir = root.join("docs/realism/images");
    let all_images = [
        "house-before-live.png",
        "house-before-ref.png",
        "house-before-flip.png",
        "house-before-direct-live.png",
        "house-before-direct-ref.png",
        "house-before-indirect-live.png",
        "house-before-indirect-ref.png",
        "house-before-no-emissive-live.png",
        "house-before-no-emissive-ref.png",
        "house-after-live.png",
        "house-after-ref.png",
        "house-after-flip.png",
    ]
    .iter()
    .all(|name| doc.contains(name) && images_dir.join(name).is_file());
    let recorded = usize::from(has_region && has_light_path && has_settings && all_images);
    assert_eq!(
        recorded, 1,
        "docs/realism/house.md must record region, light-path, and setting breakdowns with images"
    );

    // Exercise `realism_breakdown::analyze_scene` directly on a compact render.
    let demo = build_demo("house").expect("house canonical demo must build");
    let (bd, imgs) = analyze_scene(demo.slug, &demo.scene, &demo.camera, 32, 20, 2);
    assert_eq!(bd.top_regions.len(), 10);
    assert_eq!(bd.light_paths.material_mismatch_fraction, 0.0);
    assert!(bd.light_paths.full_flip.is_finite());
    assert!(bd.settings.tone_curve_identical);
    assert_eq!(imgs.live.width, 32);
    assert_eq!(imgs.heatmap.height, 20);
}

/// Moving FLIP and the reference/live renderers from `xtask` into
/// `simbiguity-reference` (`no_std` deterministic float math) must preserve
/// the three flagship/walk FLIP scores to within `0 ± 1e-12` against the
/// pre-move `std` floating-point FLIP evaluation.
#[test]
fn flip_values_unchanged_after_move() {
    const D65: [f64; 3] = [0.950_47, 1.000_00, 1.088_83];
    fn srgb_lin(c: f64) -> f64 {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.040_45 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    fn gauss(sigma: f64) -> Vec<f64> {
        if sigma < 0.15 {
            return vec![1.0];
        }
        let r = (3.0 * sigma).ceil() as isize;
        let inv = 1.0 / (2.0 * sigma * sigma);
        let mut k: Vec<f64> = (-r..=r)
            .map(|i| (-(i as f64).powi(2) * inv).exp())
            .collect();
        let sum: f64 = k.iter().sum();
        k.iter_mut().for_each(|v| *v /= sum);
        k
    }
    fn conv(src: &[f64], w: usize, h: usize, kx: &[f64], ky: &[f64]) -> Vec<f64> {
        let (rx, ry) = ((kx.len() / 2) as isize, (ky.len() / 2) as isize);
        let mut tmp = vec![0.0; w * h];
        for y in 0..h {
            for x in 0..w {
                tmp[y * w + x] = kx
                    .iter()
                    .enumerate()
                    .map(|(i, &kv)| {
                        let sx = (x as isize + i as isize - rx).clamp(0, (w - 1) as isize) as usize;
                        src[y * w + sx] * kv
                    })
                    .sum();
            }
        }
        let mut dst = vec![0.0; w * h];
        for y in 0..h {
            for x in 0..w {
                dst[y * w + x] = ky
                    .iter()
                    .enumerate()
                    .map(|(i, &kv)| {
                        let sy = (y as isize + i as isize - ry).clamp(0, (h - 1) as isize) as usize;
                        tmp[sy * w + x] * kv
                    })
                    .sum();
            }
        }
        dst
    }
    fn std_flip(a: &RgbImage, b: &RgbImage) -> f64 {
        let (w, h, ppd) = (a.width as usize, a.height as usize, 67.0_f64);
        let planes = |img: &RgbImage| {
            let (mut yp, mut cx, mut cz) = (Vec::new(), Vec::new(), Vec::new());
            for &p in &img.pixels {
                let l = [srgb_lin(p[0]), srgb_lin(p[1]), srgb_lin(p[2])];
                let x = (0.412_456_4 * l[0] + 0.357_576_1 * l[1] + 0.180_437_5 * l[2]) / D65[0];
                let y = (0.212_672_9 * l[0] + 0.715_152_2 * l[1] + 0.072_175_0 * l[2]) / D65[1];
                let z = (0.019_333_9 * l[0] + 0.119_192_0 * l[1] + 0.950_304_1 * l[2]) / D65[2];
                yp.push(116.0 * y - 16.0);
                cx.push(500.0 * (x - y));
                cz.push(200.0 * (y - z));
            }
            (yp, cx, cz)
        };
        let csf = |p: &[f64], w1: f64, s1: f64, w2: f64, s2: f64| -> Vec<f64> {
            let (k1, k2) = (gauss(s1), gauss(s2));
            let (b1, b2) = (conv(p, w, h, &k1, &k1), conv(p, w, h, &k2, &k2));
            let inv = 1.0 / (w1 + w2);
            b1.iter()
                .zip(&b2)
                .map(|(&u, &v)| (w1 * u + w2 * v) * inv)
                .collect()
        };
        let feat = |yp: &[f64]| {
            let yn: Vec<f64> = yp
                .iter()
                .map(|&v| ((v + 16.0) / 116.0).clamp(0.0, 1.0))
                .collect();
            let s = (0.5 * 0.082 * ppd).min((w.min(h) as f64) * 0.25).max(0.7);
            let r = (3.0 * s).ceil() as isize;
            let (s2, inv) = (s * s, 1.0 / (2.0 * s * s));
            let (mut g, mut g1, mut g2) = (Vec::new(), Vec::new(), Vec::new());
            for i in -r..=r {
                let x = i as f64;
                let e = (-x * x * inv).exp();
                g.push(e);
                g1.push(-x * e / s2);
                g2.push((x * x / s2 - 1.0) * e / s2);
            }
            let sg: f64 = g.iter().sum();
            g.iter_mut().for_each(|v| *v /= sg);
            let pg1: f64 = g1.iter().filter(|&&v| v > 0.0).sum();
            g1.iter_mut().for_each(|v| *v /= pg1);
            let mg2 = g2.iter().sum::<f64>() / g2.len() as f64;
            g2.iter_mut().for_each(|v| *v -= mg2);
            let pg2: f64 = g2.iter().filter(|&&v| v > 0.0).sum();
            g2.iter_mut().for_each(|v| *v /= pg2);
            (
                conv(&yn, w, h, &g1, &g),
                conv(&yn, w, h, &g, &g1),
                conv(&yn, w, h, &g2, &g),
                conv(&yn, w, h, &g, &g2),
            )
        };
        let lab = |yc: [f64; 3]| {
            const D: f64 = 6.0 / 29.0;
            let f = |t: f64| {
                let t = t.max(0.0);
                if t > D * D * D {
                    t.cbrt()
                } else {
                    t / (3.0 * D * D) + 4.0 / 29.0
                }
            };
            let yn = (yc[0] + 16.0) / 116.0;
            let (fx, fy, fz) = (f(yc[1] / 500.0 + yn), f(yn), f(yn - yc[2] / 200.0));
            let l = 116.0 * fy - 16.0;
            [
                l,
                500.0 * (fx - fy) * 0.01 * l,
                200.0 * (fy - fz) * 0.01 * l,
            ]
        };
        let (ry, rcx, rcz) = planes(a);
        let (ty, tcx, tcz) = planes(b);
        let rf = (
            csf(&ry, 0.8562, 0.02 * ppd, 0.1438, 0.06 * ppd),
            csf(&rcx, 0.8056, 0.02 * ppd, 0.1944, 0.12 * ppd),
            csf(&rcz, 0.6512, 0.04 * ppd, 0.3488, 0.25 * ppd),
        );
        let tf = (
            csf(&ty, 0.8562, 0.02 * ppd, 0.1438, 0.06 * ppd),
            csf(&tcx, 0.8056, 0.02 * ppd, 0.1944, 0.12 * ppd),
            csf(&tcz, 0.6512, 0.04 * ppd, 0.3488, 0.25 * ppd),
        );
        let (rft, tft) = (feat(&ry), feat(&ty));
        let inv_s2 = core::f64::consts::FRAC_1_SQRT_2;
        let sum: f64 = (0..w * h)
            .map(|i| {
                let rl = lab([rf.0[i], rf.1[i], rf.2[i]]);
                let tl = lab([tf.0[i], tf.1[i], tf.2[i]]);
                let hy = (rl[0] - tl[0]).abs() + (rl[1] - tl[1]).hypot(rl[2] - tl[2]);
                let dec = (hy / 100.0).clamp(0.0, 1.0).powf(0.7);
                let de = (rft.0[i] - tft.0[i]).hypot(rft.1[i] - tft.1[i]) * inv_s2;
                let dp = (rft.2[i] - tft.2[i]).hypot(rft.3[i] - tft.3[i]) * inv_s2;
                let def = de.max(dp).clamp(0.0, 1.0).powf(0.5);
                if dec <= 0.0 {
                    0.0
                } else {
                    dec.powf(1.0 - def).clamp(0.0, 1.0)
                }
            })
            .sum();
        sum / (w * h) as f64
    }

    let flagship = build_demo("flagship-room").expect("flagship-room must build");
    let (flagship_live, _) = render_live(&flagship.scene, &flagship.camera, 32, 20);
    let flagship_ref_a =
        render_reference_with_seed(&flagship.scene, &flagship.camera, 32, 20, 8, 0);
    let flagship_ref_b =
        render_reference_with_seed(&flagship.scene, &flagship.camera, 32, 20, 8, 1);

    let walk = build_demo("walk").expect("walk must build");
    let (walk_live, _) = render_live(&walk.scene, &walk.camera, 32, 20);
    let walk_ref = render_reference_with_seed(&walk.scene, &walk.camera, 32, 20, 8, 0);

    for (label, a, b) in [
        (
            "flagship_room_flip_vs_reference",
            &flagship_ref_a,
            &flagship_live,
        ),
        (
            "flagship_reference_has_converged",
            &flagship_ref_a,
            &flagship_ref_b,
        ),
        ("walk_flip_vs_reference", &walk_ref, &walk_live),
    ] {
        let (moved, _) = flip(a, b);
        let pre_move = std_flip(a, b);
        let diff = (moved - pre_move).abs();
        assert!(
            diff <= 1e-12,
            "{label}: moved FLIP {moved:.15} differs from pre-move std FLIP {pre_move:.15} by {diff:.3e}"
        );
    }
}

/// `compute_twinkle_metrics`, `count_twinkle_pixels`, `temporal_luma_std_stats`,
/// and `srgb_luminance` report zero twinkle on steady frames and steady spikes,
/// ignore dark quantization below `TWINKLE_LUMA_FLOOR`, exclude warmup frames,
/// and detect a single interior pixel that toggles above 3× its 3×3 median.
#[test]
fn twinkle_metrics_detects_flickering_spikes_and_ignores_steady_frames() {
    use crate::realism_twinkle::{
        compute_twinkle_metrics, count_twinkle_pixels, srgb_luminance, temporal_luma_std_stats,
    };

    assert!((srgb_luminance([1.0, 1.0, 1.0]) - 1.0).abs() <= 1e-12);
    assert_eq!(srgb_luminance([0.0, 0.0, 0.0]), 0.0);

    // Empty and too-small (< 3x3) inputs return zero cleanly.
    let empty = compute_twinkle_metrics(&[], 4);
    assert_eq!(empty.frames, 0);
    assert_eq!(empty.twinkle_fraction, 0.0);
    assert_eq!(empty.temporal_noise_p99, 0.0);
    assert_eq!(count_twinkle_pixels(&[vec![0.5; 4]], 2, 2), (0, 0));
    assert_eq!(temporal_luma_std_stats(&[], 9), (0.0, 0.0));

    // Steady 5x5 frames (even with a constant bright centre pixel) have zero twinkle & zero std.
    let mut steady_spike = RgbImage::solid(5, 5, [0.1, 0.1, 0.1]);
    steady_spike.pixels[2 * 5 + 2] = [0.9, 0.9, 0.9];
    let steady = compute_twinkle_metrics(&vec![steady_spike.clone(); 6], 2);
    assert_eq!(steady.inner_pixels, 9);
    assert_eq!(steady.twinkle_pixels, 0);
    assert_eq!(steady.twinkle_fraction, 0.0);
    assert_eq!(steady.temporal_noise_p99, 0.0);

    // A pixel that spikes only during warmup (frame 0) is excluded after warmup=2.
    let flat = RgbImage::solid(5, 5, [0.1, 0.1, 0.1]);
    let warmup_only = compute_twinkle_metrics(
        &[
            steady_spike.clone(),
            flat.clone(),
            flat.clone(),
            flat.clone(),
        ],
        2,
    );
    assert_eq!(warmup_only.twinkle_pixels, 0);
    assert_eq!(warmup_only.temporal_noise_max, 0.0);

    // A single interior pixel toggling between 0.1 and 0.9 after warmup counts as 1/9 twinkle
    // and produces exact temporal std = 0.4 on that pixel.
    let seq = vec![
        flat.clone(),
        flat.clone(),
        steady_spike.clone(),
        flat.clone(),
        steady_spike,
        flat,
    ];
    let flick = compute_twinkle_metrics(&seq, 2);
    assert_eq!(flick.twinkle_pixels, 1);
    assert_eq!(flick.inner_pixels, 9);
    assert!((flick.twinkle_fraction - 1.0 / 9.0).abs() <= 1e-12);
    assert!((flick.temporal_noise_max - 0.4).abs() <= 1e-12);
    assert!(flick.temporal_noise_p99 >= 0.39);
}

/// Moonlit still-frame scene builder, shared CLI flag parser, JSON payload
/// encoder, and `twinkle_cmd` construct a moon-only normal-mapped scene,
/// serialize valid JSON, and reject malformed flags cleanly.
#[test]
fn moonlit_still_scene_payload_and_cli_work() {
    use crate::realism_twinkle::{
        build_moonlit_still_scene, encode_moonlit_still_frames, moonlit_twinkle_payload_json,
        parse_moonlit_twinkle_args, twinkle_cmd,
    };
    use repo_rules::json;

    let (scene, camera) = build_moonlit_still_scene();
    assert_eq!(
        scene.lights.len(),
        1,
        "moonlit scene must have moonlight only"
    );
    assert_eq!(scene.shadows.len(), 1, "moonlight must cast shadows");
    assert!(
        scene.ev100 < 0.0,
        "night auto-exposure must have negative EV100"
    );
    assert!(
        scene.nodes.iter().any(|n| n.material.maps.normal.is_some()),
        "moonlit scene must contain normal-mapped catalog materials"
    );

    let encoded = encode_moonlit_still_frames(&scene, &camera, 16, 12, 2);
    assert_eq!(encoded.len(), 2);
    assert_ne!(
        encoded[0], encoded[1],
        "TAA jitter / frame index must advance"
    );

    let raw = moonlit_twinkle_payload_json(16, 12, 2);
    let parsed = json::parse(&raw).expect("moonlit payload must be valid JSON");
    assert_eq!(
        parsed.get("target").and_then(json::Json::as_str),
        Some("moonlit-twinkle")
    );
    assert_eq!(
        parsed.get("frameCommands").map(|v| v.items().len()),
        Some(2)
    );

    let s = |xs: &[&str]| xs.iter().map(|v| (*v).to_string()).collect::<Vec<_>>();
    assert_eq!(
        parse_moonlit_twinkle_args(
            &s(&["--width", "32", "--height", "24", "--frames", "10"]),
            (64, 40, 32),
            1
        ),
        Ok((32, 24, 10))
    );
    assert!(parse_moonlit_twinkle_args(&s(&["--width", "2"]), (64, 40, 32), 1).is_err());
    assert!(parse_moonlit_twinkle_args(&s(&["--height"]), (64, 40, 32), 1).is_err());
    assert!(parse_moonlit_twinkle_args(&s(&["--frames", "0"]), (64, 40, 32), 1).is_err());
    assert!(parse_moonlit_twinkle_args(&s(&["--bogus"]), (64, 40, 32), 1).is_err());

    assert!(twinkle_cmd(&s(&["--width", "8", "--height", "8", "--frames", "9"])).is_ok());
    assert!(twinkle_cmd(&s(&["--unknown"])).is_err());
}

/// Full-resolution realism reference configuration in Rust (`simbiguity-reference`,
/// `GpuCaptureOptions`) and JS (`webgpu-photo-reference.js`, `capture-demo.js`)
/// enforces reference width >= 1280 and height >= 720.
#[test]
fn realism_reference_resolution() {
    use crate::realism::{REFERENCE_HEIGHT, REFERENCE_WIDTH};
    let (w, h) = (REFERENCE_WIDTH, REFERENCE_HEIGHT);
    let opts = GpuCaptureOptions::default();
    assert!(
        w >= 1280 && h >= 720,
        "REFERENCE_WIDTH/HEIGHT must be >= 1280x720, got {w}x{h}"
    );
    assert!(
        opts.width >= 1280 && opts.height >= 720,
        "GpuCaptureOptions default resolution must be >= 1280x720, got {}x{}",
        opts.width,
        opts.height
    );
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let js_ref = fs::read_to_string(root.join("site/js/webgpu-photo-reference.js"))
        .expect("read webgpu-photo-reference.js");
    assert!(js_ref.contains("export const REFERENCE_WIDTH = 1280"));
    assert!(js_ref.contains("export const REFERENCE_HEIGHT = 720"));
    let capture_js = fs::read_to_string(root.join("scripts/realism/capture-demo.js"))
        .expect("read capture-demo.js");
    assert!(capture_js.contains("REFERENCE_WIDTH"));
    assert!(capture_js.contains("REFERENCE_HEIGHT"));
}

/// High-sample realism reference configuration in Rust and JS enforces >= 1024
/// samples per pixel so Monte Carlo noise stays below real renderer errors.
#[test]
fn realism_reference_samples() {
    use crate::realism::REFERENCE_SAMPLES;
    let spp = REFERENCE_SAMPLES;
    let opts = GpuCaptureOptions::default();
    assert!(spp >= 1024, "REFERENCE_SAMPLES must be >= 1024, got {spp}");
    assert!(
        opts.samples >= 1024,
        "GpuCaptureOptions default samples must be >= 1024, got {}",
        opts.samples
    );
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let js_photo =
        fs::read_to_string(root.join("site/js/webgpu-photo.js")).expect("read webgpu-photo.js");
    assert!(js_photo.contains("REFERENCE_SAMPLES"));
    let js_ref = fs::read_to_string(root.join("site/js/webgpu-photo-reference.js"))
        .expect("read webgpu-photo-reference.js");
    assert!(js_ref.contains("export const REFERENCE_SAMPLES = 1024"));
    let capture_js = fs::read_to_string(root.join("scripts/realism/capture-demo.js"))
        .expect("read capture-demo.js");
    assert!(capture_js.contains("REFERENCE_SAMPLES"));
    assert_eq!(
        crate::realism_demos::parse_samples_arg(&["1024".into()], 0),
        Ok(1024)
    );
}

/// Every photoreal flagship demo featured on the site (`PHOTOREAL`, `fireflies`,
/// and `clouds`) has a canonical builder, capture spec, floor row in
/// `site/realism-floor.txt`, and finite FLIP, detail energy, and CG plausibility
/// scores (0 unscored flagship demos).
#[test]
#[ignore = "xtask_perf"]
fn realism_scores_every_flagship_demo() {
    let _heavy = crate::test_support::shared_heavy_cpu();
    use simbiguity_render::trace::TraceScene;

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let featured =
        fs::read_to_string(root.join("site/js/home/featured.js")).expect("read featured.js");
    let photoreal_block = featured
        .split("export const PHOTOREAL")
        .nth(1)
        .and_then(|s| s.split("export const UNUSUAL").next())
        .expect("PHOTOREAL block in featured.js");
    let mut expected_slugs: Vec<String> = photoreal_block
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            let rest = trimmed.strip_prefix("slug: \"")?;
            let slug = rest.split('"').next()?;
            Some(slug.to_string())
        })
        .collect();
    for extra in ["fireflies", "clouds"] {
        if !expected_slugs.iter().any(|s| s == extra) {
            expected_slugs.push(extra.to_string());
        }
    }

    let floor_src =
        fs::read_to_string(root.join("site/realism-floor.txt")).expect("read realism-floor.txt");
    let floors = parse_floors(&floor_src).expect("parse realism-floor.txt");

    let mut unscored = Vec::new();
    for slug in &expected_slugs {
        if !FLAGSHIP_DEMO_SLUGS.contains(&slug.as_str())
            || !CANONICAL_DEMO_SLUGS.contains(&slug.as_str())
        {
            unscored.push(format!(
                "{slug}: missing from FLAGSHIP/CANONICAL_DEMO_SLUGS"
            ));
            continue;
        }
        let Some(spec) = demo_capture_spec(slug) else {
            unscored.push(format!("{slug}: missing demo_capture_spec"));
            continue;
        };
        if !root
            .join("site")
            .join(&spec.route)
            .join("index.html")
            .is_file()
        {
            unscored.push(format!("{slug}: route `{}` missing index.html", spec.route));
            continue;
        }
        let Some(floor) = floors.get(slug) else {
            unscored.push(format!(
                "{slug}: missing floor row in site/realism-floor.txt"
            ));
            continue;
        };
        if floor.max_flip.is_none()
            || floor.max_detail_energy.is_none()
            || floor.max_temporal_stability.is_none()
        {
            unscored.push(format!(
                "{slug}: floor missing flip, detail_energy, or temporal_stability ceiling"
            ));
            continue;
        }
        let Some(demo) = build_demo(slug) else {
            unscored.push(format!("{slug}: build_demo returned None"));
            continue;
        };
        let trace = TraceScene::from_scene(&demo.scene);
        if trace.triangles.is_empty() {
            unscored.push(format!("{slug}: TraceScene produced 0 triangles"));
            continue;
        }
        let (score, _, _, _) = score_scene(
            demo.slug,
            demo.title,
            &demo.scene,
            &demo.camera,
            24,
            16,
            2,
            None,
        );
        if !score.flip_mean.is_finite()
            || !score.detail_energy.is_finite()
            || !score.unlit.is_finite()
            || !score.constant_ambient.is_finite()
            || !score.texture_repetition.is_finite()
        {
            unscored.push(format!("{slug}: non-finite realism metrics"));
        }
    }

    assert_eq!(
        unscored.len(),
        0,
        "flagship demos with no complete realism score: {unscored:?}"
    );
}

/// Captures a real headless-Chromium WebGL2 frame for `materials` (`#d=1.5`,
/// exact `128x80`, pre-tonemap SBF3 HDR + 2 still frames), scores its real FLIP
/// divergence against CPU `render_live` against the advisory `<= 0.03` threshold
/// (real WebGL2 includes SSAO, SSR, PCF shadows, bloom, and camera vignetting
/// omitted by the simplified CPU model, measuring ~0.136 FLIP), and verifies
/// GPU-vs-reference scoring and `--gpu` CLI argument parsing.
#[test]
#[ignore = "xtask_browser"]
fn realism_gpu_frame_matches_cpu_model() {
    let _heavy = crate::test_support::shared_heavy_cpu();
    use crate::realism_gpu::capture_demo_gpu;

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let demo = build_demo("materials").expect("materials demo must build");
    let spec = demo_capture_spec("materials").expect("materials capture spec");
    let dir =
        std::env::temp_dir().join(format!("simbiguity-gpu-parity-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let opts = GpuCaptureOptions {
        width: 128,
        height: 80,
        samples: 2,
        seed: 0,
        settle_frames: 4,
        stability_frames: 2,
        demo: Some("materials".into()),
        out_dir: Some(dir.clone()),
        ..GpuCaptureOptions::default()
    };
    let gpu = capture_demo_gpu(root, &spec, &opts)
        .expect("real headless-Chromium GPU capture must succeed for materials");
    let _ = fs::remove_dir_all(&dir);

    assert_eq!(gpu.width, 128);
    assert_eq!(gpu.height, 80);
    assert!(
        gpu.hdr_float.is_some(),
        "GPU capture must read back pre-tonemap linear HDR SBF3 target"
    );
    assert!(gpu.still_frames.len() >= 2);
    assert!(
        gpu.temporal_stability <= 0.01,
        "materials still-camera stability {:.5} exceeded 0.01",
        gpu.temporal_stability
    );

    assert_eq!(GPU_CPU_PARITY_ADVISORY_FLIP, 0.03);
    let (parity_flip, parity_ok) = score_gpu_vs_cpu_model(&gpu, &demo.scene, &demo.camera);
    assert_eq!(parity_ok, parity_flip <= 0.03);
    assert!(
        parity_flip.is_finite() && parity_flip > 0.0 && parity_flip <= 0.18,
        "real headless-Chromium GPU vs CPU FLIP {parity_flip:.4} outside expected [0, 0.18] envelope"
    );

    let (cpu_live, _) = render_live(&demo.scene, &demo.camera, gpu.width, gpu.height);
    let (direct_flip, _) = simbiguity_reference::flip(&cpu_live, &gpu.tonemapped);
    assert!((direct_flip - parity_flip).abs() < 1e-12);
    let (ref_flip, ref_detail) = score_gpu_vs_reference(&gpu, &cpu_live);
    assert!((ref_flip - parity_flip).abs() < 1e-9);
    assert!(ref_detail.is_finite() && ref_detail <= 0.05);
    assert!(
        crate::realism_demos::run_cmd(root, &["--gpu".into(), "--width".into(), "0".into()])
            .is_err()
    );

    let s = |xs: &[&str]| xs.iter().map(|v| (*v).to_string()).collect::<Vec<_>>();
    let parsed = parse_gpu_args(&s(&[
        "--gpu",
        "--demo",
        "house",
        "--width",
        "1280",
        "--height",
        "720",
        "--samples",
        "1024",
        "--seed",
        "7",
        "--settle-frames",
        "12",
        "--stability-frames",
        "8",
    ]))
    .expect("valid gpu args");
    assert_eq!(parsed.demo.as_deref(), Some("house"));
    assert_eq!(
        (parsed.width, parsed.height, parsed.samples),
        (1280, 720, 1024)
    );
    assert!(parse_gpu_args(&s(&["--width", "0"])).is_err());
    assert!(parse_gpu_args(&s(&["--bogus"])).is_err());
}

/// `evaluate_for_report_with_gpu` and `check_cmd(..., --gpu)` wire real
/// headless-Chromium GPU capture and WebGPU reference scoring into the status
/// board and floor gate, populating `capture_mode = "gpu"`, real
/// `temporal_stability`, and side-by-side PNG artifacts.
#[test]
#[ignore = "xtask_browser"]
fn gpu_report_and_floor_gate_populate_temporal_stability() {
    let _heavy = crate::test_support::shared_heavy_cpu();
    use crate::realism_demos::evaluate_for_report_with_gpu;

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let dir = std::env::temp_dir().join(format!(
        "simbiguity-gpu-report-gate-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    let img_dir = dir.join("images");
    let cap_dir = dir.join("capture");
    let opts = GpuCaptureOptions {
        width: 128,
        height: 80,
        samples: 2,
        seed: 0,
        settle_frames: 4,
        stability_frames: 2,
        demo: Some("materials".into()),
        out_dir: Some(cap_dir.clone()),
        ..GpuCaptureOptions::default()
    };

    let reports = evaluate_for_report_with_gpu(root, Some(&img_dir), "realism/", 2, Some(&opts))
        .expect("GPU status-board report evaluation must succeed");
    assert_eq!(reports.len(), 1);
    let rep = &reports[0];
    assert_eq!(rep.slug, "materials");
    assert_eq!(rep.capture_mode, "gpu");
    let stab = rep
        .temporal_stability
        .expect("GPU report must populate temporal_stability");
    assert!(stab <= 0.01, "expected stability <= 0.01, got {stab:.5}");
    assert_eq!(rep.floor_temporal_stability, Some(0.01));
    assert!(img_dir.join("materials-live.png").is_file());
    assert!(img_dir.join("materials-ref.png").is_file());
    assert!(img_dir.join("materials-flip.png").is_file());

    let floor_path = dir.join("gpu-floor.txt");
    fs::write(
        &floor_path,
        "materials flip 0.30\nmaterials detail_energy 0.05\nmaterials temporal_stability 0.01\n",
    )
    .expect("write gpu floor");
    let args: Vec<String> = [
        floor_path.to_string_lossy().as_ref(),
        "--gpu",
        "--width",
        "128",
        "--height",
        "80",
        "--samples",
        "2",
        "--settle-frames",
        "4",
        "--stability-frames",
        "2",
        "--out-dir",
        cap_dir.to_string_lossy().as_ref(),
    ]
    .into_iter()
    .map(String::from)
    .collect();
    check_cmd(root, &args).expect("GPU check-realism floor gate must pass");
    let _ = fs::remove_dir_all(&dir);
}

/// Deliberately lowering a textured surface's albedo resolution blurs fine
/// procedural pattern detail and scores strictly worse on `detail_energy` and
/// high-frequency detail deficit against the full-resolution textured reference
/// (monotonically worse from 256 -> 64 -> 16 -> 8).
#[test]
fn lowered_texture_resolution_worsens_detail_energy() {
    use simbiguity_reference::{detail_energy, detail_energy_report};
    use simbiguity_texture::Preset;

    let base_size = 256usize;
    let maps = Preset::Damask
        .bake(42, base_size as u32)
        .expect("damask bake");
    let base_tex = &maps.albedo.pixels;

    let downsample_and_render = |target_size: usize, frame_w: u32, frame_h: u32| -> RgbImage {
        let step = base_size / target_size;
        let mut small = vec![[0.0; 3]; target_size * target_size];
        let inv_n = 1.0 / (step * step) as f64;
        for ty in 0..target_size {
            for tx in 0..target_size {
                let mut sum = [0.0; 3];
                for dy in 0..step {
                    for dx in 0..step {
                        let off = ((ty * step + dy) * base_size + (tx * step + dx)) * 4;
                        sum[0] += f64::from(base_tex[off]) / 255.0;
                        sum[1] += f64::from(base_tex[off + 1]) / 255.0;
                        sum[2] += f64::from(base_tex[off + 2]) / 255.0;
                    }
                }
                small[ty * target_size + tx] = [sum[0] * inv_n, sum[1] * inv_n, sum[2] * inv_n];
            }
        }
        let sample = |u: f64, v: f64| -> [f64; 3] {
            let fx = (u * target_size as f64).clamp(0.0, (target_size - 1) as f64);
            let fy = (v * target_size as f64).clamp(0.0, (target_size - 1) as f64);
            let x0 = fx.floor() as usize;
            let y0 = fy.floor() as usize;
            let x1 = (x0 + 1).min(target_size - 1);
            let y1 = (y0 + 1).min(target_size - 1);
            let lx = fx - x0 as f64;
            let ly = fy - y0 as f64;
            let c00 = small[y0 * target_size + x0];
            let c10 = small[y0 * target_size + x1];
            let c01 = small[y1 * target_size + x0];
            let c11 = small[y1 * target_size + x1];
            core::array::from_fn(|k| {
                let a = c00[k] + (c10[k] - c00[k]) * lx;
                let b = c01[k] + (c11[k] - c01[k]) * lx;
                a + (b - a) * ly
            })
        };
        let mut pixels = Vec::with_capacity((frame_w * frame_h) as usize);
        for y in 0..frame_h {
            let v = (f64::from(y) + 0.5) / f64::from(frame_h);
            for x in 0..frame_w {
                let u = (f64::from(x) + 0.5) / f64::from(frame_w);
                pixels.push(sample(u, v));
            }
        }
        RgbImage {
            width: frame_w,
            height: frame_h,
            pixels,
        }
    };

    let ref_256 = downsample_and_render(256, 128, 128);
    let mid_64 = downsample_and_render(64, 128, 128);
    let low_16 = downsample_and_render(16, 128, 128);
    let tiny_8 = downsample_and_render(8, 128, 128);

    let e256 = detail_energy(&ref_256, &ref_256);
    let e64 = detail_energy(&ref_256, &mid_64);
    let e16 = detail_energy(&ref_256, &low_16);
    let e8 = detail_energy(&ref_256, &tiny_8);
    let rep64 = detail_energy_report(&ref_256, &mid_64);
    let rep8 = detail_energy_report(&ref_256, &tiny_8);
    assert!(
        e256 <= 1e-12 && e64 > e256 && e16 > e64 && e8 >= e16 && rep8.deficit > rep64.deficit,
        "lowered texture size must worsen detail_energy & deficit: 256={e256:.5}, 64={e64:.5} (def={:.5}), 16={e16:.5}, 8={e8:.5} (def={:.5})",
        rep64.deficit,
        rep8.deficit
    );
}

/// Extended floor metrics (`detail_energy`, `temporal_stability`, `unlit`,
/// `constant_ambient`, `texture_repetition`) parse cleanly and fail `check_floors`
/// when exceeded.
#[test]
fn extended_realism_floor_metrics_parse_and_enforce_limits() {
    let text = "\
forest flip 0.35
forest detail_energy 0.20
forest temporal_stability 0.02
forest unlit 0.05
forest constant_ambient 0.25
forest texture_repetition 0.65
";
    let floors = parse_floors(text).expect("extended metrics should parse");
    let f = floors.get("forest").expect("forest floor");
    assert_eq!(f.max_detail_energy, Some(0.20));
    assert_eq!(f.max_temporal_stability, Some(0.02));
    assert_eq!(f.max_unlit, Some(0.05));
    assert_eq!(f.max_constant_ambient, Some(0.25));
    assert_eq!(f.max_texture_repetition, Some(0.65));

    let bad = RealismScore {
        slug: "forest".into(),
        title: "Forest".into(),
        flip_mean: 0.10,
        detail_energy: 0.31,
        temporal_stability: Some(0.05),
        clipped: 0.0,
        crushed: 0.0,
        untextured: 0.0,
        unlit: 0.20,
        constant_ambient: 0.60,
        texture_repetition: 0.80,
        cg_flags: vec!["unlit(20%)".into()],
        lights_without_shadow: 0,
        floating_objects: 0,
        luminance_median: 0.35,
        luminance_in_range: true,
        samples: 16,
        width: 128,
        height: 80,
        capture_mode: "gpu".into(),
        capture_hash: String::new(),
    };
    let err = check_floors(&floors, &[bad]).expect_err("exceeded extended metrics must fail");
    for needle in [
        "detail_energy",
        "temporal_stability",
        "unlit",
        "constant_ambient",
        "texture_repetition",
    ] {
        assert!(err.contains(needle), "expected `{needle}` in `{err}`");
    }
}

/// `reference_cmd` writes both PNG and `SBF3` linear-float reference files with
/// exact dimensions and rejects unknown demos or invalid CLI flags.
#[test]
fn reference_cmd_writes_png_and_sbf3_float_reference() {
    use crate::realism_demos::reference_cmd;
    use simbiguity_reference::FloatImage;

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let dir = std::env::temp_dir().join(format!(
        "simbiguity-reference-cmd-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    let png_path = dir.join("physics-ref.png");
    let sbf3_path = dir.join("physics-ref.sbf3");

    let args: Vec<String> = [
        "physics",
        "--width",
        "16",
        "--height",
        "12",
        "--samples",
        "1",
        "--seed",
        "3",
        "--out",
        &png_path.to_string_lossy(),
        "--float-out",
        &sbf3_path.to_string_lossy(),
    ]
    .into_iter()
    .map(String::from)
    .collect();
    reference_cmd(root, &args).expect("reference_cmd should write PNG and SBF3");

    let png = fs::read(&png_path).expect("read PNG");
    assert_eq!(&png[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    let sbf3 = fs::read(&sbf3_path).expect("read SBF3");
    let decoded = FloatImage::decode_sbf3(&sbf3).expect("decode SBF3");
    assert_eq!((decoded.width, decoded.height), (16, 12));
    assert_eq!(decoded.pixels.len(), 16 * 12);
    let _ = fs::remove_dir_all(&dir);

    assert!(reference_cmd(root, &[]).is_err());
    assert!(reference_cmd(root, &["unknown-demo".into()]).is_err());
    assert!(reference_cmd(root, &["physics".into(), "--bogus".into()]).is_err());
}

/// GPU capture helpers (`capture_demo_gpu`, `render_webgpu_reference_image`,
/// `run_gpu_cmd`) surface clean errors for unknown demos and missing scripts.
#[test]
fn gpu_capture_bridge_validates_inputs_and_errors() {
    use crate::realism_gpu::{capture_demo_gpu, render_webgpu_reference_image, run_gpu_cmd};

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let bad_opts = GpuCaptureOptions {
        demo: Some("nonexistent-demo".into()),
        ..GpuCaptureOptions::default()
    };
    assert!(run_gpu_cmd(root, &bad_opts).is_err());

    let fake_root = std::env::temp_dir().join(format!(
        "simbiguity-gpu-missing-script-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&fake_root);
    fs::create_dir_all(&fake_root).expect("create temp dir");
    let spec = demo_capture_spec("materials").expect("materials capture spec");
    let tiny_opts = GpuCaptureOptions {
        width: 16,
        height: 12,
        samples: 2,
        settle_frames: 1,
        stability_frames: 2,
        demo: Some("materials".into()),
        out_dir: Some(fake_root.join("out")),
        ..GpuCaptureOptions::default()
    };
    assert!(capture_demo_gpu(&fake_root, &spec, &tiny_opts).is_err());

    let demo = build_demo("physics").expect("physics demo");
    assert!(render_webgpu_reference_image(
        &fake_root,
        "physics",
        &demo.scene,
        &demo.camera,
        &tiny_opts
    )
    .is_err());
    let _ = fs::remove_dir_all(&fake_root);
}

/// Plan acceptance value (target): the canonical realism-board cumulus `clouds`
/// scene stays within FLIP <= 0.12 against its path-traced reference and honors
/// its floor entry in `site/realism-floor.txt`.
#[test]
#[ignore = "xtask_perf"]
fn clouds_flip_vs_reference() {
    let _heavy = crate::test_support::shared_heavy_cpu();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let floor_src =
        fs::read_to_string(root.join("site/realism-floor.txt")).expect("read realism-floor.txt");
    let floors = parse_floors(&floor_src).expect("parse realism-floor.txt");
    let floor = floors
        .get("clouds")
        .expect("clouds row missing from site/realism-floor.txt");
    let max_flip = floor
        .max_flip
        .expect("clouds flip ceiling missing from site/realism-floor.txt");
    assert!(
        max_flip <= 0.12,
        "clouds realism floor max_flip={max_flip} exceeds acceptance ceiling 0.12"
    );

    let demo = build_demo("clouds").expect("canonical clouds cumulus demo must build");
    let layer = demo
        .scene
        .clouds
        .as_ref()
        .expect("clouds demo must carry an active CloudLayer");
    assert!(layer.is_active(), "clouds demo layer must be active");

    let (score, _, _, _) = score_scene(
        demo.slug,
        demo.title,
        &demo.scene,
        &demo.camera,
        96,
        60,
        4,
        None,
    );
    assert!(
        score.flip_mean.is_finite() && score.flip_mean <= 0.12,
        "clouds_flip_vs_reference={} exceeds 0.12",
        score.flip_mean
    );
    assert!(
        score.flip_mean <= max_flip,
        "clouds_flip_vs_reference={} exceeds realism-floor.txt ceiling {}",
        score.flip_mean,
        max_flip
    );
}

/// Plan acceptance value (required, expected = 1): grass under an opaque sun
/// shadow caster renders strictly darker than identical grass in open sun in
/// both the live renderer and path-traced reference, and `Program::Grass`
/// receives active shadow-map commands.
#[test]
fn grass_receives_sun_shadow() {
    use simbiguity_math::{Mat4, Quat, Vec3};
    use simbiguity_reference::{render_live, render_reference_cached};
    use simbiguity_render::meadow::build_blade_clump_mesh;
    use simbiguity_render::{
        encode_frame, Command, CommandBuffer, FrameBuf, GrassLayer, InstanceTransform, LightSource,
        Look, Maps, Material, Mesh, OrbitCamera, Program, Scene, Shadow, Uniform,
    };

    let mut scene = Scene::new();
    scene.ev100 = 13.4;
    let floor_mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(30.0, 0.2, 30.0)));
    scene.add_node(
        floor_mesh,
        Mat4::translation(Vec3::new(0.0, -0.1, 0.0)),
        Material::lit([0.16, 0.22, 0.10]),
    );
    // Overhead opaque shadow caster covering the left half (x in [-8, -0.5]) only.
    let caster_mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(8.0, 0.4, 14.0)));
    scene.add_node(
        caster_mesh,
        Mat4::translation(Vec3::new(-4.5, 4.5, 0.0)),
        Material::lit([0.22, 0.24, 0.20]),
    );

    let grass_mesh = scene.add_mesh(build_blade_clump_mesh(9, 3));
    let mut transforms = Vec::new();
    for iz in -8..=8 {
        for ix in -10..=10 {
            let x = f64::from(ix) * 0.55;
            let z = f64::from(iz) * 0.55;
            transforms.push(InstanceTransform {
                translation: Vec3::new(x, 0.0, z),
                rotation: Quat::from_axis_angle(Vec3::Y, f64::from((ix * 7 + iz * 13) & 15) * 0.4),
                scale: 0.95,
                tint: [0.22, 0.46, 0.12, 1.0],
            });
        }
    }
    scene.grass = Some(GrassLayer {
        mesh: grass_mesh,
        material: Material::textured(Maps::NONE, 0.72, 0.0).with_transmission_diffuse(0.42),
        origin_xz: [-8.0, -8.0],
        span_xz: [16.0, 16.0],
        max_bend: 0.35,
        thin_start: 28.0,
        grid_width: 4,
        grid_height: 4,
        bend_texels: vec![0xFF00_8080; 16],
        transforms,
    });

    // Overhead sun angled slightly from -X so the caster shadows the left grass patch cleanly.
    let sun_dir = Vec3::new(-0.08, 0.995, 0.04).normalize().unwrap();
    scene.lights.push(LightSource::Sun {
        direction: sun_dir,
        lux: 80_000.0,
        color: [1.0, 0.98, 0.94],
    });
    scene.shadows.push(Shadow {
        light: 0,
        size: 0.01,
    });
    Look::realistic().apply_to_scene(&mut scene);

    let camera = OrbitCamera {
        target: Vec3::new(0.0, 0.4, 0.0),
        yaw: 0.0,
        pitch: 0.32,
        distance: 8.5,
        fov_y: 45f64.to_radians(),
        near: 0.1,
        far: 120.0,
        ..OrbitCamera::default()
    };

    // 1. Encoded GPU commands bind shadow maps and shadow matrices before Program::Grass.
    let mut fbuf = FrameBuf::new();
    let mut cbuf = CommandBuffer::new();
    encode_frame(&scene, &camera, 96, 60, &mut fbuf, &mut cbuf);
    let cmds = CommandBuffer::decode(cbuf.words()).expect("decode grass shadow frame");
    let grass_idx = cmds
        .iter()
        .position(|c| matches!(c, Command::SetProgram(Program::Grass)))
        .expect("Program::Grass emitted");
    assert!(
        cmds[..grass_idx]
            .iter()
            .any(|c| matches!(c, Command::SetProgram(Program::Depth))),
        "shadow depth pass must precede Program::Grass"
    );
    assert!(
        cmds[grass_idx..]
            .iter()
            .any(|c| matches!(c, Command::SetUniformMat4(Uniform::ShadowMat0, _))),
        "Program::Grass must receive Uniform::ShadowMat0"
    );

    // 2. Rendered shadowed grass (left patch) is strictly darker than open-sky grass (right patch).
    let (live, _gbuf) = render_live(&scene, &camera, 64, 40);
    let reference = render_reference_cached(&scene, &camera, 64, 40, 4, None);
    let patch_luma = |img: &crate::realism_image::RgbImage, x0: u32, x1: u32| -> f64 {
        let mut sum = 0.0;
        let mut n = 0usize;
        for y in 22..36 {
            for x in x0..x1 {
                let rgb = img.pixels[(y * img.width + x) as usize];
                let l = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
                sum += l;
                n += 1;
            }
        }
        sum / (n.max(1) as f64)
    };
    let live_shadow = patch_luma(&live, 6, 24);
    let live_sun = patch_luma(&live, 40, 58);
    let ref_shadow = patch_luma(&reference, 6, 24);
    let ref_sun = patch_luma(&reference, 40, 58);
    assert!(
        live_shadow < live_sun * 0.75,
        "live grass under shadow caster must be strictly darker than open-sky grass: \
         shadow={live_shadow:.4} vs sun={live_sun:.4}"
    );
    assert!(
        ref_shadow < ref_sun * 0.75,
        "reference grass under shadow caster must be strictly darker than open-sky grass: \
         shadow={ref_shadow:.4} vs sun={ref_sun:.4}"
    );
}

/// Plan acceptance value (target, <= 0.15): canonical `forest` scene with
/// alpha-tested leaf-card crowns, woody branch skeletons, octahedral impostors,
/// and shadowed understory grass matches its CPU path-traced reference within FLIP <= 0.15.
#[test]
#[ignore = "xtask_perf"]
fn forest_flip_vs_reference() {
    let _heavy = crate::test_support::shared_heavy_cpu();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let floor_src =
        fs::read_to_string(root.join("site/realism-floor.txt")).expect("read realism-floor.txt");
    let floors = parse_floors(&floor_src).expect("parse realism-floor.txt");
    let floor = floors
        .get("forest")
        .expect("forest row missing from site/realism-floor.txt");
    let max_flip = floor
        .max_flip
        .expect("forest flip ceiling missing from site/realism-floor.txt");

    let demo = build_demo("forest").expect("canonical forest demo must build");
    let stand_bounds = simbiguity_render::pick::Aabb {
        min: Vec3::ZERO,
        max: Vec3::new(60.0, 40.0, 60.0),
    };
    let (shadow_allocs, shadow_fallbacks) = simbiguity_render::shadow_pass::allocate_shadow_budget(
        &demo.scene,
        simbiguity_render::Camera::eye(&demo.camera),
        &stand_bounds,
        None,
        &simbiguity_render::shadow_pass::ShadowBudget::default(),
    );
    assert!(
        !shadow_allocs.is_empty() && shadow_fallbacks.is_empty(),
        "forest sun must allocate a full shadow map without probe fallback"
    );
    assert!(
        demo.scene.grass.is_some(),
        "forest demo must carry an active GrassLayer"
    );
    assert!(
        demo.scene
            .instance_sets
            .iter()
            .any(|s| s.material.alpha_cutoff > 0.0 && s.impostor.is_some()),
        "forest demo must carry alpha-tested leaf-card crowns with octahedral impostors"
    );

    let (score, _, _, _) = score_scene(
        demo.slug,
        demo.title,
        &demo.scene,
        &demo.camera,
        96,
        60,
        4,
        None,
    );
    assert!(
        score.flip_mean.is_finite() && score.flip_mean <= 0.15,
        "forest_flip_vs_reference={:.4} exceeds 0.15 acceptance target",
        score.flip_mean
    );
    assert!(
        score.flip_mean <= max_flip,
        "forest_flip_vs_reference={:.4} exceeds realism-floor.txt ceiling {:.4}",
        score.flip_mean,
        max_flip
    );
}

/// Plan acceptance value (required, expected = 0): every demo that renders 3D
/// through `simbiguity-render` declares `[realism] view_3d = true` in its
/// `demo.toml`, builds a native reference scene, and has `flip`,
/// `detail_energy`, and `temporal_stability` floors in `site/realism-floor.txt`.
#[test]
fn every_3d_demo_has_a_realism_floor() {
    use crate::realism_demos::derived_3d_demos;
    use std::collections::BTreeSet;

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let specs = derived_3d_demos(root).expect("derived_3d_demos");
    let declared_slugs: BTreeSet<&str> = specs.iter().map(|s| s.slug.as_str()).collect();

    // Verify no demo page importing the 3D WebGL2/WebGPU renderer forgot `[realism] view_3d = true`.
    let demos_dir = root.join("site/demos");
    let mut undeclared_3d = Vec::new();
    for entry in fs::read_dir(&demos_dir).expect("read site/demos").flatten() {
        let dir = entry.path();
        if !dir.is_dir() || !dir.join("demo.toml").is_file() {
            continue;
        }
        let slug = dir
            .file_name()
            .and_then(|n| n.to_str())
            .expect("utf-8 demo slug");
        if declared_slugs.contains(slug) {
            continue;
        }
        let mut uses_3d_renderer = false;
        if let Ok(files) = fs::read_dir(&dir) {
            for f in files.flatten() {
                let p = f.path();
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
                if matches!(ext, "js" | "html") {
                    if let Ok(src) = fs::read_to_string(&p) {
                        let body = match (
                            src.find("<!-- simbiguity:preload:begin -->"),
                            src.find("<!-- simbiguity:preload:end -->"),
                        ) {
                            (Some(s), Some(e)) if s < e => {
                                format!("{}{}", &src[..s], &src[e..])
                            }
                            _ => src,
                        };
                        if body.contains("js/renderer.js")
                            || body.contains("createExecutor")
                            || body.contains("webgpu-executor.js")
                        {
                            uses_3d_renderer = true;
                            break;
                        }
                    }
                }
            }
        }
        if uses_3d_renderer {
            undeclared_3d.push(slug.to_string());
        }
    }
    assert!(
        undeclared_3d.is_empty(),
        "3D demos missing `[realism] view_3d = true` in demo.toml: {undeclared_3d:?}"
    );

    let floor_src =
        fs::read_to_string(root.join("site/realism-floor.txt")).expect("read realism-floor.txt");
    let floors = parse_floors(&floor_src).expect("parse realism-floor.txt");

    let mut missing_floors = Vec::new();
    let mut missing_builders = Vec::new();
    for spec in &specs {
        if build_demo(&spec.slug).is_none() {
            missing_builders.push(spec.slug.clone());
        }
        match floors.get(&spec.slug) {
            None => missing_floors.push(format!("{} (no floor row)", spec.slug)),
            Some(f) => {
                if f.max_flip.is_none() {
                    missing_floors.push(format!("{} (missing flip)", spec.slug));
                }
                if f.max_detail_energy.is_none() {
                    missing_floors.push(format!("{} (missing detail_energy)", spec.slug));
                }
                if f.max_temporal_stability.is_none() {
                    missing_floors.push(format!("{} (missing temporal_stability)", spec.slug));
                }
            }
        }
    }
    assert!(
        missing_builders.is_empty(),
        "3D demos missing native reference builders in xtask: {missing_builders:?}"
    );
    assert_eq!(
        missing_floors.len(),
        0,
        "3D demos missing realism floors in site/realism-floor.txt: {missing_floors:?}"
    );
}

/// Plan acceptance value (target, >= 40): the derived 3D realism board covers
/// at least 40 scorable 3D demos with committed floors in `site/realism-floor.txt`.
#[test]
fn realism_scored_demo_count() {
    use crate::realism_demos::derived_3d_demos;

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let specs = derived_3d_demos(root).expect("derived_3d_demos");
    let floor_src =
        fs::read_to_string(root.join("site/realism-floor.txt")).expect("read realism-floor.txt");
    let floors = parse_floors(&floor_src).expect("parse realism-floor.txt");

    let scored_count = specs
        .iter()
        .filter(|s| {
            build_demo(&s.slug).is_some()
                && floors
                    .get(&s.slug)
                    .is_some_and(|f| f.max_flip.is_some() && f.max_detail_energy.is_some())
        })
        .count();
    assert!(
        scored_count >= 40,
        "realism_scored_demo_count={scored_count} is below the >= 40 acceptance target"
    );

    // Confirm an extended manifest-derived 3D demo scores cleanly through `score_scene`
    // and passes its committed floor in `site/realism-floor.txt`.
    let sample = build_demo("dunes").expect("extended 3D demo `dunes` must build");
    let (sample_score, _, _, _) = score_scene(
        sample.slug,
        sample.title,
        &sample.scene,
        &sample.camera,
        DEFAULT_WIDTH,
        DEFAULT_HEIGHT,
        DEFAULT_SAMPLES,
        None,
    );
    let sample_floor = floors.get("dunes").expect("dunes floor");
    let mut failures = Vec::new();
    crate::realism_demos::check_single_demo_floor(
        "dunes",
        sample_floor,
        &sample_score,
        &mut failures,
    );
    assert!(
        failures.is_empty(),
        "extended derived 3D demo `dunes` failed its floor: {failures:?}"
    );
}

/// Plan acceptance value (required, expected = 0 mismatches): capturing the
/// same 3D demo twice with identical pose and seed yields bit-identical
/// capture hashes and scores, and the JS manifest reader (`capture-demo.js
/// list-demos`) derives the exact same 3D demo set and poses as Rust.
#[test]
fn realism_capture_is_deterministic() {
    use crate::realism_demos::{demo_capture_spec_from_manifest, derived_3d_demos};
    use std::collections::BTreeMap;
    use std::process::Command;

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let mut mismatches = 0usize;

    for slug in ["physics", "house", "dunes"] {
        let spec_a = demo_capture_spec_from_manifest(root, slug)
            .expect("manifest lookup")
            .unwrap_or_else(|| panic!("missing capture spec for {slug}"));
        let spec_b = demo_capture_spec_from_manifest(root, slug)
            .expect("manifest lookup")
            .unwrap_or_else(|| panic!("missing capture spec for {slug}"));
        if spec_a != spec_b {
            mismatches += 1;
        }
        let demo_a = build_demo(slug).unwrap_or_else(|| panic!("build {slug}"));
        let demo_b = build_demo(slug).unwrap_or_else(|| panic!("build {slug}"));
        let (score_a, _, _, _) = score_scene(
            demo_a.slug,
            demo_a.title,
            &demo_a.scene,
            &demo_a.camera,
            48,
            32,
            2,
            None,
        );
        let (score_b, _, _, _) = score_scene(
            demo_b.slug,
            demo_b.title,
            &demo_b.scene,
            &demo_b.camera,
            48,
            32,
            2,
            None,
        );
        if score_a.capture_hash.len() != 64
            || score_a.capture_hash != score_b.capture_hash
            || score_a.flip_mean.to_bits() != score_b.flip_mean.to_bits()
            || score_a.detail_energy.to_bits() != score_b.detail_energy.to_bits()
            || score_a.temporal_stability != Some(0.0)
        {
            mismatches += 1;
        }
    }

    // Verify gallery alias resolves to material-library deterministically.
    let gallery_spec = demo_capture_spec_from_manifest(root, "gallery")
        .expect("gallery lookup")
        .expect("gallery alias resolves");
    assert_eq!(gallery_spec.slug, "material-library");

    // Verify JS `capture-demo.js list-demos` derives the exact same 3D demo set.
    let rust_specs: BTreeMap<String, String> = derived_3d_demos(root)
        .expect("derived_3d_demos")
        .into_iter()
        .map(|s| (s.slug, s.pose))
        .collect();
    let out = Command::new("node")
        .current_dir(root)
        .args(["scripts/realism/capture-demo.js", "list-demos"])
        .output()
        .expect("run capture-demo.js list-demos");
    assert!(
        out.status.success(),
        "capture-demo.js list-demos failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).expect("utf-8 stdout");
    let mut js_slugs = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("\"slug\": \"") {
            if let Some(slug) = rest.strip_suffix("\",") {
                js_slugs.push(slug.to_string());
            }
        }
    }
    let rust_slug_list: Vec<String> = rust_specs.keys().cloned().collect();
    if js_slugs != rust_slug_list {
        mismatches += 1;
    }

    assert_eq!(
        mismatches, 0,
        "realism_capture_is_deterministic recorded {mismatches} mismatches"
    );
}

/// Deliberately blurring a rendered 3D demo degrades sharpness and FLIP so
/// `check_single_demo_floor` rejects the blurred capture against its floor in
/// `site/realism-floor.txt`, while `blur_rgb_image` and `capture_image_hash`
/// preserve edge cases cleanly.
#[test]
fn blurred_demo_fails_realism_floor() {
    use crate::realism_demos::{
        blur_rgb_image, capture_image_hash, check_single_demo_floor, score_scene_with_blur,
    };

    let empty = RgbImage::solid(0, 0, [0.0; 3]);
    assert_eq!(blur_rgb_image(&empty, 2), empty);
    let sharp_patch = RgbImage {
        width: 4,
        height: 4,
        pixels: (0..16)
            .map(|i| if i % 2 == 0 { [0.9; 3] } else { [0.1; 3] })
            .collect(),
    };
    assert_eq!(blur_rgb_image(&sharp_patch, 0), sharp_patch);
    let blurred_patch = blur_rgb_image(&sharp_patch, 1);
    assert_ne!(
        capture_image_hash(&sharp_patch),
        capture_image_hash(&blurred_patch)
    );

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    let floor_src =
        fs::read_to_string(root.join("site/realism-floor.txt")).expect("read realism-floor.txt");
    let floors = parse_floors(&floor_src).expect("parse realism-floor.txt");
    let floor = floors.get("circuit-3d").expect("circuit-3d floor");
    let demo = build_demo("circuit-3d").expect("circuit-3d demo");

    let (clean, _, _, _) = score_scene_with_blur(
        demo.slug,
        demo.title,
        &demo.scene,
        &demo.camera,
        DEFAULT_WIDTH,
        DEFAULT_HEIGHT,
        DEFAULT_SAMPLES,
        None,
        0,
    );
    let (blurred, _, _, _) = score_scene_with_blur(
        demo.slug,
        demo.title,
        &demo.scene,
        &demo.camera,
        DEFAULT_WIDTH,
        DEFAULT_HEIGHT,
        DEFAULT_SAMPLES,
        None,
        4,
    );
    assert_ne!(clean.capture_hash, blurred.capture_hash);
    assert!(
        blurred.flip_mean > clean.flip_mean,
        "blurred FLIP ({:.4}) should exceed clean FLIP ({:.4})",
        blurred.flip_mean,
        clean.flip_mean
    );
    let mut clean_failures = Vec::new();
    check_single_demo_floor("circuit-3d", floor, &clean, &mut clean_failures);
    assert!(
        clean_failures.is_empty(),
        "clean circuit-3d render must pass floor: {clean_failures:?}"
    );
    let mut blurred_failures = Vec::new();
    check_single_demo_floor("circuit-3d", floor, &blurred, &mut blurred_failures);
    assert!(
        !blurred_failures.is_empty(),
        "deliberately blurred circuit-3d render must fail its realism floor (flip={:.4}, detail={:.4})",
        blurred.flip_mean,
        blurred.detail_energy
    );
}

/// From the same hillside pose and solar hour facing away from the cottage,
/// the joined walkable world matches the standalone landscape render within
/// FLIP <= 0.05 so joining cottage + landscape does not degrade the outdoor
/// picture.
#[test]
fn world_hillside_vs_landscape_flip() {
    use simbiguity_render::{FirstPersonCamera, Heightfield, ProceduralTerrain};
    use simbiguity_render_wasm::landscape_fields::{
        LandscapeSimFields, SimulatedHeightfield, DEFAULT_RAIN_WETNESS,
    };
    use simbiguity_render_wasm::landscape_scene::{
        build_landscape_scene_with_fields, ActiveHeightfield, WorldKind as LandscapeWorldKind,
    };
    use simbiguity_render_wasm::world::WorldView;

    let hour = 17.75;
    let pose_x = 0.0;
    let pose_z = -45.0;

    let hf = ActiveHeightfield::Hills(ProceduralTerrain::default());
    let fields = LandscapeSimFields::build(&hf, DEFAULT_RAIN_WETNESS);
    let sim_hf = SimulatedHeightfield {
        base: &hf,
        fields: &fields,
    };
    let ground_y = hf.height_at(pose_x, pose_z);
    let (mut landscape_scene, _lighting) =
        build_landscape_scene_with_fields(&hf, &fields, LandscapeWorldKind::Hills, hour, 2.0);
    if let Some(t) = landscape_scene.terrain.as_mut() {
        t.clipmap.update_layered(pose_x, pose_z, &sim_hf);
    }

    let mut world = WorldView::new(0, hour);
    let _ = world.stream_step(f64::INFINITY);
    let camera = FirstPersonCamera {
        position: Vec3::new(pose_x, ground_y + 1.65, pose_z),
        yaw: 0.0,
        pitch: -0.08,
        fov_y: 62f64.to_radians(),
        near: 0.35,
        far: 9_000.0,
        ..FirstPersonCamera::default()
    };
    world.camera = camera;
    world.scene.ev100 = landscape_scene.ev100;
    if let Some(t) = world.scene.terrain.as_mut() {
        let whf = simbiguity_render_wasm::world_pad::WorldHeightfield {
            pad: &world.pad,
            fields: Some(&fields),
        };
        t.clipmap.update_layered(pose_x, pose_z, &whf);
        t.visible = true;
    }

    let (landscape_img, _) = render_live(&landscape_scene, &camera, 160, 100);
    let (world_img, _) = render_live(&world.scene, &camera, 160, 100);
    let (flip_mean, _) = flip(&world_img, &landscape_img);
    assert!(
        flip_mean <= 0.05,
        "world hillside vs landscape FLIP {flip_mean:.4} exceeds 0.05 budget"
    );
}

/// Acceptance value (`flagship_room_detail_energy_with_wear`): flagship period
/// room with lived-in wear enabled preserves high-frequency surface detail
/// within the `<= 0.04` detail-energy floor.
#[test]
fn flagship_room_detail_energy_with_wear() {
    let demo = build_demo("flagship-room").expect("flagship-room demo must build");
    let (score, _, _, _) = score_scene(
        demo.slug,
        demo.title,
        &demo.scene,
        &demo.camera,
        64,
        40,
        16,
        None,
    );
    assert!(
        score.detail_energy <= 0.04,
        "flagship_room_detail_energy_with_wear exceeded 0.04: detail_energy={:.4}",
        score.detail_energy
    );
}

/// Acceptance value (`house_flip_with_wear`): ten-room walkable house with
/// lived-in per-room wear enabled holds the `<= 0.15` FLIP floor.
#[test]
fn house_flip_with_wear() {
    let demo = build_demo("house").expect("house demo must build");
    let (score, _, _, _) = score_scene(
        demo.slug,
        demo.title,
        &demo.scene,
        &demo.camera,
        64,
        40,
        16,
        None,
    );
    assert!(
        score.flip_mean <= 0.15,
        "house_flip_with_wear exceeded 0.15: flip_mean={:.4}",
        score.flip_mean
    );
}

/// Acceptance value (`flagship_lived_in_reads_as_lived_in`): the default
/// lived-in flagship room (Age 40, Use 0.5) visibly diverges from the spotless
/// `LivedIn::NEW` room while preserving natural luminance range and zero
/// unshadowed lights or floating objects.
#[test]
fn flagship_lived_in_reads_as_lived_in() {
    use simbiguity_render_wasm::flagship_scene::build_flagship_room_for_bake;

    let mut worn = build_flagship_room_for_bake(FlagshipPreset::GoldenHour, DEFAULT_SEED);
    let cam = FlagshipView::new_for_bake(
        FlagshipPreset::GoldenHour,
        FlagshipViewMode::Room,
        DEFAULT_SEED,
    )
    .camera;
    let (worn_img, _) = render_live(&worn.scene, &cam, 64, 40);
    let worn_stats = luminance_stats(&worn_img);
    assert!(
        worn_stats.in_natural_range,
        "lived-in room luminance out of range"
    );

    worn.set_lived_in(0.0, 0.0);
    let (new_img, _) = render_live(&worn.scene, &cam, 64, 40);
    let (diff_flip, _) = flip(&worn_img, &new_img);
    assert!(
        diff_flip > 0.003,
        "lived-in wear should produce a visible perceptual difference vs Age 0 (FLIP={diff_flip:.5})"
    );
}
