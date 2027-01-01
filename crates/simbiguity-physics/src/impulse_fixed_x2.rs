//! 2-wide `F64x2` SIMD substep solver for pairs of independent isolated
//! 4-point ground/static bodies.

use simbiguity_math::simd::Mask64x2;
use simbiguity_math::F64x2;

use crate::contacts::MAX_MANIFOLD_POINTS;
use crate::impulse::{Constraint, Softness, SolverBody, SLIP_SPEED_THRESHOLD};
use crate::impulse_fixed_x2_pack::PackedPair;
use crate::rigid::RigidBody;
use crate::vec_inline::Vec3x2;

impl PackedPair {
    #[inline(always)]
    fn inv_inertia(&self, x: Vec3x2, zero: F64x2) -> Vec3x2 {
        let [c0, c1, c2] = self.axes;
        c0.scale(self.inv_i.x * c0.dot_zero(x, zero))
            .add(c1.scale(self.inv_i.y * c1.dot_zero(x, zero)))
            .add(c2.scale(self.inv_i.z * c2.dot_zero(x, zero)))
    }

    #[inline(always)]
    fn apply_impulse(&mut self, active: Mask64x2, rb: Vec3x2, j: Vec3x2, zero: F64x2) {
        let v_next = self.v.add(j.scale(self.inv_mass));
        let w_next = self.w.add(self.inv_inertia(rb.cross(j), zero));
        self.v = Vec3x2::select(active, v_next, self.v);
        self.w = Vec3x2::select(active, w_next, self.w);
    }

    #[inline(always)]
    fn apply_normal_impulse<const FAST_GROUND: bool>(
        &mut self,
        active: Mask64x2,
        rb: Vec3x2,
        applied: F64x2,
        zero: F64x2,
    ) {
        if FAST_GROUND {
            let jz = zero * applied * self.inv_mass;
            let v_next = Vec3x2 {
                x: self.v.x + jz,
                y: self.v.y + applied * self.inv_mass,
                z: self.v.z + jz,
            };
            let tx = -(rb.z * applied);
            let tz = rb.x * applied;
            let [c0, c1, c2] = self.axes;
            let dw = c0
                .scale(self.inv_i.x * ((zero + c0.x * tx) + c0.z * tz))
                .add(c1.scale(self.inv_i.y * ((zero + c1.x * tx) + c1.z * tz)))
                .add(c2.scale(self.inv_i.z * ((zero + c2.x * tx) + c2.z * tz)));
            self.v = Vec3x2::select(active, v_next, self.v);
            self.w = Vec3x2::select(active, self.w.add(dw), self.w);
        } else {
            let j = self.normal.scale(applied);
            self.apply_impulse(active, rb, j, zero);
        }
    }

    #[inline(always)]
    fn apply_twist_impulse<const FAST_GROUND: bool>(
        &mut self,
        active: Mask64x2,
        applied: F64x2,
        zero: F64x2,
    ) {
        let dw = if FAST_GROUND {
            let [c0, c1, c2] = self.axes;
            c0.scale(self.inv_i.x * (zero + c0.y * applied))
                .add(c1.scale(self.inv_i.y * (zero + c1.y * applied)))
                .add(c2.scale(self.inv_i.z * (zero + c2.y * applied)))
        } else {
            self.inv_inertia(self.normal.scale(applied), zero)
        };
        self.w = Vec3x2::select(active, self.w.add(dw), self.w);
    }

    #[inline(always)]
    fn apply_forces_and_warm_start<const FAST_GROUND: bool>(&mut self) {
        let zero = F64x2::splat(0.0);
        if self.dynamic_mask.any() {
            self.v = Vec3x2::select(self.dynamic_mask, self.v.add(self.dv_force), self.v);
            if self.torque_mask.any() {
                self.w = Vec3x2::select(self.torque_mask, self.w.add(self.dw_torque), self.w);
            }
        }
        if self.movable.any() {
            for i in 0..MAX_MANIFOLD_POINTS {
                let active = self.movable & self.lambda_n[i].ne(zero);
                if active.any() {
                    self.apply_normal_impulse::<FAST_GROUND>(
                        active,
                        self.rb[i],
                        self.lambda_n[i],
                        zero,
                    );
                }
            }
            let f_active = self.movable & (self.l1.ne(zero) | self.l2.ne(zero));
            if f_active.any() {
                let j = self.t1.scale(self.l1).add(self.t2.scale(self.l2));
                self.apply_impulse(f_active, self.patch_rb, j, zero);
            }
            let t_active = self.movable & self.lambda_twist.ne(zero);
            if t_active.any() {
                self.apply_twist_impulse::<FAST_GROUND>(t_active, self.lambda_twist, zero);
            }
        }
    }

    #[inline(always)]
    fn sweep_point<const FAST_GROUND: bool>(
        &mut self,
        i: usize,
        inv_h: F64x2,
        soft: Option<&Softness>,
    ) -> F64x2 {
        let zero = F64x2::splat(0.0);
        let gap = self.gap[i];
        let pos_gap = gap.gt(zero);
        let vn = if FAST_GROUND {
            let rb = self.rb[i];
            zero + (self.v.y + (self.w.z * rb.x - self.w.x * rb.z))
        } else {
            self.v
                .add(self.w.cross(self.rb[i]))
                .dot_zero(self.normal, zero)
        };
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
                self.neg_normal_mass[i] * (vn + bias) - zero * old_l
            }
        };
        let new_l = (old_l + delta).max(zero);
        let applied = new_l - old_l;
        self.lambda_n[i] = new_l;
        self.max_lambda_n[i] = self.max_lambda_n[i].max(new_l);
        let active = self.movable & applied.ne(zero);
        if active.any() {
            self.apply_normal_impulse::<FAST_GROUND>(active, self.rb[i], applied, zero);
        }
        new_l
    }

    #[inline(always)]
    fn sweep_tangent_friction<const FAST_GROUND: bool>(
        &mut self,
        mu: F64x2,
        total_n: F64x2,
        zero: F64x2,
    ) {
        let f_cond = self.has_det & (total_n.gt(zero) | self.l1.ne(zero) | self.l2.ne(zero));
        if !f_cond.any() {
            return;
        }
        let (v1, v2) = if FAST_GROUND {
            let prb = self.patch_rb;
            let vr_x = self.v.x + (self.w.y * prb.z - self.w.z * prb.y);
            let vr_z = self.v.z + (self.w.x * prb.y - self.w.y * prb.x);
            (zero - vr_z, zero - vr_x)
        } else {
            let vr = self.v.add(self.w.cross(self.patch_rb));
            (vr.dot_zero(self.t1, zero), vr.dot_zero(self.t2, zero))
        };
        let d1 = -(self.k22 * v1 - self.k12 * v2) * self.inv_det;
        let d2 = -(self.k11 * v2 - self.k12 * v1) * self.inv_det;
        let mut l1 = self.l1 + d1;
        let mut l2 = self.l2 + d2;
        let max_f = mu * total_n;
        let len2 = l1 * l1 + l2 * l2;
        let over = len2.gt(max_f * max_f);
        if over.any() {
            let len = len2.sqrt();
            let s = F64x2::select(len.gt(zero), max_f / len, zero);
            l1 = F64x2::select(over, l1 * s, l1);
            l2 = F64x2::select(over, l2 * s, l2);
        }
        let next_l1 = F64x2::select(f_cond, l1, self.l1);
        let next_l2 = F64x2::select(f_cond, l2, self.l2);
        let a1 = next_l1 - self.l1;
        let a2 = next_l2 - self.l2;
        self.l1 = next_l1;
        self.l2 = next_l2;
        let apply_f = self.movable & f_cond & (a1.ne(zero) | a2.ne(zero));
        if apply_f.any() {
            let j = self.t1.scale(a1).add(self.t2.scale(a2));
            self.apply_impulse(apply_f, self.patch_rb, j, zero);
        }
    }

    #[inline(always)]
    fn sweep_twist_friction<const FAST_GROUND: bool>(
        &mut self,
        mu: F64x2,
        total_n: F64x2,
        zero: F64x2,
    ) {
        let t_cond = self.has_twist & (total_n.gt(zero) | self.lambda_twist.ne(zero));
        if !t_cond.any() {
            return;
        }
        let spin = if FAST_GROUND {
            zero + self.w.y
        } else {
            self.w.dot_zero(self.normal, zero)
        };
        let max_t = mu * total_n * self.twist_radius;
        let clamped = (self.lambda_twist - spin * self.twist_mass)
            .max(-max_t)
            .min(max_t);
        let next_lt = F64x2::select(t_cond, clamped, self.lambda_twist);
        let applied = next_lt - self.lambda_twist;
        self.lambda_twist = next_lt;
        let apply_t = self.movable & t_cond & applied.ne(zero);
        if apply_t.any() {
            self.apply_twist_impulse::<FAST_GROUND>(apply_t, applied, zero);
        }
    }

    #[inline(always)]
    fn sweep_friction<const FAST_GROUND: bool>(&mut self, total_n: F64x2) {
        let zero = F64x2::splat(0.0);
        let mu = F64x2::select(self.stuck, self.mu_static, self.mu_kinetic);
        self.sweep_tangent_friction::<FAST_GROUND>(mu, total_n, zero);
        self.sweep_twist_friction::<FAST_GROUND>(mu, total_n, zero);
    }

    #[inline(always)]
    fn sweep<const FAST_GROUND: bool>(&mut self, inv_h: F64x2, soft: Option<&Softness>) {
        let mut total_n = F64x2::splat(0.0);
        let order = if soft.is_some() {
            [0usize, 1, 2, 3]
        } else {
            [3usize, 2, 1, 0]
        };
        for i in order {
            total_n += self.sweep_point::<FAST_GROUND>(i, inv_h, soft);
        }
        self.sweep_friction::<FAST_GROUND>(total_n);
    }

    #[inline(always)]
    fn update_stick_slip<const FAST_GROUND: bool>(
        &mut self,
        slip_thresh: F64x2,
        slip_thresh2: F64x2,
    ) {
        let zero = F64x2::splat(0.0);
        let total_n =
            (((zero + self.lambda_n[0]) + self.lambda_n[1]) + self.lambda_n[2]) + self.lambda_n[3];
        let active = total_n.gt(zero);
        if active.any() {
            let (v1, v2) = if FAST_GROUND {
                let prb = self.patch_rb;
                let vr_x = self.v.x + (self.w.y * prb.z - self.w.z * prb.y);
                let vr_z = self.v.z + (self.w.x * prb.y - self.w.y * prb.x);
                (zero - vr_z, zero - vr_x)
            } else {
                let vr = self.v.add(self.w.cross(self.patch_rb));
                (vr.dot_zero(self.t1, zero), vr.dot_zero(self.t2, zero))
            };
            let spin_val = if FAST_GROUND {
                zero + self.w.y
            } else {
                self.w.dot_zero(self.normal, zero)
            };
            let spin_slip = spin_val.abs() * self.twist_radius;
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
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn run_pair_substeps<const FAST_GROUND: bool>(
    p: &mut PackedPair,
    b0: &mut RigidBody,
    b1: &mut RigidBody,
    h: f64,
    inv_h: f64,
    substeps: usize,
    iters: usize,
    soft: &Softness,
) {
    let zero = F64x2::splat(0.0);
    let step_h = F64x2::select(p.move_mask, F64x2::splat(h), zero);
    let half_step = F64x2::select(p.move_mask, F64x2::splat(0.5 * h), zero);
    let inv_h_v = F64x2::splat(inv_h);
    let slip_thresh = F64x2::splat(SLIP_SPEED_THRESHOLD);
    let slip_thresh2 = F64x2::splat(SLIP_SPEED_THRESHOLD * SLIP_SPEED_THRESHOLD);
    p.refresh_gaps::<FAST_GROUND>();

    for _ in 0..substeps {
        p.apply_forces_and_warm_start::<FAST_GROUND>();
        for _ in 0..iters {
            p.sweep::<FAST_GROUND>(inv_h_v, Some(soft));
        }
        p.advance_pose::<FAST_GROUND>(b0, b1, h, step_h, half_step);
        for _ in 0..iters {
            p.sweep::<FAST_GROUND>(inv_h_v, None);
        }
        p.update_stick_slip::<FAST_GROUND>(slip_thresh, slip_thresh2);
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
    if p.fast_ground {
        run_pair_substeps::<true>(&mut p, b0, b1, h, inv_h, substeps, iters, soft);
    } else {
        run_pair_substeps::<false>(&mut p, b0, b1, h, inv_h, substeps, iters, soft);
    }
    p.unpack(c0, c1, b0, b1, s0, s1);
}

#[inline(always)]
fn sweep_interleaved<const FAST_GROUND: bool>(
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
        n0 += p0.sweep_point::<FAST_GROUND>(i, inv_h, soft);
        n1 += p1.sweep_point::<FAST_GROUND>(i, inv_h, soft);
    }
    p0.sweep_friction::<FAST_GROUND>(n0);
    p1.sweep_friction::<FAST_GROUND>(n1);
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn run_quad_substeps<const FAST_GROUND: bool>(
    p0: &mut PackedPair,
    p1: &mut PackedPair,
    bs: [&mut RigidBody; 4],
    h: f64,
    inv_h: f64,
    substeps: usize,
    iters: usize,
    soft: &Softness,
) {
    let [b0, b1, b2, b3] = bs;
    let zero = F64x2::splat(0.0);
    let step_h0 = F64x2::select(p0.move_mask, F64x2::splat(h), zero);
    let step_h1 = F64x2::select(p1.move_mask, F64x2::splat(h), zero);
    let half_h0 = F64x2::select(p0.move_mask, F64x2::splat(0.5 * h), zero);
    let half_h1 = F64x2::select(p1.move_mask, F64x2::splat(0.5 * h), zero);
    let inv_h_v = F64x2::splat(inv_h);
    let slip_thresh = F64x2::splat(SLIP_SPEED_THRESHOLD);
    let slip_thresh2 = F64x2::splat(SLIP_SPEED_THRESHOLD * SLIP_SPEED_THRESHOLD);
    p0.refresh_gaps::<FAST_GROUND>();
    p1.refresh_gaps::<FAST_GROUND>();

    for _ in 0..substeps {
        p0.apply_forces_and_warm_start::<FAST_GROUND>();
        p1.apply_forces_and_warm_start::<FAST_GROUND>();
        for _ in 0..iters {
            sweep_interleaved::<FAST_GROUND>(p0, p1, inv_h_v, Some(soft));
        }
        p0.advance_pose::<FAST_GROUND>(b0, b1, h, step_h0, half_h0);
        p1.advance_pose::<FAST_GROUND>(b2, b3, h, step_h1, half_h1);
        for _ in 0..iters {
            sweep_interleaved::<FAST_GROUND>(p0, p1, inv_h_v, None);
        }
        p0.update_stick_slip::<FAST_GROUND>(slip_thresh, slip_thresh2);
        p1.update_stick_slip::<FAST_GROUND>(slip_thresh, slip_thresh2);
    }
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
    if p0.fast_ground && p1.fast_ground {
        run_quad_substeps::<true>(
            &mut p0,
            &mut p1,
            [b0, b1, b2, b3],
            h,
            inv_h,
            substeps,
            iters,
            soft,
        );
    } else {
        run_quad_substeps::<false>(
            &mut p0,
            &mut p1,
            [b0, b1, b2, b3],
            h,
            inv_h,
            substeps,
            iters,
            soft,
        );
    }
    p0.unpack(c0, c1, b0, b1, s0, s1);
    p1.unpack(c2, c3, b2, b3, s2, s3);
}

#[cfg(test)]
mod tests {
    use simbiguity_math::{Quat, Vec3};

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

    fn assert_vec_bits_eq(a: Vec3, b: Vec3) {
        assert_eq!(a.x.to_bits(), b.x.to_bits());
        assert_eq!(a.y.to_bits(), b.y.to_bits());
        assert_eq!(a.z.to_bits(), b.z.to_bits());
    }

    fn assert_quat_bits_eq(a: Quat, b: Quat) {
        assert_eq!(a.w.to_bits(), b.w.to_bits());
        assert_eq!(a.x.to_bits(), b.x.to_bits());
        assert_eq!(a.y.to_bits(), b.y.to_bits());
        assert_eq!(a.z.to_bits(), b.z.to_bits());
    }

    fn assert_state_bits_eq(
        b_s: &RigidBody,
        b_v: &RigidBody,
        s_s: &SolverBody,
        s_v: &SolverBody,
        c_s: &Constraint,
        c_v: &Constraint,
    ) {
        assert_vec_bits_eq(b_s.position, b_v.position);
        assert_quat_bits_eq(b_s.orientation, b_v.orientation);
        assert_vec_bits_eq(s_s.v, s_v.v);
        assert_vec_bits_eq(s_s.w, s_v.w);
        for i in 0..MAX_MANIFOLD_POINTS {
            assert_eq!(
                c_s.points[i].lambda_n.to_bits(),
                c_v.points[i].lambda_n.to_bits()
            );
            assert_eq!(
                c_s.points[i].max_lambda_n.to_bits(),
                c_v.points[i].max_lambda_n.to_bits()
            );
            assert_eq!(c_s.points[i].gap.to_bits(), c_v.points[i].gap.to_bits());
        }
        assert_eq!(c_s.patch.lambda.0.to_bits(), c_v.patch.lambda.0.to_bits());
        assert_eq!(c_s.patch.lambda.1.to_bits(), c_v.patch.lambda.1.to_bits());
        assert_eq!(
            c_s.patch.lambda_twist.to_bits(),
            c_v.patch.lambda_twist.to_bits()
        );
        assert_eq!(c_s.stuck, c_v.stuck);
    }

    /// Builds a box resting on a tilted plane (`normal`, `offset`) with an
    /// in-plane yaw so its bottom face yields a full 4-point manifold on a
    /// non-axis-aligned normal and rotated orientation.
    fn make_tilted_box_on_plane(
        mass: f64,
        half: Vec3,
        normal: Vec3,
        offset: f64,
        plane_pos: Vec3,
        yaw: f64,
    ) -> RigidBody {
        let axis = Vec3::Y.cross(normal);
        let angle = Vec3::Y.dot(normal).clamp(-1.0, 1.0).acos();
        let align = Quat::from_axis_angle(axis, angle);
        let orient = (Quat::from_axis_angle(normal, yaw) * align).normalize();
        let on_plane = plane_pos - normal * plane_pos.dot(normal);
        let pos = on_plane + normal * (offset + half.y - 5e-4);
        let mut b = RigidBody::new_box(mass, half, pos).unwrap();
        b.orientation = orient;
        b.force = Vec3::new(0.3 * mass, -9.81 * mass, -0.2 * mass);
        b
    }

    /// Verifies that the 2-wide `F64x2` isolated ground solver matches the
    /// scalar `solve_isolated_fixed_a` path bit-for-bit across both symmetric
    /// sliding cubes and asymmetric spinning keys.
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

        assert_state_bits_eq(&b0_s, &b0_v, &s0_s, &s0_v, &c0_s, &c0_v);
        assert_state_bits_eq(&b1_s, &b1_v, &s1_s, &s1_v, &c1_s, &c1_v);
    }

    /// Verifies that the 2-wide `F64x2` solver is strictly bit-identical to the
    /// scalar `solve_isolated_fixed_a` path for tilted 4-point box pairs across
    /// symmetric cubes, asymmetric spinning boxes with torque and warm-start
    /// impulses, and mixed moving/sleeping or identity/tilted lane pairs.
    #[test]
    fn solve_isolated_fixed_a_4pt_x2_tilted_pairs_match_scalar_bit_for_bit() {
        let normal = Vec3::new(0.23, 0.94, -0.25).normalize().unwrap();
        let offset = 0.15;
        let h = 1.0 / (60.0 * 12.0);
        let soft = Softness::new(CONTACT_HERTZ.min(0.25 / h), CONTACT_DAMPING_RATIO, h);

        // Pair 1: two symmetric tilted cubes with non-zero warm-start, torque,
        // sliding, and spin (exercises `sym_both == true` orientation path).
        let mut sym0 = make_tilted_box_on_plane(
            1.2,
            Vec3::new(0.11, 0.11, 0.11),
            normal,
            offset,
            Vec3::new(0.0, 0.0, 0.0),
            0.73,
        );
        sym0.linear_velocity = Vec3::new(0.35, -0.18, -0.27);
        sym0.angular_velocity = Vec3::new(0.15, 2.3, -0.4);
        sym0.torque = Vec3::new(0.02, -0.05, 0.01);

        let mut sym1 = make_tilted_box_on_plane(
            0.8,
            Vec3::new(0.09, 0.09, 0.09),
            normal,
            offset,
            Vec3::new(1.5, 0.0, -0.8),
            -1.17,
        );
        sym1.linear_velocity = Vec3::new(-0.12, -0.05, 0.19);
        sym1.angular_velocity = Vec3::ZERO;

        // Pair 2: two asymmetric tilted boxes with warm-start impulses and
        // distinct principal inertias (exercises `step_asymmetric_gyro`).
        let mut asym0 = make_tilted_box_on_plane(
            0.35,
            Vec3::new(0.14, 0.05, 0.08),
            normal,
            offset,
            Vec3::new(-1.2, 0.0, 0.7),
            0.41,
        );
        asym0.linear_velocity = Vec3::new(0.6, -0.22, 0.31);
        asym0.angular_velocity = Vec3::new(0.8, -3.5, 1.1);
        asym0.torque = Vec3::new(-0.01, 0.03, -0.02);

        let mut asym1 = make_tilted_box_on_plane(
            1.7,
            Vec3::new(0.07, 0.12, 0.19),
            normal,
            offset,
            Vec3::new(2.1, 0.0, 1.3),
            2.05,
        );
        asym1.linear_velocity = Vec3::new(-0.45, -0.08, -0.52);
        asym1.angular_velocity = Vec3::new(-0.3, 1.7, 0.5);

        // Pair 3: mixed lanes — identity-orientation cube vs tilted sleeping
        // cube (exercises `any_id && !all_id`, `move_mask`, `dynamic_mask`).
        let mut mix0 =
            RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::new(0.0, 0.0995, 0.0)).unwrap();
        mix0.force = Vec3::new(0.4, -9.81, -0.3);
        mix0.linear_velocity = Vec3::new(0.2, -0.05, 0.1);
        let mut mix1 = make_tilted_box_on_plane(
            1.0,
            Vec3::new(0.1, 0.1, 0.1),
            normal,
            offset,
            Vec3::new(3.0, 0.0, 0.0),
            0.9,
        );
        mix1.sleeping = true;

        let cases = [
            (sym0, sym1, normal, offset, normal, offset, true),
            (asym0, asym1, normal, offset, normal, offset, true),
            (mix0, mix1, Vec3::Y, 0.0, normal, offset, false),
        ];

        for (mut b0_s, mut b1_s, n0, d0, n1, d1, seed_warm_start) in cases {
            let bodies_init = [b0_s.clone(), b1_s.clone()];
            let m0 = collide_half_space(n0, d0, &b0_s.core(), 0.02).unwrap();
            let m1 = collide_half_space(n1, d1, &b1_s.core(), 0.02).unwrap();
            assert_eq!(m0.points.len(), MAX_MANIFOLD_POINTS);
            assert_eq!(m1.points.len(), MAX_MANIFOLD_POINTS);

            let mut c0_s = new_constraint(2, 0, (u32::MAX, 0, 0), m0, (0.6, 0.42), 0.15);
            let mut c1_s = new_constraint(2, 1, (u32::MAX, 1, 0), m1, (0.55, 0.35), 0.1);
            let solver_init = [
                make_solver_body(&b0_s),
                make_solver_body(&b1_s),
                SolverBody::FIXED,
            ];
            let cache = ContactCache::default();
            prepare(&mut c0_s, &bodies_init, &solver_init, &cache);
            prepare(&mut c1_s, &bodies_init, &solver_init, &cache);
            if seed_warm_start {
                for i in 0..MAX_MANIFOLD_POINTS {
                    c0_s.points[i].lambda_n = 0.04 * (i + 1) as f64;
                    c1_s.points[i].lambda_n = 0.03 * (4 - i) as f64;
                }
                c0_s.patch.lambda = (0.025, -0.018);
                c0_s.patch.lambda_twist = 0.004;
                c1_s.patch.lambda = (-0.015, 0.022);
                c1_s.patch.lambda_twist = -0.003;
            }

            let (mut b0_v, mut b1_v) = (b0_s.clone(), b1_s.clone());
            let (mut c0_v, mut c1_v) = (c0_s.clone(), c1_s.clone());
            let (mut s0_s, mut s1_s) = (solver_init[0], solver_init[1]);
            let (mut s0_v, mut s1_v) = (solver_init[0], solver_init[1]);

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

            assert_state_bits_eq(&b0_s, &b0_v, &s0_s, &s0_v, &c0_s, &c0_v);
            assert_state_bits_eq(&b1_s, &b1_v, &s1_s, &s1_v, &c1_s, &c1_v);
        }
    }

    /// Verifies that the 4-body interleaved `2 × F64x2` isolated ground solver
    /// matches the scalar `solve_isolated_fixed_a` path bit-for-bit across
    /// symmetric, asymmetric spinning, and resting bodies.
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
            assert_state_bits_eq(&bs_s[i], &bs_v[i], &ss_s[i], &ss_v[i], &cs_s[i], &cs_v[i]);
        }
    }

    /// Verifies that `solve_isolated_fixed_a_4pt_x4` matches the scalar
    /// `solve_isolated_fixed_a` path bit-for-bit across four tilted 4-point
    /// boxes with warm-start impulses, torques, friction slip, and spin.
    #[test]
    fn solve_isolated_fixed_a_4pt_x4_tilted_quad_matches_scalar_bit_for_bit() {
        let normal = Vec3::new(-0.19, 0.96, 0.21).normalize().unwrap();
        let offset = -0.25;
        let mut bs_s = [
            make_tilted_box_on_plane(
                1.1,
                Vec3::new(0.1, 0.1, 0.1),
                normal,
                offset,
                Vec3::new(0.0, 0.0, 0.0),
                0.52,
            ),
            make_tilted_box_on_plane(
                0.25,
                Vec3::new(0.12, 0.04, 0.07),
                normal,
                offset,
                Vec3::new(1.2, 0.0, 0.4),
                -0.88,
            ),
            make_tilted_box_on_plane(
                1.8,
                Vec3::new(0.14, 0.14, 0.14),
                normal,
                offset,
                Vec3::new(-1.5, 0.0, 1.1),
                1.41,
            ),
            make_tilted_box_on_plane(
                0.65,
                Vec3::new(0.09, 0.06, 0.15),
                normal,
                offset,
                Vec3::new(2.4, 0.0, -0.9),
                -2.3,
            ),
        ];
        bs_s[0].linear_velocity = Vec3::new(0.32, -0.14, -0.21);
        bs_s[0].angular_velocity = Vec3::new(0.2, 1.8, -0.3);
        bs_s[1].linear_velocity = Vec3::new(-0.55, -0.19, 0.44);
        bs_s[1].angular_velocity = Vec3::new(-0.4, 4.2, 0.7);
        bs_s[1].torque = Vec3::new(0.015, -0.025, 0.01);
        bs_s[2].linear_velocity = Vec3::ZERO;
        bs_s[2].angular_velocity = Vec3::ZERO;
        bs_s[3].linear_velocity = Vec3::new(0.18, -0.06, 0.29);
        bs_s[3].angular_velocity = Vec3::new(0.1, -2.9, -0.2);

        let cache = ContactCache::default();
        let solver_init = [
            make_solver_body(&bs_s[0]),
            make_solver_body(&bs_s[1]),
            make_solver_body(&bs_s[2]),
            make_solver_body(&bs_s[3]),
            SolverBody::FIXED,
        ];
        let mut cs_s: [Constraint; 4] = core::array::from_fn(|i| {
            let m = collide_half_space(normal, offset, &bs_s[i].core(), 0.02).unwrap();
            assert_eq!(m.points.len(), MAX_MANIFOLD_POINTS);
            let mut c = new_constraint(4, i, (u32::MAX, i as u32, 0), m, (0.55, 0.38), 0.12);
            prepare(&mut c, &bs_s, &solver_init, &cache);
            for p_idx in 0..MAX_MANIFOLD_POINTS {
                c.points[p_idx].lambda_n = 0.02 * (i + p_idx + 1) as f64;
            }
            c.patch.lambda = (0.015 * (i as f64 - 1.5), -0.012 * (i as f64 - 0.5));
            c.patch.lambda_twist = 0.002 * (i as f64 - 1.0);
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
            assert_state_bits_eq(&bs_s[i], &bs_v[i], &ss_s[i], &ss_v[i], &cs_s[i], &cs_v[i]);
        }
    }
}
