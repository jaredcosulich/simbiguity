//! Sequential impulses: the contact rules ("do not approach here", "do
//! not slide here unless friction runs out") and the impulses that make
//! each one true in turn. See [`crate::solver`] for how a step uses them.

#[cfg(target_arch = "wasm32")]
use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_math::float::sqrt;
use simbiguity_math::Vec3;

#[cfg(not(target_arch = "wasm32"))]
use crate::contacts::MAX_MANIFOLD_POINTS;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use crate::impulse_fixed::{
    refresh_fixed_a_gaps, solve_fixed_a_sweep, solve_isolated_fixed_a,
};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use crate::impulse_fixed_x2::{
    solve_isolated_fixed_a_4pt_x2, solve_isolated_fixed_a_4pt_x4,
};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use crate::impulse_prepare::new_constraint_from_slice;
pub(crate) use crate::impulse_prepare::{new_constraint, prepare};
use crate::rigid::RigidBody;
use crate::solver::{MAX_PUSH_SPEED, RESTITUTION_THRESHOLD};
#[cfg(not(target_arch = "wasm32"))]
use crate::vec_inline::quat_rotate;
use crate::vec_inline::{add, cross, dot, scale, sub};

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

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    pub(crate) fn inv_inertia(&self, x: Vec3) -> Vec3 {
        let [c0, c1, c2] = self.axes;
        add(
            add(
                scale(c0, self.inv_i.x * dot(c0, x)),
                scale(c1, self.inv_i.y * dot(c1, x)),
            ),
            scale(c2, self.inv_i.z * dot(c2, x)),
        )
    }

    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    pub(crate) fn is_movable(&self) -> bool {
        self.inv_mass != 0.0 || self.inv_i.x != 0.0 || self.inv_i.y != 0.0 || self.inv_i.z != 0.0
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
    /// Precomputed `rb × normal` and `I_b⁻¹ (rb × normal)` for fast fixed-A solves.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) rb_x_n: Vec3,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) dw_b: Vec3,
    pub(crate) separation: f64,
    pub(crate) gap: f64,
    pub(crate) normal_mass: f64,
    pub(crate) lambda_n: f64,
    /// Largest normal impulse in any sub-step (did it touch at all?).
    pub(crate) max_lambda_n: f64,
    /// Closing speed along the normal before solving (negative = closing).
    pub(crate) approach: f64,
}

#[cfg(not(target_arch = "wasm32"))]
impl Point {
    pub(crate) const ZERO: Point = Point {
        ra: Vec3::ZERO,
        rb: Vec3::ZERO,
        local_a: Vec3::ZERO,
        local_b: Vec3::ZERO,
        #[cfg(not(target_arch = "wasm32"))]
        rb_x_n: Vec3::ZERO,
        #[cfg(not(target_arch = "wasm32"))]
        dw_b: Vec3::ZERO,
        separation: 0.0,
        gap: 0.0,
        normal_mass: 0.0,
        lambda_n: 0.0,
        max_lambda_n: 0.0,
        approach: 0.0,
    };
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
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) rb_x_t1: Vec3,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) rb_x_t2: Vec3,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) dw_b1: Vec3,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) dw_b2: Vec3,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) dw_twist_b: Vec3,
    /// The 2×2 friction mass matrix (k11, k12, k22).
    pub(crate) k: (f64, f64, f64),
    pub(crate) inv_det: f64,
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
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) points: [Point; MAX_MANIFOLD_POINTS],
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) point_count: usize,
    #[cfg(target_arch = "wasm32")]
    pub(crate) points: Vec<Point>,
    pub(crate) patch: PatchFriction,
}

impl Constraint {
    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    pub(crate) fn points(&self) -> &[Point] {
        #[cfg(not(target_arch = "wasm32"))]
        {
            &self.points[..self.point_count]
        }
        #[cfg(target_arch = "wasm32")]
        {
            &self.points
        }
    }

    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    pub(crate) fn points_mut(&mut self) -> &mut [Point] {
        #[cfg(not(target_arch = "wasm32"))]
        {
            &mut self.points[..self.point_count]
        }
        #[cfg(target_arch = "wasm32")]
        {
            &mut self.points
        }
    }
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

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn relative_velocity(sa: &SolverBody, sb: &SolverBody, ra: Vec3, rb: Vec3) -> Vec3 {
    sub(add(sb.v, cross(sb.w, rb)), add(sa.v, cross(sa.w, ra)))
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn apply(solver: &mut [SolverBody], a: usize, b: usize, ra: Vec3, rb: Vec3, j: Vec3) {
    let sa = solver[a];
    if sa.is_movable() {
        solver[a].v = sub(sa.v, scale(j, sa.inv_mass));
        solver[a].w = sub(sa.w, sa.inv_inertia(cross(ra, j)));
    }
    let sb = solver[b];
    if sb.is_movable() {
        solver[b].v = add(sb.v, scale(j, sb.inv_mass));
        solver[b].w = add(sb.w, sb.inv_inertia(cross(rb, j)));
    }
}

/// An angular impulse `t` (N·m·s): turns B by it and A the opposite way.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn apply_angular(solver: &mut [SolverBody], a: usize, b: usize, t: Vec3) {
    let sa = solver[a];
    if sa.is_movable() {
        solver[a].w = sub(sa.w, sa.inv_inertia(t));
    }
    let sb = solver[b];
    if sb.is_movable() {
        solver[b].w = add(sb.w, sb.inv_inertia(t));
    }
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn warm_start(c: &Constraint, solver: &mut [SolverBody]) {
    for p in c.points() {
        if p.lambda_n != 0.0 {
            apply(solver, c.a, c.b, p.ra, p.rb, scale(c.normal, p.lambda_n));
        }
    }
    let f = &c.patch;
    if f.lambda.0 != 0.0 || f.lambda.1 != 0.0 {
        let j = add(scale(c.t1, f.lambda.0), scale(c.t2, f.lambda.1));
        apply(solver, c.a, c.b, f.ra, f.rb, j);
    }
    if f.lambda_twist != 0.0 {
        apply_angular(solver, c.a, c.b, scale(c.normal, f.lambda_twist));
    }
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn normal_bias(gap: f64, inv_h: f64, soft: Option<&Softness>) -> (f64, f64, f64) {
    if gap > 0.0 {
        (gap * inv_h, 1.0, 0.0)
    } else if let Some(s) = soft {
        (
            (s.bias_rate * gap).max(-MAX_PUSH_SPEED),
            s.mass_scale,
            s.impulse_scale,
        )
    } else {
        (0.0, 1.0, 0.0)
    }
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn friction_delta(
    f: &PatchFriction,
    v1: f64,
    v2: f64,
    max: f64,
) -> ((f64, f64), (f64, f64)) {
    let (k11, k12, k22) = f.k;
    let d1 = -(k22 * v1 - k12 * v2) * f.inv_det;
    let d2 = -(k11 * v2 - k12 * v1) * f.inv_det;
    let mut l1 = f.lambda.0 + d1;
    let mut l2 = f.lambda.1 + d2;
    let len2 = l1 * l1 + l2 * l2;
    if len2 > max * max {
        let len = sqrt(len2);
        let s = if len > 0.0 { max / len } else { 0.0 };
        l1 *= s;
        l2 *= s;
    }
    ((l1, l2), (l1 - f.lambda.0, l2 - f.lambda.1))
}

/// One sweep over a manifold's points. With `soft`, overlap is pushed
/// apart by the soft spring; without, only the speculative gap rule
/// applies (the "relax" pass).
pub(crate) fn solve(
    c: &mut Constraint,
    bodies: &[RigidBody],
    solver: &mut [SolverBody],
    inv_h: f64,
    soft: Option<&Softness>,
    recompute_gaps: bool,
) {
    #[cfg(not(target_arch = "wasm32"))]
    if c.a >= bodies.len() {
        let mut sb = solver[c.b];
        let movable_b = sb.is_movable();
        if recompute_gaps {
            refresh_fixed_a_gaps(c, bodies[c.b].position, bodies[c.b].orientation);
        }
        solve_fixed_a_sweep(c, &mut sb, movable_b, inv_h, soft);
        solver[c.b] = sb;
        return;
    }
    solve_pair(c, bodies, solver, inv_h, soft, recompute_gaps);
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn solve_pair(
    c: &mut Constraint,
    bodies: &[RigidBody],
    solver: &mut [SolverBody],
    inv_h: f64,
    soft: Option<&Softness>,
    recompute_gaps: bool,
) {
    let (ca, cb, normal) = (c.a, c.b, c.normal);
    let count = c.points().len();
    let mut total_n = 0.0;

    if recompute_gaps {
        #[cfg(target_arch = "wasm32")]
        {
            let n = bodies.len();
            for p in c.points_mut() {
                let pa = if ca < n {
                    bodies[ca].to_world(p.local_a)
                } else {
                    p.local_a
                };
                let pb = bodies[cb].to_world(p.local_b);
                p.gap = p.separation + dot(sub(pb, pa), normal);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (pos_a, q_a) = (bodies[ca].position, bodies[ca].orientation);
            let (pos_b, q_b) = (bodies[cb].position, bodies[cb].orientation);
            let n_a = if q_a == simbiguity_math::Quat::IDENTITY {
                normal
            } else {
                quat_rotate(
                    simbiguity_math::Quat::new(q_a.w, -q_a.x, -q_a.y, -q_a.z),
                    normal,
                )
            };
            let n_b = if q_b == simbiguity_math::Quat::IDENTITY {
                normal
            } else {
                quat_rotate(
                    simbiguity_math::Quat::new(q_b.w, -q_b.x, -q_b.y, -q_b.z),
                    normal,
                )
            };
            let pos_diff_n = dot(sub(pos_b, pos_a), normal);
            for p in c.points_mut() {
                p.gap = p.separation + pos_diff_n + dot(p.local_b, n_b) - dot(p.local_a, n_a);
            }
        }
    }

    for k in 0..count {
        let i = if soft.is_some() { k } else { count - 1 - k };
        let p = c.points()[i];
        let (bias, mass_scale, impulse_scale) = normal_bias(p.gap, inv_h, soft);
        let vn = dot(
            relative_velocity(&solver[ca], &solver[cb], p.ra, p.rb),
            normal,
        );
        let delta = -p.normal_mass * mass_scale * (vn + bias) - impulse_scale * p.lambda_n;
        let new_lambda = (p.lambda_n + delta).max(0.0);
        let applied = new_lambda - p.lambda_n;
        let dst = &mut c.points_mut()[i];
        dst.lambda_n = new_lambda;
        dst.max_lambda_n = p.max_lambda_n.max(new_lambda);
        total_n += new_lambda;
        if applied != 0.0 {
            apply(solver, ca, cb, p.ra, p.rb, scale(normal, applied));
        }
    }

    let mu = if c.stuck {
        c.friction
    } else {
        c.friction_kinetic
    };
    let f = c.patch;
    if f.inv_det > 0.0 && (total_n > 0.0 || f.lambda.0 != 0.0 || f.lambda.1 != 0.0) {
        let vr = relative_velocity(&solver[c.a], &solver[c.b], f.ra, f.rb);
        let (next, (a1, a2)) = friction_delta(&f, dot(vr, c.t1), dot(vr, c.t2), mu * total_n);
        c.patch.lambda = next;
        if a1 != 0.0 || a2 != 0.0 {
            apply(
                solver,
                c.a,
                c.b,
                f.ra,
                f.rb,
                add(scale(c.t1, a1), scale(c.t2, a2)),
            );
        }
    }

    if f.twist_mass > 0.0 && f.twist_radius > 0.0 && (total_n > 0.0 || f.lambda_twist != 0.0) {
        let spin = dot(sub(solver[c.b].w, solver[c.a].w), normal);
        let max = mu * total_n * f.twist_radius;
        let new = simbiguity_math::clamp_f64(f.lambda_twist - spin * f.twist_mass, -max, max);
        let applied = new - f.lambda_twist;
        c.patch.lambda_twist = new;
        if applied != 0.0 {
            apply_angular(solver, c.a, c.b, scale(normal, applied));
        }
    }
}

/// Updates whether contact `c` is stuck (`μs`) or sliding (`μk`) from the
/// post-substep relative sliding speed at its patch. Run after all contacts
/// in the substep have settled, so a resting body sharing weight across
/// multiple triangles is judged on its true residual speed rather than an
/// intermediate one-triangle velocity.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn update_stick_slip(c: &mut Constraint, solver: &[SolverBody]) {
    let mut total_n = 0.0;
    for p in c.points() {
        total_n += p.lambda_n;
    }
    if total_n <= 0.0 {
        return;
    }
    let vr = relative_velocity(&solver[c.a], &solver[c.b], c.patch.ra, c.patch.rb);
    let (v1, v2) = (dot(vr, c.t1), dot(vr, c.t2));
    let spin_slip = dot(sub(solver[c.b].w, solver[c.a].w), c.normal).abs() * c.patch.twist_radius;
    c.stuck = v1 * v1 + v2 * v2 <= SLIP_SPEED_THRESHOLD * SLIP_SPEED_THRESHOLD
        && spin_slip <= SLIP_SPEED_THRESHOLD;
}

pub(crate) fn apply_restitution(c: &mut Constraint, solver: &mut [SolverBody]) {
    if c.restitution <= 0.0 {
        return;
    }
    let (ca, cb, normal, restitution) = (c.a, c.b, c.normal, c.restitution);
    for p in c.points_mut() {
        if p.approach > -RESTITUTION_THRESHOLD || p.max_lambda_n <= 0.0 {
            continue;
        }
        let vn = dot(
            relative_velocity(&solver[ca], &solver[cb], p.ra, p.rb),
            normal,
        );
        let target = -restitution * p.approach;
        let delta = -(vn - target) * p.normal_mass;
        let new_lambda = (p.lambda_n + delta).max(0.0);
        let applied = new_lambda - p.lambda_n;
        p.lambda_n = new_lambda;
        apply(solver, ca, cb, p.ra, p.rb, scale(normal, applied));
    }
}
