//! Unit tests for `simbiguity-snow-wasm` presets, texture baking, geometry,
//! readouts, C-ABI bridge and deterministic fingerprinting.

use std::string::String;

use simbiguity_core::Simulation;
use simbiguity_render::{CommandBuffer, Look, Scene};
use simbiguity_snow::WeatherInputs;

use crate::bake::{
    bake_pond_textures, bake_snow_mask_texture, create_mask_textures, to_srgb_u8, MASK_TEX_SIZE,
};
use crate::geometry::{gable_prism_mesh, pond_disc_mesh, sloped_panel_mesh};
use crate::presets::{
    SceneKind, ELEM_FENCE_TOP, ELEM_GROUND, ELEM_ROOF_NORTH, ELEM_ROOF_SOUTH, ELEM_STEEP_SOUTH,
    ELEM_WALL_SOUTH,
};
use crate::readouts::{classify_phase, format_readouts};
use crate::{
    snow_abi_version, snow_advance, snow_commands_ptr, snow_encode, snow_fingerprint, snow_free,
    snow_last_error_len, snow_last_error_ptr, snow_mesh_count, snow_mesh_indices_len,
    snow_mesh_indices_ptr, snow_mesh_surface_len, snow_mesh_surface_ptr, snow_mesh_vertices_len,
    snow_mesh_vertices_ptr, snow_new, snow_orbit, snow_readouts, snow_set_precip, snow_set_temp,
    snow_text_ptr, snow_texture_count, snow_texture_height, snow_texture_pixels_len,
    snow_texture_pixels_ptr, snow_texture_srgb, snow_texture_width, snow_zoom, WinterView,
    ABI_VERSION,
};

/// All five winter presets construct cleanly and produce their signature
/// physical states after warmup.
#[test]
fn all_five_presets_produce_expected_winter_physics() {
    assert_eq!(SceneKind::Overnight.default_warmup_hours(), 10.0);
    assert_eq!(SceneKind::Pond.default_warmup_hours(), 120.0);
    // 1. Overnight snowfall: roofs and fence tops snowy, vertical walls bare.
    let overnight = WinterView::new(SceneKind::Overnight).unwrap();
    let els = overnight.cover.elements();
    assert!(els[ELEM_GROUND].depth_m > 0.10);
    assert!(els[ELEM_ROOF_SOUTH].depth_m > 0.08);
    assert!(els[ELEM_FENCE_TOP].depth_m > 0.10);
    assert_eq!(els[ELEM_WALL_SOUTH].depth_m, 0.0);

    // 2. Sunny thaw: south roof clears faster than north roof.
    let thaw = WinterView::new(SceneKind::Thaw).unwrap();
    let tels = thaw.cover.elements();
    assert!(
        tels[ELEM_ROOF_SOUTH].depth_m < tels[ELEM_ROOF_NORTH].depth_m,
        "south ({}) should clear before north ({})",
        tels[ELEM_ROOF_SOUTH].depth_m,
        tels[ELEM_ROOF_NORTH].depth_m
    );

    // 3. Pond freezing over five cold nights: thick Stefan ice (> 15 cm).
    let pond = WinterView::new(SceneKind::Pond).unwrap();
    assert!(
        pond.cover.ice().thickness_cm() > 15.0,
        "expected > 15 cm ice, got {} cm",
        pond.cover.ice().thickness_cm()
    );

    // 4. Steep 60° shed roof sheds its snow while 28° cottage roof keeps it.
    let steep = WinterView::new(SceneKind::Steep).unwrap();
    let sels = steep.cover.elements();
    assert_eq!(sels[ELEM_STEEP_SOUTH].depth_m, 0.0);
    assert!(sels[ELEM_ROOF_SOUTH].depth_m > 0.10);

    // 5. Warm rainy day (+6 °C): zero snow everywhere, positive rainfall.
    let warm = WinterView::new(SceneKind::Warm).unwrap();
    for e in warm.cover.elements() {
        assert_eq!(e.depth_m, 0.0);
    }
    assert!(warm.cover.state().cumulative_rain_mm > 10.0);
}

/// Geometry builders emit valid non-empty triangle meshes with matching UV
/// surface buffers.
#[test]
fn geometry_builders_emit_valid_meshes() {
    for mesh in [
        sloped_panel_mesh(4.0, 2.0, 0.1),
        gable_prism_mesh(3.6, 2.8, 1.0),
        pond_disc_mesh(2.0, 1.5, 24),
    ] {
        assert!(!mesh.vertices.is_empty());
        assert_eq!(mesh.vertices.len() % 6, 0);
        assert_eq!(mesh.surface.len(), mesh.vertices.len());
        assert_eq!(mesh.indices.len() % 3, 0);
    }
}

/// Snow mask baking writes 0 on bare surfaces, 255 on deep snow, and patchy
/// intermediate values mid-thaw; pond baking lightens as ice thickens.
#[test]
fn texture_baking_reflects_snow_coverage_and_pond_ice() {
    let mut scene = Scene::new();
    Look::realistic().apply_to_scene(&mut scene);
    let masks = create_mask_textures(&mut scene);

    bake_snow_mask_texture(&mut scene, masks.roof_south_mr, 0.0, 0.62, 11, false);
    assert!(scene.textures[masks.roof_south_mr.0 as usize]
        .pixels
        .chunks_exact(4)
        .all(|p| p[0] == 0));

    bake_snow_mask_texture(&mut scene, masks.roof_south_mr, 1.0, 0.62, 11, false);
    assert!(scene.textures[masks.roof_south_mr.0 as usize]
        .pixels
        .chunks_exact(4)
        .all(|p| p[0] == 255));

    bake_snow_mask_texture(&mut scene, masks.ground_mr, 0.5, 0.90, 11, true);
    let mid_px = &scene.textures[masks.ground_mr.0 as usize].pixels;
    assert_eq!(mid_px.len(), (MASK_TEX_SIZE * MASK_TEX_SIZE * 4) as usize);
    assert!(mid_px.chunks_exact(4).any(|p| p[0] > 0 && p[0] < 255));

    bake_pond_textures(&mut scene, &masks, 0.0, 0.0);
    let water_b = scene.textures[masks.pond_albedo.0 as usize].pixels[2];
    bake_pond_textures(&mut scene, &masks, 1.0, 0.5);
    let ice_b = scene.textures[masks.pond_albedo.0 as usize].pixels[2];
    assert!(
        ice_b > water_b,
        "ice ({ice_b}) should be brighter than water ({water_b})"
    );

    assert_eq!(to_srgb_u8(0.0), 0);
    assert_eq!(to_srgb_u8(1.0), 255);
}

/// Phase classifier and JSON readout formatter emit all required telemetry keys.
#[test]
fn readouts_and_phase_classification_cover_all_regimes() {
    assert_eq!(
        classify_phase(&WeatherInputs {
            air_temp_c: -4.0,
            precip_mm_per_h: 2.0,
            ..WeatherInputs::default()
        }),
        "Snowfall"
    );
    assert_eq!(
        classify_phase(&WeatherInputs {
            air_temp_c: 5.0,
            precip_mm_per_h: 2.0,
            ..WeatherInputs::default()
        }),
        "Rain (above +1 °C)"
    );
    assert_eq!(
        classify_phase(&WeatherInputs {
            air_temp_c: 3.0,
            direct_solar_w_m2: 300.0,
            ..WeatherInputs::default()
        }),
        "Sunny thaw"
    );
    assert_eq!(
        classify_phase(&WeatherInputs {
            air_temp_c: -8.0,
            cloud_cover: 0.1,
            ..WeatherInputs::default()
        }),
        "Clear freeze / frost"
    );
    assert_eq!(
        classify_phase(&WeatherInputs {
            air_temp_c: -1.0,
            cloud_cover: 0.8,
            ..WeatherInputs::default()
        }),
        "Cold & settled"
    );

    let view = WinterView::new(SceneKind::Overnight).unwrap();
    let mut json = String::new();
    format_readouts(&mut json, view.kind, &view.cover, view.last_inputs);
    for key in [
        "\"scene\":\"overnight\"",
        "\"ground_depth_cm\":",
        "\"south_roof_cm\":",
        "\"wall_cm\":0.000",
        "\"ice_cm\":",
        "\"fdd\":",
    ] {
        assert!(json.contains(key), "missing {key} in {json}");
    }
}

/// The C-ABI exports allocate, encode decodable command buffers, handle
/// temperature/precipitation overrides, report errors on bad handles, and free.
#[test]
fn c_abi_lifecycle_encodes_valid_frames_and_rejects_bad_handles() {
    assert_eq!(snow_abi_version(), ABI_VERSION);
    assert_eq!(snow_new(99), 0);
    assert!(snow_last_error_len() > 0);
    assert!(!snow_last_error_ptr().is_null());
    assert_eq!(snow_advance(0, 60.0), -1);
    assert_eq!(snow_encode(0, 320, 240), -1);
    assert_eq!(snow_readouts(0), -1);
    assert_eq!(snow_mesh_count(0), -1);
    assert_eq!(snow_texture_count(0), -1);
    assert_eq!(snow_texture_srgb(0, 0), -1);

    let h = snow_new(0);
    assert_ne!(h, 0);
    assert!(snow_mesh_count(h) > 0);
    assert!(snow_mesh_vertices_len(h, 0) > 0);
    assert!(!snow_mesh_vertices_ptr(h, 0).is_null());
    assert!(snow_mesh_indices_len(h, 0) > 0);
    assert!(!snow_mesh_indices_ptr(h, 0).is_null());
    assert!(snow_mesh_surface_len(h, 0) > 0);
    assert!(snow_mesh_surface_len(h, 1) > 0);
    assert!(!snow_mesh_surface_ptr(h, 1).is_null());

    assert!(snow_texture_count(h) >= 7);
    assert_eq!(snow_texture_width(h, 0), MASK_TEX_SIZE);
    assert_eq!(snow_texture_height(h, 0), MASK_TEX_SIZE);
    assert_eq!(snow_texture_srgb(h, 0), 0);
    assert_eq!(snow_texture_srgb(h, 99), -1);
    assert!(snow_texture_pixels_len(h, 0) > 0);
    assert!(!snow_texture_pixels_ptr(h, 0).is_null());

    assert_eq!(snow_set_temp(h, -6.0), 0);
    assert_eq!(snow_set_precip(h, 2.0), 0);
    assert_eq!(snow_advance(h, 1800.0), 0);
    assert_eq!(snow_orbit(h, 0.1, 0.05), 0);
    assert_eq!(snow_zoom(h, 1.05), 0);

    let words = snow_encode(h, 320, 240);
    assert!(words > 2);
    let buf = unsafe { core::slice::from_raw_parts(snow_commands_ptr(h), words as usize) };
    assert!(CommandBuffer::decode(buf).is_ok());

    let rlen = snow_readouts(h);
    assert!(rlen > 10);
    assert!(!snow_text_ptr(h).is_null());

    let fp1 = snow_fingerprint(h);
    assert_ne!(fp1, 0);
    snow_free(h);

    // Independent identical run yields the exact same fingerprint.
    let h2 = snow_new(0);
    assert_eq!(snow_set_temp(h2, -6.0), 0);
    assert_eq!(snow_set_precip(h2, 2.0), 0);
    assert_eq!(snow_advance(h2, 1800.0), 0);
    assert_eq!(snow_fingerprint(h2), fp1);
    snow_free(h2);
}

/// Native fingerprint for the Overnight preset matches the exact 64-bit FNV-1a
/// hash produced by `site/pkg/simbiguity_snow_wasm.wasm` in Node (`snow_deterministic`).
#[test]
fn overnight_native_fingerprint_is_deterministic() {
    const GOLDEN_OVERNIGHT_FINGERPRINT: u64 = 264_160_541_290_387_634;
    let a = WinterView::new(SceneKind::Overnight)
        .unwrap()
        .cover
        .fingerprint();
    let b = WinterView::new(SceneKind::Overnight)
        .unwrap()
        .cover
        .fingerprint();
    assert_eq!(a, b);
    assert_eq!(
        a, GOLDEN_OVERNIGHT_FINGERPRINT,
        "native fingerprint {a} diverged from WASM golden {GOLDEN_OVERNIGHT_FINGERPRINT}"
    );
}
