//! Single spring-block stick-slip oscillator with exact analytical slip dynamics.
//!
//! A single block of mass `m` sits on a rough surface with static friction `Fs`
//! and dynamic friction `Fd < Fs`, pulled through a spring of stiffness `k` by a
//! tectonic driver moving at speed `v`.
//!
//! While stuck, spring force grows linearly (`k * v * t`) until it reaches `Fs`.
//! During slip (`m u'' + k(u - v t) = Fs - Fd`), the undamped harmonic solution
//! carries the block forward by `u(t_stop) - v t_stop = 2 (Fs - Fd) / k`, leaving
//! residual spring force `2 Fd - Fs` regardless of `m` or `v`. The subsequent
//! stick interval is therefore **exactly**:
//!
//! `T_stick = 2 (Fs - Fd) / (k * v)`.
//!
//! When `mass == 0.0` (the quasi-static / tectonic limit `t_slip -> 0`), slip is
//! instantaneous and the total recurrence period equals `2 (Fs - Fd) / (k * v)`
//! identically. When `mass > 0.0`, the full inertial trajectory is evaluated
//! analytically with zero numerical drift.

use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::{float, Vec3};

use crate::error::{require_non_negative, require_positive, QuakesError};
use crate::magnitude::{moment_magnitude, QuakeEvent};

/// Configuration for a [`SingleBlock`] stick-slip oscillator.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SingleBlockConfig {
    /// Spring stiffness `k` in N/m.
    pub stiffness: f64,
    /// Block mass `m` in kg (`0.0` selects the exact quasi-static instantaneous-slip limit).
    pub mass: f64,
    /// Static friction threshold `Fs` in N.
    pub static_friction: f64,
    /// Dynamic (sliding) friction `Fd` in N (`0 <= Fd < Fs`).
    pub dynamic_friction: f64,
    /// Tectonic loader speed `v` in m/s (`>= 0`).
    pub driver_velocity: f64,
    /// Shear modulus `mu` in Pa used to map slip into seismic moment `M0 = mu * A * slip`.
    pub rigidity_pa: f64,
    /// Effective fault patch area `A` in m².
    pub patch_area_m2: f64,
    /// Epicentre location in km reported in emitted [`QuakeEvent`]s.
    pub epicentre_km: Vec3,
    /// Maximum number of catalogue events retained.
    pub max_catalog_events: usize,
}

impl Default for SingleBlockConfig {
    fn default() -> Self {
        Self {
            stiffness: 4.0,
            mass: 0.25,
            static_friction: 2.4,
            dynamic_friction: 1.0,
            driver_velocity: 0.28,
            rigidity_pa: 3.0e10,
            patch_area_m2: 1.0e6,
            epicentre_km: Vec3::new(0.0, 0.0, 5.0),
            max_catalog_events: 2_048,
        }
    }
}

impl SingleBlockConfig {
    /// Validates all parameters.
    pub fn validate(&self) -> Result<(), QuakesError> {
        require_positive("stiffness", self.stiffness)?;
        require_non_negative("mass", self.mass)?;
        let fs = require_positive("static_friction", self.static_friction)?;
        let fd = require_non_negative("dynamic_friction", self.dynamic_friction)?;
        if fs <= fd {
            return Err(QuakesError::InvalidFrictionOrder);
        }
        require_non_negative("driver_velocity", self.driver_velocity)?;
        require_positive("rigidity_pa", self.rigidity_pa)?;
        require_positive("patch_area_m2", self.patch_area_m2)?;
        if !self.epicentre_km.x.is_finite()
            || !self.epicentre_km.y.is_finite()
            || !self.epicentre_km.z.is_finite()
        {
            return Err(QuakesError::NonFiniteParameter {
                name: "epicentre_km",
            });
        }
        Ok(())
    }
}

/// Whether the single spring-block is currently locked by static friction or sliding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockPhase {
    /// Locked against the rough surface (`block_vel == 0`, spring force `< Fs`).
    Stuck,
    /// Sliding forward under dynamic friction (`block_vel > 0`).
    Slipping,
}

/// Observable state of a [`SingleBlock`] simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct SingleBlockState {
    /// Elapsed simulation time in seconds.
    pub time_s: f64,
    /// Tectonic loader position in metres.
    pub driver_pos: f64,
    /// Block position in metres.
    pub block_pos: f64,
    /// Block velocity in m/s (`0.0` while stuck).
    pub block_vel: f64,
    /// Current spring force `k * (driver_pos - block_pos)` in N.
    pub spring_force: f64,
    /// Current stick/slip phase.
    pub phase: BlockPhase,
    /// Total number of completed slip events.
    pub slip_count: u64,
    /// Timestamp of the most recent slip onset (`None` before first slip).
    pub last_slip_onset_s: Option<f64>,
    /// Measured full recurrence period between consecutive slip onsets (`None` before 2nd slip).
    pub last_period_s: Option<f64>,
    /// Measured stick interval from previous arrest to the most recent slip onset.
    pub last_stick_duration_s: Option<f64>,
    /// Total displacement of the most recent completed slip in metres.
    pub last_slip_distance: f64,
    /// Seismic event catalogue emitted by completed slips.
    pub events: Vec<QuakeEvent>,
}

/// External inputs that can be applied to [`SingleBlock`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SingleBlockInput {
    /// Updates the tectonic loader speed `v >= 0`.
    SetDriverVelocity(f64),
    /// Moves the loader directly to `pos` (for interactive dragging).
    SetDriverPosition(f64),
    /// Advances the loader by `delta` metres (for interactive dragging).
    PullDriver(f64),
    /// Updates static and dynamic friction (`Fs > Fd >= 0`).
    SetFriction {
        /// New static friction threshold `Fs`.
        static_friction: f64,
        /// New dynamic friction `Fd`.
        dynamic_friction: f64,
    },
    /// Updates spring stiffness `k > 0`.
    SetStiffness(f64),
}

/// Saved snapshot of a [`SingleBlock`] simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct SingleBlockSnapshot {
    inner: SingleBlock,
}

/// Internal tracking for an in-progress analytical inertial slip.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ActiveSlip {
    onset_time_s: f64,
    start_block_pos: f64,
    start_driver_pos: f64,
    /// Effective spring excess `(F_0 - Fd) / k`.
    delta: f64,
    /// Loader speed frozen across the slip event.
    driver_vel: f64,
    /// Natural angular frequency `sqrt(k / m)`.
    omega: f64,
    /// Exact duration until `u'(tau) == 0`.
    duration_s: f64,
    /// Time elapsed since slip onset.
    elapsed_s: f64,
}

/// Exact analytical single spring-block stick-slip simulator.
#[derive(Debug, Clone, PartialEq)]
pub struct SingleBlock {
    config: SingleBlockConfig,
    state: SingleBlockState,
    active_slip: Option<ActiveSlip>,
    last_restick_time_s: Option<f64>,
    next_event_id: u64,
}

impl SingleBlock {
    /// Creates a new [`SingleBlock`] starting at rest (`driver_pos = 0, block_pos = 0`).
    pub fn new(config: SingleBlockConfig) -> Result<Self, QuakesError> {
        config.validate()?;
        Ok(Self {
            config,
            state: SingleBlockState {
                time_s: 0.0,
                driver_pos: 0.0,
                block_pos: 0.0,
                block_vel: 0.0,
                spring_force: 0.0,
                phase: BlockPhase::Stuck,
                slip_count: 0,
                last_slip_onset_s: None,
                last_period_s: None,
                last_stick_duration_s: None,
                last_slip_distance: 0.0,
                events: Vec::new(),
            },
            active_slip: None,
            last_restick_time_s: None,
            next_event_id: 1,
        })
    }

    /// Returns the active configuration.
    pub fn config(&self) -> SingleBlockConfig {
        self.config
    }

    /// Exact theoretical stick duration `2 * (Fs - Fd) / (k * v)` in seconds
    /// (returns `f64::INFINITY` when `driver_velocity == 0.0`).
    pub fn theoretical_stick_period(&self) -> f64 {
        if self.config.driver_velocity <= 0.0 {
            return f64::INFINITY;
        }
        2.0 * (self.config.static_friction - self.config.dynamic_friction)
            / (self.config.stiffness * self.config.driver_velocity)
    }

    /// Exact theoretical slip duration in seconds (`0.0` when `mass == 0.0`).
    pub fn theoretical_slip_duration(&self) -> f64 {
        if self.config.mass <= 0.0 {
            return 0.0;
        }
        let omega = float::sqrt(self.config.stiffness / self.config.mass);
        let delta =
            (self.config.static_friction - self.config.dynamic_friction) / self.config.stiffness;
        (PI + 2.0 * float::atan(self.config.driver_velocity / (omega * delta))) / omega
    }

    /// Returns the recorded seismic event catalogue.
    pub fn events(&self) -> &[QuakeEvent] {
        &self.state.events
    }

    fn record_completed_slip(&mut self, onset_time_s: f64, slip_distance: f64) {
        self.state.slip_count += 1;
        self.state.last_slip_distance = slip_distance;
        self.last_restick_time_s = Some(self.state.time_s);

        let slip_pos = slip_distance.max(1e-9);
        let moment = self.config.rigidity_pa * self.config.patch_area_m2 * slip_pos;
        let magnitude = moment_magnitude(moment).unwrap_or(0.0);
        let ev = QuakeEvent {
            id: self.next_event_id,
            time_s: onset_time_s,
            epicentre_km: self.config.epicentre_km,
            seismic_moment_nm: moment,
            magnitude,
            rupture_cells: 1,
            total_slip_m: slip_distance,
        };
        self.next_event_id += 1;
        if self.config.max_catalog_events > 0 {
            if self.state.events.len() >= self.config.max_catalog_events {
                self.state.events.remove(0);
            }
            self.state.events.push(ev);
        }
    }

    fn begin_slip(&mut self) {
        let onset = self.state.time_s;
        if let Some(prev_onset) = self.state.last_slip_onset_s {
            self.state.last_period_s = Some(onset - prev_onset);
        }
        if let Some(prev_restick) = self.last_restick_time_s {
            self.state.last_stick_duration_s = Some(onset - prev_restick);
        }
        self.state.last_slip_onset_s = Some(onset);

        let f0 = self.config.stiffness * (self.state.driver_pos - self.state.block_pos);
        let delta = ((f0 - self.config.dynamic_friction) / self.config.stiffness).max(0.0);

        if self.config.mass <= 0.0 {
            // Quasi-static / instantaneous slip limit: exact jump of 2 * delta.
            let jump = 2.0 * delta;
            self.state.block_pos += jump;
            self.state.block_vel = 0.0;
            self.state.spring_force =
                self.config.stiffness * (self.state.driver_pos - self.state.block_pos);
            self.state.phase = BlockPhase::Stuck;
            self.record_completed_slip(onset, jump);
        } else {
            let omega = float::sqrt(self.config.stiffness / self.config.mass);
            let v = self.config.driver_velocity;
            let duration_s = if delta > 0.0 {
                (PI + 2.0 * float::atan(v / (omega * delta))) / omega
            } else {
                0.0
            };
            self.active_slip = Some(ActiveSlip {
                onset_time_s: onset,
                start_block_pos: self.state.block_pos,
                start_driver_pos: self.state.driver_pos,
                delta,
                driver_vel: v,
                omega,
                duration_s,
                elapsed_s: 0.0,
            });
            self.state.phase = BlockPhase::Slipping;
        }
    }
}

impl Simulation for SingleBlock {
    type State = SingleBlockState;
    type Input = SingleBlockInput;

    fn step(&mut self, dt: Seconds) {
        let total_dt = dt.get();
        if !total_dt.is_finite() || total_dt <= 0.0 {
            return;
        }

        let mut remaining = total_dt;
        // Guard against unbounded loops if parameters are extreme.
        let mut guard = 0u32;

        while remaining > 0.0 && guard < 10_000 {
            guard += 1;

            if let Some(mut slip) = self.active_slip {
                let left = (slip.duration_s - slip.elapsed_s).max(0.0);
                if remaining < left {
                    slip.elapsed_s += remaining;
                    self.state.time_s += remaining;
                    let tau = slip.elapsed_s;
                    let (s, c) = float::sin_cos(slip.omega * tau);
                    let u = slip.delta * (1.0 - c) + slip.driver_vel * (tau - s / slip.omega);
                    let u_dot = slip.omega * slip.delta * s + slip.driver_vel * (1.0 - c);
                    self.state.driver_pos = slip.start_driver_pos + slip.driver_vel * tau;
                    self.state.block_pos = slip.start_block_pos + u;
                    self.state.block_vel = u_dot.max(0.0);
                    self.state.spring_force =
                        self.config.stiffness * (self.state.driver_pos - self.state.block_pos);
                    self.active_slip = Some(slip);
                    remaining = 0.0;
                } else {
                    self.state.time_s += left;
                    remaining -= left;
                    let jump = 2.0 * slip.delta + slip.driver_vel * slip.duration_s;
                    self.state.driver_pos =
                        slip.start_driver_pos + slip.driver_vel * slip.duration_s;
                    self.state.block_pos = slip.start_block_pos + jump;
                    self.state.block_vel = 0.0;
                    self.state.spring_force =
                        self.config.stiffness * (self.state.driver_pos - self.state.block_pos);
                    self.state.phase = BlockPhase::Stuck;
                    self.active_slip = None;
                    self.record_completed_slip(slip.onset_time_s, jump);
                }
            } else {
                // Currently stuck.
                let f_now = self.config.stiffness * (self.state.driver_pos - self.state.block_pos);
                if f_now >= self.config.static_friction {
                    self.begin_slip();
                    continue;
                }

                let v = self.config.driver_velocity;
                if v <= 0.0 {
                    self.state.time_s += remaining;
                    self.state.spring_force = f_now;
                    break;
                }

                let force_needed = self.config.static_friction - f_now;
                let dt_to_slip = force_needed / (self.config.stiffness * v);

                if dt_to_slip > remaining {
                    self.state.driver_pos += v * remaining;
                    self.state.time_s += remaining;
                    self.state.spring_force =
                        self.config.stiffness * (self.state.driver_pos - self.state.block_pos);
                    remaining = 0.0;
                } else {
                    self.state.driver_pos += v * dt_to_slip;
                    self.state.time_s += dt_to_slip;
                    self.state.spring_force = self.config.static_friction;
                    remaining -= dt_to_slip;
                    self.begin_slip();
                }
            }
        }
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            SingleBlockInput::SetDriverVelocity(v) => {
                if v.is_finite() && v >= 0.0 {
                    self.config.driver_velocity = v;
                }
            }
            SingleBlockInput::SetDriverPosition(pos) => {
                if pos.is_finite() {
                    self.state.driver_pos = pos;
                    self.state.spring_force =
                        self.config.stiffness * (self.state.driver_pos - self.state.block_pos);
                }
            }
            SingleBlockInput::PullDriver(delta) => {
                if delta.is_finite() {
                    self.state.driver_pos += delta;
                    self.state.spring_force =
                        self.config.stiffness * (self.state.driver_pos - self.state.block_pos);
                }
            }
            SingleBlockInput::SetFriction {
                static_friction,
                dynamic_friction,
            } => {
                if static_friction.is_finite()
                    && dynamic_friction.is_finite()
                    && dynamic_friction >= 0.0
                    && static_friction > dynamic_friction
                {
                    self.config.static_friction = static_friction;
                    self.config.dynamic_friction = dynamic_friction;
                }
            }
            SingleBlockInput::SetStiffness(k) => {
                if k.is_finite() && k > 0.0 {
                    self.config.stiffness = k;
                    self.state.spring_force =
                        self.config.stiffness * (self.state.driver_pos - self.state.block_pos);
                }
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for SingleBlock {
    type Snapshot = SingleBlockSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        SingleBlockSnapshot {
            inner: self.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.inner.clone();
    }
}
