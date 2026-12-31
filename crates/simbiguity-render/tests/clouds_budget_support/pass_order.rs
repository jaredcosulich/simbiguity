//! Command-stream pass-ordering and temporal binding verification for the
//! 1080p volumetric clouds integration test (`clouds_pass_cost_1080p`).

use simbiguity_render::pipeline::{CLOUD_LIT_TARGET, CLOUD_SHADOW_TARGET};
use simbiguity_render::{Command, Program, Uniform};

use super::verify::CloudPassExpectation;
use super::{HALF_HEIGHT, HALF_WIDTH};

/// Stateful cursor tracking active program/target, required cloud bindings,
/// and first command index of each fullscreen/surface pass in the stream.
#[derive(Default)]
struct PassSequenceTrace {
    program: Option<Program>,
    bound: Option<u32>,
    last_pass_uniform: Option<[f32; 4]>,
    saw_reproject: bool,
    saw_history_read: bool,
    saw_apply_cloud_read: bool,
    saw_bind_cloud_shadow: bool,
    shadow_idx: Option<usize>,
    pbr_idx: Option<usize>,
    clouds_idx: Option<usize>,
    apply_idx: Option<usize>,
    taa_idx: Option<usize>,
    tonemap_idx: Option<usize>,
}

/// Verifies `Program::Clouds` draws into the expected half-resolution
/// ping-pong target with the expected 2×2 Bayer checkerboard phase and
/// inverse half-resolution packed into `Uniform::Pass`.
fn assert_clouds_draw_state(
    bound: Option<u32>,
    last_pass_uniform: Option<[f32; 4]>,
    exp: CloudPassExpectation,
) {
    assert_eq!(
        bound,
        Some(exp.expected_write_target),
        "Program::Clouds must write into ping-pong target {}",
        exp.expected_write_target
    );
    let pass_u = last_pass_uniform.expect("Program::Clouds must set Uniform::Pass before draw");
    assert_eq!(
        pass_u[1], exp.expected_checker_phase,
        "unexpected checkerboard phase in Uniform::Pass[1]"
    );
    assert!(
        (pass_u[2] - 1.0 / HALF_WIDTH as f32).abs() < 1e-6
            && (pass_u[3] - 1.0 / HALF_HEIGHT as f32).abs() < 1e-6,
        "Program::Clouds inv-resolution mismatch: {pass_u:?}"
    );
}

impl PassSequenceTrace {
    /// Consumes one decoded command, updating active GPU state and recording
    /// cloud-pass bindings and pass draw indices.
    fn record_command(&mut self, idx: usize, cmd: &Command, exp: CloudPassExpectation) {
        match *cmd {
            Command::SetProgram(p) => self.program = Some(p),
            Command::BindTarget(t) => self.bound = t,
            Command::BindCloudShadow(CLOUD_SHADOW_TARGET) => self.saw_bind_cloud_shadow = true,
            Command::BindTexture {
                unit: 0,
                target,
                attachment: 0,
            } if self.program == Some(Program::Clouds) && target == exp.expected_read_target => {
                self.saw_history_read = true;
            }
            Command::BindTexture {
                unit: 1,
                target,
                attachment: 0,
            } if self.program == Some(Program::CloudApply)
                && target == exp.expected_write_target =>
            {
                self.saw_apply_cloud_read = true;
            }
            Command::SetUniformMat4(Uniform::Reproject, mat)
                if self.program == Some(Program::Clouds) =>
            {
                assert!(
                    mat.iter().all(|v| v.is_finite()),
                    "non-finite Uniform::Reproject matrix in Program::Clouds"
                );
                self.saw_reproject = true;
            }
            Command::SetUniformVec4(Uniform::Pass, v) if self.program == Some(Program::Clouds) => {
                self.last_pass_uniform = Some(v);
            }
            Command::FullscreenPass(Program::CloudShadow) => {
                assert_eq!(
                    self.bound,
                    Some(CLOUD_SHADOW_TARGET),
                    "CloudShadow must render into CLOUD_SHADOW_TARGET"
                );
                self.shadow_idx.get_or_insert(idx);
            }
            Command::DrawIndexed { .. } if self.program == Some(Program::Pbr) => {
                self.pbr_idx.get_or_insert(idx);
            }
            Command::FullscreenPass(Program::Clouds) => {
                assert_clouds_draw_state(self.bound, self.last_pass_uniform, exp);
                self.clouds_idx.get_or_insert(idx);
            }
            Command::FullscreenPass(Program::CloudApply) => {
                assert_eq!(
                    self.bound,
                    Some(CLOUD_LIT_TARGET),
                    "Program::CloudApply must render into CLOUD_LIT_TARGET"
                );
                self.apply_idx.get_or_insert(idx);
            }
            Command::FullscreenPass(Program::Taa) => {
                self.taa_idx.get_or_insert(idx);
            }
            Command::FullscreenPass(Program::Tonemap) => {
                self.tonemap_idx.get_or_insert(idx);
            }
            _ => {}
        }
    }
}

/// Asserts that all required cloud-shadow, reprojection, history-read, and
/// composite-read bindings appeared during the frame.
fn assert_required_bindings(trace: &PassSequenceTrace, exp: CloudPassExpectation) {
    assert!(
        trace.saw_bind_cloud_shadow,
        "missing BindCloudShadow(CLOUD_SHADOW_TARGET)"
    );
    assert!(
        trace.saw_reproject,
        "missing Uniform::Reproject before Program::Clouds"
    );
    assert!(
        trace.saw_history_read,
        "Program::Clouds must bind history target {} on unit 0",
        exp.expected_read_target
    );
    assert!(
        trace.saw_apply_cloud_read,
        "Program::CloudApply must bind active cloud target {} on unit 1",
        exp.expected_write_target
    );
}

/// Asserts strict pass ordering:
/// `CloudShadow < Pbr < Clouds < CloudApply < Taa < Tonemap`.
fn assert_strict_pass_order(trace: &PassSequenceTrace) {
    let shadow = trace.shadow_idx.expect("missing Program::CloudShadow pass");
    let pbr = trace.pbr_idx.expect("missing Program::Pbr surface draw");
    let clouds = trace.clouds_idx.expect("missing Program::Clouds pass");
    let apply = trace.apply_idx.expect("missing Program::CloudApply pass");
    let taa = trace.taa_idx.expect("missing Program::Taa pass");
    let tonemap = trace.tonemap_idx.expect("missing Program::Tonemap pass");
    assert!(
        shadow < pbr && pbr < clouds && clouds < apply && apply < taa && taa < tonemap,
        "expected CloudShadow ({shadow}) < Pbr ({pbr}) < Clouds ({clouds}) < CloudApply ({apply}) < Taa ({taa}) < Tonemap ({tonemap})"
    );
}

/// Verifies pass ordering (`CloudShadow` → `Pbr` with `BindCloudShadow` →
/// `Clouds` into half-res ping-pong write target with expected checkerboard
/// phase → `CloudApply` into `CLOUD_LIT_TARGET` → `Taa` → `Tonemap`) and
/// checks temporal reprojection matrix finiteness.
pub(super) fn assert_cloud_pass_sequence(cmds: &[Command], exp: CloudPassExpectation) {
    let mut trace = PassSequenceTrace::default();
    for (idx, cmd) in cmds.iter().enumerate() {
        trace.record_command(idx, cmd, exp);
    }
    assert_required_bindings(&trace, exp);
    assert_strict_pass_order(&trace);
}
