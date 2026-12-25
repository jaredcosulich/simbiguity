//! Deterministic legged animal simulation combining inverted-pendulum walking,
//! SLIP running, coupled CPG oscillators, and two-link leg IK.

use core::f64::consts::PI;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float::{atan2, clamp_f64, cos, exp, sin, sqrt};
use simbiguity_math::{Quat, Vec3};

use crate::allometry::BodyPlan;
use crate::cpg::{CentralPatternGenerator, Gait};
use crate::error::LocomotionError;
use crate::pendulum::{froude_number, vault_height_offset};
use crate::state::{AnimalInput, AnimalState, FootContact, LegAngles};
use crate::stepping::{init_leg_pose, update_legs_and_ik, LegTracker, StepLegContext};

/// A deterministic legged animal driven by inverted-pendulum walking,
/// SLIP running, a coupled-oscillator CPG, and two-link leg IK.
#[derive(Debug, Clone, PartialEq)]
pub struct Animal {
    pub(crate) plan: BodyPlan,
    pub(crate) cpg: CentralPatternGenerator,
    rng: Rng,
    gait_override: Option<Gait>,
    default_ground_y: f64,
    smoothed_ground_y: f64,
    smoothed_pitch_rad: f64,
    cadence_jitter: f64,
    legs: [LegTracker; 4],
    pub(crate) state: AnimalState,
}

impl Animal {
    /// Creates a new animal from `body_plan` and a deterministic RNG `seed`.
    pub fn new(body_plan: BodyPlan, seed: u64) -> Result<Self, LocomotionError> {
        body_plan.validate()?;
        let cpg = CentralPatternGenerator::new(body_plan.arrangement, Gait::Walk, 14.0)?;
        Ok(Self::build_validated(body_plan, cpg, seed))
    }

    /// Creates an adult human biped preset.
    pub fn human(seed: u64) -> Self {
        Self::from_valid_plan(BodyPlan::human(), seed)
    }

    /// Creates a medium dog quadruped preset.
    pub fn dog(seed: u64) -> Self {
        Self::from_valid_plan(BodyPlan::dog(), seed)
    }

    /// Creates an adult horse quadruped preset.
    pub fn horse(seed: u64) -> Self {
        Self::from_valid_plan(BodyPlan::horse(), seed)
    }

    /// Creates a domestic cat quadruped preset.
    pub fn cat(seed: u64) -> Self {
        Self::from_valid_plan(BodyPlan::cat(), seed)
    }

    fn from_valid_plan(body_plan: BodyPlan, seed: u64) -> Self {
        let cpg = CentralPatternGenerator::new_preset(body_plan.arrangement, 14.0);
        Self::build_validated(body_plan, cpg, seed)
    }

    fn build_validated(body_plan: BodyPlan, cpg: CentralPatternGenerator, seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let cadence_jitter = 1.0 + 0.015 * (2.0 * rng.next_f64() - 1.0);
        let leg_count = body_plan.leg_count();
        let com = Vec3::new(0.0, 0.96 * body_plan.leg_length_m, 0.0);
        let (legs, foot_contacts, leg_angles) = init_leg_pose(&body_plan, &cpg, com);

        let state = AnimalState {
            time: 0.0,
            position: com,
            velocity: Vec3::ZERO,
            heading_rad: 0.0,
            pitch_rad: 0.0,
            orientation: Quat::IDENTITY,
            speed: 0.0,
            target_speed: 0.0,
            froude_number: 0.0,
            gait: Gait::Walk,
            duty_factor: 1.0,
            stride_frequency_hz: 0.0,
            leg_count,
            foot_contacts,
            leg_angles,
        };

        Self {
            plan: body_plan,
            cpg,
            rng,
            gait_override: None,
            default_ground_y: 0.0,
            smoothed_ground_y: 0.0,
            smoothed_pitch_rad: 0.0,
            cadence_jitter,
            legs,
            state,
        }
    }

    /// Sets the target forward speed in m/s (clamped to `[0, max_speed_m_s]`).
    pub fn set_target_speed(&mut self, speed_m_s: f64) {
        if speed_m_s.is_finite() {
            self.state.target_speed = clamp_f64(speed_m_s, 0.0, self.plan.max_speed_m_s);
        }
    }

    /// Sets the heading angle in radians (`0` = `+X`, positive CCW around `+Y`).
    pub fn set_heading(&mut self, heading_rad: f64) {
        if heading_rad.is_finite() {
            self.state.heading_rad = heading_rad;
        }
    }

    /// Forces a specific gait (for example [`Gait::Pace`] for side-by-side
    /// comparison), or `None` to resume automatic Froude-number switching.
    pub fn set_gait_override(&mut self, gait: Option<Gait>) -> Result<(), LocomotionError> {
        if let Some(g) = gait {
            if !g.is_valid_for(self.plan.arrangement) {
                return Err(LocomotionError::IncompatibleGait {
                    reason: "requested gait is not valid for this body plan",
                });
            }
            self.cpg.set_gait(g);
            self.state.gait = g;
        }
        self.gait_override = gait;
        Ok(())
    }

    /// Returns the active foot contacts (`len == 2` for bipeds, `4` for quadrupeds).
    pub fn foot_contacts(&self) -> &[FootContact] {
        self.state.foot_contacts()
    }

    /// Returns the active two-link IK leg angles (`len == 2` or `4`).
    pub fn leg_angles(&self) -> &[LegAngles] {
        self.state.leg_angles()
    }

    /// Returns the currently active [`Gait`].
    pub fn gait(&self) -> Gait {
        self.state.gait
    }

    /// Returns the current dimensionless Froude number $\mathrm{Fr} = v^2 / (g L)$.
    pub fn froude_number(&self) -> f64 {
        self.state.froude_number
    }

    /// Returns the current stride duty factor $\beta$.
    pub fn duty_factor(&self) -> f64 {
        self.state.duty_factor
    }

    /// Returns a reference to the internal coupled-oscillator CPG.
    pub fn cpg(&self) -> &CentralPatternGenerator {
        &self.cpg
    }

    /// Returns the animal's [`BodyPlan`].
    pub fn body_plan(&self) -> &BodyPlan {
        &self.plan
    }

    /// Advances the animal by `dt` over arbitrary terrain `ground_at(x, z) -> height`.
    pub fn step(&mut self, dt: Seconds, mut ground_at: impl FnMut(f64, f64) -> f64) {
        self.step_dyn(dt, &mut ground_at);
    }

    fn step_dyn(&mut self, dt: Seconds, mut ground_at: &mut dyn FnMut(f64, f64) -> f64) {
        let dt_s = dt.get();
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return;
        }
        self.state.time += dt_s;

        let (moving, active_gait, fr, freq_hz, duty) = self.update_speed_gait_and_cpg(dt_s);

        let fwd_x = cos(self.state.heading_rad);
        let fwd_z = sin(self.state.heading_rad);
        let prev_y = self.state.position.y;
        self.state.position.x += fwd_x * self.state.speed * dt_s;
        self.state.position.z += fwd_z * self.state.speed * dt_s;

        // Sample ground elevation and slope beneath body.
        let half_t = 0.5 * self.plan.torso_length_m.max(0.25 * self.plan.leg_length_m);
        let g_front = ground_at(
            self.state.position.x + fwd_x * half_t,
            self.state.position.z + fwd_z * half_t,
        );
        let g_hind = ground_at(
            self.state.position.x - fwd_x * half_t,
            self.state.position.z - fwd_z * half_t,
        );
        let g_center = 0.5 * (g_front + g_hind);
        let target_pitch = clamp_f64(atan2(g_front - g_hind, 2.0 * half_t), -0.55, 0.55);

        let ground_alpha = clamp_f64(14.0 * dt_s, 0.0, 1.0);
        self.smoothed_ground_y += (g_center - self.smoothed_ground_y) * ground_alpha;
        self.smoothed_pitch_rad += (target_pitch - self.smoothed_pitch_rad) * ground_alpha;
        self.state.pitch_rad = self.smoothed_pitch_rad;

        let (vert_offset, slip_compression) =
            self.compute_vertical_trajectory(moving, active_gait, fr, freq_hz, duty);
        let com_y = self.smoothed_ground_y + 0.94 * self.plan.leg_length_m + vert_offset;
        self.state.position.y = com_y;
        self.state.velocity = Vec3::new(
            fwd_x * self.state.speed,
            (com_y - prev_y) / dt_s,
            fwd_z * self.state.speed,
        );

        let yaw_q = Quat::from_axis_angle(Vec3::Y, -self.state.heading_rad);
        let pitch_q = Quat::from_axis_angle(Vec3::Z, self.state.pitch_rad);
        self.state.orientation = (yaw_q * pitch_q).normalize();

        let ctx = StepLegContext {
            moving,
            froude: fr,
            freq_hz,
            duty,
            slip_compression,
            fwd_x,
            fwd_z,
        };
        update_legs_and_ik(
            &self.plan,
            &self.cpg,
            &mut self.legs,
            &mut self.state,
            &ctx,
            &mut ground_at,
        );
    }

    fn update_speed_gait_and_cpg(&mut self, dt_s: f64) -> (bool, Gait, f64, f64, f64) {
        let alpha_v = 1.0 - exp(-6.0 * dt_s);
        self.state.speed += (self.state.target_speed - self.state.speed) * alpha_v;
        if self.state.speed < 1e-4 && self.state.target_speed < 1e-4 {
            self.state.speed = 0.0;
        }

        let fr = froude_number(self.state.speed, self.plan.leg_length_m, self.plan.gravity);
        self.state.froude_number = fr;
        let active_gait = match self.gait_override {
            Some(g) => g,
            None => Gait::select_by_froude(
                self.plan.arrangement,
                fr,
                self.state.gait,
                self.plan.prefers_pace,
            ),
        };
        if active_gait != self.state.gait {
            self.state.gait = active_gait;
            self.cpg.set_gait(active_gait);
        }

        let moving = self.state.speed > 0.03;
        let freq_hz = if moving {
            active_gait.stride_frequency_hz(
                self.state.speed,
                self.plan.leg_length_m,
                self.plan.gravity,
            ) * self.cadence_jitter
        } else {
            0.0
        };
        let duty = if moving {
            active_gait.duty_factor(fr)
        } else {
            1.0
        };
        self.state.stride_frequency_hz = freq_hz;
        self.state.duty_factor = duty;

        if moving {
            let phase_noise = 0.0015 * (2.0 * self.rng.next_f64() - 1.0) * dt_s;
            self.cpg.perturb_phase(0, phase_noise);
            self.cpg.step(dt_s, freq_hz);
        }
        (moving, active_gait, fr, freq_hz, duty)
    }

    fn compute_vertical_trajectory(
        &self,
        moving: bool,
        active_gait: Gait,
        fr: f64,
        freq_hz: f64,
        duty: f64,
    ) -> (f64, f64) {
        let l0 = self.plan.leg_length_m;
        if !moving {
            return (0.0, 0.0);
        }
        if !active_gait.is_running() {
            let p0 = self.cpg.phase_cycle(0);
            let p1 = self.cpg.phase_cycle(1);
            let stance_u = if p0 < duty {
                p0 / duty
            } else if p1 < duty {
                p1 / duty
            } else {
                0.5
            };
            let stride_len = self.state.speed / freq_hz.max(0.25);
            let half_sweep = clamp_f64(0.5 * stride_len * duty / l0, 0.08, 0.42);
            return (vault_height_offset(l0, half_sweep, stance_u), 0.0);
        }

        let static_deflection =
            (self.plan.mass_kg * self.plan.gravity) / self.plan.leg_stiffness_n_per_m;
        let dynamic_amp = clamp_f64(
            static_deflection * (1.2 + 0.35 * sqrt(fr)),
            0.03 * l0,
            0.16 * l0,
        );
        let n = self.plan.leg_count();
        let mut max_load: f64 = 0.0;
        let mut any_contact = false;
        for i in 0..n {
            let ph = self.cpg.phase_cycle(i);
            if ph < duty {
                any_contact = true;
                let load = sin(PI * (ph / duty));
                if load > max_load {
                    max_load = load;
                }
            }
        }
        if any_contact {
            let comp = dynamic_amp * max_load;
            (-comp, comp)
        } else {
            let ph = self.cpg.phase_cycle(0);
            let u_f = clamp_f64((ph - duty) / (1.0 - duty).max(0.05), 0.0, 1.0);
            (0.75 * dynamic_amp * sin(PI * u_f), 0.0)
        }
    }
}

impl Simulation for Animal {
    type State = AnimalState;
    type Input = AnimalInput;

    fn step(&mut self, dt: Seconds) {
        let ground_y = self.default_ground_y;
        Animal::step(self, dt, |_, _| ground_y);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            AnimalInput::SetTargetSpeed(v) => self.set_target_speed(v),
            AnimalInput::SetHeading(h) => self.set_heading(h),
            AnimalInput::SetGaitOverride(g) => {
                let _ = self.set_gait_override(g);
            }
            AnimalInput::SetGroundHeight(y) => {
                if y.is_finite() {
                    self.default_ground_y = y;
                }
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for Animal {
    type Snapshot = Animal;

    fn snapshot(&self) -> Self::Snapshot {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.clone();
    }
}
