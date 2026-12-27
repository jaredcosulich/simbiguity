//! Ray casting against a [`RigidBody`], both exact and with an angular
//! silhouette margin for screen-space picking.

use simbiguity_geometry::Ray;
use simbiguity_math::Vec3;

use super::RigidBody;

impl RigidBody {
    /// How far along `ray` its surface is, if the ray hits it.
    ///
    /// *Sphere tracing*: the distance from the ray's tip to the shape is a
    /// safe step (nothing of the shape is nearer), so step by it until it
    /// is under a tenth of a millimetre. It needs nothing but a distance,
    /// so it works for every shape.
    pub fn ray_cast(&self, ray: &Ray, max_distance: f64) -> Option<f64> {
        self.ray_cast_inflated(ray, max_distance, 0.0)
            .map(|(t, _)| t)
    }

    /// Like [`RigidBody::ray_cast`], but inflates the body's silhouette by
    /// `distance * tolerance` metres along the ray (`tolerance` in radians
    /// of view angle). Returns `(t, surface_point)` where `surface_point`
    /// lies on the body's true surface nearest the hit.
    pub fn ray_cast_inflated(
        &self,
        ray: &Ray,
        max_distance: f64,
        tolerance: f64,
    ) -> Option<(f64, Vec3)> {
        let core = self.core();
        let speed = ray.dir.length();
        if speed.is_nan() || speed <= 0.0 || !tolerance.is_finite() || tolerance < 0.0 {
            return None;
        }
        let step_scale = speed * (1.0 + tolerance);
        let mut t = 0.0;
        for _ in 0..64 {
            let tip = ray.at(t);
            let pad = core.radius + t * speed * tolerance;
            match crate::gjk::proximity(&core.points, core::slice::from_ref(&tip)) {
                crate::gjk::Proximity::Separated { distance, on_a, .. } => {
                    let gap = distance - pad;
                    if gap < 1e-4 {
                        let surface = if tolerance == 0.0 || distance <= core.radius {
                            tip
                        } else {
                            let dir = (tip - on_a).normalize().unwrap_or(Vec3::ZERO);
                            on_a + dir * core.radius
                        };
                        return Some((t, surface));
                    }
                    t += gap / step_scale;
                }
                crate::gjk::Proximity::Overlapping { .. } => {
                    return Some((t, tip));
                }
            }
            if t * speed > max_distance {
                return None;
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_math::Quat;

    /// An exact ray onto a capsule misses when offset by 1 cm, while an
    /// inflated ray with a matching angular tolerance hits and returns a
    /// surface point on the capsule's true 3 mm shell.
    #[test]
    fn ray_cast_inflated_hits_near_miss_on_true_surface() {
        let mut pin =
            RigidBody::new_capsule(0.03, 0.047, 0.003, Vec3::new(0.0, 0.0, 4.0)).expect("pin");
        pin.orientation = Quat::from_axis_angle(Vec3::X, core::f64::consts::FRAC_PI_2);
        let miss = Ray::new(
            Vec3::ZERO,
            Vec3::new(0.01, 0.0, 4.0).normalize().expect("dir"),
        );
        assert_eq!(pin.ray_cast(&miss, 10.0), None);
        let (t, surface) = pin
            .ray_cast_inflated(&miss, 10.0, 0.005)
            .expect("inflated hit");
        assert!(t > 3.9 && t < 4.1, "hit distance {t}");
        let clamped_z = surface.z.clamp(4.0 - 0.047, 4.0 + 0.047);
        let dist_to_core = (surface - Vec3::new(0.0, 0.0, clamped_z)).length();
        assert!(
            (dist_to_core - 0.003).abs() < 1e-5,
            "surface point should lie on the 3 mm capsule shell, dist={dist_to_core}"
        );
    }

    /// Zero tolerance matches `ray_cast`, and negative, NaN, infinite, or
    /// zero-direction inputs return `None`.
    #[test]
    fn ray_cast_inflated_rejects_invalid_tolerance_and_matches_exact_at_zero() {
        let ball = RigidBody::new_sphere(1.0, 0.1, Vec3::new(0.0, 0.0, 2.0)).expect("ball");
        let ray = Ray::new(Vec3::ZERO, Vec3::Z);
        let (t, pt) = ball.ray_cast_inflated(&ray, 5.0, 0.0).expect("exact hit");
        assert!((t - 1.9).abs() < 1e-3);
        assert!((pt.z - 1.9).abs() < 1e-3);
        assert_eq!(ball.ray_cast_inflated(&ray, 5.0, -0.01), None);
        assert_eq!(ball.ray_cast_inflated(&ray, 5.0, f64::NAN), None);
        assert_eq!(ball.ray_cast_inflated(&ray, 5.0, f64::INFINITY), None);
        assert_eq!(
            ball.ray_cast_inflated(&Ray::new(Vec3::ZERO, Vec3::ZERO), 5.0, 0.01),
            None
        );
    }

    /// A ray starting inside the shape returns distance 0 at the ray origin.
    #[test]
    fn ray_cast_inflated_inside_body_returns_origin() {
        let ball = RigidBody::new_sphere(1.0, 0.2, Vec3::ZERO).expect("ball");
        let ray = Ray::new(Vec3::new(0.05, 0.0, 0.0), Vec3::Z);
        let (t, pt) = ball.ray_cast_inflated(&ray, 5.0, 0.02).expect("inside hit");
        assert_eq!(t, 0.0);
        assert_eq!(pt, ray.origin);
    }
}
