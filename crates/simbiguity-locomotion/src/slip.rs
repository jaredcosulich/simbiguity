//! Spring-Loaded Inverted Pendulum (SLIP) running model (Blickhan 1989).
//!
//! During running, trotting, cantering and galloping, a leg acts like a linear
//! spring of rest length $L_0$ and stiffness $k$ attached to a point mass $m$.
//! In stance, the spring compresses to absorb impact at touchdown and recoils
//! to launch the body back into an aerial flight phase.
//!
//! When undamped (`damping = 0.0`), the stance equations of motion
//!
//! $$m\ddot{\mathbf{p}} = k\,(L_0 - r)\,\hat{\mathbf{r}} - m g\,\hat{\mathbf{y}},
//! \qquad r = \|\mathbf{p} - \mathbf{p}_f\| < L_0,$$
//!
//! are strictly conservative: total mechanical energy
//! $E = \frac{1}{2} m \|\mathbf{v}\|^2 + m g (y - y_f) + \frac{1}{2} k (L_0 - r)^2$
//! is preserved throughout stance.

use simbiguity_math::float::{clamp_f64, cos, sin, sqrt};

use crate::error::LocomotionError;

/// Phase of a SLIP point-mass hopper/runner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SlipPhase {
    /// Mass is in ballistic flight above the ground.
    Flight,
    /// Leg spring is compressed against the planted foot.
    Stance,
}

/// 2D sagittal-plane Spring-Loaded Inverted Pendulum (Blickhan 1989).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlipModel {
    /// Body mass $m$ in kg.
    pub mass_kg: f64,
    /// Unloaded leg rest length $L_0$ in metres.
    pub rest_length_m: f64,
    /// Linear leg spring stiffness $k$ in N/m.
    pub stiffness_n_per_m: f64,
    /// Optional axial spring damping $c$ in N·s/m (`0.0` = conservative).
    pub damping_n_s_per_m: f64,
    /// Gravitational acceleration $g$ in $\text{m/s}^2$.
    pub gravity: f64,
    /// Touchdown angle of attack $\alpha_0$ measured forward from horizontal (rad).
    pub touchdown_angle_rad: f64,
    /// Horizontal centre-of-mass position $x$ in metres.
    pub x: f64,
    /// Vertical centre-of-mass position $y$ in metres.
    pub y: f64,
    /// Horizontal velocity $\dot{x}$ in m/s.
    pub vx: f64,
    /// Vertical velocity $\dot{y}$ in m/s.
    pub vy: f64,
    /// Current stance foot horizontal coordinate in metres.
    pub foot_x: f64,
    /// Current stance foot vertical coordinate (ground height) in metres.
    pub foot_y: f64,
    /// Current contact phase.
    pub phase: SlipPhase,
}

impl SlipModel {
    /// Constructs a conservative (`damping = 0.0`) SLIP runner starting in flight
    /// at height `y0` with horizontal speed `vx0`.
    pub fn new(
        mass_kg: f64,
        rest_length_m: f64,
        stiffness_n_per_m: f64,
        gravity: f64,
        touchdown_angle_rad: f64,
        y0: f64,
        vx0: f64,
    ) -> Result<Self, LocomotionError> {
        if !mass_kg.is_finite() || mass_kg <= 0.0 {
            return Err(LocomotionError::InvalidParameter {
                name: "mass_kg",
                value: mass_kg,
            });
        }
        if !rest_length_m.is_finite() || rest_length_m <= 0.0 {
            return Err(LocomotionError::InvalidParameter {
                name: "rest_length_m",
                value: rest_length_m,
            });
        }
        if !stiffness_n_per_m.is_finite() || stiffness_n_per_m <= 0.0 {
            return Err(LocomotionError::InvalidParameter {
                name: "stiffness_n_per_m",
                value: stiffness_n_per_m,
            });
        }
        if !gravity.is_finite() || gravity <= 0.0 {
            return Err(LocomotionError::InvalidParameter {
                name: "gravity",
                value: gravity,
            });
        }
        if !touchdown_angle_rad.is_finite()
            || touchdown_angle_rad <= 0.1
            || touchdown_angle_rad >= core::f64::consts::FRAC_PI_2
        {
            return Err(LocomotionError::InvalidParameter {
                name: "touchdown_angle_rad",
                value: touchdown_angle_rad,
            });
        }
        if !y0.is_finite() || y0 <= 0.0 {
            return Err(LocomotionError::InvalidParameter {
                name: "y0",
                value: y0,
            });
        }
        if !vx0.is_finite() {
            return Err(LocomotionError::InvalidParameter {
                name: "vx0",
                value: vx0,
            });
        }
        let foot_x = rest_length_m * cos(touchdown_angle_rad);
        Ok(Self {
            mass_kg,
            rest_length_m,
            stiffness_n_per_m,
            damping_n_s_per_m: 0.0,
            gravity,
            touchdown_angle_rad,
            x: 0.0,
            y: y0,
            vx: vx0,
            vy: 0.0,
            foot_x,
            foot_y: 0.0,
            phase: SlipPhase::Flight,
        })
    }

    /// Places the SLIP model directly into stance at touchdown over `(foot_x, foot_y)`.
    pub fn start_stance(&mut self, foot_x: f64, foot_y: f64) {
        self.foot_x = foot_x;
        self.foot_y = foot_y;
        self.phase = SlipPhase::Stance;
    }

    /// Current distance from the planted foot to the centre of mass in metres.
    pub fn leg_length(&self) -> f64 {
        let dx = self.x - self.foot_x;
        let dy = self.y - self.foot_y;
        sqrt(dx * dx + dy * dy)
    }

    /// Spring compression $L_0 - r$ in metres (positive when compressed, `0` in flight).
    pub fn compression(&self) -> f64 {
        if self.phase == SlipPhase::Flight {
            return 0.0;
        }
        let comp = self.rest_length_m - self.leg_length();
        if comp > 0.0 {
            comp
        } else {
            0.0
        }
    }

    /// Total mechanical energy (kinetic + gravitational + elastic) in Joules,
    /// referenced to `y = 0`.
    pub fn total_energy(&self) -> f64 {
        let ke = 0.5 * self.mass_kg * (self.vx * self.vx + self.vy * self.vy);
        let pe_g = self.mass_kg * self.gravity * self.y;
        let pe_s = if self.phase == SlipPhase::Stance {
            let dl = self.rest_length_m - self.leg_length();
            if dl > 0.0 {
                0.5 * self.stiffness_n_per_m * dl * dl
            } else {
                0.0
            }
        } else {
            0.0
        };
        ke + pe_g + pe_s
    }

    /// Acceleration `(ax, ay)` during stance at state `(x, y, vx, vy)`.
    fn stance_accel(&self, x: f64, y: f64, vx: f64, vy: f64) -> (f64, f64) {
        let dx = x - self.foot_x;
        let dy = y - self.foot_y;
        let r = sqrt(dx * dx + dy * dy);
        if r <= 1e-12 || r >= self.rest_length_m {
            return (0.0, -self.gravity);
        }
        let inv_r = 1.0 / r;
        let rx = dx * inv_r;
        let ry = dy * inv_r;
        let comp = self.rest_length_m - r;
        let radial_vel = vx * rx + vy * ry;
        let f_mag = self.stiffness_n_per_m * comp - self.damping_n_s_per_m * radial_vel;
        let inv_m = 1.0 / self.mass_kg;
        (f_mag * rx * inv_m, f_mag * ry * inv_m - self.gravity)
    }

    /// Advances the SLIP dynamics by `dt` seconds over a ground height function.
    ///
    /// Uses fine RK4 substeps (`h <= 0.0005` s) during stance so undamped energy
    /// conservation holds to well under $10^{-6}$ relative error.
    pub fn step(&mut self, dt: f64, mut ground_at: impl FnMut(f64) -> f64) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let max_sub = 0.0005;
        let substeps = ((dt / max_sub) as usize).max(1);
        let h = dt / (substeps as f64);

        for _ in 0..substeps {
            match self.phase {
                SlipPhase::Flight => {
                    let next_x = self.x + self.vx * h;
                    let next_y = self.y + self.vy * h - 0.5 * self.gravity * h * h;
                    let next_vy = self.vy - self.gravity * h;
                    let td_x = next_x + self.rest_length_m * cos(self.touchdown_angle_rad);
                    let ground_y = ground_at(td_x);
                    let td_y = ground_y + self.rest_length_m * sin(self.touchdown_angle_rad);

                    if next_vy < 0.0 && next_y <= td_y {
                        // Linearly interpolate the exact touchdown fraction within h.
                        let dy = self.y - next_y;
                        let frac = if dy > 1e-12 {
                            let f = (self.y - td_y) / dy;
                            clamp_f64(f, 0.0, 1.0)
                        } else {
                            0.0
                        };
                        let h1 = frac * h;
                        let h2 = h - h1;
                        self.x += self.vx * h1;
                        self.y += self.vy * h1 - 0.5 * self.gravity * h1 * h1;
                        self.vy -= self.gravity * h1;
                        self.foot_x = self.x + self.rest_length_m * cos(self.touchdown_angle_rad);
                        self.foot_y = ground_at(self.foot_x);
                        // Ensure initial contact distance is <= rest length.
                        self.phase = SlipPhase::Stance;
                        if h2 > 1e-12 {
                            self.rk4_stance_substep(h2);
                        }
                    } else {
                        self.x = next_x;
                        self.y = next_y;
                        self.vy = next_vy;
                    }
                }
                SlipPhase::Stance => {
                    self.rk4_stance_substep(h);
                    let r = self.leg_length();
                    let dx = self.x - self.foot_x;
                    let dy = self.y - self.foot_y;
                    let radial_vel = (self.vx * dx + self.vy * dy) / r.max(1e-12);
                    if r >= self.rest_length_m && radial_vel > 0.0 {
                        self.phase = SlipPhase::Flight;
                    }
                }
            }
        }
    }

    fn rk4_stance_substep(&mut self, h: f64) {
        let (x1, y1, vx1, vy1) = (self.x, self.y, self.vx, self.vy);
        let (ax1, ay1) = self.stance_accel(x1, y1, vx1, vy1);

        let (x2, y2, vx2, vy2) = (
            x1 + 0.5 * h * vx1,
            y1 + 0.5 * h * vy1,
            vx1 + 0.5 * h * ax1,
            vy1 + 0.5 * h * ay1,
        );
        let (ax2, ay2) = self.stance_accel(x2, y2, vx2, vy2);

        let (x3, y3, vx3, vy3) = (
            x1 + 0.5 * h * vx2,
            y1 + 0.5 * h * vy2,
            vx1 + 0.5 * h * ax2,
            vy1 + 0.5 * h * ay2,
        );
        let (ax3, ay3) = self.stance_accel(x3, y3, vx3, vy3);

        let (x4, y4, vx4, vy4) = (x1 + h * vx3, y1 + h * vy3, vx1 + h * ax3, vy1 + h * ay3);
        let (ax4, ay4) = self.stance_accel(x4, y4, vx4, vy4);

        let sixth = h / 6.0;
        self.x += sixth * (vx1 + 2.0 * vx2 + 2.0 * vx3 + vx4);
        self.y += sixth * (vy1 + 2.0 * vy2 + 2.0 * vy3 + vy4);
        self.vx += sixth * (ax1 + 2.0 * ax2 + 2.0 * ax3 + ax4);
        self.vy += sixth * (ay1 + 2.0 * ay2 + 2.0 * ay3 + ay4);
    }
}
