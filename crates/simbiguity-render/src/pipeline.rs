//! The HDR frame graph: how one frame travels from the scene to the screen
//! when it needs more than the screen's 0..1.
//!
//! ```text
//! scene ──draw──▶ target 0 (half-float light + glow, with depth)
//!                    │
//!                    ├─BloomDown─▶ D1 ─▶ D2 ─▶ D3 ─▶ D4 ─▶ D5
//!                    │                                     │
//!                    │             U1 ◀─ U2 ◀─ U3 ◀─ U4 ◀──┘  (BloomUp)
//!                    ▼             │
//!                  Tonemap ◀───────┘ ──▶ screen
//! ```
//!
//! Every step is a command in the frame's buffer: Rust decides the targets,
//! their sizes, which image each pass reads and every weight, and the
//! backend only replays them. [`HdrPipeline::begin`] makes the targets and
//! points drawing at target 0; [`HdrPipeline::finish`] runs the bloom chain
//! ([`crate::bloom`]) and the tone-map pass ([`crate::tonemap`]).
//!
//! Targets are sized from the viewport every frame. The frame carries a
//! `CreateTarget` for each, and a backend only reallocates one whose size
//! changed, so resizing the canvas resizes the targets on the very next
//! frame and nothing else costs anything.

use crate::bloom::{half, LEVELS};
use crate::commands::{Blend, Command, CommandBuffer, Program, TargetFormat, Uniform};

/// The target the scene is drawn into.
pub const SCENE_TARGET: u32 = 0;

/// The target holding bloom level `level` on the way down (`1..=5`, level
/// 1 is half the viewport).
pub fn down_target(level: usize) -> u32 {
    level as u32
}

/// The target holding bloom level `level` on the way back up (`1..=4`).
pub fn up_target(level: usize) -> u32 {
    (LEVELS + level) as u32
}

/// How the light in a frame becomes pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// The draw shaders already wrote screen-ready colours (the simple
    /// [`crate::Shading::Lit`] look, or PBR encoded in its own shader): the
    /// tone-map pass only adds the bloom back. Frames with nothing glowing
    /// skip the pipeline entirely and draw straight to the screen.
    Display,
    /// Physical: PBR writes linear, exposed light (emissive surfaces in
    /// cd/m², scaled by the camera's exposure like everything else), and
    /// the tone-map pass applies the filmic curve and the sRGB encoding.
    /// Always runs the full pipeline.
    Filmic,
}

/// A frame's post-processing settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Post {
    /// How light becomes pixels.
    pub tone: Tone,
    /// The fraction of *all* light scattered into the bloom (`0..1`). A
    /// good lens scatters a few percent.
    pub bloom: f32,
    /// How much of the bloom goes to the wider levels (`0..1`): more
    /// spread, a wider and fainter halo.
    pub spread: f32,
    /// Extra bloom from glowing surfaces' glow image, at full weight `1`.
    /// Physically there is no such thing (only brightness matters), so the
    /// filmic look leaves it at 0; the [`Tone::Display`] look, whose
    /// glowing halos are not actually brighter than white, uses it to make
    /// them bloom.
    pub glow: f32,
}

impl Default for Post {
    /// The [`Tone::Display`] look: glows bloom in a tight halo, and 2 % of
    /// everything else softens around them.
    fn default() -> Post {
        Post {
            tone: Tone::Display,
            bloom: 0.02,
            spread: 0.35,
            glow: 1.0,
        }
    }
}

impl Post {
    /// The physical camera: filmic tone curve, 4 % of all light scattered
    /// with a long tail, no extra glow.
    pub fn filmic() -> Post {
        Post {
            tone: Tone::Filmic,
            bloom: 0.04,
            spread: 0.65,
            glow: 0.0,
        }
    }
}

/// The targets and passes of one HDR frame at a given viewport size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HdrPipeline {
    /// Viewport width, pixels.
    pub width: u32,
    /// Viewport height, pixels.
    pub height: u32,
}

impl HdrPipeline {
    /// The pipeline for a `width × height` viewport (each at least 1).
    pub fn new(width: u32, height: u32) -> HdrPipeline {
        HdrPipeline {
            width: width.max(1),
            height: height.max(1),
        }
    }

    /// The size of bloom level `level`: level 0 is the viewport, each level
    /// after it half the one before (rounded down, at least 1 pixel).
    pub fn level_size(&self, level: usize) -> (u32, u32) {
        let (mut w, mut h) = (self.width as usize, self.height as usize);
        for _ in 0..level {
            w = half(w);
            h = half(h);
        }
        (w as u32, h as u32)
    }

    /// Makes every target and points drawing at the scene target, with the
    /// viewport set to it. Draw the scene next, then call [`Self::finish`].
    pub fn begin(&self, out: &mut CommandBuffer) {
        let target = |id, (width, height), format| Command::CreateTarget {
            id,
            width,
            height,
            format,
        };
        out.push(&target(
            SCENE_TARGET,
            self.level_size(0),
            TargetFormat::Scene,
        ));
        for level in 1..=LEVELS {
            let size = self.level_size(level);
            out.push(&target(down_target(level), size, TargetFormat::Color));
        }
        for level in 1..LEVELS {
            let size = self.level_size(level);
            out.push(&target(up_target(level), size, TargetFormat::Color));
        }
        out.push(&Command::BindTarget(Some(SCENE_TARGET)));
        out.push(&Command::Viewport(self.width, self.height));
    }

    /// Runs the bloom chain and the tone-map pass to the screen, leaving
    /// depth and blending as a scene expects them (test + write, no blend).
    pub fn finish(&self, post: &Post, out: &mut CommandBuffer) {
        out.push(&Command::SetDepth {
            test: false,
            write: false,
        });
        out.push(&Command::SetBlend(Blend::Off));

        // Down: D1 reads the scene (light × bloom + glow × glow weight),
        // every later level reads the one before at full weight.
        out.push(&Command::SetProgram(Program::BloomDown));
        for level in 1..=LEVELS {
            let (src, glow, weights) = if level == 1 {
                (SCENE_TARGET, 1, [post.bloom, post.glow])
            } else {
                (down_target(level - 1), 0, [1.0, 0.0])
            };
            self.pass_into(Some(down_target(level)), level, out);
            out.push(&texture(0, src, 0));
            out.push(&texture(1, src, glow));
            out.push(&self.params(level, weights));
            out.push(&Command::FullscreenPass(Program::BloomDown));
        }

        // Up: U4 mixes D4 with D5, each U below mixes its D with the U above.
        out.push(&Command::SetProgram(Program::BloomUp));
        for level in (1..LEVELS).rev() {
            let low = if level == LEVELS - 1 {
                down_target(LEVELS)
            } else {
                up_target(level + 1)
            };
            self.pass_into(Some(up_target(level)), level, out);
            out.push(&texture(0, down_target(level), 0));
            out.push(&texture(1, low, 0));
            out.push(&self.params(level, [post.spread, 0.0]));
            out.push(&Command::FullscreenPass(Program::BloomUp));
        }

        // Tone map: scene × (1 − bloom) + U1, then the curve, to the screen.
        out.push(&Command::SetProgram(Program::Tonemap));
        self.pass_into(None, 0, out);
        out.push(&texture(0, SCENE_TARGET, 0));
        out.push(&texture(1, up_target(1), 0));
        let filmic = if post.tone == Tone::Filmic { 1.0 } else { 0.0 };
        out.push(&self.params(0, [post.bloom, filmic]));
        out.push(&Command::FullscreenPass(Program::Tonemap));

        out.push(&Command::SetDepth {
            test: true,
            write: true,
        });
    }

    /// Binds `target` (the screen for `None`) and sets the viewport to the
    /// size of `level`.
    fn pass_into(&self, target: Option<u32>, level: usize, out: &mut CommandBuffer) {
        let (w, h) = self.level_size(level);
        out.push(&Command::BindTarget(target));
        out.push(&Command::Viewport(w, h));
    }

    /// The `u_pass` uniform for a pass drawing level `level`: its two
    /// weights, then the size of one of its pixels.
    fn params(&self, level: usize, weights: [f32; 2]) -> Command {
        let (w, h) = self.level_size(level);
        Command::SetUniformVec4(
            Uniform::Pass,
            [weights[0], weights[1], 1.0 / w as f32, 1.0 / h as f32],
        )
    }
}

fn texture(unit: u32, target: u32, attachment: u32) -> Command {
    Command::BindTexture {
        unit,
        target,
        attachment,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    fn commands(f: impl FnOnce(&mut CommandBuffer)) -> Vec<Command> {
        let mut out = CommandBuffer::new();
        f(&mut out);
        CommandBuffer::decode(out.words()).unwrap_or_default()
    }

    /// The bloom levels halve the viewport five times, rounding down: a
    /// 1440p screen's smallest level is 80 × 45 pixels, and a tiny canvas
    /// never goes below one pixel.
    #[test]
    fn levels_halve_the_viewport() {
        let p = HdrPipeline::new(2560, 1440);
        assert_eq!(p.level_size(0), (2560, 1440));
        assert_eq!(p.level_size(1), (1280, 720));
        assert_eq!(p.level_size(5), (80, 45));
        assert_eq!(HdrPipeline::new(3, 2).level_size(5), (1, 1));
    }

    /// `begin` declares all ten targets at their sizes (the scene target
    /// with depth and a glow image, five down levels, four up levels) and
    /// points drawing at the scene; a new viewport size gives new sizes, which
    /// is all a backend needs to resize them.
    #[test]
    fn pipeline_resizes_targets_with_viewport() {
        let sizes = |w, h| -> Vec<(u32, u32, u32)> {
            commands(|o| HdrPipeline::new(w, h).begin(o))
                .iter()
                .filter_map(|c| match c {
                    Command::CreateTarget {
                        id, width, height, ..
                    } => Some((*id, *width, *height)),
                    _ => None,
                })
                .collect()
        };
        let small = sizes(640, 400);
        assert_eq!(small.len(), 10);
        assert_eq!(small[0], (SCENE_TARGET, 640, 400));
        assert_eq!(small[1], (down_target(1), 320, 200));
        assert_eq!(small[9], (up_target(4), 40, 25));
        let big = sizes(1280, 800);
        assert_eq!(big[1], (down_target(1), 640, 400));
        let begun = commands(|o| HdrPipeline::new(640, 400).begin(o));
        assert_eq!(
            &begun[10..],
            &[
                Command::BindTarget(Some(SCENE_TARGET)),
                Command::Viewport(640, 400)
            ]
        );
    }

    /// The finishing passes run in order: five downs, four ups, one tone
    /// map. Only the very last pass draws to the screen.
    #[test]
    fn finish_runs_down_up_then_tonemap() {
        let cmds = commands(|o| HdrPipeline::new(640, 400).finish(&Post::filmic(), o));
        let passes: Vec<Program> = cmds
            .iter()
            .filter_map(|c| match c {
                Command::FullscreenPass(p) => Some(*p),
                _ => None,
            })
            .collect();
        let mut want = alloc::vec![Program::BloomDown; 5];
        want.extend([Program::BloomUp; 4]);
        want.push(Program::Tonemap);
        assert_eq!(passes, want);
        let screens = cmds
            .iter()
            .filter(|c| **c == Command::BindTarget(None))
            .count();
        assert_eq!(screens, 1);
    }

    /// No pass ever reads the target it is drawing into (a GPU refuses
    /// that feedback loop): every texture a pass binds belongs to some
    /// other target.
    #[test]
    fn no_pass_reads_its_own_target() {
        let cmds = commands(|o| HdrPipeline::new(640, 400).finish(&Post::default(), o));
        let mut bound = None;
        for c in &cmds {
            match c {
                Command::BindTarget(t) => bound = *t,
                Command::BindTexture { target, .. } => assert_ne!(Some(*target), bound),
                _ => {}
            }
        }
    }

    /// The tone-map pass is told which curve to use and how much light the
    /// bloom took, and the first down pass takes exactly that much from
    /// the scene: what the bloom adds back is what it took out.
    #[test]
    fn bloom_weights_match_on_the_way_in_and_out() {
        let post = Post::filmic();
        let cmds = commands(|o| HdrPipeline::new(64, 64).finish(&post, o));
        let params: Vec<[f32; 4]> = cmds
            .iter()
            .filter_map(|c| match c {
                Command::SetUniformVec4(Uniform::Pass, v) => Some(*v),
                _ => None,
            })
            .collect();
        assert_eq!(params.len(), 10);
        assert_eq!(params[0][..2], [post.bloom, post.glow]);
        assert_eq!(params[1][..2], [1.0, 0.0]);
        assert_eq!(params[5][0], post.spread);
        assert_eq!(params[9][..2], [post.bloom, 1.0]);
        assert_eq!(params[9][2..], [1.0 / 64.0, 1.0 / 64.0]);
    }
}
