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

use simbiguity_math::float::{cos, sin, sqrt};

use crate::error::LocomotionError;
use crate::slip_events::{
    advance_ballistic, locate_liftoff, radial_state, rk4_stance_step, touchdown_substep_time,
    turnaround_compression, SlipState, StanceParams,
};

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
    /// Elapsed simulation time tracked internally in seconds.
    time_s: f64,
    /// Interpolated touchdown time of the active stance, if in stance.
    stance_start_s: Option<f64>,
    /// Maximum spring compression observed so far during the active stance.
    stance_peak_compression_m: f64,
    /// Interpolated touchdown-to-lift-off duration of the most recently ended stance.
    last_stance_duration_s: Option<f64>,
    /// Peak spring compression reached during the most recently ended stance.
    last_peak_compression_m: Option<f64>,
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
        require_positive("mass_kg", mass_kg)?;
        require_positive("rest_length_m", rest_length_m)?;
        require_positive("stiffness_n_per_m", stiffness_n_per_m)?;
        require_positive("gravity", gravity)?;
        if !touchdown_angle_rad.is_finite()
            || touchdown_angle_rad <= 0.1
            || touchdown_angle_rad >= core::f64::consts::FRAC_PI_2
        {
            return Err(LocomotionError::InvalidParameter {
                name: "touchdown_angle_rad",
                value: touchdown_angle_rad,
            });
        }
        require_positive("y0", y0)?;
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
            time_s: 0.0,
            stance_start_s: None,
            stance_peak_compression_m: 0.0,
            last_stance_duration_s: None,
            last_peak_compression_m: None,
        })
    }

    /// Places the SLIP model directly into stance at touchdown over `(foot_x, foot_y)`.
    pub fn start_stance(&mut self, foot_x: f64, foot_y: f64) {
        self.foot_x = foot_x;
        self.foot_y = foot_y;
        self.phase = SlipPhase::Stance;
        self.stance_start_s = Some(self.time_s);
        self.stance_peak_compression_m = self.compression();
    }

    /// Elapsed simulation time in seconds tracked internally by the model.
    pub fn time_s(&self) -> f64 {
        self.time_s
    }

    /// Duration in seconds of the most recently completed stance phase, from
    /// interpolated touchdown to interpolated lift-off.
    ///
    /// Returns `None` until at least one stance has finished.
    pub fn last_stance_duration_s(&self) -> Option<f64> {
        self.last_stance_duration_s
    }

    /// Peak leg-spring compression $L_0 - r_{\min}$ in metres reached during
    /// the most recently completed stance phase.
    ///
    /// Returns `None` until at least one stance has finished.
    pub fn last_peak_compression_m(&self) -> Option<f64> {
        self.last_peak_compression_m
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

    fn state(&self) -> SlipState {
        SlipState {
            x: self.x,
            y: self.y,
            vx: self.vx,
            vy: self.vy,
        }
    }

    fn set_state(&mut self, state: SlipState) {
        self.x = state.x;
        self.y = state.y;
        self.vx = state.vx;
        self.vy = state.vy;
    }

    fn stance_params(&self) -> StanceParams {
        StanceParams {
            foot_x: self.foot_x,
            foot_y: self.foot_y,
            rest_length_m: self.rest_length_m,
            stiffness_n_per_m: self.stiffness_n_per_m,
            damping_n_s_per_m: self.damping_n_s_per_m,
            mass_kg: self.mass_kg,
            gravity: self.gravity,
        }
    }

    /// Advances the SLIP dynamics by `dt` seconds over a ground height function.
    ///
    /// Uses fine RK4 substeps (`h <= 0.0005` s) during stance with interpolated
    /// touchdown and lift-off event handling so undamped energy conservation
    /// holds to well under $10^{-6}$ relative error and stance duration is
    /// independent of caller `dt`.
    pub fn step(&mut self, dt: f64, mut ground_at: impl FnMut(f64) -> f64) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let max_sub = 0.0005;
        let substeps = if dt > max_sub {
            ((dt / max_sub) as usize) + 1
        } else {
            1
        };
        let h = dt / (substeps as f64);
        let start_time = self.time_s;

        for _ in 0..substeps {
            match self.phase {
                SlipPhase::Flight => self.step_flight_substep(h, &mut ground_at),
                SlipPhase::Stance => self.step_stance_substep(h),
            }
        }
        self.time_s = start_time + dt;
    }

    fn step_flight_substep(&mut self, h: f64, ground_at: &mut impl FnMut(f64) -> f64) {
        let next = advance_ballistic(self.state(), self.gravity, h);
        let td_x = next.x + self.rest_length_m * cos(self.touchdown_angle_rad);
        let ground_y = ground_at(td_x);
        let td_y = ground_y + self.rest_length_m * sin(self.touchdown_angle_rad);

        if next.vy < 0.0 && next.y <= td_y {
            let h1 = touchdown_substep_time(self.y, self.vy, td_y, self.gravity, h);
            let h2 = h - h1;
            let td_state = advance_ballistic(self.state(), self.gravity, h1);
            self.set_state(td_state);
            self.time_s += h1;
            self.foot_x = self.x + self.rest_length_m * cos(self.touchdown_angle_rad);
            self.foot_y = ground_at(self.foot_x);
            self.phase = SlipPhase::Stance;
            self.stance_start_s = Some(self.time_s);
            self.stance_peak_compression_m = self.compression();
            if h2 > 1e-12 {
                self.step_stance_substep(h2);
            } else {
                self.time_s += h2;
            }
        } else {
            self.set_state(next);
            self.time_s += h;
        }
    }

    fn record_peak_compression(&mut self, compression_m: f64) {
        if compression_m > self.stance_peak_compression_m {
            self.stance_peak_compression_m = compression_m;
        }
    }

    fn finish_stance(&mut self, tau: f64, s_lo: SlipState, remaining_h: f64) {
        let liftoff_time = self.time_s + tau;
        if let Some(t_start) = self.stance_start_s {
            self.last_stance_duration_s = Some(liftoff_time - t_start);
        }
        self.last_peak_compression_m = Some(self.stance_peak_compression_m);
        self.stance_start_s = None;
        self.stance_peak_compression_m = 0.0;
        self.phase = SlipPhase::Flight;
        let end_state = advance_ballistic(s_lo, self.gravity, remaining_h);
        self.set_state(end_state);
    }

    fn step_stance_substep(&mut self, h: f64) {
        let params = self.stance_params();
        let s0 = self.state();
        let (r0, rdot0) = radial_state(s0, self.foot_x, self.foot_y);
        self.record_peak_compression((self.rest_length_m - r0).max(0.0));

        let s1 = rk4_stance_step(&params, s0, h);
        let (r1, rdot1) = radial_state(s1, self.foot_x, self.foot_y);
        let mut lo_hint = 0.0;
        if let Some((tau_turn, comp_turn)) = turnaround_compression(&params, s0, rdot0, rdot1, h) {
            lo_hint = tau_turn;
            self.record_peak_compression(comp_turn);
        }

        if r1 >= self.rest_length_m && rdot1 > 0.0 {
            let (tau, s_lo) = locate_liftoff(&params, s0, r0, r1, lo_hint, h);
            self.finish_stance(tau, s_lo, h - tau);
        } else {
            self.record_peak_compression((self.rest_length_m - r1).max(0.0));
            self.set_state(s1);
        }
        self.time_s += h;
    }
}

fn require_positive(name: &'static str, value: f64) -> Result<(), LocomotionError> {
    if !value.is_finite() || value <= 0.0 {
        return Err(LocomotionError::InvalidParameter { name, value });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `require_positive` accepts positive finite inputs and rejects zero, negative, and non-finite inputs.
    #[test]
    fn require_positive_rejects_invalid_values() {
        assert!(require_positive("mass_kg", 70.0).is_ok());
        assert_eq!(
            require_positive("mass_kg", 0.0),
            Err(LocomotionError::InvalidParameter {
                name: "mass_kg",
                value: 0.0,
            })
        );
        assert_eq!(
            require_positive("gravity", -9.81),
            Err(LocomotionError::InvalidParameter {
                name: "gravity",
                value: -9.81,
            })
        );
        assert!(matches!(
            require_positive("y0", f64::NAN),
            Err(LocomotionError::InvalidParameter { name: "y0", .. })
        ));
        assert!(matches!(
            require_positive("stiffness_n_per_m", f64::INFINITY),
            Err(LocomotionError::InvalidParameter {
                name: "stiffness_n_per_m",
                ..
            })
        ));
    }

    /// Verifies a fresh `SlipModel` starts at `time_s == 0.0` with no recorded stance duration or peak compression.
    #[test]
    fn new_model_starts_with_zero_time_and_empty_stance_records() {
        let mut slip = SlipModel::new(70.0, 1.0, 20_000.0, 9.81, 1.2, 1.1, 0.0)
            .expect("valid SLIP parameters");
        assert_eq!(slip.time_s(), 0.0);
        assert_eq!(slip.last_stance_duration_s(), None);
        assert_eq!(slip.last_peak_compression_m(), None);

        // Non-positive or NaN dt must be a no-op on time and state.
        slip.step(0.0, |_| 0.0);
        slip.step(-0.01, |_| 0.0);
        slip.step(f64::NAN, |_| 0.0);
        assert_eq!(slip.time_s(), 0.0);
        assert_eq!(slip.y, 1.1);
    }

    /// Verifies `finish_stance` records stance duration and peak compression, clears active stance state, and flies ballistically for the remainder of the substep.
    #[test]
    fn finish_stance_records_metrics_and_advances_remaining_flight() {
        let mut slip = SlipModel::new(70.0, 1.0, 20_000.0, 9.81, 1.2, 1.0, 0.0)
            .expect("valid SLIP parameters");
        slip.x = 0.0;
        slip.y = 1.0;
        slip.vx = 0.0;
        slip.vy = -1.0;
        slip.time_s = 0.1;
        slip.start_stance(0.0, 0.0);
        slip.record_peak_compression(0.05);
        slip.record_peak_compression(0.102);
        slip.record_peak_compression(0.08);

        slip.time_s = 0.348;
        let s_lo = SlipState {
            x: 0.0,
            y: 1.0,
            vx: 0.0,
            vy: 1.0,
        };
        slip.finish_stance(0.00008, s_lo, 0.00042);

        assert_eq!(slip.phase, SlipPhase::Flight);
        let dur = slip
            .last_stance_duration_s()
            .expect("stance duration recorded");
        assert!((dur - 0.24808).abs() <= 1e-12);
        assert_eq!(slip.last_peak_compression_m(), Some(0.102));
        let expected_vy = 1.0 - 9.81 * 0.00042;
        assert!((slip.vy - expected_vy).abs() <= 1e-12);
    }

    /// Verifies `step_flight_substep` interpolates touchdown mid-substep and records a finite stance duration and peak compression after a complete flight-to-stance-to-flight stride.
    #[test]
    fn flight_touchdown_and_liftoff_records_positive_stance_metrics() {
        let mut slip = SlipModel::new(70.0, 1.0, 20_000.0, 9.81, 1.2, 1.05, 3.5)
            .expect("valid SLIP parameters");
        let mut entered_stance = false;
        let mut completed_stance = false;
        for _ in 0..80 {
            slip.step(1.0 / 60.0, |_| 0.0);
            if slip.phase == SlipPhase::Stance {
                entered_stance = true;
            }
            if slip.last_stance_duration_s().is_some() {
                completed_stance = true;
                break;
            }
        }
        assert!(entered_stance || completed_stance, "SLIP must touch down");
        assert!(completed_stance, "SLIP must complete stance and lift off");
        let dur = slip
            .last_stance_duration_s()
            .expect("stance duration present");
        let peak = slip
            .last_peak_compression_m()
            .expect("peak compression present");
        assert!(
            dur > 0.05 && dur < 0.5,
            "unexpected running stance duration {dur}"
        );
        assert!(
            peak > 0.01 && peak < 0.5,
            "unexpected peak compression {peak}"
        );
    }
}
