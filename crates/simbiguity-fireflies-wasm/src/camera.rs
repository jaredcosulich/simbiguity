//! Dual camera helpers (hillside orbit + eye-level in the grass) and ground ray picking.

use simbiguity_math::float::tan;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{FirstPersonCamera, OrbitCamera, Ray};

use crate::presets::FIELD_SIZE;
use crate::terrain::{clamp_f64, meadow_height};

/// Default hillside orbit camera and eye-level grass camera for the meadow.
#[inline]
pub(crate) fn default_cameras() -> (OrbitCamera, FirstPersonCamera) {
    let orbit_cam = OrbitCamera {
        target: Vec3::new(0.0, 1.4, 0.0),
        yaw: 0.38,
        pitch: 0.34,
        distance: 34.0,
        fov_y: 48f64.to_radians(),
        near: 0.15,
        far: 180.0,
        min_distance: 4.0,
        max_distance: 72.0,
        ..OrbitCamera::default()
    };
    let eye_cam = FirstPersonCamera {
        position: Vec3::new(0.0, 1.6, 15.0),
        yaw: 0.0,
        pitch: 0.03,
        fov_y: 56f64.to_radians(),
        near: 0.1,
        far: 180.0,
        ..FirstPersonCamera::default()
    };
    (orbit_cam, eye_cam)
}

/// Casts a camera ray through pixel `(px, py)` and returns the ground-plane `(x, z)` hit
/// inside the meadow, or `None` if pointing above the horizon or outside the meadow.
#[inline]
pub(crate) fn pick_ground_point(
    eye_level: bool,
    eye_cam: &FirstPersonCamera,
    orbit_cam: &OrbitCamera,
    px: f64,
    py: f64,
    width: u32,
    height: u32,
) -> Option<(f64, f64)> {
    if width == 0 || height == 0 || !px.is_finite() || !py.is_finite() {
        return None;
    }
    let ray = if eye_level {
        let aspect = width as f64 / height as f64;
        let ndc_x = (2.0 * px / width as f64) - 1.0;
        let ndc_y = 1.0 - (2.0 * py / height as f64);
        let tan_half = tan(0.5 * eye_cam.fov_y);
        let fwd = eye_cam.forward();
        let right = eye_cam.right();
        let up = right.cross(fwd).normalize().unwrap_or(Vec3::Y);
        let dir = (fwd + right * (ndc_x * aspect * tan_half) + up * (ndc_y * tan_half))
            .normalize()
            .unwrap_or(fwd);
        Ray {
            origin: eye_cam.eye(),
            dir,
        }
    } else {
        orbit_cam.ray(px, py, width as f64, height as f64)
    };

    if ray.dir.y >= -1e-4 {
        return None;
    }
    let t = -ray.origin.y / ray.dir.y;
    if !(0.5..=140.0).contains(&t) {
        return None;
    }
    let hit = ray.origin + ray.dir * t;
    let limit = 0.5 * FIELD_SIZE;
    if hit.x.abs() > limit || hit.z.abs() > limit {
        return None;
    }
    Some((hit.x, hit.z))
}

/// Applies orbit or first-person look deltas depending on `eye_level`.
#[inline]
pub(crate) fn orbit_cameras(
    eye_level: bool,
    eye_cam: &mut FirstPersonCamera,
    orbit_cam: &mut OrbitCamera,
    d_yaw: f64,
    d_pitch: f64,
) {
    if eye_level {
        eye_cam.look(-d_yaw * 0.7, -d_pitch * 0.7);
    } else {
        orbit_cam.orbit(d_yaw, d_pitch);
        orbit_cam.pitch = clamp_f64(orbit_cam.pitch, 0.06, 1.35);
    }
}

/// Applies zoom (hillside) or gentle forward/backward stepping (eye level).
#[inline]
pub(crate) fn zoom_cameras(
    eye_level: bool,
    eye_cam: &mut FirstPersonCamera,
    orbit_cam: &mut OrbitCamera,
    factor: f64,
) {
    if !factor.is_finite() || factor <= 0.0 {
        return;
    }
    if eye_level {
        let step = (1.0 - factor) * 3.0;
        let next = eye_cam.step_target(step, 0.0);
        let limit = 0.5 * FIELD_SIZE - 3.0;
        let nx = clamp_f64(next.x, -limit, limit);
        let nz = clamp_f64(next.z, -limit, limit);
        eye_cam.position = Vec3::new(nx, meadow_height(nx, nz) + 1.6, nz);
    } else {
        orbit_cam.zoom(factor);
    }
}

/// Wrapper implementing [`simbiguity_render::camera::Camera`] over either view mode.
pub(crate) struct ActiveCamera<'a> {
    pub(crate) eye_level: bool,
    pub(crate) eye: &'a FirstPersonCamera,
    pub(crate) orbit: &'a OrbitCamera,
}

impl simbiguity_render::camera::Camera for ActiveCamera<'_> {
    fn eye(&self) -> Vec3 {
        if self.eye_level {
            self.eye.eye()
        } else {
            self.orbit.eye()
        }
    }

    fn view_projection(&self, aspect: f64) -> Mat4 {
        if self.eye_level {
            self.eye.view_projection(aspect)
        } else {
            self.orbit.view_projection(aspect)
        }
    }

    fn fov_y(&self) -> f64 {
        if self.eye_level {
            self.eye.fov_y
        } else {
            self.orbit.fov_y
        }
    }
}
