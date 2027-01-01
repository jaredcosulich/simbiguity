//! Native unit tests for `simbiguity-ice-wasm` including the exact cross-check
//! between `simbiguity_ice::stefan_thickness` and `simbiguity_snow::stefan_thickness`.

use std::slice;
use std::str;

use simbiguity_ice::{
    stefan_thickness as ice_stefan_thickness, ICE_CONDUCTIVITY, ICE_DENSITY, LATENT_HEAT_FUSION,
    SECONDS_PER_DAY,
};
use simbiguity_snow::{
    stefan_thickness as snow_stefan_thickness, DEFAULT_ICE_CONDUCTIVITY, DEFAULT_ICE_DENSITY,
    LATENT_HEAT_FUSION_J_PER_KG,
};

use crate::test_reference::{diff_scene_visual_bytes, hash_scene_visuals};
use crate::visual_cache::{
    compute_cutaway_key, compute_ice_material_key, compute_ice_mesh_key, compute_ice_texture_keys,
    compute_snow_mesh_key, VisualCache,
};
use crate::{
    ice_abi_version, ice_advance, ice_commands_ptr, ice_encode, ice_fingerprint, ice_free,
    ice_last_error_len, ice_last_error_ptr, ice_mesh_count, ice_mesh_indices_len,
    ice_mesh_indices_ptr, ice_mesh_skin_len, ice_mesh_skin_ptr, ice_mesh_surface_len,
    ice_mesh_surface_ptr, ice_mesh_version, ice_mesh_vertices_len, ice_mesh_vertices_ptr, ice_new,
    ice_orbit, ice_profile_len, ice_profile_ptr, ice_readouts, ice_set_load, ice_set_salinity,
    ice_set_snow_depth, ice_set_thickness, ice_set_weather, ice_text_ptr, ice_texture_count,
    ice_texture_height, ice_texture_pixels_len, ice_texture_pixels_ptr, ice_texture_srgb,
    ice_texture_version, ice_texture_width, ice_zoom, IceView, PresetKind, ABI_VERSION,
};

/// `simbiguity-ice` and `simbiguity-snow` share identical Stefan textbook
/// constants and agree exactly on `stefan_thickness` so the two engines can
/// never drift apart.
#[test]
fn ice_and_snow_stefan_thickness_match_exactly() {
    assert_eq!(ICE_CONDUCTIVITY, DEFAULT_ICE_CONDUCTIVITY);
    assert_eq!(ICE_DENSITY, DEFAULT_ICE_DENSITY);
    assert_eq!(LATENT_HEAT_FUSION, LATENT_HEAT_FUSION_J_PER_KG);

    for &(delta_t, days) in &[(5.0, 4.0), (10.0, 10.0), (20.0, 30.0), (0.0, 10.0)] {
        let dt_s = days * SECONDS_PER_DAY;
        let h_ice = ice_stefan_thickness(
            delta_t,
            dt_s,
            ICE_CONDUCTIVITY,
            ICE_DENSITY,
            LATENT_HEAT_FUSION,
        );
        let h_snow = snow_stefan_thickness(
            delta_t,
            dt_s,
            DEFAULT_ICE_CONDUCTIVITY,
            DEFAULT_ICE_DENSITY,
            LATENT_HEAT_FUSION_J_PER_KG,
        );
        assert!(
            (h_ice - h_snow).abs() <= 1e-12,
            "Stefan mismatch at ΔT={delta_t}, days={days}: ice={h_ice}, snow={h_snow}"
        );
    }
}

/// All five presets construct cleanly through the C ABI, expose valid meshes,
/// textures, profile floats, JSON readouts, and encode non-empty draw frames.
#[test]
fn all_five_presets_build_and_encode_cleanly() {
    assert_eq!(ice_abi_version(), ABI_VERSION);
    for code in 0..5u32 {
        let h = ice_new(code);
        assert_ne!(h, 0, "preset {code} failed to construct");
        assert!(ice_mesh_count(h) >= 8);
        assert_eq!(ice_texture_count(h), 4);
        assert!(ice_mesh_version(h) >= 1);
        assert_ne!(ice_fingerprint(h), 0);

        let prof_len = ice_profile_len(h);
        assert!(prof_len >= 8 && prof_len % 4 == 0);
        assert!(!ice_profile_ptr(h).is_null());

        for id in 0..(ice_mesh_count(h) as u32) {
            assert!(!ice_mesh_vertices_ptr(h, id).is_null());
            assert!(ice_mesh_vertices_len(h, id) > 0);
            assert!(!ice_mesh_surface_ptr(h, id).is_null());
            assert!(ice_mesh_surface_len(h, id) > 0);
            assert!(!ice_mesh_indices_ptr(h, id).is_null());
            assert!(ice_mesh_indices_len(h, id) > 0);
        }
        for id in 0..(ice_texture_count(h) as u32) {
            let w = ice_texture_width(h, id);
            let ht = ice_texture_height(h, id);
            assert!(w > 0 && ht > 0);
            assert!(ice_texture_srgb(h, id) >= 0);
            assert!(!ice_texture_pixels_ptr(h, id).is_null());
            assert_eq!(ice_texture_pixels_len(h, id), (w * ht * 4) as usize);
        }

        let words = ice_encode(h, 640, 480);
        assert!(words > 0);
        assert!(!ice_commands_ptr(h).is_null());

        let len = ice_readouts(h);
        assert!(len > 50);
        let bytes = unsafe { slice::from_raw_parts(ice_text_ptr(h), len as usize) };
        let json = str::from_utf8(bytes).expect("valid UTF-8 readouts");
        assert!(json.contains("\"freezingPointC\":"));
        assert!(json.contains("\"goldSafeKg\":"));
        assert!(json.contains("\"disclaimer\":"));

        ice_free(h);
    }
}

/// Interactive setters (`weather`, `salinity`, `load`, `thickness`,
/// `snow_depth`, `advance`, `orbit`, `zoom`) update state and bump `mesh_version`.
#[test]
fn interactive_setters_update_scene_and_fingerprint() {
    let h = ice_new(1);
    assert_ne!(h, 0);
    let fp0 = ice_fingerprint(h);
    let v0 = ice_mesh_version(h);

    assert_eq!(ice_set_weather(h, -18.0, 8.0, 0.03), 0);
    assert_eq!(ice_set_load(h, 3), 0);
    assert_eq!(ice_set_thickness(h, 20.0), 0);
    assert_eq!(ice_set_snow_depth(h, 6.0), 0);
    assert_eq!(ice_advance(h, 2.0), 0);
    assert_eq!(ice_orbit(h, 0.15, -0.05), 0);
    assert_eq!(ice_zoom(h, 0.9), 0);
    assert!(ice_mesh_version(h) > v0);
    assert_ne!(ice_fingerprint(h), fp0);

    // Switch into polar sea salinity mode and advance pack.
    assert_eq!(ice_set_salinity(h, 35.0), 0);
    assert_eq!(ice_advance(h, 2.0), 0);
    let len = ice_readouts(h);
    let bytes = unsafe { slice::from_raw_parts(ice_text_ptr(h), len as usize) };
    let json = str::from_utf8(bytes).expect("utf-8");
    assert!(json.contains("\"isPolar\":true"));

    ice_free(h);
}

/// Invalid preset codes and null handles set the UTF-8 last-error buffer and
/// return error status codes without panicking.
#[test]
fn invalid_handles_and_presets_report_errors() {
    assert_eq!(ice_new(99), 0);
    assert!(ice_last_error_len() > 0);
    assert!(!ice_last_error_ptr().is_null());

    assert_eq!(ice_advance(0, 1.0), -1);
    assert_eq!(ice_set_weather(0, -10.0, 2.0, 0.0), -1);
    assert_eq!(ice_set_salinity(0, 35.0), -1);
    assert_eq!(ice_set_load(0, 1), -1);
    assert_eq!(ice_set_thickness(0, 15.0), -1);
    assert_eq!(ice_set_snow_depth(0, 5.0), -1);
    assert_eq!(ice_orbit(0, 0.1, 0.1), -1);
    assert_eq!(ice_zoom(0, 1.1), -1);
    assert_eq!(ice_encode(0, 320, 240), -1);
    assert_eq!(ice_mesh_count(0), -1);
    assert_eq!(ice_texture_count(0), -1);
    assert_eq!(ice_readouts(0), -1);
    ice_free(0);
}

/// `PresetKind::is_polar_sea` and `IceView::is_polar_mode` distinguish
/// freshwater lake presets from saline polar-sea mode.
#[test]
fn polar_mode_predicates_track_preset_and_salinity() {
    assert!(!PresetKind::BlackIce.is_polar_sea());
    assert!(PresetKind::PolarSea.is_polar_sea());

    let mut lake = IceView::new(PresetKind::BlackIce).expect("black ice view");
    assert!(!lake.is_polar_mode());
    lake.set_salinity(35.0).expect("saline switch");
    assert!(lake.is_polar_mode());

    let polar = IceView::new(PresetKind::PolarSea).expect("polar sea view");
    assert!(polar.is_polar_mode());
}

/// Verifies `ice_mesh_skin_ptr` and `ice_mesh_skin_len` expose non-empty
/// normalised GPU skin buffers for the winter walker meshes and return zero/null
/// for invalid handles.
#[test]
fn ice_abi_exposes_walker_skin_buffers() {
    let h = ice_new(0);
    assert_ne!(h, 0);
    let count = ice_mesh_count(h);
    assert!(count > 0);
    let mut skinned = 0usize;
    for id in 0..(count as u32) {
        let len = ice_mesh_skin_len(h, id);
        let ptr = ice_mesh_skin_ptr(h, id);
        if len > 0 {
            assert!(!ptr.is_null());
            assert_eq!(len % 8, 0);
            let data = unsafe { slice::from_raw_parts(ptr, len) };
            for chunk in data.chunks_exact(8) {
                let sum = chunk[4] + chunk[5] + chunk[6] + chunk[7];
                assert!((sum - 1.0).abs() <= 1e-5);
            }
            skinned += 1;
        }
    }
    assert!(
        skinned >= 3,
        "expected skinned parka, pants, and head meshes"
    );
    assert_eq!(ice_mesh_skin_len(0, 0), 0);
    assert!(ice_mesh_skin_ptr(0, 0).is_null());
    ice_free(h);
}

/// Runs a 20-tick scripted sequence with weather, salinity, snow, thickness,
/// and load control changes across freshwater (`BlackIce`) and polar
/// (`PolarSea`) presets, proving 0 differing bytes vs an uncached full rebuild
/// at every single step.
#[test]
fn frozen_lake_visuals_identical_to_full_rebuild() {
    for preset in [PresetKind::BlackIce, PresetKind::PolarSea] {
        let mut inc = IceView::new(preset).expect("incremental view");
        let mut full = IceView::new(preset).expect("reference view");
        full.rebuild_visuals_uncached_full();
        assert_eq!(
            diff_scene_visual_bytes(&inc.scene, &full.scene),
            0,
            "initial visual mismatch for {preset:?}"
        );
        assert_eq!(
            hash_scene_visuals(&inc.scene),
            hash_scene_visuals(&full.scene)
        );

        for tick in 0..20usize {
            match tick {
                3 => {
                    inc.set_load(3);
                    full.set_load(3);
                }
                5 => {
                    inc.set_weather(-18.0, -9.0, 0.04);
                    full.set_weather(-18.0, -9.0, 0.04);
                }
                8 => {
                    inc.set_snow_depth_cm(14.0);
                    full.set_snow_depth_cm(14.0);
                }
                11 => {
                    inc.set_thickness_cm(24.0);
                    full.set_thickness_cm(24.0);
                }
                14 => {
                    let next_sal = if preset.is_polar_sea() { 0.0 } else { 35.0 };
                    inc.set_salinity(next_sal).expect("inc salinity");
                    full.set_salinity(next_sal).expect("full salinity");
                }
                17 => {
                    inc.set_thickness_cm(0.0);
                    full.set_thickness_cm(0.0);
                }
                _ => {}
            }
            inc.advance_days(0.35);
            full.advance_days_timed(0.35, true);

            assert_eq!(inc.fingerprint(), full.fingerprint());
            let diffs = diff_scene_visual_bytes(&inc.scene, &full.scene);
            assert_eq!(
                diffs, 0,
                "preset {preset:?} tick {tick} differed by {diffs} bytes vs uncached full rebuild"
            );
            assert_eq!(
                hash_scene_visuals(&inc.scene),
                hash_scene_visuals(&full.scene),
                "preset {preset:?} tick {tick} visual hash diverged"
            );
        }
    }
}

/// Verifies `VisualCache` dirty keys, per-asset skip semantics, and
/// `mesh_version` / `texture_version` / `ice_texture_version` revision tracking
/// across control edits and live ticks.
#[test]
fn visual_cache_skips_unchanged_assets_and_tracks_versions() {
    let noise = simbiguity_texture::Noise::new(4041);
    let mut cache = VisualCache::new(&noise);
    assert!(cache.check_and_update(0, [1, 2]));
    assert!(!cache.check_and_update(0, [1, 2]));
    assert!(cache.check_and_update(0, [1, 3]));
    assert!(cache.check_and_update(1, [1, 2]));
    assert!(!cache.check_and_update(1, [1, 2]));

    let mut view = IceView::new(PresetKind::BlackIce).expect("black ice");
    let mv0 = view.mesh_version();
    let tv0 = view.texture_version();
    assert!(mv0 >= 1 && tv0 >= 1);

    // Changing highlighted load or weather forcing alone does not alter any
    // mesh or texture inputs, so neither version advances.
    view.set_load(3);
    assert_eq!(view.mesh_version(), mv0);
    assert_eq!(view.texture_version(), tv0);

    view.set_weather(-16.0, 5.0, 0.02);
    assert_eq!(view.mesh_version(), mv0);
    assert_eq!(view.texture_version(), tv0);

    // Changing thickness and snow depth updates both meshes and textures.
    let ice_key_before = compute_ice_mesh_key(&view.column, 0, false);
    let snow_key_before = compute_snow_mesh_key(&view.column, false);
    let mat_key_before = compute_ice_material_key(&view.column, false);
    let (alb_before, norm_before, _) = compute_ice_texture_keys(&view.column, 0, false);
    let cut_before = compute_cutaway_key(&view.column);

    view.set_thickness_cm(25.0);
    assert!(view.mesh_version() > mv0);
    assert!(view.texture_version() > tv0);
    assert_ne!(compute_ice_mesh_key(&view.column, 0, false), ice_key_before);
    let (alb_after, norm_after, _) = compute_ice_texture_keys(&view.column, 0, false);
    assert_ne!(alb_after, alb_before);
    assert_ne!(norm_after, norm_before);

    let mv1 = view.mesh_version();
    let tv1 = view.texture_version();
    view.set_snow_depth_cm(12.0);
    assert!(view.mesh_version() > mv1);
    assert!(view.texture_version() > tv1);
    assert_ne!(compute_snow_mesh_key(&view.column, false), snow_key_before);

    // Switching salinity into polar sea mode changes material, cutaway, and meshes.
    let mv2 = view.mesh_version();
    let tv2 = view.texture_version();
    view.set_salinity(35.0).expect("polar switch");
    assert!(view.mesh_version() > mv2);
    assert!(view.texture_version() > tv2);
    assert_ne!(compute_ice_material_key(&view.column, true), mat_key_before);
    assert_ne!(compute_cutaway_key(&view.column), cut_before);

    // C-ABI `ice_texture_version` returns 0 on null handle and tracks live changes.
    assert_eq!(ice_texture_version(0), 0);
    let h = ice_new(1);
    assert_ne!(h, 0);
    let c_tv0 = ice_texture_version(h);
    assert!(c_tv0 >= 1);
    assert_eq!(ice_set_load(h, 2), 0);
    assert_eq!(ice_texture_version(h), c_tv0);
    assert_eq!(ice_set_thickness(h, 30.0), 0);
    assert!(ice_texture_version(h) > c_tv0);
    ice_free(h);
}

/// Prints per-phase millisecond timings (`column`, `walker`, `pack`,
/// `rebuild_visuals`, `total`) for `advance_days(0.35)` on both `BlackIce` and
/// `PolarSea`, comparing incremental rebuilds against the uncached baseline.
#[test]
#[ignore = "print_only"]
fn frozen_lake_tick_phase_breakdown() {
    use simbiguity_core::timing::median;
    use std::vec::Vec;

    const TICKS: usize = 20;
    for preset in [PresetKind::BlackIce, PresetKind::PolarSea] {
        let mut inc = IceView::new(preset).expect("incremental view");
        let mut full = IceView::new(preset).expect("baseline view");

        let mut inc_col = Vec::with_capacity(TICKS);
        let mut inc_walk = Vec::with_capacity(TICKS);
        let mut inc_pack = Vec::with_capacity(TICKS);
        let mut inc_vis = Vec::with_capacity(TICKS);
        let mut inc_tot = Vec::with_capacity(TICKS);
        let mut full_vis = Vec::with_capacity(TICKS);
        let mut full_tot = Vec::with_capacity(TICKS);

        for _ in 0..TICKS {
            let ti = inc.advance_days_timed(0.35, false);
            let tf = full.advance_days_timed(0.35, true);
            inc_col.push(ti.column_ms);
            inc_walk.push(ti.walker_ms);
            inc_pack.push(ti.pack_ms);
            inc_vis.push(ti.rebuild_visuals_ms);
            inc_tot.push(ti.total_ms);
            full_vis.push(tf.rebuild_visuals_ms);
            full_tot.push(tf.total_ms);
        }

        let inc_med = median(&inc_tot);
        let full_med = median(&full_tot);
        std::eprintln!(
            "PHASE_BREAKDOWN preset={preset:?} inc_median_ms={inc_med:.3} (col={:.3} walk={:.3} pack={:.3} vis={:.3}) | full_median_ms={full_med:.3} (vis={:.3}) | speedup={:.2}x",
            median(&inc_col),
            median(&inc_walk),
            median(&inc_pack),
            median(&inc_vis),
            median(&full_vis),
            full_med / inc_med.max(1e-9),
        );
    }
}

/// Same-run interleaved ratio regression guard verifying that an incremental
/// frozen-lake live tick (`BlackIce` + `PolarSea`, `advance_days(0.35)`) achieves
/// at least 4.0× speedup (`median_ratio <= 0.25`) over the uncached full-rebuild
/// baseline in the same run.
#[test]
#[ignore = "same_run_ratio"]
fn frozen_lake_live_tick_cost() {
    use simbiguity_core::timing::{check_ratio_budget, measure_interleaved_ratio};

    const ROUNDS: usize = 7;
    const TICKS_PER_ROUND: usize = 3;
    const MIN_SPEEDUP: f64 = 4.0; // target >= 4.0x speedup vs uncached full rebuild
    const MAX_RATIO: f64 = 1.0 / MIN_SPEEDUP;
    const ADVISORY_TICK_MS: f64 = 8.0; // advisory <= 8 ms per live tick on x86 reference

    let mut inc_lake = IceView::new(PresetKind::BlackIce).expect("inc lake");
    let mut inc_polar = IceView::new(PresetKind::PolarSea).expect("inc polar");
    let mut full_lake = IceView::new(PresetKind::BlackIce).expect("full lake");
    let mut full_polar = IceView::new(PresetKind::PolarSea).expect("full polar");

    // Warm up lazy caches (cutaway sparkle / brine streamer) before timing.
    inc_lake.advance_days(0.35);
    inc_polar.advance_days(0.35);
    full_lake.advance_days_timed(0.35, true);
    full_polar.advance_days_timed(0.35, true);

    let measurement = measure_interleaved_ratio(
        ROUNDS,
        || {
            for _ in 0..TICKS_PER_ROUND {
                inc_lake.advance_days(0.35);
                inc_polar.advance_days(0.35);
            }
        },
        || {
            for _ in 0..TICKS_PER_ROUND {
                full_lake.advance_days_timed(0.35, true);
                full_polar.advance_days_timed(0.35, true);
            }
        },
    );

    let per_tick_ms = measurement.median_subject_ms / (2 * TICKS_PER_ROUND) as f64;
    let speedup = 1.0 / measurement.median_ratio.max(1e-9);
    std::eprintln!(
        "frozen_lake_live_tick_cost: median_ratio={:.4}x speedup={:.2}x (target >= {:.1}x) per_tick={:.3}ms (advisory <= {:.1}ms) (subject={:.3}ms ref={:.3}ms)",
        measurement.median_ratio,
        speedup,
        MIN_SPEEDUP,
        per_tick_ms,
        ADVISORY_TICK_MS,
        measurement.median_subject_ms,
        measurement.median_reference_ms,
    );

    if let Err(msg) = check_ratio_budget(
        &measurement,
        MAX_RATIO,
        cfg!(not(coverage)),
        "frozen_lake_live_tick_cost",
    ) {
        panic!("{msg}");
    }
    if cfg!(not(coverage)) {
        assert!(
            speedup >= MIN_SPEEDUP,
            "expected >= {MIN_SPEEDUP}x speedup, got {speedup:.2}x"
        );
    }
    if cfg!(all(not(coverage), not(debug_assertions))) {
        assert!(
            per_tick_ms <= ADVISORY_TICK_MS,
            "expected per-tick median <= {ADVISORY_TICK_MS} ms, got {per_tick_ms:.3} ms"
        );
    }
    assert_eq!(inc_lake.fingerprint(), full_lake.fingerprint());
    assert_eq!(inc_polar.fingerprint(), full_polar.fingerprint());
}
