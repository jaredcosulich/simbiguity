//! Real-time performance budget check for `simbiguity-render` 1440p (`2560 × 1440`)
//! projected-image light (`LightSource::Projector`) frame encoding — a dark
//! camera-obscura room throwing a picture texture onto a movable matte screen
//! with physical illuminance, blur radius, projector shadow map, and HDR filmic
//! post-processing.
//!
//! Lives as an integration test so Cargo compiles the `simbiguity-render` library
//! crate with `[profile.dev.package.simbiguity-render] opt-level = 3`, matching
//! release speed without requiring `--release` on the whole workspace.

mod common;
mod projector_budget_support;

use simbiguity_core::timing::FramePacingStats;
use simbiguity_render::{encode_frame, CommandBuffer};

use projector_budget_support::{
    assert_valid_1440p_projector_frame, default_obscura_camera, obscura_projector_scene,
    update_obscura_optics, HEIGHT, INITIAL_BLUR, INITIAL_LUX, INITIAL_THROW, WIDE_BLUR, WIDE_LUX,
    WIDE_THROW, WIDTH,
};

const BUDGET_MS: f64 = 0.5;
const FRAMES: usize = 120;

/// Encoding the 1440p camera-obscura projected-image room across both the
/// Rayleigh-optimum 2.44 mm hole and a widened 10 mm hole emits the 2560 × 1440
/// HDR target, packed projector light intensity (`centre_candela`) and blur
/// radius, projector shadow slot, `Command::BindProjector` texture binding, and
/// zero render-target feedback loops on every regular test run.
#[test]
fn projected_image_1440p_encodes_projector_light_and_texture_binding() {
    let (mut scene, pic, screen_node) =
        obscura_projector_scene(INITIAL_LUX, INITIAL_THROW, INITIAL_BLUR);
    let mut camera = default_obscura_camera();
    let mut buf = common::new_shadow_frame_buf();
    let mut out = CommandBuffer::new();

    encode_frame(&scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_valid_1440p_projector_frame(out.words(), pic, INITIAL_LUX, INITIAL_THROW, INITIAL_BLUR);

    update_obscura_optics(&mut scene, screen_node, WIDE_LUX, WIDE_THROW, WIDE_BLUR);
    camera.orbit(0.02, 0.0);
    encode_frame(&scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_valid_1440p_projector_frame(out.words(), pic, WIDE_LUX, WIDE_THROW, WIDE_BLUR);
}

/// Advisory acceptance test (`projected_image_cost_at_1440p <= 0.5 ms`):
/// encodes a `2560 × 1440` (1440p) camera-obscura room lit by a shadowed
/// `LightSource::Projector` throwing a picture texture onto a movable matte
/// screen across 120 frames after one warm-up frame (orbiting the camera and
/// widening the pinhole / sliding the screen mid-sequence), verifying the
/// decoded projector light uniforms, `Command::BindProjector` binding, shadow
/// slot, and 1440p target setup, and asserting raw per-frame CPU encoding
/// p99 <= 0.5 ms and max <= 0.5 ms (reporting median too). GPU execution time
/// is not measured here; calibrated for the reference machine and run in the
/// serial `realtime_budget` group.
#[test]
#[ignore = "realtime_budget"]
fn projected_image_cost_at_1440p() {
    let (mut scene, pic, screen_node) =
        obscura_projector_scene(INITIAL_LUX, INITIAL_THROW, INITIAL_BLUR);
    let mut camera = default_obscura_camera();
    let mut buf = common::new_shadow_frame_buf();
    let mut out = CommandBuffer::new();

    // One warm-up frame primes FrameBuf, shadow cache, and CommandBuffer
    // capacities and verifies the full 1440p projector frame encoding.
    encode_frame(&scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_valid_1440p_projector_frame(out.words(), pic, INITIAL_LUX, INITIAL_THROW, INITIAL_BLUR);

    let stats = FramePacingStats::record(FRAMES, |frame| {
        if frame == FRAMES / 2 {
            update_obscura_optics(&mut scene, screen_node, WIDE_LUX, WIDE_THROW, WIDE_BLUR);
        }
        camera.orbit(0.02, 0.0);
        encode_frame(&scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
        assert!(!out.words().is_empty());
        std::hint::black_box(out.words().len());
    });

    assert_valid_1440p_projector_frame(out.words(), pic, WIDE_LUX, WIDE_THROW, WIDE_BLUR);
    std::println!("{}", stats.summary("projected_image_cost_at_1440p"));
    if cfg!(not(coverage)) {
        stats
            .check_budget(BUDGET_MS, true, "projected_image_cost_at_1440p")
            .unwrap_or_else(|e| panic!("{e}"));
    }
}
