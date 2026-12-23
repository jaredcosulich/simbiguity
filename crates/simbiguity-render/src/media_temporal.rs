//! Temporal reprojection and ping-pong history for the 3D froxel volumetric
//! lighting atlas (`Program::AirInject` / `Program::AirIntegrate`).
//!
//! Mirrors [`crate::cloud_temporal::CloudHistory`]: ping-pong history atlases,
//! a reprojection matrix from the previous frame's view-projection, a
//! deterministic Halton depth jitter derived solely from the frame index, and
//! history rejection on camera cuts, teleports, resizes, floating-origin
//! rebases, and depth-range changes.

use simbiguity_math::{float, Mat4, Vec3};

use crate::media::FroxelSample;
use crate::pipeline::AIR_FROXEL_TARGETS;
use crate::taa::halton;

/// Steady-state history blend weight (`0.9` previous history / `0.1` new sample).
pub const FROXEL_HISTORY_WEIGHT: f32 = 0.9;

/// Single-frame eye translation (metres) treated as a camera teleport/cut,
/// rejecting previous froxel history to prevent ghost light shafts.
pub const FROXEL_TELEPORT_DISTANCE_M: f64 = 2.5;

/// Per-frame temporal reprojection, Halton depth jitter, and ping-pong target
/// selection for [`crate::commands::Program::AirInject`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FroxelFrame {
    /// Previous frame's world-relative → clip matrix (`Mat4::IDENTITY` when
    /// history is rejected).
    pub reproject: Mat4,
    /// Previous frame's camera eye position in the current origin-relative
    /// coordinates (equals current `eye` when history is rejected).
    pub prev_eye: Vec3,
    /// Deterministic Halton base-2 depth jitter inside each slice in `[0, 1)`.
    pub jitter: f32,
    /// History blend weight: [`FROXEL_HISTORY_WEIGHT`] (`0.9`) when history is
    /// valid, or `0.0` on frame 0 / cut / teleport / resize.
    pub history_weight: f32,
    /// Previous frame's froxel inject atlas target id (`u_src0`).
    pub read: u32,
    /// Current frame's froxel inject atlas target id (render target).
    pub write: u32,
}

impl FroxelFrame {
    /// Packs `[prev_eye.x, prev_eye.y, prev_eye.z, history_weight]` for
    /// [`crate::commands::Uniform::AirTemporal`].
    pub fn temporal_uniform(&self) -> [f32; 4] {
        [
            self.prev_eye.x as f32,
            self.prev_eye.y as f32,
            self.prev_eye.z as f32,
            self.history_weight,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct PreviousFroxelCamera {
    view_proj: Mat4,
    eye: Vec3,
    origin: Vec3,
    width: u32,
    height: u32,
    near: f32,
    far: f32,
}

/// Per-view temporal reprojection state kept on [`crate::FrameBuf`] across
/// frames for the froxel volumetric lighting volume.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FroxelHistory {
    frame: u64,
    valid_frames: u32,
    previous: Option<PreviousFroxelCamera>,
}

impl FroxelHistory {
    /// Starts with no prior froxel history (frame 0 uses `history_weight = 0`).
    pub fn new() -> FroxelHistory {
        FroxelHistory::default()
    }

    /// Clears froxel temporal history so the next frame starts fresh with zero
    /// history weight.
    pub fn reset(&mut self) {
        *self = FroxelHistory::default();
    }

    /// Total frames advanced since creation or reset.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Begins one froxel-volume frame for camera matrix `view_proj`, eye `eye`,
    /// floating `origin`, viewport `width × height`, and slice range `[near, far]`.
    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    pub fn begin(
        &mut self,
        view_proj: &Mat4,
        eye: Vec3,
        origin: Vec3,
        width: u32,
        height: u32,
        near: f64,
        far: f64,
    ) -> FroxelFrame {
        self.begin_with_inv(
            view_proj,
            view_proj.inverse().as_ref(),
            eye,
            origin,
            width,
            height,
            near,
            far,
        )
    }

    /// Like [`Self::begin`], reusing a precomputed `inv_view_proj` (`clip → world`).
    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    pub fn begin_with_inv(
        &mut self,
        view_proj: &Mat4,
        inv_view_proj: Option<&Mat4>,
        eye: Vec3,
        origin: Vec3,
        width: u32,
        height: u32,
        near: f64,
        far: f64,
    ) -> FroxelFrame {
        let (nf, ff) = (near as f32, far as f32);
        let prev = self.previous.as_ref().filter(|p| {
            p.width == width
                && p.height == height
                && p.origin == origin
                && p.near == nf
                && p.far == ff
        });
        let (reproject, prev_eye, history_ok) = match (prev, inv_view_proj) {
            (Some(p), Some(inv)) => {
                let moved_sq = (eye - p.eye).length_squared();
                let far_pt = p.view_proj.transform_point(inv.transform_point(Vec3::Z));
                let rot_jump = !far_pt.x.is_finite()
                    || !far_pt.y.is_finite()
                    || float::abs(far_pt.x) > 0.45
                    || float::abs(far_pt.y) > 0.45;
                let cut = !moved_sq.is_finite()
                    || moved_sq > FROXEL_TELEPORT_DISTANCE_M * FROXEL_TELEPORT_DISTANCE_M
                    || rot_jump;
                if cut {
                    (Mat4::IDENTITY, eye, false)
                } else {
                    (p.view_proj, p.eye, self.valid_frames > 0)
                }
            }
            _ => (Mat4::IDENTITY, eye, false),
        };
        if !history_ok {
            self.valid_frames = 0;
        }
        let parity = (self.frame & 1) as usize;
        let jitter = halton((self.frame & 15) + 1, 2) as f32;
        let history_weight = if history_ok {
            FROXEL_HISTORY_WEIGHT
        } else {
            0.0
        };
        let out = FroxelFrame {
            reproject,
            prev_eye,
            jitter,
            history_weight,
            read: AIR_FROXEL_TARGETS[1 - parity],
            write: AIR_FROXEL_TARGETS[parity],
        };
        self.previous = Some(PreviousFroxelCamera {
            view_proj: *view_proj,
            eye,
            origin,
            width,
            height,
            near: nf,
            far: ff,
        });
        self.valid_frames = self.valid_frames.saturating_add(1);
        self.frame = self.frame.wrapping_add(1);
        out
    }
}

/// Temporally blends `current` froxel sample with optional reprojected
/// `history` using `history_weight` (`0.0` discards history completely).
pub fn blend_froxel_sample(
    current: FroxelSample,
    history: Option<FroxelSample>,
    history_weight: f32,
) -> FroxelSample {
    let w = f64::from(history_weight.clamp(0.0, 1.0));
    match history {
        Some(h) if w > 0.0 => {
            let k = 1.0 - w;
            FroxelSample {
                in_scatter: [
                    current.in_scatter[0] * k + h.in_scatter[0] * w,
                    current.in_scatter[1] * k + h.in_scatter[1] * w,
                    current.in_scatter[2] * k + h.in_scatter[2] * w,
                ],
                extinction: current.extinction * k + h.extinction * w,
            }
        }
        _ => current,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::OrbitCamera;
    use crate::media::{
        froxel_inject_cell, froxel_integrate_column, froxel_lookup_column, Froxels, Medium,
    };
    use crate::scene::LightSource;
    use alloc::vec::Vec;

    fn still_camera() -> (Mat4, Vec3) {
        let cam = OrbitCamera {
            target: Vec3::new(0.0, 1.5, 0.0),
            distance: 4.0,
            far: 40.0,
            ..OrbitCamera::default()
        };
        (cam.view_projection(16.0 / 9.0), cam.eye())
    }

    /// Plan acceptance value (`froxel_history_converges_for_a_still_camera <= 0.01`):
    /// Halton-jittered injection with 0.9 history blend settles to within 1% relative residual after 32 still frames.
    #[test]
    fn froxel_history_converges_for_a_still_camera() {
        let (vp, eye) = still_camera();
        let mut hist = FroxelHistory::new();
        let froxels = Froxels::volume(20.0);
        let medium = Medium::fog(0.08);
        let sun = LightSource::Sun {
            direction: Vec3::new(0.6, 0.7, 0.3).normalize().unwrap(),
            lux: 60_000.0,
            color: [1.0, 0.98, 0.92],
        };
        let lights = [sun];
        let dir = Vec3::new(0.0, 0.0, -1.0);
        let mut acc: Vec<FroxelSample> =
            alloc::vec![FroxelSample::default(); froxels.slices as usize];
        let mut prev_lookup = 0.0;
        let mut residual = 1.0;

        for frame_idx in 0..32 {
            let f = hist.begin(&vp, eye, Vec3::ZERO, 1280, 720, froxels.near, froxels.far);
            if frame_idx == 0 {
                assert_eq!(f.history_weight, 0.0);
            } else {
                assert_eq!(f.history_weight, FROXEL_HISTORY_WEIGHT);
            }
            for s in 0..froxels.slices {
                let (z0, z1) = froxels.slice_bounds(s);
                let z = z0 + f64::from(f.jitter) * (z1 - z0);
                let x = eye + dir * z;
                let vis = if z > 4.0 && z < 8.0 { 1.0 } else { 0.25 };
                let cur =
                    froxel_inject_cell(&medium, None, &lights, 200.0, 0.0, x, dir, &|_, _| vis);
                let prev = (f.history_weight > 0.0).then_some(acc[s as usize]);
                acc[s as usize] = blend_froxel_sample(cur, prev, f.history_weight);
            }
            let integrated = froxel_integrate_column(&froxels, None, eye, dir, 0.0, &acc);
            let cur_lookup = froxel_lookup_column(&froxels, &integrated, 12.0).in_scatter[0];
            if frame_idx > 0 {
                residual = (cur_lookup - prev_lookup).abs() / cur_lookup.abs().max(1e-12);
            }
            prev_lookup = cur_lookup;
        }
        assert!(
            residual <= 0.01,
            "still-camera froxel residual after 32 frames was {residual:.5} > 0.01"
        );
    }

    /// Plan acceptance value (`froxel_history_is_rejected_on_a_camera_cut == 0`):
    /// teleports, resizes, floating-origin rebases, and resets zero the history weight so no ghost shafts linger.
    #[test]
    fn froxel_history_is_rejected_on_a_camera_cut() {
        let (vp, eye) = still_camera();
        let mut hist = FroxelHistory::new();
        let f0 = hist.begin(&vp, eye, Vec3::ZERO, 1280, 720, 0.1, 40.0);
        assert_eq!(f0.history_weight, 0.0);
        assert_eq!(f0.write, AIR_FROXEL_TARGETS[0]);
        assert_eq!(f0.read, AIR_FROXEL_TARGETS[1]);

        let f1 = hist.begin(&vp, eye, Vec3::ZERO, 1280, 720, 0.1, 40.0);
        assert_eq!(f1.history_weight, FROXEL_HISTORY_WEIGHT);
        assert_eq!(f1.write, AIR_FROXEL_TARGETS[1]);
        assert_eq!(f1.read, AIR_FROXEL_TARGETS[0]);

        // Teleport beyond FROXEL_TELEPORT_DISTANCE_M -> exact 0 history weight.
        let far_eye = eye + Vec3::new(FROXEL_TELEPORT_DISTANCE_M + 1.0, 0.0, 0.0);
        let f_cut = hist.begin(&vp, far_eye, Vec3::ZERO, 1280, 720, 0.1, 40.0);
        assert_eq!(f_cut.history_weight, 0.0);
        assert_eq!(f_cut.temporal_uniform()[3], 0.0);

        // Next still frame resumes blending.
        let f_resume = hist.begin(&vp, far_eye, Vec3::ZERO, 1280, 720, 0.1, 40.0);
        assert_eq!(f_resume.history_weight, FROXEL_HISTORY_WEIGHT);

        // Viewport resize rejects history.
        let f_resize = hist.begin(&vp, far_eye, Vec3::ZERO, 1920, 1080, 0.1, 40.0);
        assert_eq!(f_resize.history_weight, 0.0);

        // Floating-origin rebase rejects history.
        let _ = hist.begin(&vp, far_eye, Vec3::ZERO, 1920, 1080, 0.1, 40.0);
        let f_origin = hist.begin(
            &vp,
            far_eye,
            Vec3::new(100.0, 0.0, 0.0),
            1920,
            1080,
            0.1,
            40.0,
        );
        assert_eq!(f_origin.history_weight, 0.0);

        // Explicit reset clears frame counter and history.
        hist.reset();
        assert_eq!(hist.frame(), 0);
        let f_reset = hist.begin(&vp, eye, Vec3::ZERO, 1280, 720, 0.1, 40.0);
        assert_eq!(f_reset.history_weight, 0.0);
    }

    /// Plan acceptance value (`froxel_volume_replay_is_bit_identical == 0 differing bits`):
    /// temporal jitter and ping-pong target state depend solely on frame index and replay bit-identically.
    #[test]
    fn froxel_volume_replay_is_bit_identical() {
        let (vp, eye) = still_camera();
        let run = || {
            let mut hist = FroxelHistory::new();
            let mut bits: Vec<u32> = Vec::new();
            for i in 0..24 {
                let offset = Vec3::new(f64::from(i) * 0.05, 0.0, 0.0);
                let f = hist.begin(&vp, eye + offset, Vec3::ZERO, 1280, 720, 0.1, 40.0);
                bits.push(f.jitter.to_bits());
                bits.push(f.history_weight.to_bits());
                bits.push(f.read);
                bits.push(f.write);
                for v in f.temporal_uniform() {
                    bits.push(v.to_bits());
                }
            }
            bits
        };
        let a = run();
        let b = run();
        let differing_bits: u32 = a
            .iter()
            .zip(b.iter())
            .map(|(x, y)| (x ^ y).count_ones())
            .sum();
        assert_eq!(differing_bits, 0);
    }

    /// Calling `begin_with_inv` directly with a precomputed inverse matches
    /// `begin`, and passing `None` for the inverse rejects history cleanly.
    #[test]
    fn begin_with_inv_matches_begin_and_handles_missing_inverse() {
        let (vp, eye) = still_camera();
        let inv = vp.inverse().unwrap();
        let mut a = FroxelHistory::new();
        let mut b = FroxelHistory::new();
        let fa0 = a.begin(&vp, eye, Vec3::ZERO, 1280, 720, 0.1, 40.0);
        let fb0 = b.begin_with_inv(&vp, Some(&inv), eye, Vec3::ZERO, 1280, 720, 0.1, 40.0);
        assert_eq!(fa0, fb0);
        let fa1 = a.begin(&vp, eye, Vec3::ZERO, 1280, 720, 0.1, 40.0);
        let fb1 = b.begin_with_inv(&vp, Some(&inv), eye, Vec3::ZERO, 1280, 720, 0.1, 40.0);
        assert_eq!(fa1, fb1);
        assert_eq!(fb1.history_weight, FROXEL_HISTORY_WEIGHT);

        let fb_no_inv = b.begin_with_inv(&vp, None, eye, Vec3::ZERO, 1280, 720, 0.1, 40.0);
        assert_eq!(fb_no_inv.history_weight, 0.0);
    }
}
