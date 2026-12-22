//! Unit tests for `simbiguity-lava-wasm` covering C-ABI exports, presets,
//! mesh/texture baking, readouts JSON, and deterministic fingerprints.

use std::slice;
use std::str;

use crate::{
    lava_abi_version, lava_advance, lava_commands_ptr, lava_encode, lava_fingerprint, lava_free,
    lava_last_error_len, lava_last_error_ptr, lava_mesh_count, lava_mesh_indices_len,
    lava_mesh_indices_ptr, lava_mesh_surface_len, lava_mesh_surface_ptr, lava_mesh_version,
    lava_mesh_vertices_len, lava_mesh_vertices_ptr, lava_new, lava_orbit, lava_readouts,
    lava_set_kind, lava_set_vent, lava_text_ptr, lava_texture_count, lava_texture_height,
    lava_texture_pixels_len, lava_texture_pixels_ptr, lava_texture_srgb, lava_texture_width,
    lava_zoom, LavaView, SceneKind, ABI_VERSION, LAVA_TEX_SIZE,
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
        assert!(v0 >= 1);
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
    a.advance_seconds(0.0);
    assert_eq!(a.mesh_version(), v_before);
}
