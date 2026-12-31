//! Real-time performance budget check for `simbiguity-render` 1440p (`2560 × 1440`)
//! eight-light 8-band spectral shading (`Scene::shade_spectral` + `encode_frame`
//! across 23 historical pigment swatches, the `lamplight_greens` metameric pair,
//! and 8 spectral lights).
//!
//! Lives as an integration test so Cargo compiles the `simbiguity-render` library
//! crate with `[profile.dev.package.simbiguity-render] opt-level = 3`, matching
//! release speed without requiring `--release` on the whole workspace.

mod common;
mod spectral_budget_support;

use simbiguity_core::timing::FramePacingStats;
use simbiguity_render::{encode_frame, CommandBuffer, FrameBuf};

use spectral_budget_support::{
    apply_light_spectra, assert_metamer_split, assert_valid_1440p_spectral_frame, daylight_spectra,
    default_spectral_camera, lamplight_spectra, spectral_studio_scene, HEIGHT, PLAIN_WALL_COLOR,
    WIDTH,
};

const BUDGET_MS: f64 = 1.0;
const FRAMES: usize = 120;

/// Encoding the 1440p eight-light spectral studio across both warm 2200 K
/// lamplight and D65 daylight spectra shades all 25 spectral swatches while
/// leaving plain RGB walls untouched, packs all 8 spectral light tints into
/// `Command::SetLights`, splits the metameric green pair wider under daylight
/// than under lamplight in the emitted `Uniform::Color` draws, and stays free
/// of render-target feedback loops on every regular test run.
#[test]
fn spectral_shading_1440p_encodes_eight_lights_and_metamer_split() {
    let lamp = lamplight_spectra();
    let day = daylight_spectra();
    let mut studio = spectral_studio_scene(&lamp);
    let mut camera = default_spectral_camera();
    let mut buf = FrameBuf::new();
    let mut out = CommandBuffer::new();

    assert_eq!(studio.scene.shade_spectral(), studio.spectral_surface_count);
    assert_eq!(
        studio.scene.node(studio.plain_wall).material.color,
        PLAIN_WALL_COLOR
    );
    let lamp_diff = studio.metamer_diff();
    encode_frame(&studio.scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_valid_1440p_spectral_frame(out.words(), &studio, &lamp);

    apply_light_spectra(&mut studio.scene, &day);
    assert_eq!(studio.scene.shade_spectral(), studio.spectral_surface_count);
    assert_eq!(
        studio.scene.node(studio.plain_wall).material.color,
        PLAIN_WALL_COLOR
    );
    let day_diff = studio.metamer_diff();
    assert_metamer_split(lamp_diff, day_diff);
    camera.orbit(0.02, 0.0);
    encode_frame(&studio.scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_valid_1440p_spectral_frame(out.words(), &studio, &day);
}

/// Advisory acceptance test (`spectral_shading_cost_at_1440p <= 1.0 ms`): runs
/// per-frame 8-band spectral shading (`Scene::shade_spectral`) and `2560 × 1440`
/// (1440p) HDR filmic frame encoding on a studio with 8 spectral lights and 25
/// spectral pigment surfaces (all 23 historical pigments plus the metameric
/// green pair) across 120 frames after one warm-up frame (orbiting the camera
/// and switching all 8 lights from 2200 K lamplight to daylight mid-sequence),
/// verifying all 8 packed light tints, metameric splitting, 1440p HDR targets,
/// and asserting raw per-frame CPU spectral shading + encoding p99 <= 1.0 ms
/// and max <= 1.0 ms (reporting median too). GPU execution time is not measured
/// here; calibrated for the reference machine and run in the serial
/// `realtime_budget` group.
#[test]
#[ignore = "realtime_budget"]
fn spectral_shading_cost_at_1440p() {
    let lamp = lamplight_spectra();
    let day = daylight_spectra();
    let mut studio = spectral_studio_scene(&lamp);
    let mut camera = default_spectral_camera();
    let mut buf = FrameBuf::new();
    let mut out = CommandBuffer::new();

    // One warm-up frame primes FrameBuf and CommandBuffer capacities and
    // verifies the full 1440p eight-light spectral command stream under lamplight.
    assert_eq!(studio.scene.shade_spectral(), studio.spectral_surface_count);
    let lamp_diff = studio.metamer_diff();
    encode_frame(&studio.scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_valid_1440p_spectral_frame(out.words(), &studio, &lamp);

    let expected_surfaces = studio.spectral_surface_count;
    let stats = FramePacingStats::record(FRAMES, |frame| {
        if frame == FRAMES / 2 {
            apply_light_spectra(&mut studio.scene, &day);
        }
        let shaded = studio.scene.shade_spectral();
        assert_eq!(shaded, expected_surfaces);
        camera.orbit(0.02, 0.0);
        encode_frame(&studio.scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
        assert!(!out.words().is_empty());
        std::hint::black_box(out.words().len());
    });

    let day_diff = studio.metamer_diff();
    assert_metamer_split(lamp_diff, day_diff);
    assert_valid_1440p_spectral_frame(out.words(), &studio, &day);
    std::println!("{}", stats.summary("spectral_shading_cost_at_1440p"));
    if cfg!(not(coverage)) {
        stats
            .check_budget(BUDGET_MS, true, "spectral_shading_cost_at_1440p")
            .unwrap_or_else(|e| panic!("{e}"));
    }
}
