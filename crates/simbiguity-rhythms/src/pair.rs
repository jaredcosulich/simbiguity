//! Two coupled phase oscillators (the Adler equation): locking, anti-phase
//! opposition, and periodic beating.
//!
//! For two oscillators with natural angular frequencies `ω₁`, `ω₂` (rad/s) and
//! coupling `K` (rad/s):
//!
//! - In-phase (`PairMode::InPhase`): `dθ₁/dt = ω₁ + (K/2)·sin(θ₂ − θ₁)`,
//!   `dθ₂/dt = ω₂ + (K/2)·sin(θ₁ − θ₂)`, so the phase difference `φ = θ₁ − θ₂`
//!   obeys `dφ/dt = Δω − K·sin(φ)` with `Δω = ω₁ − ω₂`.
//! - Anti-phase (`PairMode::AntiPhase`): the coupling sign flips, giving
//!   `dφ/dt = Δω + K·sin(φ)`.
//!
//! When `|K| ≥ |Δω|`, the pair phase-locks at `φ* = asin(Δω / K)` (in-phase)
//! or `φ* = wrap(π + asin(Δω / K))` (anti-phase). When `|K| < |Δω|`, the
//! relative phase drifts continuously with exact beat period
//! `T = 2π / √(Δω² − K²)`.

use core::f64::consts::{PI, TAU};

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;

use crate::error::{check_finite, check_non_negative, RhythmsError};

/// Wraps an angle in radians into `(-π, π]`.
pub fn wrap_signed_pi(angle: f64) -> f64 {
    let mut a = angle - TAU * float::floor((angle + PI) / TAU);
    if a <= -PI {
        a += TAU;
    }
    a
}

/// Wraps an angle in radians into `[0, 2π)`.
pub fn wrap_two_pi(angle: f64) -> f64 {
    let mut a = angle - TAU * float::floor(angle / TAU);
    if a >= TAU {
        a -= TAU;
    }
    if a < 0.0 {
        a += TAU;
    }
    a
}

/// Whether two oscillators attract toward the same phase or toward opposition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairMode {
    /// Attractive coupling (`+K`): locks near `φ = 0` (`φ* = asin(Δω / K)`).
    InPhase,
    /// Repulsive coupling (`−K`): locks near `φ = π` (Huygens's anti-phase clocks).
    AntiPhase,
}

/// Observable state of a two-oscillator [`Pair`].
#[derive(Debug, Clone, PartialEq)]
pub struct PairState {
    /// Elapsed simulation time in seconds.
    pub time: f64,
    /// Unwrapped phase of oscillator 1 in radians.
    pub theta1: f64,
    /// Unwrapped phase of oscillator 2 in radians.
    pub theta2: f64,
    /// Natural angular frequency of oscillator 1 in rad/s.
    pub omega1: f64,
    /// Natural angular frequency of oscillator 2 in rad/s.
    pub omega2: f64,
    /// Non-negative coupling magnitude `K` in rad/s.
    pub coupling: f64,
    /// Coupling sign (in-phase vs anti-phase).
    pub mode: PairMode,
    /// Independent phase-noise strength `σ` in rad / √s.
    pub noise: f64,
}

impl PairState {
    /// Frequency detuning `Δω = ω₁ − ω₂` in rad/s.
    pub fn detuning(&self) -> f64 {
        self.omega1 - self.omega2
    }

    /// Signed effective coupling (`+K` for in-phase, `−K` for anti-phase).
    pub fn signed_coupling(&self) -> f64 {
        match self.mode {
            PairMode::InPhase => self.coupling,
            PairMode::AntiPhase => -self.coupling,
        }
    }

    /// Wrapped phase difference `φ = θ₁ − θ₂` in `(-π, π]`.
    pub fn phase_difference(&self) -> f64 {
        wrap_signed_pi(self.theta1 - self.theta2)
    }

    /// Unwrapped phase difference `θ₁ − θ₂` in radians.
    pub fn unwrapped_phase_difference(&self) -> f64 {
        self.theta1 - self.theta2
    }

    /// Whether the deterministic Adler locking condition `K ≥ |Δω|` holds.
    pub fn is_locked(&self) -> bool {
        self.coupling >= float::abs(self.detuning()) && self.coupling > 0.0
    }

    /// Stable locked phase difference `φ*` in `(-π, π]`, or `None` when beating
    /// (`K < |Δω|`) or uncoupled (`K == 0`).
    pub fn locked_phase(&self) -> Option<f64> {
        let dw = self.detuning();
        if self.coupling <= 0.0 || self.coupling < float::abs(dw) {
            return None;
        }
        let ratio = (dw / self.coupling).clamp(-1.0, 1.0);
        let alpha = float::asin(ratio);
        match self.mode {
            PairMode::InPhase => Some(alpha),
            PairMode::AntiPhase => Some(wrap_signed_pi(PI + alpha)),
        }
    }

    /// Exact deterministic beat period `T = 2π / √(Δω² − K²)` in seconds when
    /// `|Δω| > K`, or `None` when locked.
    pub fn beat_period(&self) -> Option<f64> {
        let dw = self.detuning();
        let disc = dw * dw - self.coupling * self.coupling;
        if disc <= 0.0 {
            None
        } else {
            Some(TAU / float::sqrt(disc))
        }
    }
}

/// Control inputs applied to a [`Pair`] between steps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PairInput {
    /// Sets the coupling strength `K ≥ 0` (rad/s); negative or non-finite values are ignored.
    SetCoupling(f64),
    /// Switches between [`PairMode::InPhase`] and [`PairMode::AntiPhase`].
    SetMode(PairMode),
    /// Sets both natural angular frequencies `(ω₁, ω₂)` in rad/s.
    SetFrequencies {
        /// Natural angular frequency of oscillator 1 (rad/s).
        omega1: f64,
        /// Natural angular frequency of oscillator 2 (rad/s).
        omega2: f64,
    },
    /// Sets the independent phase-noise strength `σ ≥ 0` (rad / √s).
    SetNoise(f64),
}

/// Two coupled phase oscillators integrated by fixed-step RK4 with optional
/// Euler–Maruyama phase noise.
#[derive(Debug, Clone, PartialEq)]
pub struct Pair {
    state: PairState,
    rng: Rng,
}

impl Pair {
    /// Creates an in-phase coupled pair starting at phases `(0, 0)` with zero noise.
    ///
    /// `coupling` must be finite and non-negative (use [`Pair::with_mode`] for
    /// anti-phase coupling).
    pub fn new(omega1: f64, omega2: f64, coupling: f64) -> Result<Self, RhythmsError> {
        Self::with_mode(omega1, omega2, coupling, PairMode::InPhase, 0.0, 0.0, 1)
    }

    /// Creates a coupled pair with explicit coupling mode, initial phases, and
    /// RNG seed for optional phase noise.
    pub fn with_mode(
        omega1: f64,
        omega2: f64,
        coupling: f64,
        mode: PairMode,
        theta1: f64,
        theta2: f64,
        seed: u64,
    ) -> Result<Self, RhythmsError> {
        check_finite("omega1", omega1)?;
        check_finite("omega2", omega2)?;
        check_non_negative("coupling", coupling)?;
        check_finite("theta1", theta1)?;
        check_finite("theta2", theta2)?;
        Ok(Self {
            state: PairState {
                time: 0.0,
                theta1,
                theta2,
                omega1,
                omega2,
                coupling,
                mode,
                noise: 0.0,
            },
            rng: Rng::new(seed),
        })
    }

    /// Sets the phase-noise strength `σ ≥ 0` (rad / √s).
    pub fn with_noise(mut self, noise: f64) -> Result<Self, RhythmsError> {
        check_non_negative("noise", noise)?;
        self.state.noise = noise;
        Ok(self)
    }

    /// Advances the pair by a validated positive time step `dt` (seconds).
    pub fn try_step(&mut self, dt: Seconds) -> Result<(), RhythmsError> {
        let h = dt.get();
        if !h.is_finite() || h <= 0.0 {
            return Err(RhythmsError::NonPositiveStep(h));
        }
        self.step_unchecked(h);
        Ok(())
    }

    fn rhs(&self, t1: f64, t2: f64) -> (f64, f64) {
        let half_k = 0.5 * self.state.signed_coupling();
        let s = float::sin(t2 - t1);
        (
            self.state.omega1 + half_k * s,
            self.state.omega2 - half_k * s,
        )
    }

    fn step_unchecked(&mut self, h: f64) {
        let (y1, y2) = (self.state.theta1, self.state.theta2);
        let (k1_1, k1_2) = self.rhs(y1, y2);
        let (k2_1, k2_2) = self.rhs(y1 + 0.5 * h * k1_1, y2 + 0.5 * h * k1_2);
        let (k3_1, k3_2) = self.rhs(y1 + 0.5 * h * k2_1, y2 + 0.5 * h * k2_2);
        let (k4_1, k4_2) = self.rhs(y1 + h * k3_1, y2 + h * k3_2);

        let mut next1 = y1 + (h / 6.0) * (k1_1 + 2.0 * k2_1 + 2.0 * k3_1 + k4_1);
        let mut next2 = y2 + (h / 6.0) * (k1_2 + 2.0 * k2_2 + 2.0 * k3_2 + k4_2);

        if self.state.noise > 0.0 {
            let scale = self.state.noise * float::sqrt(h);
            next1 += scale * self.rng.normal();
            next2 += scale * self.rng.normal();
        }

        self.state.theta1 = next1;
        self.state.theta2 = next2;
        self.state.time += h;
    }
}

impl Simulation for Pair {
    type State = PairState;
    type Input = PairInput;

    fn step(&mut self, dt: Seconds) {
        let h = dt.get();
        if h.is_finite() && h > 0.0 {
            self.step_unchecked(h);
        }
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            PairInput::SetCoupling(k) if k.is_finite() && k >= 0.0 => {
                self.state.coupling = k;
            }
            PairInput::SetMode(mode) => {
                self.state.mode = mode;
            }
            PairInput::SetFrequencies { omega1, omega2 }
                if omega1.is_finite() && omega2.is_finite() =>
            {
                self.state.omega1 = omega1;
                self.state.omega2 = omega2;
            }
            PairInput::SetNoise(sigma) if sigma.is_finite() && sigma >= 0.0 => {
                self.state.noise = sigma;
            }
            _ => {}
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for Pair {
    type Snapshot = Pair;

    fn snapshot(&self) -> Self::Snapshot {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Angle-wrapping helpers keep phases within `(-pi, pi]` and `[0, 2*pi)`,
    /// and `Pair` applies runtime coupling/mode/frequency updates and restores
    /// snapshots cleanly.
    #[test]
    fn angle_wrapping_and_pair_inputs_and_snapshot() {
        assert!((wrap_signed_pi(3.0 * PI) - PI).abs() < 1e-12);
        assert!((wrap_signed_pi(-PI) - PI).abs() < 1e-12);
        assert!(wrap_two_pi(-0.5) >= 0.0 && wrap_two_pi(-0.5) < TAU);
        assert_eq!(wrap_two_pi(TAU), 0.0);

        assert!(Pair::new(1.0, 1.0, -0.5).is_err());
        let mut p = Pair::new(3.0, 3.0, 0.0).unwrap();
        assert_eq!(p.state().locked_phase(), None);
        assert_eq!(p.state().beat_period(), None);
        assert!(p.try_step(Seconds(-0.01)).is_err());

        p.apply(PairInput::SetCoupling(1.2));
        p.apply(PairInput::SetMode(PairMode::AntiPhase));
        p.apply(PairInput::SetFrequencies {
            omega1: 3.1,
            omega2: 2.9,
        });
        p.apply(PairInput::SetNoise(0.05));
        p.apply(PairInput::SetCoupling(-1.0));
        assert_eq!(p.state().coupling, 1.2);
        assert_eq!(p.state().mode, PairMode::AntiPhase);
        assert!((p.state().detuning() - 0.2).abs() < 1e-12);
        assert!((p.state().signed_coupling() + 1.2).abs() < 1e-12);

        let snap = p.snapshot();
        p.try_step(Seconds(0.05)).unwrap();
        assert!(p.state().time > 0.0);
        p.restore(&snap);
        assert_eq!(p.state().time, 0.0);
    }
}
