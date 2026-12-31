//! 2-wide `F64x2` SIMD substep solver for pairs of independent isolated
//! 4-point ground/static bodies.

use simbiguity_math::simd::Mask64x2;
use simbiguity_math::{F64x2, Quat, Vec3};

use crate::contacts::MAX_MANIFOLD_POINTS;
use crate::impulse::{Constraint, Softness, SolverBody, SLIP_SPEED_THRESHOLD};
use crate::rigid::RigidBody;
use crate::vec_inline::{
    dot, integrate_orientation_x2, pack_quats, quat_conj_rotate_x2, scale, unpack_quats, Vec3x2,
};

#[derive(Clone, Copy)]
struct PackedPair {
    normal: Vec3x2,
    t1: Vec3x2,
    t2: Vec3x2,
    v: Vec3x2,
    w: Vec3x2,
    pos: Vec3x2,
    q: [F64x2; 4],
    n_inv_m: Vec3x2,
    t1_inv_m: Vec3x2,
    t2_inv_m: Vec3x2,
    movable: Mask64x2,
    move_mask: Mask64x2,
    dv_force: Vec3x2,
    dw_torque: Vec3x2,
    has_torque: bool,
    sym_both: bool,
    local_b: [Vec3x2; MAX_MANIFOLD_POINTS],
    sep_minus_a: [F64x2; MAX_MANIFOLD_POINTS],
    rb_x_n: [Vec3x2; MAX_MANIFOLD_POINTS],
    dw_b: [Vec3x2; MAX_MANIFOLD_POINTS],
    neg_normal_mass: [F64x2; MAX_MANIFOLD_POINTS],
    neg_normal_mass_soft: [F64x2; MAX_MANIFOLD_POINTS],
    lambda_n: [F64x2; MAX_MANIFOLD_POINTS],
    max_lambda_n: [F64x2; MAX_MANIFOLD_POINTS],
    gap: [F64x2; MAX_MANIFOLD_POINTS],
    rb_x_t1: Vec3x2,
    rb_x_t2: Vec3x2,
    dw_b1: Vec3x2,
    dw_b2: Vec3x2,
    dw_twist_b: Vec3x2,
    f11: F64x2,
    f12: F64x2,
    f22: F64x2,
    has_det: Mask64x2,
    l1: F64x2,
    l2: F64x2,
    twist_mass: F64x2,
    twist_radius: F64x2,
    has_twist: Mask64x2,
    lambda_twist: F64x2,
    mu_static: F64x2,
    mu_kinetic: F64x2,
    stuck: Mask64x2,
}

impl PackedPair {
    #[allow(clippy::too_many_arguments)]
    fn pack(
        c0: &Constraint,
        c1: &Constraint,
        b0: &RigidBody,
        b1: &RigidBody,
        s0: &SolverBody,
        s1: &SolverBody,
        h: f64,
        soft: &Softness,
    ) -> Self {
        let zero = F64x2::splat(0.0);
        let z3 = Vec3x2::new(Vec3::ZERO, Vec3::ZERO);
        let dv = |b: &RigidBody| {
            if !b.kinematic && !b.sleeping {
                scale(b.force, b.inv_mass * h)
            } else {
                Vec3::ZERO
            }
        };
        let dw = |b: &RigidBody, s: &SolverBody| {
            if !b.kinematic && !b.sleeping && b.torque != Vec3::ZERO {
                scale(s.inv_inertia(b.torque), h)
            } else {
                Vec3::ZERO
            }
        };
        let is_sym = |b: &RigidBody| {
            let i = b.inv_inertia_body;
            i.x == i.y && i.y == i.z
        };
        let movable = Mask64x2::from_bools([s0.is_movable(), s1.is_movable()]);
        let inv_mass = F64x2::select(movable, F64x2::new(s0.inv_mass, s1.inv_mass), zero);
        let normal = Vec3x2::new(c0.normal, c1.normal);
        let t1 = Vec3x2::new(c0.t1, c1.t1);
        let t2 = Vec3x2::new(c0.t2, c1.t2);
        let mov_scale = F64x2::select(movable, F64x2::splat(1.0), zero);
        let m_soft = F64x2::splat(soft.mass_scale);
        let (mut local_b, mut sep_minus_a, mut rb_x_n, mut dw_b) =
            ([z3; 4], [zero; 4], [z3; 4], [z3; 4]);
        let (mut neg_normal_mass, mut neg_normal_mass_soft) = ([zero; 4], [zero; 4]);
        let (mut lambda_n, mut max_lambda_n) = ([zero; 4], [zero; 4]);
        for i in 0..MAX_MANIFOLD_POINTS {
            let (p0, p1) = (c0.points[i], c1.points[i]);
            local_b[i] = Vec3x2::new(p0.local_b, p1.local_b);
            sep_minus_a[i] = F64x2::new(
                p0.separation - dot(p0.local_a, c0.normal),
                p1.separation - dot(p1.local_a, c1.normal),
            );
            rb_x_n[i] = Vec3x2::new(p0.rb_x_n, p1.rb_x_n);
            dw_b[i] = Vec3x2::new(p0.dw_b, p1.dw_b).scale(mov_scale);
            let nm = F64x2::new(p0.normal_mass, p1.normal_mass);
            neg_normal_mass[i] = zero - nm;
            neg_normal_mass_soft[i] = (zero - nm) * m_soft;
            lambda_n[i] = F64x2::new(p0.lambda_n, p1.lambda_n);
            max_lambda_n[i] = F64x2::new(p0.max_lambda_n, p1.max_lambda_n);
        }
        let (f0, f1) = (c0.patch, c1.patch);
        let inv_det = F64x2::new(f0.inv_det, f1.inv_det);
        Self {
            normal,
            t1,
            t2,
            v: Vec3x2::new(s0.v, s1.v),
            w: Vec3x2::new(s0.w, s1.w),
            pos: Vec3x2::new(b0.position, b1.position),
            q: pack_quats(b0.orientation, b1.orientation),
            n_inv_m: normal.scale(inv_mass),
            t1_inv_m: t1.scale(inv_mass),
            t2_inv_m: t2.scale(inv_mass),
            movable,
            move_mask: Mask64x2::from_bools([
                !b0.sleeping || b0.kinematic,
                !b1.sleeping || b1.kinematic,
            ]),
            dv_force: Vec3x2::new(dv(b0), dv(b1)),
            dw_torque: Vec3x2::new(dw(b0, s0), dw(b1, s1)),
            has_torque: b0.torque != Vec3::ZERO || b1.torque != Vec3::ZERO,
            sym_both: is_sym(b0) && is_sym(b1),
            local_b,
            sep_minus_a,
            rb_x_n,
            dw_b,
            neg_normal_mass,
            neg_normal_mass_soft,
            lambda_n,
            max_lambda_n,
            gap: [zero; 4],
            rb_x_t1: Vec3x2::new(f0.rb_x_t1, f1.rb_x_t1),
            rb_x_t2: Vec3x2::new(f0.rb_x_t2, f1.rb_x_t2),
            dw_b1: Vec3x2::new(f0.dw_b1, f1.dw_b1).scale(mov_scale),
            dw_b2: Vec3x2::new(f0.dw_b2, f1.dw_b2).scale(mov_scale),
            dw_twist_b: Vec3x2::new(f0.dw_twist_b, f1.dw_twist_b).scale(mov_scale),
            f11: (zero - F64x2::new(f0.k.2, f1.k.2)) * inv_det,
            f12: F64x2::new(f0.k.1, f1.k.1) * inv_det,
            f22: (zero - F64x2::new(f0.k.0, f1.k.0)) * inv_det,
            has_det: Mask64x2::from_bools([f0.inv_det > 0.0, f1.inv_det > 0.0]),
            l1: F64x2::new(f0.lambda.0, f1.lambda.0),
            l2: F64x2::new(f0.lambda.1, f1.lambda.1),
            twist_mass: F64x2::new(f0.twist_mass, f1.twist_mass),
            twist_radius: F64x2::new(f0.twist_radius, f1.twist_radius),
            has_twist: Mask64x2::from_bools([
                f0.twist_mass > 0.0 && f0.twist_radius > 0.0,
                f1.twist_mass > 0.0 && f1.twist_radius > 0.0,
            ]),
            lambda_twist: F64x2::new(f0.lambda_twist, f1.lambda_twist),
            mu_static: F64x2::new(c0.friction, c1.friction),
            mu_kinetic: F64x2::new(c0.friction_kinetic, c1.friction_kinetic),
            stuck: Mask64x2::from_bools([c0.stuck, c1.stuck]),
        }
    }

    #[inline(always)]
    fn refresh_gaps(&mut self) {
        let pos_n = self.pos.dot(self.normal);
        let n_local = quat_conj_rotate_x2(self.q, self.normal);
        for i in 0..MAX_MANIFOLD_POINTS {
            self.gap[i] = self.sep_minus_a[i] + pos_n + self.local_b[i].dot(n_local);
        }
    }

    #[inline(always)]
    fn apply_forces_and_warm_start(&mut self) {
        self.v = self.v.add(self.dv_force);
        if self.has_torque {
            self.w = self.w.add(self.dw_torque);
        }
        if self.movable.any() {
            let sum_n = self.lambda_n[0] + self.lambda_n[1] + self.lambda_n[2] + self.lambda_n[3];
            self.v = self.v.add(self.n_inv_m.scale(sum_n));
            for i in 0..MAX_MANIFOLD_POINTS {
                self.w = self.w.add(self.dw_b[i].scale(self.lambda_n[i]));
            }
            self.v = self
                .v
                .add(self.t1_inv_m.scale(self.l1))
                .add(self.t2_inv_m.scale(self.l2));
            self.w = self
                .w
                .add(self.dw_b1.scale(self.l1))
                .add(self.dw_b2.scale(self.l2))
                .add(self.dw_twist_b.scale(self.lambda_twist));
        }
    }

    #[inline(always)]
    fn advance_pose(
        &mut self,
        b0: &mut RigidBody,
        b1: &mut RigidBody,
        h: f64,
        step_h: F64x2,
        half_step: F64x2,
    ) {
        if self.move_mask.any() {
            self.pos = self.pos.add(self.v.scale(step_h));
            if self.sym_both {
                integrate_orientation_x2(&mut self.q, self.w, half_step);
            } else {
                step_asymmetric_gyro(self, b0, b1, h);
            }
            self.refresh_gaps();
        }
    }

    #[inline(always)]
    fn sweep_point(&mut self, i: usize, inv_h: F64x2, soft: Option<&Softness>) -> F64x2 {
        let zero = F64x2::splat(0.0);
        let gap = self.gap[i];
        let pos_gap = gap.gt(zero);
        let vn = self.v.dot(self.normal) + self.w.dot(self.rb_x_n[i]);
        let old_l = self.lambda_n[i];
        let delta = match soft {
            Some(s) => {
                let bias = F64x2::select(
                    pos_gap,
                    gap * inv_h,
                    (F64x2::splat(s.bias_rate) * gap)
                        .max(F64x2::splat(-crate::solver::MAX_PUSH_SPEED)),
                );
                let nm = F64x2::select(
                    pos_gap,
                    self.neg_normal_mass[i],
                    self.neg_normal_mass_soft[i],
                );
                let is = F64x2::select(pos_gap, zero, F64x2::splat(s.impulse_scale));
                nm * (vn + bias) - is * old_l
            }
            None => {
                let bias = F64x2::select(pos_gap, gap * inv_h, zero);
                self.neg_normal_mass[i] * (vn + bias)
            }
        };
        let new_l = (old_l + delta).max(zero);
        let applied = new_l - old_l;
        self.lambda_n[i] = new_l;
        self.max_lambda_n[i] = self.max_lambda_n[i].max(new_l);
        self.v = self.v.add(self.n_inv_m.scale(applied));
        self.w = self.w.add(self.dw_b[i].scale(applied));
        new_l
    }

    #[inline(always)]
    fn sweep_friction(&mut self, total_n: F64x2) {
        let zero = F64x2::splat(0.0);
        let mu = F64x2::select(self.stuck, self.mu_static, self.mu_kinetic);
        if self.has_det.any() {
            let v1 = self.v.dot(self.t1) + self.w.dot(self.rb_x_t1);
            let v2 = self.v.dot(self.t2) + self.w.dot(self.rb_x_t2);
            let mut l1 = self.l1 + self.f11 * v1 + self.f12 * v2;
            let mut l2 = self.l2 + self.f22 * v2 + self.f12 * v1;
            let max_f = mu * total_n;
            let len2 = l1 * l1 + l2 * l2;
            let over = len2.gt(max_f * max_f);
            if over.any() {
                let len = len2.sqrt();
                let s = F64x2::select(len.gt(zero), max_f / len, zero);
                l1 = F64x2::select(over, l1 * s, l1);
                l2 = F64x2::select(over, l2 * s, l2);
            }
            let next_l1 = F64x2::select(self.has_det, l1, self.l1);
            let next_l2 = F64x2::select(self.has_det, l2, self.l2);
            let a1 = next_l1 - self.l1;
            let a2 = next_l2 - self.l2;
            self.l1 = next_l1;
            self.l2 = next_l2;
            self.v = self
                .v
                .add(self.t1_inv_m.scale(a1))
                .add(self.t2_inv_m.scale(a2));
            self.w = self.w.add(self.dw_b1.scale(a1)).add(self.dw_b2.scale(a2));
        }
        if self.has_twist.any() {
            let spin = self.w.dot(self.normal);
            let max_t = mu * total_n * self.twist_radius;
            let clamped = (self.lambda_twist - spin * self.twist_mass).clamp(zero - max_t, max_t);
            let next_lt = F64x2::select(self.has_twist, clamped, self.lambda_twist);
            let applied = next_lt - self.lambda_twist;
            self.lambda_twist = next_lt;
            self.w = self.w.add(self.dw_twist_b.scale(applied));
        }
    }

    #[inline(always)]
    fn sweep(&mut self, inv_h: F64x2, soft: Option<&Softness>) {
        let mut total_n = F64x2::splat(0.0);
        let order = if soft.is_some() {
            [0usize, 1, 2, 3]
        } else {
            [3usize, 2, 1, 0]
        };
        for i in order {
            total_n += self.sweep_point(i, inv_h, soft);
        }
        self.sweep_friction(total_n);
    }

    #[inline(always)]
    fn update_stick_slip(&mut self, slip_thresh: F64x2, slip_thresh2: F64x2) {
        let zero = F64x2::splat(0.0);
        let total_n = self.lambda_n[0] + self.lambda_n[1] + self.lambda_n[2] + self.lambda_n[3];
        let active = total_n.gt(zero);
        if active.any() {
            let v1 = self.v.dot(self.t1) + self.w.dot(self.rb_x_t1);
            let v2 = self.v.dot(self.t2) + self.w.dot(self.rb_x_t2);
            let spin_slip = self.w.dot(self.normal).abs() * self.twist_radius;
            let now_stuck = (v1 * v1 + v2 * v2).le(slip_thresh2) & spin_slip.le(slip_thresh);
            let [a0, a1] = active.to_bools();
            let [s_old0, s_old1] = self.stuck.to_bools();
            let [s_new0, s_new1] = now_stuck.to_bools();
            self.stuck = Mask64x2::from_bools([
                if a0 { s_new0 } else { s_old0 },
                if a1 { s_new1 } else { s_old1 },
            ]);
        }
    }

    fn unpack(
        &self,
        c0: &mut Constraint,
        c1: &mut Constraint,
        b0: &mut RigidBody,
        b1: &mut RigidBody,
        s0: &mut SolverBody,
        s1: &mut SolverBody,
    ) {
        let ((v0, v1), (w0, w1), (p0, p1)) = (self.v.unpack(), self.w.unpack(), self.pos.unpack());
        let (q0, q1) = unpack_quats(self.q);
        let [m0, m1] = self.move_mask.to_bools();
        if m0 {
            (b0.position, b0.orientation, b0.angular_velocity) = (p0, q0, w0);
        }
        if m1 {
            (b1.position, b1.orientation, b1.angular_velocity) = (p1, q1, w1);
        }
        (s0.v, s0.w, s1.v, s1.w) = (v0, w0, v1, w1);
        for i in 0..MAX_MANIFOLD_POINTS {
            (c0.points[i].lambda_n, c1.points[i].lambda_n) = self.lambda_n[i].to_array().into();
            (c0.points[i].max_lambda_n, c1.points[i].max_lambda_n) =
                self.max_lambda_n[i].to_array().into();
            (c0.points[i].gap, c1.points[i].gap) = self.gap[i].to_array().into();
        }
        let [pl10, pl11] = self.l1.to_array();
        let [pl20, pl21] = self.l2.to_array();
        (c0.patch.lambda, c1.patch.lambda) = ((pl10, pl20), (pl11, pl21));
        (c0.patch.lambda_twist, c1.patch.lambda_twist) = self.lambda_twist.to_array().into();
        (c0.stuck, c1.stuck) = self.stuck.to_bools().into();
    }
}

/// Steps two independent isolated 4-point ground/static bodies in lockstep
/// using 2-wide `F64x2` SIMD across all `substeps`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn solve_isolated_fixed_a_4pt_x2(
    c0: &mut Constraint,
    c1: &mut Constraint,
    b0: &mut RigidBody,
    b1: &mut RigidBody,
    s0: &mut SolverBody,
    s1: &mut SolverBody,
    h: f64,
    inv_h: f64,
    substeps: usize,
    iters: usize,
    soft: &Softness,
) {
    let mut p = PackedPair::pack(c0, c1, b0, b1, s0, s1, h, soft);
    let zero = F64x2::splat(0.0);
    let step_h = F64x2::select(p.move_mask, F64x2::splat(h), zero);
    let half_step = F64x2::select(p.move_mask, F64x2::splat(0.5 * h), zero);
    let inv_h_v = F64x2::splat(inv_h);
    let slip_thresh = F64x2::splat(SLIP_SPEED_THRESHOLD);
    let slip_thresh2 = F64x2::splat(SLIP_SPEED_THRESHOLD * SLIP_SPEED_THRESHOLD);
    p.refresh_gaps();

    for _ in 0..substeps {
        p.apply_forces_and_warm_start();
        for _ in 0..iters {
            p.sweep(inv_h_v, Some(soft));
        }
        p.advance_pose(b0, b1, h, step_h, half_step);
        for _ in 0..iters {
            p.sweep(inv_h_v, None);
        }
        p.update_stick_slip(slip_thresh, slip_thresh2);
    }

    p.unpack(c0, c1, b0, b1, s0, s1);
}

#[inline(always)]
fn sweep_interleaved(
    p0: &mut PackedPair,
    p1: &mut PackedPair,
    inv_h: F64x2,
    soft: Option<&Softness>,
) {
    let mut n0 = F64x2::splat(0.0);
    let mut n1 = F64x2::splat(0.0);
    let order = if soft.is_some() {
        [0usize, 1, 2, 3]
    } else {
        [3usize, 2, 1, 0]
    };
    for i in order {
        n0 += p0.sweep_point(i, inv_h, soft);
        n1 += p1.sweep_point(i, inv_h, soft);
    }
    p0.sweep_friction(n0);
    p1.sweep_friction(n1);
}

/// Steps four independent isolated 4-point ground/static bodies in interleaved
/// `2 × F64x2` lockstep so two independent FP dependency chains overlap across
/// execution ports.
#[allow(clippy::too_many_arguments)]
pub(crate) fn solve_isolated_fixed_a_4pt_x4(
    cs: [&mut Constraint; 4],
    bs: [&mut RigidBody; 4],
    ss: [&mut SolverBody; 4],
    h: f64,
    inv_h: f64,
    substeps: usize,
    iters: usize,
    soft: &Softness,
) {
    let ([c0, c1, c2, c3], [b0, b1, b2, b3], [s0, s1, s2, s3]) = (cs, bs, ss);
    let mut p0 = PackedPair::pack(c0, c1, b0, b1, s0, s1, h, soft);
    let mut p1 = PackedPair::pack(c2, c3, b2, b3, s2, s3, h, soft);
    let zero = F64x2::splat(0.0);
    let step_h0 = F64x2::select(p0.move_mask, F64x2::splat(h), zero);
    let step_h1 = F64x2::select(p1.move_mask, F64x2::splat(h), zero);
    let half_h0 = F64x2::select(p0.move_mask, F64x2::splat(0.5 * h), zero);
    let half_h1 = F64x2::select(p1.move_mask, F64x2::splat(0.5 * h), zero);
    let inv_h_v = F64x2::splat(inv_h);
    let slip_thresh = F64x2::splat(SLIP_SPEED_THRESHOLD);
    let slip_thresh2 = F64x2::splat(SLIP_SPEED_THRESHOLD * SLIP_SPEED_THRESHOLD);
    p0.refresh_gaps();
    p1.refresh_gaps();

    for _ in 0..substeps {
        p0.apply_forces_and_warm_start();
        p1.apply_forces_and_warm_start();
        for _ in 0..iters {
            sweep_interleaved(&mut p0, &mut p1, inv_h_v, Some(soft));
        }
        p0.advance_pose(b0, b1, h, step_h0, half_h0);
        p1.advance_pose(b2, b3, h, step_h1, half_h1);
        for _ in 0..iters {
            sweep_interleaved(&mut p0, &mut p1, inv_h_v, None);
        }
        p0.update_stick_slip(slip_thresh, slip_thresh2);
        p1.update_stick_slip(slip_thresh, slip_thresh2);
    }

    p0.unpack(c0, c1, b0, b1, s0, s1);
    p1.unpack(c2, c3, b2, b3, s2, s3);
}

#[inline(never)]
fn step_asymmetric_gyro(p: &mut PackedPair, b0: &mut RigidBody, b1: &mut RigidBody, h: f64) {
    let ((w0, w1), (q0, q1), [m0, m1]) = (p.w.unpack(), unpack_quats(p.q), p.move_mask.to_bools());
    let step_one = |moving: bool, w: Vec3, q: Quat, b: &mut RigidBody| -> Vec3 {
        if !moving {
            return w;
        }
        b.orientation = q;
        b.angular_velocity = w;
        if w != Vec3::ZERO {
            b.step_gyroscopic(h);
        }
        b.angular_velocity
    };
    p.w = Vec3x2::new(step_one(m0, w0, q0, b0), step_one(m1, w1, q1, b1));
    p.q = pack_quats(b0.orientation, b1.orientation);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contacts::collide_half_space;
    use crate::impulse::{new_constraint, prepare, solve_isolated_fixed_a};
    use crate::solver::{ContactCache, CONTACT_DAMPING_RATIO, CONTACT_HERTZ};

    fn make_solver_body(b: &RigidBody) -> SolverBody {
        SolverBody {
            v: b.linear_velocity,
            w: b.angular_velocity,
            inv_mass: b.inv_mass,
            axes: crate::joint_rows::body_axes(b.orientation),
            inv_i: b.inv_inertia_body,
        }
    }

    /// Verifies that the 2-wide `F64x2` isolated ground solver matches the
    /// scalar `solve_isolated_fixed_a` path across both symmetric sliding cubes
    /// and asymmetric spinning keys.
    #[test]
    fn solve_isolated_fixed_a_4pt_x2_matches_scalar_path() {
        let mut b0_s =
            RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::new(0.0, 0.1, 0.0)).unwrap();
        b0_s.force = Vec3::new(0.0, -9.81, 0.0);
        b0_s.linear_velocity = Vec3::new(0.25, -0.1, -0.15);

        let mut b1_s = RigidBody::new_box(
            0.045,
            Vec3::new(0.03, 0.0015, 0.01),
            Vec3::new(1.0, 0.0015, 0.5),
        )
        .unwrap();
        b1_s.force = Vec3::new(0.0, -0.045 * 9.81, 0.0);
        b1_s.linear_velocity = Vec3::new(-0.4, -0.2, 0.3);
        b1_s.angular_velocity = Vec3::new(0.1, 4.0, -0.2);

        let bodies_init = [b0_s.clone(), b1_s.clone()];
        let m0 = collide_half_space(Vec3::Y, 0.0, &b0_s.core(), 0.02).unwrap();
        let m1 = collide_half_space(Vec3::Y, 0.0, &b1_s.core(), 0.02).unwrap();
        let mut c0_s = new_constraint(2, 0, (u32::MAX, 0, 0), m0, (0.5, 0.375), 0.1);
        let mut c1_s = new_constraint(2, 1, (u32::MAX, 1, 0), m1, (0.4, 0.3), 0.2);
        let solver_init = [
            make_solver_body(&b0_s),
            make_solver_body(&b1_s),
            SolverBody::FIXED,
        ];
        let cache = ContactCache::default();
        prepare(&mut c0_s, &bodies_init, &solver_init, &cache);
        prepare(&mut c1_s, &bodies_init, &solver_init, &cache);

        let (mut b0_v, mut b1_v) = (b0_s.clone(), b1_s.clone());
        let (mut c0_v, mut c1_v) = (c0_s.clone(), c1_s.clone());
        let (mut s0_s, mut s1_s) = (solver_init[0], solver_init[1]);
        let (mut s0_v, mut s1_v) = (solver_init[0], solver_init[1]);

        let h = 1.0 / (60.0 * 12.0);
        let soft = Softness::new(CONTACT_HERTZ.min(0.25 / h), CONTACT_DAMPING_RATIO, h);
        solve_isolated_fixed_a(&mut c0_s, &mut b0_s, &mut s0_s, h, 1.0 / h, 12, 2, &soft);
        solve_isolated_fixed_a(&mut c1_s, &mut b1_s, &mut s1_s, h, 1.0 / h, 12, 2, &soft);
        solve_isolated_fixed_a_4pt_x2(
            &mut c0_v,
            &mut c1_v,
            &mut b0_v,
            &mut b1_v,
            &mut s0_v,
            &mut s1_v,
            h,
            1.0 / h,
            12,
            2,
            &soft,
        );

        assert!((b0_s.position - b0_v.position).length() < 1e-12);
        assert!((b1_s.position - b1_v.position).length() < 1e-12);
        assert!((s0_s.v - s0_v.v).length() < 1e-12);
        assert!((s1_s.v - s1_v.v).length() < 1e-12);
        assert!((s0_s.w - s0_v.w).length() < 1e-12);
        assert!((s1_s.w - s1_v.w).length() < 1e-12);
        assert_eq!(c0_s.stuck, c0_v.stuck);
        assert_eq!(c1_s.stuck, c1_v.stuck);
    }

    /// Verifies that the 4-body interleaved `2 × F64x2` isolated ground solver
    /// matches the scalar `solve_isolated_fixed_a` path across symmetric,
    /// asymmetric spinning, and resting bodies.
    #[test]
    fn solve_isolated_fixed_a_4pt_x4_matches_scalar_path() {
        let mut bs_s = [
            RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::new(0.0, 0.1, 0.0)).unwrap(),
            RigidBody::new_box(
                0.045,
                Vec3::new(0.03, 0.0015, 0.01),
                Vec3::new(1.0, 0.0015, 0.5),
            )
            .unwrap(),
            RigidBody::new_box(2.0, Vec3::new(0.15, 0.15, 0.15), Vec3::new(2.0, 0.15, 0.0))
                .unwrap(),
            RigidBody::new_box(0.5, Vec3::new(0.08, 0.04, 0.12), Vec3::new(3.0, 0.04, 0.0))
                .unwrap(),
        ];
        bs_s[0].linear_velocity = Vec3::new(0.25, -0.1, -0.15);
        bs_s[1].linear_velocity = Vec3::new(-0.4, -0.2, 0.3);
        bs_s[1].angular_velocity = Vec3::new(0.1, 4.0, -0.2);
        bs_s[3].angular_velocity = Vec3::new(0.0, -2.5, 0.0);
        for b in &mut bs_s {
            b.force = Vec3::new(0.0, -9.81 * b.mass, 0.0);
        }

        let cache = ContactCache::default();
        let solver_init = [
            make_solver_body(&bs_s[0]),
            make_solver_body(&bs_s[1]),
            make_solver_body(&bs_s[2]),
            make_solver_body(&bs_s[3]),
            SolverBody::FIXED,
        ];
        let mut cs_s: [Constraint; 4] = core::array::from_fn(|i| {
            let m = collide_half_space(Vec3::Y, 0.0, &bs_s[i].core(), 0.02).unwrap();
            let mut c = new_constraint(4, i, (u32::MAX, i as u32, 0), m, (0.5, 0.375), 0.1);
            prepare(&mut c, &bs_s, &solver_init, &cache);
            c
        });

        let mut bs_v = bs_s.clone();
        let mut cs_v = cs_s.clone();
        let mut ss_s = [
            solver_init[0],
            solver_init[1],
            solver_init[2],
            solver_init[3],
        ];
        let mut ss_v = ss_s;

        let h = 1.0 / (60.0 * 12.0);
        let soft = Softness::new(CONTACT_HERTZ.min(0.25 / h), CONTACT_DAMPING_RATIO, h);
        for i in 0..4 {
            solve_isolated_fixed_a(
                &mut cs_s[i],
                &mut bs_s[i],
                &mut ss_s[i],
                h,
                1.0 / h,
                12,
                2,
                &soft,
            );
        }
        let [c0, c1, c2, c3] = &mut cs_v;
        let [b0, b1, b2, b3] = &mut bs_v;
        let [s0, s1, s2, s3] = &mut ss_v;
        solve_isolated_fixed_a_4pt_x4(
            [c0, c1, c2, c3],
            [b0, b1, b2, b3],
            [s0, s1, s2, s3],
            h,
            1.0 / h,
            12,
            2,
            &soft,
        );

        for i in 0..4 {
            assert!((bs_s[i].position - bs_v[i].position).length() < 1e-12);
            assert!((ss_s[i].v - ss_v[i].v).length() < 1e-12);
            assert!((ss_s[i].w - ss_v[i].w).length() < 1e-12);
            assert_eq!(cs_s[i].stuck, cs_v[i].stuck);
        }
    }
}
