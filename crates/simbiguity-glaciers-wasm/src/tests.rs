//! Unit tests for `simbiguity-glaciers-wasm`: presets, V-to-U carving,
//! warming-century retreat history, JSON readouts, textures, meshes, and
//! deterministic C-ABI exports.

use crate::{
    glaciers_abi_version, glaciers_advance, glaciers_commands_ptr, glaciers_encode,
    glaciers_fingerprint, glaciers_free, glaciers_last_error_len, glaciers_last_error_ptr,
    glaciers_mesh_count, glaciers_mesh_indices_len, glaciers_mesh_version,
    glaciers_mesh_vertices_len, glaciers_new, glaciers_orbit, glaciers_readouts,
    glaciers_set_climate, glaciers_set_hide_ice, glaciers_text_ptr, glaciers_texture_count,
    glaciers_texture_height, glaciers_texture_pixels_len, glaciers_texture_srgb,
    glaciers_texture_width, glaciers_zoom, GlacierView, SceneKind, ABI_VERSION, GLACIER_TEX_SIZE,
};

/// All three presets construct cleanly with non-empty glacier ice, meshes,
/// upsampled sRGB textures, valid encoded command buffers, and JSON readouts.
#[test]
fn all_three_presets_construct_and_encode() {
    for kind in [SceneKind::Grow, SceneKind::Retreat, SceneKind::Carve] {
        let mut view = GlacierView::new(kind).expect("preset builds");
        assert!(
            view.glacier.max_thickness() > 20.0,
            "{kind:?} should have visible ice"
        );
        assert!(
            view.scene.terrain.is_some(),
            "{kind:?} should attach layered clipmap terrain"
        );
        assert!(
            view.scene.atmosphere.is_some(),
            "{kind:?} should attach physical outdoor atmosphere"
        );
        assert_eq!(view.scene.meshes.len(), 2);
        assert_eq!(view.scene.textures.len(), 4);
        assert_eq!(view.scene.textures[3].width, GLACIER_TEX_SIZE);
        assert!(view.scene.textures[3].srgb);

        let words = view.encode(640, 480);
        assert!(words > 10, "{kind:?} command buffer should not be empty");
        assert!(view.text_len() > 100);
        let json = std::str::from_utf8(unsafe {
            std::slice::from_raw_parts(view.text_ptr(), view.text_len())
        })
        .expect("utf8 readouts");
        assert!(json.contains(kind.slug()));
    }
}

/// Retreat preset records dated historical terminus markers that move strictly
/// up-valley across the warming century; Carve preset widens and deepens the
/// sharp V-gorge into a carved U-trough.
#[test]
fn retreat_history_and_carve_trough_invariants() {
    let retreat = GlacierView::new(SceneKind::Retreat).expect("retreat builds");
    assert!(
        retreat.history.len() >= 5,
        "expected >= 5 terminus history snapshots, got {}",
        retreat.history.len()
    );
    let first = retreat.history.first().expect("first");
    let last = retreat.history.last().expect("last");
    assert!(
        last.bed_elevation_m > first.bed_elevation_m && last.x_m < first.x_m,
        "expected retreat up-valley: first={first:?}, last={last:?}"
    );

    let mut carve = GlacierView::new(SceneKind::Carve).expect("carve builds");
    let max_cut_before: f64 = carve
        .initial_bed
        .iter()
        .zip(carve.glacier.bed().iter())
        .map(|(b0, b)| b0 - b)
        .fold(0.0, f64::max);
    assert!(
        max_cut_before > 30.0,
        "carve preset should visibly carve the V-gorge (> 30 m), got {max_cut_before:.1} m"
    );

    let v_before = carve.mesh_version();
    carve.set_hide_ice(true);
    assert!(carve.hide_ice);
    assert!(carve.mesh_version() > v_before);
    carve.advance_years(10.0);
    let max_cut_after: f64 = carve
        .initial_bed
        .iter()
        .zip(carve.glacier.bed().iter())
        .map(|(b0, b)| b0 - b)
        .fold(0.0, f64::max);
    assert!(max_cut_after >= max_cut_before);
}

/// Flat C-ABI exports (`glaciers_*`) validate handles/codes, report errors,
/// advance deterministically, and expose matching fingerprints across runs.
#[test]
fn c_abi_lifecycle_errors_and_determinism() {
    assert_eq!(glaciers_abi_version(), ABI_VERSION);
    assert_eq!(glaciers_new(99), 0);
    assert!(glaciers_last_error_len() > 0);
    assert!(!glaciers_last_error_ptr().is_null());
    assert_eq!(glaciers_advance(0, 5.0), -1);

    let h1 = glaciers_new(0);
    let h2 = glaciers_new(0);
    assert_ne!(h1, 0);
    assert_ne!(h2, 0);
    assert_eq!(glaciers_fingerprint(h1), glaciers_fingerprint(h2));

    assert_eq!(glaciers_mesh_count(h1), 2);
    assert!(glaciers_mesh_vertices_len(h1, 0) > 0);
    assert!(glaciers_mesh_indices_len(h1, 0) > 0);
    assert_eq!(glaciers_texture_count(h1), 4);
    assert_eq!(glaciers_texture_width(h1, 3), GLACIER_TEX_SIZE);
    assert_eq!(glaciers_texture_height(h1, 3), GLACIER_TEX_SIZE);
    assert_eq!(glaciers_texture_srgb(h1, 3), 1);
    assert_eq!(
        glaciers_texture_pixels_len(h1, 3),
        (GLACIER_TEX_SIZE * GLACIER_TEX_SIZE * 4) as usize
    );

    let mv0 = glaciers_mesh_version(h1);
    assert_eq!(glaciers_set_climate(h1, 2750.0, 0.007, 0.5), 0);
    assert_eq!(glaciers_set_climate(h2, 2750.0, 0.007, 0.5), 0);
    assert_eq!(glaciers_set_climate(h1, f64::NAN, 0.007, 0.0), -1);
    assert!(glaciers_mesh_version(h1) > mv0);

    assert_eq!(glaciers_advance(h1, 10.0), 0);
    assert_eq!(glaciers_advance(h2, 10.0), 0);
    assert_eq!(glaciers_fingerprint(h1), glaciers_fingerprint(h2));

    assert_eq!(glaciers_set_hide_ice(h1, 1), 0);
    assert_eq!(glaciers_orbit(h1, 0.1, -0.05), 0);
    assert_eq!(glaciers_zoom(h1, 0.9), 0);
    assert!(glaciers_encode(h1, 320, 240) > 0);
    assert!(!glaciers_commands_ptr(h1).is_null());
    assert!(glaciers_readouts(h1) > 0);
    assert!(!glaciers_text_ptr(h1).is_null());

    glaciers_free(h1);
    glaciers_free(h2);
}

/// `SceneKind` default climate helpers (`default_ela`, `default_gradient`,
/// `default_warming`) return physically bounded values and
/// `GlacierView::set_climate_params` updates the glacier and bumps mesh version.
#[test]
fn scene_kind_defaults_and_set_climate_params() {
    for kind in [SceneKind::Grow, SceneKind::Retreat, SceneKind::Carve] {
        assert!(kind.default_ela() > 2500.0 && kind.default_ela() < 3000.0);
        assert!(kind.default_gradient() > 0.004 && kind.default_gradient() < 0.01);
        assert!(kind.default_warming().is_finite());
    }
    assert!(SceneKind::Retreat.default_warming() > 2.0);

    let mut view = GlacierView::new(SceneKind::Grow).expect("grow builds");
    let v0 = view.mesh_version();
    view.set_climate_params(2950.0, 0.0075, 1.5)
        .expect("climate updates");
    assert!(view.mesh_version() > v0);
    assert!((view.glacier.params().balance.ela_m - 2950.0).abs() < 1e-9);
    assert!(view.set_climate_params(f64::NAN, 0.006, 0.0).is_err());
}
