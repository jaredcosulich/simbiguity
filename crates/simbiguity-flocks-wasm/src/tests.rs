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
