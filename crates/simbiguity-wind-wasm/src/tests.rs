//! Native unit tests for the `simbiguity-wind-wasm` C-ABI bridge and presets.

use crate::*;

/// Verifies all four showcase presets build cleanly, encode non-empty draw
/// commands, produce valid JSON readouts with vertical profiles, and pack
/// wind-field textures.
#[test]
fn all_four_presets_build_encode_and_report_readouts() {
    assert_eq!(wind_abi_version(), 1);
    for code in 0..=3 {
        let h = wind_new(code);
        assert_ne!(h, 0, "scene code {code} should construct");
        assert!(wind_mesh_count(h) >= 4);
        assert!(wind_texture_count(h) >= 1);

        let words = wind_encode(h, 640, 480);
        assert!(words > 10, "scene {code} encoded {words} words");
        assert!(!wind_commands_ptr(h).is_null());

        let len = wind_readouts(h);
        assert!(len > 50, "scene {code} readouts len = {len}");
        let json = unsafe {
            let slice = core::slice::from_raw_parts(wind_text_ptr(h), len as usize);
            core::str::from_utf8(slice).expect("valid utf-8 JSON")
        };
        assert!(json.contains("\"profile_z\":["));
        assert!(json.contains("\"profile_center\":["));
        assert!(json.contains("\"profile_log_law\":["));

        let packed_len = wind_pack_field_texture(h, 10.0);
        assert_eq!(packed_len as u32, WIND_TEX_SIZE * WIND_TEX_SIZE * 4);
        assert!(!wind_packed_field_ptr(h).is_null());

        wind_free(h);
    }
}

/// Confirms ridge preset exhibits crest speed-up and sheltered lee while forest
/// preset drops wind sharply inside the canopy edge.
#[test]
fn ridge_speed_up_and_forest_edge_slowdown_in_bridge() {
    let mut ridge = WindView::new(SceneKind::WindOverRidge).expect("ridge scene");
    assert!(ridge.wind_field.max_divergence() <= 1e-6);
    assert!(ridge.grass_blade_count() > 100);
    let ridge_json = ridge.write_readouts().to_string();
    assert!(
        ridge_json.contains("\"scene\":\"ridge\""),
        "got {ridge_json}"
    );
    // Extract speed_up_pct > 15% over the ridge crest.
    let key = "\"speed_up_pct\":";
    let start = ridge_json.find(key).expect("speed_up_pct present") + key.len();
    let end = ridge_json[start..].find(',').expect("comma") + start;
    let speed_up: f64 = ridge_json[start..end].parse().expect("float");
    assert!(
        speed_up > 15.0,
        "ridge preset should show clear crest speed-up, got {speed_up:.1}%"
    );

    let mut forest = WindView::new(SceneKind::ForestEdge).expect("forest scene");
    let forest_json = forest.write_readouts().to_string();
    let lee_key = "\"lee_ratio\":";
    let lstart = forest_json.find(lee_key).expect("lee_ratio present") + lee_key.len();
    let lend = forest_json[lstart..].find(',').expect("comma") + lstart;
    let ratio: f64 = forest_json[lstart..lend].parse().expect("float");
    assert!(
        ratio < 0.70,
        "forest preset downwind ratio should drop sharply, got {ratio:.2}"
    );
}

/// Verifies interactive wind speed, direction, roughness, orbit, zoom, advance,
/// and invalid-handle error paths through the C ABI.
#[test]
fn c_abi_controls_and_error_handling() {
    // Invalid scene code sets last error and returns 0.
    assert_eq!(wind_new(99), 0);
    assert!(wind_last_error_len() > 0);
    assert_eq!(wind_advance(0, 0.1), -1);

    let h = wind_new(1); // GustyAfternoon
    assert_ne!(h, 0);
    let v0 = wind_mesh_version(h);
    assert_eq!(wind_set_wind(h, 14.0, 225.0), 0);
    assert!(wind_mesh_version(h) > v0);
    assert_eq!(wind_set_roughness(h, 0.25), 0);
    assert_eq!(wind_orbit(h, 0.2, -0.1), 0);
    assert_eq!(wind_zoom(h, 0.9), 0);
    assert_eq!(wind_advance(h, 0.5), 0);

    // Invalid parameters return -1 and record error text.
    assert_eq!(wind_set_wind(h, f64::NAN, 270.0), -1);
    assert!(wind_last_error_len() > 0);
    assert_eq!(wind_set_roughness(h, -1.0), -1);
    assert!(wind_last_error_len() > 0);

    wind_free(h);

    // `wind_new_with` constructs valid scenes and rejects bad codes or parameters.
    assert_eq!(wind_new_with(99, 10.0, 270.0, 0.03), 0);
    assert!(wind_last_error_len() > 0);
    assert_eq!(wind_new_with(2, f64::NAN, 270.0, 0.03), 0);
    assert!(wind_last_error_len() > 0);
    assert_eq!(wind_new_with(2, 10.0, 270.0, 0.0), 0);
    assert!(wind_last_error_len() > 0);
    let hc = wind_new_with(2, 15.0, 225.0, 0.12);
    assert_ne!(hc, 0);
    assert!(wind_encode(hc, 320, 240) > 10);
    wind_free(hc);
}

/// Matches `GOLDEN_RIDGE_FINGERPRINT` in `site/integration/wind-wasm.test.js`.
pub const GOLDEN_RIDGE_FINGERPRINT: u64 = 4_288_617_992_353_376_105;

/// Checks native fingerprint determinism for the Ridge preset after stepping 1.0 s
/// (matched bit-for-bit by `site/integration/wind-wasm.test.js`).
#[test]
fn ridge_fingerprint_is_bit_deterministic() {
    let h1 = wind_new(2);
    let h2 = wind_new(2);
    assert_eq!(wind_advance(h1, 1.0), 0);
    assert_eq!(wind_advance(h2, 1.0), 0);
    let fp1 = wind_fingerprint(h1);
    let fp2 = wind_fingerprint(h2);
    assert_eq!(fp1, GOLDEN_RIDGE_FINGERPRINT);
    assert_eq!(fp1, fp2);
    wind_free(h1);
    wind_free(h2);
}

/// Verifies every showcase preset exposes finite, physically ordered default
/// speed, direction, roughness length, and turbulence scale values.
#[test]
fn preset_defaults_are_physically_valid() {
    let presets = [
        SceneKind::CalmMorning,
        SceneKind::GustyAfternoon,
        SceneKind::WindOverRidge,
        SceneKind::ForestEdge,
    ];
    for p in presets {
        assert!(p.default_speed_m_s() > 0.0);
        assert!((0.0..360.0).contains(&p.default_from_deg()));
        assert!(p.default_roughness_m() > 0.0);
        assert!(p.default_turbulence_scale() > 0.0);
        assert!(!p.slug().is_empty());
        assert_ne!(p.seed(), 0);
    }
    assert!(
        SceneKind::CalmMorning.default_speed_m_s() < SceneKind::WindOverRidge.default_speed_m_s()
    );
    assert!(
        SceneKind::GustyAfternoon.default_turbulence_scale()
            > SceneKind::CalmMorning.default_turbulence_scale()
    );
    assert!(
        SceneKind::ForestEdge.default_roughness_m() > SceneKind::CalmMorning.default_roughness_m()
    );
}
