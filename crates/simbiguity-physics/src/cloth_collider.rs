//! Simple solid shapes a cloth can drape over: floors, balls, rods and
//! table tops.
//!
//! Each shape answers one question, "how far is this point from my
//! surface, and which way is out?" ([`Collider::distance`]). That is a
//! *signed distance*: positive outside, zero on the surface, negative
//! inside. A cloth particle closer than its thickness is pushed out along
//! the returned direction, so the same few lines of collision code work for
//! every shape.

use crate::xpbd::{cloth_normalize, cloth_sqrt};
use simbiguity_math::float::abs;
use simbiguity_math::vec::Vec3;

/// A solid shape a cloth can drape over but not pass through.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Collider {
    /// The half-space below the plane `n·x = offset`; `normal` points out
    /// of the solid (up, for a floor).
    Plane {
        /// Unit normal, pointing out of the solid.
        normal: Vec3,
        /// Distance of the plane from the origin along `normal`.
        offset: f64,
    },
    /// A ball.
    Sphere {
        /// Centre.
        center: Vec3,
        /// Radius.
        radius: f64,
    },
    /// The points within `radius` of the segment from `a` to `b`: a
    /// curtain rod, a table leg, a person's arm.
    Capsule {
        /// One end of the core segment.
        a: Vec3,
        /// The other end.
        b: Vec3,
        /// Radius.
        radius: f64,
    },
    /// An axis-aligned box: a table top.
    Box {
        /// Centre.
        center: Vec3,
        /// Half the size along each axis.
        half: Vec3,
    },
}

impl Collider {
    /// The signed distance from `p` to the surface (negative inside) and
    /// the unit direction that leads out of the solid fastest.
    pub fn distance(&self, p: Vec3) -> (f64, Vec3) {
        match *self {
            Collider::Plane { normal, offset } => (normal.dot(p) - offset, normal),
            Collider::Sphere { center, radius } => {
                let d = p - center;
                let len = cloth_sqrt(d.length_squared());
                let dir = if len > 0.0 && len.is_finite() {
                    d / len
                } else {
                    Vec3::Y
                };
                (len - radius, dir)
            }
            Collider::Capsule { a, b, radius } => {
                let ab = b - a;
                let len2 = ab.length_squared();
                let t = if len2 > 0.0 {
                    ((p - a).dot(ab) / len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let d = p - (a + ab * t);
                let len = cloth_sqrt(d.length_squared());
                let dir = if len > 0.0 && len.is_finite() {
                    d / len
                } else {
                    Vec3::Y
                };
                (len - radius, dir)
            }
            Collider::Box { center, half } => {
                let q = p - center;
                let over = Vec3::new(abs(q.x) - half.x, abs(q.y) - half.y, abs(q.z) - half.z);
                if over.x > 0.0 || over.y > 0.0 || over.z > 0.0 {
                    // Outside: distance to the closest point of the box.
                    let out = Vec3::new(over.x.max(0.0), over.y.max(0.0), over.z.max(0.0));
                    let sign = Vec3::new(sign(q.x), sign(q.y), sign(q.z));
                    let dir = Vec3::new(out.x * sign.x, out.y * sign.y, out.z * sign.z);
                    (
                        cloth_sqrt(out.length_squared()),
                        cloth_normalize(dir).unwrap_or(Vec3::Y),
                    )
                } else if over.x >= over.y && over.x >= over.z {
                    // Inside: leave through the nearest face.
                    (over.x, Vec3::new(sign(q.x), 0.0, 0.0))
                } else if over.y >= over.z {
                    (over.y, Vec3::new(0.0, sign(q.y), 0.0))
                } else {
                    (over.z, Vec3::new(0.0, 0.0, sign(q.z)))
                }
            }
        }
    }
}

/// `−1` for a negative number, `+1` otherwise (zero counts as positive, so
/// a point exactly on a box's centre plane leaves through the `+` face).
fn sign(x: f64) -> f64 {
    if x < 0.0 {
        -1.0
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-12
    }

    /// A floor is the plane y = 0 with its normal pointing up. A point 0.3 m
    /// above it is 0.3 m away, a point 0.2 m below is −0.2 m (inside), and
    /// either way the way out is straight up. This is the simplest signed
    /// distance there is: just the height above the plane.
    #[test]
    fn plane_distance_is_height_above_the_floor() {
        let floor = Collider::Plane {
            normal: Vec3::Y,
            offset: 0.0,
        };
        let (d, n) = floor.distance(Vec3::new(5.0, 0.3, -2.0));
        assert!(close(d, 0.3));
        assert_eq!(n, Vec3::Y);
        let (d, _) = floor.distance(Vec3::new(0.0, -0.2, 0.0));
        assert!(close(d, -0.2));
    }

    /// A ball of radius 1 at the origin: the point (3, 4, 0) is 5 m from
    /// the centre (a 3-4-5 triangle), so 4 m from the surface, and the way
    /// out points from the centre towards it, (0.6, 0.8, 0).
    #[test]
    fn sphere_distance_uses_the_three_four_five_triangle() {
        let ball = Collider::Sphere {
            center: Vec3::ZERO,
            radius: 1.0,
        };
        let (d, n) = ball.distance(Vec3::new(3.0, 4.0, 0.0));
        assert!(close(d, 4.0));
        assert!(close(n.x, 0.6) && close(n.y, 0.8) && close(n.z, 0.0));
    }

    /// At a ball's exact centre every direction is equally "out", so the
    /// distance is minus the radius and the shape picks straight up rather
    /// than dividing by zero.
    #[test]
    fn sphere_centre_has_a_defined_way_out() {
        let ball = Collider::Sphere {
            center: Vec3::ZERO,
            radius: 0.5,
        };
        let (d, n) = ball.distance(Vec3::ZERO);
        assert!(close(d, -0.5));
        assert_eq!(n, Vec3::Y);
    }

    /// A curtain rod is a capsule: a segment from x = −1 to x = 1 with a
    /// 0.1 m radius. Beside the middle, distance is measured straight to
    /// the segment; past an end, it is measured to that end point, which
    /// makes the rounded cap.
    #[test]
    fn capsule_distance_measures_to_the_nearest_point_of_its_segment() {
        let rod = Collider::Capsule {
            a: Vec3::new(-1.0, 0.0, 0.0),
            b: Vec3::new(1.0, 0.0, 0.0),
            radius: 0.1,
        };
        let (d, n) = rod.distance(Vec3::new(0.3, 0.5, 0.0));
        assert!(close(d, 0.4));
        // Straight up, up to rounding in the closest point (−1 + 2·0.65).
        assert!(close(n.x, 0.0) && close(n.y, 1.0) && close(n.z, 0.0));
        // Past the end at x = 1: 3-4-5 again, from (1, 0, 0).
        let (d, _) = rod.distance(Vec3::new(4.0, 4.0, 0.0));
        assert!(close(d, 4.9));
    }

    /// A capsule whose two ends coincide is just a ball, and must not
    /// divide by its zero length.
    #[test]
    fn capsule_with_zero_length_acts_like_a_sphere() {
        let blob = Collider::Capsule {
            a: Vec3::ZERO,
            b: Vec3::ZERO,
            radius: 1.0,
        };
        let (d, _) = blob.distance(Vec3::new(0.0, 0.0, 2.0));
        assert!(close(d, 1.0));
    }

    /// A table top 1 m square and 0.1 m thick. Above the middle the
    /// distance is the height above the top face; off a corner it is the
    /// straight-line distance to that corner edge; inside, it is minus the
    /// distance to the nearest face, which is also the face to leave by.
    #[test]
    fn box_distance_handles_faces_edges_and_inside() {
        let table = Collider::Box {
            center: Vec3::ZERO,
            half: Vec3::new(0.5, 0.05, 0.5),
        };
        let (d, n) = table.distance(Vec3::new(0.1, 0.25, 0.0));
        assert!(close(d, 0.2));
        assert_eq!(n, Vec3::Y);
        // Off the +x edge, 0.3 m out and 0.4 m up from it: 0.5 m away.
        let (d, n) = table.distance(Vec3::new(0.8, 0.45, 0.0));
        assert!(close(d, 0.5));
        assert!(close(n.x, 0.6) && close(n.y, 0.8));
        // Just inside the top face: leave upwards.
        let (d, n) = table.distance(Vec3::new(0.0, 0.04, 0.0));
        assert!(close(d, -0.01));
        assert_eq!(n, Vec3::Y);
        // Inside near the −z side face: leave through −z.
        let (d, n) = table.distance(Vec3::new(0.0, 0.0, -0.49));
        assert!(d < 0.0 && d > -0.02);
        assert_eq!(n, Vec3::new(0.0, 0.0, -1.0));
    }
}
