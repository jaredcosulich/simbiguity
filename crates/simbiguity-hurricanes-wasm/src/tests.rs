//! Unit tests for `simbiguity-hurricanes-wasm`: presets, thermodynamic coupling,
//! 3D scene encoding, camera modes, readouts, and C-ABI exports.

use simbiguity_core::Simulation;

use crate::presets::{
    build_preset_params, default_tropopause_outflow_c, enthalpy_disequilibrium, CameraMode,
    PresetKind,
};
use crate::scene::HurricaneView;
use crate::{
    hurricanes_abi_version, hurricanes_cloud_volume_len, hurricanes_cloud_volume_ptr,
    hurricanes_cloud_volume_size, hurricanes_commands_ptr, hurricanes_encode,
    hurricanes_fingerprint, hurricanes_free, hurricanes_landfall, hurricanes_last_error_len,
    hurricanes_last_error_ptr, hurricanes_mesh_count, hurricanes_mesh_indices_len,
    hurricanes_mesh_indices_ptr, hurricanes_mesh_surface_len, hurricanes_mesh_surface_ptr,
    hurricanes_mesh_version, hurricanes_mesh_vertices_len, hurricanes_mesh_vertices_ptr,
    hurricanes_new, hurricanes_orbit, hurricanes_preset, hurricanes_readouts,
    hurricanes_set_camera_mode, hurricanes_set_latitude, hurricanes_set_outflow,
    hurricanes_set_sst, hurricanes_set_track, hurricanes_step, hurricanes_text_ptr,
    hurricanes_texture_count, hurricanes_texture_height, hurricanes_texture_pixels_len,
    hurricanes_texture_pixels_ptr, hurricanes_texture_srgb, hurricanes_texture_version,
    hurricanes_texture_width, hurricanes_zoom, ABI_VERSION,
};

/// Verifies `PresetKind` and `CameraMode` round-trip codes and strings.
#[test]
fn presets_and_camera_modes_decode_cleanly() {
    for code in 0..=5 {
        let p = PresetKind::from_code(code).expect("valid preset code");
        assert!(!p.slug().is_empty());
        let (_cfg, env, sst, outflow, _seed) = build_preset_params(p);
        assert!(env.sst_k > 290.0);
        assert!(sst > 20.0 && outflow < -40.0);
    }
    assert!(PresetKind::from_code(99).is_none());
    assert_eq!(PresetKind::Eye.default_camera_mode(), CameraMode::Eye);
    assert_eq!(PresetKind::Orbit.default_camera_mode(), CameraMode::Orbit);

    assert_eq!(CameraMode::from_code(0), Some(CameraMode::Orbit));
    assert_eq!(CameraMode::from_code(1), Some(CameraMode::Eye));
    assert_eq!(CameraMode::from_code(2), None);
    assert_eq!(CameraMode::Orbit.as_str(), "orbit");
    assert_eq!(CameraMode::Eye.as_str(), "eye");
}

/// Verifies `simbiguity-weather` thermodynamic coupling produces higher enthalpy
/// disequilibrium at warmer SST and a cold tropical tropopause outflow temperature.
#[test]
fn weather_thermodynamic_coupling_scales_with_sst() {
    let t_out = default_tropopause_outflow_c();
    assert!(
        (-85.0..=-40.0).contains(&t_out),
        "tropopause outflow should be cold (-85..-40 C), got {t_out}"
    );
    let dk_26 = enthalpy_disequilibrium(26.0, 1000.0);
    let dk_31 = enthalpy_disequilibrium(31.0, 1000.0);
    assert!(
        dk_31 > dk_26 && dk_26 > 5_000.0,
        "warmer SST must raise enthalpy disequilibrium: 26C={dk_26}, 31C={dk_31}"
    );
}

/// Verifies `HurricaneView` encodes valid command buffers in Orbit and Eye modes,
/// raises PI with SST, decays over landfall, and flips spin across the equator.
#[test]
fn view_scene_encoding_and_physics_controls() {
    let mut view = HurricaneView::new(PresetKind::Orbit).expect("orbit view");
    let words_orbit = view.encode(640, 480);
    assert!(words_orbit > 100, "orbit frame should emit commands");

    // Eye mode encodes cleanly and allows look/altitude adjustments.
    view.set_camera_mode(CameraMode::Eye);
    view.orbit(0.2, 0.1);
    view.zoom(1.1);
    let words_eye = view.encode(640, 480);
    assert!(words_eye > 100, "eye frame should emit commands");

    // SST sweep raises Emanuel potential intensity.
    view.set_sst(26.0).unwrap();
    let pi_26 = view.storm.state().potential_intensity_m_s;
    view.set_sst(31.0).unwrap();
    let pi_31 = view.storm.state().potential_intensity_m_s;
    assert!(pi_31 > pi_26);

    // Colder outflow raises PI.
    view.set_outflow(-72.0).unwrap();
    assert!(view.storm.state().potential_intensity_m_s > pi_31);

    // Invalid parameters return errors.
    assert!(view.set_sst(5.0).is_err());
    assert!(view.set_outflow(10.0).is_err());
    assert!(view.set_latitude(80.0).is_err());
    assert!(view.set_track(f64::NAN, 0.0).is_err());
    assert!(view.step_hours(0.0).is_err());

    // Landfall steering moves storm onto land and weakens it over time.
    view.set_preset(PresetKind::Landfall).unwrap();
    view.set_landfall(true);
    let v0 = view.storm.state().vmax_m_s;
    view.step_hours(12.0).unwrap();
    assert!(view.storm.state().vmax_m_s < v0);
    view.set_landfall(false);
    assert!(!view.landfall_steered);

    // Equator suppresses potential intensity.
    view.set_latitude(0.0).unwrap();
    assert_eq!(view.storm.state().potential_intensity_m_s, 0.0);
}

/// Verifies every exported C-ABI function, including error handling on null/invalid inputs.
#[test]
fn c_abi_exports_round_trip_and_validate() {
    assert_eq!(hurricanes_abi_version(), ABI_VERSION);
    assert_eq!(hurricanes_new(99), 0);
    assert!(hurricanes_last_error_len() > 0);
    assert!(!hurricanes_last_error_ptr().is_null());

    // Null handle returns negative error code cleanly.
    assert_eq!(hurricanes_step(0, 1.0), -1);

    let h = hurricanes_new(0);
    assert_ne!(h, 0);
    assert!(hurricanes_mesh_version(h) >= 1);
    assert!(hurricanes_texture_version(h) >= 1);
    assert_ne!(hurricanes_fingerprint(h), 0);

    let mesh_count = hurricanes_mesh_count(h);
    assert!(mesh_count >= 4);
    assert!(!hurricanes_mesh_vertices_ptr(h, 0).is_null());
    assert!(hurricanes_mesh_vertices_len(h, 0) > 0);
    assert!(!hurricanes_mesh_indices_ptr(h, 0).is_null());
    assert!(hurricanes_mesh_indices_len(h, 0) > 0);
    let _ = hurricanes_mesh_surface_ptr(h, 0);
    let _ = hurricanes_mesh_surface_len(h, 0);

    let tex_count = hurricanes_texture_count(h);
    assert!(tex_count >= 5);
    assert!(hurricanes_texture_width(h, 0) > 0);
    assert!(hurricanes_texture_height(h, 0) > 0);
    assert!(hurricanes_texture_srgb(h, 0) >= 0);
    assert!(!hurricanes_texture_pixels_ptr(h, 0).is_null());
    assert!(hurricanes_texture_pixels_len(h, 0) > 0);

    assert!(hurricanes_cloud_volume_size(h) > 0);
    assert!(hurricanes_cloud_volume_len(h) > 0);
    assert!(!hurricanes_cloud_volume_ptr(h).is_null());

    assert_eq!(hurricanes_set_sst(h, 30.0), 0);
    assert_eq!(hurricanes_set_outflow(h, -62.0), 0);
    assert_eq!(hurricanes_set_latitude(h, -20.0), 0);
    assert_eq!(hurricanes_set_track(h, 5.0, -0.5), 0);
    assert_eq!(hurricanes_landfall(h, 1), 0);
    assert_eq!(hurricanes_set_camera_mode(h, 1), 0);
    assert_eq!(hurricanes_orbit(h, 0.1, 0.05), 0);
    assert_eq!(hurricanes_zoom(h, 0.95), 0);
    assert_eq!(hurricanes_step(h, 2.0), 0);
    assert_eq!(hurricanes_preset(h, 0), 0);
    assert_eq!(hurricanes_preset(h, 99), -1);
    assert_eq!(hurricanes_set_camera_mode(h, 99), -1);

    let words = hurricanes_encode(h, 320, 240);
    assert!(words > 100);
    assert!(!hurricanes_commands_ptr(h).is_null());

    let text_len = hurricanes_readouts(h);
    assert!(text_len > 50);
    assert!(!hurricanes_text_ptr(h).is_null());

    hurricanes_free(h);
    hurricanes_free(0);
}

/// Verifies `HurricaneView::sync_textures_and_scene` skips redundant cloud-coverage
/// and ocean-wave rebakes when storm state and time are unchanged, and bumps
/// `texture_version()` only when inputs actually change.
#[test]
fn sync_textures_skips_unchanged_ocean_and_coverage_rebuilds() {
    let mut view = HurricaneView::new(PresetKind::Orbit).expect("orbit view");
    let v0 = view.texture_version();

    // Repeated sync without stepping or mutating storm state must skip rebakes.
    view.sync_textures_and_scene();
    assert_eq!(
        view.texture_version(),
        v0,
        "unchanged storm state and time must not rebake textures"
    );

    // Camera-only updates must not rebake textures either.
    view.orbit(0.15, -0.05);
    view.zoom(0.95);
    view.sync_textures_and_scene();
    assert_eq!(view.texture_version(), v0);

    // Stepping advances both cloud coverage and ocean wave time -> rebake once.
    view.step_hours(0.25).expect("step");
    let v1 = view.texture_version();
    assert!(v1 > v0, "stepping storm must bump texture_version");

    // Second sync immediately after stepping must again be a no-op.
    view.sync_textures_and_scene();
    assert_eq!(view.texture_version(), v1);
}

/// Per-stage timing breakdown (p50/p99/max) for a 3D hurricane showcase frame
/// across `step_storm`, `sync_textures_and_scene`, `refresh_readouts`, and
/// `encode`, asserting every stage and the combined storm+texture frame hold
/// <= 4.0 ms at p99.
#[test]
#[ignore = "realtime_budget"]
fn storm_frame_stage_timings() {
    const FRAMES: usize = 60;
    const STAGE_BUDGET_MS: f64 = 4.0;

    let mut view = HurricaneView::new(PresetKind::Orbit).expect("stage timing hurricane view");
    // Warm up caches and first-frame GPU upload state.
    view.step_hours(0.25).expect("warmup step");
    let _ = view.encode(1280, 720);

    let mut step_ms = std::vec::Vec::with_capacity(FRAMES);
    let mut textures_ms = std::vec::Vec::with_capacity(FRAMES);
    let mut readouts_ms = std::vec::Vec::with_capacity(FRAMES);
    let mut encode_ms = std::vec::Vec::with_capacity(FRAMES);
    let mut step_plus_textures_ms = std::vec::Vec::with_capacity(FRAMES);

    for _ in 0..FRAMES {
        let t0 = std::time::Instant::now();
        view.step_storm_only(0.25).expect("step_storm_only");
        let s_ms = t0.elapsed().as_secs_f64() * 1_000.0;
        step_ms.push(s_ms);

        let t1 = std::time::Instant::now();
        view.sync_cameras_to_eye();
        view.sync_textures_and_scene();
        let tx_ms = t1.elapsed().as_secs_f64() * 1_000.0;
        textures_ms.push(tx_ms);
        step_plus_textures_ms.push(s_ms + tx_ms);

        let t2 = std::time::Instant::now();
        view.refresh_readouts();
        readouts_ms.push(t2.elapsed().as_secs_f64() * 1_000.0);

        let t3 = std::time::Instant::now();
        let words = view.encode(1280, 720);
        encode_ms.push(t3.elapsed().as_secs_f64() * 1_000.0);
        std::hint::black_box(words);
        assert!(words > 0);
    }

    for (label, samples) in [
        ("step_storm", step_ms),
        ("sync_textures_and_scene", textures_ms),
        ("step_plus_textures", step_plus_textures_ms),
        ("refresh_readouts", readouts_ms),
        ("encode", encode_ms),
    ] {
        let stats = simbiguity_core::timing::FramePacingStats::from_samples_ms(samples);
        let name = std::format!("hurricanes_stage.{label}");
        std::println!("{}", stats.summary(&name));
        stats
            .check_budget(STAGE_BUDGET_MS, true, &name)
            .unwrap_or_else(|e| panic!("{e}"));
    }
}

fn read_bench_budget_ratio(key: &str) -> f64 {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let text = std::fs::read_to_string(root.join("site/bench-budget.txt"))
        .expect("read site/bench-budget.txt");
    text.lines()
        .map(str::trim)
        .find_map(|line| {
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let mut parts = line.split_whitespace();
            if parts.next()? != "max_ratio" {
                return None;
            }
            if parts.next()? != key {
                return None;
            }
            parts.next()?.parse::<f64>().ok()
        })
        .unwrap_or_else(|| panic!("missing `max_ratio {key}` in site/bench-budget.txt"))
}

fn read_recorded_hurricanes_browser_ratio(variant: &str) -> Option<f64> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let text = std::fs::read_to_string(root.join("site/status/bench.json")).ok()?;
    let marker = std::format!("\"slug\": \"hurricanes\",\n    \"variant\": \"{variant}\"");
    let start = text.find(&marker)?;
    let rest = &text[start..];
    let ratio_key = "\"ratio\": ";
    let ratio_pos = rest.find(ratio_key)?;
    let after = &rest[ratio_pos + ratio_key.len()..];
    let end = after
        .find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-')
        .unwrap_or(after.len());
    after[..end].parse::<f64>().ok()
}

/// Plan acceptance value (target): `site/bench-budget.txt` pins
/// `max_ratio hurricanes` to <= 3.0, any recorded scalar browser-bench ratio
/// stays <= 3.0, and the scalar `HurricaneView` step+encode path executes cleanly.
#[test]
fn hurricanes_browser_ratio() {
    const CEILING: f64 = 3.0;
    const FRAMES: usize = 4;
    let budget = read_bench_budget_ratio("hurricanes");
    assert!(
        budget <= CEILING,
        "site/bench-budget.txt max_ratio hurricanes {budget} > {CEILING}"
    );
    if let Some(measured) = read_recorded_hurricanes_browser_ratio("scalar") {
        assert!(
            measured <= CEILING,
            "recorded scalar hurricanes browser ratio {measured} > {CEILING}"
        );
    }
    let mut view = HurricaneView::new(PresetKind::Orbit).expect("orbit view");
    for _ in 0..FRAMES {
        view.storm
            .try_step_scalar(simbiguity_core::Seconds(900.0))
            .expect("scalar storm step");
        view.sync_visuals();
        assert!(view.encode(640, 480) > 100);
    }
    assert!(view.storm.state().vmax_m_s.is_finite());
}

/// Plan acceptance value (target): `site/bench-budget.txt` pins
/// `max_ratio hurricanes_simd` to <= 3.0, any recorded SIMD browser-bench
/// ratio stays <= 3.0, and the SIMD `HurricaneView` step+encode path matches
/// the scalar storm fingerprint bit-for-bit.
#[test]
fn hurricanes_simd_browser_ratio() {
    const CEILING: f64 = 3.0;
    const FRAMES: usize = 4;
    let budget = read_bench_budget_ratio("hurricanes_simd");
    assert!(
        budget <= CEILING,
        "site/bench-budget.txt max_ratio hurricanes_simd {budget} > {CEILING}"
    );
    if let Some(measured) = read_recorded_hurricanes_browser_ratio("simd") {
        assert!(
            measured <= CEILING,
            "recorded SIMD hurricanes browser ratio {measured} > {CEILING}"
        );
    }
    let mut simd_view = HurricaneView::new(PresetKind::Orbit).expect("simd orbit view");
    let mut scalar_view = HurricaneView::new(PresetKind::Orbit).expect("scalar orbit view");
    for _ in 0..FRAMES {
        simd_view
            .storm
            .try_step(simbiguity_core::Seconds(900.0))
            .expect("simd storm step");
        scalar_view
            .storm
            .try_step_scalar(simbiguity_core::Seconds(900.0))
            .expect("scalar storm step");
        simd_view.sync_visuals();
        assert!(simd_view.encode(640, 480) > 100);
    }
    assert_eq!(simd_view.fingerprint(), scalar_view.fingerprint());
}
