//! Integration tests for `simbiguity-surf-wasm` covering all C-ABI exports,
//! error handling, 3D scene encoding, ray-picked dye injection, and bit-exact
//! state fingerprinting.

use simbiguity_surf_wasm::{
    surf_abi_version, surf_clear_dye, surf_commands_ptr, surf_drop_dye_at_pixel,
    surf_drop_dye_default, surf_encode, surf_fingerprint, surf_free, surf_last_error_len,
    surf_last_error_ptr, surf_mesh_count, surf_mesh_indices_len, surf_mesh_indices_ptr,
    surf_mesh_surface_len, surf_mesh_surface_ptr, surf_mesh_version, surf_mesh_vertices_len,
    surf_mesh_vertices_ptr, surf_new, surf_orbit, surf_readouts, surf_set_camera, surf_set_params,
    surf_step, surf_text_ptr, surf_texture_count, surf_texture_height, surf_texture_pixels_len,
    surf_texture_pixels_ptr, surf_texture_srgb, surf_texture_version, surf_texture_width,
    surf_zoom, PresetKind, SurfView, ABI_VERSION, SURF_TEX_SIZE,
};

fn read_last_error() -> String {
    let ptr = surf_last_error_ptr();
    let len = surf_last_error_len();
    if ptr.is_null() || len == 0 {
        return String::new();
    }
    // SAFETY: `surf_last_error_ptr/len` point into the thread-local UTF-8 String.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    String::from_utf8_lossy(bytes).into_owned()
}

/// Verifies the full C-ABI lifecycle: error reporting, null-handle guards,
/// mesh/texture buffers, camera controls, dye picking, frame encoding, and JSON readouts.
#[test]
fn c_abi_lifecycle_meshes_textures_encode_and_readouts() {
    assert_eq!(surf_abi_version(), ABI_VERSION);

    // Invalid preset fails cleanly with an error string
    assert_eq!(surf_new(99), 0);
    assert!(read_last_error().contains("unknown surf preset"));

    // Null handle guards
    assert_eq!(surf_step(0, 0.1), -1);
    assert_eq!(surf_set_params(0, 1.5, 9.0, 0.0, 0.08, 16.0), -1);
    assert_eq!(surf_set_camera(0, 0.5, 0.3, 20.0), -1);
    assert_eq!(surf_orbit(0, 0.1, 0.1), -1);
    assert_eq!(surf_zoom(0, 1.1), -1);
    assert_eq!(surf_drop_dye_at_pixel(0, 100.0, 100.0, 800.0, 500.0), -1);
    assert_eq!(surf_drop_dye_default(0), -1);
    assert_eq!(surf_clear_dye(0), -1);
    assert_eq!(surf_encode(0, 640, 400), -1);
    assert_eq!(surf_readouts(0), -1);
    assert_eq!(surf_mesh_count(0), -1);
    assert_eq!(surf_texture_count(0), -1);
    assert_eq!(surf_mesh_version(0), 0);
    assert_eq!(surf_texture_version(0, 0), 0);
    assert_eq!(surf_fingerprint(0), 0);

    // Valid plunging scene lifecycle
    let h = surf_new(PresetKind::Plunging.code());
    assert_ne!(h, 0);
    let v0 = surf_mesh_version(h);
    assert!(v0 >= 1);

    let mesh_count = surf_mesh_count(h);
    assert!(
        mesh_count >= 5,
        "expected horizon, beach, water, spray, buoy meshes"
    );
    for id in 0..(mesh_count as u32) {
        assert!(!surf_mesh_vertices_ptr(h, id).is_null());
        assert!(surf_mesh_vertices_len(h, id) > 0);
        assert!(!surf_mesh_indices_ptr(h, id).is_null());
        assert!(surf_mesh_indices_len(h, id) > 0);
        let _ = surf_mesh_surface_ptr(h, id);
        let _ = surf_mesh_surface_len(h, id);
    }

    let tex_count = surf_texture_count(h);
    assert_eq!(tex_count, 5);
    for id in 0..(tex_count as u32) {
        assert_eq!(surf_texture_width(h, id), SURF_TEX_SIZE);
        assert_eq!(surf_texture_height(h, id), SURF_TEX_SIZE);
        assert!(surf_texture_srgb(h, id) >= 0);
        assert!(surf_texture_version(h, id) >= 1);
        assert!(!surf_texture_pixels_ptr(h, id).is_null());
        assert_eq!(
            surf_texture_pixels_len(h, id),
            (SURF_TEX_SIZE * SURF_TEX_SIZE * 4) as usize
        );
    }
    assert_eq!(surf_texture_version(h, 99), 0);
    let water_v0 = surf_texture_version(h, 2);

    assert_eq!(surf_step(h, 0.25), 0);
    assert!(surf_mesh_version(h) > v0);
    assert!(surf_texture_version(h, 2) > water_v0);

    assert_eq!(surf_set_params(h, 1.8, 10.0, 12.0, 0.09, 17.0), 0);
    assert_eq!(surf_set_params(h, -1.0, 10.0, 0.0, 0.09, 17.0), -1);
    assert!(!read_last_error().is_empty());

    assert_eq!(surf_set_camera(h, 0.6, 0.4, 22.0), 0);
    assert_eq!(surf_orbit(h, 0.1, -0.05), 0);
    assert_eq!(surf_zoom(h, 0.95), 0);

    // Ray-pick onto center of viewport (lands in ocean or returns 0/1 without error)
    let hit = surf_drop_dye_at_pixel(h, 400.0, 300.0, 800.0, 500.0);
    assert!(hit == 0 || hit == 1);
    assert_eq!(surf_drop_dye_default(h), 0);
    assert_eq!(surf_clear_dye(h), 0);

    let words = surf_encode(h, 640, 400);
    assert!(words > 0);
    assert!(!surf_commands_ptr(h).is_null());

    let rlen = surf_readouts(h);
    assert!(rlen > 20);
    let rptr = surf_text_ptr(h);
    assert!(!rptr.is_null());
    // SAFETY: `surf_text_ptr` is valid for `rlen` UTF-8 bytes owned by `h`.
    let json = unsafe { std::str::from_utf8(std::slice::from_raw_parts(rptr, rlen as usize)) }
        .expect("readouts are valid utf-8");
    assert!(json.contains("\"preset\":\"plunging\""));
    assert!(json.contains("\"iribarren\""));

    surf_free(h);
}

/// Verifies all four coastal presets construct cleanly, support SurfView dye
/// manipulation helpers directly, and produce bit-exact deterministic state
/// fingerprints across independent instances.
#[test]
fn all_presets_construct_and_fingerprint_is_deterministic() {
    assert!(PresetKind::Rip.has_sandbar());
    assert!(!PresetKind::Plunging.has_sandbar());
    assert!(!PresetKind::Spilling.has_sandbar());
    assert!(!PresetKind::Longshore.has_sandbar());

    for kind in [
        PresetKind::Spilling,
        PresetKind::Plunging,
        PresetKind::Rip,
        PresetKind::Longshore,
    ] {
        let mut a = SurfView::new(kind).expect("preset a constructs");
        let mut b = SurfView::new(kind).expect("preset b constructs");
        a.step(0.4);
        b.step(0.4);
        assert_eq!(
            a.fingerprint(),
            b.fingerprint(),
            "preset {:?} must be bit-exact deterministic",
            kind
        );
        assert_ne!(a.fingerprint(), 0);
    }

    let mut view = SurfView::new(PresetKind::Plunging).expect("plunging view");
    let before = view.mesh_version();
    view.drop_dye_world(30.0, 28.0);
    assert!(view.mesh_version() > before);
    assert!(view.sim.dye_at(30.0, 28.0) > 0.5);

    view.clear_dye();
    assert_eq!(view.sim.dye_at(30.0, 28.0), 0.0);

    view.drop_dye_default();
    assert!(view.sim.dye().iter().any(|&d| d > 0.1));

    // Out-of-viewport / invalid dimensions must return false cleanly
    assert!(!view.drop_dye_at_pixel(f64::NAN, 100.0, 800.0, 500.0));
    let _ = view.drop_dye_at_pixel(400.0, 300.0, 800.0, 500.0);
}
