//! Shared screen-space velocity buffer pass for [`super::Encoder`]: fills
//! [`crate::pipeline::VELOCITY_TARGET`] with camera-reprojection velocity and
//! overlays moving opaque nodes via [`Program::Velocity`] with Halton jitter
//! cancellation for TAA and motion blur.

use simbiguity_math::{Mat4, Vec3};

use super::{mat, Encoder};
use crate::commands::{Program, Uniform};
use crate::pipeline::{HdrPipeline, DEPTH_ATTACHMENT, SCENE_TARGET};
use crate::scene::NodeId;
use crate::taa::TaaFrame;

/// Per-frame camera matrices and depth projection terms needed to populate
/// [`crate::pipeline::VELOCITY_TARGET`].
pub(super) struct VelocityCamera {
    pub(super) rel_camera_vp: Mat4,
    pub(super) prev_rel_vp: Option<Mat4>,
    pub(super) inv_view_proj: Option<Mat4>,
    pub(super) depth_proj: [f32; 2],
}

/// Shifts world `transform` into camera-relative coordinates when a floating
/// origin is active.
#[inline]
fn relative_transform(transform: Mat4, origin: Vec3) -> Mat4 {
    if origin == Vec3::ZERO {
        transform
    } else {
        Mat4::translation(-origin) * transform
    }
}

/// Selects the unjittered camera-reprojection matrix for the fullscreen base
/// velocity pass: TAA's unjittered reproject when TAA is active, or
/// `prev_vp * inv_view_proj` for non-TAA motion blur.
fn base_reproject_matrix(cam: &VelocityCamera, taa: Option<&TaaFrame>) -> [f32; 16] {
    if let Some(t) = taa {
        mat(&t.reproject)
    } else if let (Some(prev), Some(inv_f64)) = (cam.prev_rel_vp, cam.inv_view_proj) {
        mat(&(prev * inv_f64))
    } else {
        mat(&Mat4::IDENTITY)
    }
}

impl Encoder<'_> {
    /// Populates [`crate::pipeline::VELOCITY_TARGET`] with camera reprojection
    /// velocity and, when `has_moving_nodes` is `true`, overlays every opaque
    /// node carrying `prev_transform` through [`Program::Velocity`].
    pub(super) fn encode_velocity_pass(
        &mut self,
        p: &HdrPipeline,
        opaque: &[usize],
        has_moving_nodes: bool,
        cam: &VelocityCamera,
        taa: Option<&TaaFrame>,
    ) {
        let base_reproject = base_reproject_matrix(cam, taa);
        p.velocity_base_pass(base_reproject, cam.depth_proj, self.out);
        if has_moving_nodes {
            self.encode_moving_node_velocities(p, opaque, cam, taa);
        }
        self.program = None;
    }

    fn encode_moving_node_velocities(
        &mut self,
        p: &HdrPipeline,
        opaque: &[usize],
        cam: &VelocityCamera,
        taa: Option<&TaaFrame>,
    ) {
        let prev_vp = cam.prev_rel_vp.unwrap_or(cam.rel_camera_vp);
        let vel_jitter = taa.map_or([0.0, 0.0], |t| t.jitter);
        self.out.push_op1(3, Program::Velocity as u32);
        self.out.push_mat4(Uniform::ViewProj, &self.view_proj);
        self.out.push_vec4(
            Uniform::CameraDof,
            [
                vel_jitter[0],
                vel_jitter[1],
                cam.depth_proj[0],
                cam.depth_proj[1],
            ],
        );
        self.out.push_vec4(
            Uniform::Pass,
            [0.0, 0.0, 1.0 / p.width as f32, 1.0 / p.height as f32],
        );
        self.out.push_op3(17, 2, SCENE_TARGET, DEPTH_ATTACHMENT);
        for &i in opaque {
            let n = &self.scene.nodes[i];
            let Some(prev_m) = n.prev_transform else {
                continue;
            };
            let rel_curr = relative_transform(n.transform, self.origin);
            let rel_prev = relative_transform(prev_m, self.origin);
            let Some(inv_curr) = rel_curr.inverse() else {
                continue;
            };
            let node_reproject = prev_vp * rel_prev * inv_curr;
            let mesh = self.lod_mesh(NodeId(i));
            let count = self.scene.meshes[mesh.0 as usize].indices.len() as u32;
            self.out.push_mat4_f64(Uniform::Model, &rel_curr.m);
            self.out
                .push_mat4_f64(Uniform::Reproject, &node_reproject.m);
            self.out
                .push_vec4(Uniform::CameraMotion, [0.0, 0.0, n.velocity_scale, 0.0]);
            self.out.push_op1(7, mesh.0);
            self.out.push_op2(8, count, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{encode_frame, FrameBuf};
    use crate::camera::OrbitCamera;
    use crate::commands::{Command, CommandBuffer, Program, Uniform};
    use crate::mesh::Mesh;
    use crate::pipeline::{CameraPost, Post, VELOCITY_TARGET};
    use crate::scene::{Material, Scene};
    use alloc::vec::Vec;
    use simbiguity_math::{Mat4, Vec3};

    fn moving_box_scene() -> Scene {
        let mut s = Scene::new();
        let m = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        s.add_node(m, Mat4::IDENTITY, Material::pbr([0.7; 3], 0.4, 0.0));
        s.nodes[0].prev_transform = Some(Mat4::translation(Vec3::new(-0.15, 0.0, 0.0)));
        s
    }

    fn decode_frame(s: &Scene, buf: &mut FrameBuf, w: u32, h: u32) -> Vec<Command> {
        let mut out = CommandBuffer::new();
        encode_frame(s, &OrbitCamera::default(), w, h, buf, &mut out);
        CommandBuffer::decode(out.words()).unwrap()
    }

    /// Finds the `Uniform::CameraDof` vec4 written while `program` is active.
    fn camera_dof_for(cs: &[Command], program: Program) -> Option<[f32; 4]> {
        let mut current = None;
        for c in cs {
            match c {
                Command::SetProgram(p) => current = Some(*p),
                Command::SetUniformVec4(Uniform::CameraDof, v) if current == Some(program) => {
                    return Some(*v);
                }
                _ => {}
            }
        }
        None
    }

    /// Finds the `Uniform::Pass` vec4 written while `program` is active.
    fn pass_uniform_for(cs: &[Command], program: Program) -> Option<[f32; 4]> {
        let mut current = None;
        for c in cs {
            match c {
                Command::SetProgram(p) => current = Some(*p),
                Command::SetUniformVec4(Uniform::Pass, v) if current == Some(program) => {
                    return Some(*v);
                }
                _ => {}
            }
        }
        None
    }

    /// TAA-only mode (no `CameraPost` motion blur) with a moving opaque node
    /// forwards the frame's non-zero Halton sub-pixel jitter in `CameraDof.xy`
    /// to `Program::Velocity` (matching `Program::Taa`), skips motion-blur
    /// gather passes, and binds `VELOCITY_TARGET` on unit 3 with `u_pass.y == 1`.
    #[test]
    fn taa_only_moving_node_passes_halton_jitter_to_velocity_and_binds_taa_velocity() {
        let mut s = moving_box_scene();
        s.post = Post::filmic().with_taa(true);
        let mut buf = FrameBuf::new();

        for frame_idx in 0..3 {
            let cs = decode_frame(&s, &mut buf, 640, 360);
            let vel_dof = camera_dof_for(&cs, Program::Velocity)
                .expect("Program::Velocity must set CameraDof");
            let taa_dof =
                camera_dof_for(&cs, Program::Taa).expect("Program::Taa must set CameraDof");

            assert_eq!(
                vel_dof[0], taa_dof[0],
                "frame {frame_idx}: Velocity jitter.x must match TAA jitter.x"
            );
            assert_eq!(
                vel_dof[1], taa_dof[1],
                "frame {frame_idx}: Velocity jitter.y must match TAA jitter.y"
            );
            assert!(
                vel_dof[0].abs() + vel_dof[1].abs() > 1e-4,
                "frame {frame_idx}: expected non-zero Halton jitter in Velocity CameraDof.xy, got {vel_dof:?}"
            );
            assert!(
                vel_dof[3].abs() > 1e-4,
                "frame {frame_idx}: expected valid depth_proj in CameraDof.zw, got {vel_dof:?}"
            );

            // Only mode 0 velocity base pass runs (no tile/gather blur passes).
            let motion_passes = cs
                .iter()
                .filter(|c| **c == Command::FullscreenPass(Program::MotionBlur))
                .count();
            assert_eq!(motion_passes, 1);

            let taa_pass = pass_uniform_for(&cs, Program::Taa).expect("TAA must set Pass");
            assert_eq!(taa_pass[1], 1.0, "TAA must read VELOCITY_TARGET");
            assert!(cs.contains(&Command::BindTexture {
                unit: 3,
                target: VELOCITY_TARGET,
                attachment: 0,
            }));
        }
    }

    /// Switching TAA off while physical-camera motion blur stays on sends
    /// `[0.0, 0.0]` jitter in `Program::Velocity`'s `CameraDof.xy` so
    /// unjittered draws never inherit a previous TAA frame's Halton offset.
    #[test]
    fn motion_blur_without_taa_sends_zero_jitter_to_velocity() {
        let mut s = moving_box_scene();
        s.post = Post::filmic().with_taa(true);
        s.post.camera = CameraPost::realistic();
        let mut buf = FrameBuf::new();

        let cs_taa = decode_frame(&s, &mut buf, 640, 360);
        let taa_dof = camera_dof_for(&cs_taa, Program::Velocity).unwrap();
        assert!(taa_dof[0].abs() + taa_dof[1].abs() > 1e-4);

        s.post.taa = false;
        let cs_no_taa = decode_frame(&s, &mut buf, 640, 360);
        let no_taa_dof = camera_dof_for(&cs_no_taa, Program::Velocity).unwrap();
        assert_eq!([no_taa_dof[0], no_taa_dof[1]], [0.0, 0.0]);
        assert_ne!([no_taa_dof[0], no_taa_dof[1]], [taa_dof[0], taa_dof[1]]);
        assert!(no_taa_dof[3].abs() > 1e-4);
    }

    /// Under a distant floating origin, `Program::Velocity` emits camera-relative
    /// `Model` matrices, finite `Reproject` matrices, and the node's custom
    /// `velocity_scale` in `CameraMotion.z`.
    #[test]
    fn floating_origin_moving_node_emits_relative_model_and_velocity_scale() {
        let mut s = moving_box_scene();
        let origin = Vec3::new(10_000.0, 0.0, -5_000.0);
        s.floating_origin = origin;
        s.nodes[0].transform = Mat4::translation(origin + Vec3::new(0.5, 0.0, 0.0));
        s.nodes[0].prev_transform = Some(Mat4::translation(origin + Vec3::new(0.25, 0.0, 0.0)));
        s.nodes[0].velocity_scale = 0.75;
        s.post = Post::filmic().with_taa(true);
        let mut buf = FrameBuf::new();

        let cs = decode_frame(&s, &mut buf, 320, 200);
        let mut active = None;
        let mut model = None;
        let mut reproject = None;
        let mut motion = None;
        for c in &cs {
            match c {
                Command::SetProgram(p) => active = Some(*p),
                Command::SetUniformMat4(Uniform::Model, m) if active == Some(Program::Velocity) => {
                    model = Some(*m);
                }
                Command::SetUniformMat4(Uniform::Reproject, m)
                    if active == Some(Program::Velocity) =>
                {
                    reproject = Some(*m);
                }
                Command::SetUniformVec4(Uniform::CameraMotion, v)
                    if active == Some(Program::Velocity) =>
                {
                    motion = Some(*v);
                }
                _ => {}
            }
        }
        let model = model.expect("Velocity must push Model");
        let reproject = reproject.expect("Velocity must push Reproject");
        let motion = motion.expect("Velocity must push CameraMotion");
        assert!(
            (model[12] - 0.5).abs() < 1e-4,
            "expected relative x=0.5, got {}",
            model[12]
        );
        assert!(
            model[14].abs() < 1e-4,
            "expected relative z=0.0, got {}",
            model[14]
        );
        assert!(reproject.iter().all(|v| v.is_finite()));
        assert_eq!(motion[2], 0.75);
    }

    /// A TAA scene with no moving nodes (`prev_transform = None`) skips the
    /// velocity pass completely and tells `Program::Taa` to use analytic camera
    /// reprojection (`u_pass.y == 0`).
    #[test]
    fn static_scene_with_taa_skips_velocity_pass() {
        let mut s = moving_box_scene();
        s.nodes[0].prev_transform = None;
        s.post = Post::filmic().with_taa(true);
        let mut buf = FrameBuf::new();

        let cs = decode_frame(&s, &mut buf, 320, 200);
        assert!(!cs.contains(&Command::SetProgram(Program::Velocity)));
        assert!(!cs.contains(&Command::FullscreenPass(Program::MotionBlur)));
        let taa_pass = pass_uniform_for(&cs, Program::Taa).expect("TAA must set Pass");
        assert_eq!(taa_pass[1], 0.0);
    }
}
