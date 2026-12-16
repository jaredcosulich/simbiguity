//! Inverted-pendulum walking model and Froude-number dynamics (Alexander 1989).
//!
//! During walking, the centre of mass vaults over a nearly stiff stance leg of
//! length $L$ along a circular arc of radius $L$. Centripetal acceleration
//! cannot exceed gravity without lifting the foot off the ground, giving the
//! hard kinematic ceiling:
//!
//! $$v_{\max} = \sqrt{g L}, \qquad \mathrm{Fr} = \frac{v^2}{g L} \le 1.$$
//!
//! In practice, humans and most quadrupeds switch from walking to running or
//! trotting around $\mathrm{Fr} \approx 0.5$ to minimise metabolic cost.

use simbiguity_math::float::{clamp_f64, cos, sin, sqrt};

use crate::error::LocomotionError;

/// Dimensionless Froude number $\mathrm{Fr} = v^2 / (g L)$ (Alexander 1989).
///
/// Returns `0.0` if `leg_length_m` or `gravity` is non-positive.
pub fn froude_number(speed_m_s: f64, leg_length_m: f64, gravity: f64) -> f64 {
    if !speed_m_s.is_finite()
        || !leg_length_m.is_finite()
        || leg_length_m <= 0.0
        || !gravity.is_finite()
        || gravity <= 0.0
    {
        return 0.0;
    }
    (speed_m_s * speed_m_s) / (gravity * leg_length_m)
}

/// Theoretical maximum walking speed $v_{\max} = \sqrt{g L}$ (at $\mathrm{Fr} = 1$)
/// for a stiff-legged inverted pendulum of length `leg_length_m`.
pub fn max_walk_speed(leg_length_m: f64, gravity: f64) -> Result<f64, LocomotionError> {
    if !leg_length_m.is_finite() || leg_length_m <= 0.0 {
        return Err(LocomotionError::InvalidParameter {
            name: "leg_length_m",
            value: leg_length_m,
        });
    }
    if !gravity.is_finite() || gravity <= 0.0 {
        return Err(LocomotionError::InvalidParameter {
            name: "gravity",
            value: gravity,
        });
    }
    Ok(sqrt(gravity * leg_length_m))
}

/// Speed corresponding to a target Froude number: $v = \sqrt{\mathrm{Fr}\,g L}$.
pub fn speed_for_froude(froude: f64, leg_length_m: f64, gravity: f64) -> f64 {
    if !froude.is_finite()
        || froude <= 0.0
        || !leg_length_m.is_finite()
        || leg_length_m <= 0.0
        || !gravity.is_finite()
        || gravity <= 0.0
    {
        return 0.0;
    }
    sqrt(froude * gravity * leg_length_m)
}

/// Inverted-pendulum stance integrator for walking vault dynamics.
///
/// Tracks the stance angle $\theta$ (radians from vertical; negative at heel
/// strike, zero at mid-stance apex, positive at toe-off) and angular velocity
/// $\dot{\theta}$ under $\ddot{\theta} = (g / L)\sin\theta$.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InvertedPendulum {
    /// Stiff leg length $L$ in metres.
    pub leg_length_m: f64,
    /// Gravitational acceleration $g$ in $\text{m/s}^2$.
    pub gravity: f64,
    /// Angle from vertical in radians (`0` = directly above stance foot).
    pub angle_rad: f64,
    /// Angular velocity $\dot{\theta}$ in rad/s (positive forward).
    pub angular_vel_rad_s: f64,
}

impl InvertedPendulum {
    /// Creates an inverted pendulum stance starting at `angle_rad` with
    /// initial forward angular speed `angular_vel_rad_s`.
    pub fn new(
        leg_length_m: f64,
        gravity: f64,
        angle_rad: f64,
        angular_vel_rad_s: f64,
    ) -> Result<Self, LocomotionError> {
        if !leg_length_m.is_finite() || leg_length_m <= 0.0 {
            return Err(LocomotionError::InvalidParameter {
                name: "leg_length_m",
                value: leg_length_m,
            });
        }
        if !gravity.is_finite() || gravity <= 0.0 {
            return Err(LocomotionError::InvalidParameter {
                name: "gravity",
                value: gravity,
            });
        }
        if !angle_rad.is_finite() {
            return Err(LocomotionError::InvalidParameter {
                name: "angle_rad",
                value: angle_rad,
            });
        }
        if !angular_vel_rad_s.is_finite() {
            return Err(LocomotionError::InvalidParameter {
                name: "angular_vel_rad_s",
                value: angular_vel_rad_s,
            });
        }
        Ok(Self {
            leg_length_m,
            gravity,
            angle_rad,
            angular_vel_rad_s,
        })
    }

    /// Advances the inverted pendulum by `dt` seconds using RK4 substeps.
    pub fn step(&mut self, dt: f64) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let max_sub = 0.002;
        let substeps = ((dt / max_sub) as usize).max(1);
        let h = dt / (substeps as f64);
        let g_over_l = self.gravity / self.leg_length_m;
        for _ in 0..substeps {
            let th = self.angle_rad;
            let om = self.angular_vel_rad_s;
            let k1_th = om;
            let k1_om = g_over_l * sin(th);

            let th2 = th + 0.5 * h * k1_th;
            let om2 = om + 0.5 * h * k1_om;
            let k2_th = om2;
            let k2_om = g_over_l * sin(th2);

            let th3 = th + 0.5 * h * k2_th;
            let om3 = om + 0.5 * h * k2_om;
            let k3_th = om3;
            let k3_om = g_over_l * sin(th3);

            let th4 = th + h * k3_th;
            let om4 = om + h * k3_om;
            let k4_th = om4;
            let k4_om = g_over_l * sin(th4);

            self.angle_rad += (h / 6.0) * (k1_th + 2.0 * k2_th + 2.0 * k3_th + k4_th);
            self.angular_vel_rad_s += (h / 6.0) * (k1_om + 2.0 * k2_om + 2.0 * k3_om + k4_om);
        }
    }

    /// Height of the centre of mass above the stance foot: $L \cos\theta$.
    pub fn height_above_foot(&self) -> f64 {
        self.leg_length_m * cos(self.angle_rad)
    }

    /// Tangential speed $v = L |\dot{\theta}|$ in m/s.
    pub fn tangential_speed(&self) -> f64 {
        let v = self.leg_length_m * self.angular_vel_rad_s;
        if v < 0.0 {
            -v
        } else {
            v
        }
    }

    /// Vertical ground reaction force per unit mass $g \cos\theta - L \dot{\theta}^2$
    /// along the leg axis. When this drops below zero the foot lifts off.
    pub fn axial_support_accel(&self) -> f64 {
        self.gravity * cos(self.angle_rad)
            - self.leg_length_m * self.angular_vel_rad_s * self.angular_vel_rad_s
    }

    /// Specific mechanical energy $E / m = \frac{1}{2}(L \dot{\theta})^2 + g L \cos\theta$.
    pub fn specific_energy(&self) -> f64 {
        let v = self.leg_length_m * self.angular_vel_rad_s;
        0.5 * v * v + self.gravity * self.leg_length_m * cos(self.angle_rad)
    }
}

/// Computes the vertical vaulting offset of a walking centre of mass at stance
/// progress `u` in `[0, 1]` (where `u = 0.5` is the mid-stance apex).
///
/// The arc half-angle $\theta_{\max}$ grows smoothly with step length relative
/// to leg length, capped for natural posture.
pub fn vault_height_offset(leg_length_m: f64, half_sweep_rad: f64, stance_progress: f64) -> f64 {
    let u = clamp_f64(stance_progress, 0.0, 1.0);
    let theta = (2.0 * u - 1.0) * half_sweep_rad;
    let mean_cos = 0.5 * (1.0 + cos(half_sweep_rad));
    leg_length_m * (cos(theta) - mean_cos)
}
