//! World-space orientation math, analytical obstacles and soft stage bounds
//! used by [`crate::Flock`].

use simbiguity_math::float::{acos, sin_cos, sqrt};
use simbiguity_math::{Quat, Vec3};

use crate::error::{positive, FlockError};

/// Returns `v.normalize().unwrap_or(fallback)` out-of-line so hot callers do
/// not duplicate normalization boilerplate under `opt-level = 3`.
#[inline(never)]
pub(crate) fn unit_or(v: Vec3, fallback: Vec3) -> Vec3 {
    v.normalize().unwrap_or(fallback)
}

/// Converts a forward velocity vector and banking roll angle (rad) into a
/// deterministic unit quaternion (local `+Z` forward, `+Y` up, `+X` right).
pub fn orientation_from_velocity(velocity: Vec3, bank_rad: f64) -> Quat {
    let fwd = unit_or(velocity, Vec3::Z);
    let world_up = if fwd.y.abs() > 0.96 { Vec3::X } else { Vec3::Y };
    let right0 = unit_or(world_up.cross(fwd), Vec3::X);
    let up0 = unit_or(fwd.cross(right0), Vec3::Y);

    let (sb, cb) = sin_cos(bank_rad);
    let right = right0 * cb + up0 * sb;
    let up = up0 * cb - right0 * sb;

    quat_from_basis(right, up, fwd)
}

/// Builds a unit quaternion from a right-handed orthonormal basis `(x, y, z)`
/// (columns of the 3×3 rotation matrix).
fn quat_from_basis(x: Vec3, y: Vec3, z: Vec3) -> Quat {
    let m00 = x.x;
    let m01 = y.x;
    let m02 = z.x;
    let m10 = x.y;
    let m11 = y.y;
    let m12 = z.y;
    let m20 = x.z;
    let m21 = y.z;
    let m22 = z.z;

    let trace = m00 + m11 + m22;
    let q = if trace > 0.0 {
        let s = sqrt(trace + 1.0) * 2.0;
        Quat::new(0.25 * s, (m21 - m12) / s, (m02 - m20) / s, (m10 - m01) / s)
    } else if m00 > m11 && m00 > m22 {
        let s = sqrt((1.0 + m00 - m11 - m22).max(1e-12)) * 2.0;
        Quat::new((m21 - m12) / s, 0.25 * s, (m01 + m10) / s, (m02 + m20) / s)
    } else if m11 > m22 {
        let s = sqrt((1.0 + m11 - m00 - m22).max(1e-12)) * 2.0;
        Quat::new((m02 - m20) / s, (m01 + m10) / s, 0.25 * s, (m12 + m21) / s)
    } else {
        let s = sqrt((1.0 + m22 - m00 - m11).max(1e-12)) * 2.0;
        Quat::new((m10 - m01) / s, (m02 + m20) / s, (m12 + m21) / s, 0.25 * s)
    };
    q.normalize()
}

/// Slow path of [`rotate_toward_cos`] invoked only when `dot < cos_max_angle_safe`.
#[inline(never)]
fn rotate_toward_slow(from: Vec3, to: Vec3, dot: f64, max_angle: f64) -> Vec3 {
    let angle = acos(dot);
    if angle <= max_angle || angle < 1e-9 {
        return to;
    }
    let axis = from.cross(to);
    let axis_len = axis.length();
    let unit_axis = if axis_len > 1e-9 {
        axis / axis_len
    } else {
        // Nearly opposite: pick a deterministic orthogonal axis.
        let ortho = if from.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
        from.cross(ortho).normalize().unwrap_or(Vec3::X)
    };
    Quat::from_axis_angle(unit_axis, max_angle)
        .rotate(from)
        .normalize()
        .unwrap_or(to)
}

/// Rotates unit vector `from` toward unit vector `to` by at most `max_angle` rad,
/// using a conservative precomputed `cos_max_angle_safe >= cos(max_angle)` to
/// skip `acos` when the requested turn is strictly within `max_angle`.
#[inline]
pub(crate) fn rotate_toward_cos(
    from: Vec3,
    to: Vec3,
    max_angle: f64,
    cos_max_angle_safe: f64,
) -> Vec3 {
    let dot = simbiguity_math::clamp_f64(from.dot(to), -1.0, 1.0);
    if dot >= cos_max_angle_safe {
        return to;
    }
    rotate_toward_slow(from, to, dot, max_angle)
}

/// An analytical obstacle that agents steer around.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Obstacle {
    /// Axis-aligned box obstacle (e.g. building, tree trunk or rock outcrop).
    Box {
        /// Minimum corner, m.
        min: Vec3,
        /// Maximum corner, m.
        max: Vec3,
    },
    /// Spherical obstacle (e.g. reef boulder or canopy).
    Sphere {
        /// Sphere centre, m.
        center: Vec3,
        /// Sphere radius, m.
        radius: f64,
    },
}

impl Obstacle {
    /// Computes an avoidance steering vector for an agent at `pos` with
    /// personal clearance `clearance` (m).
    #[inline(never)]
    pub fn avoidance_force(&self, pos: Vec3, clearance: f64) -> Vec3 {
        match *self {
            Obstacle::Sphere { center, radius } => {
                let away = pos - center;
                let dist = away.length();
                let reach = radius + clearance;
                if dist < reach {
                    let dir = if dist > 1e-6 { away / dist } else { Vec3::Y };
                    let t = 1.0 - dist / reach;
                    dir * (t * t * 3.0)
                } else {
                    Vec3::ZERO
                }
            }
            Obstacle::Box { min, max } => {
                let closest = Vec3::new(
                    simbiguity_math::clamp_f64(pos.x, min.x, max.x),
                    simbiguity_math::clamp_f64(pos.y, min.y, max.y),
                    simbiguity_math::clamp_f64(pos.z, min.z, max.z),
                );
                let away = pos - closest;
                let dist = away.length();
                if dist < clearance {
                    let dir = if dist > 1e-6 {
                        away / dist
                    } else {
                        let center = (min + max) * 0.5;
                        (pos - center).normalize().unwrap_or(Vec3::Y)
                    };
                    let t = 1.0 - dist / clearance.max(1e-4);
                    dir * (t * t * 3.0)
                } else {
                    Vec3::ZERO
                }
            }
        }
    }
}

/// Soft bounding volume and ground plane keeping a flock inside a stage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    /// Lower corner of the stage volume, m.
    pub min: Vec3,
    /// Upper corner of the stage volume, m.
    pub max: Vec3,
    /// Width of the soft turn-back margin inside the box walls, m.
    pub margin: f64,
    /// Ground elevation below the flock, m.
    pub ground_y: f64,
    /// Minimum preferred height above `ground_y`, m.
    pub ground_clearance: f64,
}

impl Bounds {
    /// Default outdoor dusk field volume for a starling murmuration.
    pub const fn murmuration() -> Bounds {
        Bounds {
            min: Vec3::new(-55.0, 6.0, -55.0),
            max: Vec3::new(55.0, 52.0, 55.0),
            margin: 12.0,
            ground_y: 0.0,
            ground_clearance: 6.0,
        }
    }

    /// Default underwater volume for a sardine school.
    pub const fn school() -> Bounds {
        Bounds {
            min: Vec3::new(-18.0, -9.0, -18.0),
            max: Vec3::new(18.0, 9.0, 18.0),
            margin: 3.5,
            ground_y: -10.0,
            ground_clearance: 1.5,
        }
    }

    /// Default sunbeam volume for a midge swarm.
    pub const fn sunbeam() -> Bounds {
        Bounds {
            min: Vec3::new(-4.0, 0.5, -4.0),
            max: Vec3::new(4.0, 5.5, 4.0),
            margin: 1.0,
            ground_y: 0.0,
            ground_clearance: 0.5,
        }
    }

    /// Validates that `min < max` on every axis and margins are finite/positive.
    pub fn validate(self) -> Result<Bounds, FlockError> {
        if !self.min.is_finite()
            || !self.max.is_finite()
            || self.min.x >= self.max.x
            || self.min.y >= self.max.y
            || self.min.z >= self.max.z
        {
            return Err(FlockError::InvalidBounds);
        }
        positive(self.margin, "bounds.margin")?;
        if !self.ground_y.is_finite()
            || !self.ground_clearance.is_finite()
            || self.ground_clearance < 0.0
        {
            return Err(FlockError::InvalidParameter("ground"));
        }
        Ok(self)
    }

    /// Soft turn-back steering vector inside the box and above `ground_y`.
    #[inline(never)]
    pub fn turn_back(&self, pos: Vec3) -> Vec3 {
        let mut f = Vec3::ZERO;
        let m = self.margin.max(1e-3);
        let floor_y = self.min.y.max(self.ground_y + self.ground_clearance);

        if pos.x < self.min.x + m {
            let t = (self.min.x + m - pos.x) / m;
            f.x += t * t;
        } else if pos.x > self.max.x - m {
            let t = (pos.x - (self.max.x - m)) / m;
            f.x -= t * t;
        }

        if pos.y < floor_y + m * 0.7 {
            let t = (floor_y + m * 0.7 - pos.y) / (m * 0.7);
            f.y += t * t * 1.4;
        } else if pos.y > self.max.y - m {
            let t = (pos.y - (self.max.y - m)) / m;
            f.y -= t * t;
        }

        if pos.z < self.min.z + m {
            let t = (self.min.z + m - pos.z) / m;
            f.z += t * t;
        } else if pos.z > self.max.z - m {
            let t = (pos.z - (self.max.z - m)) / m;
            f.z -= t * t;
        }
        f
    }
}
