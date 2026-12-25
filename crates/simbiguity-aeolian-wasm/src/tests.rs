//! Native unit tests for the `simbiguity-aeolian-wasm` C-ABI bridge, presets,
//! geometry builders, readouts, and bit-exact determinism fingerprint.

use crate::presets::{
    build_preset_field, preset_camera, wind_dir_from_deg, world_to_render, MaterialKind, SceneKind,
};
use crate::*;
use simbiguity_math::Vec3;

/// Verifies all four showcase presets construct cleanly via the C ABI, expose
/// non-empty meshes and sRGB textures, encode valid draw commands, and emit
/// complete JSON readouts including the Bagnold flux curve.
#[test]
fn all_four_presets_build_encode_and_report_readouts() {
    assert_eq!(aeolian_abi_version(), 1);
    for code in 0..=3 {
        let h = aeolian_new(code);
        assert_ne!(h, 0, "scene code {code} should construct");
        // Meshes 0..=1 are layered clipmap rings, mesh 2 is saltation ribbons, mesh 3 is optional snow fence.
        let mesh_count = aeolian_mesh_count(h);
        if code == 2 {
            assert_eq!(
                mesh_count, 4,
                "snowfence scene should include clipmap (2), ribbon, and fence meshes"
            );
            assert_eq!(aeolian_texture_count(h), 5);
        } else {
            assert_eq!(mesh_count, 3);
            assert_eq!(aeolian_texture_count(h), 4);
        }
        // Textures 0..=2 are the 4x2 layered terrain atlas; index 3 is the dune shadow texture.
        assert_eq!(aeolian_texture_width(h, 3), DUNE_TEX_SIZE);
        assert_eq!(aeolian_texture_height(h, 3), DUNE_TEX_SIZE);
        assert_eq!(aeolian_texture_srgb(h, 3), 1);
        assert!(!aeolian_texture_pixels_ptr(h, 3).is_null());
        assert_eq!(
            aeolian_texture_pixels_len(h, 3) as u32,
            DUNE_TEX_SIZE * DUNE_TEX_SIZE * 4
        );

        // Clipmap center mesh (id 0) has vertices and indices; SnowFence fence mesh (id 3) has surface too.
        assert!(!aeolian_mesh_vertices_ptr(h, 0).is_null());
        assert!(aeolian_mesh_vertices_len(h, 0) > 0);
        assert!(!aeolian_mesh_indices_ptr(h, 0).is_null());
        assert!(aeolian_mesh_indices_len(h, 0) > 0);
        if code == 2 {
            assert!(!aeolian_mesh_vertices_ptr(h, 3).is_null());
            assert!(aeolian_mesh_vertices_len(h, 3) > 0);
            assert!(!aeolian_mesh_indices_ptr(h, 3).is_null());
            assert!(aeolian_mesh_indices_len(h, 3) > 0);
            assert!(!aeolian_mesh_surface_ptr(h, 3).is_null());
            assert!(aeolian_mesh_surface_len(h, 3) > 0);
        }

        let words = aeolian_encode(h, 640, 480);
        assert!(words > 10, "scene {code} encoded {words} words");
        assert!(!aeolian_commands_ptr(h).is_null());

        let len = aeolian_readouts(h);
        assert!(len > 100, "scene {code} readouts len = {len}");
        let json = unsafe {
            let slice = core::slice::from_raw_parts(aeolian_text_ptr(h), len as usize);
            core::str::from_utf8(slice).expect("valid utf-8 JSON")
        };
        assert!(json.contains("\"curve_u\":["));
        assert!(json.contains("\"curve_q_active\":["));
        assert!(json.contains("\"curve_q_sand\":["));
        assert!(json.contains("\"curve_q_snow\":["));

        aeolian_free(h);
    }
}

/// Verifies `BelowThreshold` renders zero saltation ribbons and stays bit-exact
/// across advances, while `SnowFence` piles a deeper snow drift in its lee.
#[test]
fn below_threshold_is_static_and_snow_fence_accumulates_lee_drift() {
    let mut below = AeolianView::new(SceneKind::BelowThreshold).expect("below threshold");
    let fp0 = below.fingerprint();
    // Ribbon mesh (id 2, after 2 clipmap meshes) is empty below threshold.
    assert!(below.scene.terrain.is_some());
    assert!(below.scene.meshes[2].indices.is_empty());
    let before_depths = below.field.sand_depths().to_vec();
    below.advance_hours(12.0);
    assert_eq!(below.field.sand_depths(), before_depths.as_slice());
    // Elapsed time advances, so fingerprint updates, while heights stay identical.
    assert_ne!(below.fingerprint(), fp0);

    let snow = AeolianView::new(SceneKind::SnowFence).expect("snow fence");
    assert_eq!(snow.material_kind, MaterialKind::FreshSnow);
    assert_eq!(snow.scene.meshes.len(), 4);
    let lee_peak = (23..32)
        .map(|ix| snow.field.sand_depth_at(ix as f64 + 0.5, 32.5))
        .fold(0.0_f64, f64::max);
    let upwind = snow.field.sand_depth_at(10.5, 32.5);
    assert!(
        lee_peak > upwind,
        "snow fence lee peak ({lee_peak:.2}) should exceed upwind ({upwind:.2})"
    );
}

/// Verifies every C-ABI control (`advance`, `set_wind`, `flip_wind`,
/// `set_material`, `orbit`, `zoom`) and error handling on invalid handles/codes.
#[test]
fn c_abi_controls_and_error_handling() {
    assert_eq!(aeolian_new(99), 0);
    assert!(aeolian_last_error_len() > 0);
    assert!(!aeolian_last_error_ptr().is_null());

    // Null handle errors.
    assert_eq!(aeolian_advance(0, 6.0), -1);
    assert_eq!(aeolian_set_wind(0, 0.4, 270.0), -1);
    assert_eq!(aeolian_flip_wind(0), -1);
    assert_eq!(aeolian_set_material(0, 0), -1);
    assert_eq!(aeolian_orbit(0, 0.1, 0.1), -1);
    assert_eq!(aeolian_zoom(0, 0.9), -1);
    assert_eq!(aeolian_mesh_count(0), -1);
    assert_eq!(aeolian_texture_count(0), -1);
    assert_eq!(aeolian_texture_srgb(0, 0), -1);
    assert_eq!(aeolian_encode(0, 320, 240), -1);
    assert_eq!(aeolian_readouts(0), -1);
    assert_eq!(aeolian_mesh_version(0), 0);
    assert_eq!(aeolian_fingerprint(0), 0);

    let h = aeolian_new(0);
    assert_ne!(h, 0);
    let v0 = aeolian_mesh_version(h);
    assert_eq!(aeolian_advance(h, 6.0), 0);
    assert!(aeolian_mesh_version(h) > v0);

    let v1 = aeolian_mesh_version(h);
    assert_eq!(aeolian_set_wind(h, 0.52, 180.0), 0);
    assert!(aeolian_mesh_version(h) > v1);

    assert_eq!(aeolian_flip_wind(h), 0);
    assert_eq!(aeolian_set_material(h, 2), 0);
    assert_eq!(aeolian_set_material(h, 3), 0);
    assert_eq!(aeolian_set_material(h, 1), 0);
    assert_eq!(aeolian_set_material(h, 0), 0);
    assert_eq!(aeolian_orbit(h, 0.15, -0.05), 0);
    assert_eq!(aeolian_zoom(h, 0.9), 0);

    // Invalid material code and NaN wind return -1 and record error text.
    assert_eq!(aeolian_set_material(h, 42), -1);
    assert!(aeolian_last_error_len() > 0);
    assert_eq!(aeolian_set_wind(h, f64::NAN, 270.0), -1);
    assert!(aeolian_last_error_len() > 0);

    // Out-of-bounds texture index returns -1 for srgb.
    assert_eq!(aeolian_texture_srgb(h, 99), -1);

    aeolian_free(h);
    aeolian_free(0);
}

/// Verifies preset helper functions (`wind_dir_from_deg`, `world_to_render`,
/// `build_preset_field`, `preset_camera`, `SceneKind`, `MaterialKind`).
#[test]
fn presets_helpers_and_wind_bearing_mapping() {
    // 270 deg = from West -> blows toward +X.
    let w = wind_dir_from_deg(270.0);
    assert!((w.x - 1.0).abs() < 1e-12 && w.y.abs() < 1e-12);
    // 90 deg = from East -> blows toward -X.
    let e = wind_dir_from_deg(90.0);
    assert!((e.x + 1.0).abs() < 1e-12 && e.y.abs() < 1e-12);
    // 0 deg = from North -> blows toward +Z.
    let n = wind_dir_from_deg(0.0);
    assert!(n.x.abs() < 1e-12 && (n.y - 1.0).abs() < 1e-12);

    let center = world_to_render(Vec3::new(32.0, 0.0, 32.0));
    assert!(center.x.abs() < 1e-12 && center.y.abs() < 1e-12 && center.z.abs() < 1e-12);

    for code in 0..=3 {
        let kind = SceneKind::from_code(code).expect("valid scene code");
        assert!(!kind.slug().is_empty());
        assert!(kind.default_u_star() > 0.0);
        assert!((0.0..360.0).contains(&kind.default_from_deg()));
        assert_ne!(kind.seed(), 0);
        assert_eq!(kind.has_fence(), kind == SceneKind::SnowFence);
        let default_mat = kind.default_material_kind();
        assert_eq!(default_mat.is_snow(), kind == SceneKind::SnowFence);
        let cam = preset_camera(kind);
        assert!(cam.distance > 10.0);
        let mat = MaterialKind::from_code(code).expect("valid material code");
        assert!(!mat.slug().is_empty());
        assert!(!mat.label().is_empty());
        assert!(mat.roughness_z0_m() > 0.0);
        assert!(mat.to_grain_material().validate().is_ok());
    }
    assert!(SceneKind::from_code(4).is_none());
    assert!(MaterialKind::from_code(4).is_none());

    let (field, obstacles) =
        build_preset_field(SceneKind::WindReversal, MaterialKind::Sand, 0.50, 90.0)
            .expect("build reversal preset");
    assert_eq!(obstacles.len(), 64 * 64);
    assert!(field.total_volume_m3() > 0.0);
}

/// Checks native fingerprint determinism for the Barchans preset after stepping
/// 6 simulated hours (two independent instances produce identical fingerprints).
#[test]
fn barchans_fingerprint_is_bit_deterministic() {
    let h1 = aeolian_new(0);
    let h2 = aeolian_new(0);
    assert_eq!(aeolian_advance(h1, 6.0), 0);
    assert_eq!(aeolian_advance(h2, 6.0), 0);
    let fp1 = aeolian_fingerprint(h1);
    let fp2 = aeolian_fingerprint(h2);
    assert_ne!(fp1, 0);
    assert_eq!(fp1, fp2);
    aeolian_free(h1);
    aeolian_free(h2);
}
