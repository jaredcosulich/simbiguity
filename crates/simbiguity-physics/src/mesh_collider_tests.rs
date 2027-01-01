//! Worked examples for triangle-mesh colliders: ray casts, closest points
//! and capsule sweeps, each against a scene simple enough to check by hand.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::rng::Rng;
use simbiguity_geometry::bvh::ray_cast_brute_force;
use simbiguity_geometry::{Ray, Transform, TriMesh};
use simbiguity_math::vec::Vec3;

use crate::error::PhysicsError;
use crate::mesh_collider::{
    capsule_contacts, closest_point_on_triangle, closest_points_on_segments, ray_cast,
    segment_triangle_closest, sweep_capsule, Capsule, MeshCollider,
};

/// A mesh from bare corners and triangles (every normal +Y; colliders only
/// read positions and indices).
fn mesh(positions: Vec<Vec3>, indices: Vec<u32>) -> TriMesh {
    let n = positions.len();
    let t = indices.len() / 3;
    TriMesh {
        positions,
        normals: vec![Vec3::Y; n],
        indices,
        materials: vec![0; t],
        ..TriMesh::default()
    }
}

/// A 2 × 2 m square facing +Z (toward a viewer at the origin), centred on
/// the −Z axis at distance `d`.
fn wall_quad(d: f64) -> TriMesh {
    mesh(
        vec![
            Vec3::new(-1.0, -1.0, -d),
            Vec3::new(1.0, -1.0, -d),
            Vec3::new(1.0, 1.0, -d),
            Vec3::new(-1.0, 1.0, -d),
        ],
        vec![0, 1, 2, 0, 2, 3],
    )
}

/// A 20 × 20 m floor at y = 0.
fn floor() -> MeshCollider {
    MeshCollider::new(TriMesh::plane(20.0, 20.0)).unwrap()
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

/// Acceptance: a ray from the origin straight down −Z meets a square 2 m
/// away and, behind it, another at 3 m. The first one it crosses is the
/// one you see, so the hit is at exactly 2.0 m (to 1e-9), not 3.
#[test]
fn ray_hits_nearest_triangle() {
    let mut m = wall_quad(3.0);
    m.append(&wall_quad(2.0));
    let collider = MeshCollider::new(m).unwrap();
    let hit = collider.ray_cast(&Ray::new(Vec3::ZERO, -Vec3::Z)).unwrap();
    assert!(close(hit.distance, 2.0, 1e-9), "{}", hit.distance);
    // Triangles 2 and 3 are the near square (appended second).
    assert!(hit.triangle >= 2, "{}", hit.triangle);
    assert!(close(hit.normal.z, 1.0, 1e-12));
}

/// The multi-collider ray cast picks the nearer collider, and says which
/// one it was: the near square (collider 1) beats the far one (collider 0)
/// even though the far one is listed first.
#[test]
fn ray_cast_across_colliders_picks_the_nearest() {
    let colliders = [
        MeshCollider::new(wall_quad(5.0)).unwrap(),
        MeshCollider::new(wall_quad(1.5)).unwrap(),
    ];
    let (which, hit) = ray_cast(&colliders, &Ray::new(Vec3::ZERO, -Vec3::Z)).unwrap();
    assert_eq!(which, 1);
    assert!(close(hit.distance, 1.5, 1e-12));
    // Pointing away from both squares hits nothing.
    assert!(ray_cast(&colliders, &Ray::new(Vec3::ZERO, Vec3::Z)).is_none());
}

/// A cluttered scene of boxes: enough triangles that the tree has many
/// levels, scattered so rays hit a mix of near and far faces.
fn clutter() -> TriMesh {
    let mut rng = Rng::new(7);
    let mut m = TriMesh::default();
    for _ in 0..40 {
        let size = Vec3::new(
            rng.range(0.1, 0.8),
            rng.range(0.1, 0.8),
            rng.range(0.1, 0.8),
        );
        let at = Vec3::new(
            rng.range(-1.5, 1.5),
            rng.range(-1.5, 1.5),
            rng.range(-1.5, 1.5),
        );
        m.append(&TriMesh::cuboid(size).transformed(&Transform::from_position(at)));
    }
    m
}

/// Acceptance: the collider's ray cast goes through the bounding-volume
/// tree, which skips whole boxes of triangles. Skipping must never change
/// the answer, so over 10 000 seeded random rays it finds exactly the same
/// triangle at exactly the same distance as testing every triangle one by
/// one: zero mismatches.
#[test]
fn bvh_matches_brute_force() {
    let m = clutter();
    let collider = MeshCollider::new(m.clone()).unwrap();
    let mut rng = Rng::new(0x5EED_FA57);
    let mut point = |r: f64| Vec3::new(rng.range(-r, r), rng.range(-r, r), rng.range(-r, r));
    let mut mismatches = 0;
    let mut hits = 0;
    for _ in 0..10_000 {
        let origin = point(4.0);
        let target = point(1.5);
        let Some(dir) = (target - origin).normalize() else {
            continue;
        };
        let ray = Ray::new(origin, dir);
        let fast = collider.ray_cast(&ray).map(|h| (h.triangle, h.distance));
        let slow = ray_cast_brute_force(&m, &ray);
        hits += usize::from(slow.is_some());
        if fast != slow {
            mismatches += 1;
        }
    }
    assert_eq!(mismatches, 0);
    // The rays aim into the clutter, so plenty of them hit something.
    assert!(hits > 3_000, "{hits}");
}

/// A triangle whose three corners lie on one line has no area and no
/// facing, so nothing could slide along it. Building a collider from one
/// is refused, and the error names the guilty triangle (number 1 here).
#[test]
fn degenerate_triangle_is_refused() {
    let m = mesh(
        vec![
            Vec3::ZERO,
            Vec3::X,
            Vec3::Z,
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(3.0, 0.0, 0.0),
        ],
        vec![0, 1, 2, 1, 3, 4],
    );
    assert_eq!(
        MeshCollider::new(m),
        Err(PhysicsError::DegenerateTriangle(1))
    );
}

/// Indices that name a vertex that does not exist describe no mesh at
/// all, so they are refused as an invalid mesh.
#[test]
fn mesh_with_bad_indices_is_refused() {
    let m = mesh(vec![Vec3::ZERO, Vec3::X, Vec3::Z], vec![0, 1, 7]);
    assert_eq!(MeshCollider::new(m), Err(PhysicsError::InvalidMesh));
}

/// A collider remembers each triangle's unit normal from its winding: a
/// floor's two triangles both face straight up, and the box around it is
/// the 20 × 20 m square.
#[test]
fn collider_knows_its_triangles() {
    let f = floor();
    assert_eq!(f.triangle_count(), 2);
    for i in 0..2 {
        assert!(close(f.face_normal(i).y, 1.0, 1e-12));
    }
    let b = f.bounds();
    assert!(close(b.min.x, -10.0, 1e-12) && close(b.max.z, 10.0, 1e-12));
}

/// The closest point of a triangle depends on which of its seven regions
/// the point lies over. With the triangle (0,0,0), (1,0,0), (0,0,1):
/// a point above the face drops straight onto it; one beyond a corner
/// snaps to that corner; one beside the long edge lands on that edge's
/// middle, (½, 0, ½).
#[test]
fn closest_point_on_triangle_covers_face_corner_and_edge() {
    let (a, b, c) = (Vec3::ZERO, Vec3::X, Vec3::Z);
    let face = closest_point_on_triangle(Vec3::new(0.2, 3.0, 0.3), a, b, c);
    assert!((face - Vec3::new(0.2, 0.0, 0.3)).length() < 1e-12);
    let corner = closest_point_on_triangle(Vec3::new(-1.0, 0.0, -1.0), a, b, c);
    assert!((corner - a).length() < 1e-12);
    let edge = closest_point_on_triangle(Vec3::new(1.0, 0.0, 1.0), a, b, c);
    assert!((edge - Vec3::new(0.5, 0.0, 0.5)).length() < 1e-12);
}

/// Two segments crossing like a plus sign, one 1 m above the other, are
/// closest where they cross: (0,0,0) on the lower and (0,1,0) on the upper,
/// 1 m apart. Parallel segments still give a pair exactly their spacing
/// apart.
#[test]
fn closest_points_on_segments_finds_the_crossing() {
    let (p, q) = closest_points_on_segments(
        Vec3::new(-1.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 1.0, -1.0),
        Vec3::new(0.0, 1.0, 1.0),
    );
    assert!(p.length() < 1e-12);
    assert!((q - Vec3::Y).length() < 1e-12);
    let (p, q) = closest_points_on_segments(
        Vec3::ZERO,
        Vec3::X,
        Vec3::new(0.0, 0.0, 2.0),
        Vec3::new(1.0, 0.0, 2.0),
    );
    assert!(close((p - q).length(), 2.0, 1e-12));
}

/// A vertical segment standing 0.5 m above a floor triangle is closest to
/// it at its bottom end, 0.5 m straight above the floor point below; reversing
/// the endpoints selects the far end, and a segment piercing the triangle
/// reports the intersection point on both sides.
#[test]
fn segment_triangle_closest_uses_the_nearer_end() {
    let (on_seg, on_tri) = segment_triangle_closest(
        Vec3::new(0.2, 0.5, 0.2),
        Vec3::new(0.2, 2.0, 0.2),
        Vec3::ZERO,
        Vec3::Z,
        Vec3::X,
    );
    assert!((on_seg - Vec3::new(0.2, 0.5, 0.2)).length() < 1e-12);
    assert!((on_tri - Vec3::new(0.2, 0.0, 0.2)).length() < 1e-12);

    // Reversed segment: `q` is now the endpoint behind the separating plane.
    let (on_seg_rev, on_tri_rev) = segment_triangle_closest(
        Vec3::new(0.2, 2.0, 0.2),
        Vec3::new(0.2, 0.5, 0.2),
        Vec3::ZERO,
        Vec3::Z,
        Vec3::X,
    );
    assert!((on_seg_rev - Vec3::new(0.2, 0.5, 0.2)).length() < 1e-12);
    assert!((on_tri_rev - Vec3::new(0.2, 0.0, 0.2)).length() < 1e-12);

    // Piercing segment: neither endpoint fast path triggers; ray hit returns (x, x).
    let (hit_seg, hit_tri) = segment_triangle_closest(
        Vec3::new(0.2, -0.5, 0.2),
        Vec3::new(0.2, 0.5, 0.2),
        Vec3::ZERO,
        Vec3::Z,
        Vec3::X,
    );
    assert!((hit_seg - Vec3::new(0.2, 0.0, 0.2)).length() < 1e-12);
    assert!((hit_tri - Vec3::new(0.2, 0.0, 0.2)).length() < 1e-12);
}

/// The nearest point of the floor to a point 1.25 m above it is straight
/// below, 1.25 m away. Ask only within 1 m and there is no answer.
#[test]
fn closest_point_respects_the_search_distance() {
    let f = floor();
    let c = f.closest_point(Vec3::new(1.0, 1.25, 2.0), 2.0).unwrap();
    assert!(close(c.gap, 1.25, 1e-12));
    assert!((c.point - Vec3::new(1.0, 0.0, 2.0)).length() < 1e-12);
    assert!(close(c.normal.y, 1.0, 1e-12));
    assert!(f.closest_point(Vec3::new(1.0, 1.25, 2.0), 1.0).is_none());
}

/// A ball of radius 0.5 m whose centre is 2 m up, dropped 3 m, touches
/// the floor once its centre is 0.5 m up: after 1.5 m of the 3 m (half
/// the motion). Conservative advancement stops inside the 1 mm skin, so
/// it travels between 1.499 and 1.5 m and never passes through.
#[test]
fn sphere_dropped_on_a_floor_stops_on_it() {
    let ball = Capsule::sphere(Vec3::new(0.0, 2.0, 0.0), 0.5);
    let hit = floor()
        .sweep_capsule(&ball, Vec3::new(0.0, -3.0, 0.0), 0.001)
        .unwrap();
    let travelled = 3.0 * hit.fraction;
    assert!((1.499..=1.5).contains(&travelled), "{travelled}");
    assert!(close(hit.contact.normal.y, 1.0, 1e-9));
}

/// A capsule resting on the floor and moving sideways is sliding along
/// it, not into it, so the sweep goes all the way: `None`. A sweep with
/// no motion goes nowhere and hits nothing either.
#[test]
fn sweep_along_a_floor_is_not_stopped() {
    let body = Capsule::new(Vec3::new(0.0, 0.3, 0.0), Vec3::new(0.0, 1.45, 0.0), 0.3);
    let f = [floor()];
    assert!(sweep_capsule(&f, &body, Vec3::new(2.0, 0.0, 1.0), 0.001).is_none());
    assert!(sweep_capsule(&f, &body, Vec3::ZERO, 0.001).is_none());
}

/// A sweep never tunnels: a small fast ball fired at a thin wall 2 m away
/// in a single 10 m move is stopped at the wall, with its centre one
/// radius (0.1 m) in front of it.
#[test]
fn fast_sweep_does_not_tunnel_through_a_wall() {
    let wall = MeshCollider::new(wall_quad(2.0)).unwrap();
    let ball = Capsule::sphere(Vec3::ZERO, 0.1);
    let hit = wall
        .sweep_capsule(&ball, Vec3::new(0.0, 0.0, -10.0), 0.001)
        .unwrap();
    let centre_z = -10.0 * hit.fraction;
    assert!((-1.9..=-1.899).contains(&centre_z), "{centre_z}");
}

/// Contacts list every triangle within the margin: a capsule standing on
/// the floor 1 mm up touches both floor triangles under it (gap 0.001 m),
/// and lifted 1 m it touches none.
#[test]
fn capsule_contacts_lists_touching_triangles() {
    let f = [floor()];
    let standing = Capsule::new(Vec3::new(0.0, 0.301, 0.0), Vec3::new(0.0, 1.451, 0.0), 0.3);
    let touching = capsule_contacts(&f, &standing, 0.002);
    assert!(!touching.is_empty());
    for c in &touching {
        assert!(close(c.gap, 0.001, 1e-9), "{}", c.gap);
        assert!(close(c.face_normal.y, 1.0, 1e-12));
    }
    let lifted = standing.translated(Vec3::Y);
    assert!(capsule_contacts(&f, &lifted, 0.002).is_empty());
}
