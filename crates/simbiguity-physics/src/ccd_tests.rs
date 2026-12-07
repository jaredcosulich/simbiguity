//! Continuous collision, piece by piece: how far a body can travel in a
//! step, which bodies need sweeping, the time of impact, the safety net
//! that puts a tunnelled body back, and the contact changes that keep a
//! key on the right side of a thin sheet. Every answer here is worked out
//! by hand first.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::{FRAC_PI_2, FRAC_PI_4};
use simbiguity_geometry::TriMesh;
use simbiguity_math::{Quat, Vec3};

use crate::ccd::{
    already_touching, catch_tunnelling, depth_past, earlier, earliest_body_hit,
    earliest_static_hit, fixed_hit, ground_impact, needs_ccd, passed_through, put_back,
    step_bounds, sweep_bounds, sweep_impact, sweep_margin, time_of_impact, touch, travel,
    turn_angle, Hit, Impact, StepStart, Sweep, CCD_SLOP, TOI_TOLERANCE,
};
use crate::ccd_scenes::{coin_shape, key_shape, pin_shape};
use crate::constraints::Ground;
use crate::contacts::{
    collide, collide_along, collide_half_space, extent_along, thin_tolerance, ConvexCore,
    FEATURE_TOLERANCE,
};
use crate::mesh_collider::MeshCollider;
use crate::pairs::{collide_keeping_side, contact_margins, pair_margin};
use crate::rigid::{RigidBody, Shape};
use crate::solver::{CacheEntry, StaticBody, CONTACT_MARGIN};

/// The demos' fixed step.
const DT: f64 = 1.0 / 60.0;

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn cube(centre: Vec3) -> RigidBody {
    RigidBody::new_box(1.0, Vec3::new(0.5, 0.5, 0.5), centre).unwrap()
}

/// A 4 m slab 1 m thick whose top is at y = 0.
fn slab() -> RigidBody {
    RigidBody::new_kinematic(
        Shape::Box {
            half_extents: Vec3::new(2.0, 0.5, 2.0),
        },
        Vec3::new(0.0, -0.5, 0.0),
    )
    .unwrap()
}

/// A 45 g key at `y` (its centre), lying flat.
fn key(y: f64) -> RigidBody {
    RigidBody::new(0.045, key_shape(), Vec3::new(0.0, y, 0.0)).unwrap()
}

/// A 1 m sheet 0.4 mm thick whose top is at y = 0.
fn paper() -> RigidBody {
    RigidBody::new_kinematic(
        Shape::Box {
            half_extents: Vec3::new(0.5, 0.0002, 0.5),
        },
        Vec3::new(0.0, -0.0002, 0.0),
    )
    .unwrap()
}

fn floor_at_zero() -> Ground {
    Ground {
        y: 0.0,
        restitution: 0.0,
        friction: 0.5,
    }
}

fn cache_entry(key: (u32, u32, u32), normal: Vec3) -> CacheEntry {
    CacheEntry {
        key,
        normal,
        points: Vec::new(),
        friction: Vec3::ZERO,
        twist: 0.0,
        stuck: true,
    }
}

// ---- travel, needs_ccd, sweep_margin --------------------------------------

/// How far any point of a body can move in one step is its centre's
/// travel |v|·dt plus its fastest corner's spin speed |ω × p|·dt. A
/// 0.6 × 0.8 × 2.4 m box spinning at 2 rad/s about its long (z) axis has
/// its corners 0.5 m from that axis (a 0.3–0.4–0.5 triangle), so they
/// spin at 1 m/s; moving at 5 m/s (3–4–5) as well, for half a second
/// they can cover (5 + 1) × 0.5 = 3 m.
#[test]
fn travel_adds_spin_speed_to_linear_motion() {
    let mut b = RigidBody::new_box(1.0, Vec3::new(0.3, 0.4, 1.2), Vec3::ZERO).unwrap();
    b.linear_velocity = Vec3::new(3.0, 4.0, 0.0);
    b.angular_velocity = Vec3::new(0.0, 0.0, 2.0);
    assert!(close(travel(&b, 0.5), 3.0, 1e-12));
}

/// A pin spinning about its own length at 1000 rad/s moves no surface
/// point at all: its travel is zero, so the spin alone never makes it
/// look ahead further.
#[test]
fn travel_ignores_spin_about_a_symmetry_axis() {
    let mut pin = RigidBody::new(0.0001, pin_shape(), Vec3::ZERO).unwrap();
    pin.angular_velocity = Vec3::new(0.0, 1000.0, 0.0);
    assert!(close(travel(&pin, DT), 0.0, 1e-15));
}

/// A body at rest travels nowhere, whatever its size.
#[test]
fn travel_of_a_still_body_is_zero() {
    assert_eq!(travel(&cube(Vec3::ZERO), DT), 0.0);
}

/// A key falling at 4.4 m/s covers 7.3 cm in a 1/60 s step: 24 times its
/// own 3 mm thickness. Even without the small-and-fast flag it outruns
/// itself, so it needs continuous collision.
#[test]
fn a_fast_key_needs_ccd_even_unflagged() {
    let mut k = key(1.0);
    k.linear_velocity = Vec3::new(0.0, -4.4, 0.0);
    assert!(!k.ccd);
    assert!(needs_ccd(&k, DT));
}

/// A key sliding at 10 cm/s moves 1.7 mm a step, less than its 3 mm
/// thickness: it cannot skip past anything as thin as itself, so an
/// unflagged one pays nothing.
#[test]
fn a_slow_unflagged_key_does_not_need_ccd() {
    let mut k = key(1.0);
    k.linear_velocity = Vec3::new(0.1, 0.0, 0.0);
    assert!(!needs_ccd(&k, DT));
}

/// The small-and-fast flag asks for continuous collision always, even at
/// rest: a key on a shelf can be knocked off at any moment.
#[test]
fn a_flagged_body_always_needs_ccd() {
    let mut k = key(1.0);
    k.ccd = true;
    assert!(needs_ccd(&k, DT));
}

/// A kinematic body's path is the program's to choose, and a sleeping
/// one does not move, so neither is ever swept, flag or no flag.
#[test]
fn kinematic_and_sleeping_bodies_never_need_ccd() {
    let mut k = key(1.0);
    k.ccd = true;
    k.kinematic = true;
    assert!(!needs_ccd(&k, DT));
    let mut s = key(1.0);
    s.ccd = true;
    s.sleeping = true;
    assert!(!needs_ccd(&s, DT));
}

/// The extra margin a body earns is exactly its travel when it needs
/// continuous collision (here 4.4 m/s × 1/60 s ≈ 7.3 cm), and nothing when
/// it does not.
#[test]
fn sweep_margin_is_travel_only_when_needed() {
    let mut fast = key(1.0);
    fast.linear_velocity = Vec3::new(0.0, -4.4, 0.0);
    assert!(close(sweep_margin(&fast, DT), 4.4 * DT, 1e-12));
    assert_eq!(sweep_margin(&key(1.0), DT), 0.0);
}

// ---- time of impact -------------------------------------------------------

/// A unit cube whose bottom is 1.5 m above a slab, moving 3 m straight
/// down over the step, touches at half the step: 1.5 ÷ 3 = 0.5. The
/// normal points from the slab up toward the cube.
#[test]
fn time_of_impact_of_a_falling_cube_is_gap_over_drop() {
    let (t, n) = time_of_impact(
        &cube(Vec3::new(0.0, 2.0, 0.0)).core(),
        &slab().core(),
        Vec3::new(0.0, -3.0, 0.0),
    )
    .unwrap();
    assert!(close(t, 0.5, TOI_TOLERANCE));
    assert!(close(n.y, 1.0, 1e-9));
}

/// Moving sideways as well as down changes nothing while the slab is
/// wide enough: only the motion toward the surface closes the gap.
#[test]
fn time_of_impact_ignores_sliding_motion() {
    let (t, _) = time_of_impact(
        &cube(Vec3::new(0.0, 2.0, 0.0)).core(),
        &slab().core(),
        Vec3::new(1.0, -3.0, 0.0),
    )
    .unwrap();
    assert!(close(t, 0.5, TOI_TOLERANCE));
}

/// A cube moving away never touches, and one moving down only 1 m
/// cannot close a 1.5 m gap within the step.
#[test]
fn time_of_impact_is_none_when_it_never_arrives() {
    let c = cube(Vec3::new(0.0, 2.0, 0.0)).core();
    let s = slab().core();
    assert!(time_of_impact(&c, &s, Vec3::new(0.0, 3.0, 0.0)).is_none());
    assert!(time_of_impact(&c, &s, Vec3::new(0.0, -1.0, 0.0)).is_none());
}

/// Shapes that already overlap touched at the very start: t = 0.
#[test]
fn time_of_impact_of_overlapping_shapes_is_zero() {
    let (t, _) = time_of_impact(
        &cube(Vec3::new(0.0, 0.3, 0.0)).core(),
        &slab().core(),
        Vec3::new(0.0, -1.0, 0.0),
    )
    .unwrap();
    assert_eq!(t, 0.0);
}

// ---- already_touching, earlier, fixed_hit -----------------------------------

/// A cube resting on a slab, or hovering a twentieth of a millimetre
/// over it, already touches: the contacts own that pair, not the sweep.
/// One a centimetre up does not.
#[test]
fn already_touching_means_within_two_tolerances() {
    let s = slab().core();
    assert!(already_touching(&cube(Vec3::new(0.0, 0.5, 0.0)).core(), &s));
    assert!(already_touching(
        &cube(Vec3::new(0.0, 0.5 + TOI_TOLERANCE, 0.0)).core(),
        &s
    ));
    assert!(!already_touching(
        &cube(Vec3::new(0.0, 0.51, 0.0)).core(),
        &s
    ));
}

/// Of two hits the sooner wins; on a tie the first found stays, so the
/// fixed search order decides and the result is deterministic.
#[test]
fn earlier_keeps_the_soonest_and_the_first_on_ties() {
    let a = fixed_hit(impact(0.5, Vec3::Y, Vec3::ZERO));
    let b = fixed_hit(impact(0.25, Vec3::X, Vec3::ZERO));
    let c = fixed_hit(impact(0.5, Vec3::Z, Vec3::ZERO));
    assert_eq!(earlier(None, a), Some(a));
    assert_eq!(earlier(Some(a), b), Some(b));
    assert_eq!(earlier(Some(a), c), Some(a));
}

/// A hit on the room or the ground: the thing hit neither moved nor has
/// a speed, and the hit keeps the impact's time, normal and point.
#[test]
fn fixed_hit_has_no_motion() {
    let h = fixed_hit(impact(0.3, Vec3::Y, Vec3::ZERO));
    assert_eq!(h.t, 0.3);
    assert_eq!(h.normal, Vec3::Y);
    assert_eq!(h.other_motion, Vec3::ZERO);
    assert_eq!(h.other_velocity, Vec3::ZERO);
}

fn impact(t: f64, normal: Vec3, point: Vec3) -> Impact {
    Impact { t, normal, point }
}

/// A unit cube that starts at `y` and moves by `d` without turning.
fn sliding_cube(y: f64, d: Vec3) -> Sweep {
    Sweep::of(
        &cube(Vec3::new(0.0, y, 0.0) + d),
        Vec3::new(0.0, y, 0.0),
        Quat::IDENTITY,
    )
}

// ---- Sweep, turn_angle, sweep_impact ------------------------------------------

/// A quarter turn about y is π/2; no turn is 0; and q and −q are the
/// same orientation, so the angle between them is 0 too (the short way
/// round).
#[test]
fn turn_angle_is_the_short_way_round() {
    let q = Quat::from_axis_angle(Vec3::Y, FRAC_PI_2);
    assert!(close(turn_angle(Quat::IDENTITY, q), FRAC_PI_2, 1e-12));
    assert!(close(turn_angle(q, q), 0.0, 1e-6));
    assert!(close(turn_angle(q, -q), 0.0, 1e-6));
}

/// Halfway through a step that moves a cube 2 m along x and turns it a
/// quarter turn, it is 1 m along and turned an eighth of a turn.
#[test]
fn sweep_core_at_interpolates_position_and_turn() {
    let q1 = Quat::from_axis_angle(Vec3::Y, FRAC_PI_2);
    let mut end = cube(Vec3::new(2.0, 0.0, 0.0));
    end.orientation = q1;
    let s = Sweep::of(&end, Vec3::ZERO, Quat::IDENTITY);
    let half = s.orientation_at(0.5);
    assert!(close(turn_angle(Quat::IDENTITY, half), FRAC_PI_4, 1e-12));
    let c = s.core_at(0.5);
    let mid = c.points.iter().fold(Vec3::ZERO, |a, p| a + *p) * (1.0 / c.points.len() as f64);
    assert!(close(mid.x, 1.0, 1e-12));
}

/// A key (6 cm long) turning a quarter turn about its thin axis swings
/// its tips along arcs of radius √(3² + 1²) cm, so no surface point moves
/// more than π/2 × 3.16 cm ≈ 5 cm.
#[test]
fn spin_reach_is_angle_times_distance_from_the_axis() {
    let mut k = key(0.0);
    k.orientation = Quat::from_axis_angle(Vec3::Y, FRAC_PI_2);
    let s = Sweep::of(&k, Vec3::ZERO, Quat::IDENTITY);
    let r = (0.03f64 * 0.03 + 0.01 * 0.01).sqrt();
    assert!(close(s.spin_reach(), FRAC_PI_2 * r, 1e-9));
}

/// A pin spinning about its own length moves no surface at all: its
/// core is a segment on the axis and its rounding is round. And a body
/// that does not turn has no spin reach.
#[test]
fn spin_about_a_symmetry_axis_reaches_nowhere() {
    let mut pin = RigidBody::new(0.0001, pin_shape(), Vec3::ZERO).unwrap();
    pin.orientation = Quat::from_axis_angle(Vec3::Y, 2.0);
    assert!(close(
        Sweep::of(&pin, Vec3::ZERO, Quat::IDENTITY).spin_reach(),
        0.0,
        1e-15
    ));
    assert_eq!(
        sliding_cube(2.0, Vec3::new(0.0, -1.0, 0.0)).spin_reach(),
        0.0
    );
}

/// Without turning, the sweep agrees with the straight-line time of
/// impact: a cube 1.5 m above a slab moving 3 m down touches at half the
/// step, at the slab's top face.
#[test]
fn sweep_impact_without_turning_is_gap_over_drop() {
    let i = sweep_impact(
        &sliding_cube(2.0, Vec3::new(0.0, -3.0, 0.0)),
        &slab().core(),
    )
    .unwrap();
    assert!(close(i.t, 0.5, TOI_TOLERANCE));
    assert!(close(i.normal.y, 1.0, 1e-9));
    assert!(close(i.point.y, 0.0, 1e-9));
}

/// A key held 1 cm over a slab, not moving down at all, but turning a
/// half turn about its width: its tip swings down through the slab. A
/// straight-line sweep sees no motion and no impact; the turning sweep
/// finds the moment the tip touches.
#[test]
fn sweep_impact_catches_a_tip_swung_down_by_turning() {
    let k0 = key(0.0115);
    let mut k1 = k0.clone();
    k1.orientation = Quat::from_axis_angle(Vec3::Z, 3.0);
    let s = Sweep::of(&k1, k0.position, k0.orientation);
    let i = sweep_impact(&s, &slab().core()).expect("the tip reaches the slab");
    assert!(i.t > 0.0 && i.t < 1.0);
    let tip = extent_along(&s.core_at(i.t).points, Vec3::Y).0;
    assert!(close(tip, 0.0, 2.0 * TOI_TOLERANCE), "tip at {tip}");
    assert!(time_of_impact(&k0.core(), &slab().core(), Vec3::ZERO).is_none());
}

// ---- touch, passed_through -------------------------------------------------

/// A cube 0.2 m above a slab: gap 0.2 m, normal straight up from the
/// slab, nearest point on the slab's top face. Sunk 0.1 m in: gap −0.1.
#[test]
fn touch_gives_gap_normal_and_point() {
    let (gap, n, p) = touch(&cube(Vec3::new(0.0, 0.7, 0.0)).core(), &slab().core());
    assert!(close(gap, 0.2, 1e-9));
    assert!(close(n.y, 1.0, 1e-9));
    assert!(close(p.y, 0.0, 1e-9));
    let (gap, _, _) = touch(&cube(Vec3::new(0.0, 0.4, 0.0)).core(), &slab().core());
    assert!(close(gap, -0.1, 1e-9));
}

/// A key whose centre is under the middle of the paper went through; one
/// still on top did not; and one below the paper's level but beside it
/// (it slid off the edge) did not either.
#[test]
fn passed_through_needs_the_far_side_and_the_footprint() {
    let sheet = paper().core();
    assert!(passed_through(Vec3::new(0.0, -0.002, 0.0), &sheet, Vec3::Y));
    assert!(!passed_through(
        Vec3::new(0.0, 0.0015, 0.0),
        &sheet,
        Vec3::Y
    ));
    assert!(!passed_through(
        Vec3::new(0.6, -0.002, 0.0),
        &sheet,
        Vec3::Y
    ));
}

// ---- ground_impact, depth_past, put_back ------------------------------------

/// A cube whose bottom is 10 cm above the ground and which drops 40 cm
/// this step reaches the ground a quarter of the way through: 0.1 ÷ 0.4.
#[test]
fn ground_impact_is_gap_over_drop() {
    let g = floor_at_zero();
    let i = ground_impact(&sliding_cube(0.6, Vec3::new(0.0, -0.4, 0.0)), &g).unwrap();
    assert!(close(i.t, 0.25, TOI_TOLERANCE));
    assert_eq!(i.normal, Vec3::Y);
    assert_eq!(i.point.y, 0.0);
}

/// No ground impact for a body moving up, one not dropping far enough
/// to reach it, or one already resting on it.
#[test]
fn ground_impact_is_none_when_it_does_not_arrive() {
    let g = floor_at_zero();
    assert!(ground_impact(&sliding_cube(0.6, Vec3::new(0.0, 0.4, 0.0)), &g).is_none());
    assert!(ground_impact(&sliding_cube(0.6, Vec3::new(0.0, -0.05, 0.0)), &g).is_none());
    assert!(ground_impact(&sliding_cube(0.5, Vec3::new(0.0, -0.4, 0.0)), &g).is_none());
}

/// A cube that ends with its bottom 30 cm below the ground went 30 cm
/// past it. If the thing it hit moved down 40 cm over the rest of the
/// step, the cube is 10 cm *above* where that surface went.
#[test]
fn depth_past_measures_from_the_surface_where_it_ends() {
    let end = cube(Vec3::new(0.0, 0.2, 0.0)).core();
    let hit = fixed_hit(impact(0.0, Vec3::Y, Vec3::ZERO));
    assert!(close(depth_past(&hit, &end), 0.3, 1e-12));
    let moving = Hit {
        other_motion: Vec3::new(0.0, -0.4, 0.0),
        ..hit
    };
    assert!(close(depth_past(&moving, &end), -0.1, 1e-12));
}

/// A cube that fell 40 cm this step, through a floor it reached a
/// quarter of the way down, is rewound to that moment (10 cm lower than
/// it started) and loses its downward speed, but keeps its sideways
/// slide, like a perfectly inelastic landing.
#[test]
fn put_back_rewinds_to_the_impact_and_removes_speed_into_the_surface() {
    let s = sliding_cube(0.6, Vec3::new(0.0, -0.4, 0.0));
    let mut b = cube(Vec3::new(0.0, 0.2, 0.0));
    b.linear_velocity = Vec3::new(1.0, -5.0, 0.0);
    let hit = fixed_hit(impact(0.25, Vec3::Y, Vec3::ZERO));
    assert!(put_back(&mut b, &hit, &s));
    assert!(close(b.position.y, 0.5, 1e-12));
    assert_eq!(b.linear_velocity, Vec3::new(1.0, 0.0, 0.0));
}

/// Landing on something itself falling at 2 m/s, a body at 5 m/s keeps
/// the 2 m/s: only the speed *relative* to the surface is removed.
#[test]
fn put_back_removes_only_relative_speed() {
    let s = sliding_cube(0.6, Vec3::new(0.0, -0.4, 0.0));
    let mut b = cube(Vec3::new(0.0, 0.2, 0.0));
    b.linear_velocity = Vec3::new(0.0, -5.0, 0.0);
    let hit = Hit {
        other_velocity: Vec3::new(0.0, -2.0, 0.0),
        ..fixed_hit(impact(0.25, Vec3::Y, Vec3::ZERO))
    };
    assert!(put_back(&mut b, &hit, &s));
    assert!(close(b.linear_velocity.y, -2.0, 1e-12));
}

/// Sinking less than the slop (the soft contact spring lets a resting
/// load settle a few micrometres) is not tunnelling: the body is left
/// alone.
#[test]
fn put_back_ignores_sinking_within_slop() {
    let s = sliding_cube(0.5, Vec3::new(0.0, -0.5 * CCD_SLOP, 0.0));
    let mut b = cube(Vec3::new(0.0, 0.5 - 0.5 * CCD_SLOP, 0.0));
    b.linear_velocity = Vec3::new(0.0, -1.0, 0.0);
    let before = b.clone();
    let hit = fixed_hit(impact(0.0, Vec3::Y, Vec3::ZERO));
    assert!(!put_back(&mut b, &hit, &s));
    assert_eq!(b.position, before.position);
    assert_eq!(b.linear_velocity, before.linear_velocity);
}

// ---- step_bounds, earliest hits ---------------------------------------------

/// A unit cube that moved from y = 1 down to y = 0 swept the box from
/// y = −0.5 (its bottom now) to y = 1.5 (its top at the start).
#[test]
fn step_bounds_cover_start_and_end() {
    let b = cube(Vec3::ZERO);
    let boxes = step_bounds(&[b], &[Vec3::new(0.0, 1.0, 0.0)]);
    assert!(close(boxes[0].min.y, -0.5, 1e-12));
    assert!(close(boxes[0].max.y, 1.5, 1e-12));
}

/// The box a sliding cube's sweep reaches: from 0.5 m above its start
/// centre down to 0.5 m below its end centre, and no wider (it does not
/// turn).
#[test]
fn sweep_bounds_cover_the_whole_move() {
    let b = sweep_bounds(&sliding_cube(3.0, Vec3::new(0.0, -4.0, 0.0)));
    assert!(close(b.max.y, 3.5, 1e-12));
    assert!(close(b.min.y, -1.5, 1e-12));
    assert!(close(b.max.x, 0.5, 1e-12));
}

/// A cube that started with its bottom 2.5 m above a still slab and
/// fell 4 m this step hit the slab 2.5 ÷ 4 = 0.625 of the way through.
#[test]
fn earliest_body_hit_finds_a_still_body() {
    let starts = [Vec3::new(0.0, 3.0, 0.0), Vec3::new(0.0, -0.5, 0.0)];
    let bodies = [cube(Vec3::new(0.0, -1.0, 0.0)), slab()];
    let s = sliding_cube(3.0, Vec3::new(0.0, -4.0, 0.0));
    let boxes = step_bounds(&bodies, &starts);
    let h = earliest_body_hit(0, &s, &bodies, &starts, &boxes, &sweep_bounds(&s)).unwrap();
    assert!(close(h.t, 0.625, TOI_TOLERANCE));
    assert!(close(h.normal.y, 1.0, 1e-9));
}

/// If the slab rose 1 m while the cube fell 4, they closed 5 m: the
/// 2.5 m gap is gone halfway through, and the hit remembers the slab's
/// own motion so the depth is measured from where the slab went.
#[test]
fn earliest_body_hit_uses_relative_motion() {
    let starts = [Vec3::new(0.0, 3.0, 0.0), Vec3::new(0.0, -0.5, 0.0)];
    let mut moved = slab();
    moved.position = Vec3::new(0.0, 0.5, 0.0);
    let bodies = [cube(Vec3::new(0.0, -1.0, 0.0)), moved];
    let s = sliding_cube(3.0, Vec3::new(0.0, -4.0, 0.0));
    let boxes = step_bounds(&bodies, &starts);
    let h = earliest_body_hit(0, &s, &bodies, &starts, &boxes, &sweep_bounds(&s)).unwrap();
    assert!(close(h.t, 0.5, TOI_TOLERANCE));
    assert_eq!(h.other_motion, Vec3::new(0.0, 1.0, 0.0));
}

/// A cube resting on the slab at the start, and still on top of it at
/// the end, is the contacts' business, not a hit; and a body never hits
/// itself.
#[test]
fn earliest_body_hit_skips_touching_bodies_and_itself() {
    let starts = [Vec3::new(0.0, 0.5, 0.0), Vec3::new(0.0, -0.5, 0.0)];
    let bodies = [cube(Vec3::new(0.0, 0.4999, 0.0)), slab()];
    let s = sliding_cube(0.5, Vec3::new(0.0, -0.0001, 0.0));
    let boxes = step_bounds(&bodies, &starts);
    assert!(earliest_body_hit(0, &s, &bodies, &starts, &boxes, &sweep_bounds(&s)).is_none());
}

/// A key resting on paper that ends the step under it (a fast spin
/// swung it through, out of sight of the contacts) is a hit at the very
/// start of the step, along the normal it was touching with.
#[test]
fn earliest_body_hit_catches_a_touching_key_that_went_through() {
    let starts = [Vec3::new(0.0, -0.0002, 0.0), Vec3::new(0.0, 0.0015, 0.0)];
    let bodies = [paper(), key(-0.002)];
    let s = Sweep::of(&bodies[1], starts[1], Quat::IDENTITY);
    let boxes = step_bounds(&bodies, &starts);
    let h = earliest_body_hit(1, &s, &bodies, &starts, &boxes, &sweep_bounds(&s)).unwrap();
    assert_eq!(h.t, 0.0);
    assert!(close(h.normal.y, 1.0, 1e-9));
}

/// A cube whose bottom starts 1.5 m above a triangle-mesh floor and
/// falls 3 m hits the floor's triangles halfway through the step.
#[test]
fn earliest_static_hit_finds_the_floor() {
    let floor = StaticBody::new(MeshCollider::new(TriMesh::plane(4.0, 4.0)).unwrap());
    let s = sliding_cube(2.0, Vec3::new(0.0, -3.0, 0.0));
    let h = earliest_static_hit(&s, &[floor], &sweep_bounds(&s)).unwrap();
    assert!(close(h.t, 0.5, TOI_TOLERANCE));
    assert!(close(h.normal.y, 1.0, 1e-9));
}

/// A cube already resting on the mesh floor is not a hit.
#[test]
fn earliest_static_hit_skips_a_resting_body() {
    let floor = StaticBody::new(MeshCollider::new(TriMesh::plane(4.0, 4.0)).unwrap());
    let s = sliding_cube(0.5, Vec3::new(0.0, -0.3, 0.0));
    assert!(earliest_static_hit(&s, &[floor], &sweep_bounds(&s)).is_none());
}

// ---- StepStart and catch_tunnelling -----------------------------------------

/// Only bodies that need continuous collision are recorded for the
/// sweep: a flagged key, not a resting box.
#[test]
fn step_start_records_only_bodies_that_need_ccd() {
    let mut k = key(1.0);
    k.ccd = true;
    let start = StepStart::record(&[cube(Vec3::new(5.0, 0.5, 0.0)), k], DT);
    assert_eq!(start.count(), 1);
}

/// The safety net: a key recorded 5 cm above paper whose step carried
/// it 5 cm *below* is caught, put back on top of the paper, and loses its
/// downward speed.
#[test]
fn catch_tunnelling_puts_a_key_back_on_the_paper() {
    let mut k = key(0.05);
    k.ccd = true;
    k.linear_velocity = Vec3::new(0.0, -6.0, 0.0);
    let mut bodies = vec![paper(), k];
    let start = StepStart::record(&bodies, DT);
    bodies[1].position.y = -0.05;
    let caught = catch_tunnelling(&mut bodies, &[], None, &start);
    assert_eq!(caught, 1);
    let bottom = bodies[1].position.y - 0.0015;
    assert!(
        close(bottom, 0.0, 2.0 * TOI_TOLERANCE),
        "bottom at {bottom}"
    );
    assert!(bodies[1].linear_velocity.y >= 0.0);
}

/// A step that ends above the paper is left exactly as it was.
#[test]
fn catch_tunnelling_leaves_a_clean_step_alone() {
    let mut k = key(0.05);
    k.ccd = true;
    let mut bodies = vec![paper(), k];
    let start = StepStart::record(&bodies, DT);
    bodies[1].position.y = 0.02;
    assert_eq!(catch_tunnelling(&mut bodies, &[], None, &start), 0);
    assert_eq!(bodies[1].position.y, 0.02);
}

// ---- thin shapes ------------------------------------------------------------

/// A shape's thinnest dimension: a key's 3 mm thickness, a coin's
/// 1.75 mm, a pin's 0.6 mm diameter.
#[test]
fn thinnest_is_the_smallest_full_extent() {
    assert!(close(key_shape().thinnest(), 0.003, 1e-12));
    assert!(close(coin_shape().thinnest(), 0.00175, 1e-12));
    assert!(close(pin_shape().thinnest(), 0.0006, 1e-12));
}

/// A unit cube's corners run from −0.5 to 0.5 along y, and from −1.5 to
/// 1.5 along the unnormalized diagonal (1, 1, 1). No corners, no extent.
#[test]
fn extent_along_gives_lowest_and_highest() {
    let pts = cube(Vec3::ZERO).core().points;
    assert_eq!(extent_along(&pts, Vec3::Y), (-0.5, 0.5));
    let (lo, hi) = extent_along(&pts, Vec3::new(1.0, 1.0, 1.0));
    assert!(close(lo, -1.5, 1e-12) && close(hi, 1.5, 1e-12));
    assert_eq!(
        extent_along(&[], Vec3::Y),
        (f64::INFINITY, f64::NEG_INFINITY)
    );
}

/// A thick box uses the usual 1 cm feature tolerance; a 0.4 mm sheet
/// only half its thickness, 0.2 mm, so its far face is never "touching".
/// A triangle has no far face and keeps the full tolerance.
#[test]
fn thin_tolerance_is_capped_at_half_thickness_for_solids() {
    assert_eq!(thin_tolerance(8, 1.0), FEATURE_TOLERANCE);
    assert!(close(thin_tolerance(8, 0.0004), 0.0002, 1e-15));
    assert_eq!(thin_tolerance(3, 0.0), FEATURE_TOLERANCE);
}

/// A 0.4 mm sheet lying on the ground touches it with its bottom face
/// only: every contact point has zero gap. With the old 1 cm tolerance
/// its top corners counted too, and contacts 0.4 mm above the ground
/// held it up from the wrong face.
#[test]
fn thin_sheet_on_the_ground_touches_with_its_bottom_only() {
    let m = collide_half_space(Vec3::Y, 0.0, &paper_on_ground().core(), 0.02).unwrap();
    assert!(!m.points.is_empty());
    for p in &m.points {
        assert!(p.separation.abs() < 1e-9, "point {:?}", p);
    }
}

/// A 0.4 mm plate whose top face is wider than its bottom (a bevelled
/// tile, 2 cm across underneath and 10 cm on top) lying on the ground.
/// Its wide top corners are the most spread out, so with the old 1 cm
/// tolerance they were picked as the contact points, 0.4 mm above the
/// ground. Only the bottom face may touch: every point has zero gap.
#[test]
fn bevelled_thin_plate_touches_the_ground_with_its_bottom() {
    let mut points = Vec::new();
    for (half, y) in [(0.01, 0.0), (0.05, 0.0004)] {
        for (sx, sz) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            points.push(Vec3::new(sx * half, y, sz * half));
        }
    }
    let plate = ConvexCore {
        points,
        radius: 0.0,
    };
    let m = collide_half_space(Vec3::Y, 0.0, &plate, 0.02).unwrap();
    for p in &m.points {
        assert!(p.separation.abs() < 1e-12, "point {:?}", p);
    }
}

fn paper_on_ground() -> RigidBody {
    let mut p = paper();
    p.position.y = 0.0002;
    p
}

/// A key resting on a 0.4 mm sheet touches its top face: every contact
/// point has zero gap. With the old 1 cm tolerance the sheet's bottom
/// corners counted as touching, the points measured 0.4 mm of overlap,
/// and the solver pushed the key down through the paper.
#[test]
fn key_on_thin_sheet_touches_the_top_face() {
    let m = collide(&paper().core(), &key(0.0015).core(), 0.02).unwrap();
    assert!(close(m.normal.y, 1.0, 1e-9));
    for p in &m.points {
        assert!(p.separation.abs() < 1e-9, "point {:?}", p);
    }
}

// ---- keeping a contact on its side --------------------------------------------

/// Measured along a chosen normal, a key pressed 0.3 mm into the paper
/// is 0.3 mm too low along +y, but 3.1 mm "too far through" along −y
/// (its top must pass the paper's bottom). The normal given is the one
/// used, however deep.
#[test]
fn collide_along_measures_along_the_given_normal() {
    let s = paper().core();
    let k = key(0.0012).core();
    let up = collide_along(&s, &k, Vec3::Y, 0.02).unwrap();
    assert_eq!(up.normal, Vec3::Y);
    assert!(up.points.iter().all(|p| close(p.separation, -0.0003, 1e-9)));
    let down = collide_along(&s, &k, -Vec3::Y, 0.02).unwrap();
    assert_eq!(down.normal, -Vec3::Y);
    assert!(down
        .points
        .iter()
        .all(|p| close(p.separation, -0.0031, 1e-9)));
}

/// A key 5 cm above the paper is outside a 2 cm margin along +y.
#[test]
fn collide_along_is_none_beyond_the_margin() {
    assert!(collide_along(&paper().core(), &key(0.0515).core(), Vec3::Y, 0.02).is_none());
}

/// With no memory of last step, or a memory pointing the same way, the
/// usual shortest-way-out contact is kept.
#[test]
fn collide_keeping_side_keeps_an_agreeing_contact() {
    let s = paper().core();
    let k = key(0.0012).core();
    let fresh = collide(&s, &k, 0.02).unwrap();
    assert_eq!(
        collide_keeping_side(&s, &k, (0, 1, 0), &[], 0.02),
        Some(fresh.clone())
    );
    let same = [cache_entry((0, 1, 0), fresh.normal)];
    assert_eq!(
        collide_keeping_side(&s, &k, (0, 1, 0), &same, 0.02),
        Some(fresh)
    );
}

/// If last step's contact for this pair pointed the other way, the old
/// side wins: the contact is measured along last step's normal, so a
/// key that started on one side of a sheet stays there.
#[test]
fn collide_keeping_side_keeps_last_steps_side() {
    let s = paper().core();
    let k = key(0.0012).core();
    let fresh = collide(&s, &k, 0.02).unwrap();
    let flipped = -fresh.normal;
    let last = [
        cache_entry((0, 0, 0), Vec3::Y),
        cache_entry((0, 1, 0), flipped),
        cache_entry((1, 2, 0), Vec3::Y),
    ];
    let m = collide_keeping_side(&s, &k, (0, 1, 0), &last, 0.02).unwrap();
    assert_eq!(m.normal, flipped);
}

/// Far apart, there is no contact whatever last step remembered.
#[test]
fn collide_keeping_side_is_none_when_apart() {
    let last = [cache_entry((0, 1, 0), -Vec3::Y)];
    assert!(
        collide_keeping_side(&paper().core(), &key(0.5).core(), (0, 1, 0), &last, 0.02).is_none()
    );
}

// ---- margins ----------------------------------------------------------------------

/// With continuous collision off every body gets the plain contact
/// margin; with it on, a key falling at 4.4 m/s also earns its 7.3 cm of
/// travel while a resting box earns nothing extra.
#[test]
fn contact_margins_add_sweep_only_for_fast_bodies() {
    let mut fast = key(1.0);
    fast.linear_velocity = Vec3::new(0.0, -4.4, 0.0);
    let bodies = [cube(Vec3::new(3.0, 0.5, 0.0)), fast];
    assert_eq!(contact_margins(&bodies, None), vec![CONTACT_MARGIN; 2]);
    let on = contact_margins(&bodies, Some(DT));
    assert_eq!(on[0], CONTACT_MARGIN);
    assert!(close(on[1], CONTACT_MARGIN + 4.4 * DT, 1e-12));
}

/// Two resting bodies look exactly one contact margin ahead, as before
/// continuous collision; a pair with a 5 cm sweep looks 5 cm further.
#[test]
fn pair_margin_counts_the_shared_margin_once() {
    assert!(close(
        pair_margin(CONTACT_MARGIN, CONTACT_MARGIN),
        CONTACT_MARGIN,
        1e-15
    ));
    assert!(close(
        pair_margin(CONTACT_MARGIN + 0.05, CONTACT_MARGIN),
        CONTACT_MARGIN + 0.05,
        1e-15
    ));
}
