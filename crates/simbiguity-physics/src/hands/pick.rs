//! Picking: what a look ray touches first, asked of physics rather than
//! the renderer, so what you can touch is what physics says is there.

use simbiguity_geometry::Ray;
use simbiguity_math::Vec3;

use crate::id::{BodyId, StaticBodyId};
use crate::rigid::RigidBody;
use crate::solver::StaticBody;

/// What a look ray touched first.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pick {
    /// A rigid body in [`crate::World::bodies`].
    Body {
        /// The body hit.
        index: BodyId,
        /// Where, world metres.
        point: Vec3,
        /// How far along the ray, metres.
        distance: f64,
    },
    /// Room geometry: its identifier in [`crate::World::statics`].
    Static {
        /// The static body hit.
        index: StaticBodyId,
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
    pick_with_tolerance(bodies, statics, origin, dir, max_distance, 0.0)
}

/// Like [`pick`], but allows a screen-space angular `tolerance` (radians)
/// around movable (`!kinematic`) bodies: each movable body is tested with
/// its silhouette inflated by `depth * tolerance`. An exact hit on any
/// movable body always wins; otherwise the nearest movable body hit within
/// `tolerance` in front of any occluding wall or fixed body is returned.
/// Static walls and kinematic bodies are never inflated.
pub fn pick_with_tolerance(
    bodies: &[RigidBody],
    statics: &[StaticBody],
    origin: Vec3,
    dir: Vec3,
    max_distance: f64,
    tolerance: f64,
) -> Option<Pick> {
    let dir = dir.normalize()?;
    if !origin.is_finite()
        || max_distance.is_nan()
        || max_distance <= 0.0
        || !tolerance.is_finite()
        || tolerance < 0.0
    {
        return None;
    }
    let ray = Ray::new(origin, dir);
    let exact = nearest(
        body_hits(bodies, &ray, max_distance).chain(static_hits(statics, &ray)),
        max_distance,
    );
    if tolerance == 0.0 {
        return exact;
    }
    if let Some(Pick::Body { index, .. }) = exact {
        if !bodies[index.index()].kinematic {
            return exact;
        }
    }
    let limit = exact.map_or(max_distance, |p| p.distance().min(max_distance));
    let tolerant = bodies
        .iter()
        .enumerate()
        .filter(|(_, b)| !b.kinematic)
        .filter_map(|(index, b)| {
            let (distance, point) = b.ray_cast_inflated(&ray, limit, tolerance)?;
            Some(Pick::Body {
                index: BodyId(index),
                point,
                distance,
            })
        });
    nearest(tolerant, limit).or(exact)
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
            index: BodyId(index),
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
            index: StaticBodyId(index),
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
            index: BodyId(0),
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
                assert_eq!(index, BodyId(0));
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
        assert!(matches!(
            p,
            Some(Pick::Body {
                index: BodyId(1),
                ..
            })
        ));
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
                assert_eq!(index, StaticBodyId(0));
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
            index: StaticBodyId(9),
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
            index: StaticBodyId(0),
            point: Vec3::ZERO,
            distance: 2.5,
        };
        assert_eq!(s.distance(), 2.5);
    }

    /// A ray that grazes just outside a small movable body picks it when
    /// `tolerance` covers the angular offset, and returns a point on the
    /// body's true surface.
    #[test]
    fn pick_with_tolerance_catches_near_miss_on_movable_body() {
        let pin = RigidBody::new_sphere(0.03, 0.003, Vec3::new(0.0, 0.0, 2.0)).expect("pin");
        let dir = Vec3::new(0.008, 0.0, 2.0);
        assert_eq!(
            pick(core::slice::from_ref(&pin), &[], Vec3::ZERO, dir, 5.0),
            None
        );
        match pick_with_tolerance(&[pin], &[], Vec3::ZERO, dir, 5.0, 0.005) {
            Some(Pick::Body { index, point, .. }) => {
                assert_eq!(index, BodyId(0));
                assert!(
                    (point - Vec3::new(0.0, 0.0, 2.0)).length() <= 0.0035,
                    "point should be on the sphere's true surface: {point:?}"
                );
            }
            other => panic!("expected tolerant hit on body 0, got {other:?}"),
        }
    }

    /// An exact hit on a movable body always wins over an inflated neighbor
    /// in front of it, so aiming at a small object inside a container is
    /// never stolen by a nearby wall.
    #[test]
    fn pick_with_tolerance_prefers_exact_movable_hit() {
        let rim = RigidBody::new_box(0.1, Vec3::new(0.01, 0.01, 0.01), Vec3::new(0.02, 0.0, 1.5))
            .expect("rim");
        let marble = RigidBody::new_sphere(0.02, 0.012, Vec3::new(0.0, 0.0, 2.0)).expect("marble");
        let p = pick_with_tolerance(&[rim, marble], &[], Vec3::ZERO, Vec3::Z, 5.0, 0.02);
        assert!(matches!(
            p,
            Some(Pick::Body {
                index: BodyId(1),
                ..
            })
        ));
    }

    /// A static wall or kinematic body in front of a movable body occludes
    /// it even under tolerance, and kinematic bodies themselves are never
    /// inflated.
    #[test]
    fn pick_with_tolerance_respects_occlusion_and_never_inflates_kinematic() {
        let movable = RigidBody::new_sphere(0.1, 0.01, Vec3::new(0.0, 0.0, 2.0)).expect("ball");
        let dir = Vec3::new(0.02, 0.0, 2.0);
        let occluded = pick_with_tolerance(&[movable], &[wall_at(1.0)], Vec3::ZERO, dir, 5.0, 0.02);
        assert!(matches!(
            occluded,
            Some(Pick::Static {
                index: StaticBodyId(0),
                ..
            })
        ));

        let table = RigidBody::new_kinematic(
            crate::rigid::Shape::Box {
                half_extents: Vec3::new(0.05, 0.05, 0.05),
            },
            Vec3::new(0.0, 0.0, 2.0),
        )
        .expect("table");
        let miss_table = Vec3::new(0.06, 0.0, 2.0);
        assert_eq!(
            pick_with_tolerance(&[table], &[], Vec3::ZERO, miss_table, 5.0, 0.05),
            None
        );
    }

    /// Negative or non-finite tolerances are rejected and return `None`.
    #[test]
    fn pick_with_tolerance_rejects_invalid_tolerance() {
        let b = [box_at(1.0)];
        assert_eq!(
            pick_with_tolerance(&b, &[], Vec3::ZERO, Vec3::Z, 5.0, -0.01),
            None
        );
        assert_eq!(
            pick_with_tolerance(&b, &[], Vec3::ZERO, Vec3::Z, 5.0, f64::NAN),
            None
        );
        assert_eq!(
            pick_with_tolerance(&b, &[], Vec3::ZERO, Vec3::Z, 5.0, f64::INFINITY),
            None
        );
    }
}
