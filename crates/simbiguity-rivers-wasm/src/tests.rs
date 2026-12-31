//! Unit and acceptance tests for `simbiguity-rivers-wasm`.

use std::sync::Mutex;

use simbiguity_core::alloc_count::{count_allocations, CountingAllocator};
use simbiguity_render::commands::{Command, CommandBuffer};

#[global_allocator]
static ALLOC: CountingAllocator = CountingAllocator::new();

static C_ABI_LOCK: Mutex<()> = Mutex::new(());

use crate::geometry::{
    build_bed_mesh, build_water_mesh, build_water_mesh_into, compute_heightfield_normal,
    compute_render_scale, grid_indices, water_surface_height,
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

    // Direct test of `build_water_mesh_into`: matches `build_water_mesh` bit-for-bit,
    // reuses indices in place, returns `false` when inputs are unchanged, and `true` when modified.
    let mut reusable = simbiguity_render::Mesh::default();
    let mut scratch = alloc::vec::Vec::new();
    assert!(build_water_mesh_into(
        &mut reusable,
        &mut scratch,
        3,
        3,
        2.0,
        &bed,
        &depth,
        &vx,
        &vz,
        1.2,
        &scale,
    ));
    assert_eq!(reusable.vertices, water_mesh.vertices);
    assert_eq!(reusable.surface, water_mesh.surface);
    assert_eq!(reusable.indices, water_mesh.indices);
    let idx_ptr = reusable.indices.as_ptr();
    assert!(!build_water_mesh_into(
        &mut reusable,
        &mut scratch,
        3,
        3,
        2.0,
        &bed,
        &depth,
        &vx,
        &vz,
        1.2,
        &scale,
    ));
    assert_eq!(reusable.indices.as_ptr(), idx_ptr);
    let depth2 = [0.0, 0.02, 0.65, 0.0, 0.45, 0.9, 0.0, 0.3, 0.8];
    assert!(build_water_mesh_into(
        &mut reusable,
        &mut scratch,
        3,
        3,
        2.0,
        &bed,
        &depth2,
        &vx,
        &vz,
        1.4,
        &scale,
    ));
    let expected2 = build_water_mesh(3, 3, 2.0, &bed, &depth2, &vx, &vz, 1.4, &scale);
    assert_eq!(reusable.vertices, expected2.vertices);
    assert_eq!(reusable.indices.as_ptr(), idx_ptr);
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
    let _guard = C_ABI_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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

fn assert_views_visuals_bit_identical(label: &str, inc: &RiversView, full: &RiversView) {
    assert_eq!(
        inc.fingerprint(),
        full.fingerprint(),
        "{label}: simulation fingerprint diverged"
    );
    assert_eq!(
        inc.scene.meshes.len(),
        full.scene.meshes.len(),
        "{label}: mesh count mismatch"
    );
    for (idx, (mi, mf)) in inc
        .scene
        .meshes
        .iter()
        .zip(full.scene.meshes.iter())
        .enumerate()
    {
        assert_eq!(mi.indices, mf.indices, "{label}: mesh {idx} indices differ");
        let v_diff = mi
            .vertices
            .iter()
            .zip(mf.vertices.iter())
            .filter(|(a, b)| a.to_bits() != b.to_bits())
            .count();
        assert_eq!(
            v_diff, 0,
            "{label}: mesh {idx} had {v_diff} differing vertex floats"
        );
        let s_diff = mi
            .surface
            .iter()
            .zip(mf.surface.iter())
            .filter(|(a, b)| a.to_bits() != b.to_bits())
            .count();
        assert_eq!(
            s_diff, 0,
            "{label}: mesh {idx} had {s_diff} differing surface floats"
        );
    }
    assert_eq!(
        inc.scene.textures.len(),
        full.scene.textures.len(),
        "{label}: texture count mismatch"
    );
    for (idx, (ti, tf)) in inc
        .scene
        .textures
        .iter()
        .zip(full.scene.textures.iter())
        .enumerate()
    {
        assert_eq!(
            (ti.width, ti.height, ti.srgb),
            (tf.width, tf.height, tf.srgb),
            "{label}: texture {idx} metadata mismatch"
        );
        let px_diff = ti
            .pixels
            .iter()
            .zip(tf.pixels.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(
            px_diff, 0,
            "{label}: texture {idx} had {px_diff} differing pixel bytes"
        );
    }
    if let (Some(ti), Some(tf)) = (&inc.scene.terrain, &full.scene.terrain) {
        let atlas_diff = ti
            .clipmap
            .atlas_words()
            .iter()
            .zip(tf.clipmap.atlas_words().iter())
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(
            atlas_diff, 0,
            "{label}: clipmap atlas had {atlas_diff} differing u32 words"
        );
    }
    // Encode both scenes into fresh FrameBufs so every frame command word is compared bit-for-bit.
    let mut bi = simbiguity_render::FrameBuf::new();
    let mut ci = CommandBuffer::new();
    simbiguity_render::encode_frame(&inc.scene, &inc.camera, 320, 240, &mut bi, &mut ci);
    let mut bf = simbiguity_render::FrameBuf::new();
    let mut cf = CommandBuffer::new();
    simbiguity_render::encode_frame(&full.scene, &full.camera, 320, 240, &mut bf, &mut cf);
    let word_diff = ci
        .words()
        .iter()
        .zip(cf.words().iter())
        .filter(|(a, b)| a != b)
        .count()
        + ci.words().len().abs_diff(cf.words().len());
    assert_eq!(
        word_diff, 0,
        "{label}: encoded frame had {word_diff} differing u32 words"
    );
}

/// Plan acceptance (`rivers_incremental_visuals_match_full_rebuild == 0`):
/// asserts zero differing encoded frame words, mesh bytes, texture bytes, and
/// clipmap atlas words between incremental `rebuild_visuals` and forced full
/// rebuilds across a scripted valley -> dam breach -> weir raise -> Froude
/// overlay run.
#[test]
fn rivers_incremental_visuals_match_full_rebuild() {
    // 1. Valley steady flow.
    let mut inc = RiversView::new(
        RiverScene::build(SceneKind::Valley, 0.03, 0.0, false, 0.0).expect("valley"),
    );
    let mut full = RiversView::new(
        RiverScene::build(SceneKind::Valley, 0.03, 0.0, false, 0.0).expect("valley"),
    );
    for tick in 0..8 {
        inc.sim.step(1, 0.06).expect("inc step");
        full.sim.step(1, 0.06).expect("full step");
        inc.rebuild_visuals();
        full.force_full_rebuild_visuals();
        assert_views_visuals_bit_identical(&alloc::format!("valley tick {tick}"), &inc, &full);
    }

    // 2. Dam break: still reservoir -> breach -> flood wave.
    let mut inc = RiversView::new(
        RiverScene::build(SceneKind::DamBreak, 0.03, 0.0, false, 0.0).expect("dam"),
    );
    let mut full = RiversView::new(
        RiverScene::build(SceneKind::DamBreak, 0.03, 0.0, false, 0.0).expect("dam"),
    );
    for tick in 0..2 {
        inc.sim.step(1, 0.06).expect("inc pre-breach");
        full.sim.step(1, 0.06).expect("full pre-breach");
        inc.rebuild_visuals();
        full.force_full_rebuild_visuals();
        assert_views_visuals_bit_identical(&alloc::format!("dam intact {tick}"), &inc, &full);
    }
    inc.sim.breach_dam().expect("inc breach");
    full.sim.breach_dam().expect("full breach");
    inc.rebuild_visuals();
    full.force_full_rebuild_visuals();
    assert_views_visuals_bit_identical("dam breach", &inc, &full);
    for tick in 0..6 {
        inc.sim.step(1, 0.06).expect("inc flood");
        full.sim.step(1, 0.06).expect("full flood");
        inc.rebuild_visuals();
        full.force_full_rebuild_visuals();
        assert_views_visuals_bit_identical(&alloc::format!("dam flood {tick}"), &inc, &full);
    }

    // 3. Weir crest drag + hydraulic jump + Froude overlay toggle.
    let mut inc =
        RiversView::new(RiverScene::build(SceneKind::Weir, 0.013, 0.0, false, 0.45).expect("weir"));
    let mut full =
        RiversView::new(RiverScene::build(SceneKind::Weir, 0.013, 0.0, false, 0.45).expect("weir"));
    for tick in 0..4 {
        inc.sim.step(1, 0.05).expect("inc weir");
        full.sim.step(1, 0.05).expect("full weir");
        inc.rebuild_visuals();
        full.force_full_rebuild_visuals();
        assert_views_visuals_bit_identical(&alloc::format!("weir pre-drag {tick}"), &inc, &full);
    }
    inc.sim.set_weir_height(0.25).expect("inc weir height");
    full.sim.set_weir_height(0.25).expect("full weir height");
    inc.rebuild_visuals();
    full.force_full_rebuild_visuals();
    assert_views_visuals_bit_identical("weir height edit", &inc, &full);
    for tick in 0..3 {
        inc.sim.step(1, 0.05).expect("inc weir post");
        full.sim.step(1, 0.05).expect("full weir post");
        inc.rebuild_visuals();
        full.force_full_rebuild_visuals();
        assert_views_visuals_bit_identical(&alloc::format!("weir post-drag {tick}"), &inc, &full);
    }

    // 4. Overlay toggle on a still scene.
    inc.set_overlay(true);
    full.froude_overlay = true;
    full.force_full_rebuild_visuals();
    // Match submerged history decay only on steps, so verify water textures + frame on overlay toggle.
    let mut inc_still = RiversView::new(
        RiverScene::build(SceneKind::Weir, 0.013, 0.0, false, 0.45).expect("weir still"),
    );
    let mut full_still = RiversView::new(
        RiverScene::build(SceneKind::Weir, 0.013, 0.0, false, 0.45).expect("weir still"),
    );
    inc_still.set_overlay(true);
    full_still.froude_overlay = true;
    crate::textures::bake_river_textures(
        &mut full_still.scene,
        full_still.textures,
        &full_still.sim,
        &full_still.max_submerged,
        true,
    );
    assert_views_visuals_bit_identical("overlay on still scene", &inc_still, &full_still);
    inc_still.set_overlay(false);
    full_still.froude_overlay = false;
    crate::textures::bake_river_textures(
        &mut full_still.scene,
        full_still.textures,
        &full_still.sim,
        &full_still.max_submerged,
        false,
    );
    assert_views_visuals_bit_identical("overlay off still scene", &inc_still, &full_still);
}

/// Split asset versions bump only the resources touched by each operation:
/// flowing steps leave `terrain_version` unchanged, bed edits bump
/// `terrain_version` once, overlay toggles bump only `texture_version`, and
/// `mesh_version` stays equal to `max(water, terrain, texture)`.
#[test]
fn rivers_split_versions_track_only_dirty_assets() {
    // 1. Valley flowing tick: water bumps, terrain does not.
    let mut view = RiversView::new(
        RiverScene::build(SceneKind::Valley, 0.03, 0.0, false, 0.0).expect("valley"),
    );
    assert_eq!(view.water_mesh_version(), 1);
    assert_eq!(view.terrain_version(), 1);
    assert_eq!(view.texture_version(), 1);
    assert_eq!(view.mesh_version(), 1);

    view.sim.step(2, 0.06).expect("step");
    view.rebuild_visuals();
    assert!(view.water_mesh_version() > 1);
    assert_eq!(view.terrain_version(), 1);
    assert_eq!(
        view.mesh_version(),
        view.water_mesh_version()
            .max(view.terrain_version())
            .max(view.texture_version())
    );

    // 2. Overlay toggle on still scene bumps ONLY texture_version.
    let wv = view.water_mesh_version();
    let tv = view.terrain_version();
    let xv = view.texture_version();
    view.set_overlay(true);
    assert_eq!(view.water_mesh_version(), wv);
    assert_eq!(view.terrain_version(), tv);
    assert!(view.texture_version() > xv);
    // Repeated same-overlay call is a no-op.
    let xv2 = view.texture_version();
    view.set_overlay(true);
    assert_eq!(view.texture_version(), xv2);

    // 3. Dam breach bumps terrain_version once; subsequent flowing step leaves it fixed.
    let mut dam = RiversView::new(
        RiverScene::build(SceneKind::DamBreak, 0.03, 0.0, false, 0.0).expect("dam"),
    );
    let dt0 = dam.terrain_version();
    dam.sim.breach_dam().expect("breach");
    dam.rebuild_visuals();
    let dt1 = dam.terrain_version();
    assert!(dt1 > dt0);
    dam.sim.step(1, 0.06).expect("step after breach");
    dam.rebuild_visuals();
    assert_eq!(dam.terrain_version(), dt1);

    // 4. Weir height edit bumps terrain_version only when height actually changes.
    let mut weir =
        RiversView::new(RiverScene::build(SceneKind::Weir, 0.013, 0.0, false, 0.45).expect("weir"));
    let wt0 = weir.terrain_version();
    weir.sim.set_weir_height(0.45).expect("same height");
    weir.rebuild_visuals();
    assert_eq!(weir.terrain_version(), wt0);
    weir.sim.set_weir_height(0.20).expect("new height");
    weir.rebuild_visuals();
    assert!(weir.terrain_version() > wt0);

    // 5. C-ABI split-version getters match RiversView versions.
    let _guard = C_ABI_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        assert_eq!(rivers_new(0, 0.03, 0.0, 0, 0.0), 1);
        let cw0 = rivers_water_mesh_version();
        let ct0 = rivers_terrain_version();
        let cx0 = rivers_texture_version();
        assert_eq!(cw0, 1);
        assert_eq!(ct0, 1);
        assert_eq!(cx0, 1);
        assert_eq!(rivers_step(1, 0.06), 1);
        assert!(rivers_water_mesh_version() > cw0);
        assert_eq!(rivers_terrain_version(), ct0);
        assert_eq!(
            rivers_mesh_version(),
            rivers_water_mesh_version()
                .max(rivers_terrain_version())
                .max(rivers_texture_version())
        );
        let cw1 = rivers_water_mesh_version();
        let cx1 = rivers_texture_version();
        assert_eq!(rivers_set_overlay(1), 1);
        assert_eq!(rivers_water_mesh_version(), cw1);
        assert_eq!(rivers_terrain_version(), ct0);
        assert!(rivers_texture_version() > cx1);
    }
}

/// Plan acceptance (`rivers_live_tick_cost_ratio <= 0.35` and `0` terrain
/// re-sends on a flowing tick with an unchanged bed): compares incremental
/// `rivers_step(1, dt)` + visuals + encode against forced full rebuilds in the
/// same run using `measure_interleaved_ratio`.
#[test]
#[ignore = "same_run_ratio"]
fn rivers_live_tick_cost_ratio() {
    use simbiguity_core::timing::{check_ratio_budget, measure_interleaved_ratio};

    const ROUNDS: usize = 7;
    const STEPS_PER_ROUND: usize = 5;
    const MAX_RATIO: f64 = 0.35;

    let mut inc = RiversView::new(
        RiverScene::build(SceneKind::Valley, 0.03, 0.0, false, 0.0).expect("valley"),
    );
    let mut full = RiversView::new(
        RiverScene::build(SceneKind::Valley, 0.03, 0.0, false, 0.0).expect("valley"),
    );
    // Warm up into steady flowing state and emit the initial terrain upload.
    for _ in 0..40 {
        inc.sim.step(1, 0.06).expect("warm inc");
        update_submerged_history(&mut inc.max_submerged, inc.sim.field.state().depth(), 0.992);
        full.sim.step(1, 0.06).expect("warm full");
        update_submerged_history(
            &mut full.max_submerged,
            full.sim.field.state().depth(),
            0.992,
        );
    }
    inc.rebuild_visuals();
    let _ = inc.encode(640, 480);
    full.force_full_rebuild_visuals();
    let _ = full.encode(640, 480);

    // Measure terrain_version bumps on flowing Valley ticks (bed unchanged).
    let mut terrain_version_bumps = 0usize;
    let t0 = inc.terrain_version();
    for _ in 0..10 {
        inc.sim.step(1, 0.06).expect("flow step");
        inc.rebuild_visuals();
        let _ = inc.encode(640, 480);
        if inc.terrain_version() != t0 {
            terrain_version_bumps += 1;
        }
    }

    // Measure UploadTerrain re-sends on flowing Weir ticks (bed unchanged, steady
    // quantized splat weights -> 0 UploadTerrain commands and 0 terrain_version bumps).
    let mut weir =
        RiversView::new(RiverScene::build(SceneKind::Weir, 0.013, 0.0, false, 0.45).expect("weir"));
    for _ in 0..20 {
        weir.sim.step(1, 0.06).expect("warm weir");
    }
    weir.rebuild_visuals();
    let _ = weir.encode(640, 480);
    let wt0 = weir.terrain_version();
    let mut terrain_resends = 0usize;
    for _ in 0..10 {
        weir.sim.step(1, 0.06).expect("weir flow step");
        weir.rebuild_visuals();
        let _ = weir.encode(640, 480);
        assert_eq!(
            weir.terrain_version(),
            wt0,
            "flowing weir ticks with unchanged bed must not bump terrain_version"
        );
        let cmds = CommandBuffer::decode(weir.cmds.words()).expect("decode weir cmds");
        terrain_resends += cmds
            .iter()
            .filter(|c| matches!(c, Command::UploadTerrain { .. }))
            .count();
    }

    let measurement = measure_interleaved_ratio(
        ROUNDS,
        || {
            for _ in 0..STEPS_PER_ROUND {
                inc.sim.step(1, 0.06).expect("inc step");
                inc.rebuild_visuals();
                std::hint::black_box(inc.encode(640, 480));
            }
        },
        || {
            for _ in 0..STEPS_PER_ROUND {
                full.sim.step(1, 0.06).expect("full step");
                full.force_full_rebuild_visuals();
                std::hint::black_box(full.encode(640, 480));
            }
        },
    );

    std::eprintln!(
        "rivers_live_tick_cost_ratio: median_ratio={:.4}x (budget <= {:.2}x) inc={:.3}ms full={:.3}ms terrain_resends={} terrain_version_bumps={}",
        measurement.median_ratio,
        MAX_RATIO,
        measurement.median_subject_ms / (STEPS_PER_ROUND as f64),
        measurement.median_reference_ms / (STEPS_PER_ROUND as f64),
        terrain_resends,
        terrain_version_bumps,
    );

    assert_eq!(
        terrain_version_bumps, 0,
        "flowing valley ticks with unchanged bed must not bump terrain_version"
    );
    assert_eq!(
        terrain_resends, 0,
        "flowing valley ticks with unchanged bed must emit 0 UploadTerrain commands, got {terrain_resends}"
    );
    if let Err(msg) = check_ratio_budget(
        &measurement,
        MAX_RATIO,
        cfg!(not(coverage)),
        "rivers_live_tick_cost_ratio",
    ) {
        panic!("{msg}");
    }
}

/// Plan acceptance (`rivers_warm_tick_allocates_nothing == 0`): after warm-up,
/// stepping the simulation and rebuilding visuals incrementally allocates zero
/// heap memory across all four river presets and through the C-ABI
/// `rivers_step` entry point.
#[test]
fn rivers_warm_tick_allocates_nothing() {
    for (kind, rain, breach, weir) in [
        (SceneKind::Valley, 0.0, false, 0.0),
        (SceneKind::DamBreak, 0.0, true, 0.0),
        (SceneKind::Weir, 0.0, false, 0.45),
        (SceneKind::Basin, 120.0, false, 0.0),
    ] {
        let sim = RiverScene::build(kind, 0.03, rain, breach, weir).expect("preset builds");
        let mut view = RiversView::new(sim);
        for _ in 0..5 {
            view.sim.step(1, 0.06).expect("warm step");
            view.rebuild_visuals();
        }
        let _ = view.encode(320, 240);
        let t0 = view.terrain_version();

        let (allocs, ()) = count_allocations(|| {
            for _ in 0..5 {
                view.sim.step(1, 0.06).expect("measured step");
                view.rebuild_visuals();
            }
        });
        assert_eq!(
            allocs, 0,
            "preset {kind:?}: warm rivers step + visuals allocated {allocs}x"
        );
        assert_eq!(
            view.terrain_version(),
            t0,
            "preset {kind:?}: warm rivers step must not bump terrain_version"
        );
    }

    // Verify warm C-ABI `rivers_step` allocates zero heap memory.
    let _guard = C_ABI_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        assert_eq!(rivers_new(0, 0.03, 0.0, 0, 0.0), 1);
        for _ in 0..5 {
            assert_eq!(rivers_step(1, 0.06), 1);
        }
        assert!(rivers_render_frame(320, 240) > 0);
        let ct0 = rivers_terrain_version();
        let (abi_allocs, ()) = count_allocations(|| {
            for _ in 0..5 {
                assert_eq!(rivers_step(1, 0.06), 1);
            }
        });
        assert_eq!(
            abi_allocs, 0,
            "warm C-ABI rivers_step allocated {abi_allocs}x"
        );
        assert_eq!(
            rivers_terrain_version(),
            ct0,
            "warm C-ABI rivers_step must not bump terrain_version"
        );
    }
}

/// Diagnostic per-phase wall-time and upload-byte breakdown across all four
/// presets (`Valley`, `DamBreak`, `Weir`, `Basin`).
#[test]
#[ignore = "print_only"]
fn rivers_live_tick_phase_breakdown() {
    use std::time::Instant;

    const FRAMES: usize = 20;
    for (name, kind, rain, breach, weir) in [
        ("Valley", SceneKind::Valley, 0.0, false, 0.0),
        ("DamBreak", SceneKind::DamBreak, 0.0, true, 0.0),
        ("Weir", SceneKind::Weir, 0.0, false, 0.45),
        ("Basin", SceneKind::Basin, 120.0, false, 0.0),
    ] {
        let mut view = RiversView::new(
            RiverScene::build(kind, 0.03, rain, breach, weir).expect("preset builds"),
        );
        for _ in 0..20 {
            view.sim.step(1, 0.06).expect("warm");
        }
        view.rebuild_visuals();
        let _ = view.encode(640, 480);

        let (mut sim_ns, mut vis_ns, mut enc_ns) = (0u128, 0u128, 0u128);
        let (mut water_bytes, mut tex_bytes, mut terrain_resends) = (0usize, 0usize, 0usize);
        let mut prev_w = view.water_mesh_version();
        let mut prev_x = view.texture_version();
        let water_mesh_sz = {
            let m = &view.scene.meshes[view.water_mesh.0 as usize];
            m.vertices.len() * 4 + m.surface.len() * 4 + m.indices.len() * 4
        };
        let dyn_tex_sz: usize = view.scene.textures[3..]
            .iter()
            .map(|t| t.pixels.len())
            .sum();

        for _ in 0..FRAMES {
            let t0 = Instant::now();
            view.sim.step(1, 0.06).expect("step");
            sim_ns += t0.elapsed().as_nanos();

            let t1 = Instant::now();
            view.rebuild_visuals();
            vis_ns += t1.elapsed().as_nanos();

            let t2 = Instant::now();
            let _ = view.encode(640, 480);
            enc_ns += t2.elapsed().as_nanos();

            if view.water_mesh_version() != prev_w {
                prev_w = view.water_mesh_version();
                water_bytes += water_mesh_sz;
            }
            if view.texture_version() != prev_x {
                prev_x = view.texture_version();
                tex_bytes += dyn_tex_sz;
            }
            let cmds = CommandBuffer::decode(view.cmds.words()).expect("decode");
            terrain_resends += cmds
                .iter()
                .filter(|c| matches!(c, Command::UploadTerrain { .. }))
                .count();
        }
        let d = FRAMES as f64 * 1e6;
        std::eprintln!(
            "rivers_phase[{name}]: sim={:.3}ms visuals={:.3}ms encode={:.3}ms water_kb/tick={:.1} tex_kb/tick={:.1} terrain_resends={}",
            sim_ns as f64 / d,
            vis_ns as f64 / d,
            enc_ns as f64 / d,
            (water_bytes as f64 / FRAMES as f64) / 1024.0,
            (tex_bytes as f64 / FRAMES as f64) / 1024.0,
            terrain_resends,
        );
    }
}
