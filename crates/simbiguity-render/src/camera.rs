//! Perspective cameras: one that orbits a target point, and one that walks
//! around at eye height looking where you point it.

use simbiguity_math::{float, Mat4, Vec3};

pub use crate::physical_camera::{
    ExposureMode, PhysicalCamera, BASE_ISO, FULL_FRAME_SENSOR_MM, MAX_ISO, MIN_FOCUS_M,
};
use crate::pick::Ray;

/// What the frame compiler needs from any camera: where the eye is, and the
/// matrix that takes a world point to clip space.
///
/// Both [`OrbitCamera`] and [`FirstPersonCamera`] implement it, so
/// [`crate::encode_frame`] draws through either.
pub trait Camera {
    /// Where the camera is, world space.
    fn eye(&self) -> Vec3;
    /// World → clip for a viewport of `aspect` = width / height.
    fn view_projection(&self, aspect: f64) -> Mat4;
    /// Vertical field of view, radians (level of detail measures size on
    /// screen with it).
    fn fov_y(&self) -> f64;
}

impl Camera for OrbitCamera {
    fn eye(&self) -> Vec3 {
        OrbitCamera::eye(self)
    }
    fn view_projection(&self, aspect: f64) -> Mat4 {
        OrbitCamera::view_projection(self, aspect)
    }
    fn fov_y(&self) -> f64 {
        self.fov_y
    }
}

/// How far one footstep carries a walker, metres. Head-bob rises and falls
/// once per step.
pub const STEP_LENGTH: f64 = 0.7;

/// A camera you walk with: it stands at `position` (the eye, about 1.6 m
/// above the floor) and looks along `yaw` and `pitch`.
///
/// `yaw` turns around the vertical axis; at `yaw = 0` the camera looks
/// toward −Z, and a positive yaw turns it to the left (counter-clockwise
/// seen from above), the same convention as [`OrbitCamera`]. `pitch` tilts
/// the gaze up (positive) or down, and stays short of straight up or down,
/// where "forward" would stop meaning anything.
///
/// **Head-bob** lifts and drops the eye by `head_bob` metres once per
/// footstep as you walk. It helps some people feel the motion and makes
/// others queasy, so it is `0` (off) by default.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FirstPersonCamera {
    /// Where the eye stands, metres (not including head-bob).
    pub position: Vec3,
    /// Heading around +Y, radians; `0` looks toward −Z.
    pub yaw: f64,
    /// Up/down tilt, radians; kept within `±max_pitch`.
    pub pitch: f64,
    /// Vertical field of view, radians.
    pub fov_y: f64,
    /// Near clip plane distance.
    pub near: f64,
    /// Far clip plane distance.
    pub far: f64,
    /// The steepest allowed look up or down.
    pub max_pitch: f64,
    /// Head-bob height, metres; `0` turns it off.
    pub head_bob: f64,
    /// How far along the current footstep cycle the walker is, radians.
    pub bob_phase: f64,
}

impl Default for FirstPersonCamera {
    fn default() -> FirstPersonCamera {
        FirstPersonCamera {
            position: Vec3::new(0.0, 1.6, 0.0),
            yaw: 0.0,
            pitch: 0.0,
            fov_y: 70f64.to_radians(),
            near: 0.05,
            far: 100.0,
            max_pitch: 85f64.to_radians(),
            head_bob: 0.0,
            bob_phase: 0.0,
        }
    }
}

impl FirstPersonCamera {
    /// The unit direction the camera looks along.
    pub fn forward(&self) -> Vec3 {
        let (sy, cy) = float::sin_cos(self.yaw);
        let (sp, cp) = float::sin_cos(self.pitch);
        Vec3::new(-sy * cp, sp, -cy * cp)
    }

    /// The unit direction "straight ahead" along the floor, ignoring pitch:
    /// the way you walk when you press forward.
    pub fn heading(&self) -> Vec3 {
        let (sy, cy) = float::sin_cos(self.yaw);
        Vec3::new(-sy, 0.0, -cy)
    }

    /// The unit direction to your right along the floor: the way you
    /// sidestep (strafe).
    pub fn right(&self) -> Vec3 {
        let (sy, cy) = float::sin_cos(self.yaw);
        Vec3::new(cy, 0.0, -sy)
    }

    /// Where the eye is right now, head-bob included.
    pub fn eye(&self) -> Vec3 {
        self.position + Vec3::new(0.0, self.head_bob * float::sin(self.bob_phase), 0.0)
    }

    /// World → view matrix.
    pub fn view(&self) -> Mat4 {
        let eye = self.eye();
        Mat4::look_at(eye, eye + self.forward(), Vec3::Y)
    }

    /// View → clip matrix for a viewport of `aspect` = width / height.
    pub fn projection(&self, aspect: f64) -> Mat4 {
        Mat4::perspective(self.fov_y, aspect, self.near, self.far)
    }

    /// World → clip, the product the vertex shader uses.
    pub fn view_projection(&self, aspect: f64) -> Mat4 {
        self.projection(aspect) * self.view()
    }

    /// Turns by `d_yaw` and tilts by `d_pitch` (radians); the tilt stops at
    /// `±max_pitch`.
    pub fn look(&mut self, d_yaw: f64, d_pitch: f64) {
        if d_yaw.is_finite() {
            self.yaw += d_yaw;
        }
        if d_pitch.is_finite() {
            self.pitch += d_pitch;
        }
        self.pitch = simbiguity_math::clamp_f64(self.pitch, -self.max_pitch, self.max_pitch);
    }

    /// Where a walk of `forward` metres ahead and `strafe` metres to the
    /// right would end, without moving. Walking never changes height.
    pub fn step_target(&self, forward: f64, strafe: f64) -> Vec3 {
        self.position + self.heading() * forward + self.right() * strafe
    }

    /// Walks `forward` metres ahead and `strafe` metres right, and advances
    /// the head-bob by the distance covered (one rise and fall per
    /// [`STEP_LENGTH`]).
    pub fn walk(&mut self, forward: f64, strafe: f64) {
        let to = self.step_target(forward, strafe);
        self.move_to(to);
    }

    /// Moves the eye to `to` (same height rules as [`Self::walk`]), advancing
    /// the head-bob by the distance covered.
    pub fn move_to(&mut self, to: Vec3) {
        let to = Vec3::new(to.x, self.position.y, to.z);
        let d = (to - self.position).length();
        if !d.is_finite() {
            return;
        }
        self.position = to;
        let tau = core::f64::consts::TAU;
        self.bob_phase = (self.bob_phase + d / STEP_LENGTH * tau) % tau;
    }

    /// Where `p` lands on a `width × height` viewport, in pixels from the
    /// top-left corner; `None` if it is behind the camera.
    pub fn project(&self, p: Vec3, width: f64, height: f64) -> Option<(f64, f64)> {
        let view = self.view().transform_point(p);
        if view.z >= 0.0 {
            return None;
        }
        let ndc = self.projection(width / height).transform_point(view);
        Some(((ndc.x + 1.0) * 0.5 * width, (1.0 - ndc.y) * 0.5 * height))
    }
}

impl Camera for FirstPersonCamera {
    fn eye(&self) -> Vec3 {
        FirstPersonCamera::eye(self)
    }
    fn view_projection(&self, aspect: f64) -> Mat4 {
        FirstPersonCamera::view_projection(self, aspect)
    }
    fn fov_y(&self) -> f64 {
        self.fov_y
    }
}

/// Creates an orthographic projection matrix.
pub fn orthographic_projection(
    left: f64,
    right: f64,
    bottom: f64,
    top: f64,
    near: f64,
    far: f64,
) -> Mat4 {
    let tx = -(right + left) / (right - left);
    let ty = -(top + bottom) / (top - bottom);
    let tz = -(far + near) / (far - near);
    Mat4 {
        m: [
            2.0 / (right - left),
            0.0,
            0.0,
            0.0,
            0.0,
            2.0 / (top - bottom),
            0.0,
            0.0,
            0.0,
            0.0,
            -2.0 / (far - near),
            0.0,
            tx,
            ty,
            tz,
            1.0,
        ],
    }
}

/// A camera on a sphere around `target`: drag to orbit, scroll to zoom.
///
/// `yaw` turns around the vertical axis (0 looks from +Z toward −Z);
/// `pitch` is elevation above the target's horizon. Both are radians.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrbitCamera {
    /// The point looked at.
    pub target: Vec3,
    /// Angle around +Y, radians.
    pub yaw: f64,
    /// Elevation, radians; kept within `[min_pitch, max_pitch]`.
    pub pitch: f64,
    /// Distance from the target; kept within `[min_distance, max_distance]`.
    pub distance: f64,
    /// Vertical field of view, radians.
    pub fov_y: f64,
    /// Near clip plane distance.
    pub near: f64,
    /// Far clip plane distance.
    pub far: f64,
    /// Lowest allowed pitch.
    pub min_pitch: f64,
    /// Highest allowed pitch (just short of straight down, where yaw is undefined).
    pub max_pitch: f64,
    /// Closest allowed zoom.
    pub min_distance: f64,
    /// Farthest allowed zoom.
    pub max_distance: f64,
}

impl Default for OrbitCamera {
    fn default() -> OrbitCamera {
        OrbitCamera {
            target: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.5,
            distance: 10.0,
            fov_y: 45f64.to_radians(),
            near: 0.1,
            far: 200.0,
            min_pitch: 0.05,
            max_pitch: 1.5,
            min_distance: 2.0,
            max_distance: 40.0,
        }
    }
}

impl OrbitCamera {
    /// Where the camera is.
    pub fn eye(&self) -> Vec3 {
        let (sy, cy) = float::sin_cos(self.yaw);
        let (sp, cp) = float::sin_cos(self.pitch);
        self.target + Vec3::new(cp * sy, sp, cp * cy) * self.distance
    }

    /// World → view matrix.
    pub fn view(&self) -> Mat4 {
        Mat4::look_at(self.eye(), self.target, Vec3::Y)
    }

    /// View → clip matrix for a viewport of `aspect` = width / height.
    pub fn projection(&self, aspect: f64) -> Mat4 {
        Mat4::perspective(self.fov_y, aspect, self.near, self.far)
    }

    /// World → clip, the product the vertex shader uses.
    pub fn view_projection(&self, aspect: f64) -> Mat4 {
        self.projection(aspect) * self.view()
    }

    /// Re-applies the pitch and distance limits.
    pub fn clamp(&mut self) {
        self.pitch = simbiguity_math::clamp_f64(self.pitch, self.min_pitch, self.max_pitch);
        self.distance =
            simbiguity_math::clamp_f64(self.distance, self.min_distance, self.max_distance);
    }

    /// Turns by `d_yaw` and tilts by `d_pitch` (radians), within limits.
    pub fn orbit(&mut self, d_yaw: f64, d_pitch: f64) {
        self.yaw += d_yaw;
        self.pitch += d_pitch;
        self.clamp();
    }

    /// Multiplies the distance by `factor` (below 1 moves closer), within limits.
    pub fn zoom(&mut self, factor: f64) {
        if factor.is_finite() && factor > 0.0 {
            self.distance *= factor;
        }
        self.clamp();
    }

    /// Where `p` lands on a `width × height` viewport, in pixels from the
    /// top-left corner; `None` if it is behind the camera.
    pub fn project(&self, p: Vec3, width: f64, height: f64) -> Option<(f64, f64)> {
        let view = self.view().transform_point(p);
        if view.z >= 0.0 {
            return None; // the camera looks down −Z
        }
        let ndc = self.projection(width / height).transform_point(view);
        Some(((ndc.x + 1.0) * 0.5 * width, (1.0 - ndc.y) * 0.5 * height))
    }

    /// The ray from the eye through pixel `(px, py)` (top-left origin).
    pub fn ray(&self, px: f64, py: f64, width: f64, height: f64) -> Ray {
        let ndc_x = 2.0 * px / width - 1.0;
        let ndc_y = 1.0 - 2.0 * py / height;
        let inv = self
            .view_projection(width / height)
            .inverse()
            .unwrap_or(Mat4::IDENTITY);
        let near = inv.transform_point(Vec3::new(ndc_x, ndc_y, -1.0));
        let far = inv.transform_point(Vec3::new(ndc_x, ndc_y, 1.0));
        let eye = self.eye();
        Ray {
            origin: eye,
            dir: (far - near)
                .normalize()
                .unwrap_or((self.target - eye).normalize().unwrap_or(-Vec3::Z)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cam() -> OrbitCamera {
        OrbitCamera {
            yaw: 0.0,
            pitch: 0.0,
            min_pitch: -1.0,
            ..OrbitCamera::default()
        }
    }

    /// With zero yaw and pitch the eye sits on +Z at the orbit distance.
    #[test]
    fn eye_sits_on_the_orbit_sphere() {
        assert!((cam().eye() - Vec3::new(0.0, 0.0, 10.0)).length() < 1e-12);
        let c = OrbitCamera::default();
        assert!((c.eye().distance(c.target) - c.distance).abs() < 1e-9);
    }

    /// The target projects to the viewport centre, and a point to its right lands right of centre.
    #[test]
    fn project_lands_known_points_on_known_pixels() {
        let c = cam();
        let (x, y) = c.project(Vec3::ZERO, 800.0, 600.0).unwrap();
        assert!((x - 400.0).abs() < 1e-6 && (y - 300.0).abs() < 1e-6);
        let (rx, ry) = c.project(Vec3::new(1.0, 1.0, 0.0), 800.0, 600.0).unwrap();
        assert!(
            rx > 400.0 && ry < 300.0,
            "right and up on screen: {rx},{ry}"
        );
    }

    /// A point behind the camera has no place on screen, so `project` returns
    /// `None` for it instead of a mirrored, misleading pixel.
    #[test]
    fn points_behind_the_camera_do_not_project() {
        assert_eq!(cam().project(Vec3::new(0.0, 0.0, 20.0), 800.0, 600.0), None);
    }

    /// A ray through a projected pixel passes back through the point.
    #[test]
    fn ray_inverts_project() {
        let c = OrbitCamera::default();
        let p = Vec3::new(0.7, 0.2, -0.4);
        let (x, y) = c.project(p, 640.0, 400.0).unwrap();
        let r = c.ray(x, y, 640.0, 400.0);
        assert!((r.dir.length() - 1.0).abs() < 1e-9);
        let t = (p - r.origin).dot(r.dir);
        assert!(r.at(t).distance(p) < 1e-6);
    }

    /// Orbiting clamps the pitch to its limits.
    #[test]
    fn orbit_clamps_pitch() {
        let mut c = OrbitCamera::default();
        c.orbit(0.3, 10.0);
        assert_eq!(c.pitch, c.max_pitch);
        assert!((c.yaw - 0.3).abs() < 1e-12);
        c.orbit(0.0, -10.0);
        assert_eq!(c.pitch, c.min_pitch);
    }

    /// Zoom scales distance within limits and ignores nonsense factors.
    #[test]
    fn zoom_scales_within_limits() {
        let mut c = OrbitCamera::default();
        c.zoom(0.5);
        assert_eq!(c.distance, 5.0);
        c.zoom(0.0);
        c.zoom(f64::NAN);
        c.zoom(-2.0);
        assert_eq!(c.distance, 5.0);
        c.zoom(100.0);
        assert_eq!(c.distance, c.max_distance);
        c.zoom(0.0001);
        assert_eq!(c.distance, c.min_distance);
    }

    /// The view-projection is the projection times the view.
    #[test]
    fn view_projection_composes() {
        let c = OrbitCamera::default();
        assert_eq!(c.view_projection(1.5), c.projection(1.5) * c.view());
    }

    /// Verifies that the orthographic projection correctly transforms coordinates within the bounds.
    #[test]
    fn orthographic_works() {
        let p = orthographic_projection(0.0, 100.0, 0.0, 100.0, -1.0, 1.0);
        let pt = p.transform_point(Vec3::new(50.0, 50.0, 0.0));
        assert!((pt.x).abs() < 1e-6);
        assert!((pt.y).abs() < 1e-6);
        assert!((pt.z).abs() < 1e-6);

        let p2 = orthographic_projection(0.0, 100.0, 0.0, 100.0, -1.0, 1.0);
        let pt2 = p2.transform_point(Vec3::new(0.0, 0.0, -1.0));
        assert!((pt2.x + 1.0).abs() < 1e-6);
        assert!((pt2.y + 1.0).abs() < 1e-6);
    }

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-9
    }

    /// A walker starts at eye height (1.6 m) looking toward −z, with
    /// "right" toward +x, and head-bob off.
    #[test]
    fn first_person_starts_level_looking_down_minus_z() {
        let c = FirstPersonCamera::default();
        assert!(close(c.forward(), Vec3::new(0.0, 0.0, -1.0)));
        assert!(close(c.right(), Vec3::X));
        assert_eq!(c.eye(), Vec3::new(0.0, 1.6, 0.0));
        assert_eq!(c.head_bob, 0.0);
    }

    /// Turning 90° (a positive yaw turns left) faces −x; tilting up 30°
    /// lifts the gaze, so forward rises by sin 30° = 0.5 but the walking
    /// heading stays flat on the floor.
    #[test]
    fn first_person_turns_left_and_looks_up() {
        let mut c = FirstPersonCamera::default();
        c.look(core::f64::consts::FRAC_PI_2, 30f64.to_radians());
        assert!(close(c.heading(), Vec3::new(-1.0, 0.0, 0.0)));
        assert!((c.forward().y - 0.5).abs() < 1e-12);
        assert_eq!(c.heading().y, 0.0);
    }

    /// You cannot look past straight up: the tilt stops at the 85° limit,
    /// and a NaN turn is ignored rather than poisoning the camera.
    #[test]
    fn first_person_pitch_is_clamped() {
        let mut c = FirstPersonCamera::default();
        c.look(0.0, 10.0);
        assert_eq!(c.pitch, c.max_pitch);
        c.look(f64::NAN, f64::NAN);
        assert_eq!((c.yaw, c.pitch), (0.0, c.max_pitch));
    }

    /// Walking follows the heading and never changes height, even while
    /// looking up: 2 m forward and 1 m right from the origin lands at
    /// (1, 1.6, −2).
    #[test]
    fn first_person_walks_on_the_floor() {
        let mut c = FirstPersonCamera::default();
        c.look(0.0, 0.7);
        c.walk(2.0, 1.0);
        assert!(close(c.position, Vec3::new(1.0, 1.6, -2.0)));
    }

    /// `step_target` previews a step without taking it (so collision can
    /// check it first); `move_to` then takes it, keeping eye height even if
    /// asked to go up, and ignoring a nonsense (NaN) target.
    #[test]
    fn step_target_previews_and_move_to_takes_the_step() {
        let mut c = FirstPersonCamera::default();
        let to = c.step_target(3.0, 0.0);
        assert!(close(to, Vec3::new(0.0, 1.6, -3.0)));
        assert_eq!(c.position, Vec3::new(0.0, 1.6, 0.0));
        c.move_to(Vec3::new(to.x, 9.0, to.z));
        assert!(close(c.position, to));
        c.move_to(Vec3::new(f64::NAN, 0.0, 0.0));
        assert!(close(c.position, to));
    }

    /// Head-bob rises and falls once per 0.7 m step: a quarter step in,
    /// the eye is at the top of its bob, 3 cm up.
    #[test]
    fn head_bob_peaks_a_quarter_step_in() {
        let mut c = FirstPersonCamera {
            head_bob: 0.03,
            ..FirstPersonCamera::default()
        };
        c.walk(STEP_LENGTH / 4.0, 0.0);
        assert!((c.eye().y - 1.63).abs() < 1e-12);
        assert_eq!(c.position.y, 1.6);
    }

    /// A point straight ahead lands in the middle of the screen; one
    /// behind the camera is not on screen at all.
    #[test]
    fn first_person_projects_ahead_to_the_centre() {
        let c = FirstPersonCamera::default();
        let (x, y) = c.project(Vec3::new(0.0, 1.6, -5.0), 800.0, 600.0).unwrap();
        assert!((x - 400.0).abs() < 1e-9 && (y - 300.0).abs() < 1e-9);
        assert!(c.project(Vec3::new(0.0, 1.6, 5.0), 800.0, 600.0).is_none());
    }

    /// Both cameras answer the `Camera` trait the same way their own
    /// methods do, so the frame compiler can draw through either.
    #[test]
    fn camera_trait_matches_each_camera() {
        fn via<C: Camera>(c: &C) -> (Vec3, Mat4, f64) {
            (c.eye(), c.view_projection(1.5), c.fov_y())
        }
        let o = cam();
        assert_eq!(via(&o), (o.eye(), o.view_projection(1.5), o.fov_y));
        let f = FirstPersonCamera::default();
        assert_eq!(via(&f), (f.eye(), f.view_projection(1.5), f.fov_y));
    }
}
