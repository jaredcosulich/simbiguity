//! Ropes over pulleys: massless, tension-only cords through fixed or moving
//! pulleys, with Euler–Eytelwein capstan friction (`e^(μθ)`) and breaking limit.

use alloc::vec::Vec;
use simbiguity_math::float::exp;
use simbiguity_math::Vec3;

use crate::error::PhysicsError;
use crate::id::BodyId;
use crate::impulse::{Softness, SolverBody};
use crate::joint_rows::{scales, Row};
use crate::joints::{pose, Joint, JointKind};
use crate::rigid::RigidBody;

/// Identifier of a [`Rope`] in [`crate::World::ropes`], returned by [`crate::World::add_rope`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RopeId(pub usize);

impl RopeId {
    /// The zero-based index into [`crate::World::ropes`].
    pub const fn index(self) -> usize {
        self.0
    }
}

/// The Euler–Eytelwein capstan tension ratio `e^(μθ)` for `friction` (`μ ≥ 0`) and `wrap_angle` (`θ ≥ 0`, rad).
pub fn capstan_ratio(friction: f64, wrap_angle: f64) -> f64 {
    exp(friction.max(0.0) * wrap_angle.max(0.0))
}

/// A pulley, sheave, peg or post that a [`Rope`] runs over (`None` = fixed in world).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pulley {
    /// The rigid body carrying this pulley, or `None` if fixed in the world.
    pub body: Option<BodyId>,
    /// The pulley's pin in `body`'s local frame (or world coordinates when `body` is `None`), m.
    pub anchor: Vec3,
    /// Coefficient of friction `μ` where the rope wraps (`0.0` for an ideal free-turning sheave).
    pub friction: f64,
    /// Angle `θ` (radians) over which the rope wraps the pulley or post.
    pub wrap_angle: f64,
    pub(crate) init_world: Vec3,
}

impl Pulley {
    /// A free-turning (`μ = 0`) pulley fixed in the world at `anchor` (metres).
    pub fn fixed(anchor: Vec3) -> Result<Pulley, PhysicsError> {
        if !anchor.is_finite() {
            return Err(PhysicsError::InvalidParameter);
        }
        Ok(Pulley {
            body: None,
            anchor,
            friction: 0.0,
            wrap_angle: 0.0,
            init_world: anchor,
        })
    }

    /// A free-turning (`μ = 0`) pulley carried by `body` at world point `anchor` (metres).
    pub fn on_body(
        bodies: &[RigidBody],
        body: BodyId,
        anchor: Vec3,
    ) -> Result<Pulley, PhysicsError> {
        let b = bodies
            .get(body.index())
            .ok_or(PhysicsError::IndexOutOfBounds)?;
        let mut p = Pulley::fixed(b.to_local(anchor))?;
        p.body = Some(body);
        p.init_world = anchor;
        Ok(p)
    }

    /// A fixed post or peg at `anchor` (m) wrapped by `wrap_angle` (rad) with `friction` (`μ`).
    pub fn post(anchor: Vec3, friction: f64, wrap_angle: f64) -> Result<Pulley, PhysicsError> {
        Pulley::fixed(anchor)?.with_friction(friction, wrap_angle)
    }

    /// Sets the capstan friction `friction` (`μ ≥ 0`) and `wrap_angle` (`θ ≥ 0`, rad).
    pub fn with_friction(mut self, friction: f64, wrap_angle: f64) -> Result<Pulley, PhysicsError> {
        if !(friction.is_finite() && friction >= 0.0 && wrap_angle.is_finite() && wrap_angle >= 0.0)
        {
            return Err(PhysicsError::InvalidParameter);
        }
        self.friction = friction;
        self.wrap_angle = wrap_angle;
        Ok(self)
    }

    /// The pulley's pin in world coordinates right now, in metres.
    pub fn world_anchor(&self, bodies: &[RigidBody]) -> Vec3 {
        let (p, q) = pose(bodies, self.body);
        p + q.rotate(self.anchor)
    }

    /// Largest tension ratio `e^(μθ)` this pulley or post can hold before slipping (`1.0` if free).
    pub fn capstan_ratio(&self) -> f64 {
        capstan_ratio(self.friction, self.wrap_angle)
    }
}

/// An ideal massless, tension-only cord joining two anchor points through [`Pulley`]s.
#[derive(Debug, Clone, PartialEq)]
pub struct Rope {
    /// First endpoint's body, or `None` if tied to the fixed world.
    pub a: Option<BodyId>,
    /// First endpoint's anchor in `a`'s local frame (world if `a` is `None`).
    pub anchor_a: Vec3,
    /// Second endpoint's body, or `None` if tied to the fixed world.
    pub b: Option<BodyId>,
    /// Second endpoint's anchor in `b`'s local frame (world if `b` is `None`).
    pub anchor_b: Vec3,
    /// Pulleys the rope runs over, in order from `a` to `b`.
    pub pulleys: Vec<Pulley>,
    /// Maximum total length of all straight segments, in metres.
    pub length: f64,
    /// Optional breaking tension, in newtons. Past it, the rope parts.
    pub breaking_tension: Option<f64>,
    pub(crate) parted: bool,
    pub(crate) custom_length: bool,
    pub(crate) init_a: Vec3,
    pub(crate) init_b: Vec3,
    pub(crate) impulses: Vec<f64>,
    pub(crate) tensions: Vec<f64>,
}

impl Rope {
    /// Builds a taut rope from world point `anchor_a` on `a` to world point `anchor_b` on `b`.
    pub fn new(
        bodies: &[RigidBody],
        a: Option<BodyId>,
        anchor_a: Vec3,
        b: Option<BodyId>,
        anchor_b: Vec3,
    ) -> Result<Rope, PhysicsError> {
        if a.is_some_and(|i| i.index() >= bodies.len())
            || b.is_some_and(|i| i.index() >= bodies.len())
        {
            return Err(PhysicsError::IndexOutOfBounds);
        }
        if !anchor_a.is_finite() || !anchor_b.is_finite() {
            return Err(PhysicsError::InvalidParameter);
        }
        let (pa, qa) = pose(bodies, a);
        let (pb, qb) = pose(bodies, b);
        let dist = (anchor_b - anchor_a).length();
        Ok(Rope {
            a,
            anchor_a: qa.conjugate().rotate(anchor_a - pa),
            b,
            anchor_b: qb.conjugate().rotate(anchor_b - pb),
            pulleys: Vec::new(),
            length: if dist > 0.0 { dist } else { 1e-9 },
            breaking_tension: None,
            parted: false,
            custom_length: false,
            init_a: anchor_a,
            init_b: anchor_b,
            impulses: alloc::vec![0.0],
            tensions: alloc::vec![0.0],
        })
    }

    /// Convenience constructor for a rope between two rigid bodies `a` and `b`.
    pub fn between(
        bodies: &[RigidBody],
        a: BodyId,
        anchor_a: Vec3,
        b: BodyId,
        anchor_b: Vec3,
    ) -> Result<Rope, PhysicsError> {
        Rope::new(bodies, Some(a), anchor_a, Some(b), anchor_b)
    }

    /// Threads the rope over one more [`Pulley`] in order from `a` to `b`.
    pub fn with_pulley(mut self, pulley: Pulley) -> Result<Rope, PhysicsError> {
        self.pulleys.push(pulley);
        self.impulses = alloc::vec![0.0; self.pulleys.len() + 1];
        self.tensions = alloc::vec![0.0; self.pulleys.len() + 1];
        if !self.custom_length {
            let pts: Vec<Vec3> = core::iter::once(self.init_a)
                .chain(self.pulleys.iter().map(|p| p.init_world))
                .chain(core::iter::once(self.init_b))
                .collect();
            let total: f64 = pts.windows(2).map(|w| (w[1] - w[0]).length()).sum();
            if !(total.is_finite() && total > 0.0) {
                return Err(PhysicsError::InvalidParameter);
            }
            self.length = total;
        }
        Ok(self)
    }

    /// Threads the rope over each pulley in `pulleys` in order from `a` to `b`.
    pub fn with_pulleys(
        self,
        pulleys: impl IntoIterator<Item = Pulley>,
    ) -> Result<Rope, PhysicsError> {
        pulleys.into_iter().try_fold(self, Rope::with_pulley)
    }

    /// Sets an explicit maximum rope length `length` (metres, `> 0`).
    pub fn with_length(mut self, length: f64) -> Result<Rope, PhysicsError> {
        if !(length.is_finite() && length > 0.0) {
            return Err(PhysicsError::InvalidParameter);
        }
        self.length = length;
        self.custom_length = true;
        Ok(self)
    }

    /// Sets the breaking tension `max_tension` (newtons, `> 0`).
    pub fn with_breaking_tension(mut self, max_tension: f64) -> Result<Rope, PhysicsError> {
        if !(max_tension.is_finite() && max_tension > 0.0) {
            return Err(PhysicsError::InvalidParameter);
        }
        self.breaking_tension = Some(max_tension);
        Ok(self)
    }

    /// Current tension in the rope, in newtons (`0.0` when slack or parted).
    pub fn tension(&self) -> f64 {
        if self.parted {
            0.0
        } else {
            self.tensions.iter().copied().fold(0.0_f64, f64::max)
        }
    }

    /// Tension (newtons) in each straight segment, ordered from `a` to `b`.
    pub fn segment_tensions(&self) -> &[f64] {
        &self.tensions
    }

    /// World-space waypoints `[a, pulley_0, ..., b]` right now, in metres.
    pub fn points(&self, bodies: &[RigidBody]) -> Vec<Vec3> {
        let (pa, qa) = pose(bodies, self.a);
        let (pb, qb) = pose(bodies, self.b);
        core::iter::once(pa + qa.rotate(self.anchor_a))
            .chain(self.pulleys.iter().map(|p| p.world_anchor(bodies)))
            .chain(core::iter::once(pb + qb.rotate(self.anchor_b)))
            .collect()
    }

    /// Current Euclidean length (metres) of each straight segment from `a` to `b`.
    pub fn segment_lengths(&self, bodies: &[RigidBody]) -> Vec<f64> {
        self.points(bodies)
            .windows(2)
            .map(|w| (w[1] - w[0]).length())
            .collect()
    }

    /// Current sum of all straight segment lengths, in metres.
    pub fn current_length(&self, bodies: &[RigidBody]) -> f64 {
        self.segment_lengths(bodies).into_iter().sum()
    }

    /// Whether the rope has parted past its breaking tension (or been cut).
    pub fn is_parted(&self) -> bool {
        self.parted
    }

    /// Parts (breaks) the rope immediately and zeroes its tension and impulses.
    pub fn part(&mut self) {
        self.parted = true;
        self.impulses.fill(0.0);
        self.tensions.fill(0.0);
    }

    pub(crate) fn valid(&self, n: usize) -> bool {
        let ok = self.a.map_or(true, |i| i.index() < n)
            && self.b.map_or(true, |i| i.index() < n)
            && self
                .pulleys
                .iter()
                .all(|p| p.body.map_or(true, |i| i.index() < n));
        let has_body =
            self.a.is_some() || self.b.is_some() || self.pulleys.iter().any(|p| p.body.is_some());
        ok && has_body
            && !(self.pulleys.is_empty() && self.a == self.b)
            && self.length > 0.0
            && self.length.is_finite()
    }
}

#[derive(Clone, Copy)]
struct Seg {
    a: usize,
    b: usize,
    row: Row,
    len: f64,
}

impl Seg {
    fn speed(&self, solver: &[SolverBody]) -> f64 {
        self.row.speed(&solver[self.a], &solver[self.b])
    }
    fn apply(&self, solver: &mut [SolverBody], lambda: f64) {
        self.row.apply(solver, self.a, self.b, -lambda);
    }
    fn compliance(&self, o: &Seg, solver: &[SolverBody]) -> f64 {
        let e1 = [
            (self.a, self.row.lin, self.row.ang_a),
            (self.b, -self.row.lin, -self.row.ang_b),
        ];
        let e2 = [
            (o.a, o.row.lin, o.row.ang_a),
            (o.b, -o.row.lin, -o.row.ang_b),
        ];
        e1.iter()
            .flat_map(|&x| e2.into_iter().map(move |y| (x, y)))
            .filter(|((b1, _, _), (b2, _, _))| b1 == b2)
            .map(|((b1, l1, a1), (_, l2, a2))| {
                solver[b1].inv_mass * l1.dot(l2) + a1.dot(solver[b1].inv_inertia(a2))
            })
            .sum()
    }
}

fn build_segments(rope: &Rope, bodies: &[RigidBody], joints: &[Joint]) -> Vec<Seg> {
    let fixed = bodies.len();
    let locked = |body: Option<BodyId>| {
        body.map_or(true, |i| {
            joints.iter().any(|j| {
                j.a.is_none() && j.b == i && matches!(j.kind, JointKind::Slider | JointKind::Fixed)
            })
        })
    };
    let nodes: Vec<_> = core::iter::once((rope.a, rope.anchor_a))
        .chain(rope.pulleys.iter().map(|p| (p.body, p.anchor)))
        .chain(core::iter::once((rope.b, rope.anchor_b)))
        .map(|(body, local)| {
            let (p, q) = pose(bodies, body);
            let r = q.rotate(local);
            (body.map_or(fixed, BodyId::index), p + r, r, locked(body))
        })
        .collect();
    nodes
        .windows(2)
        .map(|w| {
            let ((a, pa, ra, la), (b, pb, rb, lb)) = (w[0], w[1]);
            let d = pb - pa;
            let len = d.length();
            let dir = if len > 1e-12 {
                d * (1.0 / len)
            } else {
                Vec3::Y
            };
            Seg {
                a,
                b,
                row: Row::segment(dir, ra, rb, la, lb),
                len,
            }
        })
        .collect()
}

pub(crate) fn warm_start_ropes(
    ropes: &mut [Rope],
    bodies: &[RigidBody],
    joints: &[Joint],
    solver: &mut [SolverBody],
) {
    let n = bodies.len();
    for rope in ropes.iter_mut().filter(|r| !r.parted && r.valid(n)) {
        let segs = build_segments(rope, bodies, joints);
        rope.impulses.resize(segs.len(), 0.0);
        rope.tensions.resize(segs.len(), 0.0);
        for (seg, &imp) in segs.iter().zip(&rope.impulses) {
            seg.apply(solver, imp);
        }
    }
}

fn solve_group(
    rope: &mut Rope,
    segs: &[Seg],
    range: core::ops::Range<usize>,
    alphas: &[f64],
    group_bias: f64,
    solver: &mut [SolverBody],
    (h, record): (f64, bool),
) {
    let start = range.start;
    if record {
        let base_old = rope.impulses[start];
        for s in range.clone() {
            let target = alphas[s - start] * base_old;
            segs[s].apply(solver, target - rope.impulses[s]);
            rope.impulses[s] = target;
        }
    }
    let mut speed = 0.0;
    let mut k_eff = 0.0;
    for s in range.clone() {
        speed += segs[s].speed(solver);
        for r in range.clone() {
            k_eff += segs[s].compliance(&segs[r], solver) * alphas[r - start];
        }
    }
    if k_eff <= 0.0 {
        return;
    }
    let delta = (speed + group_bias) / k_eff;
    if record {
        let base_old = rope.impulses[start];
        let base_new = (base_old + delta).max(0.0);
        for s in range {
            let a = alphas[s - start];
            segs[s].apply(solver, a * (base_new - base_old));
            rope.impulses[s] = a * base_new;
            rope.tensions[s] = rope.impulses[s] / h;
        }
    } else if delta > 0.0 {
        for s in range {
            segs[s].apply(solver, alphas[s - start] * delta);
        }
    }
}

pub(crate) fn solve_ropes(
    ropes: &mut [Rope],
    bodies: &[RigidBody],
    joints: &[Joint],
    solver: &mut [SolverBody],
    h: f64,
    soft: Option<&Softness>,
) {
    let n = bodies.len();
    let (bias_rate, _, _) = scales(soft);
    let step = (h, soft.is_some());
    for rope in ropes.iter_mut().filter(|r| !r.parted && r.valid(n)) {
        let segs = build_segments(rope, bodies, joints);
        let m = segs.len();
        let total_len: f64 = segs.iter().map(|s| s.len).sum();
        let stretch = total_len - rope.length;
        if soft.is_none() && stretch < -1e-9 {
            continue;
        }
        let total_bias = match (soft, stretch < 0.0) {
            (None, _) => 0.0,
            (Some(_), true) => stretch / h,
            (Some(_), false) => bias_rate * stretch,
        };
        let inv_total = 1.0 / total_len.max(1e-12);
        let cand = |s: usize, imp: &[f64], solver: &[SolverBody]| {
            let k = segs[s].compliance(&segs[s], solver);
            let b = total_bias * (segs[s].len * inv_total);
            if k > 0.0 {
                (imp[s] + (segs[s].speed(solver) + b) / k).max(0.0)
            } else {
                0.0
            }
        };
        let mut start = 0;
        let mut alphas = alloc::vec![1.0];
        for p in 0..(m - 1) {
            let kappa = rope.pulleys[p].capstan_ratio();
            let cp = cand(p, &rope.impulses, solver);
            let cn = cand(p + 1, &rope.impulses, solver);
            let ratio = (kappa <= 1.0 + 1e-12)
                .then_some(1.0)
                .or_else(|| (cp > kappa * cn + 1e-15).then_some(1.0 / kappa))
                .or_else(|| (cn > kappa * cp + 1e-15).then_some(kappa));
            if let Some(r) = ratio {
                alphas.push(alphas[alphas.len() - 1] * r);
            } else {
                let g_len: f64 = segs[start..=p].iter().map(|s| s.len).sum();
                let bias = total_bias * (g_len * inv_total);
                solve_group(rope, &segs, start..(p + 1), &alphas, bias, solver, step);
                (start, alphas) = (p + 1, alloc::vec![1.0]);
            }
        }
        let g_len: f64 = segs[start..m].iter().map(|s| s.len).sum();
        let bias = total_bias * (g_len * inv_total);
        solve_group(rope, &segs, start..m, &alphas, bias, solver, step);
    }
}

pub(crate) fn check_breaking_ropes(
    ropes: &mut [Rope],
    bodies: &mut [RigidBody],
    joints: &[Joint],
    solver: &mut [SolverBody],
) {
    let n = bodies.len();
    for r in ropes.iter_mut().filter(|r| !r.parted && r.valid(n)) {
        if r.breaking_tension.map_or(true, |lim| r.tension() <= lim) {
            continue;
        }
        let segs = build_segments(r, bodies, joints);
        for (s, &imp) in segs.iter().zip(&r.impulses) {
            s.apply(solver, -imp);
        }
        r.part();
        let linked = r.pulleys.iter().filter_map(|p| p.body);
        for idx in r.a.into_iter().chain(r.b).chain(linked) {
            if let Some(b) = bodies.get_mut(idx.index()) {
                b.wake();
            }
        }
    }
}
