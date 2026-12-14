//! Sequential impulses: the contact rules ("do not approach here", "do
//! not slide here unless friction runs out") and the impulses that make
//! each one true in turn. See [`crate::solver`] for how a step uses them.

use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_math::float::sqrt;
use simbiguity_math::Vec3;

use crate::contacts::{tangent_basis, Manifold};
use crate::rigid::RigidBody;
use crate::solver::{ContactCache, MAX_PUSH_SPEED, RESTITUTION_THRESHOLD};

/// Relative sliding speed (m/s) at which a contact switches between static
/// friction (`μs`, stuck) and kinetic friction (`μk`, sliding): 1 mm/s.
///
/// A contact starts stuck (`μs`). While the post-substep relative tangential
/// speed (and torsional rim speed) at the patch stays at or below this
/// threshold, the sideways impulse is capped at `μs · N`; once it exceeds
/// this threshold the contact slips and uses `μk · N` until the sliding
/// speed drops back to or below the threshold.
pub const SLIP_SPEED_THRESHOLD: f64 = 1e-3;

/// A body as the solver sees it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SolverBody {
    pub(crate) v: Vec3,
    pub(crate) w: Vec3,
    pub(crate) inv_mass: f64,
    /// World axes of the body and its inverse principal moments, so
    /// `I⁻¹·x = Σ dₖ cₖ (cₖ·x)`.
    pub(crate) axes: [Vec3; 3],
    pub(crate) inv_i: Vec3,
}

impl SolverBody {
    pub(crate) const FIXED: SolverBody = SolverBody {
        v: Vec3::ZERO,
        w: Vec3::ZERO,
        inv_mass: 0.0,
        axes: [Vec3::X, Vec3::Y, Vec3::Z],
        inv_i: Vec3::ZERO,
    };

    pub(crate) fn inv_inertia(&self, x: Vec3) -> Vec3 {
        let [c0, c1, c2] = self.axes;
        c0 * (self.inv_i.x * c0.dot(x))
            + c1 * (self.inv_i.y * c1.dot(x))
            + c2 * (self.inv_i.z * c2.dot(x))
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Point {
    /// Lever arms from each centre to the contact.
    pub(crate) ra: Vec3,
    pub(crate) rb: Vec3,
    /// Contact point in A's frame (world if A is fixed) and B's frame.
    pub(crate) local_a: Vec3,
    pub(crate) local_b: Vec3,
    pub(crate) separation: f64,
    pub(crate) normal_mass: f64,
    pub(crate) lambda_n: f64,
    /// Largest normal impulse in any sub-step (did it touch at all?).
    pub(crate) max_lambda_n: f64,
    /// Closing speed along the normal before solving (negative = closing).
    pub(crate) approach: f64,
}

/// Friction for a whole contact patch, applied at its centre.
///
/// Four points under a rigid face can share its weight in endless ways
/// (the problem is *statically indeterminate*), and an iterative solver
/// settles on a lopsided one. Friction per point would then twist a
/// sliding box. Applying friction once, at the patch centre, capped by
/// μ times the *total* normal impulse, gives Coulomb's law however the
/// weight is shared; a separate torsional friction resists spinning in
/// place.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PatchFriction {
    pub(crate) ra: Vec3,
    pub(crate) rb: Vec3,
    /// The 2×2 friction mass matrix (k11, k12, k22).
    pub(crate) k: (f64, f64, f64),
    pub(crate) lambda: (f64, f64),
    pub(crate) twist_mass: f64,
    /// Effective lever arm of torsional friction, metres.
    pub(crate) twist_radius: f64,
    pub(crate) lambda_twist: f64,
}

#[derive(Debug, Clone)]
pub(crate) struct Constraint {
    /// Indices into the solver bodies; `fixed` (= body count) for the world.
    pub(crate) a: usize,
    pub(crate) b: usize,
    pub(crate) key: (u32, u32, u32),
    pub(crate) normal: Vec3,
    pub(crate) t1: Vec3,
    pub(crate) t2: Vec3,
    pub(crate) friction: f64,
    pub(crate) friction_kinetic: f64,
    pub(crate) stuck: bool,
    pub(crate) restitution: f64,
    pub(crate) points: Vec<Point>,
    pub(crate) patch: PatchFriction,
}

/// The soft-spring coefficients for one sub-step of length `h`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Softness {
    pub(crate) bias_rate: f64,
    pub(crate) mass_scale: f64,
    pub(crate) impulse_scale: f64,
}

impl Softness {
    /// A spring of `hertz` and damping `zeta` stepped at `h` (Catto,
    /// *Solver2D* "soft step").
    pub(crate) fn new(hertz: f64, zeta: f64, h: f64) -> Softness {
        let omega = 2.0 * PI * hertz;
        let a1 = 2.0 * zeta + h * omega;
        let a2 = h * omega * a1;
        let a3 = 1.0 / (1.0 + a2);
        Softness {
            bias_rate: omega / a1,
            mass_scale: a2 * a3,
            impulse_scale: a3,
        }
    }
}
pub(crate) fn new_constraint(
    a: usize,
    b: usize,
    key: (u32, u32, u32),
    m: Manifold,
    (friction, friction_kinetic): (f64, f64),
    restitution: f64,
) -> Constraint {
    let (t1, t2) = tangent_basis(m.normal);
    Constraint {
        a,
        b,
        key,
        normal: m.normal,
        t1,
        t2,
        friction,
        friction_kinetic,
        stuck: true,
        restitution,
        points: m
            .points
            .iter()
            .map(|p| Point {
                ra: p.point,
                rb: p.point,
                local_a: p.point,
                local_b: p.point,
                separation: p.separation,
                normal_mass: 0.0,
                lambda_n: 0.0,
                max_lambda_n: 0.0,
                approach: 0.0,
            })
            .collect(),
        patch: PatchFriction {
            ra: Vec3::ZERO,
            rb: Vec3::ZERO,
            k: (0.0, 0.0, 0.0),
            lambda: (0.0, 0.0),
            twist_mass: 0.0,
            twist_radius: 0.0,
            lambda_twist: 0.0,
        },
    }
}

/// Lever arms, effective masses and remembered impulses for each point.
pub(crate) fn prepare(
    c: &mut Constraint,
    bodies: &[RigidBody],
    solver: &[SolverBody],
    cache: &ContactCache,
) {
    let n = bodies.len();
    let (sa, sb) = (solver[c.a], solver[c.b]);
    let old = cache
        .entries
        .binary_search_by(|e| e.key.cmp(&c.key))
        .ok()
        .map(|i| &cache.entries[i]);
    let mut used: Vec<bool> = old.map_or(Vec::new(), |o| alloc::vec![false; o.points.len()]);

    // The patch centre (average of the points), its lever arms and the
    // friction mass matrices there.
    let mut centre = Vec3::ZERO;
    for p in &c.points {
        centre += p.ra;
    }
    centre = centre * (1.0 / c.points.len().max(1) as f64);
    let mut spread = 0.0;
    for p in &c.points {
        let d = p.ra - centre;
        spread += (d - c.normal * d.dot(c.normal)).length();
    }
    spread /= c.points.len().max(1) as f64;
    let fa = if c.a < n {
        centre - bodies[c.a].position
    } else {
        Vec3::ZERO
    };
    let fb = centre - bodies[c.b].position;
    let (ra1, ra2) = (fa.cross(c.t1), fa.cross(c.t2));
    let (rb1, rb2) = (fb.cross(c.t1), fb.cross(c.t2));
    let m = sa.inv_mass + sb.inv_mass;
    let k11 = m + ra1.dot(sa.inv_inertia(ra1)) + rb1.dot(sb.inv_inertia(rb1));
    let k22 = m + ra2.dot(sa.inv_inertia(ra2)) + rb2.dot(sb.inv_inertia(rb2));
    let k12 = ra1.dot(sa.inv_inertia(ra2)) + rb1.dot(sb.inv_inertia(rb2));
    let kt = c.normal.dot(sa.inv_inertia(c.normal)) + c.normal.dot(sb.inv_inertia(c.normal));
    c.patch = PatchFriction {
        ra: fa,
        rb: fb,
        k: (k11, k12, k22),
        lambda: (0.0, 0.0),
        twist_mass: if kt > 0.0 { 1.0 / kt } else { 0.0 },
        // Uniform pressure on a disc of radius R resists twisting with
        // an arm of 2R/3; the corners' average spread stands in for R.
        twist_radius: spread * (2.0 / 3.0),
        lambda_twist: 0.0,
    };
    if let Some(o) = old {
        c.patch.lambda = (o.friction.dot(c.t1), o.friction.dot(c.t2));
        c.patch.lambda_twist = o.twist;
        c.stuck = o.stuck;
    }

    for p in &mut c.points {
        let world = p.ra;
        p.ra = if c.a < n {
            world - bodies[c.a].position
        } else {
            Vec3::ZERO
        };
        p.rb = world - bodies[c.b].position;
        p.local_a = if c.a < n {
            bodies[c.a].to_local(world)
        } else {
            world
        };
        p.local_b = bodies[c.b].to_local(world);

        let ran = p.ra.cross(c.normal);
        let rbn = p.rb.cross(c.normal);
        let k_n =
            sa.inv_mass + sb.inv_mass + ran.dot(sa.inv_inertia(ran)) + rbn.dot(sb.inv_inertia(rbn));
        p.normal_mass = if k_n > 0.0 { 1.0 / k_n } else { 0.0 };

        p.approach = relative_velocity(&sa, &sb, p.ra, p.rb).dot(c.normal);

        if let Some(o) = old {
            let mut best: Option<(usize, f64)> = None;
            for (idx, (lp, _)) in o.points.iter().enumerate() {
                if used[idx] {
                    continue;
                }
                let d2 = (*lp - p.local_b).length_squared();
                if d2 < 0.02 * 0.02 && best.map_or(true, |(_, bd)| d2 < bd) {
                    best = Some((idx, d2));
                }
            }
            if let Some((idx, _)) = best {
                used[idx] = true;
                p.lambda_n = o.points[idx].1;
            }
        }
    }
}

pub(crate) fn relative_velocity(sa: &SolverBody, sb: &SolverBody, ra: Vec3, rb: Vec3) -> Vec3 {
    (sb.v + sb.w.cross(rb)) - (sa.v + sa.w.cross(ra))
}

pub(crate) fn apply(solver: &mut [SolverBody], a: usize, b: usize, ra: Vec3, rb: Vec3, j: Vec3) {
    let sa = solver[a];
    solver[a].v -= j * sa.inv_mass;
    solver[a].w -= sa.inv_inertia(ra.cross(j));
    let sb = solver[b];
    solver[b].v += j * sb.inv_mass;
    solver[b].w += sb.inv_inertia(rb.cross(j));
}

/// An angular impulse `t` (N·m·s): turns B by it and A the opposite way.
pub(crate) fn apply_angular(solver: &mut [SolverBody], a: usize, b: usize, t: Vec3) {
    let sa = solver[a];
    solver[a].w -= sa.inv_inertia(t);
    let sb = solver[b];
    solver[b].w += sb.inv_inertia(t);
}

pub(crate) fn warm_start(c: &Constraint, solver: &mut [SolverBody]) {
    for p in &c.points {
        apply(solver, c.a, c.b, p.ra, p.rb, c.normal * p.lambda_n);
    }
    let f = &c.patch;
    let j = c.t1 * f.lambda.0 + c.t2 * f.lambda.1;
    apply(solver, c.a, c.b, f.ra, f.rb, j);
    apply_angular(solver, c.a, c.b, c.normal * f.lambda_twist);
}

/// One sweep over a manifold's points. With `soft`, overlap is pushed
/// apart by the soft spring; without, only the speculative gap rule
/// applies (the "relax" pass).
pub(crate) fn solve(
    c: &mut Constraint,
    bodies: &[RigidBody],
    solver: &mut [SolverBody],
    h: f64,
    soft: Option<&Softness>,
) {
    let n = bodies.len();
    // Sweep the points forward on the push-apart pass and backward on the
    // relax pass: a one-way sweep favours the first point every time and
    // leans a stack; alternating cancels the bias.
    let count = c.points.len();
    for k in 0..count {
        let i = if soft.is_some() { k } else { count - 1 - k };
        let p = c.points[i];
        // The gap now, from how far the two contact points have moved.
        let pa = if c.a < n {
            bodies[c.a].to_world(p.local_a)
        } else {
            p.local_a
        };
        let pb = bodies[c.b].to_world(p.local_b);
        let gap = p.separation + (pb - pa).dot(c.normal);

        let (bias, mass_scale, impulse_scale) = if gap > 0.0 {
            // Speculative: may close the gap, but not overshoot it.
            (gap / h, 1.0, 0.0)
        } else if let Some(s) = soft {
            (
                (s.bias_rate * gap).max(-MAX_PUSH_SPEED),
                s.mass_scale,
                s.impulse_scale,
            )
        } else {
            (0.0, 1.0, 0.0)
        };

        let vn = relative_velocity(&solver[c.a], &solver[c.b], p.ra, p.rb).dot(c.normal);
        let delta = -p.normal_mass * mass_scale * (vn + bias) - impulse_scale * p.lambda_n;
        let new_lambda = (p.lambda_n + delta).max(0.0);
        let applied = new_lambda - p.lambda_n;
        c.points[i].lambda_n = new_lambda;
        c.points[i].max_lambda_n = p.max_lambda_n.max(new_lambda);
        apply(solver, c.a, c.b, p.ra, p.rb, c.normal * applied);
    }

    // Friction: no sliding, up to μs (while stuck) or μk (while sliding)
    // times the patch's total normal impulse.
    let total_n: f64 = c.points.iter().map(|p| p.lambda_n).sum();
    let mu = if c.stuck {
        c.friction
    } else {
        c.friction_kinetic
    };
    let f = c.patch;
    let vr = relative_velocity(&solver[c.a], &solver[c.b], f.ra, f.rb);
    let (v1, v2) = (vr.dot(c.t1), vr.dot(c.t2));
    let (k11, k12, k22) = f.k;
    let det = k11 * k22 - k12 * k12;
    if det > 1e-300 {
        // Solve K·Δλ = −v for the impulse that stops the sliding.
        let d1 = -(k22 * v1 - k12 * v2) / det;
        let d2 = -(k11 * v2 - k12 * v1) / det;
        let mut l1 = f.lambda.0 + d1;
        let mut l2 = f.lambda.1 + d2;
        let max = mu * total_n;
        let len = sqrt(l1 * l1 + l2 * l2);
        if len > max {
            let s = if len > 0.0 { max / len } else { 0.0 };
            l1 *= s;
            l2 *= s;
        }
        let (a1, a2) = (l1 - f.lambda.0, l2 - f.lambda.1);
        c.patch.lambda = (l1, l2);
        apply(solver, c.a, c.b, f.ra, f.rb, c.t1 * a1 + c.t2 * a2);
    }

    // Torsional friction: no spinning about the normal, up to μ·N·arm.
    if f.twist_mass > 0.0 && f.twist_radius > 0.0 {
        let spin = (solver[c.b].w - solver[c.a].w).dot(c.normal);
        let max = mu * total_n * f.twist_radius;
        let new = simbiguity_math::clamp_f64(f.lambda_twist - spin * f.twist_mass, -max, max);
        let applied = new - f.lambda_twist;
        c.patch.lambda_twist = new;
        apply_angular(solver, c.a, c.b, c.normal * applied);
    }
}

/// Updates whether contact `c` is stuck (`μs`) or sliding (`μk`) from the
/// post-substep relative sliding speed at its patch. Run after all contacts
/// in the substep have settled, so a resting body sharing weight across
/// multiple triangles is judged on its true residual speed rather than an
/// intermediate one-triangle velocity.
pub(crate) fn update_stick_slip(c: &mut Constraint, solver: &[SolverBody]) {
    let mut total_n = 0.0;
    for p in &c.points {
        total_n += p.lambda_n;
    }
    if total_n <= 0.0 {
        return;
    }
    let vr = relative_velocity(&solver[c.a], &solver[c.b], c.patch.ra, c.patch.rb);
    let (v1, v2) = (vr.dot(c.t1), vr.dot(c.t2));
    let spin_slip = (solver[c.b].w - solver[c.a].w).dot(c.normal).abs() * c.patch.twist_radius;
    c.stuck = v1 * v1 + v2 * v2 <= SLIP_SPEED_THRESHOLD * SLIP_SPEED_THRESHOLD
        && spin_slip <= SLIP_SPEED_THRESHOLD;
}

pub(crate) fn apply_restitution(c: &mut Constraint, solver: &mut [SolverBody]) {
    if c.restitution <= 0.0 {
        return;
    }
    for i in 0..c.points.len() {
        let p = c.points[i];
        if p.approach > -RESTITUTION_THRESHOLD || p.max_lambda_n <= 0.0 {
            continue;
        }
        let vn = relative_velocity(&solver[c.a], &solver[c.b], p.ra, p.rb).dot(c.normal);
        let target = -c.restitution * p.approach;
        let delta = -(vn - target) * p.normal_mass;
        let new_lambda = (p.lambda_n + delta).max(0.0);
        let applied = new_lambda - p.lambda_n;
        c.points[i].lambda_n = new_lambda;
        apply(solver, c.a, c.b, p.ra, p.rb, c.normal * applied);
    }
}
