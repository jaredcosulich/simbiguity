//! The rigid-body contact solver: bodies that land on, slide over, stack
//! on and knock into each other and the room.
//!
//! ## One step
//!
//! 1. **Broad phase.** A bounding box per body goes into a bounding-volume
//!    hierarchy ([`simbiguity_geometry::Bvh`]); only bodies whose boxes
//!    overlap are looked at closely. The room's triangles already sit in
//!    each [`MeshCollider`]'s own tree.
//! 2. **Narrow phase.** Each close pair gets a contact manifold
//!    ([`crate::contacts`]): a normal and up to four points.
//! 3. **Sequential impulses** (Catto, *Iterative Dynamics with Temporal
//!    Coherence*, GDC 2005). Each contact point is a rule: "the bodies may
//!    not approach here" and "they may not slide here, unless friction
//!    runs out". Each rule in turn gets the impulse that makes it true
//!    right now; fixing one upsets its neighbours a little, so the sweep is
//!    repeated. Impulses only ever *push* (never pull), and friction is
//!    capped by Coulomb's law, `|f| ≤ μ·N`, so a sliding box slides and a
//!    resting box stays put.
//! 4. **Sub-steps** (Catto, *Solver2D*, 2024). The step is cut into
//!    [`RigidSettings::substeps`] shorter ones. Each applies the forces
//!    (`v += F/m · h`), solves the contacts, moves the bodies, and solves
//!    again without the push-apart term ("relax"), so the push-apart never
//!    leaves bodies flying. Contacts are found once per step; within it
//!    each point's gap is updated from how far its two bodies have moved.
//! 5. **Soft contacts.** Overlap is pushed apart like a stiff, heavily
//!    damped spring ([`CONTACT_HERTZ`]) rather than all at once, which is
//!    what lets a tall stack stand still instead of jittering.
//! 6. **Warm starting.** Last step's impulses at the same contact are
//!    applied first: a stack that needed those impulses a moment ago needs
//!    almost the same ones now.
//! 7. **Bounce.** Where the bodies were closing faster than
//!    [`RESTITUTION_THRESHOLD`], they are made to separate at `e` times
//!    that speed (Newton's law of restitution).
//! 8. **Sleep.** A group of touching bodies that has been still for
//!    [`TIME_TO_SLEEP`] seconds stops being simulated until something
//!    touches it, so a room full of resting objects costs nothing.
//!
//! Every loop runs in a fixed order, so the same inputs always give the
//! same bit-for-bit result.

use alloc::vec::Vec;

use simbiguity_math::Vec3;

use crate::ccd::{catch_tunnelling, StepStart};
use crate::constraints::Ground;
#[cfg(target_arch = "wasm32")]
use crate::hands::grip::solve_grips;
use crate::hands::grip::{grip_rows, record_strain, GripImpulse};
use crate::hands::Hand;
use crate::impulse::{apply_restitution, prepare, Softness, SolverBody};
#[cfg(target_arch = "wasm32")]
use crate::impulse::{solve, update_stick_slip, warm_start};
#[cfg(target_arch = "wasm32")]
use crate::joints::{solve_joint, warm_start_joint};
use crate::joints::{spring_pulling, Joint, JOINT_DAMPING_RATIO, JOINT_HERTZ};
use crate::mechanism_rows::coupling_links;
#[cfg(target_arch = "wasm32")]
use crate::mechanism_rows::{solve_couplings, warm_start_couplings};
use crate::mechanisms::Coupling;
use crate::pairs::find_contacts;
use crate::rigid::RigidBody;
use crate::rope::Rope;
#[cfg(target_arch = "wasm32")]
use crate::rope::{check_breaking_ropes, solve_ropes, warm_start_ropes};
use crate::sleep::{is_awake, update_sleep};
use crate::solver_cache::record_impacts_and_cache;
#[cfg(not(target_arch = "wasm32"))]
use crate::solver_substeps::run_substeps;
use crate::world_joints::rope_links;

pub use crate::impulse::SLIP_SPEED_THRESHOLD;
pub use crate::sleep::{SLEEP_ANGULAR, SLEEP_LINEAR};
pub(crate) use crate::solver_cache::{CacheEntry, GROUND_KEY, STATIC_FLAG};
pub use crate::solver_cache::{ContactCache, ImpactContact};
pub use crate::surface::{pair_friction, surface_of, StaticBody, SurfaceFriction};

#[cfg(doc)]
use crate::{mesh_collider::MeshCollider, rigid::TIME_TO_SLEEP};

/// Surfaces this close (metres) already count as touching: the solver
/// stops them closing the gap faster than one step can close it. Catches
/// fast objects a step before they would overlap.
pub const CONTACT_MARGIN: f64 = 0.02;

/// Closing speeds below this (m/s) do not bounce: a box resting on a
/// floor is "colliding" every step at g·Δt, and bouncing that would make
/// it buzz.
pub const RESTITUTION_THRESHOLD: f64 = 0.25;

/// Stiffness of the push that removes overlap, as the natural frequency
/// (Hz) of the spring it acts like. Capped at a quarter of the sub-step
/// rate so the spring is always resolved by the steps (180 Hz at the
/// default 12 sub-steps of a 1/60 s step). A resting load sags by about
/// g/ω² (ω = 2π·hertz), under 8 µm per contact at 180 Hz: stiff enough
/// that a stack of ten boxes settles by less than a millimetre.
pub const CONTACT_HERTZ: f64 = 240.0;

/// Damping of that spring as a ratio of critical: far above 1, so it
/// pushes apart without ever bouncing.
pub const CONTACT_DAMPING_RATIO: f64 = 10.0;

/// The fastest (m/s) overlap is ever pushed apart.
pub const MAX_PUSH_SPEED: f64 = 3.0;

/// How a step is solved.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RigidSettings {
    /// Sub-steps per step: more makes tall stacks stiffer and fast
    /// collisions more exact.
    pub substeps: usize,
    /// Contact sweeps per sub-step (each followed by its relax sweep).
    pub iterations: usize,
    /// Let still groups of bodies fall asleep.
    pub sleep: bool,
    /// Continuous collision for small, fast bodies (see [`crate::ccd`]).
    /// On by default; turn it off only to watch a key fall through paper.
    pub continuous: bool,
}

impl Default for RigidSettings {
    fn default() -> Self {
        RigidSettings {
            substeps: 12,
            iterations: 2,
            sleep: true,
            continuous: true,
        }
    }
}

/// What the last step did, for readouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RigidStats {
    /// Bodies simulated this step.
    pub awake: usize,
    /// Bodies asleep after the step.
    pub sleeping: usize,
    /// Contact manifolds solved.
    pub manifolds: usize,
    /// Contact points solved.
    pub points: usize,
    /// Bodies given continuous collision (they were flagged, or would
    /// have outrun their own thickness).
    pub swept: usize,
    /// Bodies the time-of-impact sweep caught going through something
    /// the speculative contacts missed, and put back.
    pub caught: usize,
}

/// Wakes every sleeping body joined (through any chain of joints or
/// couplings) to an awake one: a door cannot sleep while the hand on its
/// handle moves, nor a gear while its driver turns.
fn wake_joined(bodies: &mut [RigidBody], joints: &[Joint], coupled: &[(usize, usize)]) {
    let awake = |b: &RigidBody| !b.kinematic && !b.sleeping;
    let pairs: Vec<(usize, usize)> = joints
        .iter()
        .filter_map(|j| j.a.map(|a| (a.index(), j.b.index())))
        .chain(coupled.iter().copied())
        .collect();
    loop {
        let mut changed = false;
        for &(a, b) in &pairs {
            if a >= bodies.len() || b >= bodies.len() {
                continue;
            }
            for (x, y) in [(a, b), (b, a)] {
                if awake(&bodies[x]) && bodies[y].sleeping && !bodies[y].kinematic {
                    bodies[y].wake();
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
}

/// Whether a joint names bodies that exist (and two different ones). A
/// joint that does not is skipped, not trusted.
fn joint_valid(j: &Joint, n: usize) -> bool {
    j.b.index() < n && j.a.map_or(true, |a| a.index() < n && a != j.b)
}

/// Prepares the joints for the sleep check: a spring still pulling keeps
/// its bodies awake (a door closer must finish closing the door, however
/// slowly it creeps), and the returned body pairs fall asleep only
/// together, like bodies in contact.
fn joint_sleep_links(bodies: &mut [RigidBody], joints: &[Joint]) -> Vec<(usize, usize)> {
    let n = bodies.len();
    for j in joints.iter().filter(|j| joint_valid(j, n)) {
        if spring_pulling(j, bodies) {
            for i in core::iter::once(j.b).chain(j.a) {
                bodies[i.index()].still_time = 0.0;
            }
        }
    }
    joints
        .iter()
        .filter(|j| joint_valid(j, n))
        .filter_map(|j| j.a.map(|a| (a.index(), j.b.index())))
        .collect()
}

/// Advances `bodies` by `dt` seconds against `statics`, the optional
/// infinite `ground`, each other and the `joints` between them. Each
/// body's `force` and `torque` must already hold this step's loads
/// (gravity included).
pub fn step_bodies(
    bodies: &mut [RigidBody],
    statics: &[StaticBody],
    ground: Option<&Ground>,
    dt: f64,
    settings: &RigidSettings,
    cache: &mut ContactCache,
    joints: &mut [Joint],
) {
    step_mechanisms(
        bodies,
        statics,
        ground,
        dt,
        settings,
        cache,
        joints,
        &mut [],
        &mut [],
    );
}

/// [`step_bodies`] with `hands` holding some of the bodies: each grip is
/// solved first in every sweep, then the joints, then the contacts, so a
/// hand can never push a held pin through a wall or a door past its
/// stop.
#[allow(clippy::too_many_arguments)]
pub fn step_held_bodies(
    bodies: &mut [RigidBody],
    statics: &[StaticBody],
    ground: Option<&Ground>,
    dt: f64,
    settings: &RigidSettings,
    cache: &mut ContactCache,
    joints: &mut [Joint],
    hands: &mut [Hand],
) {
    step_mechanisms(
        bodies,
        statics,
        ground,
        dt,
        settings,
        cache,
        joints,
        hands,
        &mut [],
    );
}

/// The solver's view of every body, plus the fixed world at index `n`.
/// A sleeping body is frozen (no speed, infinite mass) so pushes from its
/// awake neighbours cannot move it; a kinematic one keeps its speed but,
/// like the world, cannot be pushed.
fn solver_bodies(bodies: &[RigidBody]) -> Vec<SolverBody> {
    let mut solver: Vec<SolverBody> = Vec::with_capacity(bodies.len() + 1);
    for b in bodies {
        let moving = b.kinematic || !b.sleeping;
        let speed = |v: Vec3| if moving { v } else { Vec3::ZERO };
        let axes = if b.sleeping {
            [Vec3::X, Vec3::Y, Vec3::Z]
        } else {
            let q = b.orientation;
            [
                crate::vec_inline::quat_rotate(q, Vec3::X),
                crate::vec_inline::quat_rotate(q, Vec3::Y),
                crate::vec_inline::quat_rotate(q, Vec3::Z),
            ]
        };
        solver.push(SolverBody {
            v: speed(b.linear_velocity),
            w: speed(b.angular_velocity),
            inv_mass: if b.sleeping { 0.0 } else { b.inv_mass },
            axes,
            inv_i: if b.sleeping {
                Vec3::ZERO
            } else {
                b.inv_inertia_body
            },
        });
    }
    solver.push(SolverBody::FIXED);
    solver
}

/// The whole rigid step: [`step_held_bodies`] (hands holding bodies),
/// with `couplings` (gears, ratchets, cams, locks and escapements; see
/// [`crate::mechanisms`]) tying the joints together. In every sweep the
/// grips go first, then the joints, then the couplings, then contacts.
/// [`crate::World::step`] calls this.
#[allow(clippy::too_many_arguments)]
pub fn step_mechanisms(
    bodies: &mut [RigidBody],
    statics: &[StaticBody],
    ground: Option<&Ground>,
    dt: f64,
    settings: &RigidSettings,
    cache: &mut ContactCache,
    joints: &mut [Joint],
    hands: &mut [Hand],
    couplings: &mut [Coupling],
) {
    step_with_ropes(
        bodies,
        statics,
        ground,
        dt,
        settings,
        cache,
        joints,
        hands,
        couplings,
        &mut [],
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn step_with_ropes(
    bodies: &mut [RigidBody],
    statics: &[StaticBody],
    ground: Option<&Ground>,
    dt: f64,
    settings: &RigidSettings,
    cache: &mut ContactCache,
    joints: &mut [Joint],
    hands: &mut [Hand],
    couplings: &mut [Coupling],
    ropes: &mut [Rope],
) {
    let n = bodies.len();
    let valid = |j: &Joint| joint_valid(j, n);
    let substeps = settings.substeps.max(1);
    let h = dt / substeps as f64;
    let grips = grip_rows(hands, bodies, h);
    let mut coupled = coupling_links(couplings, joints);
    coupled.extend(rope_links(ropes, n));
    wake_joined(bodies, joints, &coupled);
    if !bodies.iter().any(is_awake) {
        // Everything is asleep (or a still kinematic body): nothing moves
        // and nothing touches, so the step costs one pass over the bodies.
        cache.entries.clear();
        cache.last_impacts.clear();
        cache.stats = RigidStats {
            sleeping: bodies.iter().filter(|b| b.sleeping).count(),
            ..RigidStats::default()
        };
        return;
    }
    let continuous = settings.continuous;
    let start = continuous.then(|| StepStart::record(bodies, dt));
    let mut constraints = find_contacts(
        bodies,
        statics,
        ground,
        continuous.then_some(dt),
        &cache.entries,
    );
    let mut solver = solver_bodies(bodies);
    for c in &mut constraints {
        prepare(c, bodies, &solver, cache);
    }

    let mut grip_impulses = alloc::vec![GripImpulse::default(); grips.len()];
    let soft = Softness::new(CONTACT_HERTZ.min(0.25 / h), CONTACT_DAMPING_RATIO, h);
    let joint_soft = Softness::new(JOINT_HERTZ.min(0.25 / h), JOINT_DAMPING_RATIO, h);
    let iters = settings.iterations.max(1);
    #[cfg(not(target_arch = "wasm32"))]
    run_substeps(
        bodies,
        &mut solver,
        &mut constraints,
        joints,
        &grips,
        &mut grip_impulses,
        couplings,
        ropes,
        substeps,
        iters,
        h,
        &soft,
        &joint_soft,
        valid,
    );
    #[cfg(target_arch = "wasm32")]
    {
        let inv_h = 1.0 / h;
        for _ in 0..substeps {
            for (b, s) in bodies.iter().zip(&mut solver) {
                if !b.kinematic && !b.sleeping {
                    s.v += b.force * (b.inv_mass * h);
                    s.w += s.inv_inertia(b.torque) * h;
                }
            }
            for j in joints.iter_mut().filter(|j| valid(j)) {
                warm_start_joint(j, bodies, &mut solver);
            }
            warm_start_couplings(couplings, joints, bodies, &mut solver);
            warm_start_ropes(ropes, bodies, joints, &mut solver);
            for c in &constraints {
                warm_start(c, &mut solver);
            }
            grip_impulses.fill(GripImpulse::default());
            for iter in 0..iters {
                solve_grips(&grips, bodies, &mut solver, &mut grip_impulses, h);
                for j in joints.iter_mut().filter(|j| valid(j)) {
                    solve_joint(j, bodies, &mut solver, h, Some(&joint_soft));
                }
                solve_couplings(couplings, joints, bodies, &mut solver, h, Some(&joint_soft));
                solve_ropes(ropes, bodies, joints, &mut solver, h, Some(&joint_soft));
                for c in &mut constraints {
                    solve(c, bodies, &mut solver, inv_h, Some(&soft), iter == 0);
                }
            }
            check_breaking_ropes(ropes, bodies, joints, &mut solver);
            for (b, s) in bodies.iter_mut().zip(&mut solver) {
                if !b.sleeping || b.kinematic {
                    b.position += s.v * h;
                    b.angular_velocity = s.w;
                    b.step_gyroscopic(h);
                    s.w = b.angular_velocity;
                }
            }
            for iter in 0..iters {
                for j in joints.iter_mut().filter(|j| valid(j)) {
                    solve_joint(j, bodies, &mut solver, h, None);
                }
                solve_couplings(couplings, joints, bodies, &mut solver, h, None);
                solve_ropes(ropes, bodies, joints, &mut solver, h, None);
                for c in &mut constraints {
                    solve(c, bodies, &mut solver, inv_h, None, iter == 0);
                }
            }
            for c in &mut constraints {
                update_stick_slip(c, &solver);
            }
        }
    }
    record_strain(hands, &grips, &grip_impulses, h);
    for c in &mut constraints {
        apply_restitution(c, &mut solver);
    }
    for (b, s) in bodies.iter_mut().zip(&solver) {
        if !b.sleeping || b.kinematic {
            (b.linear_velocity, b.angular_velocity) = (s.v, s.w);
        }
    }
    let caught = start
        .as_ref()
        .map_or(0, |s| catch_tunnelling(bodies, statics, ground, s));
    if settings.sleep {
        let mut links = joint_sleep_links(bodies, joints);
        links.extend(coupled.iter().filter(|&&(a, b)| a < n && b < n));
        update_sleep(bodies, &constraints, &links, dt);
    }
    record_impacts_and_cache(
        bodies,
        &constraints,
        start.as_ref().map_or(0, StepStart::count),
        caught,
        dt,
        cache,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2 kg ball moving at 3 m/s: awake, so the solver sees its speed
    /// and its inverse mass ½, and the fixed world is appended last.
    fn ball() -> RigidBody {
        let mut b = RigidBody::new_sphere(2.0, 0.1, Vec3::ZERO).unwrap();
        b.linear_velocity = Vec3::new(3.0, 0.0, 0.0);
        b
    }

    /// An awake body keeps its speed and mass in the solver, and the world
    /// sits after it at index n with no mass to push.
    #[test]
    fn an_awake_body_keeps_its_speed_and_mass() {
        let s = solver_bodies(&[ball()]);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].v, Vec3::new(3.0, 0.0, 0.0));
        assert!((s[0].inv_mass - 0.5).abs() < 1e-15);
        assert_eq!(s[1].inv_mass, 0.0);
    }

    /// A sleeping body is frozen in the solver: no speed and no inverse
    /// mass, so an awake neighbour's push cannot move it.
    #[test]
    fn a_sleeping_body_is_frozen() {
        let mut b = ball();
        b.sleeping = true;
        let s = solver_bodies(&[b]);
        assert_eq!(s[0].v, Vec3::ZERO);
        assert_eq!(s[0].inv_mass, 0.0);
        assert_eq!(s[0].inv_i, Vec3::ZERO);
    }

    /// A kinematic body (moved by script, like a lift) keeps its speed so
    /// what it carries moves with it.
    #[test]
    fn a_kinematic_body_keeps_its_speed() {
        let mut b = ball();
        b.kinematic = true;
        b.sleeping = true;
        assert_eq!(solver_bodies(&[b])[0].v, Vec3::new(3.0, 0.0, 0.0));
    }

    /// `step_mechanisms` solves couplings with the joints: a 2:1 gear pair
    /// with its driver spun at 1 rad/s leaves the follower turning 2 rad/s
    /// the other way after one step, with no world around them.
    #[test]
    fn step_mechanisms_turns_a_follower_with_its_driver() {
        let half = Vec3::new(0.02, 0.02, 0.005);
        let mut bodies = alloc::vec![
            RigidBody::new_box(0.05, half, Vec3::ZERO).unwrap(),
            RigidBody::new_box(0.05, half, Vec3::new(0.2, 0.0, 0.0)).unwrap(),
        ];
        bodies[0].angular_velocity = Vec3::new(0.0, 0.0, 1.0);
        let mut joints = alloc::vec![
            Joint::hinge(&bodies, None, crate::id::BodyId(0), Vec3::ZERO, Vec3::Z).unwrap(),
            Joint::hinge(
                &bodies,
                None,
                crate::id::BodyId(1),
                Vec3::new(0.2, 0.0, 0.0),
                Vec3::Z
            )
            .unwrap(),
        ];
        let mut couplings =
            alloc::vec![
                Coupling::gear_pair(crate::id::JointId(0), crate::id::JointId(1), 2, 1).unwrap()
            ];
        let settings = RigidSettings::default();
        let mut cache = ContactCache::default();
        step_mechanisms(
            &mut bodies,
            &[],
            None,
            1.0 / 60.0,
            &settings,
            &mut cache,
            &mut joints,
            &mut [],
            &mut couplings,
        );
        let (wd, wf) = (bodies[0].angular_velocity.z, bodies[1].angular_velocity.z);
        assert!((wf + 2.0 * wd).abs() < 1e-3, "driver {wd}, follower {wf}");
        assert!(wd > 0.1, "driver {wd}");
    }
}
