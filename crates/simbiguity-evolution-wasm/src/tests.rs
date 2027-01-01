//! Native unit and C-ABI tests for `simbiguity-evolution-wasm`.

use std::slice;
use std::str;
use std::time::Instant;

use simbiguity_evolution::PredatorModel;

use crate::scene_presets::cline_effective_selection;
use crate::{
    evolution_abi_version, evolution_advance, evolution_commands_ptr, evolution_encode,
    evolution_fingerprint, evolution_free, evolution_last_error_len, evolution_last_error_ptr,
    evolution_mesh_count, evolution_mesh_indices_len, evolution_mesh_indices_ptr,
    evolution_mesh_skin_len, evolution_mesh_skin_ptr, evolution_mesh_surface_len,
    evolution_mesh_surface_ptr, evolution_mesh_version, evolution_mesh_vertices_len,
    evolution_mesh_vertices_ptr, evolution_new, evolution_orbit, evolution_readouts,
    evolution_series_len, evolution_series_ptr, evolution_set_dominance, evolution_set_migration,
    evolution_set_population, evolution_set_predation, evolution_set_soot, evolution_set_year,
    evolution_step_cline_frequency, evolution_step_cline_width, evolution_text_ptr,
    evolution_texture_count, evolution_texture_height, evolution_texture_pixels_len,
    evolution_texture_pixels_ptr, evolution_texture_srgb, evolution_texture_width, evolution_zoom,
    EvolutionView, PresetKind, ABI_VERSION, MOTH_COUNT,
};

fn read_text(handle: usize) -> std::string::String {
    let len = evolution_readouts(handle);
    assert!(len > 0, "expected positive readout length, got {len}");
    let ptr = evolution_text_ptr(handle);
    assert!(!ptr.is_null());
    // SAFETY: `ptr` points to the handle's UTF-8 readout buffer of length `len`.
    let bytes = unsafe { slice::from_raw_parts(ptr, len as usize) };
    str::from_utf8(bytes)
        .expect("valid utf-8 readouts")
        .to_string()
}

/// ABI version constant matches `evolution_abi_version()` and unknown preset
/// codes return a null handle with a non-empty UTF-8 error message.
#[test]
fn abi_version_and_invalid_preset_error() {
    assert_eq!(evolution_abi_version(), ABI_VERSION);
    let bad = evolution_new(99);
    assert_eq!(bad, 0);
    let err_len = evolution_last_error_len();
    assert!(err_len > 0);
    assert!(!evolution_last_error_ptr().is_null());
    assert_eq!(evolution_set_soot(0, 0.5), -1);
}

/// Every showcase preset constructs cleanly, exposes valid woodland meshes and
/// sRGB bark/floor textures, encodes non-empty WebGL2 command buffers, and
/// produces valid JSON readouts.
#[test]
fn all_five_presets_encode_and_report_readouts() {
    for code in 0..=4u32 {
        let h = evolution_new(code);
        assert_ne!(h, 0, "preset {code} should allocate");
        assert!(evolution_mesh_count(h) >= 4);
        assert!(evolution_texture_count(h) >= 3);
        assert!(evolution_mesh_version(h) >= 1);

        // Verify mesh 0 buffers and texture 0 dimensions.
        assert!(evolution_mesh_vertices_len(h, 0) > 0);
        assert!(!evolution_mesh_vertices_ptr(h, 0).is_null());
        assert!(evolution_mesh_indices_len(h, 0) > 0);
        assert!(!evolution_mesh_indices_ptr(h, 0).is_null());
        assert!(evolution_mesh_surface_len(h, 0) > 0);
        assert!(!evolution_mesh_surface_ptr(h, 0).is_null());

        assert!(evolution_texture_width(h, 0) > 0);
        assert!(evolution_texture_height(h, 0) > 0);
        assert_eq!(evolution_texture_srgb(h, 0), 1);
        assert!(evolution_texture_pixels_len(h, 0) > 0);
        assert!(!evolution_texture_pixels_ptr(h, 0).is_null());

        let words = evolution_encode(h, 640, 480);
        assert!(words > 0);
        assert!(!evolution_commands_ptr(h).is_null());

        let json = read_text(h);
        assert!(json.contains("\"preset\":"));
        assert!(json.contains("\"melanic\":"));
        assert!(evolution_series_len(h) > 0);
        assert!(!evolution_series_ptr(h).is_null());

        evolution_free(h);
    }
}

/// Interactive setters (`soot`, `year`, `predation`, `population`, `dominance`,
/// `migration`), camera controls (`orbit`/`zoom`), and `advance` update the
/// scene cleanly and reject out-of-range inputs.
#[test]
fn c_abi_setters_and_determinism_fingerprint() {
    let a = evolution_new(PresetKind::Industrial1895 as u32);
    let b = evolution_new(PresetKind::Industrial1895 as u32);
    assert_ne!(a, 0);
    assert_ne!(b, 0);

    assert_eq!(evolution_set_soot(a, 0.85), 0);
    assert_eq!(evolution_set_soot(b, 0.85), 0);
    assert_eq!(evolution_set_predation(a, 0.55), 0);
    assert_eq!(evolution_set_predation(b, 0.55), 0);
    assert_eq!(evolution_set_dominance(a, 0.8), 0);
    assert_eq!(evolution_set_dominance(b, 0.8), 0);
    assert_eq!(evolution_advance(a, 15), 0);
    assert_eq!(evolution_advance(b, 15), 0);
    assert_eq!(evolution_orbit(a, 0.2, 0.1), 0);
    assert_eq!(evolution_zoom(a, 0.9), 0);

    let fp_a = evolution_fingerprint(a);
    let fp_b = evolution_fingerprint(b);
    assert_ne!(fp_a, 0);
    assert_eq!(fp_a, fp_b);

    // Year scrubbing and validation errors.
    assert_eq!(evolution_set_year(a, 1956.0), 0);
    assert_eq!(evolution_set_year(a, 2003.0), 0);
    assert_eq!(evolution_set_year(a, 1700.0), -1);
    assert_eq!(evolution_set_soot(a, 1.5), -1);
    assert_eq!(evolution_set_population(a, 0), -1);
    assert_eq!(evolution_set_population(a, 50), 0);
    assert_eq!(evolution_set_migration(a, 0.2), 0);
    assert_eq!(evolution_set_migration(a, 0.9), -1);

    evolution_free(a);
    evolution_free(b);
}

/// Every `PresetKind` reports documented defaults for start year, diploid
/// population size `N`, avian predation mortality, and cline migration rate.
#[test]
fn preset_kind_metadata_defaults() {
    assert_eq!(PresetKind::Clean1848.start_year(), 1848.0);
    assert_eq!(PresetKind::Industrial1895.start_year(), 1848.0);
    assert_eq!(PresetKind::Recovery2000.start_year(), 1956.0);
    assert_eq!(PresetKind::DriftLab.default_n(), 50);
    assert_eq!(PresetKind::Clean1848.default_n(), 500);
    assert!((PresetKind::DriftLab.default_predation() - 0.0).abs() <= 1e-12);
    assert!((PresetKind::Industrial1895.default_predation() - 0.45).abs() <= 1e-12);
    assert!((PresetKind::Cline.default_migration() - 0.12).abs() <= 1e-12);
}

/// Verifies `evolution_mesh_skin_ptr` and `evolution_mesh_skin_len` expose the
/// 3-bone GPU-skinned foreground hero peppered moth buffer and reject null handles.
#[test]
fn evolution_abi_exposes_hero_moth_skin_buffer() {
    let h = evolution_new(0);
    assert_ne!(h, 0);
    let count = evolution_mesh_count(h);
    assert!(count > 0);
    let mut skinned = 0usize;
    for id in 0..(count as u32) {
        let len = evolution_mesh_skin_len(h, id);
        let ptr = evolution_mesh_skin_ptr(h, id);
        if len > 0 {
            assert!(!ptr.is_null());
            assert_eq!(len % 8, 0);
            let data = unsafe { core::slice::from_raw_parts(ptr, len) };
            for chunk in data.chunks_exact(8) {
                let sum = chunk[4] + chunk[5] + chunk[6] + chunk[7];
                assert!((sum - 1.0).abs() <= 1e-5);
            }
            skinned += 1;
        }
    }
    assert!(
        skinned >= 1,
        "expected at least one skinned foreground moth mesh"
    );
    assert_eq!(evolution_mesh_skin_len(0, 0), 0);
    assert!(evolution_mesh_skin_ptr(0, 0).is_null());
    evolution_free(h);
}

/// Verifies `evolution_step_cline_width`, `evolution_step_cline_frequency`,
/// `cline_effective_selection`, and the cline preset JSON readouts expose
/// Nagylaki's closed-form width and profile while rejecting invalid inputs.
#[test]
fn c_abi_step_cline_theory_and_readouts() {
    let w = evolution_step_cline_width(0.32, 0.005);
    assert!((w - 192.0_f64.sqrt()).abs() <= 1e-9);
    assert_eq!(evolution_last_error_len(), 0);

    let p0 = evolution_step_cline_frequency(0.32, 0.005, 0.0);
    assert_eq!(p0, 0.5);
    let p_right = evolution_step_cline_frequency(0.32, 0.005, 0.5);
    let p_left = evolution_step_cline_frequency(0.32, 0.005, -0.5);
    assert!((p_right - 0.464891).abs() <= 1e-6);
    assert!((p_left + p_right - 1.0).abs() <= 1e-12);

    // Invalid parameters return NaN and populate the last-error buffer.
    assert!(evolution_step_cline_width(0.8, 0.005).is_nan());
    assert!(evolution_last_error_len() > 0);
    assert!(evolution_step_cline_width(0.2, 0.0).is_nan());
    assert!(evolution_last_error_len() > 0);
    assert!(evolution_step_cline_frequency(0.2, 0.005, f64::NAN).is_nan());
    assert!(evolution_last_error_len() > 0);

    let pred = PredatorModel::new(0.45, 0.24).expect("predator");
    let s_eff = cline_effective_selection(pred, 1.0);
    assert!(s_eff > 0.0);
    let zero_pred = PredatorModel::new(0.0, 0.24).expect("zero predator");
    assert_eq!(cline_effective_selection(zero_pred, 1.0), 0.0);

    let h = evolution_new(PresetKind::Cline as u32);
    assert_ne!(h, 0);
    let json = read_text(h);
    assert!(json.contains("\"clineSelectionS\":"));
    assert!(json.contains("\"clineTheoryWidth\":"));
    assert!(json.contains("\"clineTheory\":["));
    assert!(!json.contains("\"clineTheory\":[]"));
    evolution_free(h);
}

/// Advisory bridge real-time budget: encoding one 3D woodland frame with 400
/// instanced peppered moths at `800 × 600` completes within 16.7 ms (60 fps).
#[test]
#[ignore = "realtime_budget"]
fn moth_woodland_frame_encode() {
    let mut view = EvolutionView::new(PresetKind::Industrial1895).expect("industrial view");
    assert_eq!(MOTH_COUNT, 400);
    assert!(view.trunk_count() >= 8);
    // Warm up buffers.
    assert!(view.encode(800, 600) > 0);

    let mut samples_ms = std::vec::Vec::with_capacity(20);
    for _ in 0..20 {
        let t0 = Instant::now();
        let words = view.encode(800, 600);
        assert!(words > 0);
        samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    samples_ms.sort_by(|a, b| a.total_cmp(b));
    let p99_idx = ((samples_ms.len() * 99) / 100).min(samples_ms.len() - 1);
    let p99_ms = samples_ms[p99_idx];
    assert!(
        p99_ms <= 16.7,
        "400-moth woodland frame encode p99 took {p99_ms:.3} ms (budget <= 16.7 ms)"
    );
}
