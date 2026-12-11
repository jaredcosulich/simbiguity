//! Kuramoto coupled phase oscillator network.
//!
//! Models `N` phase oscillators evolving as
//! `dθᵢ/dt = ωᵢ + (1/N) Σⱼ Kᵢⱼ sin(θⱼ − θᵢ) + σ ξᵢ(t)`.
//!
//! For all-to-all uniform coupling `Kᵢⱼ = K`, the interaction collapses to
//! `K r sin(ψ − θᵢ)` via the complex order parameter
//! `r · e^{iψ} = (1/N) Σⱼ e^{iθⱼ}`, running in `O(N)` per RK4 stage.
//!
//! Reference: Strogatz (2000), *From Kuramoto to Crawford: exploring the onset
//! of synchronization in populations of coupled oscillators*, Physica D
//! 143(1–4):1–20.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::{PI, TAU};

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;

use crate::error::{check_finite, check_non_negative, check_positive, RhythmsError};
use crate::pair::wrap_two_pi;

/// Complex Kuramoto order parameter `r · e^{iψ} = (1/N) Σⱼ e^{iθⱼ}`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct OrderParameter {
    /// Phase coherence `r ∈ [0, 1]` (`0` = incoherent, `1` = perfectly in step).
    pub r: f64,
    /// Mean phase angle `ψ ∈ [-π, π]` in radians.
    pub psi: f64,
}

impl OrderParameter {
    /// Computes the order parameter of a slice of oscillator phases (radians).
    pub fn from_phases(phases: &[f64]) -> Self {
        if phases.is_empty() {
            return Self::default();
        }
        let mut sum_cos = 0.0;
        let mut sum_sin = 0.0;
        for &theta in phases {
            let (s, c) = float::sin_cos(theta);
            sum_sin += s;
            sum_cos += c;
        }
        let inv_n = 1.0 / (phases.len() as f64);
        let re = sum_cos * inv_n;
        let im = sum_sin * inv_n;
        Self {
            r: float::sqrt(re * re + im * im),
            psi: float::atan2(im, re),
        }
    }
}

/// How oscillators in a [`PhaseNetwork`] are coupled to one another.
#[derive(Debug, Clone, PartialEq)]
pub enum Coupling {
    /// Uniform all-to-all coupling `K` (rad/s), evaluated in `O(N)` via the mean field.
    AllToAll(f64),
    /// Dense `N × N` row-major coupling matrix `K[i * N + j]` (rad/s), scaled by `1/N`.
    Matrix(Vec<f64>),
}

/// Natural-frequency distribution for a Kuramoto population, with a closed-form
/// critical coupling `K_c` in the large-`N` limit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FrequencyDistribution {
    /// Cauchy / Lorentzian distribution `g(ω) = (γ/π) / ((ω − center)² + γ²)`.
    ///
    /// Critical coupling: `K_c = 2γ`, with exact steady-state order parameter
    /// `r = √(1 − K_c / K)` for `K ≥ K_c`.
    Lorentzian {
        /// Median angular frequency `ω₀` (rad/s).
        center: f64,
        /// Half-width at half-maximum `γ > 0` (rad/s).
        gamma: f64,
    },
    /// Gaussian distribution `N(mean, std_dev²)`.
    ///
    /// Critical coupling: `K_c = √(8/π) · std_dev`.
    Gaussian {
        /// Mean angular frequency `ω₀` (rad/s).
        mean: f64,
        /// Standard deviation `σ > 0` (rad/s).
        std_dev: f64,
    },
}

impl FrequencyDistribution {
    /// Validates distribution parameters.
    pub fn validate(&self) -> Result<(), RhythmsError> {
        match *self {
            FrequencyDistribution::Lorentzian { center, gamma } => {
                check_finite("center", center)?;
                check_positive("gamma", gamma)?;
            }
            FrequencyDistribution::Gaussian { mean, std_dev } => {
                check_finite("mean", mean)?;
                check_positive("std_dev", std_dev)?;
            }
        }
        Ok(())
    }

    /// Analytical critical coupling `K_c` (rad/s) for the onset of synchrony
    /// in the thermodynamic limit (`N → ∞`, zero noise).
    pub fn critical_coupling(&self) -> f64 {
        match *self {
            FrequencyDistribution::Lorentzian { gamma, .. } => 2.0 * gamma,
            FrequencyDistribution::Gaussian { std_dev, .. } => float::sqrt(8.0 / PI) * std_dev,
        }
    }

    /// Exact Lorentzian asymptotic order parameter `√(1 − K_c / K)` for
    /// `K > K_c`, or `0.0` below threshold (returns `None` for Gaussian).
    pub fn theoretical_order(&self, coupling: f64) -> Option<f64> {
        match *self {
            FrequencyDistribution::Lorentzian { .. } => {
                let kc = self.critical_coupling();
                if coupling <= kc {
                    Some(0.0)
                } else {
                    Some(float::sqrt(1.0 - kc / coupling))
                }
            }
            FrequencyDistribution::Gaussian { .. } => None,
        }
    }

    /// Draws `n` natural frequencies using the seeded `rng`.
    ///
    /// For Lorentzian draws, uniform quantiles are kept strictly inside
    /// `(1e-6, 1 - 1e-6)` so no single sample overflows floating-point range
    /// while preserving the exact Cauchy tails across finite ensembles.
    pub fn sample(&self, n: usize, rng: &mut Rng) -> Result<Vec<f64>, RhythmsError> {
        self.validate()?;
        let mut out = Vec::with_capacity(n);
        match *self {
            FrequencyDistribution::Lorentzian { center, gamma } => {
                for _ in 0..n {
                    let u = rng.next_f64().clamp(1e-6, 1.0 - 1e-6);
                    out.push(center + gamma * float::tan(PI * (u - 0.5)));
                }
            }
            FrequencyDistribution::Gaussian { mean, std_dev } => {
                for _ in 0..n {
                    out.push(rng.normal_with(mean, std_dev));
                }
            }
        }
        Ok(out)
    }
}

/// Observable state of a [`PhaseNetwork`].
#[derive(Debug, Clone, PartialEq)]
pub struct PhaseNetworkState {
    /// Elapsed simulation time in seconds.
    pub time: f64,
    /// Current phases `θᵢ ∈ [0, 2π)` in radians.
    pub phases: Vec<f64>,
    /// Natural angular frequencies `ωᵢ` in rad/s.
    pub frequencies: Vec<f64>,
    /// Current global order parameter `(r, ψ)`.
    pub order: OrderParameter,
    /// Active coupling topology and strength.
    pub coupling: Coupling,
    /// Independent phase-noise strength `σ` in rad / √s.
    pub noise: f64,
}

/// Control inputs applied to a [`PhaseNetwork`] between steps.
#[derive(Debug, Clone, PartialEq)]
pub enum PhaseNetworkInput {
    /// Replaces the coupling with uniform all-to-all strength `K` (rad/s).
    SetUniformCoupling(f64),
    /// Replaces the coupling topology (ignored if a matrix has wrong length or non-finite values).
    SetCoupling(Coupling),
    /// Sets the independent phase-noise strength `σ ≥ 0` (rad / √s).
    SetNoise(f64),
    /// Shifts one oscillator's phase by `delta` radians.
    NudgePhase {
        /// Oscillator index.
        index: usize,
        /// Phase increment in radians.
        delta: f64,
    },
}

/// A population of coupled Kuramoto phase oscillators integrated by RK4 with
/// optional Euler–Maruyama noise from a seeded [`Rng`].
#[derive(Debug, Clone, PartialEq)]
pub struct PhaseNetwork {
    state: PhaseNetworkState,
    rng: Rng,
    // Reusable RK4 scratch buffers so `step` never allocates.
    k1: Vec<f64>,
    k2: Vec<f64>,
    k3: Vec<f64>,
    k4: Vec<f64>,
    tmp: Vec<f64>,
}

impl PhaseNetwork {
    /// Builds a network of `n` oscillators with natural frequencies drawn from
    /// `distribution`, uniform random initial phases in `[0, 2π)`, and uniform
    /// all-to-all `coupling`.
    pub fn from_distribution(
        n: usize,
        distribution: FrequencyDistribution,
        coupling: f64,
        seed: u64,
    ) -> Result<Self, RhythmsError> {
        if n == 0 {
            return Err(RhythmsError::EmptyNetwork);
        }
        check_finite("coupling", coupling)?;
        let mut rng = Rng::new(seed);
        let frequencies = distribution.sample(n, &mut rng)?;
        let mut phases = Vec::with_capacity(n);
        for _ in 0..n {
            phases.push(rng.next_f64() * TAU);
        }
        Self::from_parts(phases, frequencies, Coupling::AllToAll(coupling), 0.0, rng)
    }

    /// Builds a network from explicit initial phases, natural frequencies,
    /// coupling specification, and RNG seed.
    pub fn new(
        phases: Vec<f64>,
        frequencies: Vec<f64>,
        coupling: Coupling,
        seed: u64,
    ) -> Result<Self, RhythmsError> {
        Self::from_parts(phases, frequencies, coupling, 0.0, Rng::new(seed))
    }

    fn from_parts(
        mut phases: Vec<f64>,
        frequencies: Vec<f64>,
        coupling: Coupling,
        noise: f64,
        rng: Rng,
    ) -> Result<Self, RhythmsError> {
        let n = phases.len();
        if n == 0 {
            return Err(RhythmsError::EmptyNetwork);
        }
        if frequencies.len() != n {
            return Err(RhythmsError::MatrixDimensionMismatch {
                expected: n,
                got: frequencies.len(),
            });
        }
        for &p in &phases {
            check_finite("phase", p)?;
        }
        for &w in &frequencies {
            check_finite("frequency", w)?;
        }
        validate_coupling(&coupling, n)?;
        check_non_negative("noise", noise)?;
        for p in &mut phases {
            *p = wrap_two_pi(*p);
        }
        let order = OrderParameter::from_phases(&phases);
        Ok(Self {
            state: PhaseNetworkState {
                time: 0.0,
                phases,
                frequencies,
                order,
                coupling,
                noise,
            },
            rng,
            k1: vec![0.0; n],
            k2: vec![0.0; n],
            k3: vec![0.0; n],
            k4: vec![0.0; n],
            tmp: vec![0.0; n],
        })
    }

    /// Sets the phase-noise strength `σ ≥ 0` (rad / √s).
    pub fn with_noise(mut self, noise: f64) -> Result<Self, RhythmsError> {
        check_non_negative("noise", noise)?;
        self.state.noise = noise;
        Ok(self)
    }

    /// Number of oscillators in the network.
    pub fn len(&self) -> usize {
        self.state.phases.len()
    }

    /// Always `false` for a constructed network.
    pub fn is_empty(&self) -> bool {
        self.state.phases.is_empty()
    }

    /// Advances the network by a validated positive step `dt` (seconds).
    pub fn try_step(&mut self, dt: Seconds) -> Result<(), RhythmsError> {
        let h = dt.get();
        if !h.is_finite() || h <= 0.0 {
            return Err(RhythmsError::NonPositiveStep(h));
        }
        self.step_unchecked(h);
        Ok(())
    }

    /// Sets one oscillator's natural frequency, checking bounds and finiteness.
    pub fn set_frequency(&mut self, index: usize, omega: f64) -> Result<(), RhythmsError> {
        let len = self.state.frequencies.len();
        if index >= len {
            return Err(RhythmsError::IndexOutOfRange { index, len });
        }
        check_finite("omega", omega)?;
        self.state.frequencies[index] = omega;
        Ok(())
    }

    fn eval_rhs(phases: &[f64], frequencies: &[f64], coupling: &Coupling, out: &mut [f64]) {
        let n = phases.len();
        match coupling {
            Coupling::AllToAll(k) => {
                let order = OrderParameter::from_phases(phases);
                let kr = k * order.r;
                for i in 0..n {
                    out[i] = frequencies[i] + kr * float::sin(order.psi - phases[i]);
                }
            }
            Coupling::Matrix(weights) => {
                let inv_n = 1.0 / (n as f64);
                for i in 0..n {
                    let row = &weights[i * n..(i + 1) * n];
                    let ti = phases[i];
                    let mut acc = 0.0;
                    for (j, &w_ij) in row.iter().enumerate() {
                        if w_ij != 0.0 {
                            acc += w_ij * float::sin(phases[j] - ti);
                        }
                    }
                    out[i] = frequencies[i] + acc * inv_n;
                }
            }
        }
    }

    fn step_unchecked(&mut self, h: f64) {
        let n = self.state.phases.len();
        let half_h = 0.5 * h;

        Self::eval_rhs(
            &self.state.phases,
            &self.state.frequencies,
            &self.state.coupling,
            &mut self.k1,
        );
        for i in 0..n {
            self.tmp[i] = self.state.phases[i] + half_h * self.k1[i];
        }
        Self::eval_rhs(
            &self.tmp,
            &self.state.frequencies,
            &self.state.coupling,
            &mut self.k2,
        );
        for i in 0..n {
            self.tmp[i] = self.state.phases[i] + half_h * self.k2[i];
        }
        Self::eval_rhs(
            &self.tmp,
            &self.state.frequencies,
            &self.state.coupling,
            &mut self.k3,
        );
        for i in 0..n {
            self.tmp[i] = self.state.phases[i] + h * self.k3[i];
        }
        Self::eval_rhs(
            &self.tmp,
            &self.state.frequencies,
            &self.state.coupling,
            &mut self.k4,
        );

        let h6 = h / 6.0;
        let noise_scale = if self.state.noise > 0.0 {
            self.state.noise * float::sqrt(h)
        } else {
            0.0
        };
        for i in 0..n {
            let mut next = self.state.phases[i]
                + h6 * (self.k1[i] + 2.0 * self.k2[i] + 2.0 * self.k3[i] + self.k4[i]);
            if noise_scale > 0.0 {
                next += noise_scale * self.rng.normal();
            }
            self.state.phases[i] = wrap_two_pi(next);
        }
        self.state.time += h;
        self.state.order = OrderParameter::from_phases(&self.state.phases);
    }
}

fn validate_coupling(coupling: &Coupling, n: usize) -> Result<(), RhythmsError> {
    match coupling {
        Coupling::AllToAll(k) => {
            check_finite("coupling", *k)?;
        }
        Coupling::Matrix(weights) => {
            let expected = n.saturating_mul(n);
            if weights.len() != expected {
                return Err(RhythmsError::MatrixDimensionMismatch {
                    expected,
                    got: weights.len(),
                });
            }
            for &w in weights {
                check_finite("coupling_matrix", w)?;
            }
        }
    }
    Ok(())
}

impl Simulation for PhaseNetwork {
    type State = PhaseNetworkState;
    type Input = PhaseNetworkInput;

    fn step(&mut self, dt: Seconds) {
        let h = dt.get();
        if h.is_finite() && h > 0.0 {
            self.step_unchecked(h);
        }
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            PhaseNetworkInput::SetUniformCoupling(k) if k.is_finite() => {
                self.state.coupling = Coupling::AllToAll(k);
            }
            PhaseNetworkInput::SetCoupling(c)
                if validate_coupling(&c, self.state.phases.len()).is_ok() =>
            {
                self.state.coupling = c;
            }
            PhaseNetworkInput::SetNoise(sigma) if sigma.is_finite() && sigma >= 0.0 => {
                self.state.noise = sigma;
            }
            PhaseNetworkInput::NudgePhase { index, delta }
                if index < self.state.phases.len() && delta.is_finite() =>
            {
                self.state.phases[index] = wrap_two_pi(self.state.phases[index] + delta);
                self.state.order = OrderParameter::from_phases(&self.state.phases);
            }
            _ => {}
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for PhaseNetwork {
    type Snapshot = PhaseNetwork;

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

    /// The Kuramoto order parameter returns `r = 1` for identical phases,
    /// validates frequency distributions, and matches the Gaussian and
    /// Lorentzian critical coupling formulas.
    #[test]
    fn order_parameter_and_distributions_validate_and_compute_kc() {
        assert_eq!(OrderParameter::from_phases(&[]), OrderParameter::default());
        let coherent = OrderParameter::from_phases(&[0.5, 0.5, 0.5]);
        assert!((coherent.r - 1.0).abs() < 1e-12);
        assert!((coherent.psi - 0.5).abs() < 1e-12);

        let gauss = FrequencyDistribution::Gaussian {
            mean: 1.0,
            std_dev: 0.5,
        };
        assert!((gauss.critical_coupling() - float::sqrt(8.0 / PI) * 0.5).abs() < 1e-12);
        assert_eq!(gauss.theoretical_order(2.0), None);
        let mut rng = Rng::new(11);
        assert_eq!(gauss.sample(8, &mut rng).unwrap().len(), 8);

        let bad_lorentz = FrequencyDistribution::Lorentzian {
            center: 0.0,
            gamma: 0.0,
        };
        assert!(bad_lorentz.validate().is_err());
        let bad_gauss = FrequencyDistribution::Gaussian {
            mean: f64::NAN,
            std_dev: 1.0,
        };
        assert!(bad_gauss.validate().is_err());

        let lorentz = FrequencyDistribution::Lorentzian {
            center: 0.0,
            gamma: 0.5,
        };
        assert_eq!(lorentz.theoretical_order(0.5), Some(0.0));
    }

    /// `PhaseNetwork` enforces matrix-coupling dimensions, increases order
    /// under strong coupling, handles runtime control inputs, and restores
    /// snapshots cleanly.
    #[test]
    fn matrix_coupling_inputs_validation_and_snapshot() {
        assert!(PhaseNetwork::from_distribution(
            0,
            FrequencyDistribution::Lorentzian {
                center: 1.0,
                gamma: 0.5,
            },
            1.0,
            1,
        )
        .is_err());
        assert!(PhaseNetwork::new(vec![], vec![], Coupling::AllToAll(1.0), 1).is_err());
        assert!(PhaseNetwork::new(vec![0.0], vec![1.0, 2.0], Coupling::AllToAll(1.0), 1).is_err());
        assert!(PhaseNetwork::new(
            vec![0.0, 1.0],
            vec![1.0, 1.0],
            Coupling::Matrix(vec![1.0, 2.0]),
            1,
        )
        .is_err());

        let mut net = PhaseNetwork::new(
            vec![0.0, 1.2, 2.4],
            vec![1.0, 1.0, 1.0],
            Coupling::Matrix(vec![0.0, 4.0, 4.0, 4.0, 0.0, 4.0, 4.0, 4.0, 0.0]),
            5,
        )
        .unwrap();
        assert_eq!(net.len(), 3);
        assert!(!net.is_empty());
        assert!(net.try_step(Seconds(0.0)).is_err());
        assert!(net.set_frequency(9, 1.0).is_err());
        net.set_frequency(0, 1.1).unwrap();

        let snap = net.snapshot();
        for _ in 0..50 {
            net.try_step(Seconds(0.02)).unwrap();
        }
        assert!(net.state().order.r > snap.state().order.r);

        net.apply(PhaseNetworkInput::SetUniformCoupling(2.0));
        net.apply(PhaseNetworkInput::SetCoupling(Coupling::AllToAll(1.5)));
        net.apply(PhaseNetworkInput::SetCoupling(Coupling::Matrix(vec![0.0])));
        net.apply(PhaseNetworkInput::SetNoise(0.2));
        net.apply(PhaseNetworkInput::NudgePhase {
            index: 0,
            delta: 0.5,
        });
        net.step(Seconds(0.0));
        net.step(Seconds(0.02));
        net.restore(&snap);
        assert_eq!(net.state().time, 0.0);
    }
}
