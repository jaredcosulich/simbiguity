//! Torque-free gyroscopic stepping and rotational integration for [`RigidBody`].

use simbiguity_math::{Quat, Vec3};

use crate::joint_rows::solve3;

use super::RigidBody;

/// Most Newton steps [`implicit_gyroscopic`] takes. It converges
/// quadratically, so three or four are typical even for a tumbling key.
pub const GYRO_NEWTON_STEPS: usize = 16;

/// One step `h` (seconds) of a torque-free body's spin, ω̇ = −I⁻¹(ω × Iω),
/// in its own frame, where the inertia is diagonal (`inv` holds 1/I for
/// each axis). Returns the new body-frame ω.
///
/// **Why implicit midpoint.** An explicit step evaluates the gyroscopic term
/// at the old ω and adds energy every step (blowing up a fast-spinning thin
/// key within a second). First-order backward Euler avoids energy gain, but
/// damps kinetic energy and angular momentum by `O(h)` per step — losing
/// over 1% over 10 s and slowing heavy-top precession by `O(h·Ω_b)`.
/// Implicit midpoint instead solves for the new ω₂ satisfying
///
/// f(ω₂) = I(ω₂ − ω₁) + h·ωₘ × Iωₘ = 0,   ωₘ = ½(ω₁ + ω₂).
///
/// Dotting with ωₘ gives `½(ω₂·Iω₂ − ω₁·Iω₁) = 0`, and dotting with `Iωₘ`
/// gives `½(|Iω₂|² − |Iω₁|²) = 0`, so both spin energy and `|L|` are
/// conserved to machine precision at any step size `h`. Solved by Newton's
/// method with Jacobian `J = I + ½h([ωₘ]ₓ·I − [Iωₘ]ₓ)` to convergence (at
/// most [`GYRO_NEWTON_STEPS`] iterations, in fixed order for determinism).
///
/// A body with an axis that cannot turn (zero inverse inertia) has no
/// finite I to work with and keeps its ω.
#[inline(never)]
pub fn implicit_gyroscopic(w: Vec3, inv: Vec3, h: f64) -> Vec3 {
    if inv.x <= 0.0 || inv.y <= 0.0 || inv.z <= 0.0 {
        return w;
    }
    let i = [1.0 / inv.x, 1.0 / inv.y, 1.0 / inv.z];
    let inertia = |v: Vec3| Vec3::new(i[0] * v.x, i[1] * v.y, i[2] * v.z);
    let w1 = w;
    let mut w2 = w;
    let hh = 0.5 * h;
    for _ in 0..GYRO_NEWTON_STEPS {
        let wm = (w1 + w2) * 0.5;
        let iw = inertia(wm);
        let f = inertia(w2 - w1) + wm.cross(iw) * h;
        // J = I + (h/2)·(skew(ωₘ)·I − skew(Iωₘ)), written column by column.
        let j = [
            Vec3::new(i[0], hh * (wm.z * i[0] - iw.z), hh * (-wm.y * i[0] + iw.y)),
            Vec3::new(hh * (-wm.z * i[1] + iw.z), i[1], hh * (wm.x * i[1] - iw.x)),
            Vec3::new(hh * (wm.y * i[2] - iw.y), hh * (-wm.x * i[2] + iw.x), i[2]),
        ];
        let Some(dw) = solve3(j, f) else {
            break;
        };
        w2 -= dw;
        if dw.length() <= 1e-14 * (1.0 + w2.length()) {
            break;
        }
    }
    w2
}

impl RigidBody {
    /// Advances the angular velocity by `dt` seconds using Euler's rotation
    /// equations in the body frame, I·dω/dt = τ − ω × (I·ω). The gyroscopic
    /// ω × (I·ω) term is what makes a spinning racket flip; it is stepped
    /// with implicit midpoint ([`implicit_gyroscopic`]) so energy and `|L|`
    /// are conserved without numerical drift. Stores and returns the new
    /// world-frame ω.
    #[inline(never)]
    pub fn integrate_angular_velocity(&mut self, dt: f64) -> Vec3 {
        let w_body = self.orientation.conjugate().rotate(self.angular_velocity);
        let torque_body = self.orientation.conjugate().rotate(self.torque);
        let inv = self.inv_inertia_body;
        let spun = implicit_gyroscopic(w_body, inv, dt);
        let w_body_new = spun
            + Vec3::new(
                torque_body.x * inv.x,
                torque_body.y * inv.y,
                torque_body.z * inv.z,
            ) * dt;
        let w_new = self.orientation.rotate(w_body_new);
        self.angular_velocity = w_new;
        w_new
    }

    /// Advances the orientation by one step of the *world-frame* angular
    /// velocity `w`, using dq/dt = ½·(0, ω)·q.
    ///
    /// The order matters: a world-frame ω multiplies on the **left**. The
    /// right-multiplied form ½·q·(0, ω) is only correct when ω is measured in
    /// the body frame. Mixing them up turns the body about the wrong axis
    /// whenever it is already rotated, and that hides effects like the
    /// tennis-racket flip.
    #[inline(never)]
    pub fn integrate_orientation(&mut self, dt: f64, w: Vec3) {
        let q = self.orientation;
        let dq_w = -w.x * q.x - w.y * q.y - w.z * q.z;
        let dq_x = w.x * q.w + w.y * q.z - w.z * q.y;
        let dq_y = w.y * q.w + w.z * q.x - w.x * q.z;
        let dq_z = w.z * q.w + w.x * q.y - w.y * q.x;

        let new_q = Quat::new(
            self.orientation.w + dq_w * dt * 0.5,
            self.orientation.x + dq_x * dt * 0.5,
            self.orientation.y + dq_y * dt * 0.5,
            self.orientation.z + dq_z * dt * 0.5,
        );
        self.orientation = new_q.normalize();
    }

    /// Advances orientation and torque-free angular velocity together by `dt`
    /// seconds via the Cayley-midpoint scheme: solves the body-frame spin with
    /// [`implicit_gyroscopic`], advances orientation with the midpoint spin
    /// `ωₘ = ½(ω₁ + ω₂)`, and rotates `ω₂` into the new world orientation.
    /// Conserves rotational kinetic energy and all three components of
    /// world-frame angular momentum `L` to machine precision.
    #[inline(never)]
    pub(crate) fn step_gyroscopic(&mut self, dt: f64) {
        let w_body_1 = self.orientation.conjugate().rotate(self.angular_velocity);
        let w_body_2 = implicit_gyroscopic(w_body_1, self.inv_inertia_body, dt);
        let w_world_mid = self.orientation.rotate((w_body_1 + w_body_2) * 0.5);
        self.integrate_orientation(dt, w_world_mid);
        self.angular_velocity = self.orientation.rotate(w_body_2);
    }

    /// Advances angular velocity and orientation together by `dt` seconds
    /// including `self.torque`, using the Cayley-midpoint scheme.
    pub(crate) fn step_rotation(&mut self, dt: f64) {
        if self.torque == Vec3::ZERO {
            self.step_gyroscopic(dt);
            return;
        }
        let w_body_1 = self.orientation.conjugate().rotate(self.angular_velocity);
        let torque_body = self.orientation.conjugate().rotate(self.torque);
        let inv = self.inv_inertia_body;
        let spun = implicit_gyroscopic(w_body_1, inv, dt);
        let w_body_2 = spun
            + Vec3::new(
                torque_body.x * inv.x,
                torque_body.y * inv.y,
                torque_body.z * inv.z,
            ) * dt;
        let w_world_mid = self.orientation.rotate((w_body_1 + w_body_2) * 0.5);
        self.integrate_orientation(dt, w_world_mid);
        self.angular_velocity = self.orientation.rotate(w_body_2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Implicit midpoint preserves both kinetic energy ½ ω·Iω and body-frame
    /// angular momentum magnitude |Iω| to near machine precision over a large
    /// tumbling step.
    #[test]
    fn implicit_gyroscopic_conserves_energy_and_angular_momentum_magnitude() {
        let inv = Vec3::new(0.9, 1.4, 2.7);
        let mut w = Vec3::new(2.0, 3.0, 4.0);
        let energy = |v: Vec3| 0.5 * (v.x * v.x / inv.x + v.y * v.y / inv.y + v.z * v.z / inv.z);
        let l_mag = |v: Vec3| Vec3::new(v.x / inv.x, v.y / inv.y, v.z / inv.z).length();
        let e0 = energy(w);
        let l0 = l_mag(w);
        for _ in 0..200 {
            w = implicit_gyroscopic(w, inv, 0.02);
        }
        assert!((energy(w) - e0).abs() / e0 < 1e-12);
        assert!((l_mag(w) - l0).abs() / l0 < 1e-12);
    }

    /// `step_rotation` preserves the full 3D world-frame angular momentum
    /// vector and rotational kinetic energy to near machine precision for a
    /// torque-free asymmetric box even at large dt.
    #[test]
    fn step_rotation_conserves_world_angular_momentum_vector() {
        let mut b = RigidBody::new_box(1.0, Vec3::new(1.0, 2.0, 3.0), Vec3::ZERO).unwrap();
        b.angular_velocity = Vec3::new(1.5, -2.5, 3.5);
        let l0 = b.apply_inertia_world(b.angular_velocity);
        let e0 = b.kinetic_energy();
        for _ in 0..500 {
            b.step_rotation(0.01);
        }
        let l1 = b.apply_inertia_world(b.angular_velocity);
        let e1 = b.kinetic_energy();
        let rel_l = (l1 - l0).length() / l0.length();
        let rel_e = (e1 - e0).abs() / e0;
        assert!(rel_l < 1e-12, "world L drifted {rel_l:.3e}");
        assert!(rel_e < 1e-12, "energy drifted {rel_e:.3e}");
    }

    /// `step_gyroscopic` advances a kinematic body's orientation at constant
    /// angular velocity without altering its spin vector, and `step_rotation`
    /// accelerates angular velocity when an external torque is present.
    #[test]
    fn step_gyroscopic_kinematic_and_torqued_step_rotation() {
        let mut kin =
            RigidBody::new_kinematic(crate::rigid::Shape::Sphere { r: 0.5 }, Vec3::ZERO).unwrap();
        kin.angular_velocity = Vec3::new(0.0, 2.0, 0.0);
        kin.step_gyroscopic(0.1);
        assert_eq!(kin.angular_velocity, Vec3::new(0.0, 2.0, 0.0));
        assert!(kin.orientation.y.abs() > 0.05);

        let mut dyn_body = RigidBody::new_sphere(1.0, 1.0, Vec3::ZERO).unwrap();
        dyn_body.torque = Vec3::new(0.0, 0.0, 1.0);
        dyn_body.step_rotation(0.1);
        assert!(dyn_body.angular_velocity.z > 0.2);
        assert!(dyn_body.orientation.z > 0.0);
    }
}
