//! Behavioural success and error-status coverage for 113 `#[no_mangle]`
//! exports of `simbiguity-render-wasm`: `gallery`, `indirect`, `indirect_gi`,
//! `landscape`, `models`, and `weather`.

use simbiguity_math::Vec3;
use simbiguity_render::{Mesh, Model, Part, PartMaterial};
use simbiguity_render_wasm::gallery::*;
use simbiguity_render_wasm::indirect::*;
use simbiguity_render_wasm::landscape::*;
use simbiguity_render_wasm::models::*;
use simbiguity_render_wasm::status::{last_error, ERR_HANDLE, ERR_INDEX, OK};
use simbiguity_render_wasm::weather::*;

/// Gallery and Models render-bridge exports succeed on live handles and reject
/// invalid parameters, null/corrupt model bytes, out-of-range mesh/texture
/// indices, and freed handles with diagnostic error messages.
#[test]
fn gallery_and_models_exports() {
    // --- Gallery (23 exports) ---
    let g = render_gallery_new(0, 0, 1, 16);
    assert_ne!(g, 0);
    assert_eq!(render_gallery_set_time(g, 1.5), OK);
    assert_eq!(render_gallery_orbit(g, 10.0, -5.0), OK);
    assert_eq!(render_gallery_zoom(g, 1.1), OK);
    assert!(render_gallery_encode(g, 128, 96) > 2);
    assert!(!render_gallery_commands_ptr(g).is_null());
    assert_eq!(render_gallery_readouts(g), GAL_READOUT_COUNT as i32);
    assert!(!render_gallery_readouts_ptr(g).is_null());
    let gmc = render_gallery_mesh_count(g);
    assert!(gmc > 0);
    assert!(!render_gallery_mesh_vertices_ptr(g, 0).is_null());
    assert!(render_gallery_mesh_vertices_len(g, 0) > 0);
    assert!(!render_gallery_mesh_surface_ptr(g, 0).is_null());
    assert!(render_gallery_mesh_surface_len(g, 0) >= 0);
    assert!(!render_gallery_mesh_indices_ptr(g, 0).is_null());
    assert!(render_gallery_mesh_indices_len(g, 0) > 0);
    assert!(render_gallery_mesh_vertices_ptr(g, gmc as u32).is_null());
    assert_eq!(render_gallery_mesh_vertices_len(g, gmc as u32), ERR_INDEX);
    assert!(render_gallery_mesh_surface_ptr(g, gmc as u32).is_null());
    assert_eq!(render_gallery_mesh_surface_len(g, gmc as u32), ERR_INDEX);
    assert!(render_gallery_mesh_indices_ptr(g, gmc as u32).is_null());
    assert_eq!(render_gallery_mesh_indices_len(g, gmc as u32), ERR_INDEX);

    let gtc = render_gallery_texture_count(g);
    assert!(gtc > 0);
    let gtw = render_gallery_texture_width(g, 0);
    let gth = render_gallery_texture_height(g, 0);
    assert!(gtw > 0 && gth > 0);
    let gsrgb = render_gallery_texture_srgb(g, 0);
    assert!(gsrgb == 0 || gsrgb == 1);
    assert!(!render_gallery_texture_pixels_ptr(g, 0).is_null());
    assert_eq!(render_gallery_texture_pixels_len(g, 0), gtw * gth * 4);
    assert_eq!(render_gallery_texture_width(g, gtc as u32), ERR_INDEX);
    assert_eq!(render_gallery_texture_height(g, gtc as u32), ERR_INDEX);
    assert_eq!(render_gallery_texture_srgb(g, gtc as u32), ERR_INDEX);
    assert!(render_gallery_texture_pixels_ptr(g, gtc as u32).is_null());
    assert_eq!(render_gallery_texture_pixels_len(g, gtc as u32), ERR_INDEX);

    // Weathered gallery constructor + error paths (size 0 is refused).
    let gw = render_gallery_new_weathered(0, 0, 1, 16, 10.0, 0, 0);
    assert_ne!(gw, 0);
    assert_eq!(render_gallery_free(gw), OK);
    assert_eq!(render_gallery_new(0, 0, 1, 0), 0);
    assert!(!last_error().is_empty());
    assert_eq!(render_gallery_new_weathered(0, 0, 1, 0, 1.0, 0, 0), 0);
    assert!(!last_error().is_empty());

    assert_eq!(render_gallery_free(g), OK);
    assert_eq!(render_gallery_free(g), ERR_HANDLE);
    assert_eq!(render_gallery_set_time(g, 1.0), ERR_HANDLE);
    assert_eq!(render_gallery_encode(g, 64, 64), ERR_HANDLE);
    assert!(render_gallery_commands_ptr(g).is_null());
    assert_eq!(render_gallery_orbit(g, 1.0, 1.0), ERR_HANDLE);
    assert_eq!(render_gallery_zoom(g, 1.0), ERR_HANDLE);
    assert_eq!(render_gallery_readouts(g), ERR_HANDLE);
    assert!(render_gallery_readouts_ptr(g).is_null());
    assert_eq!(render_gallery_mesh_count(g), ERR_HANDLE);
    assert!(render_gallery_mesh_vertices_ptr(g, 0).is_null());
    assert_eq!(render_gallery_mesh_vertices_len(g, 0), ERR_HANDLE);
    assert!(render_gallery_mesh_surface_ptr(g, 0).is_null());
    assert_eq!(render_gallery_mesh_surface_len(g, 0), ERR_HANDLE);
    assert!(render_gallery_mesh_indices_ptr(g, 0).is_null());
    assert_eq!(render_gallery_mesh_indices_len(g, 0), ERR_HANDLE);
    assert_eq!(render_gallery_texture_count(g), ERR_HANDLE);
    assert_eq!(render_gallery_texture_width(g, 0), ERR_HANDLE);
    assert_eq!(render_gallery_texture_height(g, 0), ERR_HANDLE);
    assert_eq!(render_gallery_texture_srgb(g, 0), ERR_HANDLE);
    assert!(render_gallery_texture_pixels_ptr(g, 0).is_null());
    assert_eq!(render_gallery_texture_pixels_len(g, 0), ERR_HANDLE);

    // --- Models (21 exports) ---
    let model = Model {
        parts: vec![Part {
            mesh: Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)),
            material: PartMaterial::default(),
        }],
    };
    let bytes = model.encode();
    assert_eq!(render_model_new(core::ptr::null(), 8), 0);
    assert!(!last_error().is_empty());
    let bad = b"NOT_SBMESH";
    assert_eq!(render_model_new(bad.as_ptr(), bad.len() as u32), 0);
    assert!(!last_error().is_empty());

    let m = render_model_new(bytes.as_ptr(), bytes.len() as u32);
    assert_ne!(m, 0);
    assert_eq!(render_model_orbit(m, 15.0, -5.0), OK);
    assert_eq!(render_model_zoom(m, 1.1), OK);
    assert!(render_model_encode(m, 128, 96) > 2);
    assert!(!render_model_commands_ptr(m).is_null());
    assert_eq!(render_model_readouts(m), MDL_READOUT_COUNT as i32);
    assert!(!render_model_readouts_ptr(m).is_null());

    let mmc = render_model_mesh_count(m);
    assert!(mmc > 0);
    assert!(!render_model_mesh_vertices_ptr(m, 0).is_null());
    assert!(render_model_mesh_vertices_len(m, 0) > 0);
    assert!(!render_model_mesh_indices_ptr(m, 0).is_null());
    assert!(render_model_mesh_indices_len(m, 0) > 0);
    assert!(!render_model_mesh_surface_ptr(m, 0).is_null());
    assert!(render_model_mesh_surface_len(m, 0) >= 0);
    assert!(render_model_mesh_vertices_ptr(m, mmc as u32).is_null());
    assert_eq!(render_model_mesh_vertices_len(m, mmc as u32), ERR_INDEX);
    assert!(render_model_mesh_indices_ptr(m, mmc as u32).is_null());
    assert_eq!(render_model_mesh_indices_len(m, mmc as u32), ERR_INDEX);
    assert!(render_model_mesh_surface_ptr(m, mmc as u32).is_null());
    assert_eq!(render_model_mesh_surface_len(m, mmc as u32), ERR_INDEX);

    let mtc = render_model_texture_count(m);
    assert!(mtc > 0);
    let mtw = render_model_texture_width(m, 0);
    let mth = render_model_texture_height(m, 0);
    assert!(mtw > 0 && mth > 0);
    let msrgb = render_model_texture_srgb(m, 0);
    assert!(msrgb == 0 || msrgb == 1);
    assert!(!render_model_texture_pixels_ptr(m, 0).is_null());
    assert_eq!(render_model_texture_pixels_len(m, 0), mtw * mth * 4);
    assert_eq!(render_model_texture_width(m, mtc as u32), ERR_INDEX);
    assert_eq!(render_model_texture_height(m, mtc as u32), ERR_INDEX);
    assert_eq!(render_model_texture_srgb(m, mtc as u32), ERR_INDEX);
    assert!(render_model_texture_pixels_ptr(m, mtc as u32).is_null());
    assert_eq!(render_model_texture_pixels_len(m, mtc as u32), ERR_INDEX);

    assert_eq!(render_model_free(m), OK);
    assert_eq!(render_model_free(m), ERR_HANDLE);
    assert_eq!(render_model_encode(m, 64, 64), ERR_HANDLE);
    assert!(render_model_commands_ptr(m).is_null());
    assert_eq!(render_model_orbit(m, 1.0, 1.0), ERR_HANDLE);
    assert_eq!(render_model_zoom(m, 1.0), ERR_HANDLE);
    assert_eq!(render_model_readouts(m), ERR_HANDLE);
    assert!(render_model_readouts_ptr(m).is_null());
    assert_eq!(render_model_mesh_count(m), ERR_HANDLE);
    assert!(render_model_mesh_vertices_ptr(m, 0).is_null());
    assert_eq!(render_model_mesh_vertices_len(m, 0), ERR_HANDLE);
    assert!(render_model_mesh_indices_ptr(m, 0).is_null());
    assert_eq!(render_model_mesh_indices_len(m, 0), ERR_HANDLE);
    assert!(render_model_mesh_surface_ptr(m, 0).is_null());
    assert_eq!(render_model_mesh_surface_len(m, 0), ERR_HANDLE);
    assert_eq!(render_model_texture_count(m), ERR_HANDLE);
    assert_eq!(render_model_texture_width(m, 0), ERR_HANDLE);
    assert_eq!(render_model_texture_height(m, 0), ERR_HANDLE);
    assert_eq!(render_model_texture_srgb(m, 0), ERR_HANDLE);
    assert!(render_model_texture_pixels_ptr(m, 0).is_null());
    assert_eq!(render_model_texture_pixels_len(m, 0), ERR_HANDLE);
}

/// Indirect + Indirect GI, Landscape, and Weather render-bridge exports
/// succeed on live handles and reject invalid handles, bad parameters,
/// unpacked trace scenes, and out-of-range indices with diagnostic errors.
#[test]
fn indirect_landscape_and_weather_exports() {
    // --- Indirect + Indirect GI (21 exports) ---
    assert_eq!(render_indirect_new(99, 0), ERR_INDEX);
    let ind = render_indirect_new(0, 7);
    assert!(ind > 0);
    let ind = ind as u32;
    assert_eq!(render_indirect_set_light(ind, 1), OK);
    assert_eq!(render_indirect_set_flags(ind, 7), OK);
    assert_eq!(render_indirect_advance(ind, 0.2), OK);
    assert_eq!(render_indirect_orbit(ind, 10.0, -5.0), OK);
    assert_eq!(render_indirect_zoom(ind, 1.05), OK);
    assert!(render_indirect_encode(ind, 128, 96) > 2);
    assert!(!render_indirect_commands_ptr(ind).is_null());
    assert_eq!(render_indirect_readouts(ind), GI_READOUT_COUNT as i32);
    assert!(!render_indirect_readouts_ptr(ind).is_null());
    let imc = render_indirect_mesh_count(ind);
    assert!(imc > 0);
    assert!(!render_indirect_mesh_vertices_ptr(ind, 0).is_null());
    assert!(render_indirect_mesh_vertices_len(ind, 0) > 0);
    assert!(!render_indirect_mesh_indices_ptr(ind, 0).is_null());
    assert!(render_indirect_mesh_indices_len(ind, 0) > 0);
    assert!(render_indirect_mesh_vertices_ptr(ind, imc as u32).is_null());
    assert_eq!(
        render_indirect_mesh_vertices_len(ind, imc as u32),
        ERR_INDEX
    );
    assert!(render_indirect_mesh_indices_ptr(ind, imc as u32).is_null());
    assert_eq!(render_indirect_mesh_indices_len(ind, imc as u32), ERR_INDEX);

    // Indirect GI trace-scene exports (unpacked error -> pack -> refit -> read).
    assert_eq!(render_indirect_trace_scene_pack_len(ind), ERR_INDEX);
    assert!(render_indirect_trace_scene_pack_ptr(ind).is_null());
    assert_eq!(render_indirect_set_lamp_x(ind, 0.4), OK);
    let plen = render_indirect_trace_scene_pack(ind);
    assert!(plen > 0);
    assert_eq!(render_indirect_trace_scene_pack_len(ind), plen);
    assert!(!render_indirect_trace_scene_pack_ptr(ind).is_null());
    assert!(render_indirect_trace_scene_refit(ind) > 0);

    assert_eq!(render_indirect_free(ind), OK);
    assert_eq!(render_indirect_free(ind), ERR_HANDLE);
    assert_eq!(render_indirect_set_light(ind, 1), ERR_HANDLE);
    assert_eq!(render_indirect_set_flags(ind, 1), ERR_HANDLE);
    assert_eq!(render_indirect_advance(ind, 0.1), ERR_HANDLE);
    assert_eq!(render_indirect_encode(ind, 64, 64), ERR_HANDLE);
    assert!(render_indirect_commands_ptr(ind).is_null());
    assert_eq!(render_indirect_orbit(ind, 1.0, 1.0), ERR_HANDLE);
    assert_eq!(render_indirect_zoom(ind, 1.0), ERR_HANDLE);
    assert_eq!(render_indirect_readouts(ind), ERR_HANDLE);
    assert!(render_indirect_readouts_ptr(ind).is_null());
    assert_eq!(render_indirect_mesh_count(ind), ERR_HANDLE);
    assert!(render_indirect_mesh_vertices_ptr(ind, 0).is_null());
    assert_eq!(render_indirect_mesh_vertices_len(ind, 0), ERR_HANDLE);
    assert!(render_indirect_mesh_indices_ptr(ind, 0).is_null());
    assert_eq!(render_indirect_mesh_indices_len(ind, 0), ERR_HANDLE);
    assert_eq!(render_indirect_set_lamp_x(ind, 0.0), ERR_HANDLE);
    assert_eq!(render_indirect_trace_scene_pack(ind), ERR_HANDLE);
    assert_eq!(render_indirect_trace_scene_refit(ind), ERR_HANDLE);
    assert!(render_indirect_trace_scene_pack_ptr(ind).is_null());
    assert_eq!(render_indirect_trace_scene_pack_len(ind), ERR_HANDLE);

    // --- Landscape (26 exports) ---
    let l = render_landscape_new(12.0, 2.0, 0, 0, 0);
    assert_ne!(l, 0);
    assert_eq!(render_landscape_set_sky(l, 15.0, 2.5), OK);
    assert_eq!(render_landscape_set_view(l, 1), OK);
    assert_eq!(render_landscape_set_world(l, 0), OK);
    assert_eq!(render_landscape_set_debug_rings(l, 1), OK);
    assert_eq!(render_landscape_look(l, 0.1, -0.05), OK);
    assert_eq!(render_landscape_step(l, 1.0, 0.0, 0.05), OK);
    assert_eq!(render_landscape_reset(l), OK);
    assert!(render_landscape_encode(l, 128, 96) > 2);
    assert!(!render_landscape_commands_ptr(l).is_null());
    assert_eq!(render_landscape_readouts(l), LANDSCAPE_READOUT_COUNT as i32);
    assert!(!render_landscape_readouts_ptr(l).is_null());
    let lmc = render_landscape_mesh_count(l);
    assert!(lmc > 0);
    assert!(!render_landscape_mesh_vertices_ptr(l, 0).is_null());
    assert!(render_landscape_mesh_vertices_len(l, 0) > 0);
    assert!(!render_landscape_mesh_surface_ptr(l, 0).is_null());
    assert!(render_landscape_mesh_surface_len(l, 0) >= 0);
    assert!(!render_landscape_mesh_indices_ptr(l, 0).is_null());
    assert!(render_landscape_mesh_indices_len(l, 0) > 0);
    assert!(render_landscape_mesh_vertices_ptr(l, lmc as u32).is_null());
    assert_eq!(render_landscape_mesh_vertices_len(l, lmc as u32), ERR_INDEX);
    assert!(render_landscape_mesh_surface_ptr(l, lmc as u32).is_null());
    assert_eq!(render_landscape_mesh_surface_len(l, lmc as u32), ERR_INDEX);
    assert!(render_landscape_mesh_indices_ptr(l, lmc as u32).is_null());
    assert_eq!(render_landscape_mesh_indices_len(l, lmc as u32), ERR_INDEX);

    let ltc = render_landscape_texture_count(l);
    assert!(ltc > 0);
    let ltw = render_landscape_texture_width(l, 0);
    let lth = render_landscape_texture_height(l, 0);
    assert!(ltw > 0 && lth > 0);
    let lsrgb = render_landscape_texture_srgb(l, 0);
    assert!(lsrgb == 0 || lsrgb == 1);
    assert!(!render_landscape_texture_pixels_ptr(l, 0).is_null());
    assert_eq!(render_landscape_texture_pixels_len(l, 0), ltw * lth * 4);
    assert_eq!(render_landscape_texture_width(l, ltc as u32), ERR_INDEX);
    assert_eq!(render_landscape_texture_height(l, ltc as u32), ERR_INDEX);
    assert_eq!(render_landscape_texture_srgb(l, ltc as u32), ERR_INDEX);
    assert!(render_landscape_texture_pixels_ptr(l, ltc as u32).is_null());
    assert_eq!(
        render_landscape_texture_pixels_len(l, ltc as u32),
        ERR_INDEX
    );

    assert_eq!(render_landscape_free(l), OK);
    assert_eq!(render_landscape_free(l), ERR_HANDLE);
    assert_eq!(render_landscape_set_sky(l, 12.0, 2.0), ERR_HANDLE);
    assert_eq!(render_landscape_set_view(l, 0), ERR_HANDLE);
    assert_eq!(render_landscape_set_world(l, 0), ERR_HANDLE);
    assert_eq!(render_landscape_set_debug_rings(l, 0), ERR_HANDLE);
    assert_eq!(render_landscape_look(l, 0.1, 0.0), ERR_HANDLE);
    assert_eq!(render_landscape_step(l, 0.0, 0.0, 0.016), ERR_HANDLE);
    assert_eq!(render_landscape_reset(l), ERR_HANDLE);
    assert_eq!(render_landscape_encode(l, 64, 64), ERR_HANDLE);
    assert!(render_landscape_commands_ptr(l).is_null());
    assert_eq!(render_landscape_mesh_count(l), ERR_HANDLE);
    assert_eq!(render_landscape_mesh_vertices_len(l, 0), ERR_HANDLE);
    assert!(render_landscape_mesh_vertices_ptr(l, 0).is_null());
    assert_eq!(render_landscape_mesh_surface_len(l, 0), ERR_HANDLE);
    assert!(render_landscape_mesh_surface_ptr(l, 0).is_null());
    assert_eq!(render_landscape_mesh_indices_len(l, 0), ERR_HANDLE);
    assert!(render_landscape_mesh_indices_ptr(l, 0).is_null());
    assert_eq!(render_landscape_texture_count(l), ERR_HANDLE);
    assert_eq!(render_landscape_texture_width(l, 0), ERR_HANDLE);
    assert_eq!(render_landscape_texture_height(l, 0), ERR_HANDLE);
    assert_eq!(render_landscape_texture_srgb(l, 0), ERR_HANDLE);
    assert_eq!(render_landscape_texture_pixels_len(l, 0), ERR_HANDLE);
    assert!(render_landscape_texture_pixels_ptr(l, 0).is_null());
    assert_eq!(render_landscape_readouts(l), ERR_HANDLE);
    assert!(render_landscape_readouts_ptr(l).is_null());

    // --- Weather (22 exports) ---
    let w_clamped = render_weather_new(99, 99, 12.0, 99, 99, 1);
    assert!(w_clamped > 0, "out-of-range weather indices clamp safely");
    assert_eq!(render_weather_free(w_clamped as u32), OK);
    let w = render_weather_new(0, 1, 12.0, 2, 0, 1);
    assert!(w > 0);
    let w = w as u32;
    assert_eq!(render_weather_set(w, 0, 1, 14.0, 2, 1, 2), OK);
    assert_eq!(render_weather_set(w, 99, 99, 14.0, 99, 99, 2), OK);
    assert_eq!(render_weather_tick(w, 0.05), OK);
    assert_eq!(render_weather_orbit(w, 5.0, -5.0), OK);
    assert_eq!(render_weather_zoom(w, 1.05), OK);
    assert_eq!(render_weather_set_view(w, 1), OK);
    assert_eq!(render_weather_set_altitude(w, 500.0), OK);
    assert!(render_weather_encode(w, 128, 96) > 2);
    assert!(!render_weather_commands_ptr(w).is_null());
    assert_eq!(render_weather_readouts(w), WX_READOUT_COUNT as i32);
    assert!(!render_weather_readouts_ptr(w).is_null());
    let wmc = render_weather_mesh_count(w);
    assert!(wmc > 0);
    assert!(!render_weather_mesh_vertices_ptr(w, 0).is_null());
    assert!(render_weather_mesh_vertices_len(w, 0) > 0);
    assert!(!render_weather_mesh_indices_ptr(w, 0).is_null());
    assert!(render_weather_mesh_indices_len(w, 0) > 0);
    assert!(render_weather_mesh_vertices_ptr(w, wmc as u32).is_null());
    assert_eq!(render_weather_mesh_vertices_len(w, wmc as u32), ERR_INDEX);
    assert!(render_weather_mesh_indices_ptr(w, wmc as u32).is_null());
    assert_eq!(render_weather_mesh_indices_len(w, wmc as u32), ERR_INDEX);

    assert!(render_weather_cloud_volume_size(w) > 0);
    assert!(render_weather_cloud_volume_len(w) > 0);
    assert!(!render_weather_cloud_volume_ptr(w).is_null());
    assert_eq!(render_weather_cloud_info(w), WX_CLOUD_INFO_COUNT as i32);
    assert!(!render_weather_cloud_info_ptr(w).is_null());

    assert_eq!(render_weather_free(w), OK);
    assert_eq!(render_weather_free(w), ERR_HANDLE);
    assert_eq!(render_weather_set(w, 0, 1, 12.0, 2, 0, 1), ERR_HANDLE);
    assert_eq!(render_weather_tick(w, 0.05), ERR_HANDLE);
    assert_eq!(render_weather_encode(w, 64, 64), ERR_HANDLE);
    assert!(render_weather_commands_ptr(w).is_null());
    assert_eq!(render_weather_orbit(w, 1.0, 1.0), ERR_HANDLE);
    assert_eq!(render_weather_zoom(w, 1.0), ERR_HANDLE);
    assert_eq!(render_weather_readouts(w), ERR_HANDLE);
    assert!(render_weather_readouts_ptr(w).is_null());
    assert_eq!(render_weather_mesh_count(w), ERR_HANDLE);
    assert!(render_weather_mesh_vertices_ptr(w, 0).is_null());
    assert_eq!(render_weather_mesh_vertices_len(w, 0), ERR_HANDLE);
    assert!(render_weather_mesh_indices_ptr(w, 0).is_null());
    assert_eq!(render_weather_mesh_indices_len(w, 0), ERR_HANDLE);
    assert_eq!(render_weather_set_view(w, 0), ERR_HANDLE);
    assert_eq!(render_weather_set_altitude(w, 0.0), ERR_HANDLE);
    assert_eq!(render_weather_cloud_volume_size(w), ERR_HANDLE);
    assert!(render_weather_cloud_volume_ptr(w).is_null());
    assert_eq!(render_weather_cloud_volume_len(w), ERR_HANDLE);
    assert_eq!(render_weather_cloud_info(w), ERR_HANDLE);
    assert!(render_weather_cloud_info_ptr(w).is_null());
    assert!(!last_error().is_empty());
}
