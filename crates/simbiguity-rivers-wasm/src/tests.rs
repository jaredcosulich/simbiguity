//! Unit and acceptance tests for `simbiguity-rivers-wasm`.

use simbiguity_render::commands::{Command, CommandBuffer};

use crate::geometry::{
    build_bed_mesh, build_water_mesh, compute_heightfield_normal, compute_render_scale,
    grid_indices, water_surface_height,
};
use crate::scene::{apply_valley_lighting, preset_camera, RiversView};
use crate::scenes::{RiverScene, SceneKind};
use crate::textures::{
    bake_river_textures, beer_lambert_water_rgb, compute_foam_factor, create_river_textures,
    froude_overlay_rgb, update_submerged_history, wet_bank_material, DRY_BANK_ROUGHNESS,
};
use crate::*;

/// Acceptance: both terrain bed and water surface draw calls are encoded in a 3D frame (`>= 2`).
#[test]
fn rivers_3d_frame_emits_water_and_bed_draws() {
    let sim = RiverScene::build(SceneKind::DamBreak, 0.03, 0.0, true, 0.0)
        .expect("dam-break scene builds");
    let mut view = RiversView::new(sim);
    view.sim.step(8, 0.06).expect("steps cleanly");
    view.rebuild_visuals();

    let nwords = view.encode(640, 480);
    assert!(nwords > 0, "encoded command buffer must be non-empty");
    let cmds = CommandBuffer::decode(view.cmds.words()).expect("commands decode cleanly");
    let draw_calls = cmds
        .iter()
        .filter(|c| matches!(c, Command::DrawIndexed { .. }))
        .count();
    assert!(
        draw_calls >= 2,
        "expected >= 2 draw calls (terrain bed + water surface), got {draw_calls}"
    );
}

/// Acceptance: foam factor at a `Fr > 1` hydraulic jump exceeds calm subcritical pool by `>= 0.4`.
#[test]
fn rivers_hydraulic_jump_foam_exceeds_subcritical() {
    let mut sim =
        RiverScene::build(SceneKind::Weir, 0.013, 0.0, false, 0.45).expect("weir scene builds");
    sim.step(50, 0.05).expect("weir warms into hydraulic jump");

    let st = sim.field.state();
    let w = st.width();
    let h = st.height();
    let dx = st.cell_size();
    let depth = st.depth();

    let mut max_supercritical_foam = 0.0_f64;
    let mut min_subcritical_foam = 1.0_f64;
    let mut saw_super = false;
    let mut saw_sub = false;

    for z in 1..(h - 1) {
        for x in 1..(w - 1) {
            let i = z * w + x;
            let d = depth[i];
            if d <= 0.05 {
                continue;
            }
            let dhx = (depth[i + 1] - depth[i - 1]) / (2.0 * dx);
            let dhz = (depth[i + w] - depth[i - w]) / (2.0 * dx);
            let grad_h = (dhx * dhx + dhz * dhz).sqrt();
            let speed = (sim.vx[i].powi(2) + sim.vz[i].powi(2)).sqrt();
            let fr = sim.froude[i];
            let foam = compute_foam_factor(d, fr, grad_h, speed);
            if fr > 1.0 {
                saw_super = true;
                max_supercritical_foam = max_supercritical_foam.max(foam);
            } else if fr < 0.5 && grad_h < 0.03 {
                saw_sub = true;
                min_subcritical_foam = min_subcritical_foam.min(foam);
            }
        }
    }

    assert!(
        saw_super,
        "weir preset must exhibit supercritical Fr > 1 flow"
    );
    assert!(saw_sub, "weir preset must exhibit calm subcritical pool");
    let delta = max_supercritical_foam - min_subcritical_foam;
    assert!(
        delta >= 0.4,
        "expected hydraulic jump foam excess >= 0.4, got {delta:.3} (super={max_supercritical_foam:.3}, sub={min_subcritical_foam:.3})"
    );
}

/// Acceptance: wetted riverbank roughness drops to `<= 0.35` relative to dry soil (`>= 0.75`).
#[test]
fn rivers_wet_bank_reduces_roughness() {
    let sim = RiverScene::build(SceneKind::DamBreak, 0.03, 0.0, true, 0.0)
        .expect("dam-break scene builds");
    let mut view = RiversView::new(sim);
    view.sim.step(12, 0.06).expect("dam break wets floodplain");
    view.rebuild_visuals();

    let orm = &view.scene.textures[view.textures.bed_orm.0 as usize];
    let mut min_rough = 1.0_f32;
    let mut max_rough = 0.0_f32;
    for px in orm.pixels.chunks_exact(4) {
        let r = f32::from(px[1]) / 255.0;
        min_rough = min_rough.min(r);
        max_rough = max_rough.max(r);
    }
    assert!(
        max_rough >= 0.75,
        "expected dry bank roughness >= 0.75, got {max_rough:.3}"
    );
    assert!(
        min_rough <= 0.35,
        "expected wet bank roughness <= 0.35, got {min_rough:.3}"
    );

    let dry = wet_bank_material([0.48, 0.42, 0.34], DRY_BANK_ROUGHNESS, 0.0);
    let wet = wet_bank_material([0.48, 0.42, 0.34], DRY_BANK_ROUGHNESS, 0.85);
    assert!(dry.roughness >= 0.75);
    assert!(wet.roughness <= 0.35);
    assert!(
        wet.color[0] < dry.color[0],
        "wet bank albedo should darken relative to dry soil"
    );
}

/// Geometry builders produce centered scales, CCW indices, upward normals, and dry-cell masking.
#[test]
fn geometry_builders_compute_valid_normals_and_dry_masking() {
    let bed = [0.0, 0.5, 1.0, 0.2, 0.8, 1.5, 0.4, 1.0, 2.0];
    let depth = [0.0, 0.02, 0.5, 0.0, 0.4, 0.9, 0.0, 0.3, 0.8];
    let vx = [0.0; 9];
    let vz = [0.0; 9];
    let scale = compute_render_scale(3, 3, 2.0, &bed);
    assert!(scale.horiz_scale > 0.0 && scale.vert_scale > 0.0);

    let idxs = grid_indices(3, 3);
    assert_eq!(idxs.len(), 2 * 2 * 6);
    assert!(grid_indices(1, 3).is_empty());

    let n = compute_heightfield_normal(&bed, 3, 3, 1, 1, 2.0, &scale);
    assert!(
        n.y > 0.5 && n.x < 0.0,
        "sloping terrain normal tilts uphill"
    );

    assert!(
        water_surface_height(1.0, 0.0) < 1.0,
        "dry cell sinks below bed"
    );
    assert!((water_surface_height(1.0, 0.5) - 1.5).abs() < 1e-9);

    let bed_mesh = build_bed_mesh(3, 3, 2.0, &bed, &scale);
    let water_mesh = build_water_mesh(3, 3, 2.0, &bed, &depth, &vx, &vz, 1.2, &scale);
    assert_eq!(bed_mesh.vertices.len(), 9 * 6);
    assert_eq!(bed_mesh.surface.len(), 9 * 6);
    assert_eq!(water_mesh.vertices.len(), 9 * 6);
    assert_eq!(water_mesh.indices.len(), 24);
}

/// Texture shading covers wet history decay, Beer-Lambert absorption, Froude overlay, and baking.
#[test]
fn texture_helpers_shade_depth_foam_and_wet_history() {
    let mut hist = [0.0, 1.0, 0.5];
    update_submerged_history(&mut hist, &[0.4, 0.0, 0.0], 0.5);
    assert_eq!(hist[0], 1.0);
    assert!((hist[1] - 0.5).abs() < 1e-9);
    assert!((hist[2] - 0.25).abs() < 1e-9);

    assert_eq!(compute_foam_factor(0.0, 2.0, 0.5, 4.0), 0.0);
    let shallow = beer_lambert_water_rgb(0.1, 0.0);
    let deep = beer_lambert_water_rgb(3.0, 0.0);
    let foamy = beer_lambert_water_rgb(1.0, 1.0);
    assert!(shallow[0] > deep[0], "red absorbs rapidly with depth");
    assert!(
        foamy[0] > 0.9 && foamy[2] > 0.9,
        "whitewater foam approaches white"
    );

    let sub_rgb = froude_overlay_rgb(0.3, 0.0);
    let sup_rgb = froude_overlay_rgb(2.0, 0.0);
    assert!(sub_rgb[2] > sub_rgb[0]);
    assert!(sup_rgb[0] > sup_rgb[2]);

    let sim = RiverScene::build(SceneKind::Valley, 0.03, 0.0, false, 0.0).expect("valley builds");
    let mut scene = simbiguity_render::Scene::new();
    simbiguity_render::Look::realistic().apply_to_scene(&mut scene);
    apply_valley_lighting(&mut scene);
    assert!(scene.sky_ibl.is_some());
    assert!(scene.lights.len() >= 2);
    let cam = preset_camera(SceneKind::Valley);
    assert!(cam.distance > 10.0);

    let tex = create_river_textures(&mut scene, 64, 48);
    let wet = vec![0.0; 64 * 48];
    bake_river_textures(&mut scene, tex, &sim, &wet, true);
    assert_eq!(scene.textures.len(), 4);

    let mut view = RiversView::new(sim);
    let hit = view.pick_terrain_cell(320.0, 240.0, 640.0, 480.0);
    assert!(hit.is_some(), "center ray must intersect canyon terrain");
    assert!(view.interact_screen(320.0, 240.0, 640.0, 480.0));
}

/// Determinism fingerprint is identical across independent identical builds and steps.
#[test]
fn rivers_fingerprint_is_deterministic() {
    let build_fp = || {
        let mut s = RiverScene::build(SceneKind::Valley, 0.03, 15.0, false, 0.0).expect("valley");
        s.step(5, 0.05).expect("step");
        RiversView::new(s).fingerprint()
    };
    let a = build_fp();
    let b = build_fp();
    assert_ne!(a, 0);
    assert_eq!(a, b);
}

/// C ABI lifecycle builds a 3D scene, steps, updates controls, encodes frames, and reports errors.
#[test]
fn c_abi_lifecycle_and_error_reporting() {
    assert_eq!(rivers_abi_version(), 1);
    unsafe {
        assert_eq!(rivers_new(99, 0.03, 0.0, 0, 0.0), 0);
        assert!(rivers_last_error_len() > 0);
        assert!(!rivers_last_error_ptr().is_null());

        assert_eq!(rivers_new(1, 0.03, 0.0, 0, 0.0), 1);
        assert_eq!(rivers_width(), 64);
        assert_eq!(rivers_height(), 48);
        assert!(rivers_cell_size() > 0.0);
        assert_eq!(rivers_readouts_len(), 10);
        assert!(!rivers_bed_ptr().is_null());
        assert!(!rivers_depth_ptr().is_null());
        assert!(!rivers_vx_ptr().is_null());
        assert!(!rivers_vz_ptr().is_null());
        assert!(!rivers_froude_ptr().is_null());
        assert!(!rivers_readouts_ptr().is_null());

        let v0 = rivers_mesh_version();
        assert!(v0 >= 1);
        // Meshes 0..=1 are clipmap meshes, 2 is empty placeholder bed_mesh, 3 is the water surface.
        assert_eq!(rivers_mesh_count(), 4);
        assert_eq!(rivers_mesh_vertices_len(2), 0);
        assert!(rivers_mesh_vertices_len(3) > 0);
        assert!(!rivers_mesh_vertices_ptr(3).is_null());
        assert!(rivers_mesh_indices_len(3) > 0);
        assert!(!rivers_mesh_indices_ptr(3).is_null());
        assert!(rivers_mesh_surface_len(3) > 0);
        assert!(!rivers_mesh_surface_ptr(3).is_null());

        assert_eq!(rivers_texture_count(), 7);
        assert!(rivers_texture_width(0) > 0);
        assert!(rivers_texture_height(0) > 0);
        assert_eq!(rivers_texture_srgb(0), 1);
        assert_eq!(rivers_texture_srgb(1), 0);
        assert!(!rivers_texture_ptr(0).is_null());
        assert!(rivers_texture_len(0) > 0);

        assert_eq!(rivers_set_camera(0.5, 0.5, 20.0), 1);
        assert_eq!(rivers_orbit(0.1, -0.05), 1);
        assert_eq!(rivers_zoom(1.1), 1);
        assert_eq!(rivers_set_overlay(1), 1);
        assert!(rivers_render_frame(320, 240) > 0);
        assert!(!rivers_commands_ptr().is_null());
        assert_ne!(rivers_fingerprint(), 0);

        assert_eq!(rivers_click_terrain(160.0, 120.0, 320.0, 240.0), 1);
        assert_eq!(rivers_breach_dam(), 1);
        assert_eq!(rivers_set_rain(40.0), 1);
        assert_eq!(rivers_set_weir(0.3), 1);
        assert_eq!(rivers_set_manning(0.045), 1);
        assert_eq!(rivers_step(2, 0.05), 1);
        assert!(rivers_mesh_version() > v0);

        assert_eq!(rivers_set_manning(-1.0), 0);
        assert!(rivers_last_error_len() > 0);
    }
}
