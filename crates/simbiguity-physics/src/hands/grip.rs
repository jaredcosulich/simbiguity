//! The solver's side of a hand: each held body's grip as a soft
//! constraint row, solved alongside joints and contacts
//! ([`crate::solver::step_held_bodies`]).

use alloc::vec::Vec;

use simbiguity_math::float::sqrt;
use simbiguity_math::{Quat, Vec3};

use super::{Grip, Hand};
use crate::impulse::SolverBody;
use crate::joint_rows::solve3;
use crate::rigid::RigidBody;

/// One held body's grip, ready for a sub-step of length `h`.
///
/// The grip is a *soft constraint* (Catto, *Soft Constraints*, GDC 2011):
/// a spring `k` and damper `c` become, for a step `h`, the error
/// reduction `β = h·k / (c + h·k)` and the softness
/// `γ = 1 / (h·(c + h·k))`. Each solve finds the impulse `λ` with
/// `J·v + (β/h)·C + γ·λ = 0`, which is exactly an implicit spring: still,
/// it holds `λ = −h·k·C`, so a weight `m·g` hangs at `C = −m·g / k`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct GripRow {
    hand: usize,
    body: usize,
    target: Vec3,
    local_point: Vec3,
    lin: Soft,
    ang: Option<(Quat, Soft)>,
    max_force: f64,
    max_torque: f64,
}

/// A spring and damper turned into the two numbers a sub-step solve
/// needs: how much of the error to correct per second (`β/h`) and how
/// soft the row is (`γ`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Soft {
    beta_over_h: f64,
    gamma: f64,
}

impl Soft {
    /// A spring of stiffness `k` holding `mass`, damped at `zeta` of
    /// critical (`c = 2·ζ·√(k·m)`), for a sub-step of `h` seconds.
    fn new(k: f64, zeta: f64, mass: f64, h: f64) -> Soft {
        let c = 2.0 * zeta * sqrt(k * mass);
        let denom = c + h * k;
        Soft {
            beta_over_h: k / denom,
            gamma: 1.0 / (h * denom),
        }
    }
}

/// The grips to solve this step: one per hand holding a body that exists,
/// is not kinematic, and is awake (a held body is woken every step). A
/// grip on a body that no longer exists is dropped.
pub(crate) fn grip_rows(hands: &mut [Hand], bodies: &mut [RigidBody], h: f64) -> Vec<GripRow> {
    let mut rows = Vec::new();
    for (index, hand) in hands.iter_mut().enumerate() {
        let Some(g) = hand.grip else { continue };
        let Some(b) = bodies.get_mut(g.body.index()) else {
            hand.grip = None;
            continue;
        };
        if b.kinematic {
            continue;
        }
        // A held body never falls asleep in the hand.
        b.wake();
        rows.push(grip_row(index, hand, g, b, h));
        hand.strain = 0.0;
    }
    rows
}

/// Hand number `index`'s grip `g` on `body`, as a row for a sub-step `h`.
/// The twist part exists only for a firm grip (`g.holds_turn`).
fn grip_row(index: usize, hand: &Hand, g: Grip, body: &RigidBody, h: f64) -> GripRow {
    let s = hand.settings;
    let ang = g.holds_turn.then(|| {
        let moment = twist_moment(body.inv_inertia_body);
        (
            hand.turn * g.relative,
            Soft::new(s.twist_stiffness, s.damping_ratio, moment, h),
        )
    });
    GripRow {
        hand: index,
        body: g.body.index(),
        target: hand.target,
        local_point: g.local_point,
        lin: Soft::new(s.stiffness, s.damping_ratio, body.mass, h),
        ang,
        max_force: s.max_force,
        max_torque: s.max_torque,
    }
}

/// The moment of inertia the twist damper is tuned for: the body's
/// heaviest axis (smallest inverse moment). Damping as if every axis were
/// that heavy over-damps the lighter ones, so a held body never wobbles.
/// A body with no turning inertia gets 1 kg·m².
fn twist_moment(inv_inertia_body: Vec3) -> f64 {
    let inv = inv_inertia_body;
    let heaviest = inv.x.min(inv.y).min(inv.z);
    if heaviest > 0.0 {
        1.0 / heaviest
    } else {
        1.0
    }
}

/// Accumulated impulses of one grip within a sub-step.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct GripImpulse {
    pub(crate) linear: Vec3,
    pub(crate) angular: Vec3,
}

/// One solver sweep over every grip: each row's impulse is accumulated
/// in the matching entry of `acc`, so the strength limit applies to the
/// grip's total over the sub-step, not to each sweep.
pub(crate) fn solve_grips(
    rows: &[GripRow],
    bodies: &[RigidBody],
    solver: &mut [SolverBody],
    acc: &mut [GripImpulse],
    h: f64,
) {
    for (row, a) in rows.iter().zip(acc.iter_mut()) {
        solve_grip(row, bodies, solver, a, h);
    }
}

/// Solves one grip once: the impulse that moves the held point toward
/// the hand as the spring says, capped by the hand's strength
/// (`|λ| ≤ F_max·h`), and the same for the twist.
fn solve_grip(
    row: &GripRow,
    bodies: &[RigidBody],
    solver: &mut [SolverBody],
    acc: &mut GripImpulse,
    h: f64,
) {
    let body = &bodies[row.body];
    if solver[row.body].inv_mass == 0.0 {
        return;
    }
    solve_grip_linear(row, body, &mut solver[row.body], &mut acc.linear, h);
    if let Some((goal, soft)) = row.ang {
        let max = row.max_torque * h;
        let error = orientation_error(goal, body.orientation);
        solve_grip_angular(error, soft, max, &mut solver[row.body], &mut acc.angular);
    }
}

/// The pull: the impulse that brings the held point's velocity toward
/// what the spring asks, with the running total `acc` kept within
/// `max_force · h` so a hand never pulls harder than it can.
fn solve_grip_linear(row: &GripRow, body: &RigidBody, s: &mut SolverBody, acc: &mut Vec3, h: f64) {
    let r = body.orientation.rotate(row.local_point);
    let c = body.position + r - row.target;
    let v = s.v + s.w.cross(r);
    let gamma = row.lin.gamma;
    let sb = *s;
    // K·x = x/m + (I⁻¹(r × x)) × r, plus γ on the diagonal.
    let col = |e: Vec3| e * (sb.inv_mass + gamma) + sb.inv_inertia(r.cross(e)).cross(r);
    let rhs = -(v + c * row.lin.beta_over_h + *acc * gamma);
    if let Some(d) = solve3([col(Vec3::X), col(Vec3::Y), col(Vec3::Z)], rhs) {
        let total = (*acc + d).clamp_length(row.max_force * h);
        let d = total - *acc;
        *acc = total;
        s.v += d * sb.inv_mass;
        s.w += sb.inv_inertia(r.cross(d));
    }
}

/// The twist: the angular impulse that turns the body toward its goal by
/// `error` (a rotation vector), the running total `acc` kept within
/// `max` (the wrist's torque times the sub-step).
fn solve_grip_angular(error: Vec3, soft: Soft, max: f64, s: &mut SolverBody, acc: &mut Vec3) {
    let sb = *s;
    let c = -error;
    let col = |x: Vec3| sb.inv_inertia(x) + x * soft.gamma;
    let rhs = -(sb.w + c * soft.beta_over_h + *acc * soft.gamma);
    if let Some(d) = solve3([col(Vec3::X), col(Vec3::Y), col(Vec3::Z)], rhs) {
        let total = (*acc + d).clamp_length(max);
        let d = total - *acc;
        *acc = total;
        s.w += sb.inv_inertia(d);
    }
}

/// The rotation still to make from `current` to `goal`, as a vector:
/// along the turning axis, about the angle long (exactly `2·sin(θ/2)`).
/// It always takes the short way round, since `q` and `−q` are the same
/// turn.
fn orientation_error(goal: Quat, current: Quat) -> Vec3 {
    let mut e = goal * current.conjugate();
    if e.w < 0.0 {
        e = Quat::new(-e.w, -e.x, -e.y, -e.z);
    }
    e.xyz() * 2.0
}

/// Records how hard each grip pulled in the last sub-step, as a fraction
/// of its hand's strength.
pub(crate) fn record_strain(hands: &mut [Hand], rows: &[GripRow], acc: &[GripImpulse], h: f64) {
    for (row, a) in rows.iter().zip(acc) {
        if let Some(hand) = hands.get_mut(row.hand) {
            hand.strain = a.linear.length() / (hand.settings.max_force * h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hands::HandSettings;

    /// A free 1 kg body, unturned, as the solver sees it.
    fn free_body(mass: f64) -> SolverBody {
        SolverBody {
            v: Vec3::ZERO,
            w: Vec3::ZERO,
            inv_mass: 1.0 / mass,
            axes: [Vec3::X, Vec3::Y, Vec3::Z],
            inv_i: Vec3::new(1.0, 1.0, 1.0),
        }
    }

    fn hand_holding(body: usize, holds_turn: bool) -> Hand {
        let mut h = Hand::new(HandSettings::ONE_HAND, Vec3::ZERO).expect("valid hand");
        h.grip = Some(Grip {
            body: crate::id::BodyId(body),
            local_point: Vec3::ZERO,
            relative: Quat::IDENTITY,
            holds_turn,
        });
        h.strain = 0.7;
        h
    }

    /// With no damper (ζ = 0) the soft constraint is a pure spring: for
    /// k = 2000 N/m and h = 0.01 s, β/h = k/(h·k) = 100 per second and
    /// γ = 1/(h²·k) = 5. Worked by hand from Catto's formulas.
    #[test]
    fn soft_without_damping_is_a_pure_spring() {
        let s = Soft::new(2000.0, 0.0, 1.0, 0.01);
        assert!((s.beta_over_h - 100.0).abs() < 1e-9);
        assert!((s.gamma - 5.0).abs() < 1e-9);
    }

    /// Critical damping of k = 100 N/m on 1 kg gives c = 2·√100 = 20; with
    /// h = 0.1 s the denominator is c + h·k = 30, so β/h = 100/30 and
    /// γ = 1/(0.1·30) = 1/3.
    #[test]
    fn soft_with_critical_damping_matches_hand_worked_numbers() {
        let s = Soft::new(100.0, 1.0, 1.0, 0.1);
        assert!((s.beta_over_h - 100.0 / 30.0).abs() < 1e-12);
        assert!((s.gamma - 1.0 / 3.0).abs() < 1e-12);
    }

    /// The twist damper is tuned for the heaviest axis: inverse moments
    /// (1, 0.5, 0.25) mean the heaviest axis has I = 4 kg·m².
    #[test]
    fn twist_moment_picks_the_heaviest_axis() {
        assert_eq!(twist_moment(Vec3::new(1.0, 0.5, 0.25)), 4.0);
        assert_eq!(twist_moment(Vec3::new(0.1, 2.0, 3.0)), 10.0);
    }

    /// A body with no turning inertia (all inverse moments zero) cannot
    /// divide by zero: the damper falls back to 1 kg·m².
    #[test]
    fn twist_moment_falls_back_to_one_without_inertia() {
        assert_eq!(twist_moment(Vec3::ZERO), 1.0);
    }

    /// Turning 0.1 rad about z from rest leaves an error along z of
    /// 2·sin(0.05) ≈ 0.09996: about the angle, along the axis.
    #[test]
    fn orientation_error_points_along_the_turn_axis() {
        let goal = Quat::from_axis_angle(Vec3::Z, 0.1);
        let e = orientation_error(goal, Quat::IDENTITY);
        assert!(e.x.abs() < 1e-15 && e.y.abs() < 1e-15);
        assert!((e.z - 2.0 * 0.05f64.sin()).abs() < 1e-12);
    }

    /// A goal 350° round is reached the short way, 10° backwards: the
    /// error must point along −z, not +z.
    #[test]
    fn orientation_error_takes_the_short_way_round() {
        let goal = Quat::from_axis_angle(Vec3::Z, 350f64.to_radians());
        let e = orientation_error(goal, Quat::IDENTITY);
        assert!((e.z + 2.0 * 5f64.to_radians().sin()).abs() < 1e-12);
    }

    /// Already at the goal, nothing is left to turn.
    #[test]
    fn orientation_error_is_zero_at_the_goal() {
        let q = Quat::from_axis_angle(Vec3::new(0.0, 0.6, 0.8), 1.2);
        assert!(orientation_error(q, q).length() < 1e-12);
    }

    /// Every hand holding a real, movable body gets a row, the body is
    /// woken, and last step's strain is cleared ready to be measured again.
    #[test]
    fn grip_rows_wakes_held_bodies_and_resets_strain() {
        let mut bodies = alloc::vec![
            RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::ZERO).expect("valid box")
        ];
        bodies[0].sleeping = true;
        let mut hands = alloc::vec![hand_holding(0, true)];
        let rows = grip_rows(&mut hands, &mut bodies, 0.01);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].ang.is_some());
        assert!(!bodies[0].sleeping);
        assert_eq!(hands[0].strain, 0.0);
    }

    /// A point-only grip (a hand on a door handle) has no twist row, so
    /// the joint alone decides how the body turns.
    #[test]
    fn grip_rows_point_only_grip_has_no_twist() {
        let mut bodies = alloc::vec![
            RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::ZERO).expect("valid box")
        ];
        let mut hands = alloc::vec![hand_holding(0, false)];
        let rows = grip_rows(&mut hands, &mut bodies, 0.01);
        assert!(rows[0].ang.is_none());
    }

    /// A grip on a body that has gone (index past the end) is dropped, an
    /// empty hand is skipped, and a kinematic body is never pulled.
    #[test]
    fn grip_rows_skips_empty_missing_and_kinematic() {
        let kinematic = RigidBody::new_kinematic(
            crate::rigid::Shape::Box {
                half_extents: Vec3::new(0.1, 0.1, 0.1),
            },
            Vec3::ZERO,
        )
        .expect("valid kinematic");
        let mut bodies = alloc::vec![kinematic];
        let empty = Hand::new(HandSettings::ONE_HAND, Vec3::ZERO).expect("valid hand");
        let mut hands = alloc::vec![empty, hand_holding(5, true), hand_holding(0, true)];
        let rows = grip_rows(&mut hands, &mut bodies, 0.01);
        assert!(rows.is_empty());
        assert!(hands[1].grip.is_none(), "grip on a missing body is dropped");
        assert!(
            hands[2].grip.is_some(),
            "a kinematic hold is kept, just not solved"
        );
    }

    /// A 1 kg body 1 m below a stiff hand would be yanked far harder than
    /// a 100 N hand can pull: the accumulated impulse stops at exactly
    /// F_max·h = 100 × 0.01 = 1 N·s.
    #[test]
    fn solve_grip_linear_never_pulls_harder_than_the_hand() {
        let body = RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::new(0.0, -1.0, 0.0))
            .expect("valid box");
        let mut hands = alloc::vec![hand_holding(0, false)];
        let mut bodies = alloc::vec![body];
        let rows = grip_rows(&mut hands, &mut bodies, 0.01);
        let mut s = free_body(1.0);
        let mut acc = Vec3::ZERO;
        for _ in 0..10 {
            solve_grip_linear(&rows[0], &bodies[0], &mut s, &mut acc, 0.01);
        }
        assert!((acc.length() - 1.0).abs() < 1e-9);
        assert!(acc.y > 0.0, "the pull is upward, toward the hand");
        assert!((s.v.y - 1.0).abs() < 1e-9, "Δv = impulse / mass");
    }

    /// The twist is capped the same way: whatever the error, the total
    /// angular impulse never exceeds the limit given.
    #[test]
    fn solve_grip_angular_is_capped_by_the_wrist() {
        let soft = Soft::new(1.0e6, 1.0, 1.0, 0.01);
        let mut s = free_body(1.0);
        let mut acc = Vec3::ZERO;
        for _ in 0..10 {
            solve_grip_angular(Vec3::new(0.0, 0.0, 1.0), soft, 0.1, &mut s, &mut acc);
        }
        assert!((acc.length() - 0.1).abs() < 1e-9);
        assert!(acc.z > 0.0, "turns toward the goal");
    }

    /// A body the solver treats as fixed (inverse mass 0, e.g. asleep)
    /// is left alone: no impulse, no velocity change.
    #[test]
    fn solve_grip_leaves_a_fixed_body_alone() {
        let body = RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::new(0.0, -1.0, 0.0))
            .expect("valid box");
        let mut hands = alloc::vec![hand_holding(0, true)];
        let mut bodies = alloc::vec![body];
        let rows = grip_rows(&mut hands, &mut bodies, 0.01);
        let mut solver = alloc::vec![SolverBody::FIXED];
        let mut acc = GripImpulse::default();
        solve_grip(&rows[0], &bodies, &mut solver, &mut acc, 0.01);
        assert_eq!(acc, GripImpulse::default());
        assert_eq!(solver[0].v, Vec3::ZERO);
    }

    /// Repeated sweeps accumulate into one total per grip, and the cap
    /// holds on that total: ten sweeps on a 1 m error still give exactly
    /// F_max·h = 1 N·s, and a second grip gets its own entry.
    #[test]
    fn solve_grips_accumulates_each_grip_under_its_cap() {
        let far = RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::new(0.0, -1.0, 0.0))
            .expect("valid box");
        let near = RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::new(0.0, -0.001, 0.0))
            .expect("valid box");
        let mut hands = alloc::vec![hand_holding(0, false), hand_holding(1, false)];
        let mut bodies = alloc::vec![far, near];
        let rows = grip_rows(&mut hands, &mut bodies, 0.01);
        let mut solver = alloc::vec![free_body(1.0), free_body(1.0)];
        let mut acc = alloc::vec![GripImpulse::default(); 2];
        for _ in 0..10 {
            solve_grips(&rows, &bodies, &mut solver, &mut acc, 0.01);
        }
        assert!((acc[0].linear.length() - 1.0).abs() < 1e-9);
        assert!(
            acc[1].linear.length() < 1.0,
            "a 1 mm error needs less than full strength"
        );
        assert!(acc[1].linear.length() > 0.0);
    }

    /// Strain is the pull as a fraction of strength: 0.5 N·s in a 0.01 s
    /// sub-step is 50 N, half of a 100 N hand.
    #[test]
    fn record_strain_is_the_fraction_of_strength_used() {
        let body =
            RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::ZERO).expect("valid box");
        let mut hands = alloc::vec![hand_holding(0, false)];
        let mut bodies = alloc::vec![body];
        let rows = grip_rows(&mut hands, &mut bodies, 0.01);
        let acc = [GripImpulse {
            linear: Vec3::new(0.0, 0.3, 0.4),
            angular: Vec3::ZERO,
        }];
        record_strain(&mut hands, &rows, &acc, 0.01);
        assert!((hands[0].strain - 0.5).abs() < 1e-12);
    }
}
