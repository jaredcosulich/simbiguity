//! Unit tests for `simbiguity-avalanche-wasm`: C-ABI lifecycle, error
//! handling, all four presets, 3D ray-picking, berm protection of valley
//! chalets, and bit-exact determinism.

use std::slice;

use simbiguity_math::Vec3;

use crate::presets::PresetKind;
use crate::{
    avalanche_abi_version, avalanche_click, avalanche_commands_ptr, avalanche_encode,
    avalanche_fingerprint, avalanche_free, avalanche_last_error_len, avalanche_last_error_ptr,
    avalanche_mesh_count, avalanche_mesh_indices_len, avalanche_mesh_indices_ptr,
    avalanche_mesh_surface_len, avalanche_mesh_surface_ptr, avalanche_mesh_version,
    avalanche_mesh_vertices_len, avalanche_mesh_vertices_ptr, avalanche_new, avalanche_new_custom,
    avalanche_orbit, avalanche_place_berm, avalanche_readouts, avalanche_set_camera,
    avalanche_set_params, avalanche_step, avalanche_text_ptr, avalanche_texture_count,
    avalanche_texture_height, avalanche_texture_pixels_len, avalanche_texture_pixels_ptr,
    avalanche_texture_srgb, avalanche_texture_width, avalanche_trigger_slab, avalanche_zoom,
    AvalancheView, ABI_VERSION,
};

fn last_error_string() -> std::string::String {
    let ptr = avalanche_last_error_ptr();
    let len = avalanche_last_error_len();
    if ptr.is_null() || len == 0 {
        return std::string::String::new();
    }
    // SAFETY: `avalanche_last_error_ptr/len` point into the thread-local UTF-8 error buffer.
    let bytes = unsafe { slice::from_raw_parts(ptr, len) };
    std::string::String::from_utf8_lossy(bytes).into_owned()
}

/// C-ABI rejects invalid preset codes and null handles cleanly, reporting UTF-8
/// error messages without panicking.
#[test]
fn abi_rejects_invalid_preset_and_null_handles() {
    assert_eq!(avalanche_abi_version(), ABI_VERSION);
    assert_eq!(avalanche_new(99), 0);
    assert!(last_error_string().contains("unknown avalanche preset"));
    assert_eq!(avalanche_new_custom(99, 2.0, 1.0), 0);
    assert!(last_error_string().contains("unknown avalanche preset"));

    assert_eq!(avalanche_step(0, 0.1), -1);
    assert!(last_error_string().contains("null"));
    assert_eq!(avalanche_set_params(0, 0.2, 1500.0, 2.5, 1), -1);
    assert_eq!(avalanche_trigger_slab(0, 100.0, 256.0), -1);
    assert_eq!(avalanche_place_berm(0, 310.0, 256.0), -1);
    assert_eq!(avalanche_click(0, 320.0, 240.0, 640.0, 480.0, 0), -1);
    assert_eq!(avalanche_orbit(0, 0.1, 0.1), -1);
    assert_eq!(avalanche_zoom(0, 1.1), -1);
    assert_eq!(avalanche_set_camera(0, 0.5, 0.4, 18.0), -1);
    assert_eq!(avalanche_mesh_version(0), 0);
    assert_eq!(avalanche_fingerprint(0), 0);
    assert_eq!(avalanche_mesh_count(0), -1);
    assert!(avalanche_mesh_vertices_ptr(0, 0).is_null());
    assert_eq!(avalanche_mesh_vertices_len(0, 0), 0);
    assert!(avalanche_mesh_surface_ptr(0, 0).is_null());
    assert_eq!(avalanche_mesh_surface_len(0, 0), 0);
    assert!(avalanche_mesh_indices_ptr(0, 0).is_null());
    assert_eq!(avalanche_mesh_indices_len(0, 0), 0);
    assert_eq!(avalanche_texture_count(0), -1);
    assert_eq!(avalanche_texture_width(0, 0), 0);
    assert_eq!(avalanche_texture_height(0, 0), 0);
    assert_eq!(avalanche_texture_srgb(0, 0), -1);
    assert!(avalanche_texture_pixels_ptr(0, 0).is_null());
    assert_eq!(avalanche_texture_pixels_len(0, 0), 0);
    assert_eq!(avalanche_encode(0, 320, 240), -1);
    assert!(avalanche_commands_ptr(0).is_null());
    assert_eq!(avalanche_readouts(0), -1);
    assert!(avalanche_text_ptr(0).is_null());
    avalanche_free(0);
}

/// Every preset (`0..=3`) constructs meshes, textures, draw commands, JSON
/// readouts, supports stepping/controls/ray-pick clicks/camera, and matches
/// bit-exact fingerprints across independent instances.
#[test]
fn all_presets_round_trip_through_c_abi() {
    for code in 0..=3u32 {
        let h1 = avalanche_new_custom(code, 2.6, 1.0);
        let h2 = avalanche_new_custom(code, 2.6, 1.0);
        assert_ne!(h1, 0);
        assert_ne!(h2, 0);
        assert_eq!(avalanche_fingerprint(h1), avalanche_fingerprint(h2));

        let mesh_count = avalanche_mesh_count(h1);
        assert_eq!(
            mesh_count, 4,
            "preset {code} should have 4 meshes (clipmap center, clipmap ring, powder, chalets)"
        );
        for id in 0..(mesh_count as u32) {
            assert!(!avalanche_mesh_vertices_ptr(h1, id).is_null());
            assert!(avalanche_mesh_vertices_len(h1, id) > 0);
            assert!(!avalanche_mesh_indices_ptr(h1, id).is_null());
            assert!(avalanche_mesh_indices_len(h1, id) > 0);
            if id >= 2 {
                assert!(!avalanche_mesh_surface_ptr(h1, id).is_null());
                assert!(avalanche_mesh_surface_len(h1, id) > 0);
            }
        }

        let tex_count = avalanche_texture_count(h1);
        assert_eq!(
            tex_count, 6,
            "preset {code} should have 6 textures (3 terrain atlas + terrain, powder, chalet)"
        );
        for id in 0..(tex_count as u32) {
            assert!(avalanche_texture_width(h1, id) > 0);
            assert!(avalanche_texture_height(h1, id) > 0);
            let expected_srgb = if id == 1 || id == 2 { 0 } else { 1 };
            assert_eq!(avalanche_texture_srgb(h1, id), expected_srgb);
            assert!(!avalanche_texture_pixels_ptr(h1, id).is_null());
            assert!(avalanche_texture_pixels_len(h1, id) > 0);
        }

        let v0 = avalanche_mesh_version(h1);
        assert_eq!(avalanche_step(h1, 0.4), 0);
        assert_eq!(avalanche_step(h2, 0.4), 0);
        assert_eq!(avalanche_fingerprint(h1), avalanche_fingerprint(h2));
        assert!(avalanche_mesh_version(h1) > v0);

        assert_eq!(avalanche_set_params(h1, 0.20, 1600.0, 2.8, 1), 0);
        assert_eq!(avalanche_trigger_slab(h1, 96.0, 256.0), 0);
        assert_eq!(avalanche_place_berm(h1, 315.0, 256.0), 0);
        // Center viewport ray hits the alpine terrain cleanly.
        let hit = avalanche_click(h1, 320.0, 240.0, 640.0, 480.0, 0);
        assert_eq!(
            hit, 1,
            "center click should intersect terrain for preset {code}"
        );
        assert_eq!(avalanche_orbit(h1, 0.1, -0.05), 0);
        assert_eq!(avalanche_zoom(h1, 0.92), 0);
        assert_eq!(avalanche_set_camera(h1, 0.72, 0.40, 19.0), 0);

        let words = avalanche_encode(h1, 640, 480);
        assert!(words > 0);
        assert!(!avalanche_commands_ptr(h1).is_null());

        let rlen = avalanche_readouts(h1);
        assert!(rlen > 0);
        let rptr = avalanche_text_ptr(h1);
        assert!(!rptr.is_null());
        // SAFETY: `rptr` points into `AvalancheView::text` of length `rlen`.
        let json = unsafe { std::str::from_utf8(slice::from_raw_parts(rptr, rlen as usize)) }
            .expect("valid utf8 json");
        assert!(json.contains("\"preset\":"));
        assert!(json.contains("\"profile\":"));
        assert!(json.contains("\"chaletsHit\":"));

        avalanche_free(h1);
        avalanche_free(h2);
    }
}

/// Village deflection berm splits the oncoming avalanche cleanly around the 5
/// valley chalets, and non-positive steps leave view state untouched.
#[test]
fn berm_protects_chalets_and_noop_step_is_idempotent() {
    let mut berm_view = AvalancheView::new(PresetKind::Berm).expect("berm view");
    assert_eq!(berm_view.berm_count, 1);
    assert!(berm_view.camera.eye().distance(Vec3::ZERO) > 1.0);

    let fp = berm_view.fingerprint();
    berm_view.step_seconds(0.0);
    berm_view.step_seconds(f64::NAN);
    assert_eq!(berm_view.fingerprint(), fp);

    let rlen = berm_view.text_len();
    // SAFETY: `text_ptr` points to UTF-8 JSON of length `rlen`.
    let json = unsafe {
        std::str::from_utf8(slice::from_raw_parts(berm_view.text_ptr(), rlen))
            .expect("utf8 readouts")
    };
    assert!(
        json.contains("\"chaletsHit\":0"),
        "expected deflection berm to keep all 5 chalets safe, got: {json}"
    );

    // Dry preset generates active volumetric powder cloud.
    let dry_view = AvalancheView::new(PresetKind::Dry).expect("dry view");
    assert!(
        !dry_view.scene.medium.volumes.is_empty(),
        "expected dry-snow preset to populate volumetric powder DensityVolume"
    );

    // PresetKind metadata accessors match expected rheology ordering and warmup durations.
    assert_eq!(PresetKind::from_code(0), Some(PresetKind::Dry));
    assert_eq!(PresetKind::from_code(99), None);
    assert_eq!(PresetKind::Dry.slug(), "dry");
    assert_eq!(PresetKind::Wet.slug(), "wet");
    assert_eq!(PresetKind::Berm.slug(), "berm");
    assert_eq!(PresetKind::Rock.slug(), "rock");
    assert!(PresetKind::Dry.default_slab_depth() < PresetKind::Rock.default_slab_depth());
    assert!(PresetKind::Dry.default_warmup_s() < PresetKind::Wet.default_warmup_s());
    assert!(PresetKind::Berm.default_warmup_s() > 10.0);
    assert!(PresetKind::Rock.default_warmup_s() > 10.0);
    assert!(PresetKind::Dry.default_params().mu < PresetKind::Wet.default_params().mu);
}
