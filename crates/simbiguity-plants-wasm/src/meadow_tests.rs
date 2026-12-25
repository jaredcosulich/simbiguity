//! Acceptance tests for the Garden Beer–Lambert meadow density, frustum +
//! thinning instance count, and near-eye ground cover.

use simbiguity_math::Vec3;
use simbiguity_render::meadow::estimate_meadow_cover;
use simbiguity_render::{encode_frame, Command, CommandBuffer, FrameBuf, InstanceTransform};

use crate::presets::SceneKind;
use crate::view::GardenView;
use crate::wind::GARDEN_MAX_GRASS_INSTANCES;

/// Acceptance test (target): default camera view of Garden "Gusty meadow"
/// draws `<= 40,000` grass clump instances after frustum culling and distance
/// thinning.
#[test]
fn garden_meadow_instances() {
    let view = GardenView::new(SceneKind::MeadowGusts, u32::MAX, 0, 42).expect("view");
    let mut buf = FrameBuf::new();
    let mut cmd_buf = CommandBuffer::new();
    encode_frame(&view.scene, &view.camera, 1280, 720, &mut buf, &mut cmd_buf);
    assert!(!cmd_buf.words().is_empty());

    let cmds = CommandBuffer::decode(cmd_buf.words()).expect("decode commands");
    let mut max_grass_instances = 0usize;
    let mut saw_grass_draw = false;
    let mut in_grass_program = false;
    for cmd in &cmds {
        match cmd {
            Command::SetProgram(p) => {
                in_grass_program = *p == simbiguity_render::Program::Grass;
            }
            Command::DrawInstancedTransforms { transforms, .. } if in_grass_program => {
                saw_grass_draw = true;
                max_grass_instances = max_grass_instances.max(transforms.len());
            }
            _ => {}
        }
    }
    assert!(
        saw_grass_draw,
        "MeadowGusts must emit a Program::Grass instanced draw"
    );
    assert!(
        max_grass_instances > 1_000,
        "MeadowGusts should render a dense meadow, got only {max_grass_instances} instances"
    );
    assert!(
        max_grass_instances <= GARDEN_MAX_GRASS_INSTANCES && GARDEN_MAX_GRASS_INSTANCES <= 40_000,
        "MeadowGusts drew {max_grass_instances} clump instances, exceeding budget of {GARDEN_MAX_GRASS_INSTANCES} / 40000"
    );
}

/// Acceptance test (target): near-field ground cover within 10 m of the default
/// Garden "Gusty meadow" eye is `>= 0.90` when ray-traced through the actual
/// clump mesh and scattered instances at the default camera elevation.
#[test]
fn garden_gusty_meadow_cover_at_eye() {
    let view = GardenView::new(SceneKind::MeadowGusts, u32::MAX, 0, 42).expect("view");
    let grass = view
        .scene
        .grass
        .as_ref()
        .expect("MeadowGusts must carry a GrassLayer");
    let mesh = &view.scene.meshes[grass.mesh.0 as usize];

    let eye = view.camera.eye();
    let forward = (view.camera.target - eye)
        .normalize()
        .unwrap_or(Vec3::new(0.0, 0.0, -1.0));
    // Centre a 10 m × 10 m near-field measurement window 5 m ahead of the eye
    // (spanning 0..10 m in front of the camera).
    let win_cx = eye.x + forward.x * 5.0;
    let win_cz = eye.z + forward.z * 5.0;
    let half = 5.0;
    let origin_xz = [win_cx - half, win_cz - half];
    let span_xz = [10.0, 10.0];

    let local_transforms: Vec<InstanceTransform> = grass
        .transforms
        .iter()
        .copied()
        .filter(|t| {
            t.translation.x >= origin_xz[0] - 2.0
                && t.translation.x <= origin_xz[0] + span_xz[0] + 2.0
                && t.translation.z >= origin_xz[1] - 2.0
                && t.translation.z <= origin_xz[1] + span_xz[1] + 2.0
        })
        .collect();
    assert!(
        !local_transforms.is_empty(),
        "expected dense near-field clumps within 10 m of the MeadowGusts eye"
    );

    let cover = estimate_meadow_cover(
        mesh,
        &local_transforms,
        origin_xz,
        span_xz,
        view.camera.pitch,
        3_000,
        0x6A2D_E001,
    );
    assert!(
        cover >= 0.90,
        "Garden Gusty meadow cover within 10 m of eye was {cover:.4}, expected >= 0.90"
    );
}
