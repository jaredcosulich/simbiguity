//! Acceptance and unit tests for the 3D storm lightning renderer and C ABI.

use simbiguity_lightning::box_counting_dimension_3d;
use simbiguity_render::LightSource;

use crate::geometry::valley_elevation;
use crate::lighting::{flash_envelope, plasma_core_color};
use crate::scene::{build_3d_bolt_geometry, build_3d_discharge, LightningRender};
use crate::scenes::{LightningScene, SceneKind};
use crate::{
    lightning_bolt_3d_segments, lightning_cloud_volume_len, lightning_cloud_volume_ptr,
    lightning_cloud_volume_size, lightning_commands_len, lightning_commands_ptr,
    lightning_fingerprint, lightning_fractal_dim_3d, lightning_fractal_r2_3d, lightning_mesh_count,
    lightning_mesh_indices_len, lightning_mesh_indices_ptr, lightning_mesh_surface_len,
    lightning_mesh_surface_ptr, lightning_mesh_version, lightning_mesh_vertices_len,
    lightning_mesh_vertices_ptr, lightning_new, lightning_orbit_camera, lightning_render_frame,
    lightning_set_flash_time, lightning_set_view_flags, lightning_texture_count,
    lightning_texture_height, lightning_texture_pixels_len, lightning_texture_pixels_ptr,
    lightning_texture_srgb, lightning_texture_version, lightning_texture_width, lightning_tick,
    lightning_zoom_camera,
};

/// Plan acceptance test (required: >= 20): 3D DBM leader produces a multi-segment branching tube mesh.
#[test]
fn lightning_3d_bolt_mesh_has_branches() {
    let ls = LightningScene::build(SceneKind::Storm, 2.0, 42, 18.0, 45.0, 1029.0)
        .expect("build storm scene");
    let render = LightningRender::build(&ls, false, false).expect("build 3D render");
    assert!(
        render.bolt_segment_count >= 20,
        "expected >= 20 3D bolt segments in LightningRender, got {}",
        render.bolt_segment_count
    );
    let d3 = build_3d_discharge(SceneKind::Storm, 2.0, 42, 18.0).expect("3D storm discharge");
    let geom = build_3d_bolt_geometry(&d3, SceneKind::Storm, 42);
    assert!(
        geom.segment_count >= 20,
        "expected >= 20 3D bolt segments, got {}",
        geom.segment_count
    );
    assert!(
        !geom.core.indices.is_empty(),
        "expected non-empty return-stroke core mesh"
    );
    assert!(
        !geom.branches.indices.is_empty(),
        "expected non-empty side-branch mesh"
    );
    assert!(
        !geom.halo.indices.is_empty(),
        "expected non-empty corona halo mesh"
    );
    assert!(geom.light_anchors.len() >= 3);
}

/// Plan acceptance test (required: >= 2): active return stroke injects dynamic point lights along the channel.
#[test]
fn lightning_flash_illuminates_storm_scene() {
    let ls = LightningScene::build(SceneKind::Storm, 2.0, 42, 18.0, 45.0, 1029.0)
        .expect("build storm scene");
    let mut render = LightningRender::build(&ls, false, false).expect("build 3D render");

    let point_lights = render
        .scene
        .lights
        .iter()
        .filter(|l| matches!(l, LightSource::Point { lumens, .. } if *lumens > 1000.0))
        .count();
    assert!(
        render.active_flash_lights >= 2 && point_lights >= 2,
        "expected >= 2 active flash point lights, got active={} point={}",
        render.active_flash_lights,
        point_lights
    );
    assert!(
        render.scene.clouds.is_some(),
        "storm scene should include volumetric thunderclouds"
    );

    // Direct apply_flash_lighting updates flash_intensity and active point lights.
    render.apply_flash_lighting(0.5);
    assert!((render.flash_intensity - 0.5).abs() < 1e-9);
    assert!(render.active_flash_lights >= 2);
    render.apply_flash_lighting(0.0);
    assert_eq!(render.active_flash_lights, 0);

    // After the flash decays completely, dynamic point lights extinguish.
    render.set_flash_time(2.0);
    assert!(render.flash_intensity < 0.01);
    assert_eq!(render.active_flash_lights, 0);
}

/// Plan acceptance test (target: 1.75 ± 0.35): 3D leader at eta = 2 exhibits realistic fractal dimension.
#[test]
fn lightning_3d_fractal_dimension_in_range() {
    let ls = LightningScene::build(SceneKind::Storm, 2.0, 42, 18.0, 45.0, 1029.0)
        .expect("build storm scene");
    let render = LightningRender::build(&ls, false, false).expect("build 3D render");
    assert!(
        (render.fractal_dim_3d - 1.75).abs() <= 0.35,
        "expected LightningRender 3D fractal dimension within 1.75 ± 0.35, got {:.3} (R²={:.3})",
        render.fractal_dim_3d,
        render.fractal_r2_3d
    );
    let d3 = build_3d_discharge(SceneKind::Storm, 2.0, 42, 18.0).expect("3D storm discharge");
    let cells = d3.discharge_cells_3d();
    let fit = box_counting_dimension_3d(&cells).expect("3D box-counting fractal fit");
    assert!(
        (fit.dimension - 1.75).abs() <= 0.35,
        "expected 3D fractal dimension within 1.75 ± 0.35, got {:.3} (R²={:.3})",
        fit.dimension,
        fit.r_squared
    );
}

/// Verifies plasma black-body colour has crisp linear-space blue-white channel ordering.
#[test]
fn plasma_core_color_is_blue_white_radiance() {
    let rgb = plasma_core_color();
    assert!(rgb[2] >= rgb[1] && rgb[1] >= rgb[0]);
    assert!(rgb[0] > 0.25 && rgb[2] <= 1.0);
}

/// Verifies flash_envelope handles invalid/negative inputs, fast rise, decay, and restrikes.
#[test]
fn flash_envelope_rises_decays_and_restrikes() {
    assert_eq!(flash_envelope(-0.1), 0.0);
    assert_eq!(flash_envelope(f64::NAN), 0.0);
    assert_eq!(flash_envelope(0.0), 0.0);
    let peak = flash_envelope(0.015);
    let trough = flash_envelope(0.14);
    let restrike = flash_envelope(0.19);
    let late = flash_envelope(2.0);
    assert!(peak > 0.80, "expected peak near 1.0, got {peak}");
    assert!(restrike > trough, "expected restrike bump at 0.19s");
    assert!(late < 0.001, "expected near-zero at 2.0s, got {late}");
}

/// Verifies valley_elevation keeps the village plateau flat and rises smoothly into surrounding hills.
#[test]
fn valley_elevation_is_flat_in_village_and_rises_at_hills() {
    assert!(valley_elevation(0.0, 0.0) < 0.1);
    assert!(valley_elevation(15.0, -10.0) < 0.5);
    assert!(valley_elevation(120.0, -120.0) > 20.0);
    assert!(valley_elevation(52.0, -8.0) > 3.5);
}

/// Verifies LightningRender builds all four presets, toggles overlays, ticks, and encodes frames.
#[test]
fn render_builds_all_four_presets_and_encodes_frames() {
    for kind in [
        SceneKind::Storm,
        SceneKind::Rod,
        SceneKind::Eta,
        SceneKind::Lichtenberg,
    ] {
        let ls = LightningScene::build(kind, 1.8, 19, 26.0, 45.0, 1029.0).expect("build scene");
        let mut render = LightningRender::build(&ls, true, true).expect("build 3D render");
        let v0 = render.mesh_version();
        let t0 = render.texture_version();
        render
            .set_view_flags(&ls, false, false)
            .expect("toggle off");
        assert!(render.mesh_version() > v0);
        assert!(render.texture_version() > t0);
        render.tick(0.05);
        let words = render.encode(320, 200);
        assert!(words > 0, "expected non-empty command buffer for {kind:?}");
    }
}

/// Verifies all 3D C-ABI render, camera, mesh, texture, cloud-volume, and fingerprint exports.
#[test]
fn abi_render_exports_work_end_to_end() {
    unsafe {
        assert_eq!(lightning_new(0, 2.0, 42, 26.0, 45.0, 1029.0), 1);
        let fp1 = lightning_fingerprint();
        assert_ne!(fp1, 0);
        assert!(lightning_bolt_3d_segments() >= 20);
        assert!(lightning_fractal_dim_3d() > 1.0);
        assert!(lightning_fractal_r2_3d() > 0.5);

        assert_eq!(lightning_orbit_camera(0.2, 0.1), 1);
        assert_eq!(lightning_zoom_camera(0.9), 1);
        assert_eq!(lightning_set_view_flags(1, 1), 1);
        assert_eq!(lightning_set_flash_time(0.02), 1);
        assert_eq!(lightning_tick(0.03), 1);

        let words = lightning_render_frame(320, 200);
        assert!(words > 0);
        assert_eq!(lightning_commands_len(), words as usize);
        assert!(!lightning_commands_ptr().is_null());

        assert!(lightning_mesh_version() >= 1);
        let mcount = lightning_mesh_count();
        assert!(mcount > 0);
        assert!(!lightning_mesh_vertices_ptr(0).is_null());
        assert!(lightning_mesh_vertices_len(0) > 0);
        assert!(!lightning_mesh_indices_ptr(0).is_null());
        assert!(lightning_mesh_indices_len(0) > 0);
        let _ = (lightning_mesh_surface_ptr(0), lightning_mesh_surface_len(0));

        assert!(lightning_texture_version() >= 1);
        let tcount = lightning_texture_count();
        assert!(tcount > 0);
        assert!(lightning_texture_width(0) > 0);
        assert!(lightning_texture_height(0) > 0);
        assert!(lightning_texture_srgb(0) >= 0);
        assert!(!lightning_texture_pixels_ptr(0).is_null());
        assert!(lightning_texture_pixels_len(0) > 0);

        assert!(lightning_cloud_volume_size() > 0);
        assert!(!lightning_cloud_volume_ptr().is_null());
        assert!(lightning_cloud_volume_len() > 0);
    }
}

/// Verifies stepped-leader descent transform, return-stroke ignition, and 3D thunder ring expansion.
#[test]
fn stepped_leader_and_thunder_ring_animate_across_flash_timeline() {
    let ls = LightningScene::build(SceneKind::Storm, 2.0, 42, 18.0, 45.0, 1029.0)
        .expect("build storm scene");
    let mut render = LightningRender::build(&ls, false, false).expect("build 3D render");

    // Negative flash time enters stepped-leader descent from cloud base with zero return-stroke flash.
    render.set_flash_time(-0.12);
    assert_eq!(render.flash_intensity, 0.0);
    assert_eq!(render.active_flash_lights, 0);
    let has_scaled_bolt = render
        .scene
        .nodes
        .iter()
        .any(|n| n.transform.m[5] > 0.05 && n.transform.m[5] < 0.9);
    assert!(
        has_scaled_bolt,
        "expected stepped leader vertical growth transform"
    );

    // Advancing across t = 0 ignites the return stroke and expands the 3D thunder ring at 343 m/s.
    render.set_flash_time(0.20);
    assert!(render.active_flash_lights >= 2);
    let expected_r = 0.20 * 343.0;
    let ring_found = render
        .scene
        .nodes
        .iter()
        .any(|n| (n.transform.m[0] - expected_r).abs() < 1.0 && n.material.emissive > 0.1);
    assert!(
        ring_found,
        "expected 3D thunder propagation ring scaled near {expected_r} m"
    );
}
