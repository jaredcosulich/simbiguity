//! GJK distances and EPA penetrations, checked against shapes whose answer
//! can be worked out by hand.

use alloc::vec::Vec;
use simbiguity_math::Vec3;

use crate::gjk::{
    closest_on_triangle, closest_point_triangle, closest_segment_point, proximity, support,
    support_scalar, support_soa, Proximity,
};

/// The eight corners of an axis-aligned box centred on `c` reaching `h`.
fn cube(c: Vec3, h: f64) -> Vec<Vec3> {
    let mut out = Vec::new();
    for sx in [-1.0, 1.0] {
        for sy in [-1.0, 1.0] {
            for sz in [-1.0, 1.0] {
                out.push(c + Vec3::new(sx * h, sy * h, sz * h));
            }
        }
    }
    out
}

fn close(a: Vec3, b: Vec3) -> bool {
    (a - b).length() < 1e-9
}

/// The support point is the corner furthest along a direction: for a unit
/// cube, looking along (1, 1, 1) picks the (+,+,+) corner. GJK asks only
/// this one question of a shape, which is why it works for any convex one.
#[test]
fn support_picks_the_furthest_corner() {
    let c = cube(Vec3::ZERO, 1.0);
    assert_eq!(
        support(&c, Vec3::new(1.0, 1.0, 1.0)),
        Vec3::new(1.0, 1.0, 1.0)
    );
    assert_eq!(support(&c, Vec3::new(-1.0, 0.1, -0.2)).x, -1.0);
}

/// Two single points 3 m apart are separated by exactly 3 m, and the
/// closest points are the points themselves. (Two spheres are points
/// plus radii, so this is the heart of sphere–sphere.)
#[test]
fn two_points_are_their_own_distance_apart() {
    let a = [Vec3::ZERO];
    let b = [Vec3::new(0.0, 3.0, 0.0)];
    match proximity(&a, &b) {
        Proximity::Separated {
            distance,
            on_a,
            on_b,
        } => {
            assert!((distance - 3.0).abs() < 1e-12);
            assert!(close(on_a, a[0]) && close(on_b, b[0]));
        }
        other => panic!("expected separated, got {other:?}"),
    }
}

/// Two unit cubes (half size 0.5) with centres 1.5 m apart along x have a
/// 0.5 m gap between their facing sides, and the closest points lie on
/// those faces (x = 0.5 and x = 1.0).
#[test]
fn separated_cubes_report_the_face_gap() {
    match proximity(&cube(Vec3::ZERO, 0.5), &cube(Vec3::new(1.5, 0.0, 0.0), 0.5)) {
        Proximity::Separated {
            distance,
            on_a,
            on_b,
        } => {
            assert!((distance - 0.5).abs() < 1e-9);
            assert!((on_a.x - 0.5).abs() < 1e-9);
            assert!((on_b.x - 1.0).abs() < 1e-9);
        }
        other => panic!("expected separated, got {other:?}"),
    }
}

/// A point 1 m from a segment's middle, to the side, is 1 m from it, and
/// the closest point on the segment is its middle: a capsule's core is a
/// segment, so this is the capsule's distance rule.
#[test]
fn point_beside_a_segment_is_nearest_its_middle() {
    let seg = [Vec3::new(0.0, -1.0, 0.0), Vec3::new(0.0, 1.0, 0.0)];
    match proximity(&seg, &[Vec3::new(1.0, 0.0, 0.0)]) {
        Proximity::Separated { distance, on_a, .. } => {
            assert!((distance - 1.0).abs() < 1e-12);
            assert!(close(on_a, Vec3::ZERO));
        }
        other => panic!("expected separated, got {other:?}"),
    }
}

/// Two unit cubes overlapping by 0.2 m along y (centres 0.8 m apart):
/// EPA finds the shallowest way out, 0.2 m straight up (the normal points
/// from A toward B), not the much deeper sideways routes.
#[test]
fn overlapping_cubes_report_depth_and_normal() {
    match proximity(&cube(Vec3::ZERO, 0.5), &cube(Vec3::new(0.0, 0.8, 0.0), 0.5)) {
        Proximity::Overlapping { normal, depth, .. } => {
            assert!((depth - 0.2).abs() < 1e-9, "depth {depth}");
            assert!(close(normal, Vec3::Y), "normal {normal:?}");
        }
        other => panic!("expected overlapping, got {other:?}"),
    }
}

/// When one shape sits inside another off-centre, the way out is through
/// the nearest face: a small cube 0.3 m right of a big cube's centre (big
/// half size 1, small half size 0.1) must move 0.8 m right to clear it.
#[test]
fn nested_cube_escapes_through_the_nearest_face() {
    match proximity(&cube(Vec3::ZERO, 1.0), &cube(Vec3::new(0.3, 0.0, 0.0), 0.1)) {
        Proximity::Overlapping { normal, depth, .. } => {
            assert!((depth - 0.8).abs() < 1e-9, "depth {depth}");
            assert!(close(normal, Vec3::X), "normal {normal:?}");
        }
        other => panic!("expected overlapping, got {other:?}"),
    }
}

/// The closest point of a triangle depends on which region the query point
/// is in (Ericson §5.1.5). Above the face, it is straight below; beyond a
/// corner, it is the corner; beside an edge, it is on the edge. The weights
/// say how much of each corner the answer is made of.
#[test]
fn closest_point_on_triangle_by_region() {
    let (a, b, c) = (
        Vec3::ZERO,
        Vec3::new(2.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 2.0),
    );
    // Above the face.
    let (p, w) = closest_point_triangle(Vec3::new(0.5, 3.0, 0.5), a, b, c);
    assert!(close(p, Vec3::new(0.5, 0.0, 0.5)));
    assert!((w[0] + w[1] + w[2] - 1.0).abs() < 1e-12);
    // Beyond corner b.
    let (p, w) = closest_point_triangle(Vec3::new(5.0, 1.0, -1.0), a, b, c);
    assert!(close(p, b));
    assert_eq!(w, [0.0, 1.0, 0.0]);
    // Beside edge ab (z < 0).
    let (p, _) = closest_point_triangle(Vec3::new(1.0, 0.0, -1.0), a, b, c);
    assert!(close(p, Vec3::new(1.0, 0.0, 0.0)));
}

/// GJK asks for the triangle point nearest the origin: for a triangle in
/// the plane y = 1 lying over the origin, that is straight up at (0, 1, 0),
/// made of all three corners in equal parts.
#[test]
fn closest_on_triangle_measures_from_the_origin() {
    let (p, w) = closest_on_triangle(
        Vec3::new(-1.0, 1.0, -1.0),
        Vec3::new(2.0, 1.0, -1.0),
        Vec3::new(-1.0, 1.0, 2.0),
    );
    assert!(close(p, Vec3::new(0.0, 1.0, 0.0)), "{p:?}");
    for x in w {
        assert!((x - 1.0 / 3.0).abs() < 1e-12);
    }
}

/// A GJK simplex can hold the same point twice, making a "triangle" whose
/// corners a and b coincide: really just the segment from a to c. The
/// nearest point must still be a number. For a = b = (0, 0, 0),
/// c = (2, 0, 0) and p = (1, 1, 0), dropping p straight onto the segment
/// gives (1, 0, 0), halfway along it, so a (and b) weigh 1/2 and c 1/2.
/// The edge from a to b has no length, so it cannot be the nearest part.
#[test]
fn a_triangle_with_two_corners_together_is_its_segment() {
    let ab = Vec3::new(0.0, 0.0, 0.0);
    let c = Vec3::new(2.0, 0.0, 0.0);
    let (p, w) = closest_point_triangle(Vec3::new(1.0, 1.0, 0.0), ab, ab, c);
    assert!(close(p, Vec3::new(1.0, 0.0, 0.0)), "{p:?}");
    assert!((w[0] + w[1] - 0.5).abs() < 1e-12, "{w:?}");
    assert!((w[2] - 0.5).abs() < 1e-12, "{w:?}");
}

/// The nearest point of a segment to a point p, as used for flat
/// triangles. Worked by hand on the segment from (0, 0, 0) to (2, 0, 0):
/// p = (1, 1, 0) drops straight down to (1, 0, 0), halfway, weights
/// [1/2, 1/2]; p = (3, 1, 0) lies past the far end, so the answer clamps
/// to that end, (2, 0, 0), weights [0, 1]; and a segment with no length
/// is just its one point.
#[test]
fn closest_segment_point_drops_onto_the_segment_and_clamps_at_its_ends() {
    let a = Vec3::new(0.0, 0.0, 0.0);
    let b = Vec3::new(2.0, 0.0, 0.0);
    let (q, w) = closest_segment_point(Vec3::new(1.0, 1.0, 0.0), a, b);
    assert!(close(q, Vec3::new(1.0, 0.0, 0.0)), "{q:?}");
    assert_eq!(w, [0.5, 0.5]);
    let (q, w) = closest_segment_point(Vec3::new(3.0, 1.0, 0.0), a, b);
    assert!(close(q, b), "{q:?}");
    assert_eq!(w, [0.0, 1.0]);
    let (q, _) = closest_segment_point(Vec3::new(3.0, 1.0, 0.0), a, a);
    assert!(close(q, a), "{q:?}");
}

/// Vectorised `support` and `support_soa` must match `support_scalar` bit for
/// bit on empty, singleton, even, odd and exact-tie point sets, always
/// breaking ties in favour of the earliest point.
#[test]
fn simd_support_and_soa_match_scalar_including_ties() {
    assert_eq!(support(&[], Vec3::X), Vec3::ZERO);
    assert_eq!(support_soa(&[], &[], &[], Vec3::X), 0);
    let single = [Vec3::new(1.0, -2.0, 3.0)];
    assert_eq!(support(&single, Vec3::X), single[0]);
    assert_eq!(support_soa(&[1.0], &[-2.0], &[3.0], Vec3::X), 0);

    // Exact ties along +X: index 1 and index 3 both have x = 2.0, so index 1 wins.
    let tied = [
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(2.0, 5.0, -1.0),
        Vec3::new(1.5, 0.0, 0.0),
        Vec3::new(2.0, -9.0, 4.0),
        Vec3::new(2.0, 0.0, 0.0),
    ];
    let xs: alloc::vec::Vec<f64> = tied.iter().map(|p| p.x).collect();
    let ys: alloc::vec::Vec<f64> = tied.iter().map(|p| p.y).collect();
    let zs: alloc::vec::Vec<f64> = tied.iter().map(|p| p.z).collect();
    for dir in [
        Vec3::X,
        Vec3::new(-1.0, 0.0, 0.0),
        Vec3::new(0.3, -0.7, 0.5),
    ] {
        let want = support_scalar(&tied, dir);
        let got = support(&tied, dir);
        let got_soa = tied[support_soa(&xs, &ys, &zs, dir)];
        assert_eq!(got, want);
        assert_eq!(got_soa, want);
    }

    // Odd and even point clouds across varied directions.
    for n in [2usize, 3, 15, 32] {
        let pts: alloc::vec::Vec<Vec3> = (0..n)
            .map(|i| {
                let f = i as f64;
                Vec3::new((f * 0.71).sin(), (f * 1.13).cos(), (f * 0.43).sin())
            })
            .collect();
        let xs: alloc::vec::Vec<f64> = pts.iter().map(|p| p.x).collect();
        let ys: alloc::vec::Vec<f64> = pts.iter().map(|p| p.y).collect();
        let zs: alloc::vec::Vec<f64> = pts.iter().map(|p| p.z).collect();
        for k in 0..40 {
            let f = k as f64;
            let d = Vec3::new((f * 0.53).cos(), (f * 0.89).sin(), (f * 1.27).cos());
            let want = support_scalar(&pts, d);
            assert_eq!(support(&pts, d), want);
            assert_eq!(pts[support_soa(&xs, &ys, &zs, d)], want);
        }
    }
}
