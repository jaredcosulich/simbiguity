//! Native unit tests for `simbiguity-groundwater-wasm`.

use std::slice;

use crate::{
    groundwater_abi_version, groundwater_advance, groundwater_commands_ptr, groundwater_encode,
    groundwater_fingerprint, groundwater_free, groundwater_last_error_len,
    groundwater_last_error_ptr, groundwater_mesh_count, groundwater_mesh_indices_len,
    groundwater_mesh_indices_ptr, groundwater_mesh_surface_len, groundwater_mesh_surface_ptr,
    groundwater_mesh_version, groundwater_mesh_vertices_len, groundwater_mesh_vertices_ptr,
    groundwater_new, groundwater_orbit, groundwater_readouts, groundwater_section_len,
    groundwater_section_ptr, groundwater_set_pco2, groundwater_set_rain, groundwater_set_well,
    groundwater_text_ptr, groundwater_texture_count, groundwater_texture_height,
    groundwater_texture_pixels_len, groundwater_texture_pixels_ptr, groundwater_texture_srgb,
    groundwater_texture_width, groundwater_zoom, GroundwaterView, PresetKind, ABI_VERSION,
    TEX_SIZE,
};

fn last_error_string() -> String {
    let len = groundwater_last_error_len();
    let ptr = groundwater_last_error_ptr();
    if len == 0 || ptr.is_null() {
        return String::new();
    }
    let bytes = unsafe { slice::from_raw_parts(ptr, len) };
    String::from_utf8_lossy(bytes).into_owned()
}

/// Every preset (`Hillside`, `Well`, `Karst`, `Chamber`) builds valid meshes,
/// textures, encoded render commands, non-empty readouts JSON, and section data.
#[test]
fn all_four_presets_build_and_encode() {
    for code in 0..4 {
        let kind = PresetKind::from_code(code).expect("valid preset code");
        assert!(kind.default_rain_mm_yr() >= 0.0);
        assert!(kind.default_well_l_s() >= 0.0);
        assert!(kind.default_soil_pco2() > 0.0);
        assert!(kind.default_cave_pco2() > 0.0);
        let mut view = GroundwaterView::new(kind).expect("preset view constructs");
        assert!(!view.section_ptr().is_null());
        assert_eq!(view.scene.meshes.len(), 4);
        assert_eq!(view.scene.textures.len(), 3);
        for tex in &view.scene.textures {
            assert_eq!(tex.width, TEX_SIZE);
            assert_eq!(tex.height, TEX_SIZE);
            assert_eq!(tex.pixels.len(), (TEX_SIZE * TEX_SIZE * 4) as usize);
        }

        let words = view.encode(640, 480);
        assert!(words > 16, "expected non-empty command stream for {kind:?}");
        assert!(view.section_len() > 3);
        let json = unsafe {
            std::str::from_utf8(slice::from_raw_parts(view.text_ptr(), view.text_len()))
                .expect("valid UTF-8 JSON")
        };
        assert!(json.contains(&format!("\"preset\":\"{}\"", kind.slug())));
        assert_ne!(view.fingerprint(), 0);
    }
    assert!(PresetKind::from_code(99).is_none());
}

/// Interactive controls update the physics and advance `mesh_version`:
/// increasing rain raises hill-foot spring discharge, pumping a well lowers
/// eastern spring discharge, advancing karst triggers breakthrough, and
/// matching cave & soil P_CO2 halts speleothem growth.
#[test]
fn interactive_controls_drive_physics_and_mesh_version() {
    // 1. Hillside rain increases springs.
    let mut hill = GroundwaterView::new(PresetKind::Hillside).unwrap();
    let v0 = hill.mesh_version();
    let q_base = hill.aquifer.total_spring_discharge();
    hill.set_rain(1600.0).unwrap();
    assert!(hill.mesh_version() > v0);
    assert!(hill.aquifer.total_spring_discharge() > q_base);
    assert!(hill.set_rain(-5.0).is_err());

    // 2. Well pumping deepens drawdown and weakens eastern spring.
    let mut well = GroundwaterView::new(PresetKind::Well).unwrap();
    let q_spring_lo = well.aquifer.total_spring_discharge();
    well.set_well(28.0).unwrap();
    assert!(well.aquifer.total_spring_discharge() < q_spring_lo);
    assert!(well.set_well(500.0).is_err());

    // 3. Karst advancing triggers breakthrough > 1000x.
    let mut karst = GroundwaterView::new(PresetKind::Karst).unwrap();
    karst.advance_years(8_500.0).unwrap();
    assert!(karst.karst.flow_gain() >= 1000.0);
    assert!(karst.advance_years(-10.0).is_err());

    // 4. Chamber matching cave P_CO2 to soil P_CO2 stops speleothem growth.
    let mut chamber = GroundwaterView::new(PresetKind::Chamber).unwrap();
    let before_h = chamber.speleothems[2].stalagmite_height_m();
    chamber.set_pco2(0.01, 0.01).unwrap();
    chamber.advance_years(2_000.0).unwrap();
    let after_h = chamber.speleothems[2].stalagmite_height_m();
    assert!((after_h - before_h).abs() <= 1.0e-12);
}

/// C-ABI lifecycle, buffer pointer exports, error handling on null/invalid
/// arguments, and deterministic fingerprints across two independent handles.
#[test]
fn c_abi_lifecycle_errors_and_determinism() {
    assert_eq!(groundwater_abi_version(), ABI_VERSION);
    assert_eq!(groundwater_new(999), 0);
    assert!(last_error_string().contains("unknown groundwater preset"));

    assert_eq!(groundwater_set_rain(0, 500.0), -1);
    assert!(last_error_string().contains("null"));
    assert_eq!(groundwater_set_well(0, 5.0), -1);
    assert_eq!(groundwater_set_pco2(0, 0.02, 0.0005), -1);
    assert_eq!(groundwater_advance(0, 100.0), -1);
    assert_eq!(groundwater_orbit(0, 0.1, 0.1), -1);
    assert_eq!(groundwater_zoom(0, 1.1), -1);
    assert_eq!(groundwater_encode(0, 320, 240), -1);
    assert_eq!(groundwater_mesh_count(0), -1);
    assert_eq!(groundwater_texture_count(0), -1);
    assert_eq!(groundwater_readouts(0), -1);

    let h1 = groundwater_new(2);
    let h2 = groundwater_new(2);
    assert_ne!(h1, 0);
    assert_ne!(h2, 0);

    assert_eq!(groundwater_advance(h1, 500.0), 0);
    assert_eq!(groundwater_advance(h2, 500.0), 0);
    assert_eq!(groundwater_fingerprint(h1), groundwater_fingerprint(h2));

    assert_eq!(groundwater_orbit(h1, 0.15, -0.05), 0);
    assert_eq!(groundwater_zoom(h1, 0.92), 0);
    assert!(groundwater_mesh_version(h1) >= 2);
    assert_eq!(groundwater_mesh_count(h1), 4);
    assert!(!groundwater_mesh_vertices_ptr(h1, 0).is_null());
    assert!(groundwater_mesh_vertices_len(h1, 0) > 0);
    assert!(!groundwater_mesh_surface_ptr(h1, 0).is_null());
    assert!(groundwater_mesh_surface_len(h1, 0) > 0);
    assert!(!groundwater_mesh_indices_ptr(h1, 0).is_null());
    assert!(groundwater_mesh_indices_len(h1, 0) > 0);

    assert_eq!(groundwater_texture_count(h1), 3);
    assert_eq!(groundwater_texture_width(h1, 0), TEX_SIZE);
    assert_eq!(groundwater_texture_height(h1, 0), TEX_SIZE);
    assert_eq!(groundwater_texture_srgb(h1, 0), 1);
    assert!(!groundwater_texture_pixels_ptr(h1, 0).is_null());
    assert_eq!(
        groundwater_texture_pixels_len(h1, 0),
        (TEX_SIZE * TEX_SIZE * 4) as usize
    );

    assert!(groundwater_encode(h1, 400, 300) > 0);
    assert!(!groundwater_commands_ptr(h1).is_null());
    assert!(groundwater_section_len(h1) > 0);
    assert!(!groundwater_section_ptr(h1).is_null());
    assert!(groundwater_readouts(h1) > 0);
    assert!(!groundwater_text_ptr(h1).is_null());

    groundwater_free(h1);
    groundwater_free(h2);
    groundwater_free(0);
}
