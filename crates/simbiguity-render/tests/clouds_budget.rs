//! Real-time performance budget check for `simbiguity-render` 1080p (`1920 × 1080`)
//! volumetric clouds pass encoding: 2D cloud-shadow transmittance map
//! (`Program::CloudShadow`), half-resolution (`960 × 540`) temporally reprojected
//! 2×2 checkerboard volumetric ray-march (`Program::Clouds`), full-resolution
//! depth-aware composite (`Program::CloudApply`), and HDR filmic + TAA pipeline.
//!
//! Lives as an integration test so Cargo compiles the `simbiguity-render` library
//! crate with `[profile.dev.package.simbiguity-render] opt-level = 3`, matching
//! release speed without requiring `--release` on the whole workspace.
//!
//! Note: this host has no hardware GPU, so like sibling `simbiguity-render`
//! budget tests, `clouds_pass_cost_1080p` measures raw per-frame CPU volumetric
//! cloud pass + 1080p HDR frame encoding. WebGPU `timestamp-query` hardware GPU
//! timing at 1080p (`960 × 540` half-res cloud pass) is exercised in
//! `site/integration/clouds-parity.test.js`.

#![cfg(feature = "clouds")]

mod clouds_budget_support;
mod common;

use simbiguity_core::timing::FramePacingStats;
use simbiguity_render::clouds::{CloudType, CLOUD_HISTORY_TARGETS};
use simbiguity_render::{encode_frame, CommandBuffer, FrameBuf, OrbitCamera};

use clouds_budget_support::{
    assert_clear_sky_skips_cloud_passes, assert_valid_1080p_clouds_frame, default_sky_camera,
    CloudPassExpectation, CloudSkyScene, CLOUD_DT, HEIGHT, WIDTH,
};

const BUDGET_MS: f64 = 3.0;
const FRAMES: usize = 120;

/// Encodes and validates the initial 1080p cumulus warm-up frame, priming
/// `FrameBuf` / `CommandBuffer` capacities and checking the one-time `32³`
/// detail volume upload.
fn warm_and_verify_initial_frame(
    sky: &CloudSkyScene,
    camera: &OrbitCamera,
    buf: &mut FrameBuf,
    out: &mut CommandBuffer,
) {
    encode_frame(&sky.scene, camera, WIDTH, HEIGHT, buf, out);
    assert_valid_1080p_clouds_frame(
        out.words(),
        &sky.cloud_layer(),
        CloudPassExpectation::for_frame(0, true),
    );
}

/// Verifies `CloudPassExpectation::for_frame` alternates ping-pong history
/// targets (`32 <-> 42`) and cycles 2×2 Bayer checkerboard phases (`0, 2, 3,
/// 4, 1, 2`) from frame 0 through steady-state frames.
#[test]
fn cloud_pass_expectation_cycles_ping_pong_and_bayer_phases() {
    let f0 = CloudPassExpectation::for_frame(0, true);
    assert!(f0.expect_detail_upload);
    assert_eq!(f0.expected_write_target, CLOUD_HISTORY_TARGETS[0]);
    assert_eq!(f0.expected_read_target, CLOUD_HISTORY_TARGETS[1]);
    assert_eq!(f0.expected_checker_phase, 0.0);

    let expected_phases = [2.0f32, 3.0, 4.0, 1.0, 2.0];
    for (offset, &phase) in expected_phases.iter().enumerate() {
        let frame = offset + 1;
        let exp = CloudPassExpectation::for_frame(frame, false);
        assert!(!exp.expect_detail_upload);
        assert_eq!(exp.expected_write_target, CLOUD_HISTORY_TARGETS[frame % 2]);
        assert_eq!(
            exp.expected_read_target,
            CLOUD_HISTORY_TARGETS[1 - (frame % 2)]
        );
        assert_eq!(exp.expected_checker_phase, phase);
    }
}

/// Verifies `CloudSkyScene` starts at cumulus LCL (`1250 m`), preserves elapsed
/// drift across the storm transition (`500 m` cumulonimbus), zeroes cover on
/// clear sky, and restores cumulus LCL and drift state cleanly.
#[test]
fn cloud_sky_scene_transitions_preserve_drift_and_clear_sky() {
    let mut sky = CloudSkyScene::new();
    let initial = sky.cloud_layer();
    assert_eq!(initial.kind, CloudType::Cumulus);
    assert!((initial.base_m - 1250.0).abs() < 1e-6);
    assert!(initial.cover > 0.5);

    sky.step_cloud_drift(CLOUD_DT);
    sky.step_cloud_drift(CLOUD_DT);
    let drifted = sky.cloud_layer();
    assert_eq!(drifted.frame_index, 2);
    assert!(drifted.time_s > 0.0);

    sky.switch_to_storm();
    let storm = sky.cloud_layer();
    assert_eq!(storm.kind, CloudType::Cumulonimbus);
    assert!((storm.base_m - 500.0).abs() < 1e-6);
    assert_eq!(storm.frame_index, drifted.frame_index);
    assert!((storm.time_s - drifted.time_s).abs() < 1e-9);

    sky.set_clear_sky();
    assert_eq!(sky.cloud_layer().cover, 0.0);

    sky.restore_cumulus();
    let restored = sky.cloud_layer();
    assert_eq!(restored.kind, CloudType::Cumulus);
    assert!((restored.base_m - 1250.0).abs() < 1e-6);
    assert_eq!(restored.frame_index, drifted.frame_index);
    assert!((restored.time_s - drifted.time_s).abs() < 1e-9);
}

/// Encoding the 1080p volumetric clouds sky scene uploads the `32³` detail
/// volume once on frame 0, emits `CloudShadow` → `Pbr` → half-res `Clouds`
/// (`960 × 540`) → full-res `CloudApply` → `Taa` → `Tonemap` with ping-pong
/// 2×2 Bayer checkerboard phases (`0, 2, 3, 4, 1`), updates uniforms on a
/// cumulus-to-cumulonimbus storm transition, skips all cloud passes completely
/// on clear sky (`cover = 0`), resets history cleanly on clear sky, and stays
/// free of render-target feedback loops on every regular test run.
#[test]
fn clouds_1080p_encodes_shadow_temporal_march_and_clear_sky_skip() {
    let mut sky = CloudSkyScene::new();
    let mut camera = default_sky_camera();
    let mut buf = FrameBuf::new();
    let mut out = CommandBuffer::new();

    warm_and_verify_initial_frame(&sky, &camera, &mut buf, &mut out);

    // Frames 1..=4: steady-state 2x2 checkerboard temporal reprojection across
    // wind drift, gentle camera orbit, and a cumulus -> storm transition.
    for step in 1..=4 {
        if step == 3 {
            sky.switch_to_storm();
        }
        sky.step_cloud_drift(CLOUD_DT);
        camera.orbit(0.004, 0.0);
        encode_frame(&sky.scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
        assert_valid_1080p_clouds_frame(
            out.words(),
            &sky.cloud_layer(),
            CloudPassExpectation::for_frame(step, false),
        );
    }

    // Clear sky (`cover = 0`) skips all cloud passes and resets temporal history.
    sky.set_clear_sky();
    encode_frame(&sky.scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_clear_sky_skips_cloud_passes(out.words());
    assert_eq!(buf.cloud_history.frame(), 0);

    // Re-enabling clouds after clear sky marches full-frame (`checker_phase = 0`)
    // without redundantly re-uploading the cached `32³` detail volume.
    sky.restore_cumulus();
    encode_frame(&sky.scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_valid_1080p_clouds_frame(
        out.words(),
        &sky.cloud_layer(),
        CloudPassExpectation::for_frame(0, false),
    );
}

/// Advisory acceptance test (`clouds_pass_cost_1080p <= 3 ms`): encodes a
/// `1920 × 1080` (1080p) outdoor volumetric-cloud HDR filmic + TAA frame
/// (`Program::CloudShadow` 128² transmittance map, half-resolution `960 × 540`
/// temporally reprojected 2×2 checkerboard `Program::Clouds`, full-resolution
/// `Program::CloudApply`, and `SkyIbl` + typed weather map bindings) across 120
/// steady-state frames after one warm-up frame (advancing wind drift, gently
/// orbiting the camera so temporal reprojection stays active, and transitioning
/// mid-sequence from afternoon cumulus at LCL 1250 m to towering cumulonimbus
/// at LCL 500 m), asserting raw per-frame CPU encoding p99 <= 3.0 ms and
/// max <= 3.0 ms (reporting median too). GPU execution time is not measured
/// here; calibrated for the reference machine and run in the serial
/// `realtime_budget` group.
#[test]
#[ignore = "realtime_budget"]
fn clouds_pass_cost_1080p() {
    let mut sky = CloudSkyScene::new();
    let mut camera = default_sky_camera();
    let mut buf = FrameBuf::new();
    let mut out = CommandBuffer::new();

    warm_and_verify_initial_frame(&sky, &camera, &mut buf, &mut out);

    let stats = FramePacingStats::record(FRAMES, |frame| {
        if frame == FRAMES / 2 {
            sky.switch_to_storm();
        }
        sky.step_cloud_drift(CLOUD_DT);
        camera.orbit(0.004, 0.0);
        encode_frame(&sky.scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
        assert!(!out.words().is_empty());
        std::hint::black_box(out.words().len());
    });

    assert_eq!(buf.cloud_history.frame(), (FRAMES + 1) as u64);
    assert_valid_1080p_clouds_frame(
        out.words(),
        &sky.cloud_layer(),
        CloudPassExpectation::for_frame(FRAMES, false),
    );
    std::println!("{}", stats.summary("clouds_pass_cost_1080p"));
    if cfg!(not(coverage)) {
        stats
            .check_budget(BUDGET_MS, true, "clouds_pass_cost_1080p")
            .unwrap_or_else(|e| panic!("{e}"));
    }
}
