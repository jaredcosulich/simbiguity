//! Real-time performance budget check for `simbiguity-render` 1080p (`1920 × 1080`)
//! physical camera post-processing: shared screen-space velocity buffer
//! (`Program::MotionBlur` base pass + `Program::Velocity` moving-object overlay),
//! 3-pass McGuire (2012) tiled motion blur (`Program::MotionBlur`), 3-pass
//! Jimenez half-resolution thin-lens depth of field (`Program::Dof`), temporal
//! anti-aliasing (`Program::Taa`), and physical lens vignetting, ISO grain, and
//! 32³ 3D colour-grading LUT compositing (`Program::Tonemap`).
//!
//! Lives as an integration test so Cargo compiles the `simbiguity-render` library
//! crate with `[profile.dev.package.simbiguity-render] opt-level = 3`, matching
//! release speed without requiring `--release` on the whole workspace.
//!
//! Note: this host has no hardware GPU, so like sibling `simbiguity-render`
//! budget tests, `dof_and_blur_cost_1080p` measures raw per-frame CPU 1080p
//! physical-camera velocity + motion blur + DOF + HDR filmic command encoding
//! (`<= 2.5 ms` p99 and max). Cross-architecture ratio regression coverage is
//! retained in `dof_and_blur_cost_1080p_ratio` (`src/pipeline.rs`).

mod common;
mod dof_budget_support;

use simbiguity_core::timing::FramePacingStats;
use simbiguity_render::{encode_frame, CommandBuffer, FrameBuf, GradingPreset, OrbitCamera};

use dof_budget_support::{
    assert_camera_off_skips_dof_and_blur, assert_valid_1080p_dof_frame, default_camera,
    CameraRigScene, DofPassExpectation, FAN_MOVING_NODE_COUNT, FRAME_DT, HEIGHT, WIDTH,
};

const BUDGET_MS: f64 = 2.5;
const FRAMES: usize = 120;

/// Encodes and verifies the initial 1080p physical-camera warm-up frame,
/// priming `FrameBuf` / `CommandBuffer` capacities and confirming the one-time
/// 32³ `DaylightFilm` grading LUT upload.
fn warm_and_verify_initial_frame(
    rig: &CameraRigScene,
    camera: &OrbitCamera,
    buf: &mut FrameBuf,
    out: &mut CommandBuffer,
) {
    encode_frame(&rig.scene, camera, WIDTH, HEIGHT, buf, out);
    assert_valid_1080p_dof_frame(
        out.words(),
        &rig.camera_post(),
        DofPassExpectation {
            expect_lut_upload: true,
            expected_moving_draws: FAN_MOVING_NODE_COUNT,
        },
    );
}

/// Verifies `CameraRigScene` starts at f/1.8, 1/30 s, ISO 400 with 8 moving
/// fan-blade nodes, advances `frame_index` on step, updates dials for the
/// slow-shutter low-light switch, and toggles grading preset and enable flags.
#[test]
fn camera_rig_scene_advances_fan_and_camera_settings() {
    let mut rig = CameraRigScene::new();
    assert_eq!(rig.moving_node_count(), FAN_MOVING_NODE_COUNT);
    let initial = rig.camera_post();
    assert!(initial.enabled);
    assert_eq!(initial.frame_index, 0);
    assert_eq!(initial.grading, GradingPreset::DaylightFilm);
    assert!((initial.lens.f_number - 1.8).abs() < 1e-9);

    rig.step_fan_and_frame(FRAME_DT);
    rig.step_fan_and_frame(FRAME_DT);
    assert_eq!(rig.camera_post().frame_index, 2);

    rig.switch_to_slow_shutter_low_light();
    let shifted = rig.camera_post();
    assert!((shifted.lens.f_number - 2.8).abs() < 1e-9);
    assert!((shifted.lens.shutter_s - 1.0 / 15.0).abs() < 1e-9);
    assert!((shifted.lens.iso - 1600.0).abs() < 1e-9);
    assert!((shifted.lens.focus_m - 3.0).abs() < 1e-9);

    rig.switch_grading(GradingPreset::Overcast);
    assert_eq!(rig.camera_post().grading, GradingPreset::Overcast);

    rig.set_camera_post_enabled(false);
    assert!(!rig.camera_post().enabled);
}

/// Encoding the 1080p physical-camera room uploads the 32³ `DaylightFilm` LUT
/// once on frame 0, emits `Pbr` → base `MotionBlur` → 8 `Velocity` blade draws
/// → 3 McGuire `MotionBlur` passes → 3 Jimenez half-res `Dof` passes → `Taa` →
/// `Tonemap` with non-zero camera lens/grade uniforms, re-uploads the 32³ LUT
/// only when the grading preset changes, skips DOF and tiled motion blur when
/// `post.camera.enabled` is false, and stays free of render-target feedback
/// loops on every regular test run.
#[test]
fn dof_and_blur_1080p_encodes_velocity_motion_blur_dof_lut_and_off_skip() {
    let mut rig = CameraRigScene::new();
    let mut camera = default_camera();
    let mut buf = FrameBuf::new();
    let mut out = CommandBuffer::new();

    warm_and_verify_initial_frame(&rig, &camera, &mut buf, &mut out);

    for step in 1..=4 {
        if step == 2 {
            rig.switch_to_slow_shutter_low_light();
        }
        let expect_lut = step == 3;
        if expect_lut {
            rig.switch_grading(GradingPreset::Overcast);
        }
        rig.step_fan_and_frame(FRAME_DT);
        camera.orbit(0.008, 0.0);
        encode_frame(&rig.scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
        assert_valid_1080p_dof_frame(
            out.words(),
            &rig.camera_post(),
            DofPassExpectation {
                expect_lut_upload: expect_lut,
                expected_moving_draws: FAN_MOVING_NODE_COUNT,
            },
        );
    }

    rig.set_camera_post_enabled(false);
    encode_frame(&rig.scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_camera_off_skips_dof_and_blur(out.words());
}

/// Switching to `GradingPreset::Neutral` disables the grading flag without
/// uploading a 32³ LUT, disabling camera post skips DOF and motion blur, and
/// re-enabling camera post restores the full 1080p velocity/motion-blur/DOF
/// pass chain cleanly.
#[test]
fn dof_and_blur_1080p_neutral_grading_and_reenable_restores_passes() {
    let mut rig = CameraRigScene::new();
    let camera = default_camera();
    let mut buf = FrameBuf::new();
    let mut out = CommandBuffer::new();

    warm_and_verify_initial_frame(&rig, &camera, &mut buf, &mut out);

    rig.switch_grading(GradingPreset::Neutral);
    rig.step_fan_and_frame(FRAME_DT);
    encode_frame(&rig.scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_valid_1080p_dof_frame(
        out.words(),
        &rig.camera_post(),
        DofPassExpectation {
            expect_lut_upload: false,
            expected_moving_draws: FAN_MOVING_NODE_COUNT,
        },
    );

    rig.set_camera_post_enabled(false);
    encode_frame(&rig.scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_camera_off_skips_dof_and_blur(out.words());

    rig.set_camera_post_enabled(true);
    rig.step_fan_and_frame(FRAME_DT);
    encode_frame(&rig.scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_valid_1080p_dof_frame(
        out.words(),
        &rig.camera_post(),
        DofPassExpectation {
            expect_lut_upload: false,
            expected_moving_draws: FAN_MOVING_NODE_COUNT,
        },
    );
}

/// Verifies `assert_valid_1080p_dof_frame` rejects a frame whose grading LUT
/// upload flag contradicts the encoded command buffer (proving the verification
/// helper catches cache/upload regressions rather than passing vacuously).
#[test]
#[should_panic(expected = "steady-state frame must not re-upload cached 3D grading LUT")]
fn dof_frame_verifier_rejects_unexpected_lut_upload() {
    let rig = CameraRigScene::new();
    let camera = default_camera();
    let mut buf = FrameBuf::new();
    let mut out = CommandBuffer::new();
    encode_frame(&rig.scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_valid_1080p_dof_frame(
        out.words(),
        &rig.camera_post(),
        DofPassExpectation {
            expect_lut_upload: false,
            expected_moving_draws: FAN_MOVING_NODE_COUNT,
        },
    );
}

/// Verifies `assert_camera_off_skips_dof_and_blur` rejects an active
/// physical-camera command buffer containing `Program::Dof` passes.
#[test]
#[should_panic(expected = "disabled physical camera must skip Program::Dof")]
fn camera_off_verifier_rejects_active_dof_frame() {
    let rig = CameraRigScene::new();
    let camera = default_camera();
    let mut buf = FrameBuf::new();
    let mut out = CommandBuffer::new();
    encode_frame(&rig.scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_camera_off_skips_dof_and_blur(out.words());
}

/// Advisory acceptance test (`dof_and_blur_cost_1080p <= 2.5 ms`): encodes a
/// `1920 × 1080` (1080p) physical-camera HDR filmic + TAA frame (shared
/// velocity buffer with 8 spinning fan-blade nodes, 3-pass McGuire tiled motion
/// blur, 3-pass Jimenez half-resolution thin-lens DOF, `cos⁴` + optical
/// vignetting, deterministic ISO grain, and 32³ colour-grading LUT) across 120
/// steady-state frames after one warm-up frame (spinning the fan, gently
/// orbiting the camera, and shifting aperture/shutter/ISO/focus mid-sequence),
/// asserting raw per-frame CPU encoding p99 <= 2.5 ms and max <= 2.5 ms
/// (reporting median too). GPU execution time is not measured here; calibrated
/// for the reference machine and run in the serial `realtime_budget` group.
#[test]
#[ignore = "realtime_budget"]
fn dof_and_blur_cost_1080p() {
    let mut rig = CameraRigScene::new();
    let mut camera = default_camera();
    let mut buf = FrameBuf::new();
    let mut out = CommandBuffer::new();

    warm_and_verify_initial_frame(&rig, &camera, &mut buf, &mut out);

    let stats = FramePacingStats::record(FRAMES, |frame| {
        if frame == FRAMES / 2 {
            rig.switch_to_slow_shutter_low_light();
        }
        rig.step_fan_and_frame(FRAME_DT);
        camera.orbit(0.008, 0.0);
        encode_frame(&rig.scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
        assert!(!out.words().is_empty());
        std::hint::black_box(out.words().len());
    });

    assert_eq!(rig.camera_post().frame_index, FRAMES as u32);
    assert_valid_1080p_dof_frame(
        out.words(),
        &rig.camera_post(),
        DofPassExpectation {
            expect_lut_upload: false,
            expected_moving_draws: FAN_MOVING_NODE_COUNT,
        },
    );
    std::println!("{}", stats.summary("dof_and_blur_cost_1080p"));
    if cfg!(not(coverage)) {
        stats
            .check_budget(BUDGET_MS, true, "dof_and_blur_cost_1080p")
            .unwrap_or_else(|e| panic!("{e}"));
    }
}
