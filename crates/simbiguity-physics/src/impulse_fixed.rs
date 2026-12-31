//! Fast scalar fixed-A (`c.a >= bodies.len()`) contact solver and isolated
//! single-body substep loop for [`crate::impulse`].

use simbiguity_math::{Quat, Vec3};

#[cfg(not(target_arch = "wasm32"))]
use crate::impulse::SLIP_SPEED_THRESHOLD;
use crate::impulse::{friction_delta, normal_bias, Constraint, Softness, SolverBody};
#[cfg(not(target_arch = "wasm32"))]
use crate::rigid::RigidBody;
use crate::vec_inline::{add, dot, quat_rotate, scale};

/// Rotates `n` by `q.conjugate()` without calling out-of-line `Quat` methods.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn quat_conj_rotate(q: Quat, n: Vec3) -> Vec3 {
    quat_rotate(Quat::new(q.w, -q.x, -q.y, -q.z), n)
}

/// Refreshes `c.points[..].gap` using `(q · local_b) · n == local_b · (q* · n)`,
/// rotating the contact normal once instead of rotating every contact point.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn refresh_fixed_a_gaps(c: &mut Constraint, pos_b: Vec3, q_b: Quat) {
    let normal = c.normal;
    let pos_n = dot(pos_b, normal);
    let n_local = if q_b == Quat::IDENTITY {
        normal
    } else {
        quat_conj_rotate(q_b, normal)
    };
    for i in 0..c.point_count {
        let p = &mut c.points[i];
        p.gap = (p.separation - dot(p.local_a, normal)) + pos_n + dot(p.local_b, n_local);
    }
}

/// One sweep over a ground/static contact (`c.a >= bodies.len()`) using
/// precomputed angular Jacobians `rb_x_n` and `dw_b`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn solve_fixed_a_sweep(
    c: &mut Constraint,
    sb: &mut SolverBody,
    movable_b: bool,
    inv_h: f64,
    soft: Option<&Softness>,
) {
    let normal = c.normal;
    let count = c.point_count;
    let mut total_n = 0.0;

    for k in 0..count {
        let i = if soft.is_some() { k } else { count - 1 - k };
        let p = c.points[i];
        let (bias, mass_scale, impulse_scale) = normal_bias(p.gap, inv_h, soft);
        let vn = dot(sb.v, normal) + dot(sb.w, p.rb_x_n);
        let delta = -p.normal_mass * mass_scale * (vn + bias) - impulse_scale * p.lambda_n;
        let new_lambda = (p.lambda_n + delta).max(0.0);
        let applied = new_lambda - p.lambda_n;
        c.points[i].lambda_n = new_lambda;
        c.points[i].max_lambda_n = p.max_lambda_n.max(new_lambda);
        total_n += new_lambda;
        if applied != 0.0 && movable_b {
            sb.v = add(sb.v, scale(normal, applied * sb.inv_mass));
            sb.w = add(sb.w, scale(p.dw_b, applied));
        }
    }

    let mu = if c.stuck {
        c.friction
    } else {
        c.friction_kinetic
    };
    let f = c.patch;
    if f.inv_det > 0.0 && (total_n > 0.0 || f.lambda.0 != 0.0 || f.lambda.1 != 0.0) {
        let v1 = dot(sb.v, c.t1) + dot(sb.w, f.rb_x_t1);
        let v2 = dot(sb.v, c.t2) + dot(sb.w, f.rb_x_t2);
        let (next, (a1, a2)) = friction_delta(&f, v1, v2, mu * total_n);
        c.patch.lambda = next;
        if (a1 != 0.0 || a2 != 0.0) && movable_b {
            sb.v = add(
                sb.v,
                scale(add(scale(c.t1, a1), scale(c.t2, a2)), sb.inv_mass),
            );
            sb.w = add(sb.w, add(scale(f.dw_b1, a1), scale(f.dw_b2, a2)));
        }
    }

    if f.twist_mass > 0.0 && f.twist_radius > 0.0 && (total_n > 0.0 || f.lambda_twist != 0.0) {
        let spin = dot(sb.w, normal);
        let max = mu * total_n * f.twist_radius;
        let new = simbiguity_math::clamp_f64(f.lambda_twist - spin * f.twist_mass, -max, max);
        let applied = new - f.lambda_twist;
        c.patch.lambda_twist = new;
        if applied != 0.0 && movable_b {
            sb.w = add(sb.w, scale(f.dw_twist_b, applied));
        }
    }
}

/// Runs all `substeps` for an isolated body whose only active constraint is
/// a single ground/static contact (`c.a >= bodies.len()`).
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn solve_isolated_fixed_a(
    c: &mut Constraint,
    b: &mut RigidBody,
    s: &mut SolverBody,
    h: f64,
    inv_h: f64,
    substeps: usize,
    iters: usize,
    soft: &Softness,
) {
    let mut sb = *s;
    let movable_b = sb.is_movable();
    let dynamic_b = !b.kinematic && !b.sleeping;
    let move_b = !b.sleeping || b.kinematic;
    let dv_force = scale(b.force, b.inv_mass * h);
    let has_torque = b.torque != Vec3::ZERO;
    let dw_torque = if has_torque {
        scale(sb.inv_inertia(b.torque), h)
    } else {
        Vec3::ZERO
    };
    let normal = c.normal;
    let t1 = c.t1;
    let t2 = c.t2;
    refresh_fixed_a_gaps(c, b.position, b.orientation);

    for _ in 0..substeps {
        if dynamic_b {
            sb.v = add(sb.v, dv_force);
            if has_torque {
                sb.w = add(sb.w, dw_torque);
            }
        }
        if movable_b {
            let mut sum_n = 0.0;
            for p in c.points() {
                if p.lambda_n != 0.0 {
                    sum_n += p.lambda_n;
                    sb.w = add(sb.w, scale(p.dw_b, p.lambda_n));
                }
            }
            if sum_n != 0.0 {
                sb.v = add(sb.v, scale(normal, sum_n * sb.inv_mass));
            }
            let f = c.patch;
            if f.lambda.0 != 0.0 || f.lambda.1 != 0.0 {
                sb.v = add(
                    sb.v,
                    scale(
                        add(scale(t1, f.lambda.0), scale(t2, f.lambda.1)),
                        sb.inv_mass,
                    ),
                );
                sb.w = add(
                    sb.w,
                    add(scale(f.dw_b1, f.lambda.0), scale(f.dw_b2, f.lambda.1)),
                );
            }
            if f.lambda_twist != 0.0 {
                sb.w = add(sb.w, scale(f.dw_twist_b, f.lambda_twist));
            }
        }
        for _ in 0..iters {
            solve_fixed_a_sweep(c, &mut sb, movable_b, inv_h, Some(soft));
        }
        if move_b {
            b.position = add(b.position, scale(sb.v, h));
            if sb.w != Vec3::ZERO {
                b.angular_velocity = sb.w;
                b.step_gyroscopic(h);
                sb.w = b.angular_velocity;
            } else {
                b.angular_velocity = Vec3::ZERO;
            }
            refresh_fixed_a_gaps(c, b.position, b.orientation);
        }
        for _ in 0..iters {
            solve_fixed_a_sweep(c, &mut sb, movable_b, inv_h, None);
        }
        let mut total_n = 0.0;
        for p in c.points() {
            total_n += p.lambda_n;
        }
        if total_n > 0.0 {
            let f = c.patch;
            let v1 = dot(sb.v, t1) + dot(sb.w, f.rb_x_t1);
            let v2 = dot(sb.v, t2) + dot(sb.w, f.rb_x_t2);
            let spin_slip = dot(sb.w, normal).abs() * f.twist_radius;
            c.stuck = v1 * v1 + v2 * v2 <= SLIP_SPEED_THRESHOLD * SLIP_SPEED_THRESHOLD
                && spin_slip <= SLIP_SPEED_THRESHOLD;
        }
    }
    *s = sb;
}
