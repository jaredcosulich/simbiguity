//! 2-wide `F64x2` packed contact state, pack/unpack conversions, and pose
//! advancement for [`crate::impulse_fixed_x2`].

use simbiguity_math::simd::Mask64x2;
use simbiguity_math::{F64x2, Quat, Vec3};

use crate::contacts::MAX_MANIFOLD_POINTS;
use crate::impulse::{Constraint, Softness, SolverBody};
use crate::rigid::RigidBody;
use crate::vec_inline::{
    integrate_orientation_x2, pack_quats, quat_rotate_x2, scale, unpack_quats, Vec3x2,
};

struct PackedPoints {
    local_a: [Vec3x2; MAX_MANIFOLD_POINTS],
    local_b: [Vec3x2; MAX_MANIFOLD_POINTS],
    separation: [F64x2; MAX_MANIFOLD_POINTS],
    rb: [Vec3x2; MAX_MANIFOLD_POINTS],
    neg_normal_mass: [F64x2; MAX_MANIFOLD_POINTS],
    neg_normal_mass_soft: [F64x2; MAX_MANIFOLD_POINTS],
    lambda_n: [F64x2; MAX_MANIFOLD_POINTS],
    max_lambda_n: [F64x2; MAX_MANIFOLD_POINTS],
}

fn pack_points(c0: &Constraint, c1: &Constraint, soft: &Softness) -> PackedPoints {
    let zero = F64x2::splat(0.0);
    let z3 = Vec3x2::new(Vec3::ZERO, Vec3::ZERO);
    let m_soft = F64x2::splat(soft.mass_scale);
    let (mut local_a, mut local_b, mut rb) = ([z3; 4], [z3; 4], [z3; 4]);
    let (mut separation, mut neg_normal_mass, mut neg_normal_mass_soft) =
        ([zero; 4], [zero; 4], [zero; 4]);
    let (mut lambda_n, mut max_lambda_n) = ([zero; 4], [zero; 4]);
    for i in 0..MAX_MANIFOLD_POINTS {
        let (p0, p1) = (c0.points[i], c1.points[i]);
        local_a[i] = Vec3x2::new(p0.local_a, p1.local_a);
        local_b[i] = Vec3x2::new(p0.local_b, p1.local_b);
        separation[i] = F64x2::new(p0.separation, p1.separation);
        rb[i] = Vec3x2::new(p0.rb, p1.rb);
        let nm = F64x2::new(p0.normal_mass, p1.normal_mass);
        neg_normal_mass[i] = -nm;
        neg_normal_mass_soft[i] = -nm * m_soft;
        lambda_n[i] = F64x2::new(p0.lambda_n, p1.lambda_n);
        max_lambda_n[i] = F64x2::new(p0.max_lambda_n, p1.max_lambda_n);
    }
    PackedPoints {
        local_a,
        local_b,
        separation,
        rb,
        neg_normal_mass,
        neg_normal_mass_soft,
        lambda_n,
        max_lambda_n,
    }
}

#[derive(Clone, Copy)]
pub(crate) struct PackedPair {
    pub(crate) normal: Vec3x2,
    pub(crate) t1: Vec3x2,
    pub(crate) t2: Vec3x2,
    pub(crate) v: Vec3x2,
    pub(crate) w: Vec3x2,
    pub(crate) pos: Vec3x2,
    pub(crate) q: [F64x2; 4],
    pub(crate) inv_mass: F64x2,
    pub(crate) axes: [Vec3x2; 3],
    pub(crate) inv_i: Vec3x2,
    pub(crate) movable: Mask64x2,
    pub(crate) dynamic_mask: Mask64x2,
    pub(crate) torque_mask: Mask64x2,
    pub(crate) move_mask: Mask64x2,
    pub(crate) dv_force: Vec3x2,
    pub(crate) dw_torque: Vec3x2,
    pub(crate) sym_both: bool,
    pub(crate) fast_ground: bool,
    pub(crate) local_a: [Vec3x2; MAX_MANIFOLD_POINTS],
    pub(crate) local_b: [Vec3x2; MAX_MANIFOLD_POINTS],
    pub(crate) separation: [F64x2; MAX_MANIFOLD_POINTS],
    pub(crate) rb: [Vec3x2; MAX_MANIFOLD_POINTS],
    pub(crate) neg_normal_mass: [F64x2; MAX_MANIFOLD_POINTS],
    pub(crate) neg_normal_mass_soft: [F64x2; MAX_MANIFOLD_POINTS],
    pub(crate) lambda_n: [F64x2; MAX_MANIFOLD_POINTS],
    pub(crate) max_lambda_n: [F64x2; MAX_MANIFOLD_POINTS],
    pub(crate) gap: [F64x2; MAX_MANIFOLD_POINTS],
    pub(crate) patch_rb: Vec3x2,
    pub(crate) k11: F64x2,
    pub(crate) k12: F64x2,
    pub(crate) k22: F64x2,
    pub(crate) inv_det: F64x2,
    pub(crate) has_det: Mask64x2,
    pub(crate) l1: F64x2,
    pub(crate) l2: F64x2,
    pub(crate) twist_mass: F64x2,
    pub(crate) twist_radius: F64x2,
    pub(crate) has_twist: Mask64x2,
    pub(crate) lambda_twist: F64x2,
    pub(crate) mu_static: F64x2,
    pub(crate) mu_kinetic: F64x2,
    pub(crate) stuck: Mask64x2,
}

impl PackedPair {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn pack(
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
        let dyn0 = !b0.kinematic && !b0.sleeping;
        let dyn1 = !b1.kinematic && !b1.sleeping;
        let torq0 = dyn0 && b0.torque != Vec3::ZERO;
        let torq1 = dyn1 && b1.torque != Vec3::ZERO;
        let dv = |b: &RigidBody| scale(b.force, b.inv_mass * h);
        let dw = |b: &RigidBody, s: &SolverBody, active: bool| {
            if active {
                scale(s.inv_inertia(b.torque), h)
            } else {
                Vec3::ZERO
            }
        };
        let is_sym = |b: &RigidBody| {
            let i = b.inv_inertia_body;
            i.x == i.y && i.y == i.z
        };
        let is_fast_ground = |c: &Constraint| {
            let z = 0.0_f64.to_bits();
            let o = 1.0_f64.to_bits();
            let n = c.normal;
            n.x.to_bits() == z
                && n.y.to_bits() == o
                && n.z.to_bits() == z
                && c.t1.x == 0.0
                && c.t1.y == 0.0
                && c.t1.z == -1.0
                && c.t2.x == -1.0
                && c.t2.y == 0.0
                && c.t2.z == 0.0
        };
        let pts = pack_points(c0, c1, soft);
        let (f0, f1) = (c0.patch, c1.patch);
        Self {
            normal: Vec3x2::new(c0.normal, c1.normal),
            t1: Vec3x2::new(c0.t1, c1.t1),
            t2: Vec3x2::new(c0.t2, c1.t2),
            v: Vec3x2::new(s0.v, s1.v),
            w: Vec3x2::new(s0.w, s1.w),
            pos: Vec3x2::new(b0.position, b1.position),
            q: pack_quats(b0.orientation, b1.orientation),
            inv_mass: F64x2::new(s0.inv_mass, s1.inv_mass),
            axes: [
                Vec3x2::new(s0.axes[0], s1.axes[0]),
                Vec3x2::new(s0.axes[1], s1.axes[1]),
                Vec3x2::new(s0.axes[2], s1.axes[2]),
            ],
            inv_i: Vec3x2::new(s0.inv_i, s1.inv_i),
            movable: Mask64x2::from_bools([s0.is_movable(), s1.is_movable()]),
            dynamic_mask: Mask64x2::from_bools([dyn0, dyn1]),
            torque_mask: Mask64x2::from_bools([torq0, torq1]),
            move_mask: Mask64x2::from_bools([
                !b0.sleeping || b0.kinematic,
                !b1.sleeping || b1.kinematic,
            ]),
            dv_force: Vec3x2::new(dv(b0), dv(b1)),
            dw_torque: Vec3x2::new(dw(b0, s0, torq0), dw(b1, s1, torq1)),
            sym_both: is_sym(b0) && is_sym(b1),
            fast_ground: is_fast_ground(c0) && is_fast_ground(c1),
            local_a: pts.local_a,
            local_b: pts.local_b,
            separation: pts.separation,
            rb: pts.rb,
            neg_normal_mass: pts.neg_normal_mass,
            neg_normal_mass_soft: pts.neg_normal_mass_soft,
            lambda_n: pts.lambda_n,
            max_lambda_n: pts.max_lambda_n,
            gap: [zero; 4],
            patch_rb: Vec3x2::new(f0.rb, f1.rb),
            k11: F64x2::new(f0.k.0, f1.k.0),
            k12: F64x2::new(f0.k.1, f1.k.1),
            k22: F64x2::new(f0.k.2, f1.k.2),
            inv_det: F64x2::new(f0.inv_det, f1.inv_det),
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
    pub(crate) fn refresh_gaps<const FAST_GROUND: bool>(&mut self) {
        let zero = F64x2::splat(0.0);
        let one = F64x2::splat(1.0);
        let is_id =
            self.q[0].eq(one) & self.q[1].eq(zero) & self.q[2].eq(zero) & self.q[3].eq(zero);
        let all_id = is_id.all();
        if FAST_GROUND {
            let two = F64x2::splat(2.0);
            let [qw, ux, uy, uz] = self.q;
            let any_id = is_id.any();
            for i in 0..MAX_MANIFOLD_POINTS {
                let v = self.local_b[i];
                let rot_y = if all_id {
                    v.y
                } else {
                    let tx = (uy * v.z - uz * v.y) * two;
                    let ty = (uz * v.x - ux * v.z) * two;
                    let tz = (ux * v.y - uy * v.x) * two;
                    let ry = (v.y + ty * qw) + (uz * tx - ux * tz);
                    if any_id {
                        F64x2::select(is_id, v.y, ry)
                    } else {
                        ry
                    }
                };
                let py = self.pos.y + rot_y;
                self.gap[i] = self.separation[i] + (zero + (py - self.local_a[i].y));
            }
            return;
        }
        let any_id = is_id.any();
        for i in 0..MAX_MANIFOLD_POINTS {
            let rotated = if all_id {
                self.local_b[i]
            } else {
                let r = quat_rotate_x2(self.q, self.local_b[i]);
                if any_id {
                    Vec3x2::select(is_id, self.local_b[i], r)
                } else {
                    r
                }
            };
            let pb = self.pos.add(rotated);
            self.gap[i] = self.separation[i] + pb.sub(self.local_a[i]).dot_zero(self.normal, zero);
        }
    }

    #[inline(always)]
    pub(crate) fn advance_pose<const FAST_GROUND: bool>(
        &mut self,
        b0: &mut RigidBody,
        b1: &mut RigidBody,
        h: f64,
        step_h: F64x2,
        half_step: F64x2,
    ) {
        if self.move_mask.any() {
            self.pos = Vec3x2::select(self.move_mask, self.pos.add(self.v.scale(step_h)), self.pos);
            if self.sym_both {
                let zero = F64x2::splat(0.0);
                let w_nz = self.w.x.ne(zero) | self.w.y.ne(zero) | self.w.z.ne(zero);
                let rot_mask = self.move_mask & w_nz;
                if rot_mask.any() {
                    let mut q_next = self.q;
                    integrate_orientation_x2(&mut q_next, self.w, half_step);
                    for (dst, next) in self.q.iter_mut().zip(q_next) {
                        *dst = F64x2::select(rot_mask, next, *dst);
                    }
                }
            } else {
                step_asymmetric_gyro(self, b0, b1, h);
            }
            self.refresh_gaps::<FAST_GROUND>();
        }
    }

    pub(crate) fn unpack(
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

#[inline(never)]
fn step_asymmetric_gyro(p: &mut PackedPair, b0: &mut RigidBody, b1: &mut RigidBody, h: f64) {
    let ((w0, w1), (q0, q1), [m0, m1]) = (p.w.unpack(), unpack_quats(p.q), p.move_mask.to_bools());
    let step_one = |moving: bool, w: Vec3, q: Quat, b: &mut RigidBody| -> Vec3 {
        if !moving {
            return w;
        }
        b.orientation = q;
        if w != Vec3::ZERO {
            b.angular_velocity = w;
            b.step_gyroscopic(h);
            b.angular_velocity
        } else {
            b.angular_velocity = Vec3::ZERO;
            w
        }
    };
    p.w = Vec3x2::new(step_one(m0, w0, q0, b0), step_one(m1, w1, q1, b1));
    p.q = pack_quats(b0.orientation, b1.orientation);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contacts::collide_half_space;
    use crate::impulse::{new_constraint, prepare, refresh_fixed_a_gaps};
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

    fn make_pair(
        b0: &RigidBody,
        b1: &RigidBody,
        n0: Vec3,
        d0: f64,
        n1: Vec3,
        d1: f64,
    ) -> (Constraint, Constraint, SolverBody, SolverBody) {
        let bodies = [b0.clone(), b1.clone()];
        let m0 = collide_half_space(n0, d0, &b0.core(), 0.02).unwrap();
        let m1 = collide_half_space(n1, d1, &b1.core(), 0.02).unwrap();
        let mut c0 = new_constraint(2, 0, (u32::MAX, 0, 0), m0, (0.5, 0.35), 0.1);
        let mut c1 = new_constraint(2, 1, (u32::MAX, 1, 0), m1, (0.4, 0.3), 0.2);
        let solvers = [
            make_solver_body(b0),
            make_solver_body(b1),
            SolverBody::FIXED,
        ];
        let cache = ContactCache::default();
        prepare(&mut c0, &bodies, &solvers, &cache);
        prepare(&mut c1, &bodies, &solvers, &cache);
        (c0, c1, solvers[0], solvers[1])
    }

    /// Verifies `PackedPair::refresh_gaps` matches `refresh_fixed_a_gaps`
    /// bit-for-bit for all-identity, mixed identity/tilted, and both-tilted
    /// quaternion lanes.
    #[test]
    fn refresh_gaps_matches_scalar_across_identity_and_tilted_lanes() {
        let h = 1.0 / (60.0 * 12.0);
        let soft = Softness::new(CONTACT_HERTZ.min(0.25 / h), CONTACT_DAMPING_RATIO, h);
        let q_tilt0 = Quat::from_axis_angle(Vec3::new(1.0, -2.0, 3.0), 0.85);
        let q_tilt1 = Quat::from_axis_angle(Vec3::new(-0.5, 1.3, 0.7), 1.4);

        for (q0, q1) in [
            (Quat::IDENTITY, Quat::IDENTITY),
            (Quat::IDENTITY, q_tilt1),
            (q_tilt0, q_tilt1),
        ] {
            let mut b0 =
                RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::new(0.1, 0.1, -0.2))
                    .unwrap();
            let mut b1 =
                RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::new(-0.3, 0.1, 0.4))
                    .unwrap();
            let (mut c0_s, mut c1_s, s0, s1) = make_pair(&b0, &b1, Vec3::Y, 0.0, Vec3::Y, 0.0);
            b0.orientation = q0;
            b1.orientation = q1;
            b0.position += Vec3::new(0.01, -0.002, 0.03);
            b1.position += Vec3::new(-0.02, 0.001, -0.01);

            let (mut c0_v, mut c1_v) = (c0_s.clone(), c1_s.clone());
            let (mut b0_v, mut b1_v) = (b0.clone(), b1.clone());
            let (mut s0_v, mut s1_v) = (s0, s1);

            refresh_fixed_a_gaps(&mut c0_s, b0.position, b0.orientation);
            refresh_fixed_a_gaps(&mut c1_s, b1.position, b1.orientation);

            let mut pair = PackedPair::pack(&c0_v, &c1_v, &b0_v, &b1_v, &s0_v, &s1_v, h, &soft);
            pair.refresh_gaps::<false>();
            pair.unpack(
                &mut c0_v, &mut c1_v, &mut b0_v, &mut b1_v, &mut s0_v, &mut s1_v,
            );

            for i in 0..MAX_MANIFOLD_POINTS {
                assert_eq!(c0_s.points[i].gap.to_bits(), c0_v.points[i].gap.to_bits());
                assert_eq!(c1_s.points[i].gap.to_bits(), c1_v.points[i].gap.to_bits());
            }
        }
    }

    /// Verifies `PackedPair::advance_pose` preserves sleeping and zero-spin
    /// tilted orientations bit-for-bit without 1-ulp renormalization drift,
    /// while matching `step_gyroscopic` on moving asymmetric lanes.
    #[test]
    fn advance_pose_preserves_resting_lanes_and_matches_gyro_bit_for_bit() {
        let h = 1.0 / (60.0 * 12.0);
        let soft = Softness::new(CONTACT_HERTZ.min(0.25 / h), CONTACT_DAMPING_RATIO, h);
        let q_tilt = Quat::from_axis_angle(Vec3::new(0.4, -0.7, 0.5), 1.13);

        // Symmetric cubes: lane 0 moving with zero spin, lane 1 sleeping.
        let mut b0 =
            RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::new(0.0, 0.1, 0.0)).unwrap();
        let mut b1 =
            RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::new(1.0, 0.1, 0.0)).unwrap();
        b0.linear_velocity = Vec3::new(0.2, 0.0, -0.1);
        b1.sleeping = true;
        let (mut c0, mut c1, mut s0, mut s1) = make_pair(&b0, &b1, Vec3::Y, 0.0, Vec3::Y, 0.0);
        b0.orientation = q_tilt;
        b1.orientation = q_tilt;

        let mut pair = PackedPair::pack(&c0, &c1, &b0, &b1, &s0, &s1, h, &soft);
        let zero = F64x2::splat(0.0);
        let step_h = F64x2::select(pair.move_mask, F64x2::splat(h), zero);
        let half_step = F64x2::select(pair.move_mask, F64x2::splat(0.5 * h), zero);
        pair.advance_pose::<false>(&mut b0, &mut b1, h, step_h, half_step);
        pair.unpack(&mut c0, &mut c1, &mut b0, &mut b1, &mut s0, &mut s1);

        // Both orientations must stay bit-identical to `q_tilt` (no drift).
        assert_eq!(b0.orientation.w.to_bits(), q_tilt.w.to_bits());
        assert_eq!(b0.orientation.x.to_bits(), q_tilt.x.to_bits());
        assert_eq!(b0.orientation.y.to_bits(), q_tilt.y.to_bits());
        assert_eq!(b0.orientation.z.to_bits(), q_tilt.z.to_bits());
        assert_eq!(b1.orientation.w.to_bits(), q_tilt.w.to_bits());
        assert_eq!(b1.position.x.to_bits(), 1.0_f64.to_bits());

        // Asymmetric pair: lane 0 spinning, lane 1 moving with zero spin.
        let mut a0_s =
            RigidBody::new_box(0.5, Vec3::new(0.12, 0.04, 0.08), Vec3::new(0.0, 0.04, 0.0))
                .unwrap();
        let mut a1_s =
            RigidBody::new_box(0.8, Vec3::new(0.07, 0.09, 0.14), Vec3::new(2.0, 0.09, 0.0))
                .unwrap();
        a0_s.angular_velocity = Vec3::new(0.6, -2.1, 0.9);
        let (mut ac0, mut ac1, mut as0, mut as1) =
            make_pair(&a0_s, &a1_s, Vec3::Y, 0.0, Vec3::Y, 0.0);
        a0_s.orientation = q_tilt;
        a1_s.orientation = q_tilt;
        let (mut a0_v, mut a1_v) = (a0_s.clone(), a1_s.clone());
        a0_s.step_gyroscopic(h);

        let mut apair = PackedPair::pack(&ac0, &ac1, &a0_v, &a1_v, &as0, &as1, h, &soft);
        let astep_h = F64x2::select(apair.move_mask, F64x2::splat(h), zero);
        let ahalf = F64x2::select(apair.move_mask, F64x2::splat(0.5 * h), zero);
        apair.advance_pose::<false>(&mut a0_v, &mut a1_v, h, astep_h, ahalf);
        apair.unpack(&mut ac0, &mut ac1, &mut a0_v, &mut a1_v, &mut as0, &mut as1);

        assert_eq!(a0_v.orientation.w.to_bits(), a0_s.orientation.w.to_bits());
        assert_eq!(a0_v.orientation.x.to_bits(), a0_s.orientation.x.to_bits());
        assert_eq!(a0_v.orientation.y.to_bits(), a0_s.orientation.y.to_bits());
        assert_eq!(a0_v.orientation.z.to_bits(), a0_s.orientation.z.to_bits());
        assert_eq!(as0.w.x.to_bits(), a0_s.angular_velocity.x.to_bits());
        assert_eq!(as0.w.y.to_bits(), a0_s.angular_velocity.y.to_bits());
        assert_eq!(as0.w.z.to_bits(), a0_s.angular_velocity.z.to_bits());
        assert_eq!(a1_v.orientation.w.to_bits(), q_tilt.w.to_bits());
    }
}
