//! Real-time performance budget check for `simbiguity-render` 1440p (`2560 × 1440`)
//! live indirect lighting: 108 irradiance probes (`6 × 3 × 6`, 48 rays/probe =
//! 5,184 rays/frame) updating and packing their octahedral atlas plus full-frame
//! HDR filmic encoding with ground-truth ambient occlusion (`Program::Gtao`) and
//! screen-space reflections (`Program::Ssr`).
//!
//! Lives as an integration test so Cargo compiles the `simbiguity-render` library
//! crate with `[profile.dev.package.simbiguity-render] opt-level = 3`, matching
//! release speed without requiring `--release` on the whole workspace.

mod common;
mod gi_budget_support;

use simbiguity_core::timing::FramePacingStats;
use simbiguity_render::{encode_frame, CommandBuffer, FrameBuf, OrbitCamera};

use gi_budget_support::{
    assert_ceiling_dimmed, assert_ceiling_red_tint, assert_valid_1440p_gi_frame, default_gi_camera,
    GiRoom, HEIGHT, RAYS_PER_FRAME, WIDTH,
};

const BUDGET_MS: f64 = 3.0;
const FRAMES: usize = 120;

/// Primes buffer capacities with one full 1440p GI frame, verifies red bounce
/// light on the ceiling and the decoded command buffer, and returns the lit
/// ceiling irradiance for switch-off comparison.
fn warm_and_verify_initial_frame(
    room: &mut GiRoom,
    camera: &OrbitCamera,
    buf: &mut FrameBuf,
    out: &mut CommandBuffer,
) -> [f64; 3] {
    let lit_ceiling = room.ceiling_irradiance();
    assert_ceiling_red_tint(lit_ceiling);
    assert_eq!(room.step_probes(), RAYS_PER_FRAME);
    encode_frame(&room.scene, camera, WIDTH, HEIGHT, buf, out);
    assert_valid_1440p_gi_frame(out.words(), &room.scene);
    lit_ceiling
}

/// Encoding the 1440p Foyer GI scene across a live chandelier light switch
/// shades all 5,184 probe rays per frame, tints the white ceiling from the red
/// wallpaper, dims bounce light once the chandelier switches off, emits
/// `Command::UploadProbes`, `Program::Gtao`, `Program::Ssr`, and
/// `Program::Tonemap` in order at `2560 × 1440`, and stays free of
/// render-target feedback loops on every regular test run.
#[test]
fn gi_1440p_encodes_probes_gtao_and_ssr_across_light_switch() {
    let mut room = GiRoom::new();
    let mut camera = default_gi_camera();
    let mut buf = FrameBuf::new();
    let mut out = CommandBuffer::new();

    let lit_ceiling = warm_and_verify_initial_frame(&mut room, &camera, &mut buf, &mut out);

    room.set_chandelier(false);
    for _ in 0..30 {
        assert_eq!(room.step_probes(), RAYS_PER_FRAME);
    }
    assert_ceiling_dimmed(lit_ceiling, room.ceiling_irradiance());
    camera.orbit(0.02, 0.0);
    encode_frame(&room.scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
    assert_valid_1440p_gi_frame(out.words(), &room.scene);
}

/// Advisory acceptance test (`gi_frame_cost <= 3 ms`): runs per-frame CPU
/// irradiance-probe updates (108 probes × 48 rays = 5,184 rays/frame plus
/// octahedral atlas repack) and `2560 × 1440` (1440p) HDR filmic frame
/// encoding with `Program::Gtao` and `Program::Ssr` across 120 frames after
/// one warm-up frame (orbiting the camera and switching off the chandelier
/// mid-sequence so probes re-shade live and upload a fresh atlas every frame),
/// asserting raw per-frame CPU GI update + encoding p99 <= 3.0 ms and
/// max <= 3.0 ms (reporting median too). GPU execution time is not measured
/// here; calibrated for the reference machine and run in the serial
/// `realtime_budget` group.
#[test]
#[ignore = "realtime_budget"]
fn gi_frame_cost() {
    let mut room = GiRoom::new();
    let mut camera = default_gi_camera();
    let mut buf = FrameBuf::new();
    let mut out = CommandBuffer::new();

    let lit_ceiling = warm_and_verify_initial_frame(&mut room, &camera, &mut buf, &mut out);

    let stats = FramePacingStats::record(FRAMES, |frame| {
        if frame == FRAMES / 2 {
            room.set_chandelier(false);
        }
        let rays = room.step_probes();
        assert_eq!(rays, RAYS_PER_FRAME);
        camera.orbit(0.02, 0.0);
        encode_frame(&room.scene, &camera, WIDTH, HEIGHT, &mut buf, &mut out);
        assert!(!out.words().is_empty());
        std::hint::black_box(out.words().len());
    });

    assert_ceiling_dimmed(lit_ceiling, room.ceiling_irradiance());
    assert_valid_1440p_gi_frame(out.words(), &room.scene);
    std::println!("{}", stats.summary("gi_frame_cost"));
    if cfg!(not(coverage)) {
        stats
            .check_budget(BUDGET_MS, true, "gi_frame_cost")
            .unwrap_or_else(|e| panic!("{e}"));
    }
}
