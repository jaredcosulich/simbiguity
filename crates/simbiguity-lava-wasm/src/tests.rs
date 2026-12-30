//! Unit tests for `simbiguity-lava-wasm` covering C-ABI exports, presets,
//! mesh/texture baking, readouts JSON, and deterministic fingerprints.

use std::slice;
use std::str;
use std::time::Instant;

use simbiguity_core::timing::{check_ratio_budget, measure_interleaved_ratio};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_render::{encode_frame, CommandBuffer, FrameBuf};

use crate::geometry::{build_glow_mesh, build_glow_mesh_into};
use crate::ground::LavaGroundHeightfield;
use crate::presets::{apply_volcanic_lighting, update_volcanic_point_light};
use crate::textures::{bake_lava_textures, bake_lava_textures_dirty};
use crate::{
    lava_abi_version, lava_advance, lava_commands_ptr, lava_encode, lava_fingerprint, lava_free,
    lava_last_error_len, lava_last_error_ptr, lava_mesh_count, lava_mesh_indices_len,
    lava_mesh_indices_ptr, lava_mesh_surface_len, lava_mesh_surface_ptr, lava_mesh_version,
    lava_mesh_vertices_len, lava_mesh_vertices_ptr, lava_new, lava_orbit, lava_readouts,
    lava_set_kind, lava_set_vent, lava_text_ptr, lava_texture_count, lava_texture_height,
    lava_texture_pixels_len, lava_texture_pixels_ptr, lava_texture_srgb, lava_texture_version,
    lava_texture_width, lava_zoom, LavaView, SceneKind, ABI_VERSION, LAVA_TEX_SIZE,
};

fn read_last_error() -> std::string::String {
    let ptr = lava_last_error_ptr();
    let len = lava_last_error_len();
    if ptr.is_null() || len == 0 {
        return std::string::String::new();
    }
    // SAFETY: `lava_last_error_ptr/len` point into valid thread-local UTF-8 storage.
    let bytes = unsafe { slice::from_raw_parts(ptr, len) };
    str::from_utf8(bytes).expect("valid utf8 error").into()
}

/// Verifies `SceneKind` code round-tripping, slugs, default eruption params, and vent coordinates.
#[test]
fn scene_kind_codes_and_metadata_round_trip() {
    assert_eq!(SceneKind::from_code(0), Some(SceneKind::Channel));
    assert_eq!(SceneKind::from_code(1), Some(SceneKind::Stall));
    assert_eq!(SceneKind::from_code(2), Some(SceneKind::Compare));
    assert_eq!(SceneKind::from_code(99), None);

    assert_eq!(SceneKind::Channel.slug(), "channel");
    assert_eq!(SceneKind::Stall.slug(), "stall");
    assert_eq!(SceneKind::Compare.slug(), "compare");
    assert_eq!(SceneKind::Channel.default_lava_code(), 0);
    assert!(SceneKind::Channel.default_effusion() > 0.0);
    assert_eq!(SceneKind::Stall.default_effusion(), 0.0);
    assert!(SceneKind::Compare.default_temp() > 1300.0);
    assert_ne!(
        SceneKind::Compare.primary_vent(),
        SceneKind::Compare.secondary_vent()
    );
}

/// Verifies every `lava_*` C-ABI export handles null handles and unknown codes without panicking.
#[test]
fn c_abi_handles_invalid_codes_and_null_handles_safely() {
    assert_eq!(lava_abi_version(), ABI_VERSION);
    assert_eq!(lava_new(99), 0);
    assert!(read_last_error().contains("unknown lava scene code"));

    assert_eq!(lava_advance(0, 1.0), -1);
    assert!(read_last_error().contains("null lava scene handle"));
    assert_eq!(lava_set_vent(0, 10.0, 1440.0), -1);
    assert_eq!(lava_set_kind(0, 0), -1);
    assert_eq!(lava_orbit(0, 0.1, 0.1), -1);
    assert_eq!(lava_zoom(0, 0.9), -1);
    assert_eq!(lava_mesh_version(0), 0);
    assert_eq!(lava_texture_version(0), 0);
    assert_eq!(lava_mesh_count(0), -1);
    assert!(lava_mesh_vertices_ptr(0, 0).is_null());
    assert_eq!(lava_mesh_vertices_len(0, 0), 0);
    assert!(lava_mesh_indices_ptr(0, 0).is_null());
    assert_eq!(lava_mesh_indices_len(0, 0), 0);
    assert!(lava_mesh_surface_ptr(0, 0).is_null());
    assert_eq!(lava_mesh_surface_len(0, 0), 0);
    assert_eq!(lava_texture_count(0), -1);
    assert_eq!(lava_texture_width(0, 0), 0);
    assert_eq!(lava_texture_height(0, 0), 0);
    assert_eq!(lava_texture_srgb(0, 0), -1);
    assert!(lava_texture_pixels_ptr(0, 0).is_null());
    assert_eq!(lava_texture_pixels_len(0, 0), 0);
    assert_eq!(lava_encode(0, 320, 240), -1);
    assert!(lava_commands_ptr(0).is_null());
    assert_eq!(lava_readouts(0), -1);
    assert!(lava_text_ptr(0).is_null());
    assert_eq!(lava_fingerprint(0), 0);
    lava_free(0);
}

/// Verifies full C-ABI lifecycle across all three presets: meshes, textures, frame encoding, readouts, and controls.
#[test]
fn c_abi_lifecycle_encodes_meshes_textures_readouts_and_controls() {
    for code in [0u32, 1, 2] {
        let h = lava_new(code);
        assert_ne!(h, 0, "scene {code} failed: {}", read_last_error());

        let v0 = lava_mesh_version(h);
        let tv0 = lava_texture_version(h);
        assert!(v0 >= 1);
        assert!(tv0 >= 1);
        // Meshes 0..=1 are layered clipmap meshes; mesh 2 is the glowing lava surface.
        assert_eq!(lava_mesh_count(h), 3);
        assert!(!lava_mesh_vertices_ptr(h, 2).is_null());
        assert!(lava_mesh_vertices_len(h, 2) > 0);
        assert!(!lava_mesh_indices_ptr(h, 2).is_null());
        assert!(lava_mesh_indices_len(h, 2) > 0);
        assert!(!lava_mesh_surface_ptr(h, 2).is_null());
        assert!(lava_mesh_surface_len(h, 2) > 0);

        // Textures 0..=2 are the 4x2 terrain material atlas; 3..=4 are terrain and glow textures.
        assert_eq!(lava_texture_count(h), 5);
        assert_eq!(lava_texture_width(h, 3), LAVA_TEX_SIZE);
        assert_eq!(lava_texture_height(h, 3), LAVA_TEX_SIZE);
        assert_eq!(lava_texture_srgb(h, 3), 1);
        assert!(!lava_texture_pixels_ptr(h, 3).is_null());
        assert_eq!(
            lava_texture_pixels_len(h, 3),
            (LAVA_TEX_SIZE * LAVA_TEX_SIZE * 4) as usize
        );

        let words = lava_encode(h, 640, 480);
        assert!(words > 0);
        assert!(!lava_commands_ptr(h).is_null());

        let len = lava_readouts(h);
        assert!(len > 20);
        let ptr = lava_text_ptr(h);
        assert!(!ptr.is_null());
        // SAFETY: `ptr` and `len` come directly from `lava_readouts` for live handle `h`.
        let json_str = str::from_utf8(unsafe { slice::from_raw_parts(ptr, len as usize) })
            .expect("valid utf8 readouts");
        assert!(json_str.starts_with('{') && json_str.ends_with('}'));
        assert!(json_str.contains("\"curve_t\":["));
        assert!(json_str.contains("\"curve_log_mu_basalt\":["));
        assert!(json_str.contains("\"curve_log_mu_andesite\":["));

        assert_eq!(lava_orbit(h, 0.15, -0.05), 0);
        assert_eq!(lava_zoom(h, 0.9), 0);
        assert_eq!(lava_set_vent(h, 20.0, 1450.0), 0);
        assert_eq!(lava_set_kind(h, 1), 0);
        assert_eq!(lava_set_kind(h, 99), -1);
        assert_eq!(lava_advance(h, 10.0), 0);
        assert!(lava_mesh_version(h) > v0);
        assert!(lava_texture_version(h) > tv0);

        lava_free(h);
    }
}

/// Verifies `LavaView` fingerprints are bit-deterministic and vent closing updates telemetry cleanly.
#[test]
fn lava_view_fingerprints_are_bit_deterministic_and_compare_shows_contrast() {
    let mut a = LavaView::new(SceneKind::Compare).expect("compare a");
    let mut b = LavaView::new(SceneKind::Compare).expect("compare b");
    assert_eq!(a.fingerprint(), b.fingerprint());

    a.advance_seconds(15.0);
    b.advance_seconds(15.0);
    assert_eq!(a.fingerprint(), b.fingerprint());

    // Direct set_lava_kind updates magma code and rejects unknown codes
    a.set_lava_kind(1).expect("switch to andesite");
    assert_eq!(a.lava_code, 1);
    assert!(a.set_lava_kind(99).is_err());
    a.set_lava_kind(0).expect("switch back to basalt");

    // Closing the vent updates vent_open and readouts cleanly
    a.set_vent_params(0.0, 1400.0).expect("close vent");
    assert!(!a.vent_open);
    assert!(a.refresh_readouts() > 0);
    assert!(a.encode(320, 240) > 0);
    assert!(!a.commands_ptr().is_null());
    assert!(!a.text_ptr().is_null());

    // Non-positive advance is a no-op
    let v_before = a.mesh_version();
    let tv_before = a.texture_version();
    a.advance_seconds(0.0);
    assert_eq!(a.mesh_version(), v_before);
    assert_eq!(a.texture_version(), tv_before);
}

struct StageBreakdownMs {
    step_ms: f64,
    diff_ms: f64,
    clipmap_ms: f64,
    glow_ms: f64,
    bake_ms: f64,
    light_ms: f64,
    readouts_ms: f64,
}

fn force_full_rebuild_visuals(view: &mut LavaView) {
    if let Some(slot) = view.scene.meshes.get_mut(view.glow_mesh.0 as usize) {
        *slot = build_glow_mesh(&view.primary, view.secondary.as_ref(), &view.lut);
    }
    {
        let hf = LavaGroundHeightfield {
            primary: &view.primary,
            secondary: view.secondary.as_ref(),
        };
        if let Some(t) = view.scene.terrain.as_mut() {
            t.clipmap.invalidate();
            t.clipmap.update_layered(0.0, 0.0, &hf);
        }
        view.buf.terrain_sent = None;
    }
    bake_lava_textures(
        &mut view.scene,
        view.terrain_tex,
        view.glow_tex,
        &view.primary,
        view.secondary.as_ref(),
        &view.lut,
    );
    apply_volcanic_lighting(&mut view.scene, &view.primary, view.secondary.as_ref());
    view.mesh_version = view.mesh_version.wrapping_add(1);
    view.texture_version = view.texture_version.wrapping_add(1);
    view.refresh_readouts();
}

fn timed_incremental_tick(view: &mut LavaView, dt_s: f64) -> StageBreakdownMs {
    let t0 = Instant::now();
    view.step_flows(dt_s);
    let step_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let t1 = Instant::now();
    let diff = view
        .visual_cache
        .diff_and_update(&view.primary, view.secondary.as_ref());
    let diff_ms = t1.elapsed().as_secs_f64() * 1000.0;

    let t2 = Instant::now();
    if diff.thickness_changed {
        let (r_min_x, r_min_z, r_max_x, r_max_z) = diff.render_dirty_rect();
        let hf = LavaGroundHeightfield {
            primary: &view.primary,
            secondary: view.secondary.as_ref(),
        };
        if let Some(t) = view.scene.terrain.as_mut() {
            t.clipmap
                .update_layered_region(r_min_x, r_min_z, r_max_x, r_max_z, &hf);
        }
    }
    let clipmap_ms = t2.elapsed().as_secs_f64() * 1000.0;

    let t3 = Instant::now();
    if diff.tex_changed && diff.glow_hot_active {
        if let Some(slot) = view.scene.meshes.get_mut(view.glow_mesh.0 as usize) {
            if build_glow_mesh_into(
                slot,
                &mut view.glow_scratch,
                diff.thickness_changed,
                &view.primary,
                view.secondary.as_ref(),
                &view.lut,
            ) {
                view.mesh_version = view.mesh_version.wrapping_add(1);
            }
        }
    }
    let glow_ms = t3.elapsed().as_secs_f64() * 1000.0;

    let t4 = Instant::now();
    if diff.tex_changed {
        let px_changed = bake_lava_textures_dirty(
            &mut view.scene,
            view.terrain_tex,
            view.glow_tex,
            &view.primary,
            view.secondary.as_ref(),
            &view.lut,
            view.visual_cache.dirty_cells(),
            diff.t_bounds,
        );
        if px_changed {
            view.texture_version = view.texture_version.wrapping_add(1);
        }
    }
    let bake_ms = t4.elapsed().as_secs_f64() * 1000.0;

    let t5 = Instant::now();
    if diff.tex_changed && diff.light_hot_active {
        update_volcanic_point_light(&mut view.scene, &view.primary, view.secondary.as_ref());
    }
    let light_ms = t5.elapsed().as_secs_f64() * 1000.0;

    let t6 = Instant::now();
    view.refresh_readouts();
    let readouts_ms = t6.elapsed().as_secs_f64() * 1000.0;

    StageBreakdownMs {
        step_ms,
        diff_ms,
        clipmap_ms,
        glow_ms,
        bake_ms,
        light_ms,
        readouts_ms,
    }
}

fn encode_fresh_words(view: &LavaView, width: u32, height: u32) -> std::vec::Vec<u32> {
    let mut fb = FrameBuf::new();
    let mut cmd = CommandBuffer::new();
    encode_frame(&view.scene, &view.camera, width, height, &mut fb, &mut cmd);
    cmd.words().to_vec()
}

fn assert_views_visuals_bit_identical(inc: &LavaView, full: &LavaView, step_label: &str) {
    assert_eq!(
        inc.scene.meshes.len(),
        full.scene.meshes.len(),
        "{step_label}: mesh count mismatch"
    );
    for (idx, (a, b)) in inc
        .scene
        .meshes
        .iter()
        .zip(full.scene.meshes.iter())
        .enumerate()
    {
        let a_v: std::vec::Vec<u32> = a.vertices.iter().map(|v| v.to_bits()).collect();
        let b_v: std::vec::Vec<u32> = b.vertices.iter().map(|v| v.to_bits()).collect();
        assert_eq!(a_v, b_v, "{step_label}: mesh {idx} vertices differ");
        let a_s: std::vec::Vec<u32> = a.surface.iter().map(|v| v.to_bits()).collect();
        let b_s: std::vec::Vec<u32> = b.surface.iter().map(|v| v.to_bits()).collect();
        assert_eq!(a_s, b_s, "{step_label}: mesh {idx} surface differs");
        assert_eq!(
            a.indices, b.indices,
            "{step_label}: mesh {idx} indices differ"
        );
    }

    assert_eq!(
        inc.scene.textures.len(),
        full.scene.textures.len(),
        "{step_label}: texture count mismatch"
    );
    for (idx, (a, b)) in inc
        .scene
        .textures
        .iter()
        .zip(full.scene.textures.iter())
        .enumerate()
    {
        assert_eq!(
            a.pixels, b.pixels,
            "{step_label}: texture {idx} pixels differ"
        );
    }

    let inc_atlas = inc
        .scene
        .terrain
        .as_ref()
        .expect("inc terrain")
        .clipmap
        .atlas_words();
    let full_atlas = full
        .scene
        .terrain
        .as_ref()
        .expect("full terrain")
        .clipmap
        .atlas_words();
    assert_eq!(inc_atlas, full_atlas, "{step_label}: clipmap atlas differs");

    let inc_words = encode_fresh_words(inc, 320, 240);
    let full_words = encode_fresh_words(full, 320, 240);
    if inc_words != full_words {
        let first_diff = inc_words
            .iter()
            .zip(full_words.iter())
            .position(|(a, b)| a != b);
        panic!(
            "{step_label}: encoded frame words differ: len {} vs {}, first_diff={first_diff:?}, inc_lights={:?}, full_lights={:?}, inc_slice={:?}, full_slice={:?}",
            inc_words.len(),
            full_words.len(),
            inc.scene.lights,
            full.scene.lights,
            first_diff.map(|i| &inc_words[i.saturating_sub(2)..(i + 4).min(inc_words.len())]),
            first_diff.map(|i| &full_words[i.saturating_sub(2)..(i + 4).min(full_words.len())]),
        );
    }
}

fn cool_until_stalled(view: &mut LavaView) {
    view.set_vent_params(0.0, 1365.0).expect("close vent");
    // Step large cooling intervals once stalled so the thick basalt lobe cools
    // past the 750 K black-body cutoff and freezes completely.
    for _ in 0..1_200 {
        let primary_done = view.primary.state().max_temperature() <= 750.0
            && view.primary.state().max_speed() == 0.0;
        let secondary_done = view.secondary.as_ref().map_or(true, |s| {
            s.state().max_temperature() <= 750.0 && s.state().max_speed() == 0.0
        });
        if primary_done && secondary_done {
            break;
        }
        view.primary.step(Seconds(300.0));
        if let Some(sec) = view.secondary.as_mut() {
            sec.step(Seconds(300.0));
        }
    }
    // Sync visuals once after cooling so the cache matches the frozen state.
    view.advance_seconds(8.0);
    view.advance_seconds(8.0);
}

/// Verifies incremental visual updates produce zero differing bytes in encoded
/// frame words, mesh buffers, texture pixels, and clipmap atlas compared to a
/// forced full rebuild across a scripted vent-open -> shut -> stalled sequence.
#[test]
fn lava_incremental_visuals_match_full_rebuild() {
    for kind in [SceneKind::Channel, SceneKind::Compare] {
        let mut inc = LavaView::new(kind).expect("inc view");
        let mut full = LavaView::new(kind).expect("full view");

        // Phase 1: active eruption with vent open.
        for tick in 0..4 {
            inc.advance_seconds(8.0);
            full.step_flows(8.0);
            force_full_rebuild_visuals(&mut full);
            assert_views_visuals_bit_identical(
                &inc,
                &full,
                &std::format!("{}-open-{tick}", kind.slug()),
            );
        }

        // Phase 2: shut vent and cool across the incandescence and light thresholds.
        inc.set_vent_params(0.0, 1365.0).expect("inc close vent");
        full.set_vent_params(0.0, 1365.0).expect("full close vent");
        for tick in 0..6 {
            inc.advance_seconds(30.0);
            full.step_flows(30.0);
            force_full_rebuild_visuals(&mut full);
            assert_views_visuals_bit_identical(
                &inc,
                &full,
                &std::format!("{}-cooling-{tick}", kind.slug()),
            );
        }

        // Phase 3: cool to a fully stalled/cold lobe and verify static ticks match bit-for-bit.
        for _ in 0..1_200 {
            let p_cold = inc.primary.state().max_temperature() <= 750.0
                && inc.primary.state().max_speed() == 0.0;
            let s_cold = inc.secondary.as_ref().map_or(true, |s| {
                s.state().max_temperature() <= 750.0 && s.state().max_speed() == 0.0
            });
            if p_cold && s_cold {
                break;
            }
            inc.primary.step(Seconds(300.0));
            full.primary.step(Seconds(300.0));
            if let (Some(is), Some(fs)) = (inc.secondary.as_mut(), full.secondary.as_mut()) {
                is.step(Seconds(300.0));
                fs.step(Seconds(300.0));
            }
        }
        for tick in 0..3 {
            inc.advance_seconds(8.0);
            full.step_flows(8.0);
            force_full_rebuild_visuals(&mut full);
            assert_views_visuals_bit_identical(
                &inc,
                &full,
                &std::format!("{}-stalled-{tick}", kind.slug()),
            );
        }
    }
}

/// Verifies a live tick on a fully cooled, stalled flow triggers zero mesh and
/// texture version bumps so the browser skips GPU re-uploads.
#[test]
fn lava_unchanged_tick_bumps_no_version() {
    let mut view = LavaView::new(SceneKind::Stall).expect("stall view");
    cool_until_stalled(&mut view);

    // Ensure the flow has truly cooled below the black-body cutoff and stopped moving.
    assert!(
        view.primary.state().max_temperature() <= 750.0,
        "expected cooled lobe <= 750 K, got {}",
        view.primary.state().max_temperature()
    );

    let mesh_before = view.mesh_version();
    let tex_before = view.texture_version();
    let mut bumps = 0u32;
    for _ in 0..5 {
        let m0 = view.mesh_version();
        let t0 = view.texture_version();
        view.advance_seconds(8.0);
        bumps += view.mesh_version().wrapping_sub(m0);
        bumps += view.texture_version().wrapping_sub(t0);
    }
    assert_eq!(
        bumps, 0,
        "expected 0 mesh+texture version bumps on stalled ticks"
    );
    assert_eq!(view.mesh_version(), mesh_before);
    assert_eq!(view.texture_version(), tex_before);
}

/// Measures the interleaved same-run cost ratio of a stalled-flow live tick
/// (`advance_seconds(8.0)`) against a forced full rebuild tick (target <= 0.25).
#[test]
#[ignore = "same_run_ratio"]
fn lava_live_tick_cost_ratio() {
    let mut inc = LavaView::new(SceneKind::Stall).expect("stall inc");
    cool_until_stalled(&mut inc);

    let mut full = LavaView::new(SceneKind::Stall).expect("stall full");
    cool_until_stalled(&mut full);

    // Warm one tick on each before timing.
    inc.advance_seconds(8.0);
    full.step_flows(8.0);
    force_full_rebuild_visuals(&mut full);

    let measurement = measure_interleaved_ratio(
        9,
        || {
            for _ in 0..4 {
                inc.advance_seconds(8.0);
            }
        },
        || {
            for _ in 0..4 {
                full.step_flows(8.0);
                force_full_rebuild_visuals(&mut full);
            }
        },
    );
    std::eprintln!(
        "lava_live_tick_cost_ratio: median={:.4}x (range {:.4}x..{:.4}x; inc={:.3}ms vs full={:.3}ms)",
        measurement.median_ratio,
        measurement.min_ratio,
        measurement.max_ratio,
        measurement.median_subject_ms,
        measurement.median_reference_ms,
    );
    check_ratio_budget(&measurement, 0.25, true, "lava_live_tick_cost_ratio")
        .expect("stalled live tick ratio within 0.25x budget");
}

/// Prints per-stage wall-clock timing for active (`Channel`, `Compare`) and
/// stalled flows to guide live-step optimization.
#[test]
#[ignore = "same_run_ratio"]
fn lava_live_tick_stage_breakdown() {
    let mut channel = LavaView::new(SceneKind::Channel).expect("channel");
    let mut compare = LavaView::new(SceneKind::Compare).expect("compare");
    let mut stalled = LavaView::new(SceneKind::Stall).expect("stall");
    cool_until_stalled(&mut stalled);

    let mut channel_t30 = LavaView::new(SceneKind::Channel).expect("channel t30");
    for _ in 0..29 {
        channel_t30.advance_seconds(8.0);
    }

    for (label, view) in [
        ("active_channel_t1", &mut channel),
        ("active_channel_t30", &mut channel_t30),
        ("active_compare_t1", &mut compare),
        ("stalled_cooled", &mut stalled),
    ] {
        let b = timed_incremental_tick(view, 8.0);
        let substeps = view.primary.state().substeps_last_step();
        let total = b.step_ms
            + b.diff_ms
            + b.clipmap_ms
            + b.glow_ms
            + b.bake_ms
            + b.light_ms
            + b.readouts_ms;
        std::eprintln!(
            "STAGE_BREAKDOWN\t{label}\tsubsteps={substeps}\ttotal={total:.3}ms\tstep={:.3}\tdiff={:.3}\tclipmap={:.3}\tglow={:.3}\tbake={:.3}\tlight={:.3}\treadouts={:.3}",
            b.step_ms, b.diff_ms, b.clipmap_ms, b.glow_ms, b.bake_ms, b.light_ms, b.readouts_ms
        );
    }
    // Keep clippy/compiler happy about `Seconds` import if needed.
    let _ = Seconds(0.0);
}
