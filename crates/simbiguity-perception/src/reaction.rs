//! Reaction times: ex-Gaussian distributions, Donders's subtraction method
//! and Hick–Hyman's law.
//!
//! Human reaction-time distributions are right-skewed and well-described by
//! the **ex-Gaussian** distribution — the sum of a Gaussian component
//! `N(μ, σ²)` and an independent exponential tail `Exp(1/τ)` (mean `μ + τ`,
//! variance `σ² + τ²`).
//!
//! Franciscus Donders (1868) isolated mental-stage duration by subtracting
//! simple reaction time from choice reaction time. W. E. Hick (1952) and
//! Ray Hyman (1953) showed that choice reaction time grows linearly with the
//! information content in bits: `RT = a + b · log₂(n + 1)` for `n` equally
//! likely choices (or `a + b · H` for entropy `H`).

use alloc::vec::Vec;
use core::f64::consts::{FRAC_1_SQRT_2, FRAC_2_SQRT_PI, LN_2};
use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;

use crate::detection::normal_cdf;
use crate::error::{check_finite, check_non_negative, check_positive, PerceptionError};

const SQRT_PI: f64 = 1.772_453_850_905_516;

/// Scaled complementary error function `erfcx(u) = exp(u²) · erfc(u)` for
/// `u >= 0`, bounded in `(0, 1]` and immune to `exp(u²) * erfc(u)` overflow.
fn erfcx_nonneg(u: f64) -> f64 {
    if u == 0.0 {
        return 1.0;
    }
    if u <= 3.0 {
        let u2 = u * u;
        let two_u2 = 2.0 * u2;
        let mut term = u;
        let mut sum = term;
        let mut k = 1u32;
        while k < 80 {
            term *= two_u2 / (2 * k + 1) as f64;
            sum += term;
            if term <= sum * 1e-16 {
                break;
            }
            k += 1;
        }
        let erfc_u = (1.0 - FRAC_2_SQRT_PI * float::exp(-u2) * sum).max(0.0);
        float::exp(u2) * erfc_u
    } else {
        let mut cf = 0.0;
        let mut k = 48u32;
        while k >= 1 {
            cf = (0.5 * k as f64) / (u + cf);
            k -= 1;
        }
        1.0 / (SQRT_PI * (u + cf))
    }
}

/// An ex-Gaussian reaction-time distribution `T = G + E` where `G ~ N(μ, σ²)`
/// and `E ~ Exp(1/τ)` (all times in seconds).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExGaussian {
    /// Mean `μ` of the Gaussian component, in seconds.
    pub mu: f64,
    /// Standard deviation `σ > 0` of the Gaussian component, in seconds.
    pub sigma: f64,
    /// Mean `τ > 0` of the exponential tail component, in seconds.
    pub tau: f64,
}

impl ExGaussian {
    /// Creates a validated ex-Gaussian distribution (`sigma > 0`, `tau > 0`).
    pub fn try_new(mu: f64, sigma: f64, tau: f64) -> Result<Self, PerceptionError> {
        Ok(Self {
            mu: check_finite("mu", mu)?,
            sigma: check_positive("sigma", sigma)?,
            tau: check_positive("tau", tau)?,
        })
    }

    /// Theoretical mean `μ + τ` in seconds.
    pub fn mean(self) -> f64 {
        self.mu + self.tau
    }

    /// Theoretical variance `σ² + τ²` in seconds².
    pub fn variance(self) -> f64 {
        self.sigma * self.sigma + self.tau * self.tau
    }

    /// Theoretical standard deviation `√(σ² + τ²)` in seconds.
    pub fn std_dev(self) -> f64 {
        float::sqrt(self.variance())
    }

    /// Theoretical skewness `2 · (τ / √(σ² + τ²))³`.
    pub fn skewness(self) -> f64 {
        let r = self.tau / self.std_dev();
        2.0 * r * r * r
    }

    /// Evaluates the exact probability density `f(t)` in `s⁻¹`.
    ///
    /// Uses the overflow-free `erfcx` identity on the left tail so extreme
    /// values of `t` never produce `∞ · 0 = NaN`.
    pub fn pdf(self, t: f64) -> f64 {
        if !t.is_finite() {
            return 0.0;
        }
        let inv_tau = 1.0 / self.tau;
        let z_gauss = (t - self.mu) / self.sigma;
        let z = z_gauss - self.sigma * inv_tau;
        if z < 0.0 {
            let u = (-z) * FRAC_1_SQRT_2;
            0.5 * inv_tau * float::exp(-0.5 * z_gauss * z_gauss) * erfcx_nonneg(u)
        } else {
            let exponent =
                (self.mu - t) * inv_tau + 0.5 * (self.sigma * inv_tau) * (self.sigma * inv_tau);
            inv_tau * float::exp(exponent) * normal_cdf(z)
        }
    }

    /// Draws one deterministic reaction time in seconds using `rng`.
    pub fn sample(self, rng: &mut Rng) -> f64 {
        let g = rng.normal_with(self.mu, self.sigma);
        // 1 - [0, 1) = (0, 1], so ln never sees zero.
        let e = -self.tau * float::ln(1.0 - rng.next_f64());
        g + e
    }
}

/// Summary of a Donders subtraction comparing simple and choice reaction times.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DondersEstimate {
    /// Sample mean of simple reaction times, in seconds.
    pub simple_mean_s: f64,
    /// Sample mean of choice reaction times, in seconds.
    pub choice_mean_s: f64,
    /// Estimated decision / discrimination time `choice_mean_s - simple_mean_s`, in seconds.
    pub decision_time_s: f64,
    /// Standard error of `decision_time_s` (`√(s₁²/n₁ + s₂²/n₂)`), in seconds.
    pub std_error_s: f64,
}

fn mean_and_var(samples: &[f64]) -> Result<(f64, f64), PerceptionError> {
    if samples.is_empty() {
        return Err(PerceptionError::EmptySample);
    }
    let mut sum = 0.0;
    for &x in samples {
        check_finite("reaction_time_s", x)?;
        sum += x;
    }
    let n = samples.len() as f64;
    let mean = sum / n;
    if samples.len() == 1 {
        return Ok((mean, 0.0));
    }
    let mut sq = 0.0;
    for &x in samples {
        let d = x - mean;
        sq += d * d;
    }
    Ok((mean, sq / (n - 1.0)))
}

/// Donders's (1868) subtraction method: estimates the extra cognitive stage
/// time as `mean(choice_rt_s) - mean(simple_rt_s)` along with its standard error.
pub fn donders_subtraction(
    simple_rt_s: &[f64],
    choice_rt_s: &[f64],
) -> Result<DondersEstimate, PerceptionError> {
    let (s_mean, s_var) = mean_and_var(simple_rt_s)?;
    let (c_mean, c_var) = mean_and_var(choice_rt_s)?;
    let se = float::sqrt(s_var / simple_rt_s.len() as f64 + c_var / choice_rt_s.len() as f64);
    Ok(DondersEstimate {
        simple_mean_s: s_mean,
        choice_mean_s: c_mean,
        decision_time_s: c_mean - s_mean,
        std_error_s: se,
    })
}

/// Hick's law (1952) for `choices` equally likely alternatives:
/// `RT = intercept_s + slope_s_per_bit · log₂(choices + 1)`.
pub fn hick_rt(
    intercept_s: f64,
    slope_s_per_bit: f64,
    choices: usize,
) -> Result<f64, PerceptionError> {
    let a = check_non_negative("intercept_s", intercept_s)?;
    let b = check_non_negative("slope_s_per_bit", slope_s_per_bit)?;
    if choices == 0 {
        return Err(PerceptionError::InvalidChoiceCount(0));
    }
    let bits = float::ln((choices + 1) as f64) / LN_2;
    Ok(a + b * bits)
}

/// Hick–Hyman law (1953) for unequal alternative probabilities:
/// `RT = intercept_s + slope_s_per_bit · H`, where `H = -Σ p_i · log₂(p_i)`.
///
/// Probabilities must be positive and sum to `1` (within `1e-6`).
pub fn hick_hyman_rt(
    intercept_s: f64,
    slope_s_per_bit: f64,
    probabilities: &[f64],
) -> Result<f64, PerceptionError> {
    let a = check_non_negative("intercept_s", intercept_s)?;
    let b = check_non_negative("slope_s_per_bit", slope_s_per_bit)?;
    if probabilities.is_empty() {
        return Err(PerceptionError::InvalidChoiceCount(0));
    }
    let mut sum_p = 0.0;
    let mut entropy = 0.0;
    for &p in probabilities {
        let p = check_positive("probability", p)?;
        if p > 1.0 {
            return Err(PerceptionError::RateOutOfRange {
                name: "probability",
                value: p,
            });
        }
        sum_p += p;
        entropy -= p * (float::ln(p) / LN_2);
    }
    if float::abs(sum_p - 1.0) > 1e-6 {
        return Err(PerceptionError::RateOutOfRange {
            name: "sum(probabilities)",
            value: sum_p,
        });
    }
    Ok(a + b * entropy)
}

/// Observable state of a [`ReactionSim`].
#[derive(Debug, Clone, PartialEq)]
pub struct ReactionState {
    /// Active ex-Gaussian distribution being sampled.
    pub distribution: ExGaussian,
    /// All reaction times sampled so far, in seconds.
    pub samples_s: Vec<f64>,
    /// Most recent sampled reaction time in seconds, if any.
    pub last_rt_s: Option<f64>,
}

impl ReactionState {
    /// Sample mean of collected reaction times in seconds, or `None` if empty.
    pub fn sample_mean_s(&self) -> Option<f64> {
        if self.samples_s.is_empty() {
            return None;
        }
        let sum: f64 = self.samples_s.iter().copied().sum();
        Some(sum / self.samples_s.len() as f64)
    }
}

/// Inputs accepted by [`ReactionSim`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ReactionInput {
    /// Switch to a new ex-Gaussian distribution for subsequent trials.
    SetDistribution(ExGaussian),
    /// Clear previously collected samples (preserving RNG state).
    ClearSamples,
}

/// A seeded reaction-time trial sampler implementing [`Simulation`] and [`Snapshot`].
///
/// Each [`Simulation::step`] draws one trial from the active [`ExGaussian`]
/// distribution.
#[derive(Debug, Clone, PartialEq)]
pub struct ReactionSim {
    state: ReactionState,
    rng: Rng,
}

impl ReactionSim {
    /// Creates a new seeded reaction-time simulation.
    pub fn new(distribution: ExGaussian, seed: u64) -> Self {
        Self {
            state: ReactionState {
                distribution,
                samples_s: Vec::new(),
                last_rt_s: None,
            },
            rng: Rng::new(seed),
        }
    }
}

impl Simulation for ReactionSim {
    type State = ReactionState;
    type Input = ReactionInput;

    fn step(&mut self, _dt: Seconds) {
        let rt = self.state.distribution.sample(&mut self.rng);
        self.state.last_rt_s = Some(rt);
        self.state.samples_s.push(rt);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            ReactionInput::SetDistribution(d) => self.state.distribution = d,
            ReactionInput::ClearSamples => {
                self.state.samples_s.clear();
                self.state.last_rt_s = None;
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for ReactionSim {
    type Snapshot = ReactionSim;

    fn snapshot(&self) -> Self::Snapshot {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.clone();
    }
}
