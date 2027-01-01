//! Unit tests for [`crate::rope`] types and [`crate::World`] rope helpers.

use core::f64::consts::PI;
use simbiguity_math::Vec3;

use crate::error::PhysicsError;
use crate::id::BodyId;
use crate::rigid::RigidBody;
use crate::rope::{capstan_ratio, Pulley, Rope, RopeId};
use crate::world::World;

/// The Euler–Eytelwein capstan ratio is 1 when friction or wrap angle is zero,
/// and equals e^(μθ) for positive friction and wrap angle (clamping negatives to 0).
#[test]
fn capstan_ratio_matches_exponential_law() {
    assert_eq!(capstan_ratio(0.0, PI), 1.0);
    assert_eq!(capstan_ratio(0.3, 0.0), 1.0);
    assert_eq!(capstan_ratio(-0.5, PI), 1.0);
    let expected = (0.3 * PI).exp();
    assert!((capstan_ratio(0.3, PI) - expected).abs() < 1e-12);
}

/// A pulley reports its world-space pin position as the body moves and computes
/// its own capstan ratio from its friction and wrap angle.
#[test]
fn pulley_world_anchor_and_capstan_ratio_track_body_and_friction() {
    let mut bodies =
        alloc::vec![
            RigidBody::new_box(2.0, Vec3::new(0.1, 0.1, 0.1), Vec3::new(1.0, 2.0, 0.0)).unwrap()
        ];
    let p_body = Pulley::on_body(&bodies, BodyId(0), Vec3::new(1.0, 2.2, 0.0)).unwrap();
    bodies[0].position = Vec3::new(1.5, 3.0, 0.0);
    let world_pos = p_body.world_anchor(&bodies);
    assert!((world_pos - Vec3::new(1.5, 3.2, 0.0)).length() < 1e-12);
    assert_eq!(p_body.capstan_ratio(), 1.0);

    let post = Pulley::post(Vec3::new(0.0, 2.0, 0.0), 0.3, PI).unwrap();
    assert_eq!(post.world_anchor(&bodies), Vec3::new(0.0, 2.0, 0.0));
    assert!((post.capstan_ratio() - (0.3 * PI).exp()).abs() < 1e-12);
}

/// Threading a pulley one at a time with `with_pulley`, overriding the slack length
/// with `with_length`, and inspecting segment lengths, current length, tensions, and
/// parted state all reflect the rope's geometry and state accurately.
#[test]
fn rope_builder_and_inspection_methods_report_geometry_and_state() {
    let bodies = alloc::vec![
        RigidBody::new_box(2.0, Vec3::new(0.1, 0.1, 0.1), Vec3::new(0.0, 1.0, 0.0)).unwrap(),
        RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::new(1.0, 1.0, 0.0)).unwrap(),
    ];
    let pulley = Pulley::fixed(Vec3::new(0.0, 2.0, 0.0)).unwrap();
    let mut rope = Rope::between(
        &bodies,
        BodyId(0),
        Vec3::new(0.0, 1.0, 0.0),
        BodyId(1),
        Vec3::new(1.0, 1.0, 0.0),
    )
    .unwrap()
    .with_pulley(pulley)
    .unwrap()
    .with_length(3.5)
    .unwrap();

    assert_eq!(rope.length, 3.5);
    assert_eq!(rope.segment_tensions(), &[0.0, 0.0]);
    let seg_lens = rope.segment_lengths(&bodies);
    assert_eq!(seg_lens.len(), 2);
    assert!((seg_lens[0] - 1.0).abs() < 1e-12);
    assert!((seg_lens[1] - 2.0_f64.sqrt()).abs() < 1e-12);
    assert!((rope.current_length(&bodies) - (1.0 + 2.0_f64.sqrt())).abs() < 1e-12);
    assert!(!rope.is_parted());

    assert_eq!(
        rope.clone().with_length(0.0),
        Err(PhysicsError::InvalidParameter)
    );
    rope.part();
    assert!(rope.is_parted());
}

/// `World::rope_segment_lengths`, `World::rope_length`, and `World::part_rope`
/// expose live rope geometry and allow cutting a rope while waking its attached bodies.
#[test]
fn world_rope_geometry_queries_and_cutting_wake_bodies() {
    let mut w = World::new();
    let b = w.add_body(
        RigidBody::new_box(2.0, Vec3::new(0.1, 0.1, 0.1), Vec3::new(0.0, 1.0, 0.0)).unwrap(),
    );
    let pulley = Pulley::fixed(Vec3::new(0.0, 2.0, 0.0)).unwrap();
    let rope = Rope::new(
        &w.bodies,
        Some(b),
        Vec3::new(0.0, 1.0, 0.0),
        None,
        Vec3::new(1.0, 2.0, 0.0),
    )
    .unwrap()
    .with_pulley(pulley)
    .unwrap();
    let id = w.add_rope(rope).unwrap();
    assert_eq!(id.index(), 0);
    assert_eq!(w.ropes().len(), 1);
    assert!(w.rope(id).is_some());

    let segs = w.rope_segment_lengths(id);
    assert_eq!(segs.len(), 2);
    assert!((segs[0] - 1.0).abs() < 1e-12);
    assert!((segs[1] - 1.0).abs() < 1e-12);
    assert!((w.rope_length(id) - 2.0).abs() < 1e-12);

    w.bodies[0].sleeping = true;
    w.part_rope(id).unwrap();
    assert!(w.rope_parted(id));
    assert!(!w.bodies[0].sleeping);
    assert_eq!(w.part_rope(RopeId(99)), Err(PhysicsError::IndexOutOfBounds));
}
