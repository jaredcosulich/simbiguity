//! Behavioural success and error-status coverage for 100 `#[no_mangle]`
//! exports of `simbiguity-render-wasm`: core (`lib.rs`, `status.rs`), `air`,
//! `camera`, `night`, `obscura`, `shadows`, and `sun`.

use simbiguity_render_wasm::air::*;
use simbiguity_render_wasm::camera::*;
use simbiguity_render_wasm::materials::{render_materials_free, render_materials_new};
use simbiguity_render_wasm::night::*;
use simbiguity_render_wasm::obscura::*;
use simbiguity_render_wasm::shadows::*;
use simbiguity_render_wasm::status::{
    last_error, render_abi_version, render_last_error_len, render_last_error_ptr, ABI_VERSION,
    ERR_HANDLE, ERR_INDEX, OK,
};
use simbiguity_render_wasm::sun::*;
use simbiguity_render_wasm::{
    render_bake_procedural, render_bake_procedural_ptr, render_det_probe, render_det_replay,
    render_fingerprint, render_mem_alloc, render_mem_free,
};

fn read_last_error_abi() -> String {
    let len = render_last_error_len() as usize;
    let bytes = unsafe { core::slice::from_raw_parts(render_last_error_ptr(), len) };
    String::from_utf8(bytes.to_vec()).expect("valid UTF-8 last_error")
}

/// Core render-wasm exports (`render_mem_alloc`, `render_mem_free`,
/// `render_bake_procedural`, `render_bake_procedural_ptr`, `render_fingerprint`,
/// `render_det_probe`, `render_det_replay`) and status exports behave
/// accurately on valid inputs and safely reject null/invalid inputs.
#[test]
fn core_memory_bake_determinism_and_status_exports() {
    assert_eq!(render_abi_version(), ABI_VERSION);

    // Alloc/free round-trip and null-free safety.
    let ptr = render_mem_alloc(64);
    assert!(!ptr.is_null());
    unsafe {
        ptr.write_bytes(0x7E, 64);
        assert_eq!(*ptr.add(63), 0x7E);
    }
    render_mem_free(ptr, 64);
    render_mem_free(core::ptr::null_mut(), 0);

    // Procedural PBR texture bake success + invalid recipe code error.
    let baked = render_bake_procedural(0, 7, 16, 16);
    assert_eq!(baked, 16 * 16 * 4 * 3);
    assert!(!render_bake_procedural_ptr().is_null());
    assert_eq!(render_bake_procedural(999, 7, 16, 16), ERR_INDEX);
    assert!(read_last_error_abi().contains("unknown texture recipe"));
    assert_eq!(read_last_error_abi(), last_error());

    // Live fingerprint vs invalid handle fingerprint + deterministic probe/replay.
    let mh = render_materials_new(2.0, 1);
    assert_ne!(mh, 0);
    assert_ne!(render_fingerprint(mh), 0);
    assert_eq!(render_materials_free(mh), OK);
    assert_eq!(render_fingerprint(0), 0);
    assert_eq!(render_fingerprint(999_999), 0);

    let p1 = render_det_probe(0, 1, 5);
    let p2 = render_det_probe(0, 1, 5);
    assert_ne!(p1, 0);
    assert_eq!(p1, p2);
    assert_eq!(render_det_replay(0, 1, 3, 2), p1);
}

/// Air, Camera, and Night render-bridge exports succeed on live handles and
/// return `ERR_HANDLE`, `ERR_INDEX`, null pointers, or `NaN` with diagnostic
/// messages on bad handles, invalid constructors, and out-of-range meshes.
#[test]
fn air_camera_and_night_exports() {
    // --- Air (14 exports) ---
    assert_eq!(render_air_new(99, 0), ERR_INDEX);
    assert!(!read_last_error_abi().is_empty());
    let a = render_air_new(0, 1);
    assert!(a > 0);
    let a = a as u32;
    assert_eq!(render_air_advance(a, 0.5), OK);
    assert_eq!(render_air_orbit(a, 15.0, -5.0), OK);
    assert_eq!(render_air_zoom(a, 1.1), OK);
    assert!(render_air_encode(a, 128, 96) > 2);
    assert!(!render_air_commands_ptr(a).is_null());
    assert_eq!(render_air_readouts(a), AIR_READOUT_COUNT as i32);
    assert!(!render_air_readouts_ptr(a).is_null());
    let amc = render_air_mesh_count(a);
    assert!(amc > 0);
    assert!(!render_air_mesh_vertices_ptr(a, 0).is_null());
    assert!(render_air_mesh_vertices_len(a, 0) > 0);
    assert!(!render_air_mesh_indices_ptr(a, 0).is_null());
    assert!(render_air_mesh_indices_len(a, 0) > 0);
    assert!(render_air_mesh_vertices_ptr(a, amc as u32).is_null());
    assert_eq!(render_air_mesh_vertices_len(a, amc as u32), ERR_INDEX);
    assert!(render_air_mesh_indices_ptr(a, amc as u32).is_null());
    assert_eq!(render_air_mesh_indices_len(a, amc as u32), ERR_INDEX);

    assert_eq!(render_air_free(a), OK);
    assert_eq!(render_air_free(a), ERR_HANDLE);
    assert_eq!(render_air_advance(a, 0.1), ERR_HANDLE);
    assert_eq!(render_air_encode(a, 64, 64), ERR_HANDLE);
    assert!(render_air_commands_ptr(a).is_null());
    assert_eq!(render_air_orbit(a, 1.0, 1.0), ERR_HANDLE);
    assert_eq!(render_air_zoom(a, 1.0), ERR_HANDLE);
    assert_eq!(render_air_readouts(a), ERR_HANDLE);
    assert!(render_air_readouts_ptr(a).is_null());
    assert_eq!(render_air_mesh_count(a), ERR_HANDLE);
    assert!(render_air_mesh_vertices_ptr(a, 0).is_null());
    assert_eq!(render_air_mesh_vertices_len(a, 0), ERR_HANDLE);
    assert!(render_air_mesh_indices_ptr(a, 0).is_null());
    assert_eq!(render_air_mesh_indices_len(a, 0), ERR_HANDLE);

    // --- Camera (16 exports) ---
    let c = render_camera_new(2.8, 1.0 / 60.0, 400.0, 1, 1);
    assert_ne!(c, 0);
    assert_eq!(render_camera_orbit(c, 10.0, -5.0), OK);
    assert_eq!(render_camera_zoom(c, 1.05), OK);
    assert_eq!(
        render_camera_set_lens(c, 4.0, 1.0 / 125.0, 200.0, 3.0, 0, 1),
        OK
    );
    assert_eq!(render_camera_step(c, 0.016), OK);
    assert!(render_camera_focus_m(c).is_finite());
    assert!(render_camera_encode(c, 128, 96) > 2);
    assert!(!render_camera_commands_ptr(c).is_null());
    assert_eq!(render_camera_readouts(c), CAM_READOUT_COUNT as i32);
    assert!(!render_camera_readouts_ptr(c).is_null());
    let cmc = render_camera_mesh_count(c);
    assert!(cmc > 0);
    assert!(!render_camera_mesh_vertices_ptr(c, 0).is_null());
    assert!(render_camera_mesh_vertices_len(c, 0) > 0);
    assert!(!render_camera_mesh_indices_ptr(c, 0).is_null());
    assert!(render_camera_mesh_indices_len(c, 0) > 0);
    assert!(render_camera_mesh_vertices_ptr(c, cmc as u32).is_null());
    assert_eq!(render_camera_mesh_vertices_len(c, cmc as u32), ERR_INDEX);
    assert!(render_camera_mesh_indices_ptr(c, cmc as u32).is_null());
    assert_eq!(render_camera_mesh_indices_len(c, cmc as u32), ERR_INDEX);

    assert_eq!(render_camera_free(c), OK);
    assert_eq!(render_camera_free(c), ERR_HANDLE);
    assert_eq!(render_camera_encode(c, 64, 64), ERR_HANDLE);
    assert!(render_camera_commands_ptr(c).is_null());
    assert_eq!(render_camera_orbit(c, 1.0, 1.0), ERR_HANDLE);
    assert_eq!(render_camera_zoom(c, 1.0), ERR_HANDLE);
    assert_eq!(
        render_camera_set_lens(c, 2.8, 0.01, 100.0, 2.0, 1, 0),
        ERR_HANDLE
    );
    assert_eq!(render_camera_step(c, 0.016), ERR_HANDLE);
    assert!(render_camera_focus_m(c).is_nan());
    assert_eq!(render_camera_readouts(c), ERR_HANDLE);
    assert!(render_camera_readouts_ptr(c).is_null());
    assert_eq!(render_camera_mesh_count(c), ERR_HANDLE);
    assert!(render_camera_mesh_vertices_ptr(c, 0).is_null());
    assert_eq!(render_camera_mesh_vertices_len(c, 0), ERR_HANDLE);
    assert!(render_camera_mesh_indices_ptr(c, 0).is_null());
    assert_eq!(render_camera_mesh_indices_len(c, 0), ERR_HANDLE);

    // --- Night (14 exports) ---
    assert_eq!(render_night_new(99, 0.5, 0, 1), ERR_INDEX);
    let n = render_night_new(0, 0.5, 0, 1);
    assert!(n > 0);
    let n = n as u32;
    assert_eq!(render_night_advance(n, 1.0, 0), OK);
    assert_eq!(render_night_orbit(n, 5.0, -5.0), OK);
    assert_eq!(render_night_zoom(n, 1.1), OK);
    assert!(render_night_encode(n, 128, 96) > 2);
    assert!(!render_night_commands_ptr(n).is_null());
    assert_eq!(render_night_readouts(n), NIGHT_READOUT_COUNT as i32);
    assert!(!render_night_readouts_ptr(n).is_null());
    let nmc = render_night_mesh_count(n);
    assert!(nmc > 0);
    assert!(!render_night_mesh_vertices_ptr(n, 0).is_null());
    assert!(render_night_mesh_vertices_len(n, 0) > 0);
    assert!(!render_night_mesh_indices_ptr(n, 0).is_null());
    assert!(render_night_mesh_indices_len(n, 0) > 0);
    assert!(render_night_mesh_vertices_ptr(n, nmc as u32).is_null());
    assert_eq!(render_night_mesh_vertices_len(n, nmc as u32), ERR_INDEX);
    assert!(render_night_mesh_indices_ptr(n, nmc as u32).is_null());
    assert_eq!(render_night_mesh_indices_len(n, nmc as u32), ERR_INDEX);

    assert_eq!(render_night_free(n), OK);
    assert_eq!(render_night_free(n), ERR_HANDLE);
    assert_eq!(render_night_advance(n, 0.5, 0), ERR_HANDLE);
    assert_eq!(render_night_encode(n, 64, 64), ERR_HANDLE);
    assert!(render_night_commands_ptr(n).is_null());
    assert_eq!(render_night_orbit(n, 1.0, 1.0), ERR_HANDLE);
    assert_eq!(render_night_zoom(n, 1.0), ERR_HANDLE);
    assert_eq!(render_night_readouts(n), ERR_HANDLE);
    assert!(render_night_readouts_ptr(n).is_null());
    assert_eq!(render_night_mesh_count(n), ERR_HANDLE);
    assert!(render_night_mesh_vertices_ptr(n, 0).is_null());
    assert_eq!(render_night_mesh_vertices_len(n, 0), ERR_HANDLE);
    assert!(render_night_mesh_indices_ptr(n, 0).is_null());
    assert_eq!(render_night_mesh_indices_len(n, 0), ERR_HANDLE);
}

/// Obscura, Shadows, and Sun render-bridge exports succeed on live handles and
/// return `ERR_HANDLE`, `ERR_INDEX`, and null pointers with error messages on
/// invalid parameters, out-of-range mesh/texture indices, and freed handles.
#[test]
fn obscura_shadows_and_sun_exports() {
    // --- Obscura (19 exports) ---
    assert_eq!(render_obscura_new(2.0, 3.0, 99, 0), ERR_INDEX);
    let o = render_obscura_new(2.44, 3.0, 0, 0);
    assert!(o > 0);
    let o = o as u32;
    assert_eq!(render_obscura_orbit(o, 10.0, -5.0), OK);
    assert_eq!(render_obscura_zoom(o, 1.05), OK);
    assert!(render_obscura_encode(o, 128, 96) > 2);
    assert!(!render_obscura_commands_ptr(o).is_null());
    assert_eq!(render_obscura_readouts(o), OBSCURA_READOUT_COUNT as i32);
    assert!(!render_obscura_readouts_ptr(o).is_null());
    let omc = render_obscura_mesh_count(o);
    assert!(omc > 0);
    assert!(!render_obscura_mesh_vertices_ptr(o, 0).is_null());
    assert!(render_obscura_mesh_vertices_len(o, 0) > 0);
    assert!(!render_obscura_mesh_indices_ptr(o, 0).is_null());
    assert!(render_obscura_mesh_indices_len(o, 0) > 0);
    assert!(render_obscura_mesh_vertices_ptr(o, omc as u32).is_null());
    assert_eq!(render_obscura_mesh_vertices_len(o, omc as u32), ERR_INDEX);
    assert!(render_obscura_mesh_indices_ptr(o, omc as u32).is_null());
    assert_eq!(render_obscura_mesh_indices_len(o, omc as u32), ERR_INDEX);

    let otc = render_obscura_texture_count(o);
    assert!(otc > 0);
    let otw = render_obscura_texture_width(o, 0);
    let oth = render_obscura_texture_height(o, 0);
    assert!(otw > 0 && oth > 0);
    let osrgb = render_obscura_texture_srgb(o, 0);
    assert!(osrgb == 0 || osrgb == 1);
    assert!(!render_obscura_texture_pixels_ptr(o, 0).is_null());
    assert_eq!(render_obscura_texture_pixels_len(o, 0), otw * oth * 4);
    assert_eq!(render_obscura_texture_width(o, otc as u32), ERR_INDEX);
    assert_eq!(render_obscura_texture_height(o, otc as u32), ERR_INDEX);
    assert_eq!(render_obscura_texture_srgb(o, otc as u32), ERR_INDEX);
    assert!(render_obscura_texture_pixels_ptr(o, otc as u32).is_null());
    assert_eq!(render_obscura_texture_pixels_len(o, otc as u32), ERR_INDEX);

    assert_eq!(render_obscura_free(o), OK);
    assert_eq!(render_obscura_free(o), ERR_HANDLE);
    assert_eq!(render_obscura_encode(o, 64, 64), ERR_HANDLE);
    assert!(render_obscura_commands_ptr(o).is_null());
    assert_eq!(render_obscura_orbit(o, 1.0, 1.0), ERR_HANDLE);
    assert_eq!(render_obscura_zoom(o, 1.0), ERR_HANDLE);
    assert_eq!(render_obscura_readouts(o), ERR_HANDLE);
    assert!(render_obscura_readouts_ptr(o).is_null());
    assert_eq!(render_obscura_mesh_count(o), ERR_HANDLE);
    assert!(render_obscura_mesh_vertices_ptr(o, 0).is_null());
    assert_eq!(render_obscura_mesh_vertices_len(o, 0), ERR_HANDLE);
    assert!(render_obscura_mesh_indices_ptr(o, 0).is_null());
    assert_eq!(render_obscura_mesh_indices_len(o, 0), ERR_HANDLE);
    assert_eq!(render_obscura_texture_count(o), ERR_HANDLE);
    assert_eq!(render_obscura_texture_width(o, 0), ERR_HANDLE);
    assert_eq!(render_obscura_texture_height(o, 0), ERR_HANDLE);
    assert_eq!(render_obscura_texture_srgb(o, 0), ERR_HANDLE);
    assert!(render_obscura_texture_pixels_ptr(o, 0).is_null());
    assert_eq!(render_obscura_texture_pixels_len(o, 0), ERR_HANDLE);

    // --- Shadows (13 exports) ---
    assert_eq!(render_shadows_new(99, 0), ERR_INDEX);
    let sh = render_shadows_new(0, 1);
    assert!(sh > 0);
    let sh = sh as u32;
    assert_eq!(render_shadows_orbit(sh, 10.0, -5.0), OK);
    assert_eq!(render_shadows_zoom(sh, 1.1), OK);
    assert!(render_shadows_encode(sh, 128, 96) > 2);
    assert!(!render_shadows_commands_ptr(sh).is_null());
    assert_eq!(render_shadows_readouts(sh), SH_READOUT_COUNT as i32);
    assert!(!render_shadows_readouts_ptr(sh).is_null());
    let smc = render_shadows_mesh_count(sh);
    assert!(smc > 0);
    assert!(!render_shadows_mesh_vertices_ptr(sh, 0).is_null());
    assert!(render_shadows_mesh_vertices_len(sh, 0) > 0);
    assert!(!render_shadows_mesh_indices_ptr(sh, 0).is_null());
    assert!(render_shadows_mesh_indices_len(sh, 0) > 0);
    assert!(render_shadows_mesh_vertices_ptr(sh, smc as u32).is_null());
    assert_eq!(render_shadows_mesh_vertices_len(sh, smc as u32), ERR_INDEX);
    assert!(render_shadows_mesh_indices_ptr(sh, smc as u32).is_null());
    assert_eq!(render_shadows_mesh_indices_len(sh, smc as u32), ERR_INDEX);

    assert_eq!(render_shadows_free(sh), OK);
    assert_eq!(render_shadows_free(sh), ERR_HANDLE);
    assert_eq!(render_shadows_encode(sh, 64, 64), ERR_HANDLE);
    assert!(render_shadows_commands_ptr(sh).is_null());
    assert_eq!(render_shadows_orbit(sh, 1.0, 1.0), ERR_HANDLE);
    assert_eq!(render_shadows_zoom(sh, 1.0), ERR_HANDLE);
    assert_eq!(render_shadows_readouts(sh), ERR_HANDLE);
    assert!(render_shadows_readouts_ptr(sh).is_null());
    assert_eq!(render_shadows_mesh_count(sh), ERR_HANDLE);
    assert!(render_shadows_mesh_vertices_ptr(sh, 0).is_null());
    assert_eq!(render_shadows_mesh_vertices_len(sh, 0), ERR_HANDLE);
    assert!(render_shadows_mesh_indices_ptr(sh, 0).is_null());
    assert_eq!(render_shadows_mesh_indices_len(sh, 0), ERR_HANDLE);

    // --- Sun (14 exports) ---
    let su_clamped = render_sun_new(99, 99, 12.0, 99, 99);
    assert!(su_clamped > 0, "out-of-range sun indices clamp safely");
    assert_eq!(render_sun_free(su_clamped as u32), OK);
    let su = render_sun_new(0, 1, 12.0, 1, 2);
    assert!(su > 0);
    let su = su as u32;
    assert_eq!(render_sun_set(su, 0, 1, 15.0, 1, 2), OK);
    assert_eq!(render_sun_set(su, 99, 99, 15.0, 99, 99), OK);
    assert_eq!(render_sun_orbit(su, 10.0, -5.0), OK);
    assert_eq!(render_sun_zoom(su, 1.05), OK);
    assert!(render_sun_encode(su, 128, 96) > 2);
    assert!(!render_sun_commands_ptr(su).is_null());
    assert_eq!(render_sun_readouts(su), SU_READOUT_COUNT as i32);
    assert!(!render_sun_readouts_ptr(su).is_null());
    let sumc = render_sun_mesh_count(su);
    assert!(sumc > 0);
    assert!(!render_sun_mesh_vertices_ptr(su, 0).is_null());
    assert!(render_sun_mesh_vertices_len(su, 0) > 0);
    assert!(!render_sun_mesh_indices_ptr(su, 0).is_null());
    assert!(render_sun_mesh_indices_len(su, 0) > 0);
    assert!(render_sun_mesh_vertices_ptr(su, sumc as u32).is_null());
    assert_eq!(render_sun_mesh_vertices_len(su, sumc as u32), ERR_INDEX);
    assert!(render_sun_mesh_indices_ptr(su, sumc as u32).is_null());
    assert_eq!(render_sun_mesh_indices_len(su, sumc as u32), ERR_INDEX);

    assert_eq!(render_sun_free(su), OK);
    assert_eq!(render_sun_free(su), ERR_HANDLE);
    assert_eq!(render_sun_set(su, 0, 1, 12.0, 1, 2), ERR_HANDLE);
    assert_eq!(render_sun_encode(su, 64, 64), ERR_HANDLE);
    assert!(render_sun_commands_ptr(su).is_null());
    assert_eq!(render_sun_orbit(su, 1.0, 1.0), ERR_HANDLE);
    assert_eq!(render_sun_zoom(su, 1.0), ERR_HANDLE);
    assert_eq!(render_sun_readouts(su), ERR_HANDLE);
    assert!(render_sun_readouts_ptr(su).is_null());
    assert_eq!(render_sun_mesh_count(su), ERR_HANDLE);
    assert!(render_sun_mesh_vertices_ptr(su, 0).is_null());
    assert_eq!(render_sun_mesh_vertices_len(su, 0), ERR_HANDLE);
    assert!(render_sun_mesh_indices_ptr(su, 0).is_null());
    assert_eq!(render_sun_mesh_indices_len(su, 0), ERR_HANDLE);
    assert!(!read_last_error_abi().is_empty());
}
