//! Acceptance and unit tests for the 3D PBR wildfire WASM bridge.

use simbiguity_math::Vec3;
use simbiguity_render::LightSource;

use crate::geometry::{
    build_conifer_mesh, build_ember_mesh, build_flame_mesh, build_terrain_mesh, conifer_instances,
    ember_offsets, render_to_world_xz, sample_terrain_height, world_to_render,
};
use crate::lighting::{active_fire_clusters, apply_wildfire_lighting, build_smoke_medium};
use crate::pick::{fingerprint_scene, pick_terrain};
use crate::presets::{CELL_SIZE_M, GRID_H, GRID_W};
use crate::scene::WildfireRender;
use crate::scenes::{PresetKind, WildfireScene};
use crate::textures::{
    bake_wildfire_textures, base_fuel_rgb, create_surface_texture, BlackbodyLut, WILDFIRE_TEX_H,
    WILDFIRE_TEX_W,
};

/// Verifies that encoding a default 3D hillside frame emits >= 100 command words.
#[test]
fn wildfire_3d_command_buffer_non_empty() {
    let mut ws =
        WildfireScene::build(PresetKind::Landscape, 7.5, 270.0, 0.06, 0).expect("landscape");
    ws.step(40, 1.0).expect("step");
    let mut render = WildfireRender::new(&ws);
    render.sync(&ws);
    render.encode(640, 480);
    assert!(
        render.out.words().len() >= 100,
        "expected >= 100 encoded command words, got {}",
        render.out.words().len()
    );
}

/// Verifies that a camera ray through screen center hits the hillside center within 0.5 m.
#[test]
fn wildfire_ray_pick_hits_hillside_center() {
    let ws = WildfireScene::build(PresetKind::Hillside, 0.0, 270.0, 0.06, 0).expect("hillside");
    let render = WildfireRender::new(&ws);
    let hit = pick_terrain(&render.camera, &ws, 320.0, 240.0, 640.0, 480.0)
        .expect("center ray should hit hillside terrain");
    let expected_x = 0.5 * GRID_W as f64 * CELL_SIZE_M;
    let expected_z = 0.5 * GRID_H as f64 * CELL_SIZE_M;
    let dist = ((hit.0 - expected_x).powi(2) + (hit.1 - expected_z).powi(2)).sqrt();
    assert!(
        dist <= 0.5,
        "expected center pick within 0.5 m of ({expected_x}, {expected_z}), got ({:.2}, {:.2}), dist={dist:.3}",
        hit.0,
        hit.1
    );
    // Invalid viewport dimensions cleanly return None.
    assert!(pick_terrain(&render.camera, &ws, 0.0, 0.0, 0.0, 480.0).is_none());
}

/// Verifies that active burning cells spawn >= 1 dynamic warm firelight point light
/// with positive luminous flux and active volumetric smoke.
#[test]
fn wildfire_burning_cells_emit_hdr_firelight() {
    let mut ws =
        WildfireScene::build(PresetKind::Landscape, 7.5, 270.0, 0.06, 0).expect("landscape");
    ws.step(45, 1.0).expect("step");
    let mut render = WildfireRender::new(&ws);
    render.sync(&ws);
    let point_lights: Vec<f64> = render
        .scene
        .lights
        .iter()
        .filter_map(|l| match l {
            LightSource::Point { lumens, .. } => Some(*lumens),
            _ => None,
        })
        .collect();
    assert!(
        !point_lights.is_empty(),
        "expected at least 1 dynamic firelight point light"
    );
    assert!(
        point_lights.iter().all(|&lm| lm > 1_000.0),
        "firelight lumens should be bright and positive: {point_lights:?}"
    );
    assert!(
        render.scene.medium.is_active(),
        "downwind smoke medium should be active while burning"
    );
    assert!(render.firelight_count() >= 1);
}

/// Verifies terrain/flame/conifer/ember geometry helpers and coordinate round-trips.
#[test]
fn geometry_and_canopy_builders_produce_valid_meshes() {
    let mut ws =
        WildfireScene::build(PresetKind::FirebreakBreach, 12.0, 270.0, 0.06, 0).expect("breach");
    ws.step(60, 1.0).expect("step");

    let p = Vec3::new(140.0, 24.0, 110.0);
    let r = world_to_render(p);
    let (wx, wz) = render_to_world_xz(r.x, r.z);
    assert!((wx - p.x).abs() < 1e-9);
    assert!((wz - p.z).abs() < 1e-9);
    assert!(sample_terrain_height(&ws, wx, wz).is_finite());

    let terrain = build_terrain_mesh(&ws);
    assert_eq!(terrain.vertices.len(), GRID_W * GRID_H * 6);
    assert!(!terrain.indices.is_empty());

    let flame = build_flame_mesh(&ws);
    assert!(
        !flame.indices.is_empty(),
        "burning cells should emit flame ribbons"
    );

    let conifer = build_conifer_mesh();
    assert!(!conifer.indices.is_empty());

    let ember = build_ember_mesh();
    assert!(!ember.indices.is_empty());

    let landscape =
        WildfireScene::build(PresetKind::Landscape, 7.5, 270.0, 0.06, 0).expect("landscape");
    let trees = conifer_instances(&landscape);
    assert!(
        !trees.is_empty(),
        "timber/chaparral hillside should populate conifers"
    );

    let embers = ember_offsets(&ws);
    assert!(
        !embers.is_empty(),
        "high-wind fire should loft glowing embers"
    );
}

/// Verifies black-body LUT, fuel colours, smoke medium, and deterministic fingerprinting.
#[test]
fn textures_lighting_and_fingerprint_behave_deterministically() {
    let lut = BlackbodyLut::new();
    assert_eq!(lut.sample(500.0), [0.0, 0.0, 0.0]);
    let hot = lut.sample(1800.0);
    assert!(hot[0] > hot[2] && hot[0] > 0.5);

    assert_ne!(base_fuel_rgb(0), base_fuel_rgb(1));
    assert_ne!(base_fuel_rgb(1), base_fuel_rgb(4));
    assert_ne!(base_fuel_rgb(4), base_fuel_rgb(10));

    let mut ws1 = WildfireScene::build(PresetKind::WindEllipse, 6.5, 270.0, 0.06, 0).expect("ws1");
    let mut ws2 = WildfireScene::build(PresetKind::WindEllipse, 6.5, 270.0, 0.06, 0).expect("ws2");
    ws1.step(20, 1.0).expect("step1");
    ws2.step(20, 1.0).expect("step2");
    assert_eq!(fingerprint_scene(&ws1), fingerprint_scene(&ws2));

    let clusters = active_fire_clusters(&ws1);
    assert!(!clusters.is_empty());
    let smoke = build_smoke_medium(&ws1, &clusters);
    assert!(smoke.is_active());
    assert!(!build_smoke_medium(&ws1, &[]).is_active());

    let mut render = WildfireRender::new(&ws1);
    let n = apply_wildfire_lighting(&mut render.scene, &ws1);
    assert_eq!(n, clusters.len());

    let t_id = create_surface_texture(&mut render.scene);
    let g_id = create_surface_texture(&mut render.scene);
    bake_wildfire_textures(&mut render.scene, t_id, g_id, &ws1, &lut);
    let terrain_tex = &render.scene.textures[t_id.0 as usize];
    let glow_tex = &render.scene.textures[g_id.0 as usize];
    assert_eq!(terrain_tex.width, WILDFIRE_TEX_W);
    assert_eq!(terrain_tex.height, WILDFIRE_TEX_H);
    assert!(glow_tex.pixels.iter().step_by(4).any(|&r| r > 0));
}
