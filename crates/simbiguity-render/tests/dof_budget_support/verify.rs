//! Decoded-command-buffer verification helpers for the 1080p physical-camera
//! depth of field and motion blur budget test (`dof_and_blur_cost_1080p`).

use simbiguity_render::pipeline::{
    DOF_BOKEH_TARGET, DOF_HALF_TARGET, DOF_LIT_TARGET, MOTION_LIT_TARGET, SCENE_TARGET,
    VELOCITY_TARGET, VEL_NEIGHBOR_TARGET, VEL_TILE_TARGET,
};
use simbiguity_render::taa::DEFAULT_SHARPEN_NATIVE;
use simbiguity_render::tonemap::GRADING_LUT_SIZE;
use simbiguity_render::{CameraPost, Command, CommandBuffer, Program, TargetFormat, Uniform};

use super::uniforms::assert_camera_uniforms;
use super::{HALF_HEIGHT, HALF_WIDTH, HEIGHT, TILE_HEIGHT, TILE_WIDTH, WIDTH};

/// Per-frame expectations for 1080p physical-camera DOF, motion blur, velocity,
/// and 32³ colour-grading LUT encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DofPassExpectation {
    /// Whether this frame must emit `Command::UploadGradingLut` (true on frame 0
    /// and whenever the active non-neutral `GradingPreset` changes).
    pub expect_lut_upload: bool,
    /// Number of moving-object indexed draws expected under `Program::Velocity`.
    pub expected_moving_draws: usize,
}

const REQUIRED_CAMERA_TARGETS: [(u32, u32, u32, TargetFormat, &str); 8] = [
    (
        SCENE_TARGET,
        WIDTH,
        HEIGHT,
        TargetFormat::Scene,
        "SCENE_TARGET",
    ),
    (
        VELOCITY_TARGET,
        WIDTH,
        HEIGHT,
        TargetFormat::Color,
        "VELOCITY_TARGET",
    ),
    (
        VEL_TILE_TARGET,
        TILE_WIDTH,
        TILE_HEIGHT,
        TargetFormat::Color,
        "VEL_TILE_TARGET",
    ),
    (
        VEL_NEIGHBOR_TARGET,
        TILE_WIDTH,
        TILE_HEIGHT,
        TargetFormat::Color,
        "VEL_NEIGHBOR_TARGET",
    ),
    (
        MOTION_LIT_TARGET,
        WIDTH,
        HEIGHT,
        TargetFormat::Color,
        "MOTION_LIT_TARGET",
    ),
    (
        DOF_HALF_TARGET,
        HALF_WIDTH,
        HALF_HEIGHT,
        TargetFormat::Color,
        "DOF_HALF_TARGET",
    ),
    (
        DOF_BOKEH_TARGET,
        HALF_WIDTH,
        HALF_HEIGHT,
        TargetFormat::Color,
        "DOF_BOKEH_TARGET",
    ),
    (
        DOF_LIT_TARGET,
        WIDTH,
        HEIGHT,
        TargetFormat::Color,
        "DOF_LIT_TARGET",
    ),
];

/// Command indices collected for each stage of the physical-camera pipeline.
#[derive(Default)]
struct PassTrace {
    pbr_idx: Option<usize>,
    motion_blur_indices: Vec<usize>,
    velocity_draw_indices: Vec<usize>,
    dof_indices: Vec<usize>,
    taa_idx: Option<usize>,
    tonemap_idx: Option<usize>,
}

impl PassTrace {
    /// Scans `cmds` and records command indices for PBR, velocity, motion-blur,
    /// DOF, TAA, and tonemap passes.
    fn collect(cmds: &[Command]) -> Self {
        let mut trace = Self::default();
        let mut program = None;
        for (idx, cmd) in cmds.iter().enumerate() {
            match *cmd {
                Command::SetProgram(p) => program = Some(p),
                Command::DrawIndexed { .. } if program == Some(Program::Pbr) => {
                    trace.pbr_idx.get_or_insert(idx);
                }
                Command::DrawIndexed { .. } if program == Some(Program::Velocity) => {
                    trace.velocity_draw_indices.push(idx);
                }
                Command::FullscreenPass(Program::MotionBlur) => trace.motion_blur_indices.push(idx),
                Command::FullscreenPass(Program::Dof) => trace.dof_indices.push(idx),
                Command::FullscreenPass(Program::Taa) => {
                    trace.taa_idx.get_or_insert(idx);
                }
                Command::FullscreenPass(Program::Tonemap) => {
                    trace.tonemap_idx.get_or_insert(idx);
                }
                _ => {}
            }
        }
        trace
    }
}

/// Verifies every 1080p physical-camera render target declaration and final
/// full-resolution screen viewport bind.
fn assert_1080p_camera_targets_and_viewport(cmds: &[Command]) {
    for (id, width, height, format, label) in REQUIRED_CAMERA_TARGETS {
        assert!(
            cmds.contains(&Command::CreateTarget {
                id,
                width,
                height,
                format,
            }),
            "missing {width}x{height} {label} declaration"
        );
    }
    assert!(
        cmds.windows(2)
            .any(|w| w[0] == Command::BindTarget(None) && w[1] == Command::Viewport(WIDTH, HEIGHT)),
        "missing final 1920x1080 screen viewport bind"
    );
}

/// Verifies `Command::UploadGradingLut` is emitted only when expected and carries
/// a full `32³` packed RGBA8 lookup cube.
fn assert_grading_lut_upload(cmds: &[Command], expect_upload: bool) {
    let uploads: Vec<(u32, usize)> = cmds
        .iter()
        .filter_map(|c| match c {
            Command::UploadGradingLut { size, texels } => Some((*size, texels.len())),
            _ => None,
        })
        .collect();
    if expect_upload {
        assert_eq!(uploads.len(), 1, "expected exactly one UploadGradingLut");
        let expected_len = (GRADING_LUT_SIZE as usize).pow(3);
        assert_eq!(
            uploads[0],
            (GRADING_LUT_SIZE, expected_len),
            "UploadGradingLut cube dimensions mismatch"
        );
    } else {
        assert!(
            uploads.is_empty(),
            "steady-state frame must not re-upload cached 3D grading LUT"
        );
    }
}

/// Verifies strict pass sequence and moving-node velocity draw count:
/// `Pbr` → base `MotionBlur` (velocity) → `Velocity` moving draws → 3 McGuire
/// `MotionBlur` passes → 3 Jimenez `Dof` passes → `Taa` → `Tonemap`.
fn assert_dof_and_blur_pass_sequence(cmds: &[Command], expected_moving_draws: usize) {
    let trace = PassTrace::collect(cmds);
    assert_eq!(
        trace.motion_blur_indices.len(),
        4,
        "expected 4 Program::MotionBlur passes (base velocity + tile + neighbor + gather)"
    );
    assert_eq!(
        trace.velocity_draw_indices.len(),
        expected_moving_draws,
        "expected {expected_moving_draws} moving-node draws under Program::Velocity"
    );
    assert_eq!(
        trace.dof_indices.len(),
        3,
        "expected 3 Program::Dof passes (prefilter + bokeh + composite)"
    );

    let pbr = trace.pbr_idx.expect("missing Program::Pbr surface draw");
    let base_vel = trace.motion_blur_indices[0];
    let first_moving = trace.velocity_draw_indices[0];
    let last_moving = *trace
        .velocity_draw_indices
        .last()
        .expect("moving draws already asserted non-empty");
    let first_mb_blur = trace.motion_blur_indices[1];
    let last_mb_blur = trace.motion_blur_indices[3];
    let first_dof = trace.dof_indices[0];
    let last_dof = trace.dof_indices[2];
    let taa = trace.taa_idx.expect("missing Program::Taa pass");
    let tonemap = trace.tonemap_idx.expect("missing Program::Tonemap pass");

    assert!(
        pbr < base_vel
            && base_vel < first_moving
            && last_moving < first_mb_blur
            && last_mb_blur < first_dof
            && last_dof < taa
            && taa < tonemap,
        "unexpected pass order: pbr={pbr}, base_vel={base_vel}, vel={first_moving}..={last_moving}, mb={first_mb_blur}..={last_mb_blur}, dof={first_dof}..={last_dof}, taa={taa}, tonemap={tonemap}"
    );
}

/// Decodes a 1080p physical-camera frame command buffer and verifies targets,
/// 32³ LUT upload caching, physical-camera uniforms, velocity/motion-blur/DOF
/// pass ordering, and zero render-target feedback loops.
pub fn assert_valid_1080p_dof_frame(words: &[u32], cam: &CameraPost, exp: DofPassExpectation) {
    let cmds = CommandBuffer::decode(words)
        .unwrap_or_else(|e| panic!("1080p DOF/blur command buffer decode failed: {e:?}"));
    assert_1080p_camera_targets_and_viewport(&cmds);
    assert_grading_lut_upload(&cmds, exp.expect_lut_upload);
    assert_camera_uniforms(&cmds, cam);
    assert_dof_and_blur_pass_sequence(&cmds, exp.expected_moving_draws);
    crate::common::assert_no_target_feedback_loop(&cmds);
}

/// Verifies that disabling `post.camera.enabled` skips all `Program::Dof` and
/// tiled motion-blur passes, zeroes `Uniform::CameraLens` and
/// `Uniform::CameraGrade`, and still encodes a valid 1080p filmic frame free of
/// render-target feedback loops.
pub fn assert_camera_off_skips_dof_and_blur(words: &[u32]) {
    let cmds = CommandBuffer::decode(words)
        .unwrap_or_else(|e| panic!("camera-off command buffer decode failed: {e:?}"));
    assert!(
        !cmds
            .iter()
            .any(|c| matches!(c, Command::FullscreenPass(Program::Dof))),
        "disabled physical camera must skip Program::Dof"
    );
    assert!(
        !cmds.iter().any(|c| matches!(
            c,
            Command::CreateTarget {
                id: VEL_TILE_TARGET | VEL_NEIGHBOR_TARGET | MOTION_LIT_TARGET | DOF_LIT_TARGET,
                ..
            }
        )),
        "disabled physical camera must not allocate motion-blur or DOF targets"
    );
    assert!(
        cmds.contains(&Command::SetUniformVec4(Uniform::CameraLens, [0.0; 4])),
        "disabled physical camera must zero Uniform::CameraLens"
    );
    assert!(
        cmds.contains(&Command::SetUniformVec4(
            Uniform::CameraGrade,
            [0.0, 0.0, 0.0, DEFAULT_SHARPEN_NATIVE]
        )),
        "disabled physical camera must zero CameraGrade LUT/grain/frame lanes while keeping native TAA sharpen"
    );
    assert!(
        cmds.contains(&Command::FullscreenPass(Program::Tonemap)),
        "disabled physical camera must still encode Program::Tonemap"
    );
    crate::common::assert_no_target_feedback_loop(&cmds);
}
