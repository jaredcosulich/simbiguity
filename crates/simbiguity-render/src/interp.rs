//! Per-node fixed-step transform interpolation.
//!
//! Fixed-timestep simulations update at a constant rate (for example 60 Hz),
//! while displays present at 60, 120 or 144 Hz. Storing a node's previous and
//! current fixed-step transforms in [`StepTransforms`] lets [`crate::Scene::interpolate`]
//! blend between them at the clock's accumulator fraction `alpha ∈ [0, 1]`
//! without altering the simulation state, while simultaneously recording each
//! node's previous *rendered* frame transform into [`crate::Node::prev_transform`]
//! so `Program::Velocity` emits exact per-pixel motion vectors for TAA and
//! motion blur.

mod decompose;
mod scene_methods;

pub use decompose::decompose_trs;

use simbiguity_core::lerp;
use simbiguity_geometry::Transform;
use simbiguity_math::{clamp_f64, Mat4, Vec3};

#[derive(Debug, Clone, Copy, PartialEq)]
enum StepRepr {
    Pose {
        previous: Transform,
        current: Transform,
    },
    Matrix {
        previous: Mat4,
        current: Mat4,
    },
}

/// Previous and current fixed-step transforms of a moving [`crate::Node`].
///
/// Translation and scale interpolate linearly via [`simbiguity_core::lerp`]
/// (exact at both endpoints `alpha = 0.0` and `alpha = 1.0`), and orientation
/// interpolates along the shortest arc via [`simbiguity_math::Quat::slerp`] so rotating bodies
/// never shrink or shear mid-step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StepTransforms {
    repr: StepRepr,
}

impl StepTransforms {
    /// Starts a tracked node at rest at `pose` (`previous == current == pose`).
    pub const fn from_pose(pose: Transform) -> StepTransforms {
        StepTransforms {
            repr: StepRepr::Pose {
                previous: pose,
                current: pose,
            },
        }
    }

    /// Tracks explicit `previous` (`alpha = 0`) and `current` (`alpha = 1`)
    /// TRS poses.
    pub const fn from_poses(previous: Transform, current: Transform) -> StepTransforms {
        StepTransforms {
            repr: StepRepr::Pose { previous, current },
        }
    }

    /// Starts a tracked node at rest at `transform` (`previous == current`).
    pub const fn from_mat4(transform: Mat4) -> StepTransforms {
        StepTransforms {
            repr: StepRepr::Matrix {
                previous: transform,
                current: transform,
            },
        }
    }

    /// Tracks explicit `previous` (`alpha = 0`) and `current` (`alpha = 1`)
    /// model → world matrices.
    pub const fn new(previous: Mat4, current: Mat4) -> StepTransforms {
        StepTransforms {
            repr: StepRepr::Matrix { previous, current },
        }
    }

    /// The transform at the start of the latest fixed step (`alpha = 0`).
    pub fn previous(&self) -> Mat4 {
        match self.repr {
            StepRepr::Pose { previous, .. } => previous.to_mat4(),
            StepRepr::Matrix { previous, .. } => previous,
        }
    }

    /// The transform at the end of the latest fixed step (`alpha = 1`).
    pub fn current(&self) -> Mat4 {
        match self.repr {
            StepRepr::Pose { current, .. } => current.to_mat4(),
            StepRepr::Matrix { current, .. } => current,
        }
    }

    /// The previous step's TRS pose when stored directly or decomposable from
    /// its matrix.
    pub fn previous_pose(&self) -> Option<Transform> {
        match self.repr {
            StepRepr::Pose { previous, .. } => Some(previous),
            StepRepr::Matrix { previous, .. } => decompose_trs(&previous),
        }
    }

    /// The current step's TRS pose when stored directly or decomposable from
    /// its matrix.
    pub fn current_pose(&self) -> Option<Transform> {
        match self.repr {
            StepRepr::Pose { current, .. } => Some(current),
            StepRepr::Matrix { current, .. } => decompose_trs(&current),
        }
    }

    /// Copies the current step transform into `previous` before running the
    /// next fixed simulation step.
    pub fn begin_step(&mut self) {
        match &mut self.repr {
            StepRepr::Pose { previous, current } => *previous = *current,
            StepRepr::Matrix { previous, current } => *previous = *current,
        }
    }

    /// Replaces the current step transform with `next`, keeping `previous`
    /// intact.
    pub fn set_current_pose(&mut self, next: Transform) {
        match &mut self.repr {
            StepRepr::Pose { current, .. } => *current = next,
            StepRepr::Matrix { current, .. } => *current = next.to_mat4(),
        }
    }

    /// Replaces the current step matrix with `next`, keeping `previous` intact.
    pub fn set_current_mat4(&mut self, next: Mat4) {
        match self.repr {
            StepRepr::Pose { previous, .. } => {
                self.repr = StepRepr::Matrix {
                    previous: previous.to_mat4(),
                    current: next,
                };
            }
            StepRepr::Matrix { previous, .. } => {
                self.repr = StepRepr::Matrix {
                    previous,
                    current: next,
                };
            }
        }
    }

    /// Advances one fixed step to `next` (`previous = current`, `current = next`).
    pub fn push_pose(&mut self, next: Transform) {
        self.begin_step();
        self.set_current_pose(next);
    }

    /// Advances one fixed step to matrix `next` (`previous = current`, `current = next`).
    pub fn push_mat4(&mut self, next: Mat4) {
        self.begin_step();
        self.set_current_mat4(next);
    }

    /// Returns the model → world matrix `alpha` of the way from `previous`
    /// (`0.0`) to `current` (`1.0`). Non-finite `alpha` falls back to `1.0`.
    #[inline(never)]
    pub fn interpolate(&self, alpha: f64) -> Mat4 {
        match self.repr {
            StepRepr::Pose { previous, current } => {
                interpolate_pose(&previous, &current, alpha).to_mat4()
            }
            StepRepr::Matrix { previous, current } => interpolate_mat4(&previous, &current, alpha),
        }
    }
}

/// Sanitises an interpolation factor into `[0.0, 1.0]`; non-finite values
/// resolve to `1.0` (the latest simulated state).
fn sanitize_alpha(alpha: f64) -> f64 {
    if alpha.is_finite() {
        clamp_f64(alpha, 0.0, 1.0)
    } else {
        1.0
    }
}

/// Componentwise exact linear interpolation of two 3D vectors using
/// [`simbiguity_core::lerp`].
fn lerp_vec3(previous: Vec3, current: Vec3, alpha: f64) -> Vec3 {
    Vec3::new(
        lerp(previous.x, current.x, alpha),
        lerp(previous.y, current.y, alpha),
        lerp(previous.z, current.z, alpha),
    )
}

/// Interpolates between `previous` (`alpha = 0`) and `current` (`alpha = 1`)
/// in TRS space: exact linear interpolation for position and scale, and
/// shortest-arc [`simbiguity_math::Quat::slerp`] for orientation.
#[inline(never)]
pub fn interpolate_pose(previous: &Transform, current: &Transform, alpha: f64) -> Transform {
    let a = sanitize_alpha(alpha);
    if a == 0.0 || previous == current {
        return *previous;
    }
    if a == 1.0 {
        return *current;
    }
    Transform {
        position: lerp_vec3(previous.position, current.position, a),
        rotation: previous.rotation.slerp(current.rotation, a),
        scale: lerp_vec3(previous.scale, current.scale, a),
    }
}

/// Componentwise exact linear interpolation of all 16 entries of two matrices
/// using [`simbiguity_core::lerp`], used when TRS decomposition is unavailable.
fn lerp_mat4_elements(previous: &Mat4, current: &Mat4, alpha: f64) -> Mat4 {
    let mut m = [0.0; 16];
    for (dst, (&p, &c)) in m.iter_mut().zip(previous.m.iter().zip(current.m.iter())) {
        *dst = lerp(p, c, alpha);
    }
    Mat4 { m }
}

/// Interpolates between two affine model → world matrices `previous` (`alpha = 0`)
/// and `current` (`alpha = 1`).
///
/// Endpoints (`alpha <= 0` and `alpha >= 1`) return `previous` and `current`
/// bit-identically. For interior `alpha`, both matrices are decomposed into
/// translation, unit quaternion rotation, and scale so rigid rotations slerp
/// cleanly without shrinking or shearing; degenerate or sheared matrices fall
/// back to exact elementwise [`simbiguity_core::lerp`].
#[inline(never)]
pub fn interpolate_mat4(previous: &Mat4, current: &Mat4, alpha: f64) -> Mat4 {
    let a = sanitize_alpha(alpha);
    if a == 0.0 || previous == current {
        return *previous;
    }
    if a == 1.0 {
        return *current;
    }
    if let (Some(p), Some(c)) = (decompose_trs(previous), decompose_trs(current)) {
        return interpolate_pose(&p, &c, a).to_mat4();
    }
    lerp_mat4_elements(previous, current, a)
}

#[cfg(test)]
mod tests {
    use simbiguity_math::{float, Quat};

    use super::*;

    fn pose(pos: Vec3, rot: Quat, scale: Vec3) -> Transform {
        Transform {
            position: pos,
            rotation: rot,
            scale,
        }
    }

    /// `sanitize_alpha` clamps finite values to `[0, 1]` and maps NaN or
    /// infinities to `1.0` so non-finite frame fractions show the latest state.
    #[test]
    fn sanitize_alpha_clamps_finite_and_recovers_non_finite() {
        assert_eq!(sanitize_alpha(-0.5), 0.0);
        assert_eq!(sanitize_alpha(0.0), 0.0);
        assert_eq!(sanitize_alpha(0.35), 0.35);
        assert_eq!(sanitize_alpha(1.0), 1.0);
        assert_eq!(sanitize_alpha(2.5), 1.0);
        assert_eq!(sanitize_alpha(f64::NAN), 1.0);
        assert_eq!(sanitize_alpha(f64::INFINITY), 1.0);
        assert_eq!(sanitize_alpha(f64::NEG_INFINITY), 1.0);
    }

    /// `lerp_vec3` matches both endpoints bit-identically and blends each
    /// coordinate linearly across interior alpha values.
    #[test]
    fn lerp_vec3_is_exact_at_endpoints_and_linear_inside() {
        let a = Vec3::new(0.1, -2.0, 3.3);
        let b = Vec3::new(0.7, 6.0, -0.7);
        assert_eq!(lerp_vec3(a, b, 0.0), a);
        assert_eq!(lerp_vec3(a, b, 1.0), b);
        let mid = lerp_vec3(a, b, 0.25);
        assert!((mid - Vec3::new(0.25, 0.0, 2.3)).length() < 1e-12);
    }

    /// `lerp_mat4_elements` blends all 16 entries linearly with exact endpoints.
    #[test]
    fn lerp_mat4_elements_blends_all_lanes() {
        let a = Mat4::IDENTITY;
        let b = Mat4::translation(Vec3::new(4.0, -8.0, 12.0));
        assert_eq!(lerp_mat4_elements(&a, &b, 0.0), a);
        assert_eq!(lerp_mat4_elements(&a, &b, 1.0), b);
        let mid = lerp_mat4_elements(&a, &b, 0.5);
        assert_eq!(mid.m[12], 2.0);
        assert_eq!(mid.m[13], -4.0);
        assert_eq!(mid.m[14], 6.0);
        assert_eq!(mid.m[0], 1.0);
    }

    /// `interpolate_pose` returns exact endpoints, blends position and scale
    /// linearly, and slerps along the shortest arc even when quaternions lie
    /// in opposite hemispheres (`q` vs `-q`).
    #[test]
    fn interpolate_pose_endpoints_and_shortest_arc_slerp() {
        let q0 = Quat::IDENTITY;
        let q1 = Quat::from_axis_angle(Vec3::Y, core::f64::consts::FRAC_PI_2);
        let p0 = pose(Vec3::new(1.0, 2.0, 3.0), q0, Vec3::new(1.0, 2.0, 3.0));
        let p1 = pose(Vec3::new(5.0, 6.0, 7.0), q1, Vec3::new(3.0, 4.0, 5.0));

        assert_eq!(interpolate_pose(&p0, &p1, 0.0), p0);
        assert_eq!(interpolate_pose(&p0, &p1, 1.0), p1);
        assert_eq!(interpolate_pose(&p0, &p1, f64::NAN), p1);
        assert_eq!(interpolate_pose(&p0, &p0, 0.4), p0);

        let mid = interpolate_pose(&p0, &p1, 0.5);
        assert!((mid.position - Vec3::new(3.0, 4.0, 5.0)).length() < 1e-12);
        assert!((mid.scale - Vec3::new(2.0, 3.0, 4.0)).length() < 1e-12);
        let expected_v =
            Quat::from_axis_angle(Vec3::Y, core::f64::consts::FRAC_PI_4).rotate(Vec3::X);
        assert!((mid.rotation.rotate(Vec3::X) - expected_v).length() < 1e-12);

        // Negated target quaternion represents the same rotation; shortest arc
        // must match the positive hemisphere result.
        let p1_neg = pose(p1.position, Quat::new(-q1.w, -q1.x, -q1.y, -q1.z), p1.scale);
        let mid_neg = interpolate_pose(&p0, &p1_neg, 0.5);
        assert!((mid_neg.rotation.rotate(Vec3::X) - expected_v).length() < 1e-12);
    }

    /// `interpolate_mat4` preserves rigid-body scale via TRS slerp (so a 90°
    /// turn at `alpha = 0.5` keeps unit basis length instead of shrinking to
    /// `cos 45° ≈ 0.707`), returns bit-identical endpoints, and falls back to
    /// elementwise lerp on sheared matrices.
    #[test]
    fn interpolate_mat4_slerps_rigid_rotations_and_falls_back_on_shear() {
        let a = Mat4::IDENTITY;
        let b = Mat4::rotation(Quat::from_axis_angle(Vec3::Z, core::f64::consts::FRAC_PI_2));
        assert_eq!(interpolate_mat4(&a, &b, 0.0), a);
        assert_eq!(interpolate_mat4(&a, &b, 1.0), b);
        assert_eq!(interpolate_mat4(&a, &a, 0.5), a);

        let mid = interpolate_mat4(&a, &b, 0.5);
        let x_col = Vec3::new(mid.m[0], mid.m[1], mid.m[2]);
        assert!(
            float::abs(x_col.length() - 1.0) < 1e-12,
            "slerped basis vector must keep unit length, got {}",
            x_col.length()
        );
        let angle = float::atan2(x_col.y, x_col.x);
        assert!(float::abs(angle - core::f64::consts::FRAC_PI_4) < 1e-12);

        // Sheared matrix cannot decompose into TRS and falls back to elementwise lerp.
        let mut sheared = Mat4::IDENTITY;
        sheared.m[4] = 1.0;
        let mid_sheared = interpolate_mat4(&a, &sheared, 0.5);
        assert_eq!(mid_sheared.m[4], 0.5);
        assert_eq!(interpolate_mat4(&a, &sheared, 1.0), sheared);
    }

    /// `StepTransforms` covers both `Pose` and `Matrix` representations across
    /// constructors, accessors, `begin_step`, `set_current_*`, `push_*`, and
    /// `interpolate`, including upgrading `Pose` to `Matrix` when given a raw
    /// matrix.
    #[test]
    fn step_transforms_pose_and_matrix_lifecycle() {
        let p0 = pose(
            Vec3::new(0.0, 1.0, 0.0),
            Quat::IDENTITY,
            Vec3::new(1.0, 1.0, 1.0),
        );
        let p1 = pose(
            Vec3::new(4.0, 1.0, 0.0),
            Quat::IDENTITY,
            Vec3::new(1.0, 1.0, 1.0),
        );
        let p2 = pose(
            Vec3::new(8.0, 1.0, 0.0),
            Quat::IDENTITY,
            Vec3::new(1.0, 1.0, 1.0),
        );

        let mut st = StepTransforms::from_pose(p0);
        assert_eq!(st.previous_pose(), Some(p0));
        assert_eq!(st.current_pose(), Some(p0));
        assert_eq!(st.previous(), p0.to_mat4());
        assert_eq!(st.current(), p0.to_mat4());

        st.begin_step();
        st.set_current_pose(p1);
        assert_eq!(st.previous_pose(), Some(p0));
        assert_eq!(st.current_pose(), Some(p1));
        assert!((st.interpolate(0.25).m[12] - 1.0).abs() < 1e-12);

        st.push_pose(p2);
        assert_eq!(st.previous_pose(), Some(p1));
        assert_eq!(st.current_pose(), Some(p2));
        assert!((st.interpolate(0.5).m[12] - 6.0).abs() < 1e-12);

        // `from_poses` builds explicit endpoints directly.
        let explicit = StepTransforms::from_poses(p0, p1);
        assert!((explicit.interpolate(0.5).m[12] - 2.0).abs() < 1e-12);

        // Promoting a Pose representation via `set_current_mat4` keeps `previous`.
        let m3 = Mat4::translation(Vec3::new(12.0, 1.0, 0.0));
        st.set_current_mat4(m3);
        assert_eq!(st.previous(), p1.to_mat4());
        assert_eq!(st.current(), m3);
        assert!((st.interpolate(0.5).m[12] - 8.0).abs() < 1e-12);

        // Matrix constructors, `push_mat4`, `set_current_pose` on Matrix repr,
        // and non-decomposable sheared matrix reporting `None` for poses.
        let m_a = Mat4::translation(Vec3::new(1.0, 0.0, 0.0));
        let m_b = Mat4::translation(Vec3::new(5.0, 0.0, 0.0));
        let mut mat_st = StepTransforms::from_mat4(m_a);
        assert_eq!(mat_st.previous(), m_a);
        assert_eq!(mat_st.current(), m_a);
        mat_st.push_mat4(m_b);
        assert!((mat_st.interpolate(0.5).m[12] - 3.0).abs() < 1e-12);
        assert!(mat_st.previous_pose().is_some());
        assert!(mat_st.current_pose().is_some());

        mat_st.set_current_pose(p2);
        assert_eq!(mat_st.current(), p2.to_mat4());

        let mut sheared = Mat4::IDENTITY;
        sheared.m[4] = 0.5;
        let shear_st = StepTransforms::new(Mat4::IDENTITY, sheared);
        assert!(shear_st.previous_pose().is_some());
        assert_eq!(shear_st.current_pose(), None);
        assert_eq!(shear_st.interpolate(0.5).m[4], 0.25);
    }
}
