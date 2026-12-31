//! Decoded-command-buffer verification helpers for the 1080p volumetric clouds
//! performance budget integration test (`clouds_pass_cost_1080p`).

use simbiguity_render::clouds::{CloudLayer, CLOUD_DETAIL_VOLUME_SIZE, CLOUD_HISTORY_TARGETS};
use simbiguity_render::pipeline::{
    CLOUD_HISTORY_TARGET, CLOUD_LIT_TARGET, CLOUD_SHADOW_SIZE, CLOUD_SHADOW_TARGET, CLOUD_TARGET,
    SCENE_TARGET,
};
use simbiguity_render::{Command, CommandBuffer, Program, TargetFormat, Uniform};

use super::pass_order::assert_cloud_pass_sequence;
use super::{HALF_HEIGHT, HALF_WIDTH, HEIGHT, WIDTH};

/// Per-frame expectations for temporal half-resolution volumetric cloud passes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CloudPassExpectation {
    /// Whether this frame must emit `Command::UploadCloudDetail` (true only on
    /// the first frame encoded into a fresh `FrameBuf`).
    pub expect_detail_upload: bool,
    /// Half-resolution ping-pong target written by `Program::Clouds` (`32` or `42`).
    pub expected_write_target: u32,
    /// Half-resolution ping-pong history target sampled on unit 0 (`42` or `32`).
    pub expected_read_target: u32,
    /// Checkerboard phase packed into `Uniform::Pass[1]` (`0.0` for full-frame
    /// march, `1.0..=4.0` for 2×2 Bayer temporal reprojection).
    pub expected_checker_phase: f32,
}

impl CloudPassExpectation {
    /// Computes the expected ping-pong write/read targets and 2×2 Bayer
    /// checkerboard phase for `history_frame_index` (`0` = first frame after
    /// fresh or reset `CloudHistory`).
    pub fn for_frame(history_frame_index: usize, expect_detail_upload: bool) -> Self {
        let parity = history_frame_index % 2;
        let checker_phase = if history_frame_index == 0 {
            0.0
        } else {
            ((history_frame_index % 4) + 1) as f32
        };
        Self {
            expect_detail_upload,
            expected_write_target: CLOUD_HISTORY_TARGETS[parity],
            expected_read_target: CLOUD_HISTORY_TARGETS[1 - parity],
            expected_checker_phase: checker_phase,
        }
    }
}

/// Verifies the `1920 × 1080` HDR `SCENE_TARGET`, `128 × 128`
/// `CLOUD_SHADOW_TARGET`, `960 × 540` ping-pong `CLOUD_TARGET` /
/// `CLOUD_HISTORY_TARGET`, `1920 × 1080` `CLOUD_LIT_TARGET`, and final screen
/// viewport bind.
fn assert_1080p_cloud_targets_and_viewport(cmds: &[Command]) {
    assert!(
        cmds.contains(&Command::CreateTarget {
            id: SCENE_TARGET,
            width: WIDTH,
            height: HEIGHT,
            format: TargetFormat::Scene,
        }),
        "missing 1920x1080 Scene SCENE_TARGET declaration"
    );
    assert!(
        cmds.contains(&Command::CreateTarget {
            id: CLOUD_SHADOW_TARGET,
            width: CLOUD_SHADOW_SIZE,
            height: CLOUD_SHADOW_SIZE,
            format: TargetFormat::Color,
        }),
        "missing 128x128 CLOUD_SHADOW_TARGET declaration"
    );
    for (id, label) in [
        (CLOUD_TARGET, "CLOUD_TARGET"),
        (CLOUD_HISTORY_TARGET, "CLOUD_HISTORY_TARGET"),
    ] {
        assert!(
            cmds.contains(&Command::CreateTarget {
                id,
                width: HALF_WIDTH,
                height: HALF_HEIGHT,
                format: TargetFormat::Color,
            }),
            "missing 960x540 half-res {label} declaration"
        );
    }
    assert!(
        cmds.contains(&Command::CreateTarget {
            id: CLOUD_LIT_TARGET,
            width: WIDTH,
            height: HEIGHT,
            format: TargetFormat::Color,
        }),
        "missing 1920x1080 CLOUD_LIT_TARGET declaration"
    );
    assert!(
        cmds.windows(2)
            .any(|w| w[0] == Command::BindTarget(None) && w[1] == Command::Viewport(WIDTH, HEIGHT)),
        "missing final 1920x1080 screen viewport bind"
    );
}

/// Verifies `Command::UploadCloudDetail` is emitted once on the first frame
/// with the full `32³` RGBA8 texel volume and never re-uploaded on steady frames.
fn assert_cloud_detail_upload(cmds: &[Command], expect_upload: bool) {
    let uploads: Vec<(u32, usize)> = cmds
        .iter()
        .filter_map(|c| match c {
            Command::UploadCloudDetail { size, texels } => Some((*size, texels.len())),
            _ => None,
        })
        .collect();
    if expect_upload {
        assert_eq!(uploads.len(), 1, "expected exactly one UploadCloudDetail");
        let expected_len = (CLOUD_DETAIL_VOLUME_SIZE as usize).pow(3);
        assert_eq!(
            uploads[0],
            (CLOUD_DETAIL_VOLUME_SIZE, expected_len),
            "UploadCloudDetail dimensions mismatch"
        );
    } else {
        assert!(
            uploads.is_empty(),
            "steady-state frame must not re-upload CloudDetailVolume"
        );
    }
}

/// Verifies `CloudLayer` uniforms, `Uniform::CloudCoverage`, 3D volume bind,
/// and typed weather-map texture bind.
fn assert_cloud_uniforms_and_bindings(cmds: &[Command], cloud: &CloudLayer) {
    for (slot, val) in Uniform::CLOUDS.iter().zip(cloud.uniforms()) {
        assert!(
            cmds.contains(&Command::SetUniformVec4(*slot, val)),
            "missing cloud uniform {slot:?} = {val:?}"
        );
    }
    assert!(
        cmds.contains(&Command::SetUniformVec4(
            Uniform::CloudCoverage,
            cloud.coverage_uniform(),
        )),
        "missing Uniform::CloudCoverage"
    );
    assert!(
        cmds.contains(&Command::BindVolume(cloud.volume_id)),
        "missing BindVolume({}) for 3D cloud shape noise",
        cloud.volume_id
    );
    if let Some((tex_id, _)) = cloud.coverage_map {
        assert!(
            cmds.contains(&Command::BindProjector(tex_id.0)),
            "missing weather coverage map bind ({})",
            tex_id.0
        );
    }
}

/// Decodes a 1080p volumetric clouds frame command buffer and verifies targets,
/// cloud detail volume upload policy, uniforms/bindings, temporal checkerboard
/// ping-pong pass ordering, and zero render-target feedback loops.
pub fn assert_valid_1080p_clouds_frame(
    words: &[u32],
    cloud: &CloudLayer,
    exp: CloudPassExpectation,
) {
    let cmds = CommandBuffer::decode(words)
        .unwrap_or_else(|e| panic!("1080p clouds command buffer decode failed: {e:?}"));
    assert_1080p_cloud_targets_and_viewport(&cmds);
    assert_cloud_detail_upload(&cmds, exp.expect_detail_upload);
    assert_cloud_uniforms_and_bindings(&cmds, cloud);
    assert_cloud_pass_sequence(&cmds, exp);
    crate::common::assert_no_target_feedback_loop(&cmds);
}

/// Verifies that a clear sky (`cover = 0.0`) completely skips `CloudShadow`,
/// `Clouds`, and `CloudApply`, emits zeroed `Uniform::CloudShadow`, and still
/// encodes a valid 1080p filmic frame free of feedback loops.
pub fn assert_clear_sky_skips_cloud_passes(words: &[u32]) {
    let cmds = CommandBuffer::decode(words)
        .unwrap_or_else(|e| panic!("clear-sky command buffer decode failed: {e:?}"));
    for cmd in &cmds {
        assert!(
            !matches!(
                cmd,
                Command::FullscreenPass(
                    Program::CloudShadow | Program::Clouds | Program::CloudApply
                ) | Command::SetProgram(
                    Program::CloudShadow | Program::Clouds | Program::CloudApply
                ) | Command::BindCloudShadow(_)
            ),
            "clear sky must skip all cloud passes, found {cmd:?}"
        );
    }
    assert!(
        cmds.contains(&Command::SetUniformVec4(Uniform::CloudShadow, [0.0; 4])),
        "clear sky must zero Uniform::CloudShadow"
    );
    assert!(
        cmds.contains(&Command::FullscreenPass(Program::Tonemap)),
        "clear sky must still encode filmic Tonemap"
    );
    crate::common::assert_no_target_feedback_loop(&cmds);
}
