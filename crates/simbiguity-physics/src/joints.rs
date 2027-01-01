//! Joints: doors that swing, drawers that slide, lamps that hang.
//!
//! A door is not an animation. It is a heavy slab held to its frame by
//! hinges, and everything it does (swinging when pushed, stopping against
//! its stop, closing on its closer, refusing to move when locked) comes
//! from that hold. A **joint** is such a hold between two rigid bodies (or
//! between a body and the fixed world): a rule about how they may move
//! relative to each other.
//!
//! | Joint                | Keeps together                        | Free to         | Example            |
//! |----------------------|---------------------------------------|-----------------|--------------------|
//! | [`JointKind::Hinge`] | one point, and one axis direction     | turn about it   | door, lid, lever   |
//! | [`JointKind::Slider`]| orientation, and one line             | slide along it  | drawer, sash window|
//! | [`JointKind::Ball`]  | one point                             | turn any way    | hanging lamp       |
//! | [`JointKind::Fixed`] | everything                            | nothing         | welded parts       |
//!
//! ## How a joint is solved
//!
//! Joints are solved by the same *sequential impulses* as contacts
//! ([`crate::solver`]): each rule, in turn, gets the impulse that makes the
//! bodies' velocities obey it right now. "The hinge pin stays where it is"
//! becomes "the two bodies' material at the pin moves with the same
//! velocity"; the impulse that achieves that is found by solving a small
//! 3×3 system (the *effective mass* at the pin). A drift that does build up
//! is pulled back by a stiff, heavily damped spring ([`JOINT_HERTZ`]), just
//! as contact overlap is.
//!
//! A hinge or slider has one free coordinate: an angle (radians) or a
//! travel (metres), zero where the joint was made ([`Joint::coordinate`]).
//! Three optional extras act on it:
//!
//! - a **limit** ([`JointLimit`]): one-sided rules "not below `lower`" and
//!   "not above `upper`". A door stop is a limit; so is a lock.
//! - a **spring** ([`JointSpring`]): a torque `−k·(θ − rest) − c·θ̇` (or
//!   force, for a slider). A door closer is a spring with a damper. It is
//!   solved *implicitly* (the spring force at the end of the sub-step, not
//!   the start), so even a very stiff closer cannot blow up.
//! - a **motor** ([`JointMotor`]): drives the coordinate at a set speed,
//!   with at most a set torque (or force). Clockwork.
//!
//! ## Locks are limits
//!
//! A locked door is a hinge whose limit has closed to a single angle
//! ([`Joint::lock_at`]). Solving the puzzle opens the limit again
//! ([`Joint::set_limit`]). The world, not a script, holds the door shut: a
//! push on a locked door meets the same impulses as a push on a wall.

use simbiguity_math::float::atan2;
use simbiguity_math::{Quat, Vec3};

use crate::error::PhysicsError;
use crate::id::BodyId;
use crate::rigid::RigidBody;

pub(crate) use crate::joint_rows::{solve_joint, warm_start_joint};

/// Stiffness of the spring that pulls a drifting joint back together, as
/// a natural frequency (Hz). Capped, like [`crate::solver::CONTACT_HERTZ`],
/// at a quarter of the sub-step rate (180 Hz at the defaults), so a 20 kg
/// drawer sags under its own weight by about g/ω² ≈ 8 µm.
pub const JOINT_HERTZ: f64 = 240.0;

/// Damping of that spring as a ratio of critical: well above 1, so a
/// joint pulls back together without ringing.
pub const JOINT_DAMPING_RATIO: f64 = 5.0;

/// What a joint lets its two bodies do (see the table in [`crate::joints`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JointKind {
    /// Turn about one axis through one point: doors, lids, levers, a clock
    /// pendulum.
    Hinge,
    /// Slide along one axis without turning: drawers, sash windows.
    Slider,
    /// Turn any way about one point: a lamp hanging from its chain.
    Ball,
    /// Nothing: two parts welded into one.
    Fixed,
}

/// The range a hinge's angle (radians) or a slider's travel (metres) must
/// stay within. `lower == upper` locks the joint at that value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JointLimit {
    /// Smallest allowed value.
    pub lower: f64,
    /// Largest allowed value.
    pub upper: f64,
}

/// A spring and damper on a hinge's angle or a slider's travel: torque
/// (N·m) or force (N) `−stiffness·(x − rest) − damping·ẋ`.
///
/// For a door closer that shuts without slamming or bouncing, choose
/// *critical damping*: `damping = 2·√(stiffness · I)`, with `I` the door's
/// moment of inertia about its hinge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JointSpring {
    /// N·m/rad for a hinge, N/m for a slider.
    pub stiffness: f64,
    /// N·m·s/rad for a hinge, N·s/m for a slider.
    pub damping: f64,
    /// The angle (rad) or travel (m) the spring pulls towards.
    pub rest: f64,
}

/// A motor that turns a hinge at `speed` rad/s (or slides a slider at
/// `speed` m/s), pushing with at most `max_force` N·m (or N). Against a
/// load bigger than that, it stalls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JointMotor {
    /// Target speed, rad/s or m/s.
    pub speed: f64,
    /// Largest torque (N·m) or force (N) the motor can give.
    pub max_force: f64,
}

/// Impulses from the last sub-step, applied first next time (warm
/// starting, as for contacts).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct JointImpulses {
    /// At the pin (world, N·s).
    pub(crate) point: Vec3,
    /// Angular impulse holding the orientation (world, N·m·s).
    pub(crate) angular: Vec3,
    /// A slider's sideways impulse (world, N·s).
    pub(crate) perp: Vec3,
    pub(crate) lower: f64,
    pub(crate) upper: f64,
    pub(crate) motor: f64,
    pub(crate) spring: f64,
}

impl JointImpulses {
    const ZERO: JointImpulses = JointImpulses {
        point: Vec3::ZERO,
        angular: Vec3::ZERO,
        perp: Vec3::ZERO,
        lower: 0.0,
        upper: 0.0,
        motor: 0.0,
        spring: 0.0,
    };
}

/// A joint between body `a` (or the fixed world, when `a` is `None`) and
/// body `b`. Make one with [`Joint::hinge`], [`Joint::slider`],
/// [`Joint::ball`] or [`Joint::fixed`] and add it with
/// [`crate::World::add_joint`].
#[derive(Debug, Clone, PartialEq)]
pub struct Joint {
    /// What the joint lets the bodies do.
    pub kind: JointKind,
    /// The first body, or `None` for the fixed world (a door frame).
    pub a: Option<BodyId>,
    /// The second body (the door).
    pub b: BodyId,
    /// The pin, in `a`'s frame (world coordinates if `a` is `None`).
    pub anchor_a: Vec3,
    /// The same pin in `b`'s frame.
    pub anchor_b: Vec3,
    /// The hinge or slide axis (unit length), in `a`'s frame.
    pub axis_a: Vec3,
    /// `b`'s orientation relative to `a` when the joint was made
    /// (`q_a⁻¹·q_b`): the pose where the angle is zero.
    pub reference: Quat,
    /// Range of the free coordinate, if limited.
    pub limit: Option<JointLimit>,
    /// Spring on the free coordinate, if any.
    pub spring: Option<JointSpring>,
    /// Motor on the free coordinate, if any.
    pub motor: Option<JointMotor>,
    pub(crate) impulses: JointImpulses,
}

/// Where body `i` is and how it is turned; the world sits at the origin,
/// unturned.
pub(crate) fn pose(bodies: &[RigidBody], i: Option<BodyId>) -> (Vec3, Quat) {
    match i.and_then(|i| bodies.get(i.index())) {
        Some(b) => (b.position, b.orientation),
        None => (Vec3::ZERO, Quat::IDENTITY),
    }
}

impl Joint {
    fn new(
        kind: JointKind,
        bodies: &[RigidBody],
        a: Option<BodyId>,
        b: BodyId,
        anchor: Vec3,
        axis: Vec3,
    ) -> Result<Joint, PhysicsError> {
        let a_ok = a.map_or(true, |a| a.index() < bodies.len() && a != b);
        if b.index() >= bodies.len() || !a_ok {
            return Err(PhysicsError::IndexOutOfBounds);
        }
        if !anchor.is_finite() || !axis.is_finite() {
            return Err(PhysicsError::InvalidParameter);
        }
        let axis = axis.normalize().ok_or(PhysicsError::InvalidParameter)?;
        let (pa, qa) = pose(bodies, a);
        let body = &bodies[b.index()];
        Ok(Joint {
            kind,
            a,
            b,
            anchor_a: qa.conjugate().rotate(anchor - pa),
            anchor_b: body.to_local(anchor),
            axis_a: qa.conjugate().rotate(axis),
            reference: qa.conjugate() * body.orientation,
            limit: None,
            spring: None,
            motor: None,
            impulses: JointImpulses::ZERO,
        })
    }

    /// A hinge through world point `anchor` turning about world direction
    /// `axis`, with the bodies where they are now at angle zero. A door
    /// hangs on `Joint::hinge(&bodies, None, door, hinge_pin, Vec3::Y)`.
    pub fn hinge(
        bodies: &[RigidBody],
        a: Option<BodyId>,
        b: BodyId,
        anchor: Vec3,
        axis: Vec3,
    ) -> Result<Joint, PhysicsError> {
        Joint::new(JointKind::Hinge, bodies, a, b, anchor, axis)
    }

    /// A slider along world direction `axis`, measured at world point
    /// `anchor` (travel zero where the bodies are now). A drawer runs on
    /// `Joint::slider(&bodies, None, drawer, front, Vec3::Z)`.
    pub fn slider(
        bodies: &[RigidBody],
        a: Option<BodyId>,
        b: BodyId,
        anchor: Vec3,
        axis: Vec3,
    ) -> Result<Joint, PhysicsError> {
        Joint::new(JointKind::Slider, bodies, a, b, anchor, axis)
    }

    /// A ball-and-socket at world point `anchor`.
    pub fn ball(
        bodies: &[RigidBody],
        a: Option<BodyId>,
        b: BodyId,
        anchor: Vec3,
    ) -> Result<Joint, PhysicsError> {
        Joint::new(JointKind::Ball, bodies, a, b, anchor, Vec3::Y)
    }

    /// Welds `b` to `a` (or to the world) exactly as they are now.
    pub fn fixed(
        bodies: &[RigidBody],
        a: Option<BodyId>,
        b: BodyId,
    ) -> Result<Joint, PhysicsError> {
        let anchor = bodies
            .get(b.index())
            .map(|body| body.position)
            .ok_or(PhysicsError::IndexOutOfBounds)?;
        Joint::new(JointKind::Fixed, bodies, a, b, anchor, Vec3::Y)
    }

    /// The same joint limited to `lower ..= upper` (radians for a hinge,
    /// metres for a slider). A ball or fixed joint has no single coordinate
    /// to limit and ignores it.
    pub fn with_limit(mut self, lower: f64, upper: f64) -> Result<Joint, PhysicsError> {
        if !(lower.is_finite() && upper.is_finite() && lower <= upper) {
            return Err(PhysicsError::InvalidParameter);
        }
        self.set_limit(Some(JointLimit { lower, upper }));
        Ok(self)
    }

    /// The same joint with a spring and damper pulling it towards `rest`
    /// (see [`JointSpring`]).
    pub fn with_spring(
        mut self,
        stiffness: f64,
        damping: f64,
        rest: f64,
    ) -> Result<Joint, PhysicsError> {
        let ok = stiffness >= 0.0 && damping >= 0.0 && stiffness.is_finite();
        if !(ok && damping.is_finite() && rest.is_finite()) {
            return Err(PhysicsError::InvalidParameter);
        }
        self.spring = Some(JointSpring {
            stiffness,
            damping,
            rest,
        });
        Ok(self)
    }

    /// The same joint with a motor (see [`JointMotor`]).
    pub fn with_motor(mut self, speed: f64, max_force: f64) -> Result<Joint, PhysicsError> {
        if !(speed.is_finite() && max_force.is_finite() && max_force >= 0.0) {
            return Err(PhysicsError::InvalidParameter);
        }
        self.motor = Some(JointMotor { speed, max_force });
        Ok(self)
    }

    /// Changes the limit (`None` frees the joint). This is how a puzzle
    /// unlocks a door: the impulses that held it are forgotten at once.
    pub fn set_limit(&mut self, limit: Option<JointLimit>) {
        self.limit = limit;
        self.impulses.lower = 0.0;
        self.impulses.upper = 0.0;
    }

    /// Locks the joint at `value` (a limit with `lower == upper`).
    pub fn lock_at(&mut self, value: f64) {
        self.set_limit(Some(JointLimit {
            lower: value,
            upper: value,
        }));
    }

    /// Whether the limit has closed to a single value.
    pub fn is_locked(&self) -> bool {
        self.limit.is_some_and(|l| l.lower >= l.upper)
    }

    /// The pin, in the world, as seen on `a` and on `b`. They agree when
    /// the joint holds.
    pub fn anchors(&self, bodies: &[RigidBody]) -> (Vec3, Vec3) {
        let (pa, qa) = pose(bodies, self.a);
        let pb = bodies
            .get(self.b.index())
            .map_or(Vec3::ZERO, |b| b.to_world(self.anchor_b));
        (pa + qa.rotate(self.anchor_a), pb)
    }

    /// The axis in the world (it turns with body `a`).
    pub fn axis(&self, bodies: &[RigidBody]) -> Vec3 {
        pose(bodies, self.a).1.rotate(self.axis_a)
    }

    /// The free coordinate: a hinge's angle (radians, in `(−π, π]`) or a
    /// slider's travel (metres), zero where the joint was made. Ball and
    /// fixed joints report 0.
    pub fn coordinate(&self, bodies: &[RigidBody]) -> f64 {
        let Some(body) = bodies.get(self.b.index()) else {
            return 0.0;
        };
        match self.kind {
            JointKind::Hinge => {
                let qa = pose(bodies, self.a).1;
                hinge_angle(qa, body.orientation, self.reference, self.axis_a)
            }
            JointKind::Slider => {
                let (pa, pb) = self.anchors(bodies);
                (pb - pa).dot(self.axis(bodies))
            }
            JointKind::Ball | JointKind::Fixed => 0.0,
        }
    }

    /// How fast the free coordinate is changing (rad/s or m/s).
    pub fn coordinate_speed(&self, bodies: &[RigidBody]) -> f64 {
        let Some(body) = bodies.get(self.b.index()) else {
            return 0.0;
        };
        let (va, wa) = self
            .a
            .and_then(|a| bodies.get(a.index()))
            .map_or((Vec3::ZERO, Vec3::ZERO), |a| {
                (a.linear_velocity, a.angular_velocity)
            });
        let axis = self.axis(bodies);
        match self.kind {
            JointKind::Hinge => (body.angular_velocity - wa).dot(axis),
            JointKind::Slider => {
                let (pa, pb) = self.anchors(bodies);
                let pos_a = pose(bodies, self.a).0;
                let vpa = va + wa.cross(pa - pos_a);
                let rel = body.velocity_at(pb) - vpa;
                // The axis turns with `a`, so travel also changes when `a`
                // spins: d/dt (d·n) = ḋ·n + d·(ω_a × n).
                rel.dot(axis) + (pb - pa).dot(wa.cross(axis))
            }
            JointKind::Ball | JointKind::Fixed => 0.0,
        }
    }
}

/// The angle (radians) `b` has turned about `axis_a` (in `a`'s frame)
/// since its reference pose. The relative turn `d = q_a⁻¹·q_b·ref⁻¹` is a
/// rotation by θ about some axis: `(cos θ/2, sin θ/2·axis)`. Taking `d`
/// with `w ≥ 0` keeps θ in `(−π, π]`.
pub(crate) fn hinge_angle(qa: Quat, qb: Quat, reference: Quat, axis_a: Vec3) -> f64 {
    let mut d = qa.conjugate() * qb * reference.conjugate();
    if d.w < 0.0 {
        d = -d;
    }
    2.0 * atan2(d.xyz().dot(axis_a), d.w)
}

/// Whether a joint's spring is still pulling (the coordinate is more than
/// [`SPRING_AT_REST`] from rest): its bodies must not fall asleep yet, or
/// a door closer would leave the door ajar.
pub(crate) fn spring_pulling(j: &Joint, bodies: &[RigidBody]) -> bool {
    j.spring.is_some_and(|s| {
        s.stiffness > 0.0 && (j.coordinate(bodies) - s.rest).abs() > SPRING_AT_REST
    })
}

/// How close to its rest value (rad or m) a joint spring must be before
/// its bodies may sleep.
pub const SPRING_AT_REST: f64 = 1e-3;
