//! CPU reference of per-node moving-object screen velocity (`velocity.frag` /
//! `wgsl/velocity.wgsl`), including Halton sub-pixel jitter cancellation.

use simbiguity_math::Mat4;

/// Projects a 3D world-space point through column-major clip matrix `m` into
/// OpenGL bottom-left screen UV coordinates `[0, 1]²`.
#[inline]
fn project_world_uv(world: [f64; 3], m: &Mat4) -> [f64; 2] {
    let x = m.m[0] * world[0] + m.m[4] * world[1] + m.m[8] * world[2] + m.m[12];
    let y = m.m[1] * world[0] + m.m[5] * world[1] + m.m[9] * world[2] + m.m[13];
    let w = m.m[3] * world[0] + m.m[7] * world[1] + m.m[11] * world[2] + m.m[15];
    let inv_w = if w.abs() > 1e-12 { 1.0 / w } else { 1.0 };
    [x * inv_w * 0.5 + 0.5, y * inv_w * 0.5 + 0.5]
}

/// Exact CPU reference of `site/js/shaders/velocity.frag` and
/// `site/js/shaders/wgsl/velocity.wgsl`: computes the unjittered screen-space
/// UV motion vector `(curr_uv - prev_uv) * scale` for a world-space point
/// `world` rendered with jittered `view_proj` and reprojected to last frame's
/// unjittered clip space by `reproject = prev_vp * prev_model * inv_curr_model`.
///
/// Subtracting `jitter / render_size` cancels the Halton sub-pixel jitter
/// baked into `view_proj` (required so `Program::Velocity` matches
/// `SCENE_TARGET` depth) so stationary nodes with `prev_transform` emit
/// `[0.0, 0.0]` and moving nodes emit jitter-free motion vectors.
pub fn node_screen_velocity(
    world: [f64; 3],
    view_proj: &Mat4,
    reproject: &Mat4,
    jitter: [f32; 2],
    render_size: [u32; 2],
    velocity_scale: f32,
) -> [f32; 2] {
    let curr_jittered = project_world_uv(world, view_proj);
    let prev_uv = project_world_uv(world, reproject);
    let inv_rw = 1.0 / f64::from(render_size[0].max(1));
    let inv_rh = 1.0 / f64::from(render_size[1].max(1));
    let curr_uv = [
        curr_jittered[0] - f64::from(jitter[0]) * inv_rw,
        curr_jittered[1] - f64::from(jitter[1]) * inv_rh,
    ];
    let scale = if velocity_scale > 0.0 {
        f64::from(velocity_scale)
    } else {
        1.0
    };
    [
        ((curr_uv[0] - prev_uv[0]) * scale) as f32,
        ((curr_uv[1] - prev_uv[1]) * scale) as f32,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::taa::{jitter_matrix, jitter_phase_count, jitter_scaled, JITTER_PERIOD};
    use simbiguity_math::Vec3;

    fn test_camera_vp() -> Mat4 {
        Mat4::perspective(1.0, 16.0 / 9.0, 0.1, 100.0)
            * Mat4::translation(Vec3::new(-0.3, -0.8, -5.0))
    }

    /// Stationary nodes with `prev_transform == transform` emit exact zero
    /// screen velocity across every Halton jitter phase at both native and
    /// upscaled render sizes, proving sub-pixel jitter is cancelled cleanly.
    #[test]
    fn stationary_node_emits_zero_velocity_across_halton_jitter_phases() {
        let vp = test_camera_vp();
        let world = [0.7, 0.4, -0.6];
        for (rw, rh, dw) in [
            (1280u32, 720u32, 1280u32),
            (858, 482, 1280),
            (640, 360, 1280),
        ] {
            let phases = jitter_phase_count(rw, dw);
            for frame in 0..phases {
                let (dx, dy) = jitter_scaled(frame, rw, dw);
                let jittered_vp = jitter_matrix(dx, dy, rw, rh) * vp;
                let vel = node_screen_velocity(
                    world,
                    &jittered_vp,
                    &vp,
                    [dx as f32, dy as f32],
                    [rw, rh],
                    1.0,
                );
                assert!(
                    vel[0].abs() < 1e-6 && vel[1].abs() < 1e-6,
                    "rw={rw} frame={frame} jitter=({dx},{dy}) emitted non-zero stationary velocity {vel:?}"
                );
            }
        }
    }

    /// A moving node under jittered `view_proj` and camera motion produces the
    /// exact unjittered screen-UV displacement across jitter phases and render
    /// scales, and differs from uncancelled jittered projection.
    #[test]
    fn moving_node_matches_unjittered_uv_displacement_under_jitter() {
        let prev_vp = test_camera_vp();
        let curr_vp = Mat4::perspective(1.0, 16.0 / 9.0, 0.1, 100.0)
            * Mat4::translation(Vec3::new(-0.22, -0.85, -4.9));
        let prev_model = Mat4::translation(Vec3::new(0.2, 0.1, -0.1));
        let curr_model = Mat4::translation(Vec3::new(0.45, 0.22, 0.05));
        let local = Vec3::new(0.3, -0.15, 0.25);
        let curr_world = curr_model.transform_point(local);
        let prev_world = prev_model.transform_point(local);
        let reproject = prev_vp * prev_model * curr_model.inverse().unwrap();

        let want_curr = project_world_uv([curr_world.x, curr_world.y, curr_world.z], &curr_vp);
        let want_prev = project_world_uv([prev_world.x, prev_world.y, prev_world.z], &prev_vp);
        let expected = [
            (want_curr[0] - want_prev[0]) as f32,
            (want_curr[1] - want_prev[1]) as f32,
        ];
        assert!(expected[0].abs() > 1e-3 && expected[1].abs() > 1e-3);

        for (rw, rh, dw) in [(640u32, 360u32, 640u32), (320, 180, 640)] {
            for frame in 0..JITTER_PERIOD {
                let (dx, dy) = jitter_scaled(frame, rw, dw);
                let jittered_vp = jitter_matrix(dx, dy, rw, rh) * curr_vp;
                let got = node_screen_velocity(
                    [curr_world.x, curr_world.y, curr_world.z],
                    &jittered_vp,
                    &reproject,
                    [dx as f32, dy as f32],
                    [rw, rh],
                    1.0,
                );
                assert!(
                    (got[0] - expected[0]).abs() < 1e-5 && (got[1] - expected[1]).abs() < 1e-5,
                    "rw={rw} frame={frame}: got {got:?}, expected {expected:?}"
                );
            }
        }
    }

    /// `velocity_scale` linearly scales the output vector when positive and
    /// falls back to `1.0` when zero or negative, matching the GPU shader guard.
    #[test]
    fn velocity_scale_scales_motion_and_non_positive_defaults_to_one() {
        let vp = test_camera_vp();
        let prev_model = Mat4::translation(Vec3::new(0.0, 0.0, 0.0));
        let curr_model = Mat4::translation(Vec3::new(0.3, -0.15, 0.0));
        let reproject = vp * prev_model * curr_model.inverse().unwrap();
        let world = [0.3, -0.15, 0.0];
        let (dx, dy) = jitter_scaled(3, 400, 400);
        let jittered_vp = jitter_matrix(dx, dy, 400, 300) * vp;

        let unit = node_screen_velocity(
            world,
            &jittered_vp,
            &reproject,
            [dx as f32, dy as f32],
            [400, 300],
            1.0,
        );
        let half = node_screen_velocity(
            world,
            &jittered_vp,
            &reproject,
            [dx as f32, dy as f32],
            [400, 300],
            0.5,
        );
        let twice = node_screen_velocity(
            world,
            &jittered_vp,
            &reproject,
            [dx as f32, dy as f32],
            [400, 300],
            2.0,
        );
        let zero = node_screen_velocity(
            world,
            &jittered_vp,
            &reproject,
            [dx as f32, dy as f32],
            [400, 300],
            0.0,
        );
        let neg = node_screen_velocity(
            world,
            &jittered_vp,
            &reproject,
            [dx as f32, dy as f32],
            [400, 300],
            -2.5,
        );

        assert!((half[0] - unit[0] * 0.5).abs() < 1e-6);
        assert!((half[1] - unit[1] * 0.5).abs() < 1e-6);
        assert!((twice[0] - unit[0] * 2.0).abs() < 1e-6);
        assert!((twice[1] - unit[1] * 2.0).abs() < 1e-6);
        assert_eq!(zero, unit);
        assert_eq!(neg, unit);
    }

    /// Zero render dimensions and degenerate zero-w clip matrices remain finite
    /// without dividing by zero or panicking.
    #[test]
    fn degenerate_render_size_and_zero_clip_w_stay_finite() {
        let zero_mat = Mat4 { m: [0.0; 16] };
        let vel = node_screen_velocity(
            [1.0, 2.0, 3.0],
            &zero_mat,
            &zero_mat,
            [0.25, -0.25],
            [0, 0],
            1.0,
        );
        assert!(vel[0].is_finite() && vel[1].is_finite());
        assert!((vel[0] - (-0.25)).abs() < 1e-6);
        assert!((vel[1] - 0.25).abs() < 1e-6);
    }
}
