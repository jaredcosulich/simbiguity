//! Temporal reprojection and 2×2 Bayer checkerboard ping-pong history for
//! half-resolution volumetric cloud passes (`Program::Clouds`).

use simbiguity_math::{float, Mat4, Vec3};

use crate::taa::halton;

/// The two half-resolution cloud history targets ping-ponged for temporal reprojection.
pub const CLOUD_HISTORY_TARGETS: [u32; 2] = [32, 42];

/// Per-frame temporal reprojection and 2×2 checkerboard state for volumetric
/// clouds (`Program::Clouds`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CloudFrame {
    /// Current clip → previous frame's clip reprojection matrix.
    pub reproject: Mat4,
    /// Low-discrepancy temporal ray-march start jitter in `[0, 1)`.
    pub jitter_phase: f32,
    /// Checkerboard update mode packed into `u_pass.y`:
    /// `0.0` = no history (march every pixel); `1.0..=4.0` = 2×2 Bayer subpixel
    /// index `0..3` active while the other 3/4 of pixels reproject from `read`.
    pub checker_phase: f32,
    /// History render target to sample (`u_src0`).
    pub read: u32,
    /// Render target written by this frame's cloud pass.
    pub write: u32,
}

/// Per-view temporal reprojection state kept on [`crate::FrameBuf`] across
/// frames for checkerboard volumetric cloud updates.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CloudHistory {
    frame: u64,
    valid_frames: u32,
    previous: Option<(Mat4, u32, u32)>,
}

impl CloudHistory {
    /// Starts with no prior cloud history (first frame marches every pixel).
    pub fn new() -> CloudHistory {
        CloudHistory::default()
    }

    /// Clears cloud temporal history so the next frame marches every pixel.
    pub fn reset(&mut self) {
        *self = CloudHistory::default();
    }

    /// Total frames advanced since creation or reset.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Begins one half-resolution cloud frame for camera matrix `view_proj` and
    /// target size `width × height`, returning ping-pong targets, reprojection
    /// matrix, Halton jitter phase, and checkerboard mode.
    pub fn begin(&mut self, view_proj: &Mat4, width: u32, height: u32) -> CloudFrame {
        let prev = self
            .previous
            .filter(|&(_, w, h)| (w, h) == (width, height))
            .map(|(m, _, _)| m);
        let (reproject, history_ok) = match (prev, view_proj.inverse()) {
            (Some(p), Some(inv)) => {
                let r = p * inv;
                let far = r.transform_point(Vec3::new(0.0, 0.0, 1.0));
                let jump = !far.x.is_finite()
                    || !far.y.is_finite()
                    || float::abs(far.x) > 0.45
                    || float::abs(far.y) > 0.45;
                if jump {
                    (Mat4::IDENTITY, false)
                } else {
                    (r, self.valid_frames > 0)
                }
            }
            _ => (Mat4::IDENTITY, false),
        };
        if !history_ok {
            self.valid_frames = 0;
        }
        let parity = (self.frame % 2) as usize;
        let checker_phase = if history_ok {
            ((self.frame % 4) + 1) as f32
        } else {
            0.0
        };
        let jitter_phase = if history_ok {
            halton(((self.frame / 4) % 16) + 1, 2) as f32
        } else {
            0.0
        };
        let out = CloudFrame {
            reproject,
            jitter_phase,
            checker_phase,
            read: CLOUD_HISTORY_TARGETS[1 - parity],
            write: CLOUD_HISTORY_TARGETS[parity],
        };
        self.previous = Some((*view_proj, width, height));
        self.valid_frames = self.valid_frames.saturating_add(1);
        self.frame = self.frame.wrapping_add(1);
        out
    }
}
