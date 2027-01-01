//! Unit tests for `simbiguity-avalanche-wasm`: C-ABI lifecycle, error
//! handling, all four presets, 3D ray-picking, berm protection of valley
//! chalets, and bit-exact determinism.

use std::slice;
use std::time::Instant;

use simbiguity_core::timing::{check_ratio_budget, measure_interleaved_ratio};
use simbiguity_core::Simulation;
use simbiguity_math::Vec3;
use simbiguity_render::{encode_frame, CommandBuffer, FrameBuf};

use crate::geometry::build_chalets_mesh;
use crate::ground::AvalancheGroundHeightfield;
use crate::lighting::update_powder_medium;
use crate::powder_mesh::build_powder_cloud_mesh;
use crate::presets::PresetKind;
use crate::textures::bake_terrain_texture;
use crate::{
    avalanche_abi_version, avalanche_click, avalanche_commands_ptr, avalanche_encode,
    avalanche_fingerprint, avalanche_free, avalanche_last_error_len, avalanche_last_error_ptr,
    avalanche_mesh_count, avalanche_mesh_indices_len, avalanche_mesh_indices_ptr,
    avalanche_mesh_surface_len, avalanche_mesh_surface_ptr, avalanche_mesh_version,
    avalanche_mesh_vertices_len, avalanche_mesh_vertices_ptr, avalanche_new, avalanche_new_custom,
    avalanche_new_warmed, avalanche_orbit, avalanche_place_berm, avalanche_readouts,
    avalanche_set_camera, avalanche_set_params, avalanche_step, avalanche_text_ptr,
    avalanche_texture_count, avalanche_texture_height, avalanche_texture_pixels_len,
    avalanche_texture_pixels_ptr, avalanche_texture_srgb, avalanche_texture_version,
    avalanche_texture_width, avalanche_trigger_slab, avalanche_zoom, AvalancheView, ABI_VERSION,
};

fn last_error_string() -> std::string::String {
    let ptr = avalanche_last_error_ptr();
    let len = avalanche_last_error_len();
    if ptr.is_null() || len == 0 {
        return std::string::String::new();
    }
    // SAFETY: `avalanche_last_error_ptr/len` point into the thread-local UTF-8 error buffer.
    let bytes = unsafe { slice::from_raw_parts(ptr, len) };
    std::string::String::from_utf8_lossy(bytes).into_owned()
}

/// C-ABI rejects invalid preset codes and null handles cleanly, reporting UTF-8
/// error messages without panicking.
#[test]
fn abi_rejects_invalid_preset_and_null_handles() {
    assert_eq!(avalanche_abi_version(), ABI_VERSION);
    assert_eq!(avalanche_new(99), 0);
    assert!(last_error_string().contains("unknown avalanche preset"));
    assert_eq!(avalanche_new_custom(99, 2.0, 1.0), 0);
    assert!(last_error_string().contains("unknown avalanche preset"));
    assert_eq!(avalanche_new_warmed(99, 2.0, 0.2, 1500.0, 1, 5.0), 0);
    assert!(last_error_string().contains("unknown avalanche preset"));

    assert_eq!(avalanche_step(0, 0.1), -1);
    assert!(last_error_string().contains("null"));
    assert_eq!(avalanche_set_params(0, 0.2, 1500.0, 2.5, 1), -1);
    assert_eq!(avalanche_trigger_slab(0, 100.0, 256.0), -1);
    assert_eq!(avalanche_place_berm(0, 310.0, 256.0), -1);
    assert_eq!(avalanche_click(0, 320.0, 240.0, 640.0, 480.0, 0), -1);
    assert_eq!(avalanche_orbit(0, 0.1, 0.1), -1);
    assert_eq!(avalanche_zoom(0, 1.1), -1);
    assert_eq!(avalanche_set_camera(0, 0.5, 0.4, 18.0), -1);
    assert_eq!(avalanche_mesh_version(0), 0);
    assert_eq!(avalanche_texture_version(0), 0);
    assert_eq!(avalanche_fingerprint(0), 0);
    assert_eq!(avalanche_mesh_count(0), -1);
    assert!(avalanche_mesh_vertices_ptr(0, 0).is_null());
    assert_eq!(avalanche_mesh_vertices_len(0, 0), 0);
    assert!(avalanche_mesh_surface_ptr(0, 0).is_null());
    assert_eq!(avalanche_mesh_surface_len(0, 0), 0);
    assert!(avalanche_mesh_indices_ptr(0, 0).is_null());
    assert_eq!(avalanche_mesh_indices_len(0, 0), 0);
    assert_eq!(avalanche_texture_count(0), -1);
    assert_eq!(avalanche_texture_width(0, 0), 0);
    assert_eq!(avalanche_texture_height(0, 0), 0);
    assert_eq!(avalanche_texture_srgb(0, 0), -1);
    assert!(avalanche_texture_pixels_ptr(0, 0).is_null());
    assert_eq!(avalanche_texture_pixels_len(0, 0), 0);
    assert_eq!(avalanche_encode(0, 320, 240), -1);
    assert!(avalanche_commands_ptr(0).is_null());
    assert_eq!(avalanche_readouts(0), -1);
    assert!(avalanche_text_ptr(0).is_null());
    avalanche_free(0);
}

/// Every preset (`0..=3`) constructs meshes, textures, draw commands, JSON
/// readouts, supports stepping/controls/ray-pick clicks/camera, and matches
/// bit-exact fingerprints across independent instances.
#[test]
fn all_presets_round_trip_through_c_abi() {
    for code in 0..=3u32 {
        let h1 = avalanche_new_custom(code, 2.6, 1.0);
        let h2 = avalanche_new_custom(code, 2.6, 1.0);
        assert_ne!(h1, 0);
        assert_ne!(h2, 0);
        assert_eq!(avalanche_fingerprint(h1), avalanche_fingerprint(h2));

        let mesh_count = avalanche_mesh_count(h1);
        assert_eq!(
            mesh_count, 4,
            "preset {code} should have 4 meshes (clipmap center, clipmap ring, powder, chalets)"
        );
        for id in 0..(mesh_count as u32) {
            assert!(!avalanche_mesh_vertices_ptr(h1, id).is_null());
            assert!(avalanche_mesh_vertices_len(h1, id) > 0);
            assert!(!avalanche_mesh_indices_ptr(h1, id).is_null());
            assert!(avalanche_mesh_indices_len(h1, id) > 0);
            if id >= 2 {
                assert!(!avalanche_mesh_surface_ptr(h1, id).is_null());
                assert!(avalanche_mesh_surface_len(h1, id) > 0);
            }
        }

        let tex_count = avalanche_texture_count(h1);
        assert_eq!(
            tex_count, 6,
            "preset {code} should have 6 textures (3 terrain atlas + terrain, powder, chalet)"
        );
        for id in 0..(tex_count as u32) {
            assert!(avalanche_texture_width(h1, id) > 0);
            assert!(avalanche_texture_height(h1, id) > 0);
            let expected_srgb = if id == 1 || id == 2 { 0 } else { 1 };
            assert_eq!(avalanche_texture_srgb(h1, id), expected_srgb);
            assert!(!avalanche_texture_pixels_ptr(h1, id).is_null());
            assert!(avalanche_texture_pixels_len(h1, id) > 0);
        }

        let v0 = avalanche_mesh_version(h1);
        let tv0 = avalanche_texture_version(h1);
        assert!(v0 >= 1);
        assert!(tv0 >= 1);
        assert_eq!(avalanche_step(h1, 0.4), 0);
        assert_eq!(avalanche_step(h2, 0.4), 0);
        assert_eq!(avalanche_fingerprint(h1), avalanche_fingerprint(h2));
        assert!(
            avalanche_texture_version(h1) > tv0,
            "preset {code} should advance texture_version during active flow"
        );

        let v_before_input = avalanche_mesh_version(h1);
        assert_eq!(avalanche_set_params(h1, 0.20, 1600.0, 2.8, 1), 0);
        assert_eq!(avalanche_trigger_slab(h1, 96.0, 256.0), 0);
        assert!(avalanche_mesh_version(h1) > v_before_input);
        assert_eq!(avalanche_place_berm(h1, 315.0, 256.0), 0);
        // Center viewport ray hits the alpine terrain cleanly.
        let hit = avalanche_click(h1, 320.0, 240.0, 640.0, 480.0, 0);
        assert_eq!(
            hit, 1,
            "center click should intersect terrain for preset {code}"
        );
        assert_eq!(avalanche_orbit(h1, 0.1, -0.05), 0);
        assert_eq!(avalanche_zoom(h1, 0.92), 0);
        assert_eq!(avalanche_set_camera(h1, 0.72, 0.40, 19.0), 0);

        let words = avalanche_encode(h1, 640, 480);
        assert!(words > 0);
        assert!(!avalanche_commands_ptr(h1).is_null());

        let rlen = avalanche_readouts(h1);
        assert!(rlen > 0);
        let rptr = avalanche_text_ptr(h1);
        assert!(!rptr.is_null());
        // SAFETY: `rptr` points into `AvalancheView::text` of length `rlen`.
        let json = unsafe { std::str::from_utf8(slice::from_raw_parts(rptr, rlen as usize)) }
            .expect("valid utf8 json");
        assert!(json.contains("\"preset\":"));
        assert!(json.contains("\"profile\":"));
        assert!(json.contains("\"chaletsHit\":"));

        avalanche_free(h1);
        avalanche_free(h2);
    }
}

/// Village deflection berm splits the oncoming avalanche cleanly around the 5
/// valley chalets, and non-positive steps leave view state untouched.
#[test]
fn berm_protects_chalets_and_noop_step_is_idempotent() {
    let mut berm_view = AvalancheView::new(PresetKind::Berm).expect("berm view");
    assert_eq!(berm_view.berm_count, 1);
    assert!(berm_view.camera.eye().distance(Vec3::ZERO) > 1.0);

    let fp = berm_view.fingerprint();
    berm_view.step_seconds(0.0);
    berm_view.step_seconds(f64::NAN);
    assert_eq!(berm_view.fingerprint(), fp);

    let rlen = berm_view.text_len();
    // SAFETY: `text_ptr` points to UTF-8 JSON of length `rlen`.
    let json = unsafe {
        std::str::from_utf8(slice::from_raw_parts(berm_view.text_ptr(), rlen))
            .expect("utf8 readouts")
    };
    assert!(
        json.contains("\"chaletsHit\":0"),
        "expected deflection berm to keep all 5 chalets safe, got: {json}"
    );

    // Dry preset generates active volumetric powder cloud.
    let dry_view = AvalancheView::new(PresetKind::Dry).expect("dry view");
    assert!(
        !dry_view.scene.medium.volumes.is_empty(),
        "expected dry-snow preset to populate volumetric powder DensityVolume"
    );

    // PresetKind metadata accessors match expected rheology ordering and warmup durations.
    assert_eq!(PresetKind::from_code(0), Some(PresetKind::Dry));
    assert_eq!(PresetKind::from_code(99), None);
    assert_eq!(PresetKind::Dry.slug(), "dry");
    assert_eq!(PresetKind::Wet.slug(), "wet");
    assert_eq!(PresetKind::Berm.slug(), "berm");
    assert_eq!(PresetKind::Rock.slug(), "rock");
    assert!(PresetKind::Dry.default_slab_depth() < PresetKind::Rock.default_slab_depth());
    assert!(PresetKind::Dry.default_warmup_s() < PresetKind::Wet.default_warmup_s());
    assert!(PresetKind::Berm.default_warmup_s() > 10.0);
    assert!(PresetKind::Rock.default_warmup_s() > 10.0);
    assert!(PresetKind::Dry.default_params().mu < PresetKind::Wet.default_params().mu);
}

/// Verifies `step_coulomb_block` reproduces the analytical Savage-Hutter block
/// displacement on a 30° incline, arrests cleanly on a gentle slope (`tan θ < μ`),
/// and `centre_of_mass_summary` + `format_readouts` emit the CoM/block fields.
#[test]
fn coulomb_block_tracker_and_com_readouts_match_physics() {
    use crate::readouts::{centre_of_mass_summary, step_coulomb_block};
    use simbiguity_avalanche::{AvalancheField, Boundary, VoellmyParams, DEG_TO_RAD, GRAVITY};

    let (w, h, dx) = (120, 8, 1.0);
    let slope_rad = 30.0 * DEG_TO_RAD;
    let tan_s = slope_rad.tan();
    let bed: std::vec::Vec<f64> = (0..h)
        .flat_map(|_| (0..w).map(|ix| 1000.0 - tan_s * ((ix as f64 + 0.5) * dx)))
        .collect();

    let mut bx = 10.0;
    let mut bv = 0.0;
    step_coulomb_block(&mut bx, &mut bv, &bed, w, h, dx, 0.30, 4.0);
    let expected_a = GRAVITY * (slope_rad.sin() - 0.30 * slope_rad.cos());
    assert!(
        ((bx - 10.0) - 0.5 * expected_a * 16.0).abs() < 0.05,
        "30° block travel {:.4} m differed from analytic {:.4} m",
        bx - 10.0,
        0.5 * expected_a * 16.0
    );
    assert!(
        (bv - expected_a * 4.0).abs() < 0.05,
        "30° block speed {:.4} m/s differed from analytic {:.4} m/s",
        bv,
        expected_a * 4.0
    );

    // Gentle 10° slope with μ = 0.30 (tan 10° = 0.176 < 0.30): stays put from rest.
    let tan_gentle = (10.0 * DEG_TO_RAD).tan();
    let gentle_bed: std::vec::Vec<f64> = (0..h)
        .flat_map(|_| (0..w).map(|ix| 1000.0 - tan_gentle * ((ix as f64 + 0.5) * dx)))
        .collect();
    let mut gx = 20.0;
    let mut gv = 0.0;
    step_coulomb_block(&mut gx, &mut gv, &gentle_bed, w, h, dx, 0.30, 4.0);
    assert_eq!(gx, 20.0);
    assert_eq!(gv, 0.0);

    // centre_of_mass_summary returns (0, 0) on an empty field and exact depth-weighted CoM when populated.
    let mut field =
        AvalancheField::new(w, h, &bed, dx, VoellmyParams::dry_snow(), 1).expect("field");
    field.set_boundary(Boundary::Closed);
    assert_eq!(centre_of_mass_summary(field.state()), (0.0, 0.0));
    let mut depth = std::vec![0.0; w * h];
    depth[4 * w + 10] = 2.0;
    depth[4 * w + 20] = 2.0;
    field.set_depth(&depth).expect("depth");
    field.set_uniform_velocity(5.0, 0.0).expect("vel");
    let (com_x, com_v) = centre_of_mass_summary(field.state());
    assert!((com_x - 15.5).abs() < 1.0e-9);
    assert!((com_v - 5.0).abs() < 1.0e-9);

    // AvalancheView JSON telemetry includes CoM and block-sliding fields and resets on slab trigger.
    let mut view = AvalancheView::new(PresetKind::Dry).expect("dry view");
    let json = unsafe {
        std::str::from_utf8(slice::from_raw_parts(view.text_ptr(), view.text_len())).expect("utf8")
    };
    for key in [
        "\"centerOfMassXM\":",
        "\"centerOfMassSpeedMps\":",
        "\"blockPredictedXM\":",
        "\"blockPredictedSpeedMps\":",
        "\"initialCenterXM\":",
    ] {
        assert!(json.contains(key), "missing readout key {key} in: {json}");
    }
    assert!(view.block_tracker.block_x_m > view.block_tracker.initial_com_x_m);
    view.trigger_slab_at(96.0, 256.0);
    assert_eq!(
        view.block_tracker.block_x_m,
        view.block_tracker.initial_com_x_m
    );
}
struct StageBreakdownMs {
    step_ms: f64,
    diff_ms: f64,
    clipmap_ms: f64,
    powder_ms: f64,
    chalets_ms: f64,
    bake_ms: f64,
    medium_ms: f64,
    readouts_ms: f64,
    terrain_changed: bool,
    tex_changed: bool,
    powder_changed: bool,
    chalets_changed: bool,
    medium_changed: bool,
    is_arrested: bool,
}

fn force_full_rebuild_visuals(view: &mut AvalancheView, clump_time_s: f64) {
    if let Some(slot) = view.scene.meshes.get_mut(view.powder_mesh.0 as usize) {
        *slot = build_powder_cloud_mesh(&view.field);
    }
    if let Some(slot) = view.scene.meshes.get_mut(view.chalets_mesh.0 as usize) {
        *slot = build_chalets_mesh(&view.field);
    }
    {
        let hf = AvalancheGroundHeightfield {
            field: &view.field,
            kind: view.kind,
            clump_time_s,
        };
        if let Some(t) = view.scene.terrain.as_mut() {
            t.clipmap.invalidate();
            t.clipmap.update_layered(0.0, 0.0, &hf);
        }
        view.buf.terrain_sent = None;
    }
    bake_terrain_texture(
        &mut view.scene,
        view.terrain_tex,
        view.kind,
        &view.field,
        clump_time_s,
    );
    update_powder_medium(&mut view.scene, &view.field);
    view.mesh_version = view.mesh_version.wrapping_add(1).max(1);
    view.texture_version = view.texture_version.wrapping_add(1).max(1);
    view.refresh_readouts();
}

fn timed_incremental_tick(view: &mut AvalancheView, dt_s: f64) -> StageBreakdownMs {
    let t0 = Instant::now();
    view.step_field_only(dt_s);
    let step_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let t1 = Instant::now();
    let diff = view.visual_cache.diff_and_update(&view.field);
    let clump_time_s = view.visual_cache.clump_time_s();
    let diff_ms = t1.elapsed().as_secs_f64() * 1000.0;

    let t2 = Instant::now();
    if diff.powder_mesh_changed {
        if let Some(slot) = view.scene.meshes.get_mut(view.powder_mesh.0 as usize) {
            crate::powder_mesh::build_powder_cloud_mesh_into(&view.field, slot);
        }
    }
    let powder_ms = t2.elapsed().as_secs_f64() * 1000.0;

    let t3 = Instant::now();
    if diff.chalets_mesh_changed {
        if let Some(slot) = view.scene.meshes.get_mut(view.chalets_mesh.0 as usize) {
            crate::geometry::build_chalets_mesh_into(&view.field, slot);
        }
    }
    let chalets_ms = t3.elapsed().as_secs_f64() * 1000.0;

    let t4 = Instant::now();
    if diff.terrain_changed {
        let hf = AvalancheGroundHeightfield {
            field: &view.field,
            kind: view.kind,
            clump_time_s,
        };
        if let Some(t) = view.scene.terrain.as_mut() {
            if diff.terrain_full_rebuild {
                t.clipmap.invalidate();
                t.clipmap.update_layered(0.0, 0.0, &hf);
                view.buf.terrain_sent = None;
            } else {
                let (r_min_x, r_min_z, r_max_x, r_max_z) = diff.render_dirty_rect();
                t.clipmap
                    .update_layered_region(r_min_x, r_min_z, r_max_x, r_max_z, &hf);
            }
        }
    }
    let clipmap_ms = t4.elapsed().as_secs_f64() * 1000.0;

    let t5 = Instant::now();
    let tex_changed = if diff.tex_full_rebuild {
        view.tex_cache.rebuild(view.kind, &view.field);
        view.tex_cache.bake_full(
            &mut view.scene,
            view.terrain_tex,
            view.kind,
            &view.field,
            clump_time_s,
        )
    } else if diff.tex_changed {
        view.tex_cache.bake_dirty(
            &mut view.scene,
            view.terrain_tex,
            view.kind,
            &view.field,
            clump_time_s,
            view.visual_cache.dirty_tex_cells(),
            diff.t_bounds,
        )
    } else {
        false
    };
    let bake_ms = t5.elapsed().as_secs_f64() * 1000.0;

    let t6 = Instant::now();
    if diff.powder_medium_changed {
        update_powder_medium(&mut view.scene, &view.field);
    }
    let medium_ms = t6.elapsed().as_secs_f64() * 1000.0;

    if diff.powder_mesh_changed || diff.chalets_mesh_changed {
        view.mesh_version = view.mesh_version.wrapping_add(1).max(1);
    }
    if tex_changed {
        view.texture_version = view.texture_version.wrapping_add(1).max(1);
    }

    let t7 = Instant::now();
    view.refresh_readouts();
    let readouts_ms = t7.elapsed().as_secs_f64() * 1000.0;

    StageBreakdownMs {
        step_ms,
        diff_ms,
        clipmap_ms,
        powder_ms,
        chalets_ms,
        bake_ms,
        medium_ms,
        readouts_ms,
        terrain_changed: diff.terrain_changed,
        tex_changed: diff.tex_changed,
        powder_changed: diff.powder_mesh_changed,
        chalets_changed: diff.chalets_mesh_changed,
        medium_changed: diff.powder_medium_changed,
        is_arrested: view.field.state().is_arrested,
    }
}

fn encode_fresh_words(view: &AvalancheView, width: u32, height: u32) -> std::vec::Vec<u32> {
    let mut fb = FrameBuf::new();
    let mut cmd = CommandBuffer::new();
    encode_frame(&view.scene, &view.camera, width, height, &mut fb, &mut cmd);
    cmd.words().to_vec()
}

fn assert_views_visuals_bit_identical(inc: &AvalancheView, full: &AvalancheView, step_label: &str) {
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
    assert_eq!(
        inc_words, full_words,
        "{step_label}: encoded frame words differ"
    );
}

fn step_until_arrested(view: &mut AvalancheView, max_steps: usize) {
    for _ in 0..max_steps {
        view.step_field_only(2.0);
        if view.field.state().is_arrested && view.field.state().peak_speed_mps == 0.0 {
            break;
        }
    }
    // Sync visuals twice so the cache reflects the deposited arrested state.
    view.step_seconds(0.55);
    view.step_seconds(0.55);
}

/// Verifies incremental visual updates produce zero differing bytes in encoded
/// frame words, mesh buffers, texture pixels, and clipmap atlas compared to a
/// forced full rebuild across a scripted release -> run-out -> rest sequence
/// plus interactive slab and berm inputs.
#[test]
fn avalanche_incremental_visuals_match_full_rebuild() {
    for kind in [PresetKind::Dry, PresetKind::Wet, PresetKind::Berm] {
        let mut inc =
            AvalancheView::with_initial(kind, kind.default_slab_depth(), 0.5).expect("inc view");
        let mut full =
            AvalancheView::with_initial(kind, kind.default_slab_depth(), 0.5).expect("full view");

        // Phase 1: active release and run-out ticks.
        for tick in 0..4 {
            inc.step_seconds(0.55);
            full.step_field_only(0.55);
            force_full_rebuild_visuals(&mut full, inc.visual_cache.clump_time_s());
            assert_views_visuals_bit_identical(
                &inc,
                &full,
                &std::format!("{}-active-{tick}", kind.slug()),
            );
        }

        // Phase 2: interactive berm placement & fresh slab trigger invalidate and match.
        inc.place_berm_at(310.0, 256.0);
        full.place_berm_at(310.0, 256.0);
        assert_views_visuals_bit_identical(&inc, &full, &std::format!("{}-berm", kind.slug()));

        inc.trigger_slab_at(96.0, 256.0);
        full.trigger_slab_at(96.0, 256.0);
        assert_views_visuals_bit_identical(&inc, &full, &std::format!("{}-slab", kind.slug()));

        // Phase 3: run out to arrest and verify rest frames match bit-for-bit.
        for _ in 0..120 {
            inc.step_field_only(2.0);
            full.step_field_only(2.0);
            if inc.field.state().is_arrested {
                break;
            }
        }
        for tick in 0..3 {
            inc.step_seconds(0.55);
            full.step_field_only(0.55);
            force_full_rebuild_visuals(&mut full, inc.visual_cache.clump_time_s());
            assert_views_visuals_bit_identical(
                &inc,
                &full,
                &std::format!("{}-rest-{tick}", kind.slug()),
            );
        }
    }
}

/// Verifies a stopped avalanche bumps neither `mesh_version` nor `texture_version`
/// and performs zero reallocations on warm rest frames, while a fresh release
/// immediately invalidates and advances visuals again.
#[test]
fn avalanche_unchanged_tick_bumps_no_version() {
    // 1) Stopped/cleared mountain (is_arrested == true): zero mesh/texture bumps & zero reallocs.
    let mut view = AvalancheView::new(PresetKind::Wet).expect("wet view");
    view.field
        .apply(simbiguity_avalanche::AvalancheInput::ClearFlow);
    view.step_seconds(0.55);
    assert!(
        view.field.state().is_arrested,
        "expected cleared avalanche field to be arrested"
    );

    let mesh_before = view.mesh_version();
    let tex_before = view.texture_version();
    let tex_ptr = view.scene.textures[view.terrain_tex.0 as usize]
        .pixels
        .as_ptr();
    let powder_ptr = view.scene.meshes[view.powder_mesh.0 as usize]
        .vertices
        .as_ptr();
    let chalets_ptr = view.scene.meshes[view.chalets_mesh.0 as usize]
        .vertices
        .as_ptr();

    let mut mesh_bumps = 0u32;
    let mut tex_bumps = 0u32;
    for _ in 0..5 {
        let m0 = view.mesh_version();
        let t0 = view.texture_version();
        view.step_seconds(0.55);
        mesh_bumps += view.mesh_version().wrapping_sub(m0);
        tex_bumps += view.texture_version().wrapping_sub(t0);
    }
    assert_eq!(
        mesh_bumps, 0,
        "stopped avalanche must not bump mesh_version"
    );
    assert_eq!(
        tex_bumps, 0,
        "stopped avalanche must not bump texture_version"
    );
    assert_eq!(view.mesh_version(), mesh_before);
    assert_eq!(view.texture_version(), tex_before);
    assert_eq!(
        view.scene.textures[view.terrain_tex.0 as usize]
            .pixels
            .as_ptr(),
        tex_ptr,
        "terrain texture buffer must not reallocate on warm frames"
    );
    assert_eq!(
        view.scene.meshes[view.powder_mesh.0 as usize]
            .vertices
            .as_ptr(),
        powder_ptr,
        "powder mesh buffer must not reallocate on warm frames"
    );
    assert_eq!(
        view.scene.meshes[view.chalets_mesh.0 as usize]
            .vertices
            .as_ptr(),
        chalets_ptr,
        "chalets mesh buffer must not reallocate on warm frames"
    );

    // 2) Deposited Wet run-out never bumps mesh_version (chalets & powder unchanged).
    let mut wet = AvalancheView::new(PresetKind::Wet).expect("wet deposit");
    let wet_mesh_v0 = wet.mesh_version();
    for _ in 0..4 {
        wet.step_seconds(0.55);
    }
    assert_eq!(
        wet.mesh_version(),
        wet_mesh_v0,
        "wet preset without powder or chalet disturbance must not rebuild dynamic meshes"
    );

    // 3) Active Dry preset with lofted powder cloud DOES advance mesh_version,
    //    and a fresh slab release immediately invalidates and bumps both versions.
    let mut dry = AvalancheView::new(PresetKind::Dry).expect("dry active");
    let dry_mesh_v0 = dry.mesh_version();
    dry.step_seconds(0.55);
    assert!(
        dry.mesh_version() > dry_mesh_v0,
        "active dry preset with moving powder cloud should advance mesh_version"
    );

    view.trigger_slab_at(96.0, 256.0);
    assert!(view.mesh_version() > mesh_before);
    assert!(view.texture_version() > tex_before);
}

/// Measures the interleaved same-run cost ratio of a rest-state avalanche frame
/// (`step_seconds(0.55)`) against a forced full visual rebuild (target <= 0.2).
#[test]
#[ignore = "same_run_ratio"]
fn avalanche_rest_frame_cost_ratio() {
    let mut inc = AvalancheView::new(PresetKind::Wet).expect("wet inc");
    step_until_arrested(&mut inc, 180);

    let mut full = AvalancheView::new(PresetKind::Wet).expect("wet full");
    step_until_arrested(&mut full, 180);

    // Warm one tick on each before timing.
    inc.step_seconds(0.55);
    let frozen_t = inc.visual_cache.clump_time_s();
    full.step_field_only(0.55);
    force_full_rebuild_visuals(&mut full, frozen_t);

    let measurement = measure_interleaved_ratio(
        9,
        || {
            for _ in 0..4 {
                inc.step_seconds(0.55);
            }
        },
        || {
            for _ in 0..4 {
                full.step_field_only(0.55);
                force_full_rebuild_visuals(&mut full, frozen_t);
            }
        },
    );
    std::eprintln!(
        "avalanche_rest_frame_cost_ratio: median={:.4}x (range {:.4}x..{:.4}x; inc={:.3}ms vs full={:.3}ms)",
        measurement.median_ratio,
        measurement.min_ratio,
        measurement.max_ratio,
        measurement.median_subject_ms,
        measurement.median_reference_ms,
    );
    check_ratio_budget(&measurement, 0.2, true, "avalanche_rest_frame_cost_ratio")
        .expect("rest avalanche frame ratio within 0.2x budget");
}

/// Prints per-stage wall-clock timing (`step`, `diff`, `clipmap`, `powder`,
/// `chalets`, `bake`, `medium`, `readouts`) for moving and arrested avalanches.
#[test]
#[ignore = "same_run_ratio"]
fn avalanche_rest_frame_stage_breakdown() {
    let mut moving_dry = AvalancheView::new(PresetKind::Dry).expect("dry");
    let mut moving_wet = AvalancheView::new(PresetKind::Wet).expect("wet");
    let mut rest_wet = AvalancheView::new(PresetKind::Wet).expect("wet rest");
    step_until_arrested(&mut rest_wet, 180);
    let mut rest_high_mu = AvalancheView::new(PresetKind::Wet).expect("wet high mu");
    rest_high_mu
        .set_params(0.85, 340.0, 2.8, false)
        .expect("high mu");
    step_until_arrested(&mut rest_high_mu, 60);
    let mut rest_cleared = AvalancheView::new(PresetKind::Wet).expect("wet cleared");
    rest_cleared
        .field
        .apply(simbiguity_avalanche::AvalancheInput::ClearFlow);
    rest_cleared.step_seconds(0.55);

    for (label, view) in [
        ("moving_dry", &mut moving_dry),
        ("moving_wet", &mut moving_wet),
        ("rest_wet", &mut rest_wet),
        ("rest_high_mu", &mut rest_high_mu),
        ("rest_cleared", &mut rest_cleared),
    ] {
        let prev_depth = view.field.state().depth.clone();
        let prev_snow = view.field.state().snowpack.clone();
        let b = timed_incremental_tick(view, 0.55);
        let st = view.field.state();
        let max_dh = st
            .depth
            .iter()
            .zip(prev_depth.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f64, f64::max);
        let max_ds = st
            .snowpack
            .iter()
            .zip(prev_snow.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f64, f64::max);
        let dirty_cells = view
            .visual_cache
            .dirty_tex_cells()
            .iter()
            .filter(|&&d| d)
            .count();
        let total = b.step_ms
            + b.diff_ms
            + b.clipmap_ms
            + b.powder_ms
            + b.chalets_ms
            + b.bake_ms
            + b.medium_ms
            + b.readouts_ms;
        let mut fastest = (0usize, 0usize, 0.0_f64, 0.0_f64);
        let mut wet_cells = 0usize;
        for iz in 0..64 {
            for ix in 0..64 {
                let idx = iz * 64 + ix;
                let h = st.depth[idx];
                if h > 0.05 {
                    wet_cells += 1;
                    let v = (st.qx[idx].hypot(st.qz[idx])) / h;
                    if v > fastest.2 {
                        fastest = (ix, iz, v, h);
                    }
                }
            }
        }
        std::eprintln!(
            "STAGE_BREAKDOWN\t{label}\tt={:.1}s\tpeak_v={:.4}@({},{})h={:.3}\twet={wet_cells}\tmax_dh={:.2e}\tmax_ds={:.2e}\tdirty_cells={dirty_cells}\tarrested={}\tdirty=(t:{},tx:{},p:{},c:{},m:{})\ttotal={total:.3}ms\tstep={:.3}\tdiff={:.3}\tclipmap={:.3}\tpowder={:.3}\tchalets={:.3}\tbake={:.3}\tmedium={:.3}\treadouts={:.3}",
            st.elapsed_s,
            st.peak_speed_mps,
            fastest.0,
            fastest.1,
            fastest.3,
            max_dh,
            max_ds,
            b.is_arrested,
            b.terrain_changed,
            b.tex_changed,
            b.powder_changed,
            b.chalets_changed,
            b.medium_changed,
            b.step_ms,
            b.diff_ms,
            b.clipmap_ms,
            b.powder_ms,
            b.chalets_ms,
            b.bake_ms,
            b.medium_ms,
            b.readouts_ms,
        );
    }
}

fn legacy_boot(
    kind: PresetKind,
    slab_depth_m: f64,
    mu: f64,
    xi: f64,
    entrainment_on: bool,
    warmup_s: f64,
) -> AvalancheView {
    let mut view = AvalancheView::with_initial(kind, slab_depth_m, 0.0).expect("legacy init");
    view.set_params(mu, xi, slab_depth_m, entrainment_on)
        .expect("legacy set_params");
    view.step_seconds(warmup_s);
    view
}

fn view_readout_str(view: &AvalancheView) -> &str {
    // SAFETY: `text_ptr` points into `AvalancheView::text` of length `text_len`.
    unsafe {
        std::str::from_utf8(slice::from_raw_parts(view.text_ptr(), view.text_len()))
            .expect("valid utf8 readouts")
    }
}

/// Verifies `AvalancheView::warmed` matches the two-pass `legacy_boot`
/// (`with_initial(0)` + `set_params` + `step_seconds`) bit-for-bit on
/// fingerprint, encoded frame words, texture pixels, mesh buffers, clipmap
/// atlas, and JSON readouts across all four presets and shared-hash states
/// including `t = 30`, arrested flows, restarts (`t = 0.5`), and `t = 0`.
#[test]
fn avalanche_warmed_boot_matches_legacy_boot() {
    let cases = [
        (
            "dry-default",
            PresetKind::Dry,
            2.6,
            0.155,
            2000.0,
            true,
            11.5,
        ),
        ("wet-default", PresetKind::Wet, 2.8, 0.38, 550.0, true, 16.5),
        (
            "berm-default",
            PresetKind::Berm,
            2.9,
            0.15,
            2050.0,
            true,
            15.5,
        ),
        (
            "rock-default",
            PresetKind::Rock,
            3.4,
            0.48,
            340.0,
            false,
            14.0,
        ),
        (
            "dry-shared-t30",
            PresetKind::Dry,
            3.2,
            0.22,
            1400.0,
            false,
            30.0,
        ),
        (
            "wet-arrested-t30",
            PresetKind::Wet,
            2.8,
            0.70,
            400.0,
            false,
            30.0,
        ),
        (
            "berm-restart",
            PresetKind::Berm,
            2.9,
            0.15,
            2050.0,
            true,
            0.5,
        ),
        ("rock-t0", PresetKind::Rock, 3.4, 0.48, 340.0, false, 0.0),
    ];

    for (label, kind, slab, mu, xi, ent, warmup_s) in cases {
        let warmed = AvalancheView::warmed(kind, slab, mu, xi, ent, warmup_s).expect("warmed boot");
        let legacy = legacy_boot(kind, slab, mu, xi, ent, warmup_s);

        assert_eq!(
            warmed.fingerprint(),
            legacy.fingerprint(),
            "{label}: fingerprint mismatch"
        );
        assert_views_visuals_bit_identical(&warmed, &legacy, label);
        assert_eq!(
            view_readout_str(&warmed),
            view_readout_str(&legacy),
            "{label}: readout JSON mismatch"
        );
    }
}

fn handle_command_words(handle: usize, words: usize) -> std::vec::Vec<u32> {
    // SAFETY: command pointer is valid for `words` after `avalanche_encode`.
    unsafe { slice::from_raw_parts(avalanche_commands_ptr(handle), words) }.to_vec()
}

fn handle_readout_bytes(handle: usize, len: usize) -> std::vec::Vec<u8> {
    // SAFETY: text pointer is valid for `len` after `avalanche_readouts`.
    unsafe { slice::from_raw_parts(avalanche_text_ptr(handle), len) }.to_vec()
}

/// Verifies the `avalanche_new_warmed` C-ABI export builds a bit-identical
/// warmed scene with custom parameters, encodes a valid frame, and frees cleanly.
#[test]
fn avalanche_new_warmed_c_abi_matches_legacy_sequence() {
    let h_warmed = avalanche_new_warmed(0, 2.6, 0.155, 2000.0, 1, 11.5);
    assert_ne!(h_warmed, 0);

    let h_legacy = avalanche_new_custom(0, 2.6, 0.0);
    assert_ne!(h_legacy, 0);
    assert_eq!(avalanche_set_params(h_legacy, 0.155, 2000.0, 2.6, 1), 0);
    assert_eq!(avalanche_step(h_legacy, 11.5), 0);

    assert_eq!(
        avalanche_fingerprint(h_warmed),
        avalanche_fingerprint(h_legacy)
    );
    assert_eq!(
        avalanche_mesh_count(h_warmed),
        avalanche_mesh_count(h_legacy)
    );
    assert_eq!(
        avalanche_texture_count(h_warmed),
        avalanche_texture_count(h_legacy)
    );

    let w_words = avalanche_encode(h_warmed, 320, 240);
    let l_words = avalanche_encode(h_legacy, 320, 240);
    assert!(w_words > 0);
    assert_eq!(w_words, l_words);
    assert_eq!(
        handle_command_words(h_warmed, w_words as usize),
        handle_command_words(h_legacy, l_words as usize)
    );

    let w_rlen = avalanche_readouts(h_warmed);
    let l_rlen = avalanche_readouts(h_legacy);
    assert_eq!(w_rlen, l_rlen);
    assert_eq!(
        handle_readout_bytes(h_warmed, w_rlen as usize),
        handle_readout_bytes(h_legacy, l_rlen as usize)
    );

    avalanche_free(h_warmed);
    avalanche_free(h_legacy);
}

fn print_boot_phase_breakdown(kind: PresetKind) {
    use crate::lighting::{apply_alpine_lighting, update_powder_medium};
    use crate::presets::{apply_field_params, build_preset_field};
    use crate::readouts::BlockTracker;
    use crate::terrain_tex_cache::TerrainTextureCache;
    use crate::textures::create_scene_textures;
    use crate::visual_cache::VisualInputCache;
    use simbiguity_render::{attach_layered_ground, ClipmapConfig, Look, Scene};

    let p = kind.default_params();
    let slab = kind.default_slab_depth();
    let warmup_s = kind.default_warmup_s();
    let ent = p.entrainment_rate > 0.0;

    let t0 = Instant::now();
    let (mut field, _) = build_preset_field(kind, slab, 0.0).expect("field");
    let _tracker = BlockTracker::from_field(&field);
    apply_field_params(&mut field, kind, p.mu, p.xi, ent).expect("params");
    let field_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let t1 = Instant::now();
    let mut scene = Scene::new();
    Look::realistic().apply_to_scene(&mut scene);
    let clip_cfg = ClipmapConfig {
        grid_size: 36,
        levels: 5,
        base_spacing: 0.44,
        min_height: -4.0,
        max_height: 28.0,
    };
    attach_layered_ground(&mut scene, clip_cfg, 260.0, 0.50, 64, 128, 703);
    let ground_ms = t1.elapsed().as_secs_f64() * 1000.0;

    let t2 = Instant::now();
    let (terrain_tex, _, _) = create_scene_textures(&mut scene);
    let _ = build_powder_cloud_mesh(&field);
    let _ = build_chalets_mesh(&field);
    let meshes_ms = t2.elapsed().as_secs_f64() * 1000.0;

    let t3 = Instant::now();
    {
        let hf = AvalancheGroundHeightfield {
            field: &field,
            kind,
            clump_time_s: 0.0,
        };
        if let Some(t) = scene.terrain.as_mut() {
            t.clipmap.update_layered(0.0, 0.0, &hf);
        }
    }
    let clipmap_ms = t3.elapsed().as_secs_f64() * 1000.0;

    let t4 = Instant::now();
    let tex_cache = TerrainTextureCache::build(kind, &field);
    tex_cache.bake_full(&mut scene, terrain_tex, kind, &field, 0.0);
    let tex_cache_ms = t4.elapsed().as_secs_f64() * 1000.0;

    let t5 = Instant::now();
    apply_alpine_lighting(&mut scene);
    update_powder_medium(&mut scene, &field);
    let _vc = VisualInputCache::capture(&field);
    let lighting_ms = t5.elapsed().as_secs_f64() * 1000.0;

    let mut leg = AvalancheView::with_initial(kind, slab, 0.0).expect("leg");
    leg.set_params(p.mu, p.xi, slab, ent).expect("set_params");
    let t6 = Instant::now();
    leg.step_field_only(warmup_s);
    let warmup_steps_ms = t6.elapsed().as_secs_f64() * 1000.0;

    let mut leg2 = AvalancheView::with_initial(kind, slab, 0.0).expect("leg2");
    leg2.set_params(p.mu, p.xi, slab, ent).expect("set_params");
    let t7 = Instant::now();
    leg2.step_seconds(warmup_s);
    let step_plus_rebuild_ms = t7.elapsed().as_secs_f64() * 1000.0;
    let rebuild_visuals_ms = (step_plus_rebuild_ms - warmup_steps_ms).max(0.0);

    let t8 = Instant::now();
    let _ = leg2.encode(640, 480);
    let encode_ms = t8.elapsed().as_secs_f64() * 1000.0;

    let t_warm = Instant::now();
    let mut wv = AvalancheView::warmed(kind, slab, p.mu, p.xi, ent, warmup_s).expect("warmed");
    let _ = wv.encode(640, 480);
    let warmed_total_ms = t_warm.elapsed().as_secs_f64() * 1000.0;

    let t_leg = Instant::now();
    let mut lv = legacy_boot(kind, slab, p.mu, p.xi, ent, warmup_s);
    let _ = lv.encode(640, 480);
    let legacy_total_ms = t_leg.elapsed().as_secs_f64() * 1000.0;

    std::eprintln!(
        "BOOT_BREAKDOWN\t{}\tfield={field_ms:.2}ms\tground={ground_ms:.2}ms\tmeshes={meshes_ms:.2}ms\tclipmap={clipmap_ms:.2}ms\ttex_cache={tex_cache_ms:.2}ms\tlighting={lighting_ms:.2}ms\twarmup_steps={warmup_steps_ms:.2}ms\trebuild_visuals={rebuild_visuals_ms:.2}ms\tencode={encode_ms:.2}ms\twarmed_total={warmed_total_ms:.2}ms\tlegacy_total={legacy_total_ms:.2}ms\tratio={:.3}x",
        kind.slug(),
        warmed_total_ms / legacy_total_ms.max(1e-6),
    );
}

/// Prints native per-phase boot timing (`field`, `ground`, `clipmap`,
/// `tex_cache`, `meshes`, `lighting`, `warmup_steps`, `rebuild_visuals`,
/// `encode`, plus `warmed` vs `legacy_boot` totals) for every preset.
#[test]
#[ignore = "timing_diagnostic"]
fn avalanche_boot_phase_breakdown() {
    for kind in [
        PresetKind::Dry,
        PresetKind::Wet,
        PresetKind::Berm,
        PresetKind::Rock,
    ] {
        print_boot_phase_breakdown(kind);
    }
}

/// Measures the interleaved same-run cost ratio of `AvalancheView::warmed` +
/// first encode against `legacy_boot` (`with_initial(0)` + `set_params` +
/// `step_seconds(warmup_s)` + first encode) on the default dry preset.
/// Because `rebuild_visuals` is already incremental (~4.4 ms of ~88 ms cold
/// boot), eliminating the redundant t = 0 visual pass yields a real ~0.94–0.97x
/// native ratio (strictly < 0.99x) without any warm-cache asymmetry.
#[test]
#[ignore = "same_run_ratio"]
fn avalanche_boot_cost_ratio() {
    print_boot_phase_breakdown(PresetKind::Dry);
    let p = PresetKind::Dry.default_params();
    let slab = PresetKind::Dry.default_slab_depth();
    let warmup_s = PresetKind::Dry.default_warmup_s();
    let ent = p.entrainment_rate > 0.0;

    // Warm allocator once before timing.
    let mut w0 =
        AvalancheView::warmed(PresetKind::Dry, slab, p.mu, p.xi, ent, warmup_s).expect("warmed");
    let _ = w0.encode(640, 480);
    let mut l0 = legacy_boot(PresetKind::Dry, slab, p.mu, p.xi, ent, warmup_s);
    let _ = l0.encode(640, 480);

    let measurement = measure_interleaved_ratio(
        7,
        || {
            let mut v = AvalancheView::warmed(PresetKind::Dry, slab, p.mu, p.xi, ent, warmup_s)
                .expect("warmed");
            let words = v.encode(640, 480);
            core::hint::black_box(words);
        },
        || {
            let mut v = legacy_boot(PresetKind::Dry, slab, p.mu, p.xi, ent, warmup_s);
            let words = v.encode(640, 480);
            core::hint::black_box(words);
        },
    );
    std::eprintln!(
        "avalanche_boot_cost_ratio: median={:.4}x (range {:.4}x..{:.4}x; warmed={:.3}ms vs legacy={:.3}ms)",
        measurement.median_ratio,
        measurement.min_ratio,
        measurement.max_ratio,
        measurement.median_subject_ms,
        measurement.median_reference_ms,
    );
    check_ratio_budget(&measurement, 0.99, true, "avalanche_boot_cost_ratio")
        .expect("warmed avalanche boot strictly faster than legacy_boot");
}
