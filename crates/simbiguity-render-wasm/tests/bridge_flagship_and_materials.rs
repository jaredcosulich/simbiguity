//! Behavioural success and error-status coverage for 85 `#[no_mangle]`
//! exports of `simbiguity-render-wasm`: `flagship`, `flagship/bake`,
//! `flagship/photo`, and `materials`.

use simbiguity_render_wasm::flagship::*;
use simbiguity_render_wasm::materials::*;
use simbiguity_render_wasm::status::{last_error, ERR_HANDLE, ERR_INDEX, OK};

/// Every flagship core, bake, trace, and photo export is verified for both
/// behavioural success on live handles and error statuses on null/corrupt
/// inputs, unpacked/unstarted state, out-of-range indices, and freed handles.
#[test]
fn flagship_core_bake_and_photo_exports() {
    // --- Flagship core (32 exports) ---
    let h = render_flagship_new(0, 0, 42);
    assert_ne!(h, 0);
    assert_eq!(render_flagship_set_preset(h, 1), OK);
    assert_eq!(render_flagship_set_mode(h, 0), OK);
    assert_eq!(render_flagship_set_seed(h, 7), OK);
    assert_eq!(render_flagship_look(h, 0.1, -0.05), OK);
    assert_eq!(render_flagship_step(h, 0.5, 0.0, 1.0 / 60.0), OK);
    assert_eq!(render_flagship_step_exposure(h, 1.0 / 60.0), OK);
    assert_eq!(render_flagship_report_frame_ms(h, 16.0), OK);
    assert_eq!(render_flagship_set_render_scale(h, 0.75), OK);
    assert_eq!(render_flagship_set_surface_detail(h, 1), OK);
    assert_eq!(render_flagship_reset(h), OK);
    assert!(render_flagship_encode(h, 128, 96) > 2);
    assert!(!render_flagship_commands_ptr(h).is_null());
    assert_eq!(render_flagship_readouts(h), FLAGSHIP_READOUT_COUNT as i32);
    assert!(!render_flagship_readouts_ptr(h).is_null());

    let mc = render_flagship_mesh_count(h);
    assert!(mc > 0);
    assert!(render_flagship_mesh_vertices_len(h, 0) > 0);
    assert!(!render_flagship_mesh_vertices_ptr(h, 0).is_null());
    assert!(render_flagship_mesh_indices_len(h, 0) > 0);
    assert!(!render_flagship_mesh_indices_ptr(h, 0).is_null());
    assert!(render_flagship_mesh_surface_len(h, 0) >= 0);
    assert!(!render_flagship_mesh_surface_ptr(h, 0).is_null());
    assert_eq!(render_flagship_mesh_vertices_len(h, mc as u32), ERR_INDEX);
    assert!(render_flagship_mesh_vertices_ptr(h, mc as u32).is_null());
    assert_eq!(render_flagship_mesh_indices_len(h, mc as u32), ERR_INDEX);
    assert!(render_flagship_mesh_indices_ptr(h, mc as u32).is_null());
    assert_eq!(render_flagship_mesh_surface_len(h, mc as u32), ERR_INDEX);
    assert!(render_flagship_mesh_surface_ptr(h, mc as u32).is_null());

    let tc = render_flagship_texture_count(h);
    assert!(tc > 0);
    let tw = render_flagship_texture_width(h, 0);
    let th = render_flagship_texture_height(h, 0);
    assert!(tw > 0 && th > 0);
    let srgb = render_flagship_texture_srgb(h, 0);
    assert!(srgb == 0 || srgb == 1);
    assert_eq!(render_flagship_texture_pixels_len(h, 0), tw * th * 4);
    assert!(!render_flagship_texture_pixels_ptr(h, 0).is_null());
    assert_eq!(render_flagship_texture_width(h, tc as u32), ERR_INDEX);
    assert_eq!(render_flagship_texture_height(h, tc as u32), ERR_INDEX);
    assert_eq!(render_flagship_texture_srgb(h, tc as u32), ERR_INDEX);
    assert_eq!(render_flagship_texture_pixels_len(h, tc as u32), ERR_INDEX);
    assert!(render_flagship_texture_pixels_ptr(h, tc as u32).is_null());

    assert!(render_flagship_texture_bindings_len(h) > 0);
    assert!(!render_flagship_texture_bindings_ptr(h).is_null());

    // --- Flagship photo & trace exports (11 exports) ---
    assert_eq!(render_flagship_trace_scene_pack_len(h), ERR_INDEX);
    assert!(render_flagship_trace_scene_pack_ptr(h).is_null());
    let pack_len = render_flagship_trace_scene_pack(h);
    assert!(pack_len > 0);
    assert_eq!(render_flagship_trace_scene_pack_len(h), pack_len);
    assert!(!render_flagship_trace_scene_pack_ptr(h).is_null());
    assert!(render_flagship_trace_scene_refit(h) > 0);
    assert!(render_flagship_trace_camera(h, 64, 48) > 0);
    assert!(!render_flagship_trace_camera_ptr(h).is_null());

    assert_eq!(render_flagship_photo_step(h, 2.0), ERR_INDEX);
    assert_eq!(render_flagship_photo_pixels_len(h), ERR_INDEX);
    assert!(render_flagship_photo_pixels_ptr(h).is_null());
    assert_eq!(render_flagship_photo_begin(h, 16, 12), OK);
    assert!(render_flagship_photo_step(h, 2.0) >= 0);
    assert!(render_flagship_photo_progress(h) >= 0.0);
    assert_eq!(render_flagship_photo_pixels_len(h), 16 * 12 * 4);
    assert!(!render_flagship_photo_pixels_ptr(h).is_null());

    // --- Flagship bake exports (7 exports) ---
    let bake_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../site/demos/flagship-room/ref/flagship-room-lamplight.sbbake");
    let bake_bytes = std::fs::read(&bake_path).expect("lamplight .sbbake exists");
    let hb = render_flagship_new_baked(2, 0, 42);
    assert_ne!(hb, 0);
    assert_eq!(
        render_flagship_load_bake(hb, core::ptr::null(), 0),
        ERR_INDEX
    );
    let bad = b"BAD!";
    assert_eq!(
        render_flagship_load_bake(hb, bad.as_ptr(), bad.len() as u32),
        ERR_INDEX
    );
    assert_eq!(
        render_flagship_load_bake(hb, bake_bytes.as_ptr(), bake_bytes.len() as u32),
        OK
    );
    let bmc = render_flagship_mesh_count(hb) as u32;
    let lm_idx = (0..bmc)
        .find(|&i| render_flagship_mesh_lightmap_uv_len(hb, i) > 0)
        .expect("at least one mesh carries lightmap UVs");
    assert!(!render_flagship_mesh_lightmap_uv_ptr(hb, lm_idx).is_null());
    assert_eq!(render_flagship_mesh_lightmap_uv_len(hb, bmc), ERR_INDEX);
    assert!(render_flagship_mesh_lightmap_uv_ptr(hb, bmc).is_null());
    assert_eq!(render_flagship_set_bake_enabled(hb, 0), OK);
    assert_eq!(render_flagship_set_bake_enabled(hb, 1), OK);
    assert_eq!(
        render_flagship_set_light_scales(hb, 1.0, 0.5, 0.2, 0.1, 1.0),
        OK
    );
    assert_eq!(render_flagship_set_carried_box(hb, 0.5), OK);
    assert_eq!(render_flagship_set_ev100(hb, 3.0), OK);
    assert_eq!(render_flagship_free(hb), OK);

    // Freed-handle error checks across all 50 flagship exports.
    assert_eq!(render_flagship_free(h), OK);
    assert_eq!(render_flagship_free(h), ERR_HANDLE);
    assert_eq!(render_flagship_set_preset(h, 0), ERR_HANDLE);
    assert_eq!(render_flagship_set_mode(h, 0), ERR_HANDLE);
    assert_eq!(render_flagship_set_seed(h, 1), ERR_HANDLE);
    assert_eq!(render_flagship_look(h, 0.0, 0.0), ERR_HANDLE);
    assert_eq!(render_flagship_step(h, 0.0, 0.0, 0.016), ERR_HANDLE);
    assert_eq!(render_flagship_step_exposure(h, 0.016), ERR_HANDLE);
    assert_eq!(render_flagship_report_frame_ms(h, 16.0), ERR_HANDLE);
    assert_eq!(render_flagship_set_render_scale(h, 1.0), ERR_HANDLE);
    assert_eq!(render_flagship_reset(h), ERR_HANDLE);
    assert_eq!(render_flagship_encode(h, 64, 64), ERR_HANDLE);
    assert!(render_flagship_commands_ptr(h).is_null());
    assert_eq!(render_flagship_mesh_count(h), ERR_HANDLE);
    assert_eq!(render_flagship_mesh_vertices_len(h, 0), ERR_HANDLE);
    assert!(render_flagship_mesh_vertices_ptr(h, 0).is_null());
    assert_eq!(render_flagship_mesh_indices_len(h, 0), ERR_HANDLE);
    assert!(render_flagship_mesh_indices_ptr(h, 0).is_null());
    assert_eq!(render_flagship_mesh_surface_len(h, 0), ERR_HANDLE);
    assert!(render_flagship_mesh_surface_ptr(h, 0).is_null());
    assert_eq!(render_flagship_texture_count(h), ERR_HANDLE);
    assert_eq!(render_flagship_texture_width(h, 0), ERR_HANDLE);
    assert_eq!(render_flagship_texture_height(h, 0), ERR_HANDLE);
    assert_eq!(render_flagship_texture_srgb(h, 0), ERR_HANDLE);
    assert_eq!(render_flagship_texture_pixels_len(h, 0), ERR_HANDLE);
    assert!(render_flagship_texture_pixels_ptr(h, 0).is_null());
    assert_eq!(render_flagship_texture_bindings_len(h), ERR_HANDLE);
    assert!(render_flagship_texture_bindings_ptr(h).is_null());
    assert_eq!(render_flagship_set_surface_detail(h, 1), ERR_HANDLE);
    assert_eq!(render_flagship_readouts(h), ERR_HANDLE);
    assert!(render_flagship_readouts_ptr(h).is_null());
    assert_eq!(render_flagship_mesh_lightmap_uv_len(h, 0), ERR_HANDLE);
    assert!(render_flagship_mesh_lightmap_uv_ptr(h, 0).is_null());
    assert_eq!(
        render_flagship_load_bake(h, bake_bytes.as_ptr(), bake_bytes.len() as u32),
        ERR_HANDLE
    );
    assert_eq!(render_flagship_set_bake_enabled(h, 1), ERR_HANDLE);
    assert_eq!(
        render_flagship_set_light_scales(h, 1.0, 1.0, 1.0, 1.0, 1.0),
        ERR_HANDLE
    );
    assert_eq!(render_flagship_set_carried_box(h, 0.5), ERR_HANDLE);
    assert_eq!(render_flagship_set_ev100(h, 2.0), ERR_HANDLE);
    assert_eq!(render_flagship_trace_scene_pack(h), ERR_HANDLE);
    assert_eq!(render_flagship_trace_scene_refit(h), ERR_HANDLE);
    assert!(render_flagship_trace_scene_pack_ptr(h).is_null());
    assert_eq!(render_flagship_trace_scene_pack_len(h), ERR_HANDLE);
    assert_eq!(render_flagship_trace_camera(h, 64, 48), ERR_HANDLE);
    assert!(render_flagship_trace_camera_ptr(h).is_null());
    assert_eq!(render_flagship_photo_begin(h, 16, 12), ERR_HANDLE);
    assert_eq!(render_flagship_photo_step(h, 1.0), ERR_HANDLE);
    assert_eq!(render_flagship_photo_progress(h), -1.0);
    assert_eq!(render_flagship_photo_pixels_len(h), ERR_HANDLE);
    assert!(render_flagship_photo_pixels_ptr(h).is_null());
    assert!(!last_error().is_empty());
}

/// Every materials render-bridge export (35 exports across core view, meshes,
/// textures, presets, glass/metal-film dials, photo tracer, and trace pack)
/// succeeds on valid handles and rejects invalid handles/indices/state.
#[test]
fn materials_exports_behaviour_and_errors() {
    assert_eq!(render_materials_check_lights(1), OK);
    assert_eq!(render_materials_check_lights(20), ERR_TOO_MANY_LIGHTS);
    assert!(!last_error().is_empty());

    let h = render_materials_new(2.0, 1);
    assert_ne!(h, 0);
    assert_eq!(render_materials_orbit(h, 15.0, -5.0), OK);
    assert_eq!(render_materials_zoom(h, 1.1), OK);
    assert!(render_materials_encode(h, 128, 96) > 2);
    assert!(!render_materials_commands_ptr(h).is_null());
    assert_eq!(render_materials_readouts(h), MAT_READOUT_COUNT as i32);
    assert!(!render_materials_readouts_ptr(h).is_null());

    let mc = render_materials_mesh_count(h);
    assert!(mc > 0);
    assert!(!render_materials_mesh_vertices_ptr(h, 0).is_null());
    assert!(render_materials_mesh_vertices_len(h, 0) > 0);
    assert!(!render_materials_mesh_surface_ptr(h, 0).is_null());
    assert!(render_materials_mesh_surface_len(h, 0) >= 0);
    assert!(!render_materials_mesh_indices_ptr(h, 0).is_null());
    assert!(render_materials_mesh_indices_len(h, 0) > 0);
    assert!(render_materials_mesh_vertices_ptr(h, mc as u32).is_null());
    assert_eq!(render_materials_mesh_vertices_len(h, mc as u32), ERR_INDEX);
    assert!(render_materials_mesh_surface_ptr(h, mc as u32).is_null());
    assert_eq!(render_materials_mesh_surface_len(h, mc as u32), ERR_INDEX);
    assert!(render_materials_mesh_indices_ptr(h, mc as u32).is_null());
    assert_eq!(render_materials_mesh_indices_len(h, mc as u32), ERR_INDEX);

    assert_eq!(render_photo_scene(h, PRESET_MULTISCATTER), OK);
    let tc = render_materials_texture_count(h);
    assert!(tc > 0);
    let tw = render_materials_texture_width(h, 0);
    let th = render_materials_texture_height(h, 0);
    assert!(tw > 0 && th > 0);
    let srgb = render_materials_texture_srgb(h, 0);
    assert!(srgb == 0 || srgb == 1);
    assert!(!render_materials_texture_pixels_ptr(h, 0).is_null());
    assert_eq!(render_materials_texture_pixels_len(h, 0), tw * th * 4);
    assert_eq!(render_materials_texture_width(h, tc as u32), ERR_INDEX);
    assert_eq!(render_materials_texture_height(h, tc as u32), ERR_INDEX);
    assert_eq!(render_materials_texture_srgb(h, tc as u32), ERR_INDEX);
    assert!(render_materials_texture_pixels_ptr(h, tc as u32).is_null());
    assert_eq!(render_materials_texture_pixels_len(h, tc as u32), ERR_INDEX);

    assert_eq!(render_photo_scene(h, PRESET_MATERIALS), OK);
    assert_eq!(render_materials_set_glass(h, 1.5, 0.1, 0.2), OK);
    assert_eq!(render_materials_set_metal_film(h, 0, 20.0), OK);

    // Unstarted photo & unpacked trace-scene error paths, then valid flow.
    assert_eq!(render_photo_step(h, 1.0), ERR_INDEX);
    assert_eq!(render_photo_pixels_len(h), ERR_INDEX);
    assert!(render_photo_pixels_ptr(h).is_null());
    assert_eq!(render_photo_begin(h, 16, 12), OK);
    assert!(render_photo_step(h, 2.0) >= 0);
    assert!(render_photo_progress(h) >= 0.0);
    assert_eq!(render_photo_pixels_len(h), 16 * 12 * 4);
    assert!(!render_photo_pixels_ptr(h).is_null());

    assert_eq!(render_materials_trace_scene_pack_len(h), ERR_INDEX);
    assert!(render_materials_trace_scene_pack_ptr(h).is_null());
    let plen = render_materials_trace_scene_pack(h);
    assert!(plen > 0);
    assert_eq!(render_materials_trace_scene_pack_len(h), plen);
    assert!(!render_materials_trace_scene_pack_ptr(h).is_null());
    assert!(render_materials_trace_camera(h, 64, 48) > 0);
    assert!(!render_materials_trace_camera_ptr(h).is_null());

    // Freed-handle error checks across all handle-taking materials exports.
    assert_eq!(render_materials_free(h), OK);
    assert_eq!(render_materials_free(h), ERR_HANDLE);
    assert_eq!(render_materials_encode(h, 64, 64), ERR_HANDLE);
    assert!(render_materials_commands_ptr(h).is_null());
    assert_eq!(render_materials_orbit(h, 1.0, 1.0), ERR_HANDLE);
    assert_eq!(render_materials_zoom(h, 1.0), ERR_HANDLE);
    assert_eq!(render_materials_readouts(h), ERR_HANDLE);
    assert!(render_materials_readouts_ptr(h).is_null());
    assert_eq!(render_materials_mesh_count(h), ERR_HANDLE);
    assert!(render_materials_mesh_vertices_ptr(h, 0).is_null());
    assert_eq!(render_materials_mesh_vertices_len(h, 0), ERR_HANDLE);
    assert!(render_materials_mesh_surface_ptr(h, 0).is_null());
    assert_eq!(render_materials_mesh_surface_len(h, 0), ERR_HANDLE);
    assert!(render_materials_mesh_indices_ptr(h, 0).is_null());
    assert_eq!(render_materials_mesh_indices_len(h, 0), ERR_HANDLE);
    assert_eq!(render_materials_texture_count(h), ERR_HANDLE);
    assert_eq!(render_materials_texture_width(h, 0), ERR_HANDLE);
    assert_eq!(render_materials_texture_height(h, 0), ERR_HANDLE);
    assert_eq!(render_materials_texture_srgb(h, 0), ERR_HANDLE);
    assert!(render_materials_texture_pixels_ptr(h, 0).is_null());
    assert_eq!(render_materials_texture_pixels_len(h, 0), ERR_HANDLE);
    assert_eq!(render_photo_scene(h, PRESET_MATERIALS), ERR_HANDLE);
    assert_eq!(render_materials_set_glass(h, 1.5, 0.1, 0.2), ERR_HANDLE);
    assert_eq!(render_materials_set_metal_film(h, 0, 20.0), ERR_HANDLE);
    assert_eq!(render_photo_begin(h, 16, 12), ERR_HANDLE);
    assert_eq!(render_photo_step(h, 1.0), ERR_HANDLE);
    assert_eq!(render_photo_progress(h), -1.0);
    assert!(render_photo_pixels_ptr(h).is_null());
    assert_eq!(render_photo_pixels_len(h), ERR_HANDLE);
    assert_eq!(render_materials_trace_scene_pack(h), ERR_HANDLE);
    assert!(render_materials_trace_scene_pack_ptr(h).is_null());
    assert_eq!(render_materials_trace_scene_pack_len(h), ERR_HANDLE);
    assert_eq!(render_materials_trace_camera(h, 64, 48), ERR_HANDLE);
    assert!(render_materials_trace_camera_ptr(h).is_null());
    assert!(!last_error().is_empty());
}
