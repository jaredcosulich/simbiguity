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
use simbiguity_core::Simulation;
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

fn count_glacier_state_diffs(
    a: &simbiguity_glaciers::GlacierState,
    b: &simbiguity_glaciers::GlacierState,
) -> usize {
    let mut diffs = 0usize;
    diffs += usize::from(a.width != b.width);
    diffs += usize::from(a.height != b.height);
    diffs += usize::from(a.cell_size.to_bits() != b.cell_size.to_bits());
    diffs += usize::from(a.time_s.to_bits() != b.time_s.to_bits());
    diffs += usize::from(a.substeps_last_step != b.substeps_last_step);
    diffs += usize::from(a.initial_volume_m3.to_bits() != b.initial_volume_m3.to_bits());
    diffs += usize::from(
        a.cumulative_mass_balance_m3.to_bits() != b.cumulative_mass_balance_m3.to_bits(),
    );
    diffs +=
        usize::from(a.calving_outflow_volume_m3.to_bits() != b.calving_outflow_volume_m3.to_bits());
    for (sa, sb) in [
        (&a.bed, &b.bed),
        (&a.thickness, &b.thickness),
        (&a.surface_vx, &b.surface_vx),
        (&a.surface_vz, &b.surface_vz),
        (&a.basal_sliding, &b.basal_sliding),
        (&a.abrasion_rate, &b.abrasion_rate),
        (&a.mass_balance, &b.mass_balance),
    ] {
        diffs += sa.len().abs_diff(sb.len());
        diffs += sa
            .iter()
            .zip(sb.iter())
            .filter(|(x, y)| x.to_bits() != y.to_bits())
            .count();
    }
    diffs
}

fn view_readout_bytes(view: &GlacierView) -> &[u8] {
    unsafe { std::slice::from_raw_parts(view.text_ptr(), view.text_len()) }
}

fn byte_diff_count(a: &[u8], b: &[u8]) -> usize {
    a.len().abs_diff(b.len()) + a.iter().zip(b.iter()).filter(|(x, y)| x != y).count()
}

/// Target acceptance test: verifies `GlacierView::new_uncached` matches
/// `GlacierView::legacy_new` with 0 differing fingerprint, first wire bytes,
/// surface texture bytes, readout text, and terminus history across all three
/// presets plus shared-link `set_climate` + `advance` flows.
#[test]
fn glaciers_boot_matches_legacy_boot() {
    for kind in [SceneKind::Grow, SceneKind::Retreat, SceneKind::Carve] {
        let mut new_view = GlacierView::new_uncached(kind).expect("new_uncached builds");
        let mut old_view = GlacierView::legacy_new(kind).expect("legacy_new builds");

        assert_eq!(
            new_view.fingerprint(),
            old_view.fingerprint(),
            "{kind:?}: fingerprint mismatch"
        );
        assert_eq!(
            new_view.history, old_view.history,
            "{kind:?}: terminus history mismatch"
        );

        let new_wire_len = new_view.write_wire().expect("new wire");
        let old_wire_len = old_view.write_wire().expect("old wire");
        assert_eq!(new_wire_len, old_wire_len, "{kind:?}: wire len mismatch");
        assert_eq!(
            byte_diff_count(new_view.wire_bytes(), old_view.wire_bytes()),
            0,
            "{kind:?}: wire bytes mismatch"
        );
        assert_eq!(
            byte_diff_count(
                &new_view.scene.textures[3].pixels,
                &old_view.scene.textures[3].pixels,
            ),
            0,
            "{kind:?}: surface texture mismatch"
        );
        assert_eq!(
            byte_diff_count(view_readout_bytes(&new_view), view_readout_bytes(&old_view)),
            0,
            "{kind:?}: readout text mismatch"
        );

        // Shared-link sequence: set_climate then advance.
        new_view
            .set_climate_params(2740.0, 0.007, 1.2)
            .expect("new climate");
        old_view
            .set_climate_params(2740.0, 0.007, 1.2)
            .expect("old climate");
        new_view.advance_years(25.0);
        old_view.advance_years(25.0);
        assert_eq!(
            new_view.fingerprint(),
            old_view.fingerprint(),
            "{kind:?}: post-link fingerprint mismatch"
        );
        new_view.write_wire().expect("new link wire");
        old_view.write_wire().expect("old link wire");
        assert_eq!(
            byte_diff_count(new_view.wire_bytes(), old_view.wire_bytes()),
            0,
            "{kind:?}: post-link wire mismatch"
        );
        assert_eq!(
            byte_diff_count(
                &new_view.scene.textures[3].pixels,
                &old_view.scene.textures[3].pixels,
            ),
            0,
            "{kind:?}: post-link texture mismatch"
        );
        assert_eq!(
            new_view.history, old_view.history,
            "{kind:?}: post-link history mismatch"
        );
    }

    // Also exercise C-ABI shared-link path (`glaciers_new` + `glaciers_set_climate` + `glaciers_advance`).
    let h = glaciers_new(0);
    assert_ne!(h, 0);
    let mut ref_view = GlacierView::legacy_new(SceneKind::Grow).expect("legacy grow");
    assert_eq!(glaciers_fingerprint(h), ref_view.fingerprint());
    assert_eq!(glaciers_set_climate(h, 2760.0, 0.0068, 0.8), 0);
    ref_view
        .set_climate_params(2760.0, 0.0068, 0.8)
        .expect("ref climate");
    assert_eq!(glaciers_advance(h, 15.0), 0);
    ref_view.advance_years(15.0);
    assert_eq!(glaciers_fingerprint(h), ref_view.fingerprint());
    glaciers_free(h);
}

/// Target acceptance test: verifies warmed glacier state and every diagnostic
/// field word match the legacy spin-up bit for bit across all three presets,
/// both immediately after spin-up and after 50 live years of `advance_years`.
#[test]
fn glaciers_warm_state_matches_legacy_warm_state() {
    for kind in [SceneKind::Grow, SceneKind::Retreat, SceneKind::Carve] {
        let (g_new, hf_new, init_new, hist_new) =
            crate::presets::spin_up_preset_glacier(kind).expect("new spin-up");
        let (g_old, hf_old, init_old, hist_old) =
            crate::presets::spin_up_preset_glacier_legacy(kind).expect("legacy spin-up");

        assert_eq!(
            count_glacier_state_diffs(g_new.state(), g_old.state()),
            0,
            "{kind:?}/warm: differing glacier state or diagnostic words"
        );
        assert_eq!(hf_new.heights, hf_old.heights, "{kind:?}: hf heights");
        assert_eq!(init_new, init_old, "{kind:?}: initial_bed");
        assert_eq!(hist_new, hist_old, "{kind:?}: history");

        let mut v_new = GlacierView::new_uncached(kind).expect("new view");
        let mut v_old = GlacierView::legacy_new(kind).expect("legacy view");
        v_new.advance_years(50.0);
        v_old.advance_years(50.0);
        assert_eq!(
            count_glacier_state_diffs(v_new.glacier.state(), v_old.glacier.state()),
            0,
            "{kind:?}/+50yr: differing glacier state or diagnostic words"
        );
        assert_eq!(v_new.history, v_old.history, "{kind:?}/+50yr: history");
    }
}

/// Verifies `has_bed_carving` distinguishes uncarved, raised, empty, and carved
/// bedrock profiles.
#[test]
fn has_bed_carving_detects_carved_and_uncarved_beds() {
    assert!(!crate::presets::has_bed_carving(&[], &[]));
    assert!(!crate::presets::has_bed_carving(
        &[2000.0, 2100.0],
        &[2000.0, 2100.0]
    ));
    assert!(!crate::presets::has_bed_carving(
        &[2005.0, 2100.0],
        &[2000.0, 2100.0]
    ));
    assert!(crate::presets::has_bed_carving(
        &[2000.0, 2099.5],
        &[2000.0, 2100.0]
    ));
}

/// Prints a per-phase native boot timing breakdown (spin-up with total/max
/// substeps, `refresh_diagnostics` time, carving time, ground/clipmap, texture
/// bake, and separate lighting/readouts/wire timings) for all three presets.
#[test]
#[ignore]
fn glaciers_boot_phase_breakdown() {
    use std::time::Instant;

    use crate::presets::{
        preset_glacier_params, record_terminus, seed_thickness_above_ela, TerminusRecord,
        CELL_SIZE_M, GRID_N,
    };
    use crate::valley::{apply_carving_step, build_valley_heightfield};
    use simbiguity_glaciers::{Boundary, Glacier};

    for kind in [SceneKind::Grow, SceneKind::Retreat, SceneKind::Carve] {
        let t_spin = Instant::now();
        let mut hf = build_valley_heightfield(kind);
        let initial_bed = hf.heights.clone();
        let params = preset_glacier_params(kind);
        let mut glacier =
            Glacier::with_params(GRID_N, GRID_N, &hf.heights, CELL_SIZE_M, params).expect("init");
        glacier.set_boundary(Boundary::OpenEnds);
        let mut history: Vec<TerminusRecord> = vec![];
        let ela = glacier.effective_ela();
        let mut total_substeps = 0usize;
        let mut max_substeps = 0usize;
        let mut diag_ms = 0.0f64;
        let mut carving_ms = 0.0f64;

        let mut step_no_diag = |g: &mut Glacier, years: f64| {
            g.step_years_without_diagnostics(years);
            let s = g.state().substeps_last_step;
            total_substeps += s;
            max_substeps = max_substeps.max(s);
        };
        let mut timed_diag = |g: &mut Glacier| {
            let td = Instant::now();
            g.refresh_diagnostics_now();
            diag_ms += td.elapsed().as_secs_f64() * 1000.0;
        };

        match kind {
            SceneKind::Grow => {
                let seed_h = seed_thickness_above_ela(&hf.heights, ela, 0.14, 55.0);
                glacier.set_thickness(&seed_h).expect("seed");
                for _ in 0..26 {
                    step_no_diag(&mut glacier, 5.0);
                }
                timed_diag(&mut glacier);
                record_terminus(&mut history, &glacier, glacier.elapsed_years());
            }
            SceneKind::Retreat => {
                let seed_h = seed_thickness_above_ela(&hf.heights, ela, 0.16, 65.0);
                glacier.set_thickness(&seed_h).expect("seed");
                for _ in 0..28 {
                    step_no_diag(&mut glacier, 5.0);
                }
                record_terminus(&mut history, &glacier, 0.0);
                let warming_target = kind.default_warming();
                for step in 1..=5 {
                    let yr = (step as f64) * 20.0;
                    glacier
                        .set_climate(warming_target * (yr / 100.0), 1.0)
                        .expect("climate");
                    step_no_diag(&mut glacier, 10.0);
                    step_no_diag(&mut glacier, 10.0);
                    record_terminus(&mut history, &glacier, yr);
                }
                timed_diag(&mut glacier);
            }
            SceneKind::Carve => {
                let seed_h = seed_thickness_above_ela(&hf.heights, ela, 0.16, 60.0);
                glacier.set_thickness(&seed_h).expect("seed");
                for _ in 0..16 {
                    step_no_diag(&mut glacier, 5.0);
                }
                for _ in 0..32 {
                    step_no_diag(&mut glacier, 5.0);
                    timed_diag(&mut glacier);
                    let tc = Instant::now();
                    apply_carving_step(&mut glacier, &mut hf, 5.0, 720.0);
                    carving_ms += tc.elapsed().as_secs_f64() * 1000.0;
                }
                record_terminus(&mut history, &glacier, glacier.elapsed_years());
            }
        }
        let spin_ms = t_spin.elapsed().as_secs_f64() * 1000.0;

        let t1 = Instant::now();
        let mut scene = simbiguity_render::Scene::new();
        simbiguity_render::Look::realistic().apply_to_scene(&mut scene);
        let clip_cfg = simbiguity_render::ClipmapConfig {
            grid_size: 36,
            levels: 5,
            base_spacing: 0.46,
            min_height: -2.0,
            max_height: 16.0,
        };
        simbiguity_render::attach_layered_ground(&mut scene, clip_cfg, 260.0, 0.50, 64, 128, 706);
        let surface_tex = crate::textures::create_surface_texture(&mut scene);
        let ghf = crate::ground::GlacierGroundHeightfield {
            glacier: &glacier,
            initial_bed: &initial_bed,
            history: &history,
            kind,
            hide_ice: false,
            has_carving: crate::presets::has_bed_carving(glacier.bed(), &initial_bed),
        };
        if let Some(t) = scene.terrain.as_mut() {
            t.clipmap.update_layered(0.0, 0.0, &ghf);
        }
        let ground_ms = t1.elapsed().as_secs_f64() * 1000.0;

        let t2 = Instant::now();
        crate::textures::bake_glacier_texture(
            &mut scene,
            surface_tex,
            kind,
            &glacier,
            &initial_bed,
            &history,
            false,
        );
        let tex_ms = t2.elapsed().as_secs_f64() * 1000.0;

        let t_light = Instant::now();
        crate::lighting::apply_alpine_lighting(&mut scene);
        let lighting_ms = t_light.elapsed().as_secs_f64() * 1000.0;

        let t_read = Instant::now();
        let mut readouts = String::new();
        crate::readouts::format_readouts(
            kind,
            &glacier,
            &initial_bed,
            &history,
            false,
            &mut readouts,
        );
        std::hint::black_box(readouts.len());
        let readouts_ms = t_read.elapsed().as_secs_f64() * 1000.0;

        let t_full = Instant::now();
        let mut view = GlacierView::new_uncached(kind).expect("full view");
        let t_wire = Instant::now();
        let wire_len = view.write_wire().expect("wire");
        let wire_ms = t_wire.elapsed().as_secs_f64() * 1000.0;
        let total_ms = t_full.elapsed().as_secs_f64() * 1000.0;

        println!(
            "{kind:?}: spin_up={spin_ms:.2} ms (total_substeps={total_substeps}, max_substeps={max_substeps}, refresh_diagnostics={diag_ms:.2} ms, carving={carving_ms:.2} ms), ground+clipmap={ground_ms:.2} ms, tex={tex_ms:.2} ms, lighting={lighting_ms:.2} ms, readouts={readouts_ms:.2} ms, wire={wire_ms:.2} ms ({wire_len} B), full_new+wire={total_ms:.2} ms"
        );
    }
}

/// Target acceptance test: same-run interleaved native ratio of uncached
/// `GlacierView::new` to `GlacierView::legacy_new` on `Grow` stays `<= 0.5`.
#[test]
#[ignore = "same_run_ratio"]
fn glaciers_boot_cost_ratio() {
    // Warm CPU frequency scaling and caches before measuring.
    let _ = std::hint::black_box(GlacierView::new_uncached(SceneKind::Grow).expect("warm new"));
    let _ = std::hint::black_box(GlacierView::legacy_new(SceneKind::Grow).expect("warm legacy"));

    const MAX_RATIO: f64 = 0.5;
    let measurement = measure_interleaved_ratio(
        7,
        || {
            let v = GlacierView::new_uncached(SceneKind::Grow).expect("new_uncached");
            std::hint::black_box(v.fingerprint());
        },
        || {
            let v = GlacierView::legacy_new(SceneKind::Grow).expect("legacy_new");
            std::hint::black_box(v.fingerprint());
        },
    );
    if let Err(msg) = check_ratio_budget(
        &measurement,
        MAX_RATIO,
        cfg!(not(coverage)),
        "glaciers_boot_cost_ratio",
    ) {
        panic!("{msg}");
    }
}
