//! Deformable [`GroundField`] walking and footprint stamping for
//! [`CharacterController`].

use simbiguity_math::float::atan2;
use simbiguity_math::quat::Quat;
use simbiguity_math::vec::Vec3;

use crate::character::{horizontal_distance, CharacterController, CharacterInput};
use crate::error::PhysicsError;
use crate::ground_field::{GroundField, Pose};
use crate::mesh_collider::{Contact, MeshCollider};
use crate::rigid::Shape;

impl CharacterController {
    /// Advances one fixed step of `dt` seconds over a deformable
    /// [`GroundField`] (alongside optional static `colliders`), pressing
    /// alternating left and right footprints into the sand or soil as the
    /// character walks or lands.
    ///
    /// Returns the volume displaced into the ground field during this step,
    /// in cubic metres.
    pub fn step_on_ground_field(
        &mut self,
        input: &CharacterInput,
        colliders: &[MeshCollider],
        ground_field: &mut GroundField,
        dt: f64,
    ) -> Result<f64, PhysicsError> {
        if !(dt.is_finite() && dt > 0.0) {
            return Err(PhysicsError::InvalidTimeStep);
        }

        let start = if colliders.is_empty() {
            self.position
        } else {
            self.depenetrate(colliders)
        };
        let was_grounded = self.grounded;
        let walk = input.horizontal() * self.settings.walk_speed;
        let mut vy = self.velocity.y;
        let level = self.settings.min_ground_normal_y();

        let horiz_motion = walk * dt;
        let mut next = if colliders.is_empty() {
            start + horiz_motion
        } else {
            self.slide(start, horiz_motion, colliders, true, None)
        };

        // Prevent walking up a ground-field slope steeper than max_slope.
        if let Some(gh_next) = ground_field.height_at(next.x, next.z) {
            let n = ground_field.normal_at(next.x, next.z);
            if n.y < level && gh_next > start.y + 1e-4 {
                let wall_n = Vec3::new(n.x, 0.0, n.z).normalize().unwrap_or(Vec3::X);
                let into = horiz_motion.dot(wall_n);
                if into < 0.0 {
                    next = start + (horiz_motion - wall_n * into);
                }
            }
        }

        let end = self.resolve_ground_field_vertical(start, next, ground_field, dt, level, &mut vy);

        self.grounded = self.ground.is_some();
        let moved = (end - self.position) * (1.0 / dt);
        self.velocity = Vec3::new(moved.x, vy, moved.z);
        let step_dist = horizontal_distance(end, self.position);
        self.position = end;

        let displaced = if self.grounded {
            stamp_footprints(start, end, step_dist, was_grounded, ground_field)
        } else {
            0.0
        };

        Ok(displaced)
    }

    /// Resolves vertical position, gravity, and ground contact against a
    /// [`GroundField`] at horizontal target `next`.
    fn resolve_ground_field_vertical(
        &mut self,
        start: Vec3,
        next: Vec3,
        ground_field: &GroundField,
        dt: f64,
        level: f64,
        vy: &mut f64,
    ) -> Vec3 {
        let Some(gh) = ground_field.height_at(next.x, next.z) else {
            let g = self.settings.gravity;
            let dy = *vy * dt - 0.5 * g * dt * dt;
            *vy -= g * dt;
            self.ground = None;
            return Vec3::new(next.x, start.y + dy, next.z);
        };
        let n = ground_field.normal_at(next.x, next.z);
        let standable = n.y >= level;
        let foot_target = gh + self.settings.skin;
        if self.grounded
            && standable
            && (start.y - foot_target).abs() <= self.settings.step_height + 0.1
        {
            *vy = 0.0;
            self.ground = Some(ground_field_contact(next, gh, n, self.settings.skin));
            return Vec3::new(next.x, foot_target, next.z);
        }
        let g = self.settings.gravity;
        let dy = *vy * dt - 0.5 * g * dt * dt;
        *vy -= g * dt;
        let cand_y = start.y + dy;
        if cand_y <= foot_target && standable {
            *vy = 0.0;
            self.ground = Some(ground_field_contact(next, gh, n, self.settings.skin));
            Vec3::new(next.x, foot_target, next.z)
        } else {
            self.ground = None;
            Vec3::new(next.x, cand_y, next.z)
        }
    }
}

/// Builds a synthetic [`Contact`] on the deformable ground field at `(next.x, gh, next.z)`.
fn ground_field_contact(next: Vec3, gh: f64, normal: Vec3, skin: f64) -> Contact {
    Contact {
        point: Vec3::new(next.x, gh, next.z),
        normal,
        face_normal: normal,
        gap: skin,
        collider: 0,
        triangle: 0,
    }
}

/// Stamps alternating stride footprints (or both feet on landing) into
/// `ground_field`, returning the total displaced volume in cubic metres.
fn stamp_footprints(
    start: Vec3,
    end: Vec3,
    step_dist: f64,
    was_grounded: bool,
    ground_field: &mut GroundField,
) -> f64 {
    let stride_length = 0.52;
    ground_field.stride_distance += step_dist;
    let landed_now = !was_grounded;
    let took_step = ground_field.stride_distance >= stride_length;
    if !landed_now && !took_step {
        return 0.0;
    }

    let heading = if step_dist > 1e-6 {
        let h = Vec3::new(end.x - start.x, 0.0, end.z - start.z);
        h * (1.0 / step_dist)
    } else {
        Vec3::new(0.0, 0.0, -1.0)
    };
    let right = Vec3::new(-heading.z, 0.0, heading.x);
    let yaw = atan2(heading.x, heading.z);
    // Orient horizontal foot capsule along the walking heading.
    let foot_rot = Quat::from_axis_angle(Vec3::Y, yaw)
        * Quat::from_axis_angle(Vec3::X, core::f64::consts::FRAC_PI_2);
    let foot_r = 0.068;
    let foot_shape = Shape::Capsule {
        half_height: 0.085,
        r: foot_r,
    };
    let sink = 0.042 * (1.0 - 0.25 * ground_field.moisture);

    let mut displaced = 0.0;
    if landed_now && !took_step {
        // Both feet leave an impression on landing.
        for side in [-1.0_f64, 1.0_f64] {
            let foot_xz = end + right * (side * 0.13);
            if let Some(gh) = ground_field.height_at(foot_xz.x, foot_xz.z) {
                let pose = Pose::new(
                    Vec3::new(foot_xz.x, gh + foot_r - sink, foot_xz.z),
                    foot_rot,
                );
                displaced += ground_field.press(&foot_shape, pose);
            }
        }
    } else {
        ground_field.stride_distance -= stride_length;
        let side = if ground_field.next_foot_right {
            1.0
        } else {
            -1.0
        };
        ground_field.next_foot_right = !ground_field.next_foot_right;
        let foot_xz = end + right * (side * 0.13);
        if let Some(gh) = ground_field.height_at(foot_xz.x, foot_xz.z) {
            let pose = Pose::new(
                Vec3::new(foot_xz.x, gh + foot_r - sink, foot_xz.z),
                foot_rot,
            );
            displaced += ground_field.press(&foot_shape, pose);
        }
    }
    if displaced > 0.0 {
        ground_field.relax(2);
    }
    displaced
}
