//! Flapping flight: wing loading, minimum flight speed, Pennycuick wingbeat
//! scaling, and quasi-steady blade-element aerodynamics.
//!
//! A bird flying horizontally must generate lift $L = \frac{1}{2}\rho V^2 S C_L$
//! equal to its weight $m g$. With maximum lift coefficient $C_{L,\max}$, this
//! imposes a **minimum level flight speed** set by wing loading $W / S = m g / S$:
//!
//! $$V_{\min} = \sqrt{\frac{2 m g}{\rho S C_{L,\max}}}.$$
//!
//! Natural cruising wingbeat frequency scales across birds according to
//! Pennycuick (1996, 2008):
//!
//! $$f = m^{3/8} g^{1/2} b^{-23/24} S^{-1/3} \rho^{-3/8},$$
//!
//! so larger birds with longer wingspans $b$ and larger wing areas $S$ flap
//! noticeably slower than smaller birds (e.g. herring gull $\approx 3.6\ \text{Hz}$
//! vs rock pigeon $\approx 7.7\ \text{Hz}$).
//!
//! Hummingbirds tilt their stroke plane nearly horizontal and flap symmetrically
//! on both half-strokes at high frequency, enabling sustained hovering at
//! $V = 0\ \text{m/s}$ (Chai & Dudley 1995; Warrick, Tobalske & Powers 2005).

mod aero;
mod plan;

use core::f64::consts::TAU;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float::{clamp_f64, cos, exp, sin};
use simbiguity_math::Vec3;

use crate::error::LocomotionError;
use aero::{
    eval_forward_aero, eval_hover_aero, eval_wing_angles, pennycuick_power, wrap_tau, AeroContext,
};

pub use aero::{
    blade_element_lift_coeff, minimum_flight_speed, pennycuick_wingbeat_frequency, wing_loading,
    WingAngles,
};
pub use plan::{FlightRegime, FlyerPlan, FlyerPreset, AIR_DENSITY_SEA_LEVEL, WING_STRIPS};

/// External input delivered to [`Flyer`] via [`simbiguity_core::Simulation::apply`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FlyerInput {
    /// Commands a new target horizontal airspeed in m/s.
    SetTargetSpeed(f64),
    /// Commands flapping throttle effort (`0.0` = glide/coast, `1.0` = cruise/hover, `>1.0` = takeoff burst).
    SetThrottle(f64),
    /// Sets the default ambient wind velocity vector (m/s) used by [`simbiguity_core::Simulation::step`].
    SetWind(Vec3),
    /// Commands a new flight heading in radians (`0` = `+X`).
    SetHeading(f64),
}

/// Complete observable state of a simulated [`Flyer`].
#[derive(Debug, Clone, PartialEq)]
pub struct FlyerState {
    /// Elapsed simulation time in seconds.
    pub time: f64,
    /// World-space centre-of-mass position in metres (`y` = altitude).
    pub position: Vec3,
    /// World-space ground velocity in m/s.
    pub velocity: Vec3,
    /// Airspeed $\|\mathbf{v} - \mathbf{v}_{\text{wind}}\|$ in m/s.
    pub airspeed: f64,
    /// Commanded target airspeed in m/s.
    pub target_speed: f64,
    /// Active flapping throttle effort (`[0.0, 1.5]`).
    pub throttle: f64,
    /// Heading angle in radians (`0` = `+X`).
    pub heading_rad: f64,
    /// Body pitch angle in radians (`+` = nose up, `-` = nose down in dive/stall).
    pub body_pitch_rad: f64,
    /// Active wingbeat frequency in Hz.
    pub wingbeat_hz: f64,
    /// Current articulated wing angles.
    pub wing_angles: WingAngles,
    /// Instantaneous aerodynamic lift in newtons.
    pub lift_n: f64,
    /// Instantaneous aerodynamic drag in newtons.
    pub drag_n: f64,
    /// Instantaneous flapping thrust in newtons.
    pub thrust_n: f64,
    /// Total mechanical flight power (induced + parasite + profile) in watts.
    pub power_w: f64,
    /// Active aerodynamic flight regime.
    pub regime: FlightRegime,
    /// `true` when the wing is stalled (airspeed below $V_{\min}$ without hover lift).
    pub stalled: bool,
}

/// A deterministic flapping-wing bird driven by quasi-steady blade-element
/// aerodynamics and Pennycuick (2008) scaling.
#[derive(Debug, Clone, PartialEq)]
pub struct Flyer {
    plan: FlyerPlan,
    rng: Rng,
    cadence_jitter: f64,
    phase_rad: f64,
    default_wind: Vec3,
    target_altitude_m: f64,
    state: FlyerState,
}

impl Flyer {
    /// Creates a new flyer from a built-in [`FlyerPreset`] with default seed `1`.
    pub fn new(preset: FlyerPreset) -> Self {
        Self::with_seed(preset, 1)
    }

    /// Creates a new flyer from a built-in [`FlyerPreset`] and deterministic `seed`.
    pub fn with_seed(preset: FlyerPreset, seed: u64) -> Self {
        Self::build_validated(FlyerPlan::from_preset(preset), seed)
    }

    /// Creates a flyer from a custom [`FlyerPlan`] and deterministic `seed`.
    pub fn from_plan(plan: FlyerPlan, seed: u64) -> Result<Self, LocomotionError> {
        plan.validate()?;
        Ok(Self::build_validated(plan, seed))
    }

    fn build_validated(plan: FlyerPlan, seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let cadence_jitter = 1.0 + 0.004 * (2.0 * rng.next_f64() - 1.0);
        let init_speed = plan.cruise_speed_m_s;
        let init_alt = if plan.can_hover { 1.5 } else { 8.0 };
        let base_hz = plan.wingbeat_frequency();
        let active_hz = if plan.can_hover {
            base_hz * 1.32
        } else {
            base_hz
        };
        let regime = if plan.can_hover && init_speed < 0.5 {
            FlightRegime::Hover
        } else {
            FlightRegime::Cruise
        };
        let wing_angles = eval_wing_angles(&plan, 0.0, 1.0, regime, init_speed);
        let weight = plan.mass_kg * plan.gravity;
        let power_w = pennycuick_power(&plan, init_speed, active_hz, 1.0);

        let state = FlyerState {
            time: 0.0,
            position: Vec3::new(0.0, init_alt, 0.0),
            velocity: Vec3::new(init_speed, 0.0, 0.0),
            airspeed: init_speed,
            target_speed: init_speed,
            throttle: 1.0,
            heading_rad: 0.0,
            body_pitch_rad: if plan.can_hover { 0.48 } else { 0.05 },
            wingbeat_hz: active_hz,
            wing_angles,
            lift_n: weight,
            drag_n: 0.0,
            thrust_n: 0.0,
            power_w,
            regime,
            stalled: false,
        };

        Self {
            plan,
            rng,
            cadence_jitter,
            phase_rad: 0.0,
            default_wind: Vec3::ZERO,
            target_altitude_m: init_alt,
            state,
        }
    }

    /// Minimum level-flight airspeed $V_{\min} = \sqrt{\frac{2 m g}{\rho S C_{L,\max}}}$ in m/s.
    pub fn minimum_speed(&self) -> f64 {
        self.plan.minimum_speed()
    }

    /// Pennycuick (1996, 2008) cruising wingbeat frequency scaling in Hz.
    pub fn wingbeat_frequency(&self) -> f64 {
        self.plan.wingbeat_frequency()
    }

    /// Current active wingbeat frequency in Hz (modulated by hover/takeoff effort).
    pub fn active_wingbeat_hz(&self) -> f64 {
        self.state.wingbeat_hz
    }

    /// Returns the current articulated [`WingAngles`].
    pub fn wing_angles(&self) -> WingAngles {
        self.state.wing_angles
    }

    /// Returns the current airspeed in m/s.
    pub fn airspeed(&self) -> f64 {
        self.state.airspeed
    }

    /// Returns `true` when the wing is stalled below $V_{\min}$.
    pub fn is_stalled(&self) -> bool {
        self.state.stalled
    }

    /// Returns the current [`FlightRegime`].
    pub fn regime(&self) -> FlightRegime {
        self.state.regime
    }

    /// Returns the current aerodynamic lift in newtons.
    pub fn lift_n(&self) -> f64 {
        self.state.lift_n
    }

    /// Returns the current aerodynamic drag in newtons.
    pub fn drag_n(&self) -> f64 {
        self.state.drag_n
    }

    /// Returns the current flapping thrust in newtons.
    pub fn thrust_n(&self) -> f64 {
        self.state.thrust_n
    }

    /// Returns the current mechanical power in watts.
    pub fn power_w(&self) -> f64 {
        self.state.power_w
    }

    /// Returns wing loading $W / S = m g / S$ in $\text{N/m}^2$.
    pub fn wing_loading(&self) -> f64 {
        self.plan.wing_loading()
    }

    /// Returns the flyer's [`FlyerPlan`].
    pub fn plan(&self) -> &FlyerPlan {
        &self.plan
    }

    /// Sets the target forward airspeed in m/s (clamped to `[0, max_speed_m_s]`).
    pub fn set_target_speed(&mut self, speed_m_s: f64) {
        if speed_m_s.is_finite() {
            self.state.target_speed = clamp_f64(speed_m_s, 0.0, self.plan.max_speed_m_s);
        }
    }

    /// Sets the flapping throttle effort (`0.0` = glide, `1.0` = cruise/hover, `1.35` = takeoff).
    pub fn set_throttle(&mut self, throttle: f64) {
        if throttle.is_finite() {
            self.state.throttle = clamp_f64(throttle, 0.0, 1.5);
        }
    }

    /// Sets the flight heading in radians (`0` = `+X`, positive CCW around `+Y`).
    pub fn set_heading(&mut self, heading_rad: f64) {
        if heading_rad.is_finite() {
            self.state.heading_rad = heading_rad;
        }
    }

    /// Sets the default ambient wind velocity (m/s) used by [`simbiguity_core::Simulation::step`].
    pub fn set_wind(&mut self, wind: Vec3) {
        if wind.x.is_finite() && wind.y.is_finite() && wind.z.is_finite() {
            self.default_wind = wind;
        }
    }

    /// Sets the bird's world-space position (and updates hover/cruise reference altitude).
    pub fn set_position(&mut self, pos: Vec3) {
        if pos.x.is_finite() && pos.y.is_finite() && pos.z.is_finite() {
            self.state.position = pos;
            if pos.y > 0.0 {
                self.target_altitude_m = pos.y;
            }
        }
    }

    /// Sets the bird's world-space velocity directly (useful for takeoff or stall scenarios).
    pub fn set_velocity(&mut self, vel: Vec3) {
        if vel.x.is_finite() && vel.y.is_finite() && vel.z.is_finite() {
            self.state.velocity = vel;
            self.state.airspeed = (vel - self.default_wind).length();
        }
    }

    /// Places the bird into a low-speed takeoff launch configuration just off the ground,
    /// with elevated throttle to accelerate through $V_{\min}$ into cruise.
    pub fn start_takeoff(&mut self) {
        let fwd_x = cos(self.state.heading_rad);
        let fwd_z = sin(self.state.heading_rad);
        let launch_speed = if self.plan.can_hover {
            0.0
        } else {
            0.42 * self.minimum_speed()
        };
        self.state.position = Vec3::new(0.0, 0.5, 0.0);
        self.target_altitude_m = if self.plan.can_hover { 1.5 } else { 5.0 };
        self.state.velocity = Vec3::new(fwd_x * launch_speed, 0.8, fwd_z * launch_speed);
        self.state.airspeed = launch_speed;
        self.state.target_speed = if self.plan.can_hover {
            0.0
        } else {
            self.plan.cruise_speed_m_s
        };
        self.state.throttle = if self.plan.can_hover { 1.0 } else { 1.35 };
        self.state.regime = if self.plan.can_hover {
            FlightRegime::Hover
        } else {
            FlightRegime::Takeoff
        };
        self.state.stalled = false;
    }

    /// Cheap point query returning the body-relative 3D wingtip offset for the left
    /// (`right_wing == false`) or right (`right_wing == true`) wing in metres.
    pub fn wing_tip_offset(&self, right_wing: bool) -> Vec3 {
        let half_span = 0.5 * self.plan.wingspan_m * self.state.wing_angles.fold;
        let side = if right_wing { 1.0 } else { -1.0 };
        let flap = self.state.wing_angles.flap_rad;
        let sweep = self.state.wing_angles.sweep_rad;
        Vec3::new(
            half_span * sin(sweep) * cos(flap),
            half_span * sin(flap),
            side * half_span * cos(sweep) * cos(flap),
        )
    }

    /// Advances the bird by `dt` seconds in ambient `wind` velocity (m/s).
    pub fn step(&mut self, dt: Seconds, wind: Vec3) {
        let dt_s = dt.get();
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return;
        }
        let wind_clean = if wind.x.is_finite() && wind.y.is_finite() && wind.z.is_finite() {
            wind
        } else {
            Vec3::ZERO
        };

        self.state.time += dt_s;
        let substeps = ((dt_s / 0.005) as usize).max(1);
        let h = dt_s / (substeps as f64);

        let jitter_tick = 1.0 + 0.001 * (2.0 * self.rng.next_f64() - 1.0);
        let base_hz = self.plan.wingbeat_frequency() * self.cadence_jitter * jitter_tick;
        let v_min = self.plan.minimum_speed();
        let weight = self.plan.mass_kg * self.plan.gravity;
        let fwd_x = cos(self.state.heading_rad);
        let fwd_z = sin(self.state.heading_rad);

        for _ in 0..substeps {
            let v_air = self.state.velocity - wind_clean;
            let v_fwd = v_air.x * fwd_x + v_air.z * fwd_z;
            let ctx = AeroContext {
                v_fwd: if v_fwd > 0.0 { v_fwd } else { 0.0 },
                v_y: v_air.y,
                airspeed: v_air.length(),
                v_min,
                base_hz,
                weight,
                altitude_m: self.state.position.y,
                target_altitude_m: self.target_altitude_m,
                target_speed: self.state.target_speed,
                throttle: self.state.throttle,
                phase_rad: self.phase_rad,
            };
            let forces = if self.plan.can_hover {
                eval_hover_aero(&self.plan, &ctx)
            } else {
                eval_forward_aero(&self.plan, &ctx)
            };

            self.phase_rad = wrap_tau(self.phase_rad + TAU * forces.active_hz * h);

            let net_fwd = forces.thrust_n - forces.drag_n;
            let net_y = forces.lift_n - weight;
            self.state.velocity.x += ((net_fwd / self.plan.mass_kg) * fwd_x) * h;
            self.state.velocity.y += (net_y / self.plan.mass_kg) * h;
            self.state.velocity.z += ((net_fwd / self.plan.mass_kg) * fwd_z) * h;

            let new_air = self.state.velocity - wind_clean;
            let new_fwd = new_air.x * fwd_x + new_air.z * fwd_z;
            if new_fwd < 0.0 && !self.plan.can_hover {
                self.state.velocity.x = wind_clean.x;
                self.state.velocity.z = wind_clean.z;
            }

            self.state.position.x += self.state.velocity.x * h;
            self.state.position.y += self.state.velocity.y * h;
            self.state.position.z += self.state.velocity.z * h;

            if self.state.position.y < 0.0 {
                self.state.position.y = 0.0;
                if self.state.velocity.y < 0.0 {
                    self.state.velocity.y = 0.0;
                }
            }

            let final_air = self.state.velocity - wind_clean;
            self.state.airspeed = final_air.length();
            self.state.regime = forces.regime;
            self.state.stalled = forces.stalled;
            self.state.wingbeat_hz = forces.active_hz;
            self.state.lift_n = forces.lift_n;
            self.state.drag_n = forces.drag_n;
            self.state.thrust_n = forces.thrust_n;
            let alpha_pitch = 1.0 - exp(-8.0 * h);
            self.state.body_pitch_rad +=
                (forces.body_pitch - self.state.body_pitch_rad) * alpha_pitch;
        }

        self.state.wing_angles = eval_wing_angles(
            &self.plan,
            self.phase_rad,
            self.state.throttle,
            self.state.regime,
            self.state.airspeed,
        );
        self.state.power_w = pennycuick_power(
            &self.plan,
            self.state.airspeed,
            self.state.wingbeat_hz,
            self.state.throttle,
        );
    }
}

impl Simulation for Flyer {
    type State = FlyerState;
    type Input = FlyerInput;

    fn step(&mut self, dt: Seconds) {
        let w = self.default_wind;
        Flyer::step(self, dt, w);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            FlyerInput::SetTargetSpeed(v) => self.set_target_speed(v),
            FlyerInput::SetThrottle(th) => self.set_throttle(th),
            FlyerInput::SetWind(w) => self.set_wind(w),
            FlyerInput::SetHeading(h) => self.set_heading(h),
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for Flyer {
    type Snapshot = Flyer;

    fn snapshot(&self) -> Self::Snapshot {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.clone();
    }
}
