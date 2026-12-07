//! Picking: what a look ray touches first, asked of physics rather than
//! the renderer, so what you can touch is what physics says is there.

use simbiguity_geometry::Ray;
use simbiguity_math::Vec3;

use crate::rigid::RigidBody;
use crate::solver::StaticBody;

/// What a look ray touched first.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pick {
    /// A rigid body: its index in [`crate::World::bodies`].
    Body {
        /// The body hit.
        index: usize,
        /// Where, world metres.
        point: Vec3,
        /// How far along the ray, metres.
        distance: f64,
    },
    /// Room geometry: its index in [`crate::World::statics`].
    Static {
        /// The collider hit.
        index: usize,
        /// Where, world metres.
        point: Vec3,
        /// How far along the ray, metres.
        distance: f64,
    },
}

impl Pick {
    /// How far along the ray the hit was, metres.
    pub fn distance(&self) -> f64 {
        match *self {
            Pick::Body { distance, .. } | Pick::Static { distance, .. } => distance,
        }
    }
}

/// The first thing a look ray from `origin` along `dir` touches within
/// `max_distance` metres: a body or a wall. A wall in front of a book
/// hides it. `None` for a ray into empty air, or one that is not a ray
/// (zero or non-finite direction, non-finite origin, no distance).
pub fn pick(
    bodies: &[RigidBody],
    statics: &[StaticBody],
    origin: Vec3,
    dir: Vec3,
    max_distance: f64,
) -> Option<Pick> {
    let dir = dir.normalize()?;
    if !origin.is_finite() || max_distance.is_nan() || max_distance <= 0.0 {
        return None;
    }
    let ray = Ray::new(origin, dir);
    let hits = body_hits(bodies, &ray, max_distance).chain(static_hits(statics, &ray));
    nearest(hits, max_distance)
}

/// Every body the ray passes through within `max_distance`, in body order.
fn body_hits<'a>(
    bodies: &'a [RigidBody],
    ray: &'a Ray,
    max_distance: f64,
) -> impl Iterator<Item = Pick> + 'a {
    bodies.iter().enumerate().filter_map(move |(index, b)| {
        let distance = b.ray_cast(ray, max_distance)?;
        Some(Pick::Body {
            index,
            point: ray.at(distance),
            distance,
        })
    })
}

/// Every piece of room geometry the ray hits, in collider order.
fn static_hits<'a>(statics: &'a [StaticBody], ray: &'a Ray) -> impl Iterator<Item = Pick> + 'a {
    statics.iter().enumerate().filter_map(move |(index, s)| {
        let hit = s.collider.ray_cast(ray)?;
        Some(Pick::Static {
            index,
            point: hit.point,
            distance: hit.distance,
        })
    })
}

/// The closest of `hits` no further than `max_distance`. On a tie the
/// first one wins, so bodies (listed first) beat walls they touch.
fn nearest(hits: impl Iterator<Item = Pick>, max_distance: f64) -> Option<Pick> {
    hits.filter(|p| p.distance() <= max_distance)
        .fold(None, |best: Option<Pick>, p| match best {
            Some(b) if b.distance() <= p.distance() => Some(b),
            _ => Some(p),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh_collider::MeshCollider;
    use simbiguity_geometry::{Transform, TriMesh};
    use simbiguity_math::Quat;

    fn body_at(z: f64) -> Pick {
        Pick::Body {
            index: 0,
            point: Vec3::new(0.0, 0.0, z),
            distance: z,
        }
    }

    /// A 2 m wide wall standing upright at `z`, facing the viewer.
    fn wall_at(z: f64) -> StaticBody {
        let mesh = TriMesh::plane(2.0, 2.0).transformed(&Transform {
            position: Vec3::new(0.0, 0.0, z),
            rotation: Quat::from_axis_angle(Vec3::X, core::f64::consts::FRAC_PI_2),
            ..Transform::IDENTITY
        });
        StaticBody::new(MeshCollider::new(mesh).expect("valid wall"))
    }

    /// A 20 cm cube centred `z` metres along +z.
    fn box_at(z: f64) -> RigidBody {
        RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::new(0.0, 0.0, z))
            .expect("valid box")
    }

    /// Looking down +z at a box 1 m away, the ray meets its near face at
    /// 0.9 m (the centre minus the 10 cm half size).
    #[test]
    fn pick_hits_a_box_at_its_near_face() {
        let p = pick(&[box_at(1.0)], &[], Vec3::ZERO, Vec3::Z, 5.0);
        match p {
            Some(Pick::Body {
                index, distance, ..
            }) => {
                assert_eq!(index, 0);
                assert!((distance - 0.9).abs() < 1e-9);
            }
            other => panic!("expected the box, got {other:?}"),
        }
    }

    /// Of two boxes in line, the nearer one is touched, whatever order
    /// they were added in.
    #[test]
    fn pick_returns_the_nearest_body() {
        let p = pick(&[box_at(3.0), box_at(1.0)], &[], Vec3::ZERO, Vec3::Z, 5.0);
        assert!(matches!(p, Some(Pick::Body { index: 1, .. })));
    }

    /// A wall between the eye and a book hides the book: you touch the
    /// wall. Physics, not the picture, decides what is reachable.
    #[test]
    fn pick_wall_in_front_hides_the_body() {
        let p = pick(&[box_at(2.0)], &[wall_at(1.0)], Vec3::ZERO, Vec3::Z, 5.0);
        match p {
            Some(Pick::Static {
                index, distance, ..
            }) => {
                assert_eq!(index, 0);
                assert!((distance - 1.0).abs() < 1e-9);
            }
            other => panic!("expected the wall, got {other:?}"),
        }
    }

    /// Something beyond arm's length is out of reach: no pick at all.
    #[test]
    fn pick_ignores_things_beyond_max_distance() {
        assert_eq!(
            pick(&[box_at(3.0)], &[wall_at(4.0)], Vec3::ZERO, Vec3::Z, 2.0),
            None
        );
    }

    /// A zero direction, a NaN origin or a non-positive distance is not a
    /// look ray, so nothing is picked rather than something arbitrary.
    #[test]
    fn pick_rejects_malformed_rays() {
        let b = [box_at(1.0)];
        assert_eq!(pick(&b, &[], Vec3::ZERO, Vec3::ZERO, 5.0), None);
        assert_eq!(
            pick(&b, &[], Vec3::new(f64::NAN, 0.0, 0.0), Vec3::Z, 5.0),
            None
        );
        assert_eq!(pick(&b, &[], Vec3::ZERO, Vec3::Z, 0.0), None);
        assert_eq!(pick(&b, &[], Vec3::ZERO, Vec3::Z, f64::NAN), None);
    }

    /// `nearest` keeps the closest hit within range and, on a tie, the
    /// first one listed.
    #[test]
    fn nearest_keeps_closest_in_range_first_on_ties() {
        let hits = [body_at(2.0), body_at(1.0), body_at(0.5)];
        assert_eq!(nearest(hits.into_iter(), 0.8), Some(body_at(0.5)));
        assert_eq!(nearest(hits.into_iter(), 0.4), None);
        let tie = Pick::Static {
            index: 9,
            point: Vec3::ZERO,
            distance: 1.0,
        };
        assert_eq!(
            nearest([body_at(1.0), tie].into_iter(), 5.0),
            Some(body_at(1.0))
        );
        assert_eq!(nearest(core::iter::empty(), 5.0), None);
    }

    /// `Pick::distance` reads the distance of either kind of hit.
    #[test]
    fn pick_distance_reads_either_variant() {
        assert_eq!(body_at(1.5).distance(), 1.5);
        let s = Pick::Static {
            index: 0,
            point: Vec3::ZERO,
            distance: 2.5,
        };
        assert_eq!(s.distance(), 2.5);
    }
}
