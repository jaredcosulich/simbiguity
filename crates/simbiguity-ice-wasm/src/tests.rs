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

use crate::{
    ice_abi_version, ice_advance, ice_commands_ptr, ice_encode, ice_fingerprint, ice_free,
    ice_last_error_len, ice_last_error_ptr, ice_mesh_count, ice_mesh_indices_len,
    ice_mesh_indices_ptr, ice_mesh_skin_len, ice_mesh_skin_ptr, ice_mesh_surface_len,
    ice_mesh_surface_ptr, ice_mesh_version, ice_mesh_vertices_len, ice_mesh_vertices_ptr, ice_new,
    ice_orbit, ice_profile_len, ice_profile_ptr, ice_readouts, ice_set_load, ice_set_salinity,
    ice_set_snow_depth, ice_set_thickness, ice_set_weather, ice_text_ptr, ice_texture_count,
    ice_texture_height, ice_texture_pixels_len, ice_texture_pixels_ptr, ice_texture_srgb,
    ice_texture_width, ice_zoom, IceView, PresetKind, ABI_VERSION,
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
