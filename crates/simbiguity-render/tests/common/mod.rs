//! Shared verification helpers for `simbiguity-render` integration tests.

use simbiguity_render::Command;

/// Verifies that no fullscreen pass reads the render target currently bound as
/// its draw destination.
pub fn assert_no_target_feedback_loop(cmds: &[Command]) {
    let mut bound = None;
    for cmd in cmds {
        match *cmd {
            Command::BindTarget(t) => bound = t,
            Command::BindTexture { target, .. } => {
                assert_ne!(
                    Some(target),
                    bound,
                    "render-target feedback loop on target {target}"
                );
            }
            _ => {}
        }
    }
}
