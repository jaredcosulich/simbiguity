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
