//! Undulatory fish swimming: Lighthill elongated-body theory and the Strouhal number.
//!
//! Swimming vertebrates from tadpoles to whales cruise in a remarkably narrow
//! **Strouhal number** band $\mathrm{St} = f A / U \in [0.2, 0.4]$
//! (Taylor, Nudds & Thomas 2003), where $f$ is the tail-beat frequency, $A$ is
//! the peak-to-peak tail excursion, and $U$ is the forward swimming speed.
//!
//! The spine bends in a backward-travelling wave:
//!
//! $$y(x, t) = a(x)\,\sin(k x - \omega t), \qquad a(L) = \tfrac{1}{2} A,$$
//!
//! whose shape distinguishes **anguilliform** (eel, whole-body undulation),
//! **carangiform** (trout, posterior-half undulation), and **thunniform**
//! (tuna, stiff body + oscillating lunate caudal fin) swimmers.
//!
//! Mean thrust and total mechanical power follow Lighthill's (1960, 1971)
//! elongated-body theory:
//!
//! $$\bar{T} = \frac{1}{4} m_a (\omega a_{\text{tail}})^2 \left(1 - \frac{U^2}{c^2}\right),
//! \qquad c = f \lambda, \qquad m_a = \frac{\pi}{4}\rho_w h_{\text{tail}}^2,$$
//!
//! balancing quadratic active swimming drag $D = \frac{1}{2}\rho_w S_w C_d U^2$
//! (Webb 1975). Because both thrust and drag scale with $f^2$ and $U^2$,
//! equilibrium $\mathrm{St}$ stays inside $[0.2, 0.4]$ from cruise to sprint.

mod physics;
mod plan;

use core::f64::consts::TAU;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float::{clamp_f64, cos, sin};
use simbiguity_math::{Vec2, Vec3};

use crate::error::LocomotionError;
use physics::{compute_midline, wrap_tau};

pub use physics::{hydrodynamic_drag, lighthill_power, lighthill_thrust, strouhal_number};
pub use plan::{
    SwimmerPlan, SwimmerPreset, SwimmingMode, MIDLINE_POINTS, STROUHAL_OPTIMAL_MAX,
    STROUHAL_OPTIMAL_MIN, WATER_DENSITY_FRESH, WATER_DENSITY_SEA,
};

/// External input delivered to [`Swimmer`] via [`simbiguity_core::Simulation::apply`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SwimmerInput {
    /// Commands tail-beat frequency (Hz) and peak-to-peak tail excursion amplitude (m).
    SetTailBeat {
        /// Tail-beat frequency in Hz (`0` = coasting with no thrust).
        freq_hz: f64,
        /// Peak-to-peak tail-beat amplitude $A$ in metres (`0` = coasting).
        amp_m: f64,
    },
    /// Commands a new swimming heading in radians (`0` = `+X`, positive CCW around `+Y`).
    SetHeading(f64),
    /// Sets the ambient water current velocity vector in m/s.
    SetCurrent(Vec3),
}

/// Complete observable state of a simulated [`Swimmer`].
#[derive(Debug, Clone, PartialEq)]
pub struct SwimmerState {
    /// Elapsed simulation time in seconds.
    pub time: f64,
    /// World-space snout/centre position in metres.
    pub position: Vec3,
    /// World-space ground velocity in m/s (swim velocity plus water current).
    pub velocity: Vec3,
    /// Heading angle in radians (`0` = `+X`).
    pub heading_rad: f64,
    /// Forward swimming speed $U$ relative to the water in m/s.
    pub speed: f64,
    /// Commanded tail-beat frequency $f$ in Hz.
    pub tail_freq_hz: f64,
    /// Commanded peak-to-peak tail excursion $A$ in metres.
    pub tail_amp_m: f64,
    /// Travelling-wave phase $\omega t$ in radians.
    pub phase_rad: f64,
    /// Lighthill mean reactive thrust $\bar{T}$ in newtons.
    pub thrust_n: f64,
    /// Active hydrodynamic body drag $D$ in newtons.
    pub drag_n: f64,
    /// Mean mechanical swimming power $\bar{P}$ in watts.
    pub power_w: f64,
    /// Lighthill Froude propulsive efficiency $\eta \in [0, 1]$.
    pub efficiency: f64,
    /// Current Strouhal number $\mathrm{St} = f A / U$.
    pub strouhal: f64,
    /// Body-frame spine midline points `(x, y)` in metres (`x` from `0` at snout to `L` at tail).
    pub midline: [Vec2; MIDLINE_POINTS],
}

/// A deterministic undulating swimmer driven by Lighthill's elongated-body theory.
#[derive(Debug, Clone, PartialEq)]
pub struct Swimmer {
    plan: SwimmerPlan,
    rng: Rng,
    cadence_jitter: f64,
    current: Vec3,
    state: SwimmerState,
}

impl Swimmer {
    /// Creates a new swimmer from a built-in [`SwimmerPreset`] with default seed `1`.
    ///
    /// Tail beat is initialised to the preset's nominal cruising frequency and amplitude.
    pub fn new(preset: SwimmerPreset) -> Self {
        Self::with_seed(preset, 1)
    }

    /// Creates a new swimmer from a built-in [`SwimmerPreset`] and deterministic `seed`.
    pub fn with_seed(preset: SwimmerPreset, seed: u64) -> Self {
        Self::build_validated(SwimmerPlan::from_preset(preset), seed)
    }

    /// Creates a swimmer from a custom [`SwimmerPlan`] and deterministic `seed`.
    pub fn from_plan(plan: SwimmerPlan, seed: u64) -> Result<Self, LocomotionError> {
        plan.validate()?;
        Ok(Self::build_validated(plan, seed))
    }

    fn build_validated(plan: SwimmerPlan, seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let cadence_jitter = 1.0 + 0.004 * (2.0 * rng.next_f64() - 1.0);
        let midline = compute_midline(&plan, plan.cruise_amp_m, 0.0);
        let state = SwimmerState {
            time: 0.0,
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            heading_rad: 0.0,
            speed: 0.0,
            tail_freq_hz: plan.cruise_freq_hz,
            tail_amp_m: plan.cruise_amp_m,
            phase_rad: 0.0,
            thrust_n: 0.0,
            drag_n: 0.0,
            power_w: 0.0,
            efficiency: 0.0,
            strouhal: 0.0,
            midline,
        };
        let mut swimmer = Self {
            plan,
            rng,
            cadence_jitter,
            current: Vec3::ZERO,
            state,
        };
        swimmer.refresh_forces();
        swimmer
    }

    /// Commands the tail-beat frequency `freq_hz` (Hz) and peak-to-peak tail excursion
    /// amplitude `amp_m` (metres). Passing `0.0` for either stops propulsion so the
    /// fish coasts under drag alone.
    pub fn set_tail_beat(&mut self, freq_hz: f64, amp_m: f64) {
        if freq_hz.is_finite() {
            self.state.tail_freq_hz = clamp_f64(freq_hz, 0.0, self.plan.max_freq_hz);
        }
        if amp_m.is_finite() {
            self.state.tail_amp_m = clamp_f64(amp_m, 0.0, self.plan.max_amp_m);
        }
        self.refresh_forces();
        self.state.midline =
            compute_midline(&self.plan, self.state.tail_amp_m, self.state.phase_rad);
    }

    /// Sets the swimming heading in radians (`0` = `+X`, positive CCW around `+Y`).
    pub fn set_heading(&mut self, heading_rad: f64) {
        if heading_rad.is_finite() {
            self.state.heading_rad = heading_rad;
        }
    }

    /// Sets the default ambient water current velocity (m/s) used by [`Swimmer::step`].
    pub fn set_current(&mut self, water_velocity: Vec3) {
        if water_velocity.x.is_finite()
            && water_velocity.y.is_finite()
            && water_velocity.z.is_finite()
        {
            self.current = water_velocity;
        }
    }

    /// Advances the swimmer by `dt` in uniform ambient current.
    pub fn step(&mut self, dt: Seconds) {
        let cur = self.current;
        self.step_in_flow(dt, |_| cur);
    }

    /// Advances the swimmer by `dt`, sampling the local water velocity via `current_at(pos)`.
    pub fn step_in_flow(&mut self, dt: Seconds, mut current_at: impl FnMut(Vec3) -> Vec3) {
        let dt_s = dt.get();
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return;
        }
        self.state.time += dt_s;

        let active_beat = self.state.tail_freq_hz > 0.0 && self.state.tail_amp_m > 0.0;
        let eff_freq = if active_beat {
            let micro_noise = 1.0 + 0.001 * (2.0 * self.rng.next_f64() - 1.0);
            self.state.tail_freq_hz * self.cadence_jitter * micro_noise
        } else {
            0.0
        };
        let amp = if active_beat {
            self.state.tail_amp_m
        } else {
            0.0
        };

        let ma = self.plan.added_mass_per_length();
        let lam = self.plan.wavelength_m();
        let m_eff = self.plan.mass_kg * (1.0 + self.plan.added_mass_fraction);
        // Tiny low-Re linear viscous skin friction so a coasting fish slows cleanly to rest
        // without perturbing cruising Strouhal numbers (< 0.2% of cruise drag).
        let c_visc = 0.004 * self.plan.mass_kg;

        let accel = |u: f64| -> f64 {
            let u_pos = if u > 0.0 { u } else { 0.0 };
            let t_n = lighthill_thrust(ma, eff_freq, amp, lam, u_pos);
            let d_n = hydrodynamic_drag(
                self.plan.water_density_kg_m3,
                self.plan.wetted_area_m2,
                self.plan.drag_coeff,
                u_pos,
            ) + c_visc * u_pos;
            (t_n - d_n) / m_eff
        };

        // RK4 integration with bounded substeps for unconditional stability even at high sprint freq.
        let substeps = ((dt_s / 0.005) as usize).max(1);
        let h = dt_s / (substeps as f64);
        let mut u = self.state.speed;
        for _ in 0..substeps {
            let k1 = accel(u);
            let k2 = accel((u + 0.5 * h * k1).max(0.0));
            let k3 = accel((u + 0.5 * h * k2).max(0.0));
            let k4 = accel((u + h * k3).max(0.0));
            u += (h / 6.0) * (k1 + 2.0 * k2 + 2.0 * k3 + k4);
            if u < 0.0 || (!active_beat && u < 1e-13) {
                u = 0.0;
            }
        }
        self.state.speed = u;

        // Advance body travelling wave phase.
        self.state.phase_rad = wrap_tau(self.state.phase_rad + TAU * eff_freq * dt_s);
        self.state.midline = compute_midline(&self.plan, amp, self.state.phase_rad);

        // Update world-space position and velocity (water current + forward swimming).
        let flow = current_at(self.state.position);
        let fwd = Vec3::new(
            cos(self.state.heading_rad),
            0.0,
            sin(self.state.heading_rad),
        );
        let vel = Vec3::new(
            fwd.x * self.state.speed + flow.x,
            flow.y,
            fwd.z * self.state.speed + flow.z,
        );
        self.state.velocity = vel;
        self.state.position = Vec3::new(
            self.state.position.x + vel.x * dt_s,
            self.state.position.y + vel.y * dt_s,
            self.state.position.z + vel.z * dt_s,
        );

        self.refresh_forces();
    }

    fn refresh_forces(&mut self) {
        let ma = self.plan.added_mass_per_length();
        let lam = self.plan.wavelength_m();
        let active_beat = self.state.tail_freq_hz > 0.0 && self.state.tail_amp_m > 0.0;
        let f = if active_beat {
            self.state.tail_freq_hz * self.cadence_jitter
        } else {
            0.0
        };
        let a = if active_beat {
            self.state.tail_amp_m
        } else {
            0.0
        };
        let u = self.state.speed;

        self.state.thrust_n = lighthill_thrust(ma, f, a, lam, u);
        self.state.drag_n = hydrodynamic_drag(
            self.plan.water_density_kg_m3,
            self.plan.wetted_area_m2,
            self.plan.drag_coeff,
            u,
        );
        self.state.power_w = lighthill_power(ma, f, a, lam, u);
        self.state.strouhal = strouhal_number(self.state.tail_freq_hz, a, u);

        let useful = self.state.thrust_n * u;
        self.state.efficiency = if self.state.power_w > 1e-12 && useful > 0.0 {
            clamp_f64(useful / self.state.power_w, 0.0, 1.0)
        } else {
            0.0
        };
    }

    /// Returns the body-frame spine midline points `(x, y)` in metres (`x` from `0` at snout to `L` at tail).
    pub fn midline(&self) -> &[Vec2] {
        &self.state.midline
    }

    /// Cheap point query returning the body-frame spine deflection `(x, y)` at spine fraction
    /// `frac` in `[0, 1]` (`0` = snout, `1` = tail tip) without copying the full midline.
    pub fn midline_at(&self, frac: f64) -> Vec2 {
        let xi = clamp_f64(frac, 0.0, 1.0);
        let x = xi * self.plan.length_m;
        let k = TAU / self.plan.wavelength_m();
        let a_half = 0.5 * self.state.tail_amp_m * self.plan.envelope(xi);
        let y = a_half * sin(k * x - self.state.phase_rad);
        Vec2::new(x, y)
    }

    /// Returns the current forward swimming speed relative to water in m/s.
    pub fn speed(&self) -> f64 {
        self.state.speed
    }

    /// Returns the current dimensionless Strouhal number $\mathrm{St} = f A / U$.
    pub fn strouhal(&self) -> f64 {
        self.state.strouhal
    }

    /// Returns the current Lighthill mean reactive thrust in newtons.
    pub fn thrust_n(&self) -> f64 {
        self.state.thrust_n
    }

    /// Returns the current active hydrodynamic drag in newtons.
    pub fn drag_n(&self) -> f64 {
        self.state.drag_n
    }

    /// Returns the current mechanical swimming power in watts.
    pub fn power_w(&self) -> f64 {
        self.state.power_w
    }

    /// Returns the current Froude propulsive efficiency $\eta \in [0, 1]$.
    pub fn efficiency(&self) -> f64 {
        self.state.efficiency
    }

    /// Returns the swimmer's [`SwimmerPlan`].
    pub fn plan(&self) -> &SwimmerPlan {
        &self.plan
    }
}

impl Simulation for Swimmer {
    type State = SwimmerState;
    type Input = SwimmerInput;

    fn step(&mut self, dt: Seconds) {
        Swimmer::step(self, dt);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            SwimmerInput::SetTailBeat { freq_hz, amp_m } => self.set_tail_beat(freq_hz, amp_m),
            SwimmerInput::SetHeading(h) => self.set_heading(h),
            SwimmerInput::SetCurrent(c) => self.set_current(c),
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for Swimmer {
    type Snapshot = Swimmer;

    fn snapshot(&self) -> Self::Snapshot {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.clone();
    }
}
