//! Acceptance tests for shadow-map caching and per-view caster culling in the
//! Flagship Period Room (`FlagshipView` at 1440×900).

use simbiguity_render::{Command, CommandBuffer, Program, TargetFormat};
use simbiguity_render_wasm::flagship::FlagshipView;
use simbiguity_render_wasm::flagship_scene::{FlagshipPreset, FlagshipViewMode, DEFAULT_SEED};

struct ShadowFrameCounts {
    depth_draws: usize,
    target_creates: usize,
    flat_layers: Vec<u32>,
    cube_faces: Vec<(u32, u32)>,
    shadow_binds: usize,
}

fn count_shadow_ops(words: &[u32]) -> ShadowFrameCounts {
    let cmds = CommandBuffer::decode(words).expect("valid command buffer");
    let mut program = None;
    let mut in_shadow_target = false;
    let mut depth_draws = 0usize;
    let mut target_creates = 0usize;
    let mut flat_layers = Vec::new();
    let mut cube_faces = Vec::new();
    let mut shadow_binds = 0usize;
    for cmd in cmds {
        match cmd {
            Command::SetProgram(p) => program = Some(p),
            Command::BindShadowLayer { layer, .. } => {
                in_shadow_target = true;
                flat_layers.push(layer);
            }
            Command::BindCubeFace { target, face } => {
                in_shadow_target = true;
                cube_faces.push((target, face));
            }
            Command::BindTarget(_) => {
                in_shadow_target = false;
            }
            Command::DrawIndexed { .. } | Command::DrawInstancedTransforms { .. }
                if in_shadow_target
                    && matches!(program, Some(Program::Depth | Program::InstancedDepth)) =>
            {
                depth_draws += 1;
            }
            Command::CreateTarget {
                format: TargetFormat::ShadowMap | TargetFormat::ShadowCube,
                ..
            } => {
                target_creates += 1;
            }
            Command::BindShadow { .. } => shadow_binds += 1,
            _ => {}
        }
    }
    ShadowFrameCounts {
        depth_draws,
        target_creates,
        flat_layers,
        cube_faces,
        shadow_binds,
    }
}

/// Acceptance test (`target`, ≤ 30): second frame of the Flagship Period Room
/// at 1440×900 with no motion emits ≤ 30 shadow draws (0 expected) while still
/// binding every active shadow target for PBR sampling.
#[test]
fn flagship_static_frame_shadow_draws() {
    let mut view =
        FlagshipView::new_for_bake(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
    let cold = count_shadow_ops(view.encode(1440, 900));
    assert!(cold.depth_draws > 0, "cold frame must populate shadow maps");
    assert!(cold.target_creates >= 2);
    assert!(cold.shadow_binds >= 2);

    let warm = count_shadow_ops(view.encode(1440, 900));
    assert_eq!(warm.target_creates, 0, "static frame must keep targets");
    assert_eq!(
        warm.shadow_binds, cold.shadow_binds,
        "static frame must still bind every cached shadow target"
    );
    assert!(
        warm.depth_draws <= 30,
        "flagship_static_frame_shadow_draws = {}, target <= 30",
        warm.depth_draws
    );
    assert_eq!(warm.depth_draws, 0);
}

/// Acceptance test (`target`, ≤ 600): walking forward through the Flagship Period
/// Room at 1440×900 with the cloth curtain breeze active keeps per-frame shadow
/// draws at or below 600.
#[test]
fn flagship_walking_frame_shadow_draws() {
    let mut view =
        FlagshipView::new_for_bake(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
    let _ = view.encode(1440, 900);

    let mut max_draws = 0usize;
    let mut total_draws = 0usize;
    let frames = 20usize;
    for _ in 0..frames {
        view.step(1.0, 0.0, 1.0 / 60.0);
        let stats = count_shadow_ops(view.encode(1440, 900));
        assert_eq!(
            stats.target_creates, 0,
            "walking must not recreate shadow targets"
        );
        max_draws = max_draws.max(stats.depth_draws);
        total_draws += stats.depth_draws;
    }
    let avg_draws = total_draws as f64 / frames as f64;
    assert!(
        max_draws <= 600,
        "flagship_walking_frame_shadow_draws max={max_draws} avg={avg_draws:.1}, target <= 600"
    );
}

/// Dragging the lamp dimmer updates only that lamp's cube shadow map, moving
/// the carried box updates only affected views, and switching presets from
/// Noon to Lamplight invalidates and rebuilds every map once.
#[test]
fn flagship_dimmer_carried_box_and_preset_switch_invalidation() {
    let mut view = FlagshipView::new_for_bake(
        FlagshipPreset::Lamplight,
        FlagshipViewMode::Room,
        DEFAULT_SEED,
    );
    let cold = count_shadow_ops(view.encode(1440, 900));
    assert!(cold.depth_draws > 0);
    let warm = count_shadow_ops(view.encode(1440, 900));
    assert_eq!(warm.depth_draws, 0);

    // Dimming lamp 0 (pendant) updates only slot 0's cube target, leaving other lamps cached.
    view.room.set_light_scales([0.7, 1.0, 1.0, 1.0], 1.0);
    let dimmed = count_shadow_ops(view.encode(1440, 900));
    assert!(dimmed.depth_draws > 0, "dimmed lamp must redraw its cube");
    assert!(
        dimmed.flat_layers.is_empty(),
        "flat window layer must remain cached when dimming pendant lamp"
    );
    let touched_cube_targets: std::collections::BTreeSet<u32> =
        dimmed.cube_faces.iter().map(|&(t, _)| t).collect();
    assert_eq!(
        touched_cube_targets.len(),
        1,
        "only the dimmed lamp's cube target should redraw, got {touched_cube_targets:?}"
    );
    assert_eq!(count_shadow_ops(view.encode(1440, 900)).depth_draws, 0);

    // Carrying the writing box invalidates only the views seeing its old/new bounds.
    view.room.set_carried_box(0.5);
    let carried = count_shadow_ops(view.encode(1440, 900));
    assert!(
        carried.depth_draws > 0 && carried.depth_draws < cold.depth_draws,
        "carrying box should redraw only affected shadow views ({} vs cold {})",
        carried.depth_draws,
        cold.depth_draws
    );
    assert_eq!(count_shadow_ops(view.encode(1440, 900)).depth_draws, 0);

    // Switching preset from Lamplight -> Noon invalidates and rebuilds every map once.
    view.set_preset(FlagshipPreset::Noon);
    let switched = count_shadow_ops(view.encode(1440, 900));
    assert!(
        switched.target_creates >= 2,
        "preset switch must invalidate and recreate shadow targets"
    );
    assert!(switched.depth_draws > 0);
    assert_eq!(
        count_shadow_ops(view.encode(1440, 900)).depth_draws,
        0,
        "frame after preset switch must settle back to 0 draws"
    );
}
