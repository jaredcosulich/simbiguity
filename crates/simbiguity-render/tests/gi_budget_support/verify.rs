//! Decoded-command-buffer verification helpers for the 1440p indirect-light
//! (probes + GTAO + SSR) performance budget integration test.

use simbiguity_render::pipeline::{AO_TARGET, GI_LIT_TARGET, SCENE_TARGET};
use simbiguity_render::{
    Command, CommandBuffer, Probes, Program, Scene, ScreenGi, TargetFormat, Uniform,
};

use super::{HEIGHT, WIDTH};

/// Verifies the `2560 × 1440` HDR `SCENE_TARGET` (`TargetFormat::GiScene`),
/// `AO_TARGET`, and `GI_LIT_TARGET` declarations and the final full-resolution
/// screen viewport bind.
fn assert_1440p_targets_and_viewport(cmds: &[Command]) {
    assert!(
        cmds.contains(&Command::CreateTarget {
            id: SCENE_TARGET,
            width: WIDTH,
            height: HEIGHT,
            format: TargetFormat::GiScene,
        }),
        "missing 2560x1440 GiScene SCENE_TARGET declaration"
    );
    assert!(
        cmds.contains(&Command::CreateTarget {
            id: AO_TARGET,
            width: WIDTH,
            height: HEIGHT,
            format: TargetFormat::Color,
        }),
        "missing 2560x1440 AO_TARGET declaration"
    );
    assert!(
        cmds.contains(&Command::CreateTarget {
            id: GI_LIT_TARGET,
            width: WIDTH,
            height: HEIGHT,
            format: TargetFormat::Color,
        }),
        "missing 2560x1440 GI_LIT_TARGET declaration"
    );
    assert!(
        cmds.windows(2)
            .any(|w| w[0] == Command::BindTarget(None) && w[1] == Command::Viewport(WIDTH, HEIGHT)),
        "missing final 2560x1440 screen viewport bind"
    );
}

/// Verifies pass ordering (`Program::Pbr` → `Program::Gtao` → `Program::Ssr` →
/// `Program::Tonemap`) and that GTAO and SSR bind their dedicated targets.
fn assert_gi_pass_order(cmds: &[Command]) {
    let mut program = None;
    let mut bound = None;
    let mut pbr_idx = None;
    let mut gtao_idx = None;
    let mut ssr_idx = None;
    let mut tonemap_idx = None;

    for (idx, cmd) in cmds.iter().enumerate() {
        match *cmd {
            Command::SetProgram(p) => program = Some(p),
            Command::BindTarget(t) => bound = t,
            Command::DrawIndexed { .. } if program == Some(Program::Pbr) => {
                pbr_idx.get_or_insert(idx);
            }
            Command::FullscreenPass(Program::Gtao) => {
                assert_eq!(bound, Some(AO_TARGET), "GTAO must render into AO_TARGET");
                gtao_idx.get_or_insert(idx);
            }
            Command::FullscreenPass(Program::Ssr) => {
                assert_eq!(
                    bound,
                    Some(GI_LIT_TARGET),
                    "SSR must render into GI_LIT_TARGET"
                );
                ssr_idx.get_or_insert(idx);
            }
            Command::FullscreenPass(Program::Tonemap) => {
                tonemap_idx.get_or_insert(idx);
            }
            _ => {}
        }
    }

    let pbr = pbr_idx.unwrap_or_else(|| panic!("missing Program::Pbr draw in 1440p GI frame"));
    let gtao = gtao_idx.unwrap_or_else(|| panic!("missing Program::Gtao pass in 1440p GI frame"));
    let ssr = ssr_idx.unwrap_or_else(|| panic!("missing Program::Ssr pass in 1440p GI frame"));
    let tonemap =
        tonemap_idx.unwrap_or_else(|| panic!("missing Program::Tonemap pass in 1440p GI frame"));
    assert!(
        pbr < gtao && gtao < ssr && ssr < tonemap,
        "expected Pbr ({pbr}) < Gtao ({gtao}) < Ssr ({ssr}) < Tonemap ({tonemap})"
    );
}

/// Verifies `Command::UploadProbes` dimensions and finite non-zero irradiance
/// texels against the attached probe grid.
fn assert_probe_atlas_upload(cmds: &[Command], probes: &Probes) {
    let (expected_w, expected_h) = probes.atlas_size();
    let uploaded = cmds.iter().find_map(|c| match c {
        Command::UploadProbes {
            width,
            height,
            texels,
        } => Some((*width, *height, texels)),
        _ => None,
    });
    let (w, h, texels) =
        uploaded.unwrap_or_else(|| panic!("missing Command::UploadProbes after probe update"));
    assert_eq!(
        (w, h),
        (expected_w, expected_h),
        "probe atlas upload dimensions mismatch"
    );
    assert_eq!(
        texels.len(),
        (w as usize) * (h as usize) * 4,
        "probe atlas texel length mismatch"
    );
    assert!(
        texels.iter().all(|v| v.is_finite()),
        "probe atlas contains non-finite texel"
    );
    assert!(
        texels
            .chunks_exact(4)
            .any(|px| px[0] > 0.0 || px[1] > 0.0 || px[2] > 0.0),
        "probe atlas must carry non-zero bounced irradiance"
    );
}

/// Verifies `Uniform::ProbeCounts` and `Uniform::Gi` match the Foyer probe grid
/// and `ScreenGi` configuration.
fn assert_gi_uniforms(cmds: &[Command], probes: &Probes, gi: &ScreenGi) {
    let expected_counts = probes.uniforms()[2];
    assert!(
        cmds.contains(&Command::SetUniformVec4(
            Uniform::ProbeCounts,
            expected_counts
        )),
        "missing Uniform::ProbeCounts {expected_counts:?}"
    );
    let expected_gi = [1.0, gi.ao_radius as f32, gi.reflection_distance as f32, 1.0];
    assert!(
        cmds.contains(&Command::SetUniformVec4(Uniform::Gi, expected_gi)),
        "missing Uniform::Gi {expected_gi:?}"
    );
}

/// Asserts that bounce light from the red wallpaper measurably tints the white
/// ceiling redder than green.
pub fn assert_ceiling_red_tint(irr: [f64; 3]) {
    assert!(
        irr[0] > 1.0 && irr[0] > irr[1],
        "expected red wallpaper to tint the ceiling redder than green, got {irr:?}"
    );
}

/// Asserts that switching off the chandelier cuts ceiling bounce irradiance by
/// more than half.
pub fn assert_ceiling_dimmed(lit: [f64; 3], dimmed: [f64; 3]) {
    assert!(
        dimmed[0] < lit[0] * 0.5,
        "switching off the chandelier must dim bounce light: lit={lit:?} -> dimmed={dimmed:?}"
    );
}

/// Decodes a 1440p GI frame command buffer and verifies:
/// - `2560 × 1440` `SCENE_TARGET`, `AO_TARGET`, `GI_LIT_TARGET`, and final
///   screen viewport bind
/// - `Command::UploadProbes` atlas dimensions and finite non-zero irradiance
/// - `Uniform::ProbeCounts` and `Uniform::Gi` carrying GTAO + SSR parameters
/// - pass ordering `Pbr` → `Gtao` → `Ssr` → `Tonemap`
/// - zero render-target feedback loops.
pub fn assert_valid_1440p_gi_frame(words: &[u32], scene: &Scene) {
    let cmds = CommandBuffer::decode(words)
        .unwrap_or_else(|e| panic!("1440p GI command buffer decode failed: {e:?}"));
    assert_1440p_targets_and_viewport(&cmds);
    assert_gi_pass_order(&cmds);
    let probes = scene.probes.as_ref().expect("scene must carry probes");
    assert_probe_atlas_upload(&cmds, probes);
    assert_gi_uniforms(&cmds, probes, &scene.screen_gi);
    crate::common::assert_no_target_feedback_loop(&cmds);
}
