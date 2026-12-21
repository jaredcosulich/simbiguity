//! Command-buffer verification helpers for the four-light soft-shadow test.

use simbiguity_render::pipeline::SCENE_TARGET;
use simbiguity_render::shadow::{
    MapKind, ARRAY_TARGET, CASCADE_COUNT, CASCADE_MAP_SIZE, CUBE_SIZE, FIRST_TARGET, MAP_SIZE,
};
use simbiguity_render::shadow_pass::casts_shadow;
use simbiguity_render::{
    Command, CommandBuffer, Program, Scene, TargetFormat, Uniform, MAX_SHADOWS,
};

use super::scene::{HEIGHT, WIDTH};
use crate::common::assert_no_target_feedback_loop;

/// Verifies the shared 2048² 2D shadow array (sun + spot) and two 512² shadow
/// cube targets created for the four shadow slots.
fn assert_shadow_targets(cmds: &[Command]) {
    let shadow_targets: Vec<(u32, u32, u32, TargetFormat)> = cmds
        .iter()
        .filter_map(|c| match *c {
            Command::CreateTarget {
                id,
                width,
                height,
                format: format @ (TargetFormat::ShadowMap | TargetFormat::ShadowCube),
            } => Some((id, width, height, format)),
            _ => None,
        })
        .collect();
    let expected_targets = [
        (
            ARRAY_TARGET,
            CASCADE_MAP_SIZE,
            CASCADE_MAP_SIZE,
            TargetFormat::ShadowMap,
        ),
        (
            FIRST_TARGET + 2,
            CUBE_SIZE,
            CUBE_SIZE,
            TargetFormat::ShadowCube,
        ),
        (
            FIRST_TARGET + 3,
            CUBE_SIZE,
            CUBE_SIZE,
            TargetFormat::ShadowCube,
        ),
    ];
    assert_eq!(shadow_targets.as_slice(), expected_targets.as_slice());
}

/// Verifies the two 2D array layer binds (sun + spot) and three 1024² sun
/// cascade quadrant viewports.
fn assert_sun_and_spot_views(cmds: &[Command]) {
    let layers: Vec<u32> = cmds
        .iter()
        .filter_map(|c| match *c {
            Command::BindShadowLayer { target, layer } if target == ARRAY_TARGET => Some(layer),
            _ => None,
        })
        .collect();
    assert_eq!(layers, [0, 1]);

    let rects: Vec<(u32, u32, u32, u32)> = cmds
        .iter()
        .filter_map(|c| match *c {
            Command::ViewportRect {
                x,
                y,
                width,
                height,
            } => Some((x, y, width, height)),
            _ => None,
        })
        .collect();
    assert_eq!(
        rects,
        [
            (0, 0, MAP_SIZE, MAP_SIZE),
            (MAP_SIZE, 0, MAP_SIZE, MAP_SIZE),
            (0, MAP_SIZE, MAP_SIZE, MAP_SIZE),
        ]
    );
}

/// Verifies both point shadow slots bind all six cube faces (`0..6`).
fn assert_point_cube_faces(cmds: &[Command]) {
    for slot in [2u32, 3u32] {
        let target_id = FIRST_TARGET + slot;
        let faces: Vec<u32> = cmds
            .iter()
            .filter_map(|c| match *c {
                Command::BindCubeFace { target, face } if target == target_id => Some(face),
                _ => None,
            })
            .collect();
        assert_eq!(
            faces,
            [0, 1, 2, 3, 4, 5],
            "point shadow slot {slot} must draw all six cube faces"
        );
    }
}

/// Verifies shadow depth draws across the 16 cold views (3 sun cascades +
/// 1 spot layer + 12 point cube faces), all shadow maps bind after depth draws,
/// and all shadow work finishes before the first PBR draw.
fn assert_shadow_depth_draws_and_order(cmds: &[Command], caster_count: usize) {
    let mut program = None;
    let mut depth_draws = 0usize;
    let mut last_depth_idx = 0usize;
    let mut first_pbr_draw_idx = None;
    let mut bound_shadows = Vec::new();
    let mut last_bind_shadow_idx = 0usize;

    for (idx, cmd) in cmds.iter().enumerate() {
        match *cmd {
            Command::SetProgram(p) => program = Some(p),
            Command::DrawIndexed { .. } if program == Some(Program::Depth) => {
                depth_draws += 1;
                last_depth_idx = idx;
            }
            Command::DrawIndexed { .. } if program == Some(Program::Pbr) => {
                if first_pbr_draw_idx.is_none() {
                    first_pbr_draw_idx = Some(idx);
                }
            }
            Command::BindShadow { slot, target } => {
                bound_shadows.push((slot, target));
                last_bind_shadow_idx = idx;
            }
            _ => {}
        }
    }

    let expected_views = CASCADE_COUNT + 1 + 6 + 6;
    let unculled = caster_count * expected_views;
    if cfg!(feature = "shadow-cache") {
        assert!(
            depth_draws > 0 && depth_draws < unculled,
            "expected culled cold-frame draws in (0, {unculled}), got {depth_draws}"
        );
    } else {
        assert_eq!(
            depth_draws, unculled,
            "expected {caster_count} casters across {expected_views} shadow views"
        );
    }
    assert_eq!(
        bound_shadows,
        [
            (0, ARRAY_TARGET),
            (2, FIRST_TARGET + 2),
            (3, FIRST_TARGET + 3),
        ]
    );
    let pbr_idx = first_pbr_draw_idx.unwrap_or_else(|| panic!("missing Program::Pbr draw"));
    assert!(
        last_depth_idx < last_bind_shadow_idx && last_bind_shadow_idx < pbr_idx,
        "depth draws ({last_depth_idx}) and shadow binds ({last_bind_shadow_idx}) must precede PBR ({pbr_idx})"
    );
}

/// Verifies that a warm cached frame omits static shadow target recreations and
/// cube-face / spot redraws while still binding all shadow targets before PBR.
fn assert_cached_shadow_binds_and_order(cmds: &[Command], caster_count: usize) {
    let shadow_target_creates = cmds
        .iter()
        .filter(|c| {
            matches!(
                c,
                Command::CreateTarget {
                    format: TargetFormat::ShadowMap | TargetFormat::ShadowCube,
                    ..
                }
            )
        })
        .count();
    assert_eq!(
        shadow_target_creates, 0,
        "warm cached frame must not recreate shadow targets"
    );
    let cube_binds = cmds
        .iter()
        .filter(|c| matches!(c, Command::BindCubeFace { .. }))
        .count();
    assert_eq!(
        cube_binds, 0,
        "static point lights must stay cached across camera orbit"
    );
    let spot_layer_binds = cmds
        .iter()
        .filter(|c| {
            **c == Command::BindShadowLayer {
                target: ARRAY_TARGET,
                layer: 1,
            }
        })
        .count();
    assert_eq!(
        spot_layer_binds, 0,
        "static spot light must stay cached across camera orbit"
    );

    let mut program = None;
    let mut depth_draws = 0usize;
    let mut last_depth_idx = None;
    let mut first_pbr_draw_idx = None;
    let mut bound_shadows = Vec::new();
    let mut last_bind_shadow_idx = 0usize;

    for (idx, cmd) in cmds.iter().enumerate() {
        match *cmd {
            Command::SetProgram(p) => program = Some(p),
            Command::DrawIndexed { .. } if program == Some(Program::Depth) => {
                depth_draws += 1;
                last_depth_idx = Some(idx);
            }
            Command::DrawIndexed { .. } if program == Some(Program::Pbr) => {
                if first_pbr_draw_idx.is_none() {
                    first_pbr_draw_idx = Some(idx);
                }
            }
            Command::BindShadow { slot, target } => {
                bound_shadows.push((slot, target));
                last_bind_shadow_idx = idx;
            }
            _ => {}
        }
    }

    assert!(
        depth_draws <= caster_count * CASCADE_COUNT,
        "warm frame may at most redraw sun cascades ({}), got {depth_draws}",
        caster_count * CASCADE_COUNT
    );
    assert_eq!(
        bound_shadows,
        [
            (0, ARRAY_TARGET),
            (2, FIRST_TARGET + 2),
            (3, FIRST_TARGET + 3),
        ]
    );
    let pbr_idx = first_pbr_draw_idx.unwrap_or_else(|| panic!("missing Program::Pbr draw"));
    if let Some(depth_idx) = last_depth_idx {
        assert!(
            depth_idx < last_bind_shadow_idx,
            "depth draws ({depth_idx}) must precede shadow binds ({last_bind_shadow_idx})"
        );
    }
    assert!(
        last_bind_shadow_idx < pbr_idx,
        "shadow binds ({last_bind_shadow_idx}) must precede PBR ({pbr_idx})"
    );
}

/// Verifies per-slot shadow matrix and parameter uniforms (`MapKind`, light
/// size, and map resolution) across all four shadow slots.
fn assert_slot_shadow_uniforms(cmds: &[Command], expected_sizes: [f64; MAX_SHADOWS]) {
    let expected_kinds = [
        (MapKind::Sun as u32 as f32, CASCADE_MAP_SIZE as f32),
        (MapKind::Spot as u32 as f32, MAP_SIZE as f32),
        (MapKind::Point as u32 as f32, CUBE_SIZE as f32),
        (MapKind::Point as u32 as f32, CUBE_SIZE as f32),
    ];

    for (slot, &(kind, res)) in expected_kinds.iter().enumerate() {
        let mat_u = Uniform::shadow_mat(slot);
        assert!(
            cmds.iter()
                .any(|c| matches!(*c, Command::SetUniformMat4(u, _) if u == mat_u)),
            "missing shadow matrix uniform for slot {slot}"
        );
        let params_u = Uniform::shadow_params(slot);
        let params = cmds
            .iter()
            .find_map(|c| match *c {
                Command::SetUniformVec4(u, v) if u == params_u => Some(v),
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing shadow params uniform for slot {slot}"));
        let expected_size = if slot == 0 {
            expected_sizes[slot].tan() as f32
        } else {
            expected_sizes[slot] as f32
        };
        assert!(params[0] > 0.0 && params[0].is_finite());
        assert!(
            (params[1] - expected_size).abs() <= 1e-5,
            "slot {slot} light size mismatch: got {}, expected {expected_size}",
            params[1]
        );
        assert_eq!(params[2], kind, "slot {slot} map kind mismatch");
        assert_eq!(params[3], res, "slot {slot} resolution mismatch");
    }
}

/// Verifies directional cascade uniforms and `SetLights` shadow-slot words
/// (`1.0..=4.0`).
fn assert_cascade_and_light_uniforms(cmds: &[Command]) {
    assert!(cmds
        .iter()
        .any(|c| matches!(*c, Command::SetUniformMat4(Uniform::ShadowCascadeMat1, _))));
    assert!(cmds
        .iter()
        .any(|c| matches!(*c, Command::SetUniformMat4(Uniform::ShadowCascadeMat2, _))));
    assert!(cmds.iter().any(|c| matches!(
        *c,
        Command::SetUniformVec4(Uniform::ShadowCascadeSplits, v) if (v[3] - 1.0).abs() < 1e-6
    )));
    assert!(cmds
        .iter()
        .any(|c| matches!(*c, Command::SetUniformVec4(Uniform::ShadowCascadeTexels, _))));
    assert!(cmds
        .iter()
        .any(|c| matches!(*c, Command::SetUniformVec4(Uniform::ShadowCascadeDir, _))));
    assert!(cmds
        .iter()
        .any(|c| matches!(*c, Command::SetUniformF32(Uniform::ShadowFrame, _))));

    let light_slots: Vec<f32> = cmds
        .iter()
        .find_map(|c| match c {
            Command::SetLights(lights) => Some(lights.iter().map(|l| l[14]).collect()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing Command::SetLights in four-light shadow frame"));
    assert_eq!(light_slots, [1.0, 2.0, 3.0, 4.0]);
}

/// Decodes a 1440p four-light shadow frame command buffer and checks the
/// 1440p scene target, all four shadow targets and 16 depth views, exact caster
/// draw counts, shadow uniforms, `SetLights` slot assignments, and absence of
/// render-target feedback loops.
pub fn assert_valid_four_light_shadow_frame(
    words: &[u32],
    scene: &Scene,
    expected_sizes: [f64; MAX_SHADOWS],
) {
    let cmds = CommandBuffer::decode(words)
        .unwrap_or_else(|e| panic!("four-light shadow command buffer decode failed: {e:?}"));
    assert!(cmds.iter().any(|c| {
        *c == Command::CreateTarget {
            id: SCENE_TARGET,
            width: WIDTH,
            height: HEIGHT,
            format: TargetFormat::Scene,
        }
    }));
    let caster_count = scene.nodes.iter().filter(|n| casts_shadow(n)).count();
    assert!(
        caster_count > 30 && caster_count < scene.nodes.len(),
        "expected >30 solid casters plus non-casting emissive/glass nodes, got {caster_count}/{}",
        scene.nodes.len()
    );
    assert_shadow_targets(&cmds);
    assert_sun_and_spot_views(&cmds);
    assert_point_cube_faces(&cmds);
    assert_shadow_depth_draws_and_order(&cmds, caster_count);
    assert_slot_shadow_uniforms(&cmds, expected_sizes);
    assert_cascade_and_light_uniforms(&cmds);
    assert_no_target_feedback_loop(&cmds);
}

/// Decodes a subsequent (warm-cache) 1440p four-light shadow frame command
/// buffer and verifies that static shadow targets stay cached while all shadow
/// bindings, updated penumbra uniforms, cascade uniforms, `SetLights` slot
/// words, and feedback-loop invariants hold.
pub fn assert_valid_cached_four_light_shadow_frame(
    words: &[u32],
    scene: &Scene,
    expected_sizes: [f64; MAX_SHADOWS],
) {
    if !cfg!(feature = "shadow-cache") {
        assert_valid_four_light_shadow_frame(words, scene, expected_sizes);
        return;
    }
    let cmds = CommandBuffer::decode(words)
        .unwrap_or_else(|e| panic!("four-light shadow command buffer decode failed: {e:?}"));
    assert!(cmds.iter().any(|c| {
        *c == Command::CreateTarget {
            id: SCENE_TARGET,
            width: WIDTH,
            height: HEIGHT,
            format: TargetFormat::Scene,
        }
    }));
    let caster_count = scene.nodes.iter().filter(|n| casts_shadow(n)).count();
    assert_cached_shadow_binds_and_order(&cmds, caster_count);
    assert_slot_shadow_uniforms(&cmds, expected_sizes);
    assert_cascade_and_light_uniforms(&cmds);
    assert_no_target_feedback_loop(&cmds);
}
