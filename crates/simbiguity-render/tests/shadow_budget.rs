//! Real-time performance budget check for `simbiguity-render` 1440p (`2560 × 1440`)
//! four-light soft shadow pass encoding (cascaded directional sun, perspective
//! spot lamp, and two six-face point cube maps across all `MAX_SHADOWS` slots).
//!
//! Lives as an integration test so Cargo compiles the `simbiguity-render` library
//! crate with `[profile.dev.package.simbiguity-render] opt-level = 3`, matching
//! release speed without requiring `--release` on the whole workspace.

mod common;
mod shadow_budget_support;

use simbiguity_core::timing::FramePacingStats;
use simbiguity_render::{encode_frame, CommandBuffer, FrameBuf};

use shadow_budget_support::scene::{
    default_shadow_camera, four_light_shadow_scene, HEIGHT, INITIAL_LIGHT_SIZES, SOFT_LIGHT_SIZES,
    WIDTH,
};
use shadow_budget_support::verify::{
    assert_valid_cached_four_light_shadow_frame, assert_valid_four_light_shadow_frame,
};

const BUDGET_MS: f64 = 3.0;
const FRAMES: usize = 120;

fn new_shadow_frame_buf() -> FrameBuf {
    #[cfg(feature = "shadow-cache")]
    {
        FrameBuf::with_shadow_cache()
    }
    #[cfg(not(feature = "shadow-cache"))]
    {
        FrameBuf::new()
    }
}

/// Encoding the 1440p four-light soft-shadow room across both sharp and soft
/// light-size settings emits all four shadow slots (3-cascade sun, spot, and
/// two 6-face point cubes), skips non-casting bulbs and glass, binds all maps
/// before PBR shading, and stays free of target feedback loops on every regular
/// test run.
#[test]
fn four_light_shadow_pass_1440p_encodes_all_four_shadow_maps() {
    let mut scene = four_light_shadow_scene(INITIAL_LIGHT_SIZES);
    let mut camera = default_shadow_camera();
    let mut buf = new_shadow_frame_buf();
    let mut out = CommandBuffer::new();

    encode_frame(&scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_valid_four_light_shadow_frame(out.words(), &scene, INITIAL_LIGHT_SIZES);

    for (sh, size) in scene.shadows.iter_mut().zip(SOFT_LIGHT_SIZES) {
        sh.size = size;
    }
    camera.orbit(0.02, 0.0);
    encode_frame(&scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_valid_cached_four_light_shadow_frame(out.words(), &scene, SOFT_LIGHT_SIZES);
}

/// Advisory acceptance test (`shadow_pass_cost_four_lights <= 3 ms`): encodes a
/// `2560 × 1440` (1440p) room with all four shadow-casting light slots active
/// (cascaded directional sun through a 9-pane window, overhead spot lamp,
/// hanging bulb over a chair, and bare bulb inside an iron lattice cube — 16
/// shadow depth views per frame) across 120 frames after one warm-up frame
/// while orbiting the camera and widening penumbra light sizes mid-sequence,
/// asserting raw per-frame CPU encoding p99 <= 3.0 ms and max <= 3.0 ms
/// (reporting median too). GPU execution time is not measured here; calibrated
/// for the reference machine and run in the serial `realtime_budget` group.
#[test]
#[ignore = "realtime_budget"]
fn shadow_pass_cost_four_lights() {
    let mut scene = four_light_shadow_scene(INITIAL_LIGHT_SIZES);
    let mut camera = default_shadow_camera();
    let mut buf = new_shadow_frame_buf();
    let mut out = CommandBuffer::new();

    // One warm-up frame primes FrameBuf and CommandBuffer capacities and
    // verifies all four shadow targets, 16 depth views, and shader bindings.
    encode_frame(&scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_valid_four_light_shadow_frame(out.words(), &scene, INITIAL_LIGHT_SIZES);

    let stats = FramePacingStats::record(FRAMES, |frame| {
        if frame == FRAMES / 2 {
            for (sh, size) in scene.shadows.iter_mut().zip(SOFT_LIGHT_SIZES) {
                sh.size = size;
            }
        }
        camera.orbit(0.02, 0.0);
        encode_frame(&scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
        assert!(!out.words().is_empty());
        std::hint::black_box(out.words().len());
    });

    assert_valid_cached_four_light_shadow_frame(out.words(), &scene, SOFT_LIGHT_SIZES);
    std::println!("{}", stats.summary("shadow_pass_cost_four_lights"));
    if cfg!(not(coverage)) {
        stats
            .check_budget(BUDGET_MS, true, "shadow_pass_cost_four_lights")
            .unwrap_or_else(|e| panic!("{e}"));
    }
}
