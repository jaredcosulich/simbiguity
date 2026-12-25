//! Unit tests for the WebGPU prototype SAH BVH builder, `WGPT` binary scene packer,
//! and CLI/metadata helpers.

use std::path::PathBuf;

use simbiguity_geometry::{Aabb, Ray};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_reference::RgbImage;
use simbiguity_render::mesh::Mesh;
use simbiguity_render::scene::{LightShape, LightSource, Material, Scene, Shading};
use simbiguity_render::trace::{TraceScene, TraceTriangle};

use crate::webgpu_bvh::{
    aabb_half_area, build_gpu_bvh, find_best_sah_split, measure_bvh_ray_stats,
    partition_by_sah_bin, ray_slab_enter, GpuBvhNode, LEAF_SIZE,
};
use crate::webgpu_pack::{
    compute_casts_shadow_flags, pack_analytic_lights, pack_bvh_nodes, pack_ess_lut,
    pack_ies_profiles, pack_materials_and_fresnel_luts, pack_trace_scene, pack_triangles, MAGIC,
    VERSION,
};
use crate::webgpu_prototype::{
    build_demo_with_preset, compute_camera_frame, format_meta_json, mean_srgb, CompareArgs,
    ExportArgs, MeasureArgs,
};

fn read_u32_le(bytes: &[u8], word_idx: usize) -> u32 {
    let off = word_idx * 4;
    u32::from_le_bytes(bytes[off..off + 4].try_into().expect("4 bytes"))
}

fn make_triangle(x0: f64, y0: f64, z0: f64, size: f64, material: usize) -> TraceTriangle {
    let p0 = Vec3::new(x0, y0, z0);
    let p1 = Vec3::new(x0 + size, y0, z0);
    let p2 = Vec3::new(x0, y0 + size, z0);
    let n = Vec3::Z;
    TraceTriangle {
        p: [p0, p1, p2],
        n: [n, n, n],
        face_normal: n,
        material,
    }
}

/// Verifies `build_gpu_bvh` handles an empty triangle slice without panicking and returns empty buffers.
#[test]
fn gpu_bvh_handles_empty_input() {
    let (nodes, order, max_depth) = build_gpu_bvh(&[]);
    assert!(nodes.is_empty());
    assert!(order.is_empty());
    assert_eq!(max_depth, 0);
    let ray = Ray::new(Vec3::ZERO, Vec3::Z);
    assert_eq!(
        measure_bvh_ray_stats(&nodes, &[], &order, &ray),
        (0, 0, None)
    );
}

/// Verifies `build_gpu_bvh` produces a single leaf for inputs at or below `LEAF_SIZE` and splits larger sets.
#[test]
fn gpu_bvh_leaf_and_inner_node_invariants() {
    let small: Vec<TraceTriangle> = (0..LEAF_SIZE)
        .map(|i| make_triangle(i as f64 * 2.0, 0.0, 0.0, 1.0, 0))
        .collect();
    let (nodes, order, max_depth) = build_gpu_bvh(&small);
    assert_eq!(nodes.len(), 1);
    assert!(nodes[0].is_leaf());
    assert_eq!(nodes[0].count() as usize, LEAF_SIZE);
    assert_eq!(order.len(), LEAF_SIZE);
    assert_eq!(max_depth, 0);

    let larger: Vec<TraceTriangle> = (0..24)
        .map(|i| make_triangle(i as f64 * 2.0, (i % 3) as f64, 0.0, 1.0, 0))
        .collect();
    let (nodes2, order2, depth2) = build_gpu_bvh(&larger);
    assert!(nodes2.len() > 1);
    assert!(!nodes2[0].is_leaf());
    assert!(depth2 >= 1);
    let mut sorted = order2.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, (0..24u32).collect::<Vec<_>>());
}

/// Verifies SAH helper functions compute exact half-area, choose the separated axis, and partition bins cleanly.
#[test]
fn gpu_bvh_sah_split_and_partition_separate_clusters() {
    let unit = Aabb {
        min: Vec3::ZERO,
        max: Vec3::new(2.0, 3.0, 4.0),
    };
    assert!((aabb_half_area(&unit) - 26.0).abs() < 1e-12);

    let tris: Vec<TraceTriangle> = (0..8)
        .map(|i| {
            let x = if i < 4 {
                i as f64 * 0.1
            } else {
                10.0 + i as f64 * 0.1
            };
            make_triangle(x, 0.0, 0.0, 0.05, 0)
        })
        .collect();
    let boxes: Vec<Aabb> = tris.iter().map(|t| Aabb::around(t.p)).collect();
    let centres: Vec<Vec3> = boxes.iter().map(Aabb::centre).collect();
    let mut items: Vec<u32> = (0..8).collect();
    let cbounds = Aabb::around(centres.iter().copied());
    let csize = cbounds.size();
    let cmin = [cbounds.min.x, cbounds.min.y, cbounds.min.z];
    let cext = [csize.x, csize.y, csize.z];

    let (axis, split_bin) = find_best_sah_split(&items, &boxes, &centres, cmin, cext)
        .expect("separated X clusters must yield an SAH split");
    assert_eq!(axis, 0);
    let mid = partition_by_sah_bin(
        &mut items, &centres, cmin[axis], cext[axis], axis, split_bin,
    );
    assert_eq!(mid, 4);
}

/// Verifies `ray_slab_enter` and `measure_bvh_ray_stats` find the exact nearest hit distance and miss outside bounds.
#[test]
fn gpu_bvh_ray_traversal_matches_nearest_triangle() {
    let tris = vec![
        make_triangle(-0.5, -0.5, 5.0, 2.0, 0),
        make_triangle(-0.5, -0.5, 2.0, 2.0, 0),
        make_triangle(10.0, 10.0, 2.0, 1.0, 0),
        make_triangle(-0.5, -0.5, 8.0, 2.0, 0),
        make_triangle(20.0, 0.0, 2.0, 1.0, 0),
    ];
    let (nodes, order, _) = build_gpu_bvh(&tris);
    let hit_ray = Ray::new(Vec3::new(0.0, 0.0, 0.0), Vec3::Z);
    let (aabb_tests, tri_tests, hit_t) = measure_bvh_ray_stats(&nodes, &tris, &order, &hit_ray);
    assert!(aabb_tests >= 1);
    assert!(tri_tests >= 1);
    let t = hit_t.expect("ray must hit nearest triangle at z=2");
    assert!((t - 2.0).abs() < 1e-6);

    let miss_ray = Ray::new(Vec3::new(-50.0, -50.0, 0.0), Vec3::Z);
    let (_, _, miss_t) = measure_bvh_ray_stats(&nodes, &tris, &order, &miss_ray);
    assert!(miss_t.is_none());

    let node = GpuBvhNode {
        bmin: [0.0, 0.0, 2.0],
        left_or_start: 0,
        bmax: [1.0, 1.0, 3.0],
        right_or_count: 0x8000_0001,
    };
    let parallel_inside = Ray::new(Vec3::new(0.5, 0.5, 0.0), Vec3::Z);
    let inv = Vec3::new(f64::INFINITY, f64::INFINITY, 1.0);
    assert_eq!(ray_slab_enter(&parallel_inside, inv, &node), Some(2.0));
    let parallel_outside = Ray::new(Vec3::new(2.0, 0.5, 0.0), Vec3::Z);
    assert_eq!(ray_slab_enter(&parallel_outside, inv, &node), None);
}

/// Verifies `pack_trace_scene` writes valid 16-byte-aligned `WGPT` headers and is byte-for-byte deterministic.
#[test]
fn pack_trace_scene_header_alignment_and_determinism() {
    let mut scene = Scene::new();
    let mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    scene.add_node(
        mesh,
        Mat4::IDENTITY,
        Material::pbr([0.7, 0.3, 0.2], 0.4, 0.0),
    );
    scene.lights.push(LightSource::Sun {
        direction: Vec3::new(0.5, 0.8, 0.3),
        lux: 40_000.0,
        color: [1.0, 0.98, 0.92],
    });
    scene.lights.push(LightSource::Point {
        position: Vec3::new(2.0, 3.0, 1.0),
        lumens: 800.0,
        range: 12.0,
        color: [1.0, 0.85, 0.6],
    });
    let trace = TraceScene::from_scene(&scene);

    let (bin1, stats1) = pack_trace_scene(&scene, &trace);
    let (bin2, _) = pack_trace_scene(&scene, &trace);
    assert_eq!(
        bin1, bin2,
        "pack_trace_scene must be byte-for-byte deterministic"
    );

    assert_eq!(read_u32_le(&bin1, 0), MAGIC);
    assert_eq!(read_u32_le(&bin1, 1), VERSION);
    assert_eq!(read_u32_le(&bin1, 2) as usize, stats1.bvh_node_count);
    assert_eq!(read_u32_le(&bin1, 3) as usize, stats1.tri_count);
    assert_eq!(read_u32_le(&bin1, 4) as usize, stats1.mat_count);
    assert_eq!(read_u32_le(&bin1, 5) as usize, stats1.light_count);
    assert_eq!(read_u32_le(&bin1, 8), 1024);
    assert_eq!(read_u32_le(&bin1, 18) as usize, bin1.len());

    // Every section offset (words 10..18) must be 16-byte aligned and monotonically increasing.
    let mut prev = 0u32;
    for w in 10..18 {
        let off = read_u32_le(&bin1, w);
        assert_eq!(
            off % 16,
            0,
            "section offset at word {w} must be 16-byte aligned"
        );
        assert!(
            off > prev,
            "section offset at word {w} must advance monotonically"
        );
        prev = off;
    }
    assert!(bin1.len() as u32 > prev);
}

/// Verifies empty packing helpers always emit valid minimum non-zero WGSL storage buffers.
#[test]
fn empty_scene_packing_emits_valid_minimum_buffers() {
    let scene = Scene::new();
    let trace = TraceScene::from_scene(&scene);
    assert_eq!(pack_bvh_nodes(&[]).len(), 32);
    assert_eq!(pack_triangles(&[], &[], &[]).len(), 112);
    let (mat_b, fresnel_b, lut_cnt, counts) = pack_materials_and_fresnel_luts(&[], &[]);
    assert_eq!(mat_b.len(), 128);
    assert_eq!(fresnel_b.len(), 16);
    assert_eq!(lut_cnt, 0);
    assert_eq!(counts, [0; 9]);
    assert_eq!(pack_analytic_lights(&[]).len(), 80);
    assert_eq!(pack_ess_lut(&trace).len(), 1024 * 4);
    assert_eq!(pack_ies_profiles(&trace).len(), 16);
}

/// Verifies `compute_casts_shadow_flags` marks emissive unlit surfaces non-shadow-casting while skipping promoted bulbs.
#[test]
fn compute_casts_shadow_flags_handles_unlit_emissive_and_promoted_bulb() {
    let mut scene = Scene::new();
    let cube = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let bulb_mesh = scene.add_mesh(Mesh::sphere(0.05, 6, 8));
    let mut bulb_mat = Material::pbr([1.0, 0.9, 0.7], 0.5, 0.0);
    bulb_mat.shading = Shading::Unlit;
    bulb_mat.emissive = 10.0;

    let mut panel_mat = Material::pbr([1.0, 1.0, 1.0], 0.5, 0.0);
    panel_mat.shading = Shading::Unlit;
    panel_mat.emissive = 5.0;

    // Promoted bulb centered exactly on point light should be skipped from materials.
    scene.add_node(
        bulb_mesh,
        Mat4::translation(Vec3::new(0.0, 2.0, 0.0)),
        bulb_mat,
    );
    scene.lights.push(LightSource::Point {
        position: Vec3::new(0.0, 2.0, 0.0),
        lumens: 800.0,
        range: 10.0,
        color: [1.0, 0.9, 0.7],
    });
    // Regular opaque cube casts shadows; emissive unlit panel does not.
    scene.add_node(
        cube,
        Mat4::IDENTITY,
        Material::pbr([0.5, 0.5, 0.5], 0.5, 0.0),
    );
    scene.add_node(cube, Mat4::translation(Vec3::new(3.0, 0.0, 0.0)), panel_mat);
    scene.lights.push(LightSource::Area {
        position: Vec3::new(-2.0, 2.0, 0.0),
        shape: LightShape::Rect {
            right: Vec3::X,
            up: Vec3::Y,
            width: 1.0,
            height: 1.0,
        },
        lumens: 400.0,
        range: 8.0,
        color: [1.0, 1.0, 1.0],
        axis: -Vec3::Z,
        ies: None,
    });

    let trace = TraceScene::from_scene(&scene);
    let flags = compute_casts_shadow_flags(&scene, trace.materials.len());
    assert_eq!(flags.len(), trace.materials.len());
    assert_eq!(flags, vec![true, false]);
}

/// Verifies CLI argument parsers accept valid flags, apply defaults, and reject malformed or unknown inputs.
#[test]
fn cli_argument_parsers_validate_flags_and_errors() {
    let s = |v: &[&str]| v.iter().map(|x| (*x).to_string()).collect::<Vec<_>>();

    let exp = ExportArgs::parse(&s(&[
        "--demo",
        "flagship-room",
        "--preset",
        "lamplight",
        "--width",
        "64",
        "--height",
        "40",
        "--out",
        "/tmp/out",
    ]))
    .expect("valid export args");
    assert_eq!(exp.preset, "lamplight");
    assert_eq!((exp.width, exp.height), (64, 40));
    assert_eq!(exp.out_dir, PathBuf::from("/tmp/out"));
    assert!(ExportArgs::parse(&s(&["--width", "abc"])).is_err());
    assert!(ExportArgs::parse(&s(&["--bogus"])).is_err());

    assert!(
        CompareArgs::parse(&s(&[])).is_err(),
        "--gpu must be required"
    );
    let cmp = CompareArgs::parse(&s(&[
        "--gpu",
        "/tmp/g.rgba",
        "--samples",
        "256",
        "--seed",
        "7",
        "--out-dir",
        "/tmp/d",
    ]))
    .expect("valid compare args");
    assert_eq!(cmp.samples, 256);
    assert_eq!(cmp.seed, 7);
    assert_eq!(cmp.out_dir, Some(PathBuf::from("/tmp/d")));

    let meas = MeasureArgs::parse(&s(&["--width", "128", "--height", "80", "--gi-only"]))
        .expect("valid measure args");
    assert!(meas.gi_only);
    assert_eq!((meas.width, meas.height), (128, 80));
    assert!(MeasureArgs::parse(&s(&["--unknown"])).is_err());
}

/// Verifies `mean_srgb`, `build_demo_with_preset`, `compute_camera_frame`, and `format_meta_json` produce well-formed outputs.
#[test]
fn meta_json_mean_srgb_and_preset_validation() {
    let img = RgbImage {
        width: 2,
        height: 1,
        pixels: vec![[0.2, 0.4, 0.6], [0.6, 0.8, 1.0]],
    };
    let avg = mean_srgb(&img);
    assert!((avg[0] - 0.4).abs() < 1e-12);
    assert!((avg[1] - 0.6).abs() < 1e-12);
    assert!((avg[2] - 0.8).abs() < 1e-12);

    assert!(build_demo_with_preset("flagship-room", Some("invalid-preset")).is_err());
    assert!(build_demo_with_preset("no-such-demo", None).is_err());

    let (scene, cam) =
        build_demo_with_preset("flagship-room", Some("noon")).expect("flagship noon");
    let trace = TraceScene::from_scene(&scene);
    let (_, stats) = pack_trace_scene(&scene, &trace);
    let frame = compute_camera_frame(&cam, 64, 40);
    assert!((frame.fallback_dir.length() - 1.0).abs() < 1e-6);

    let json = format_meta_json("flagship-room", "noon", 64, 40, frame, &trace, &stats);
    assert!(json.contains("\"demo\": \"flagship-room\""));
    assert!(json.contains("\"preset\": \"noon\""));
    assert!(stats.tri_count > 62_530);
    assert!(json.contains(&format!("\"triCount\": {}", stats.tri_count)));
    assert!(stats.fresnel_lut_count >= 1);
    assert!(json.contains(&format!("\"fresnelLutCount\": {}", stats.fresnel_lut_count)));
}

/// Verifies `pack_trace_scene` carries outdoor `InstanceSet` alpha-test cutoffs
/// (`Material.v7.y`) and per-layer `casts_shadow` flags into `WGPT` material records.
#[test]
fn pack_trace_scene_preserves_outdoor_alpha_cutoffs_and_shadow_flags() {
    use simbiguity_math::Quat;
    use simbiguity_render::scene::{InstanceSet, InstanceTransform, Maps, Texture};
    const FOLIAGE_ALPHA_CUTOFF: f32 = 0.45;

    let mut scene = Scene::new();
    let leaf_tex = scene.add_texture(Texture {
        width: 4,
        height: 4,
        pixels: (0..16)
            .flat_map(|i| {
                if i % 2 == 0 {
                    [40u8, 120, 35, 255]
                } else {
                    [0, 0, 0, 0]
                }
            })
            .collect(),
        srgb: true,
    });
    let quad = scene.add_mesh(Mesh::cuboid(Vec3::new(0.6, 0.6, 0.05)));
    scene.instance_sets.push(InstanceSet {
        mesh: quad,
        material: Material::textured(
            Maps {
                albedo: Some(leaf_tex),
                ..Maps::NONE
            },
            0.7,
            0.0,
        ),
        transforms: vec![InstanceTransform {
            translation: Vec3::new(0.0, 1.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: 1.0,
            tint: [1.0; 4],
        }],
        lods: Vec::new(),
        impostor: None,
        casts_shadow: true,
    });

    let trace = TraceScene::from_scene(&scene);
    assert!(trace.triangles.len() >= 2);
    assert!(
        trace
            .alpha_cutoffs()
            .iter()
            .any(|&c| (c - FOLIAGE_ALPHA_CUTOFF).abs() < 1e-6),
        "expected foliage alpha_cutoff in TraceScene"
    );

    let (bin, stats) = pack_trace_scene(&scene, &trace);
    assert!(stats.mat_count >= 1);
    let mat_off = read_u32_le(&bin, 12) as usize;
    let alpha_word_off = mat_off + 29 * 4;
    let packed_alpha = f32::from_le_bytes(
        bin[alpha_word_off..alpha_word_off + 4]
            .try_into()
            .expect("4 bytes"),
    );
    assert!(
        (packed_alpha - FOLIAGE_ALPHA_CUTOFF).abs() < 1e-6,
        "expected Material.v7.y alpha_cutoff={FOLIAGE_ALPHA_CUTOFF}, got {packed_alpha}"
    );
}
