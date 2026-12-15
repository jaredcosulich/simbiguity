//! Unit tests for `simbiguity-aurora-wasm`: C-ABI lifecycle, error handling,
//! all four showcase presets, spectral primaries, fjord heightfield, and
//! deterministic fingerprinting.

use std::slice;

use simbiguity_math::Vec3;

use crate::fjord::fjord_height;
use crate::presets::PresetKind;
use crate::spectral::{linear_to_srgb_u8, wavelength_to_linear_srgb, SpectralPrimaries};
use crate::{
    aurora_abi_version, aurora_commands_ptr, aurora_encode, aurora_fingerprint, aurora_free,
    aurora_last_error_len, aurora_last_error_ptr, aurora_mesh_count, aurora_mesh_indices_len,
    aurora_mesh_indices_ptr, aurora_mesh_surface_len, aurora_mesh_surface_ptr, aurora_mesh_version,
    aurora_mesh_vertices_len, aurora_mesh_vertices_ptr, aurora_new, aurora_orbit, aurora_readouts,
    aurora_set_camera, aurora_set_params, aurora_step, aurora_text_ptr, aurora_texture_count,
    aurora_texture_height, aurora_texture_pixels_len, aurora_texture_pixels_ptr,
    aurora_texture_srgb, aurora_texture_width, aurora_trigger_substorm, aurora_zoom, AuroraView,
    ABI_VERSION,
};

fn last_error_string() -> std::string::String {
    let ptr = aurora_last_error_ptr();
    let len = aurora_last_error_len();
    if ptr.is_null() || len == 0 {
        return std::string::String::new();
    }
    // SAFETY: `aurora_last_error_ptr/len` point into the thread-local UTF-8 error buffer.
    let bytes = unsafe { slice::from_raw_parts(ptr, len) };
    std::string::String::from_utf8_lossy(bytes).into_owned()
}

/// C-ABI rejects invalid preset codes and null handles cleanly, reporting UTF-8
/// error messages without panicking.
#[test]
fn abi_rejects_invalid_preset_and_null_handles() {
    assert_eq!(aurora_abi_version(), ABI_VERSION);
    assert_eq!(aurora_new(99), 0);
    assert!(last_error_string().contains("unknown aurora preset"));

    assert_eq!(aurora_step(0, 0.1), -1);
    assert!(last_error_string().contains("null"));
    assert_eq!(aurora_set_params(0, 3.0, 2.0), -1);
    assert_eq!(aurora_trigger_substorm(0, 1.0), -1);
    assert_eq!(aurora_orbit(0, 0.1, 0.1), -1);
    assert_eq!(aurora_zoom(0, 1.1), -1);
    assert_eq!(aurora_set_camera(0, 0.0, 0.1, 30.0), -1);
    assert_eq!(aurora_mesh_version(0), 0);
    assert_eq!(aurora_fingerprint(0), 0);
    assert_eq!(aurora_mesh_count(0), -1);
    assert!(aurora_mesh_vertices_ptr(0, 0).is_null());
    assert_eq!(aurora_mesh_vertices_len(0, 0), 0);
    assert!(aurora_mesh_surface_ptr(0, 0).is_null());
    assert_eq!(aurora_mesh_surface_len(0, 0), 0);
    assert!(aurora_mesh_indices_ptr(0, 0).is_null());
    assert_eq!(aurora_mesh_indices_len(0, 0), 0);
    assert_eq!(aurora_texture_count(0), -1);
    assert_eq!(aurora_texture_width(0, 0), 0);
    assert_eq!(aurora_texture_height(0, 0), 0);
    assert_eq!(aurora_texture_srgb(0, 0), -1);
    assert!(aurora_texture_pixels_ptr(0, 0).is_null());
    assert_eq!(aurora_texture_pixels_len(0, 0), 0);
    assert_eq!(aurora_encode(0, 320, 240), -1);
    assert!(aurora_commands_ptr(0).is_null());
    assert_eq!(aurora_readouts(0), -1);
    assert!(aurora_text_ptr(0).is_null());
    aurora_free(0);
}

/// Every preset (`0..=3`) constructs meshes, textures, draw commands, JSON
/// readouts, supports stepping/controls/camera, and reproduces bit-exact fingerprints.
#[test]
fn all_presets_round_trip_through_c_abi() {
    for code in 0..=3u32 {
        let h1 = aurora_new(code);
        let h2 = aurora_new(code);
        assert_ne!(h1, 0);
        assert_ne!(h2, 0);
        assert_eq!(aurora_fingerprint(h1), aurora_fingerprint(h2));

        let mesh_count = aurora_mesh_count(h1);
        assert!(mesh_count >= 3, "preset {code} should have >= 3 meshes");
        for id in 0..(mesh_count as u32) {
            assert!(!aurora_mesh_vertices_ptr(h1, id).is_null());
            assert!(aurora_mesh_vertices_len(h1, id) > 0);
            assert!(!aurora_mesh_indices_ptr(h1, id).is_null());
            assert!(aurora_mesh_indices_len(h1, id) > 0);
            let _ = aurora_mesh_surface_ptr(h1, id);
            let _ = aurora_mesh_surface_len(h1, id);
        }

        let tex_count = aurora_texture_count(h1);
        assert!(tex_count >= 1, "preset {code} should have >= 1 texture");
        for id in 0..(tex_count as u32) {
            assert!(aurora_texture_width(h1, id) > 0);
            assert!(aurora_texture_height(h1, id) > 0);
            assert!(aurora_texture_srgb(h1, id) >= 0);
            assert!(!aurora_texture_pixels_ptr(h1, id).is_null());
            assert!(aurora_texture_pixels_len(h1, id) > 0);
        }

        let v0 = aurora_mesh_version(h1);
        assert_eq!(aurora_step(h1, 0.2), 0);
        assert_eq!(aurora_step(h2, 0.2), 0);
        assert_eq!(aurora_fingerprint(h1), aurora_fingerprint(h2));
        assert!(aurora_mesh_version(h1) > v0);

        assert_eq!(aurora_set_params(h1, 6.5, 4.0), 0);
        assert_eq!(aurora_trigger_substorm(h1, 1.4), 0);
        assert_eq!(aurora_orbit(h1, 0.1, -0.05), 0);
        assert_eq!(aurora_zoom(h1, 0.9), 0);
        assert_eq!(aurora_set_camera(h1, 0.2, 0.15, 45.0), 0);

        let words = aurora_encode(h1, 640, 480);
        assert!(words > 0);
        assert!(!aurora_commands_ptr(h1).is_null());

        let rlen = aurora_readouts(h1);
        assert!(rlen > 0);
        let rptr = aurora_text_ptr(h1);
        assert!(!rptr.is_null());
        // SAFETY: `rptr` points into `AuroraView::text` of length `rlen`.
        let json = unsafe { std::str::from_utf8(slice::from_raw_parts(rptr, rlen as usize)) }
            .expect("valid utf8 json");
        assert!(json.contains("\"preset\":"));
        assert!(json.contains("\"profile\":"));

        aurora_free(h1);
        aurora_free(h2);
    }
}

/// Spectral CIE 1931 primaries map 557.7 nm to green-dominant, 630.0 nm to
/// red-dominant, 427.8 nm to blue/violet-dominant, and fjord height carves a
/// water channel below `y = 0` flanked by snowy ridges above `y = 10`.
#[test]
fn spectral_primaries_and_fjord_topography() {
    let prim = SpectralPrimaries::compute();
    assert!(prim.green_5577[1] > prim.green_5577[0]);
    assert!(prim.red_6300[0] > prim.red_6300[1] && prim.red_6300[0] > prim.red_6300[2]);
    assert!(prim.violet_4278[2] > prim.violet_4278[1]);

    let c557 = wavelength_to_linear_srgb(557.7);
    assert!(c557[1] >= 0.99);
    assert_eq!(linear_to_srgb_u8(0.0), 0);
    assert_eq!(linear_to_srgb_u8(1.0), 255);

    // Channel centre near foreground is underwater (< 0); flanking peaks rise well above water.
    assert!(fjord_height(0.0, 10.0) < 0.0);
    assert!(fjord_height(55.0, -20.0) > 8.0);
    assert!(fjord_height(-55.0, -20.0) > 8.0);

    // Non-positive step leaves AuroraView state untouched.
    let mut view = AuroraView::new(PresetKind::Quiet).expect("quiet view");
    let fp = view.fingerprint();
    view.step(0.0);
    view.step(f64::NAN);
    assert_eq!(view.fingerprint(), fp);
    assert!(view.camera.eye().distance(Vec3::ZERO) > 1.0);

    // PresetKind metadata helpers match expected parameters and fjord vs dipole flags.
    assert!(PresetKind::Quiet.is_fjord());
    assert!(PresetKind::Substorm.is_fjord());
    assert!(PresetKind::Sar.is_fjord());
    assert!(!PresetKind::Dipole.is_fjord());
    let (q_kp, q_e0, q_shear) = PresetKind::Quiet.default_params();
    let (s_kp, s_e0, s_shear) = PresetKind::Substorm.default_params();
    assert!(s_kp > q_kp && s_e0 > q_e0 && s_shear > q_shear);
    assert_eq!(PresetKind::Dipole.slug(), "dipole");
}
