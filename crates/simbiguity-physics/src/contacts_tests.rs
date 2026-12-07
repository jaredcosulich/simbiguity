//! Contact manifolds: where two shapes touch, which way to push, and how
//! many points it takes to hold one up.

use alloc::vec;
use simbiguity_math::Vec3;

use crate::contacts::{collide, collide_half_space, collide_triangle, tangent_basis, ConvexCore};
use crate::rigid::{RigidBody, Shape};

fn box_core(centre: Vec3, half: Vec3) -> ConvexCore {
    RigidBody::new_box(1.0, half, centre).unwrap().core()
}

/// A 1 m cube resting on a 4 m slab touches it along a whole face, so the
/// manifold has four points, one under each corner, with the normal
/// pointing up from the slab (A) toward the cube (B) and zero gap. One
/// point would let the cube rock about it; four hold it flat.
#[test]
fn box_on_box_gives_four_corner_points() {
    let slab = box_core(Vec3::new(0.0, -0.5, 0.0), Vec3::new(2.0, 0.5, 2.0));
    let cube = box_core(Vec3::new(0.0, 0.5, 0.0), Vec3::new(0.5, 0.5, 0.5));
    let m = collide(&slab, &cube, 0.02).unwrap();
    assert!((m.normal - Vec3::Y).length() < 1e-9, "{:?}", m.normal);
    assert_eq!(m.points.len(), 4);
    for p in &m.points {
        assert!(p.separation.abs() < 1e-9);
        assert!((p.point.x.abs() - 0.5).abs() < 1e-9 && (p.point.z.abs() - 0.5).abs() < 1e-9);
    }
}

/// Two balls of radius 0.5 with centres 0.9 m apart overlap by 0.1 m: a
/// single contact point, halfway between the surfaces, with separation
/// −0.1 and the normal along the line of centres.
#[test]
fn spheres_touch_at_one_point() {
    let a = ConvexCore {
        points: vec![Vec3::ZERO],
        radius: 0.5,
    };
    let b = ConvexCore {
        points: vec![Vec3::new(0.9, 0.0, 0.0)],
        radius: 0.5,
    };
    let m = collide(&a, &b, 0.0).unwrap();
    assert_eq!(m.points.len(), 1);
    assert!((m.normal - Vec3::X).length() < 1e-9);
    assert!((m.points[0].separation + 0.1).abs() < 1e-9);
    assert!((m.points[0].point - Vec3::new(0.45, 0.0, 0.0)).length() < 1e-9);
}

/// Shapes further apart than the margin do not touch at all; within the
/// margin they get a "speculative" contact with a positive gap, so the
/// solver can stop a fast object before it overlaps.
#[test]
fn margin_decides_whether_a_gap_is_a_contact() {
    let a = ConvexCore {
        points: vec![Vec3::ZERO],
        radius: 0.5,
    };
    let b = ConvexCore {
        points: vec![Vec3::new(1.01, 0.0, 0.0)],
        radius: 0.5,
    };
    assert!(collide(&a, &b, 0.005).is_none());
    let m = collide(&a, &b, 0.02).unwrap();
    assert!((m.points[0].separation - 0.01).abs() < 1e-9);
}

/// A capsule lying on its side on the ground touches along a line: two
/// points, one under each end of its core segment, so it rests without
/// rolling about its length or tipping end to end.
#[test]
fn capsule_lying_down_touches_at_both_ends() {
    let mut body = RigidBody::new(
        1.0,
        Shape::Capsule {
            half_height: 0.4,
            r: 0.1,
        },
        Vec3::new(0.0, 0.1, 0.0),
    )
    .unwrap();
    body.orientation =
        simbiguity_math::Quat::from_axis_angle(Vec3::Z, core::f64::consts::FRAC_PI_2);
    let m = collide_half_space(Vec3::Y, 0.0, &body.core(), 0.02).unwrap();
    assert_eq!(m.points.len(), 2);
    for p in &m.points {
        assert!(p.separation.abs() < 1e-9);
        assert!((p.point.x.abs() - 0.4).abs() < 1e-9);
    }
}

/// A floor triangle holds a box sitting on it from above, with the face
/// normal as the contact normal; a box *under* the triangle is ignored,
/// because room geometry is one-sided (you can drop through a floor from
/// below, the way level designers expect).
#[test]
fn triangles_are_one_sided() {
    let tri = [
        Vec3::new(-5.0, 0.0, -5.0),
        Vec3::new(-5.0, 0.0, 5.0),
        Vec3::new(5.0, 0.0, 0.0),
    ];
    let above = box_core(Vec3::new(0.0, 0.2, 0.0), Vec3::new(0.2, 0.2, 0.2));
    let m = collide_triangle(tri, Vec3::Y, &above, 0.02).unwrap();
    assert!((m.normal - Vec3::Y).length() < 1e-12);
    assert_eq!(m.points.len(), 4);
    let below = box_core(Vec3::new(0.0, -0.3, 0.0), Vec3::new(0.2, 0.2, 0.2));
    assert!(collide_triangle(tri, Vec3::Y, &below, 0.02).is_none());
}

/// A sphere dropping onto the corner of a triangle is pushed away from the
/// corner (along the line from corner to centre), not straight up: the
/// closest-point normal is used when the body is off the face.
#[test]
fn sphere_off_a_triangle_corner_is_pushed_from_the_corner() {
    let tri = [
        Vec3::ZERO,
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(1.0, 0.0, 0.0),
    ];
    let ball = ConvexCore {
        points: vec![Vec3::new(-0.3, 0.3, -0.3)],
        radius: 0.5,
    };
    let m = collide_triangle(tri, Vec3::Y, &ball, 0.02).unwrap();
    let expected = Vec3::new(-1.0, 1.0, -1.0).normalize().unwrap();
    assert!((m.normal - expected).length() < 1e-9, "{:?}", m.normal);
}

/// The ground half-space ignores a body above the margin and holds one
/// resting on it at zero gap.
#[test]
fn half_space_contact_only_near_the_surface() {
    let high = box_core(Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.5, 0.5, 0.5));
    assert!(collide_half_space(Vec3::Y, 0.0, &high, 0.02).is_none());
    let resting = box_core(Vec3::new(0.0, 0.5, 0.0), Vec3::new(0.5, 0.5, 0.5));
    let m = collide_half_space(Vec3::Y, 0.0, &resting, 0.02).unwrap();
    assert_eq!(m.points.len(), 4);
}

/// The two friction directions are at right angles to the normal and to
/// each other, whichever way the normal points.
#[test]
fn tangent_basis_is_orthonormal() {
    for n in [
        Vec3::Y,
        Vec3::X,
        Vec3::new(0.3, -0.4, 0.866).normalize().unwrap(),
    ] {
        let (t1, t2) = tangent_basis(n);
        assert!(t1.dot(n).abs() < 1e-12 && t2.dot(n).abs() < 1e-12 && t1.dot(t2).abs() < 1e-12);
        assert!((t1.length() - 1.0).abs() < 1e-12 && (t2.length() - 1.0).abs() < 1e-12);
    }
}
