//! Decoded-command-buffer verification helpers for the 1440p eight-light
//! 8-band spectral shading performance budget integration test.

use simbiguity_colour::{Bands, Spectrum};
use simbiguity_render::pipeline::SCENE_TARGET;
use simbiguity_render::spectral::light_tint;
use simbiguity_render::{Command, CommandBuffer, Program, TargetFormat, Uniform, MAX_LIGHTS};

use super::{SpectralStudio, HEIGHT, WIDTH};

/// Verifies the 2560 × 1440 HDR `SCENE_TARGET` declaration, final full-res
/// screen viewport bind, and `Program::Tonemap` fullscreen pass.
fn assert_1440p_targets_and_tonemap(cmds: &[Command]) {
    assert!(
        cmds.contains(&Command::CreateTarget {
            id: SCENE_TARGET,
            width: WIDTH,
            height: HEIGHT,
            format: TargetFormat::Scene,
        }),
        "missing 2560x1440 SCENE_TARGET declaration"
    );
    assert!(
        cmds.windows(2)
            .any(|w| w[0] == Command::BindTarget(None) && w[1] == Command::Viewport(WIDTH, HEIGHT)),
        "missing final 2560x1440 screen viewport bind"
    );
    assert!(
        cmds.contains(&Command::FullscreenPass(Program::Tonemap)),
        "missing Program::Tonemap pass"
    );
}

/// Verifies `Command::SetLights` carries all `MAX_LIGHTS` (8) lights with RGB
/// tints matching `light_tint(&Bands::from_spectrum(spec))` for every light.
fn assert_spectral_light_tints(cmds: &[Command], expected_spectra: &[Spectrum; MAX_LIGHTS]) {
    let packed_lights = cmds
        .iter()
        .find_map(|c| match c {
            Command::SetLights(lights) => Some(lights),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing Command::SetLights in 1440p spectral frame"));
    assert_eq!(
        packed_lights.len(),
        MAX_LIGHTS,
        "expected all {MAX_LIGHTS} spectral lights in Command::SetLights"
    );
    for (i, (packed, spec)) in packed_lights
        .iter()
        .zip(expected_spectra.iter())
        .enumerate()
    {
        let want = light_tint(&Bands::from_spectrum(spec));
        for k in 0..3 {
            let got = f64::from(packed[4 + k]);
            assert!(
                (got - want[k]).abs() <= 1e-5,
                "light {i} channel {k} tint mismatch: got {got}, expected {}",
                want[k]
            );
        }
    }
}

/// Checks that `color` appears in at least one `Uniform::Color` command in
/// `cmds` within floating-point tolerance.
fn assert_color_drawn(cmds: &[Command], expected: [f32; 3], label: &str) {
    let found = cmds.iter().any(|c| match *c {
        Command::SetUniformVec4(Uniform::Color, v) => {
            (v[0] - expected[0]).abs() <= 1e-5
                && (v[1] - expected[1]).abs() <= 1e-5
                && (v[2] - expected[2]).abs() <= 1e-5
        }
        _ => false,
    });
    assert!(
        found,
        "missing Uniform::Color for {label} ({expected:?}) in 1440p spectral frame"
    );
}

/// Asserts that the metameric green pair splits strictly wider under daylight
/// than under 2200 K lamplight and exceeds a visible channel-difference floor.
pub fn assert_metamer_split(lamp_diff: f32, day_diff: f32) {
    assert!(
        lamp_diff < day_diff && day_diff > 0.005,
        "metameric greens must split wider under daylight than 2200 K lamplight: lamp={lamp_diff}, day={day_diff}"
    );
}

/// Decodes a 1440p 8-light spectral studio command buffer and verifies:
/// - `2560 × 1440` HDR `SCENE_TARGET`, `Program::Tonemap`, and final screen bind
/// - all `MAX_LIGHTS` (8) lights in `Command::SetLights` match the expected
///   8-band spectral `light_tint` colours
/// - both metameric swatches' spectrally shaded albedos are emitted via
///   `Uniform::Color`
/// - zero render-target feedback loops.
pub fn assert_valid_1440p_spectral_frame(
    words: &[u32],
    studio: &SpectralStudio,
    expected_spectra: &[Spectrum; MAX_LIGHTS],
) {
    let cmds = CommandBuffer::decode(words)
        .unwrap_or_else(|e| panic!("1440p spectral command buffer decode failed: {e:?}"));
    assert_1440p_targets_and_tonemap(&cmds);
    assert_spectral_light_tints(&cmds, expected_spectra);
    assert_color_drawn(
        &cmds,
        studio.scene.node(studio.metamer_a).material.color,
        "metamer_a",
    );
    assert_color_drawn(
        &cmds,
        studio.scene.node(studio.metamer_b).material.color,
        "metamer_b",
    );
    crate::common::assert_no_target_feedback_loop(&cmds);
}
