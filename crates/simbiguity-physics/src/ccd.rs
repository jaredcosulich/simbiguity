//! Continuous collision: keeping small, fast things from passing through
//! thin ones.
//!
//! A physics step looks at the world only at the start and end of each
//! step. A key that falls one metre hits the floor at √(2gh) ≈ 4.4 m/s,
//! which at 60 steps a second is 7.4 cm per step. That is about 185
//! times the thickness of a 0.4 mm sheet of newspaper, so the key can be
//! above the paper at one step and below it at the next. The contacts
//! never saw it touch. This is called **tunnelling**.
//!
//! simbiguity stops it in two layers:
//!
//! 1. **Speculative contacts** ([`sweep_margin`]). A body that needs care
//!    looks for contacts as far ahead as it can travel this step, not just
//!    the usual 2 cm margin. A contact found with a positive gap only
//!    stops the two shapes closing that gap faster than one step can
//!    close it, so the key slows to exactly touch the paper instead of
//!    leaping past it. It is cheap and handles almost every case.
//! 2. **Conservative advancement** ([`sweep_impact`]). After the step,
//!    each such body's motion is swept from where it started to where it
//!    ended, turning as well as moving ([`Sweep`]). The distance between
//!    two convex shapes is a safe step size: no point can close it faster
//!    than the body's approach plus how far its turning swings any corner
//!    ([`Sweep::spin_reach`]). So the sweep moves forward by gap ÷ that
//!    bound until the gap is under a twentieth of a millimetre: the moment
//!    of impact. If the body ended more than [`CCD_SLOP`] past that
//!    surface, the speculative contacts missed it (a spinning key whose
//!    tip swung through, say). It is rewound to its pose at impact and its
//!    velocity into the surface is removed. A body that was already
//!    touching something is left to the contacts, unless it ended right
//!    through it.
//!
//! Which bodies get this? Any body with [`RigidBody::ccd`] set (keys,
//! coins and pins), and any body that would move more than its own
//! thinnest dimension in one step ([`needs_ccd`]). Everything else pays
//! nothing. Both layers use only fixed-order arithmetic, so the same
//! inputs give bit-identical results.

use alloc::vec::Vec;

use simbiguity_geometry::Aabb;
use simbiguity_math::float::acos;
use simbiguity_math::{Quat, Vec3};

use crate::constraints::Ground;
use crate::contacts::{extent_along, tangent_basis, ConvexCore};
use crate::gjk::{proximity, Proximity};
use crate::rigid::RigidBody;
use crate::surface::StaticBody;

/// Gap (metres) at which a sweep counts as touching: a twentieth of a
/// millimetre, an eighth of the thinnest sheet the tests use.
pub const TOI_TOLERANCE: f64 = 5e-5;

/// How far (metres) a body may carry on into a surface after the moment
/// of impact before the sweep steps in. The soft contact spring lets a
/// resting load sink a few micrometres; anything past half a millimetre
/// is tunnelling.
pub const CCD_SLOP: f64 = 5e-4;

/// Most conservative-advancement iterations in one sweep. A spinning key
/// grazing a sheet a millimetre up for half a step needs dozens: each
/// advance is only gap ÷ (approach + spin). A sweep that runs out reports
/// contact at the time it reached, which is safe: advancement never
/// passes the true moment of impact.
pub const MAX_ITERATIONS: usize = 256;

/// How far (metres) any point of `b` can move in `dt` seconds at its
/// current speed and spin: |v|·dt plus the fastest corner's spin speed
/// |ω × p|·dt. Only the core's corners count: the rounding around them
/// is a ball that looks the same however it turns, so a pin spinning
/// about its own length adds nothing.
pub fn travel(b: &RigidBody, dt: f64) -> f64 {
    let w = b.orientation.conjugate().rotate(b.angular_velocity);
    let (local, _) = b.shape.local_core();
    let spin = local
        .iter()
        .map(|p| w.cross(*p).length())
        .fold(0.0, f64::max);
    (b.linear_velocity.length() + spin) * dt
}

/// Whether `b` needs continuous collision this step: it is flagged
/// [`RigidBody::ccd`] or it would travel further than its own thinnest
/// dimension in `dt` seconds. A sleeping or kinematic body never does
/// (the program moves kinematic ones and owns their path).
pub fn needs_ccd(b: &RigidBody, dt: f64) -> bool {
    if b.kinematic || b.sleeping {
        return false;
    }
    b.ccd || travel(b, dt) > b.shape.thinnest()
}

/// The extra contact margin (metres) a body earns this step: how far it
/// can travel if it needs continuous collision, else nothing.
pub fn sweep_margin(b: &RigidBody, dt: f64) -> f64 {
    if needs_ccd(b, dt) {
        travel(b, dt)
    } else {
        0.0
    }
}

/// When the moving shape `a` first touches the still shape `b`.
///
/// `a` moves in a straight line by `motion` (metres) over the step; the
/// answer is the fraction of the step at impact, 0 to 1, and the unit
/// normal at that moment pointing from `b` toward `a`. `None` if they
/// never come within [`TOI_TOLERANCE`].
///
/// **Conservative advancement.** For two convex shapes moving apart in a
/// straight line, the gap only shrinks as fast as the motion's component
/// along the line between their nearest points. So at gap `g` and
/// closing speed `c` (per whole step), advancing by `g / c` can never
/// overshoot the impact. Repeat until the gap is within tolerance. If
/// the closing speed is zero or negative they are moving apart and never
/// meet (the gap of two convex shapes moving in a straight line can only
/// shrink, then grow).
pub fn time_of_impact(a: &ConvexCore, b: &ConvexCore, motion: Vec3) -> Option<(f64, Vec3)> {
    let sweep = Sweep {
        local: a.points.clone(),
        radius: a.radius,
        p0: Vec3::ZERO,
        d: motion,
        q0: Quat::IDENTITY,
        q1: Quat::IDENTITY,
    };
    sweep_impact(&sweep, b).map(|i| (i.t, i.normal))
}

/// One body's motion over a step: its core's corners in its own frame
/// (`local`, about its centre), moving from centre `p0` by `d` and turning
/// from orientation `q0` to `q1` at a steady rate.
#[derive(Debug, Clone, PartialEq)]
pub struct Sweep {
    /// The core's corners relative to the centre, in the body's frame.
    pub local: Vec<Vec3>,
    /// The core's rounding radius, metres.
    pub radius: f64,
    /// The centre at the start of the step.
    pub p0: Vec3,
    /// How far the centre moves over the step.
    pub d: Vec3,
    /// Orientation at the start of the step.
    pub q0: Quat,
    /// Orientation at the end of the step.
    pub q1: Quat,
}

impl Sweep {
    /// The motion of `b` over a step that started at centre `p0` and
    /// orientation `q0` and ended where `b` is now.
    pub fn of(b: &RigidBody, p0: Vec3, q0: Quat) -> Sweep {
        let (local, radius) = b.shape.local_core();
        Sweep {
            local,
            radius,
            p0,
            d: b.position - p0,
            q0,
            q1: b.orientation,
        }
    }

    /// The orientation a fraction `t` (0 to 1) through the step.
    pub fn orientation_at(&self, t: f64) -> Quat {
        self.q0.slerp(self.q1, t)
    }

    /// The core a fraction `t` (0 to 1) through the step, in world space.
    pub fn core_at(&self, t: f64) -> ConvexCore {
        let q = self.orientation_at(t);
        let c = self.p0 + self.d * t;
        ConvexCore {
            points: self.local.iter().map(|p| c + q.rotate(*p)).collect(),
            radius: self.radius,
        }
    }

    /// How far (metres), at most, the turning alone moves any point of
    /// the surface over the step.
    ///
    /// The step turns the body by an angle θ about one axis `u` (fixed
    /// in the body). A corner at `p` then moves along an arc of radius
    /// |p × u|, its distance from that axis, so at most θ·|p × u|. The
    /// rounding around each corner is a ball, which looks the same however
    /// it is turned, so it adds nothing: a pin spinning about its own
    /// length moves no surface at all, however fast it spins.
    pub fn spin_reach(&self) -> f64 {
        let turn = self.q0.conjugate() * self.q1;
        let Some(axis) = turn.xyz().normalize() else {
            return 0.0;
        };
        let reach = self
            .local
            .iter()
            .map(|p| p.cross(axis).length())
            .fold(0.0, f64::max);
        turn_angle(self.q0, self.q1) * reach
    }
}

/// The angle (radians, 0 to π) of the rotation that takes orientation
/// `a` to orientation `b`, the short way round.
pub fn turn_angle(a: Quat, b: Quat) -> f64 {
    let c = a.dot(b).abs().min(1.0);
    2.0 * acos(c)
}

/// The moment a sweep first touches something.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Impact {
    /// Fraction of the step at impact, 0 to 1.
    pub t: f64,
    /// Unit normal at impact, from the thing hit toward the moving body.
    pub normal: Vec3,
    /// The point touched on the thing hit, world space.
    pub point: Vec3,
}

/// When the moving `sweep` first touches the still shape `b`, if it does
/// within the step. Like [`time_of_impact`], but the body may also turn.
///
/// **Conservative advancement with a turn** (Mirtich, 1996). At gap `g`
/// along normal `n`, no point of the body can close the gap faster than
/// the centre's approach along `n` plus [`Sweep::spin_reach`]: an arc is
/// never longer than angle × radius. So advancing by `g` divided by that
/// bound can never step past the impact. A body that does not turn and is
/// moving apart never meets `b`.
pub fn sweep_impact(sweep: &Sweep, b: &ConvexCore) -> Option<Impact> {
    let spin = sweep.spin_reach();
    let mut t = 0.0;
    let mut last = None;
    for _ in 0..MAX_ITERATIONS {
        let a = sweep.core_at(t);
        let (gap, normal, point) = match proximity(&a.points, &b.points) {
            Proximity::Separated {
                distance,
                on_a,
                on_b,
            } => (
                distance - a.radius - b.radius,
                (on_a - on_b) * (1.0 / distance),
                on_b,
            ),
            // The cores themselves overlap: they touched at or before `t`.
            Proximity::Overlapping { normal, on_b, .. } => {
                return Some(Impact {
                    t,
                    normal: -normal,
                    point: on_b,
                })
            }
        };
        let here = Impact {
            t,
            normal,
            point: point + normal * b.radius,
        };
        if gap < TOI_TOLERANCE {
            return Some(here);
        }
        last = Some(here);
        let closing = (-sweep.d.dot(normal)).max(0.0) + spin;
        if closing <= 0.0 {
            return None;
        }
        t += gap / closing;
        if t > 1.0 {
            return None;
        }
    }
    last
}

/// `core` moved by `d`.
fn shifted(core: &ConvexCore, d: Vec3) -> ConvexCore {
    ConvexCore {
        points: core.points.iter().map(|p| *p + d).collect(),
        radius: core.radius,
    }
}

/// `bounds` stretched to cover a move by `d`.
fn swept(bounds: Aabb, d: Vec3) -> Aabb {
    bounds.union(Aabb {
        min: bounds.min + d,
        max: bounds.max + d,
    })
}

/// The earliest surface a body's sweep hits that it was not already
/// touching.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Hit {
    /// Fraction of the step at impact.
    pub(crate) t: f64,
    /// Unit normal at impact, from the surface toward the body.
    pub(crate) normal: Vec3,
    /// The hit thing's own displacement over the step, metres.
    pub(crate) other_motion: Vec3,
    /// The hit thing's velocity at the end of the step, m/s.
    pub(crate) other_velocity: Vec3,
    /// The point touched on the hit thing at impact, world space.
    pub(crate) point: Vec3,
}

/// `best`, or `hit` if it comes sooner (ties keep the first found, so the
/// order of the search, which is fixed, decides).
pub(crate) fn earlier(best: Option<Hit>, hit: Hit) -> Option<Hit> {
    match best {
        Some(h) if h.t <= hit.t => Some(h),
        _ => Some(hit),
    }
}

/// A hit on something that does not move.
pub(crate) fn fixed_hit(i: Impact) -> Hit {
    Hit {
        t: i.t,
        normal: i.normal,
        other_motion: Vec3::ZERO,
        other_velocity: Vec3::ZERO,
        point: i.point,
    }
}

/// Where each body was at the start of the step, for the sweep.
pub(crate) struct StepStart {
    /// Every body's centre at the start.
    positions: Vec<Vec3>,
    /// (body, its orientation at the start) for each body that needs the
    /// sweep.
    swept: Vec<(usize, Quat)>,
}

impl StepStart {
    /// Records the start of a `dt`-second step.
    pub(crate) fn record(bodies: &[RigidBody], dt: f64) -> StepStart {
        StepStart {
            positions: bodies.iter().map(|b| b.position).collect(),
            swept: bodies
                .iter()
                .enumerate()
                .filter(|(_, b)| needs_ccd(b, dt))
                .map(|(i, b)| (i, b.orientation))
                .collect(),
        }
    }

    /// How many bodies were swept this step.
    pub(crate) fn count(&self) -> usize {
        self.swept.len()
    }
}

/// The second layer: sweeps each recorded body from its start pose to its
/// end pose and puts back any that went more than [`CCD_SLOP`] past the
/// first surface it hit, or right through a body it was touching at the
/// start. Returns how many it caught.
///
/// The response is deliberately plain ([`put_back`]): the body is rewound
/// to its pose at impact and loses its velocity into the surface, as if
/// the impact were perfectly inelastic. The thing it hit is not pushed
/// back; this is a safety net, and the speculative contacts that do the
/// real work conserve momentum.
pub(crate) fn catch_tunnelling(
    bodies: &mut [RigidBody],
    statics: &[StaticBody],
    ground: Option<&Ground>,
    start: &StepStart,
) -> usize {
    if start.swept.is_empty() {
        return 0;
    }
    let boxes = step_bounds(bodies, &start.positions);
    let mut caught = 0;
    for &(i, q0) in &start.swept {
        let sweep = Sweep::of(&bodies[i], start.positions[i], q0);
        let reach = sweep_bounds(&sweep);
        let mut best = earliest_body_hit(i, &sweep, bodies, &start.positions, &boxes, &reach);
        if let Some(hit) = earliest_static_hit(&sweep, statics, &reach) {
            best = earlier(best, hit);
        }
        if let Some(hit) = ground.and_then(|g| ground_impact(&sweep, g)) {
            best = earlier(best, fixed_hit(hit));
        }
        if let Some(hit) = best {
            if put_back(&mut bodies[i], &hit, &sweep) {
                caught += 1;
            }
        }
    }
    caught
}

/// The box a sweep can reach over its step: its start box stretched by
/// the move, then grown by how far turning can carry any point.
pub(crate) fn sweep_bounds(sweep: &Sweep) -> Aabb {
    let core0 = sweep.core_at(0.0);
    let bounds0 = Aabb::around(core0.points.iter().copied()).expanded(core0.radius);
    swept(bounds0, sweep.d).expanded(sweep.spin_reach())
}

/// Each body's box over the whole step: its box now, stretched back to
/// where it was at the start (`starts`, each body's start centre).
/// Computed once and shared by every body's sweep.
pub(crate) fn step_bounds(bodies: &[RigidBody], starts: &[Vec3]) -> Vec<Aabb> {
    bodies
        .iter()
        .zip(starts)
        .map(|(b, p0)| swept(b.bounds(), *p0 - b.position))
        .collect()
}

/// Whether `a` and `b` already touch (within two [`TOI_TOLERANCE`]s). A
/// pair touching at the start of the step belongs to the contacts, not
/// the sweep: a key resting on paper is not "hitting" it every step.
pub(crate) fn already_touching(a: &ConvexCore, b: &ConvexCore) -> bool {
    touch(a, b).0 < 2.0 * TOI_TOLERANCE
}

/// Where `a` and `b` are nearest: the gap between their surfaces
/// (metres, negative when they overlap), the unit normal from `b` toward
/// `a`, and the nearest point on `b`'s surface.
pub(crate) fn touch(a: &ConvexCore, b: &ConvexCore) -> (f64, Vec3, Vec3) {
    match proximity(&a.points, &b.points) {
        Proximity::Separated {
            distance,
            on_a,
            on_b,
        } => {
            let n = (on_a - on_b) * (1.0 / distance);
            (distance - a.radius - b.radius, n, on_b + n * b.radius)
        }
        Proximity::Overlapping {
            normal,
            depth,
            on_b,
            ..
        } => (-depth - a.radius - b.radius, -normal, on_b),
    }
}

/// Whether a body whose centre is now at `centre`, and which started on
/// the `n` side of `other` (touching it), has gone right through it: its
/// centre is now past `other`'s middle along `n`, and still over
/// `other`'s footprint (inside its extent along both directions across
/// `n`).
///
/// This catches a key that was already resting on paper but spun so fast
/// that a corner swung through within one step, which the contacts,
/// fixed at the start of the step, cannot see. A key sliding off the
/// paper's edge is not caught: its centre is beyond the edge by the time
/// it drops below the paper.
pub(crate) fn passed_through(centre: Vec3, other: &ConvexCore, n: Vec3) -> bool {
    let (lo, hi) = extent_along(&other.points, n);
    if centre.dot(n) >= 0.5 * (lo + hi) {
        return false;
    }
    let (t1, t2) = tangent_basis(n);
    [t1, t2].iter().all(|&t| {
        let (lo, hi) = extent_along(&other.points, t);
        let c = centre.dot(t);
        c > lo && c < hi
    })
}

/// The earliest other body that body `i` hits during its `sweep`.
///
/// Each other body is taken as it was at the start (its centre in
/// `starts`) and moving by its own displacement, so the sweep uses the
/// motion *relative* to it. Bodies whose step box (`boxes`) misses the
/// swept box `reach` are skipped, as are ones already touching.
pub(crate) fn earliest_body_hit(
    i: usize,
    sweep: &Sweep,
    bodies: &[RigidBody],
    starts: &[Vec3],
    boxes: &[Aabb],
    reach: &Aabb,
) -> Option<Hit> {
    let core0 = sweep.core_at(0.0);
    let mut best = None;
    for (j, other) in bodies.iter().enumerate() {
        if j == i || !boxes[j].overlaps(reach) {
            continue;
        }
        let dj = other.position - starts[j];
        let end = other.core();
        let other0 = shifted(&end, -dj);
        let (gap0, n0, on0) = touch(&core0, &other0);
        if gap0 < 2.0 * TOI_TOLERANCE {
            // Touching at the start: the contacts own the pair, unless the
            // body spun right through within the step.
            if passed_through(sweep.p0 + sweep.d, &end, n0) {
                let hit = Hit {
                    t: 0.0,
                    normal: n0,
                    other_motion: dj,
                    other_velocity: other.linear_velocity,
                    point: on0,
                };
                best = earlier(best, hit);
            }
            continue;
        }
        let relative = Sweep {
            d: sweep.d - dj,
            ..sweep.clone()
        };
        if let Some(imp) = sweep_impact(&relative, &other0) {
            let hit = Hit {
                t: imp.t,
                normal: imp.normal,
                other_motion: dj,
                other_velocity: other.linear_velocity,
                point: imp.point + dj * imp.t,
            };
            best = earlier(best, hit);
        }
    }
    best
}

/// The earliest fixed triangle of the room (`statics`) that a body hits
/// during its `sweep` (which stays inside the box `reach`), ignoring ones
/// it already touches.
pub(crate) fn earliest_static_hit(
    sweep: &Sweep,
    statics: &[StaticBody],
    reach: &Aabb,
) -> Option<Hit> {
    let core0 = sweep.core_at(0.0);
    let mut best = None;
    for s in statics {
        if !s.collider.bounds().overlaps(reach) {
            continue;
        }
        for k in s.collider.bvh().triangles_near(reach) {
            let tri = ConvexCore {
                points: s.collider.mesh().triangle(k).to_vec(),
                radius: 0.0,
            };
            if already_touching(&core0, &tri) {
                continue;
            }
            if let Some(imp) = sweep_impact(sweep, &tri) {
                best = earlier(best, fixed_hit(imp));
            }
        }
    }
    best
}

/// The height (metres) of a core's lowest surface point above the
/// `ground`: negative when it is below.
fn height_above(core: &ConvexCore, ground: &Ground) -> f64 {
    extent_along(&core.points, Vec3::Y).0 - core.radius - ground.y
}

/// When a body's `sweep` first reaches the infinite `ground`, if it does
/// this step and was not already on it.
///
/// The same conservative advancement as [`sweep_impact`], but the gap is
/// simply the lowest point's height and the normal is always straight
/// up, so no shape search is needed.
pub(crate) fn ground_impact(sweep: &Sweep, ground: &Ground) -> Option<Impact> {
    if height_above(&sweep.core_at(0.0), ground) < 2.0 * TOI_TOLERANCE {
        return None;
    }
    let closing = (-sweep.d.y).max(0.0) + sweep.spin_reach();
    if closing <= 0.0 {
        return None;
    }
    let at = |t: f64| {
        let c = sweep.p0 + sweep.d * t;
        Impact {
            t,
            normal: Vec3::Y,
            point: Vec3::new(c.x, ground.y, c.z),
        }
    };
    let mut t = 0.0;
    for _ in 0..MAX_ITERATIONS {
        let gap = height_above(&sweep.core_at(t), ground);
        if gap < TOI_TOLERANCE {
            return Some(at(t));
        }
        t += gap / closing;
        if t > 1.0 {
            return None;
        }
    }
    // Out of iterations while still closing in: safe to stop here.
    Some(at(t))
}

/// How far (metres) the body whose core is now `end` went past the
/// surface of `hit`: the depth of its deepest point below the surface's
/// plane at impact (carried along by the hit thing's own motion over the
/// rest of the step). Zero or negative means it stayed on its side.
pub(crate) fn depth_past(hit: &Hit, end: &ConvexCore) -> f64 {
    let plane = hit.point + hit.other_motion * (1.0 - hit.t);
    let lowest = extent_along(&end.points, hit.normal).0 - end.radius;
    plane.dot(hit.normal) - lowest
}

/// Puts body `b` back at the moment of `hit` if, by the end of its
/// `sweep`, it went more than [`CCD_SLOP`] past the surface it hit;
/// returns whether it did.
///
/// It is rewound to its pose at impact (where it was and how it was
/// turned), and loses its velocity into the surface relative to the
/// thing hit, as if the impact were perfectly inelastic. Rewinding, not
/// just lifting, matters for a spinning key: lifting would leave it
/// turned edge-on through the paper.
pub(crate) fn put_back(b: &mut RigidBody, hit: &Hit, sweep: &Sweep) -> bool {
    if depth_past(hit, &b.core()) <= CCD_SLOP {
        return false;
    }
    b.position = sweep.p0 + sweep.d * hit.t;
    b.orientation = sweep.orientation_at(hit.t);
    let vn = (b.linear_velocity - hit.other_velocity).dot(hit.normal);
    if vn < 0.0 {
        b.linear_velocity -= hit.normal * vn;
    }
    true
}
