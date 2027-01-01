//! Real-time performance budget check for `simbiguity-render` 1440p (`2560 × 1440`)
//! night-vision HDR filmic frame encoding (`Post::filmic().with_vision(true)`
//! with fixed-step `Eye` dark/light adaptation and per-frame `Uniform::Vision`
//! emission on a 24-patch colour-chart moonlit room).
//!
//! Lives as an integration test so Cargo compiles the `simbiguity-render` library
//! crate with `[profile.dev.package.simbiguity-render] opt-level = 3`, matching
//! release speed without requiring `--release` on the whole workspace.

mod common;
mod vision_budget_support;

use simbiguity_core::timing::FramePacingStats;
use simbiguity_render::{encode_frame, CommandBuffer, Eye, FrameBuf};

use vision_budget_support::{
    assert_valid_1440p_vision_frame, default_night_camera, night_vision_room_scene,
    scene_average_luminance, switch_on_bedside_lamp, HALL_NITS, HEIGHT, MOONLIGHT_LUX, STEP_S,
    WIDTH,
};

const BUDGET_MS: f64 = 0.5;
const FRAMES: usize = 120;

/// Encoding the 1440p moonlit colour-chart room with night vision on emits the
/// `2560 × 1440` HDR target, `Uniform::Exposure`, and non-zero `Uniform::Vision`
/// carrying `1 / exposure` and `pixels_per_degree`, tracks `Eye` dark and light
/// adaptation across moonlight and bedside-lamp steps, zeroes `Uniform::Vision`
/// when vision is switched off, and stays free of render-target feedback loops
/// on every regular test run.
#[test]
fn vision_stage_1440p_encodes_vision_uniform_and_adaptation() {
    let mut eye = Eye::adapted_to(HALL_NITS);
    let initial_ev = eye.ev100();
    let mut scene = night_vision_room_scene(MOONLIGHT_LUX, initial_ev);
    let mut camera = default_night_camera();
    let mut buf = FrameBuf::new();
    let mut out = CommandBuffer::new();

    encode_frame(&scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_valid_1440p_vision_frame(out.words(), scene.ev100, camera.fov_y, true);

    let moon_lum = scene_average_luminance(MOONLIGHT_LUX, false);
    let lamp_lum = scene_average_luminance(MOONLIGHT_LUX, true);
    assert!(
        moon_lum > 0.0 && lamp_lum > moon_lum,
        "bedside lamp must raise room luminance above moonlight: moon={moon_lum}, lamp={lamp_lum}"
    );
    for _ in 0..60 {
        eye.step(moon_lum, STEP_S);
    }
    scene.ev100 = eye.ev100();
    assert!(
        scene.ev100 < initial_ev,
        "dark adaptation must lower EV100 from {initial_ev}, got {}",
        scene.ev100
    );
    camera.orbit(0.02, 0.0);
    encode_frame(&scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_valid_1440p_vision_frame(out.words(), scene.ev100, camera.fov_y, true);

    let mut dark_eye = Eye::adapted_to(moon_lum);
    let dark_ev = dark_eye.ev100();
    switch_on_bedside_lamp(&mut scene);
    for _ in 0..60 {
        dark_eye.step(lamp_lum, STEP_S);
    }
    scene.ev100 = dark_eye.ev100();
    assert!(
        scene.ev100 > dark_ev,
        "switching on the bedside lamp must raise EV100 from {dark_ev}, got {}",
        scene.ev100
    );
    encode_frame(&scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_valid_1440p_vision_frame(out.words(), scene.ev100, camera.fov_y, true);

    scene.post.vision = false;
    encode_frame(&scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_valid_1440p_vision_frame(out.words(), scene.ev100, camera.fov_y, false);
}

/// Advisory acceptance test (`vision_stage_cost_at_1440p <= 0.5 ms`): encodes a
/// `2560 × 1440` (1440p) HDR filmic night-vision colour-chart room with fixed-step
/// `Eye` adaptation (stepping from a 50 cd/m² lamplit hall into 0.1 lux moonlight
/// and switching on a 100 lm bedside lamp mid-sequence) across 120 frames after
/// one warm-up frame, verifying the decoded `Uniform::Vision`, `Uniform::Exposure`,
/// `Program::Tonemap`, and 1440p HDR targets, and asserting raw per-frame CPU
/// encoding p99 <= 0.5 ms and max <= 0.5 ms (reporting median too). GPU execution
/// time is not measured here; calibrated for the reference machine and run in the
/// serial `realtime_budget` group.
#[test]
#[ignore = "realtime_budget"]
fn vision_stage_cost_at_1440p() {
    let mut eye = Eye::adapted_to(HALL_NITS);
    let mut scene = night_vision_room_scene(MOONLIGHT_LUX, eye.ev100());
    let mut camera = default_night_camera();
    let mut buf = FrameBuf::new();
    let mut out = CommandBuffer::new();

    let mut target_lum = scene_average_luminance(MOONLIGHT_LUX, false);

    // One warm-up frame primes FrameBuf and CommandBuffer capacities and
    // verifies the full 1440p HDR + night-vision command stream.
    encode_frame(&scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_valid_1440p_vision_frame(out.words(), scene.ev100, camera.fov_y, true);

    let stats = FramePacingStats::record(FRAMES, |frame| {
        if frame == FRAMES / 2 {
            switch_on_bedside_lamp(&mut scene);
            target_lum = scene_average_luminance(MOONLIGHT_LUX, true);
        }
        eye.step(target_lum, STEP_S);
        scene.ev100 = eye.ev100();
        camera.orbit(0.02, 0.0);
        encode_frame(&scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
        assert!(!out.words().is_empty());
        std::hint::black_box(out.words().len());
    });

    assert_valid_1440p_vision_frame(out.words(), scene.ev100, camera.fov_y, true);
    std::println!("{}", stats.summary("vision_stage_cost_at_1440p"));
    if cfg!(not(coverage)) {
        stats
            .check_budget(BUDGET_MS, true, "vision_stage_cost_at_1440p")
            .unwrap_or_else(|e| panic!("{e}"));
    }
}
