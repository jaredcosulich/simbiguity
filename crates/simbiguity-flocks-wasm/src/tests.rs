//! Unit tests for `simbiguity-flocks-wasm` mesh builders and [`FlocksView`].

use crate::meshes::{
    arena_border_mesh, bird_mesh, boulder_mesh, chevron_mesh, falcon_mesh, fish_mesh,
    ground_quad_mesh, horizon_band_mesh, shark_mesh,
};
use crate::{FlocksView, SceneKind};

/// Every procedural mesh builder emits non-empty finite vertices and in-bounds triangle indices.
#[test]
fn procedural_meshes_have_valid_geometry() {
    let all = [
        bird_mesh(),
        falcon_mesh(),
        fish_mesh(),
        shark_mesh(),
        chevron_mesh(),
        ground_quad_mesh(20.0, 0.0),
        arena_border_mesh(12.0, 0.25),
        boulder_mesh(),
        horizon_band_mesh(100.0, 0.0, 30.0, 16),
    ];
    for mesh in all {
        assert!(!mesh.vertices.is_empty());
        assert_eq!(mesh.vertices.len() % 6, 0);
        assert!(mesh.vertices.iter().all(|v| v.is_finite()));
        assert!(!mesh.indices.is_empty());
        assert_eq!(mesh.indices.len() % 3, 0);
        let vert_count = (mesh.vertices.len() / 6) as u32;
        assert!(mesh.indices.iter().all(|&idx| idx < vert_count));
    }
}

/// FlocksView exercises all four scenes, predator steering, noise/wind controls, instanced encoding and charting.
#[test]
fn flocks_view_controls_and_rendering_work() {
    assert_eq!(SceneKind::Murmuration.default_count(), 5_000);
    assert_eq!(SceneKind::Sardines.default_count(), 1_500);
    assert_eq!(SceneKind::Vicsek.default_count(), 400);
    assert_eq!(SceneKind::Single.default_count(), 1);

    let mut view = FlocksView::new(SceneKind::Murmuration, 32, 42).expect("murmuration view");
    view.set_wind_scale(0.8).expect("valid wind");
    assert!(view.set_wind_scale(-1.0).is_err());
    view.set_noise(0.25).expect("valid noise");
    assert!(view.set_noise(-0.1).is_err());
    view.set_predator_active(true);
    view.steer_predator(5.0, 22.0, -4.0).expect("world steer");
    view.steer_predator_screen(160.0, 100.0, 320.0, 200.0)
        .expect("screen steer");
    view.set_predator_pursue();
    view.step(1.0 / 30.0).expect("step");
    view.ensure_synced();
    assert_eq!(view.transforms.len(), 32 * 12);

    let words = view.encode(320, 200);
    assert!(!words.is_empty());
    view.draw_chart(240.0, 120.0);
    assert!(!view.chart_commands.is_empty());
    let json = core::str::from_utf8(view.format_readouts()).expect("valid utf8");
    assert!(json.contains("\"scene\":\"murmuration\""));

    let mut vicsek = FlocksView::new(SceneKind::Vicsek, 40, 7).expect("vicsek view");
    vicsek.set_noise(0.5).expect("vicsek noise");
    vicsek.step(1.0 / 30.0).expect("vicsek step");
    vicsek.ensure_synced();
    assert_eq!(vicsek.transforms.len(), 40 * 12);
    vicsek.draw_chart(240.0, 120.0);
    assert!(!vicsek.chart_commands.is_empty());
    assert!(vicsek.chart_labels.contains("6.3") || vicsek.chart_labels.contains("6.2"));
}

/// Exercises `flocks_*` handle lifecycle, simulation controls, and invalid
/// handle / parameter error reporting via `flocks_last_error_{ptr,len}`.
#[test]
fn flocks_c_abi_controls_and_error_paths() {
    use crate::status::{ERR_HANDLE, ERR_PARAM, OK};
    use crate::{
        flocks_abi_version, flocks_free, flocks_last_error_len, flocks_last_error_ptr, flocks_new,
        flocks_orbit, flocks_order_parameter, flocks_set_noise, flocks_set_predator_active,
        flocks_set_predator_pursue, flocks_set_wind, flocks_steer_predator,
        flocks_steer_predator_screen, flocks_step, flocks_transforms_len, flocks_transforms_ptr,
        flocks_zoom, ABI_VERSION,
    };

    assert_eq!(flocks_abi_version(), ABI_VERSION);

    // Invalid scene code and handle 0 populate the last-error UTF-8 buffer.
    assert_eq!(flocks_new(99, 16, 1), 0);
    let err_len = flocks_last_error_len() as usize;
    assert!(err_len > 0);
    let err_ptr = flocks_last_error_ptr();
    assert!(!err_ptr.is_null());
    let err_msg = unsafe {
        core::str::from_utf8(core::slice::from_raw_parts(err_ptr, err_len)).expect("valid utf8")
    };
    assert!(err_msg.contains("scene kind"));

    assert_eq!(flocks_free(0), ERR_HANDLE);
    assert_eq!(flocks_free(9999), ERR_HANDLE);
    assert_eq!(flocks_step(0, 1.0 / 30.0), ERR_HANDLE);
    assert_eq!(flocks_order_parameter(0), -1.0);
    assert!(flocks_transforms_ptr(0).is_null());
    assert_eq!(flocks_transforms_len(0), 0);

    // Valid murmuration handle exercises stepping, steering, and controls.
    let h = flocks_new(0, 16, 42);
    assert!(h > 0);
    assert_eq!(flocks_step(h, 1.0 / 30.0), OK);
    assert_eq!(flocks_step(h, -1.0), ERR_PARAM);
    let phi = flocks_order_parameter(h);
    assert!((0.0..=1.0).contains(&phi));
    assert!(!flocks_transforms_ptr(h).is_null());
    assert_eq!(flocks_transforms_len(h), 16 * 12);

    assert_eq!(flocks_set_predator_active(h, 1), OK);
    assert_eq!(flocks_steer_predator(h, 4.0, 24.0, -3.0), OK);
    assert_eq!(flocks_steer_predator(h, f64::NAN, 0.0, 0.0), ERR_PARAM);
    assert_eq!(
        flocks_steer_predator_screen(h, 160.0, 100.0, 320.0, 200.0),
        OK
    );
    assert_eq!(
        flocks_steer_predator_screen(h, 0.0, 0.0, 0.0, 0.0),
        ERR_PARAM
    );
    assert_eq!(flocks_set_predator_pursue(h), OK);
    assert_eq!(flocks_set_predator_active(h, 0), OK);
    assert_eq!(flocks_set_noise(h, 0.25), OK);
    assert_eq!(flocks_set_noise(h, -1.0), ERR_PARAM);
    assert_eq!(flocks_set_wind(h, 0.8), OK);
    assert_eq!(flocks_set_wind(h, -1.0), ERR_PARAM);
    assert_eq!(flocks_orbit(h, 0.1, 0.05), OK);
    assert_eq!(flocks_zoom(h, 0.95), OK);
    assert_eq!(flocks_free(h), OK);
    assert_eq!(flocks_free(h), ERR_HANDLE);
    assert_eq!(flocks_step(h, 1.0 / 30.0), ERR_HANDLE);
}

/// Exercises `flocks_*` static mesh, 3D draw-command, live order-parameter
/// chart, and JSON readout buffer pointer/length C ABI exports.
#[test]
fn flocks_c_abi_meshes_encode_chart_and_readouts() {
    use crate::status::{ERR_HANDLE, ERR_PARAM, OK};
    use crate::{
        flocks_chart_commands_len, flocks_chart_commands_ptr, flocks_chart_draw,
        flocks_chart_labels_len, flocks_chart_labels_ptr, flocks_chart_mesh_count,
        flocks_chart_mesh_indices_len, flocks_chart_mesh_indices_ptr,
        flocks_chart_mesh_vertices_len, flocks_chart_mesh_vertices_ptr, flocks_commands_ptr,
        flocks_encode, flocks_free, flocks_mesh_count, flocks_mesh_indices_len,
        flocks_mesh_indices_ptr, flocks_mesh_vertices_len, flocks_mesh_vertices_ptr, flocks_new,
        flocks_readouts, flocks_step, flocks_text_ptr,
    };

    assert_eq!(flocks_mesh_count(0), ERR_HANDLE);
    assert!(flocks_commands_ptr(0).is_null());
    assert!(flocks_text_ptr(0).is_null());
    assert!(flocks_chart_commands_ptr(0).is_null());
    assert_eq!(flocks_chart_commands_len(0), 0);
    assert!(flocks_chart_labels_ptr(0).is_null());
    assert_eq!(flocks_chart_labels_len(0), 0);

    let h = flocks_new(0, 16, 42);
    assert!(h > 0);
    assert_eq!(flocks_step(h, 1.0 / 30.0), OK);

    assert!(flocks_mesh_count(h) >= 4);
    assert!(!flocks_mesh_vertices_ptr(h, 0).is_null());
    assert!(flocks_mesh_vertices_len(h, 0) > 0);
    assert!(!flocks_mesh_indices_ptr(h, 0).is_null());
    assert!(flocks_mesh_indices_len(h, 0) > 0);
    assert!(flocks_mesh_vertices_ptr(h, 999).is_null());
    assert_eq!(flocks_mesh_vertices_len(h, 999), 0);
    assert!(flocks_mesh_indices_ptr(h, 999).is_null());
    assert_eq!(flocks_mesh_indices_len(h, 999), 0);

    assert_eq!(flocks_encode(h, 0, 200), ERR_PARAM);
    assert!(flocks_encode(h, 320, 200) > 2);
    assert!(!flocks_commands_ptr(h).is_null());

    assert_eq!(flocks_chart_draw(h, 0.0, 120.0), ERR_PARAM);
    assert_eq!(flocks_chart_draw(h, 240.0, 120.0), OK);
    assert!(flocks_chart_mesh_count(h) > 0);
    assert!(!flocks_chart_mesh_vertices_ptr(h, 0).is_null());
    assert!(flocks_chart_mesh_vertices_len(h, 0) > 0);
    assert!(!flocks_chart_mesh_indices_ptr(h, 0).is_null());
    assert!(flocks_chart_mesh_indices_len(h, 0) > 0);
    assert!(flocks_chart_mesh_vertices_ptr(h, 999).is_null());
    assert_eq!(flocks_chart_mesh_vertices_len(h, 999), 0);
    assert!(flocks_chart_mesh_indices_ptr(h, 999).is_null());
    assert_eq!(flocks_chart_mesh_indices_len(h, 999), 0);
    assert!(!flocks_chart_commands_ptr(h).is_null());
    assert!(flocks_chart_commands_len(h) > 2);
    assert!(!flocks_chart_labels_ptr(h).is_null());
    assert!(flocks_chart_labels_len(h) > 2);

    let json_len = flocks_readouts(h);
    assert!(json_len > 10);
    let text_ptr = flocks_text_ptr(h);
    assert!(!text_ptr.is_null());
    let json = unsafe {
        core::str::from_utf8(core::slice::from_raw_parts(text_ptr, json_len as usize))
            .expect("valid readout utf8")
    };
    assert!(json.contains("\"scene\":\"murmuration\""));
    assert_eq!(flocks_free(h), OK);
}

/// Exercises the underwater sardine scene (`setup_underwater_scene`), slot
/// reuse in `insert`, and single-bird scene construction through the C ABI.
#[test]
fn flocks_sardines_underwater_scene_and_slot_reuse() {
    use crate::status::OK;
    use crate::{
        flocks_encode, flocks_free, flocks_mesh_count, flocks_new, flocks_readouts, flocks_step,
        flocks_text_ptr, flocks_transforms_len,
    };

    // Allocate and free a small scene first so the subsequent `flocks_new`
    // reuses the vacated slot in `SLOTS`.
    let single = flocks_new(3, 1, 7);
    assert!(single > 0);
    assert_eq!(flocks_free(single), OK);

    let sardines = flocks_new(1, 16, 11);
    assert!(sardines > 0);
    assert!(flocks_mesh_count(sardines) >= 4);
    assert_eq!(flocks_step(sardines, 1.0 / 30.0), OK);
    assert_eq!(flocks_transforms_len(sardines), 16 * 12);
    assert!(flocks_encode(sardines, 240, 160) > 2);
    let len = flocks_readouts(sardines);
    assert!(len > 10);
    let json = unsafe {
        core::str::from_utf8(core::slice::from_raw_parts(
            flocks_text_ptr(sardines),
            len as usize,
        ))
        .expect("valid utf8")
    };
    assert!(json.contains("\"scene\":\"sardines\""));
    assert_eq!(flocks_free(sardines), OK);
}
