//! Unit tests for `simbiguity-glaciers-wasm`: presets, V-to-U carving,
//! warming-century retreat history, JSON readouts, textures, meshes, and
//! deterministic C-ABI exports.

use crate::{
    glaciers_abi_version, glaciers_advance, glaciers_fingerprint, glaciers_free,
    glaciers_last_error_len, glaciers_last_error_ptr, glaciers_mesh_count,
    glaciers_mesh_indices_len, glaciers_mesh_surface_len, glaciers_mesh_version,
    glaciers_mesh_vertices_len, glaciers_new, glaciers_orbit, glaciers_readouts,
    glaciers_scene_wire, glaciers_set_climate, glaciers_set_hide_ice, glaciers_text_ptr,
    glaciers_texture_count, glaciers_texture_height, glaciers_texture_pixels_len,
    glaciers_texture_srgb, glaciers_texture_width, glaciers_wire_ptr, glaciers_zoom, GlacierView,
    SceneKind, ABI_VERSION, GLACIER_TEX_SIZE,
};
use simbiguity_core::timing::{check_ratio_budget, measure_interleaved_ratio};
use simbiguity_render::{
    encode_frame, wire_asset_payload_bytes, CommandBuffer, FrameBuf, SceneMirror,
};

/// All three presets construct cleanly with non-empty glacier ice, meshes,
/// upsampled sRGB textures, valid encoded command buffers, and JSON readouts.
#[test]
fn all_three_presets_construct_and_encode() {
    for kind in [SceneKind::Grow, SceneKind::Retreat, SceneKind::Carve] {
        let mut view = GlacierView::new(kind).expect("preset builds");
        assert!(
            view.glacier.max_thickness() > 20.0,
            "{kind:?} should have visible ice"
        );
        assert!(
            view.scene.terrain.is_some(),
            "{kind:?} should attach layered clipmap terrain"
        );
        assert!(
            view.scene.atmosphere.is_some(),
            "{kind:?} should attach physical outdoor atmosphere"
        );
        assert_eq!(view.scene.meshes.len(), 2);
        assert_eq!(view.scene.textures.len(), 4);
        assert_eq!(view.scene.textures[3].width, GLACIER_TEX_SIZE);
        assert!(view.scene.textures[3].srgb);

        let wire_len = view.write_wire().expect("scene wire writes");
        assert!(wire_len > 12, "{kind:?} wire frame should not be empty");
        assert!(!view.wire_ptr().is_null());
        let mut mirror = SceneMirror::new();
        mirror.apply(view.wire_bytes()).expect("mirror applies");
        let mut buf = FrameBuf::new();
        let mut out = CommandBuffer::new();
        encode_frame(
            mirror.scene(),
            mirror.camera(),
            640,
            480,
            &mut buf,
            &mut out,
        );
        assert!(
            out.words().len() > 10,
            "{kind:?} command buffer should not be empty"
        );
        assert!(view.text_len() > 100);
        let json = std::str::from_utf8(unsafe {
            std::slice::from_raw_parts(view.text_ptr(), view.text_len())
        })
        .expect("utf8 readouts");
        assert!(json.contains(kind.slug()));
    }
}

/// Retreat preset records dated historical terminus markers that move strictly
/// up-valley across the warming century; Carve preset widens and deepens the
/// sharp V-gorge into a carved U-trough.
#[test]
fn retreat_history_and_carve_trough_invariants() {
    let retreat = GlacierView::new(SceneKind::Retreat).expect("retreat builds");
    assert!(
        retreat.history.len() >= 5,
        "expected >= 5 terminus history snapshots, got {}",
        retreat.history.len()
    );
    let first = retreat.history.first().expect("first");
    let last = retreat.history.last().expect("last");
    assert!(
        last.bed_elevation_m > first.bed_elevation_m && last.x_m < first.x_m,
        "expected retreat up-valley: first={first:?}, last={last:?}"
    );

    let mut carve = GlacierView::new(SceneKind::Carve).expect("carve builds");
    let max_cut_before: f64 = carve
        .initial_bed
        .iter()
        .zip(carve.glacier.bed().iter())
        .map(|(b0, b)| b0 - b)
        .fold(0.0, f64::max);
    assert!(
        max_cut_before > 30.0,
        "carve preset should visibly carve the V-gorge (> 30 m), got {max_cut_before:.1} m"
    );

    let v_before = carve.mesh_version();
    carve.set_hide_ice(true);
    assert!(carve.hide_ice);
    assert!(carve.mesh_version() > v_before);
    carve.advance_years(10.0);
    let max_cut_after: f64 = carve
        .initial_bed
        .iter()
        .zip(carve.glacier.bed().iter())
        .map(|(b0, b)| b0 - b)
        .fold(0.0, f64::max);
    assert!(max_cut_after >= max_cut_before);
}

/// Flat C-ABI exports (`glaciers_*`) validate handles/codes, report errors,
/// advance deterministically, and expose matching fingerprints across runs.
#[test]
fn c_abi_lifecycle_errors_and_determinism() {
    assert_eq!(glaciers_abi_version(), ABI_VERSION);
    assert_eq!(glaciers_new(99), 0);
    assert!(glaciers_last_error_len() > 0);
    assert!(!glaciers_last_error_ptr().is_null());
    assert_eq!(glaciers_advance(0, 5.0), -1);

    let h1 = glaciers_new(0);
    let h2 = glaciers_new(0);
    assert_ne!(h1, 0);
    assert_ne!(h2, 0);
    assert_eq!(glaciers_fingerprint(h1), glaciers_fingerprint(h2));

    assert_eq!(glaciers_mesh_count(h1), 2);
    assert!(glaciers_mesh_vertices_len(h1, 0) > 0);
    assert!(glaciers_mesh_indices_len(h1, 0) > 0);
    assert_eq!(glaciers_texture_count(h1), 4);
    assert_eq!(glaciers_texture_width(h1, 3), GLACIER_TEX_SIZE);
    assert_eq!(glaciers_texture_height(h1, 3), GLACIER_TEX_SIZE);
    assert_eq!(glaciers_texture_srgb(h1, 3), 1);
    assert_eq!(
        glaciers_texture_pixels_len(h1, 3),
        (GLACIER_TEX_SIZE * GLACIER_TEX_SIZE * 4) as usize
    );

    let mv0 = glaciers_mesh_version(h1);
    assert_eq!(glaciers_set_climate(h1, 2750.0, 0.007, 0.5), 0);
    assert_eq!(glaciers_set_climate(h2, 2750.0, 0.007, 0.5), 0);
    assert_eq!(glaciers_set_climate(h1, f64::NAN, 0.007, 0.0), -1);
    assert!(glaciers_mesh_version(h1) > mv0);

    assert_eq!(glaciers_advance(h1, 10.0), 0);
    assert_eq!(glaciers_advance(h2, 10.0), 0);
    assert_eq!(glaciers_fingerprint(h1), glaciers_fingerprint(h2));

    assert_eq!(glaciers_set_hide_ice(h1, 1), 0);
    assert_eq!(glaciers_mesh_surface_len(0, 0), 0);
    assert!(glaciers_mesh_surface_len(h1, 0) <= glaciers_mesh_vertices_len(h1, 0));
    assert_eq!(glaciers_mesh_surface_len(h1, 99), 0);
    assert_eq!(glaciers_orbit(h1, 0.1, -0.05), 0);
    assert_eq!(glaciers_zoom(h1, 0.9), 0);
    assert!(glaciers_scene_wire(h1) > 12);
    assert!(!glaciers_wire_ptr(h1).is_null());
    assert!(glaciers_readouts(h1) > 0);
    assert!(!glaciers_text_ptr(h1).is_null());

    glaciers_free(h1);
    glaciers_free(h2);
}

/// `SceneKind` default climate helpers (`default_ela`, `default_gradient`,
/// `default_warming`) return physically bounded values and
/// `GlacierView::set_climate_params` updates the glacier and bumps mesh version.
#[test]
fn scene_kind_defaults_and_set_climate_params() {
    for kind in [SceneKind::Grow, SceneKind::Retreat, SceneKind::Carve] {
        assert!(kind.default_ela() > 2500.0 && kind.default_ela() < 3000.0);
        assert!(kind.default_gradient() > 0.004 && kind.default_gradient() < 0.01);
        assert!(kind.default_warming().is_finite());
    }
    assert!(SceneKind::Retreat.default_warming() > 2.0);

    let mut view = GlacierView::new(SceneKind::Grow).expect("grow builds");
    let full_mesh = crate::geometry::build_glacier_mesh(&view.glacier, false);
    let bed_mesh = crate::geometry::build_glacier_mesh(&view.glacier, true);
    assert_eq!(full_mesh.vertices.len(), bed_mesh.vertices.len());
    assert!(full_mesh.vertices.iter().all(|v| v.is_finite()));
    let f_w2r: fn(simbiguity_math::Vec3) -> simbiguity_math::Vec3 = crate::presets::world_to_render;
    let mapped = core::hint::black_box(f_w2r)(simbiguity_math::Vec3::new(0.0, 2000.0, 0.0));
    assert!(mapped.x.is_finite() && mapped.y.is_finite() && mapped.z.is_finite());
    let f_cam: fn(SceneKind) -> simbiguity_render::OrbitCamera = crate::lighting::preset_camera;
    for kind in [SceneKind::Grow, SceneKind::Retreat, SceneKind::Carve] {
        let cam = core::hint::black_box(f_cam)(kind);
        assert!(cam.distance > 15.0 && cam.pitch > 0.0);
    }
    let f_light: fn(&mut simbiguity_render::Scene) = crate::lighting::apply_alpine_lighting;
    core::hint::black_box(f_light)(&mut view.scene);
    assert!(view.scene.atmosphere.is_some() && view.scene.lights.len() >= 2);
    let v0 = view.mesh_version();
    view.set_climate_params(2950.0, 0.0075, 1.5)
        .expect("climate updates");
    assert!(view.mesh_version() > v0);
    assert!((view.glacier.params().balance.ela_m - 2950.0).abs() < 1e-9);
    assert!(view.set_climate_params(f64::NAN, 0.006, 0.0).is_err());
}

fn fnv1a_mix_u32(acc: &mut u64, v: u32) {
    *acc ^= u64::from(v);
    *acc = acc.wrapping_mul(0x0000_0100_0000_01b3);
}

/// Computes the canonical 6-frame `grow` command-buffer FNV-1a fingerprint at
/// 640×480 (shared with `site/integration/frame-wasm.test.js`).
fn grow_six_frame_command_fingerprint() -> u64 {
    let mut view = GlacierView::new(SceneKind::Grow).expect("grow builds");
    let mut mirror = SceneMirror::new();
    let mut buf = FrameBuf::new();
    let mut out = CommandBuffer::new();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for frame in 0..6 {
        if frame == 2 || frame == 4 {
            view.advance_years(10.0);
        } else if frame > 0 {
            view.camera.orbit(0.12, -0.02);
        }
        view.write_wire().expect("write wire");
        mirror.apply(view.wire_bytes()).expect("apply wire");
        encode_frame(
            mirror.scene(),
            mirror.camera(),
            640,
            480,
            &mut buf,
            &mut out,
        );
        fnv1a_mix_u32(&mut h, out.words().len() as u32);
        for &w in out.words() {
            fnv1a_mix_u32(&mut h, w);
        }
    }
    h
}

/// All three glacier presets × 12 frames (including `advance_years` mesh/terrain
/// updates, camera orbits, and `set_hide_ice`) produce 0 differing words between
/// direct `encode_frame` and `write_wire` -> `SceneMirror::apply` -> `encode_frame`.
#[test]
fn wire_round_trip_encodes_identical_commands() {
    for kind in [SceneKind::Grow, SceneKind::Retreat, SceneKind::Carve] {
        let mut view = GlacierView::new(kind).expect("preset builds");
        let mut mirror = SceneMirror::new();
        let mut direct_buf = FrameBuf::new();
        let mut mirror_buf = FrameBuf::new();
        let mut direct_out = CommandBuffer::new();
        let mut mirror_out = CommandBuffer::new();

        for frame in 0..12 {
            match frame {
                3 | 7 | 10 => view.advance_years(10.0),
                5 => view.set_hide_ice(true),
                8 => view.set_hide_ice(false),
                1..=11 => view.camera.orbit(0.11, -0.015),
                _ => {}
            }
            view.write_wire().expect("write wire");
            mirror.apply(view.wire_bytes()).expect("apply wire");

            encode_frame(
                &view.scene,
                &view.camera,
                640,
                480,
                &mut direct_buf,
                &mut direct_out,
            );
            encode_frame(
                mirror.scene(),
                mirror.camera(),
                640,
                480,
                &mut mirror_buf,
                &mut mirror_out,
            );

            let diff = direct_out
                .words()
                .iter()
                .zip(mirror_out.words().iter())
                .filter(|(a, b)| a != b)
                .count()
                + direct_out.words().len().abs_diff(mirror_out.words().len());
            assert_eq!(
                diff, 0,
                "{kind:?} frame {frame}: wire mirror command buffer differed from direct encode"
            );
        }
    }
}

/// Camera-only frames transmit <= 2048 bytes total and 0 bulk asset payload bytes.
#[test]
fn glaciers_camera_only_wire_bytes() {
    let mut view = GlacierView::new(SceneKind::Grow).expect("grow builds");
    let mut mirror = SceneMirror::new();

    // Frame 0: full scene.
    let first_len = view.write_wire().expect("frame 0 wire");
    assert!(
        first_len > 2048,
        "full initial frame should carry scene data"
    );
    mirror.apply(view.wire_bytes()).expect("apply 0");

    // Subsequent camera-only frames must be tiny and carry 0 bulk payload bytes.
    for _ in 0..5 {
        view.camera.orbit(0.15, -0.02);
        view.camera.zoom(0.98);
        let len = view.write_wire().expect("camera-only wire");
        assert!(
            len <= 2048,
            "camera-only wire frame exceeded 2048 B budget: got {len} B"
        );
        assert_eq!(
            wire_asset_payload_bytes(view.wire_bytes()).expect("asset payload"),
            0,
            "camera-only wire frame must carry 0 bulk asset payload bytes"
        );
        mirror.apply(view.wire_bytes()).expect("apply camera-only");
    }
}

/// Interleaved ratio of `(write_wire + SceneMirror::apply + encode_frame)` to
/// direct `encode_frame` on steady-state camera-orbit glacier frames stays <= 1.10x.
#[test]
#[ignore = "same_run_ratio"]
fn glaciers_wire_frame_overhead_ratio() {
    let mut view_wire = GlacierView::new(SceneKind::Grow).expect("grow wire");
    let mut view_direct = GlacierView::new(SceneKind::Grow).expect("grow direct");
    let mut mirror = SceneMirror::new();
    let mut wire_buf = FrameBuf::new();
    let mut direct_buf = FrameBuf::new();
    let mut wire_out = CommandBuffer::new();
    let mut direct_out = CommandBuffer::new();

    // Warm up full scene snapshot and FrameBuf caches before measuring.
    view_wire.write_wire().expect("warmup wire");
    mirror.apply(view_wire.wire_bytes()).expect("warmup apply");
    encode_frame(
        mirror.scene(),
        mirror.camera(),
        640,
        480,
        &mut wire_buf,
        &mut wire_out,
    );
    encode_frame(
        &view_direct.scene,
        &view_direct.camera,
        640,
        480,
        &mut direct_buf,
        &mut direct_out,
    );

    const FRAMES_PER_SAMPLE: usize = 40;
    const MAX_RATIO: f64 = 1.10;
    let measurement = measure_interleaved_ratio(
        7,
        || {
            for _ in 0..FRAMES_PER_SAMPLE {
                view_wire.camera.orbit(0.01, 0.0);
                view_wire.write_wire().expect("timed wire");
                mirror.apply(view_wire.wire_bytes()).expect("timed apply");
                encode_frame(
                    mirror.scene(),
                    mirror.camera(),
                    640,
                    480,
                    &mut wire_buf,
                    &mut wire_out,
                );
            }
        },
        || {
            for _ in 0..FRAMES_PER_SAMPLE {
                view_direct.camera.orbit(0.01, 0.0);
                encode_frame(
                    &view_direct.scene,
                    &view_direct.camera,
                    640,
                    480,
                    &mut direct_buf,
                    &mut direct_out,
                );
            }
        },
    );
    if let Err(msg) = check_ratio_budget(
        &measurement,
        MAX_RATIO,
        cfg!(not(coverage)),
        "glaciers_wire_frame_overhead_ratio",
    ) {
        panic!("{msg}");
    }
}

/// Native golden 6-frame `grow` command-buffer FNV-1a fingerprint at 640×480
/// (including the 54-word `Look::realistic()` GPU luminance-reduction pass),
/// cross-checked against real WebAssembly execution in
/// `site/integration/frame-wasm.test.js`.
const GOLDEN_GROW_6FRAME_CMD_FP: u64 = 16282786431343426992;

/// Deterministic golden 6-frame `grow` command-buffer fingerprint verified
/// against real WebAssembly execution in `site/integration/frame-wasm.test.js`.
#[test]
fn glaciers_grow_six_frame_command_fingerprint_matches_repeat() {
    let a = grow_six_frame_command_fingerprint();
    let b = grow_six_frame_command_fingerprint();
    assert_eq!(a, GOLDEN_GROW_6FRAME_CMD_FP);
    assert_eq!(a, b);
}
