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
use crate::hands::grip::{grip_rows, record_strain, solve_grips, GripImpulse};
use crate::hands::Hand;
use crate::impulse::{apply_restitution, prepare, solve, warm_start, Softness, SolverBody};
use crate::joints::{
    solve_joint, spring_pulling, warm_start_joint, Joint, JOINT_DAMPING_RATIO, JOINT_HERTZ,
};
use crate::pairs::find_contacts;
use crate::rigid::RigidBody;
use crate::sleep::{is_awake, update_sleep};

pub use crate::sleep::{SLEEP_ANGULAR, SLEEP_LINEAR};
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

/// Contact impulses remembered from the last step, for warm starting.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ContactCache {
    pub(crate) entries: Vec<CacheEntry>,
    /// What the last step did.
    pub stats: RigidStats,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CacheEntry {
    pub(crate) key: (u32, u32, u32),
    /// The contact normal (A toward B), so the next step can keep the
    /// contact on the side it started on.
    pub(crate) normal: Vec3,
    /// (contact point in body B's frame, normal impulse).
    pub(crate) points: Vec<(Vec3, f64)>,
    /// Patch friction impulse (world) and torsional friction impulse.
    pub(crate) friction: Vec3,
    pub(crate) twist: f64,
}

/// Key for "the infinite ground" in a contact key.
pub(crate) const GROUND_KEY: u32 = u32::MAX;
/// Flag marking a static collider index in a contact key.
pub(crate) const STATIC_FLAG: u32 = 1 << 31;

/// Wakes every sleeping body joined (through any chain of joints) to an
/// awake one: a door cannot sleep while the hand on its handle moves.
fn wake_joined(bodies: &mut [RigidBody], joints: &[Joint]) {
    let awake = |b: &RigidBody| !b.kinematic && !b.sleeping;
    loop {
        let mut changed = false;
        for j in joints {
            let Some(a) = j.a else { continue };
            if a >= bodies.len() || j.b >= bodies.len() {
                continue;
            }
            for (x, y) in [(a, j.b), (j.b, a)] {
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
    j.b < n && j.a.map_or(true, |a| a < n && a != j.b)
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
                bodies[i].still_time = 0.0;
            }
        }
    }
    joints
        .iter()
        .filter(|j| joint_valid(j, n))
        .filter_map(|j| j.a.map(|a| (a, j.b)))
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
    step_held_bodies(
        bodies,
        statics,
        ground,
        dt,
        settings,
        cache,
        joints,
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
    let n = bodies.len();
    let valid = |j: &Joint| joint_valid(j, n);
    let substeps = settings.substeps.max(1);
    let h = dt / substeps as f64;
    let grips = grip_rows(hands, bodies, h);
    wake_joined(bodies, joints);
    if !bodies.iter().any(is_awake) {
        // Everything is asleep (or a still kinematic body): nothing moves
        // and nothing touches, so the step costs one pass over the bodies.
        cache.entries.clear();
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

    // Solver view of every body, plus the fixed world at index n.
    let mut solver: Vec<SolverBody> = Vec::with_capacity(n + 1);
    for b in bodies.iter() {
        let moving = b.kinematic || !b.sleeping;
        solver.push(SolverBody {
            v: if moving {
                b.linear_velocity
            } else {
                Vec3::ZERO
            },
            w: if moving {
                b.angular_velocity
            } else {
                Vec3::ZERO
            },
            inv_mass: if b.sleeping { 0.0 } else { b.inv_mass },
            axes: [
                b.orientation.rotate(Vec3::X),
                b.orientation.rotate(Vec3::Y),
                b.orientation.rotate(Vec3::Z),
            ],
            inv_i: if b.sleeping {
                Vec3::ZERO
            } else {
                b.inv_inertia_body
            },
        });
    }
    solver.push(SolverBody::FIXED);

    for c in &mut constraints {
        prepare(c, bodies, &solver, cache);
    }

    let mut grip_impulses = alloc::vec![GripImpulse::default(); grips.len()];
    let soft = Softness::new(CONTACT_HERTZ.min(0.25 / h), CONTACT_DAMPING_RATIO, h);
    let joint_soft = Softness::new(JOINT_HERTZ.min(0.25 / h), JOINT_DAMPING_RATIO, h);
    for _ in 0..substeps {
        // Forces change velocities.
        for (b, s) in bodies.iter_mut().zip(solver.iter_mut()) {
            if b.kinematic || b.sleeping {
                continue;
            }
            s.v += b.force * (b.inv_mass * h);
            b.angular_velocity = s.w;
            s.w = b.integrate_angular_velocity(h);
        }
        for j in joints.iter_mut().filter(|j| valid(j)) {
            warm_start_joint(j, bodies, &mut solver);
        }
        for c in &constraints {
            warm_start(c, &mut solver);
        }
        grip_impulses.fill(GripImpulse::default());
        for _ in 0..settings.iterations.max(1) {
            // Hands first, joints second, contacts last: a door pushed
            // into a crate is held by its hinges before the crate pushes
            // back, and both win over the hand.
            solve_grips(&grips, bodies, &mut solver, &mut grip_impulses, h);
            for j in joints.iter_mut().filter(|j| valid(j)) {
                solve_joint(j, bodies, &mut solver, h, Some(&joint_soft));
            }
            for c in &mut constraints {
                solve(c, bodies, &mut solver, h, Some(&soft));
            }
        }
        // Move.
        for (b, s) in bodies.iter_mut().zip(&solver) {
            if b.sleeping && !b.kinematic {
                continue;
            }
            b.position += s.v * h;
            b.integrate_orientation(h, s.w);
        }
        for _ in 0..settings.iterations.max(1) {
            for j in joints.iter_mut().filter(|j| valid(j)) {
                solve_joint(j, bodies, &mut solver, h, None);
            }
            for c in &mut constraints {
                solve(c, bodies, &mut solver, h, None);
            }
        }
    }
    record_strain(hands, &grips, &grip_impulses, h);
    for c in &mut constraints {
        apply_restitution(c, &mut solver);
    }

    for (b, s) in bodies.iter_mut().zip(&solver) {
        if b.sleeping && !b.kinematic {
            continue;
        }
        b.linear_velocity = s.v;
        b.angular_velocity = s.w;
    }

    let caught = start
        .as_ref()
        .map_or(0, |s| catch_tunnelling(bodies, statics, ground, s));

    if settings.sleep {
        let links = joint_sleep_links(bodies, joints);
        update_sleep(bodies, &constraints, &links, dt);
    }

    // Remember impulses for the next step.
    let mut entries: Vec<CacheEntry> = constraints
        .iter()
        .map(|c| CacheEntry {
            key: c.key,
            normal: c.normal,
            points: c.points.iter().map(|p| (p.local_b, p.lambda_n)).collect(),
            friction: c.t1 * c.patch.lambda.0 + c.t2 * c.patch.lambda.1,
            twist: c.patch.lambda_twist,
        })
        .collect();
    entries.sort_by_key(|e| e.key);
    cache.entries = entries;
    cache.stats = RigidStats {
        awake: bodies
            .iter()
            .filter(|b| !b.kinematic && !b.sleeping)
            .count(),
        sleeping: bodies.iter().filter(|b| b.sleeping).count(),
        manifolds: constraints.len(),
        points: constraints.iter().map(|c| c.points.len()).sum(),
        swept: start.as_ref().map_or(0, StepStart::count),
        caught,
    };
}
