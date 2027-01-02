//! Psychometric functions (cumulative normal and Weibull) and Levitt's
//! adaptive up–down staircases.
//!
//! A psychometric function `ψ(x)` gives the probability of a "yes" or correct
//! response as a function of stimulus intensity `x`. Adaptive staircases
//! (Levitt 1971) move the stimulus level down after `D` consecutive correct
//! responses and up after `U` consecutive incorrect responses, homing in on
//! the stimulus intensity where `ψ(x)^D = 1/2` (for `U = 1`, e.g. `70.71%`
//! for a 2-down 1-up rule).
//!
//! Reference: H. Levitt, "Transformed Up-Down Methods in Psychoacoustics",
//! *J. Acoust. Soc. Am.* 49(2B):467–477 (1971).

use simbiguity_math::float;

use crate::detection::{inverse_normal_cdf, normal_cdf};
use crate::error::{
    check_finite, check_non_negative, check_open_rate, check_positive, PerceptionError,
};

pub use crate::staircase::{
    Staircase, StaircaseInput, StaircaseState, StaircaseStepMode, StaircaseTrial,
};

/// Parametric shape of a [`PsychometricFunction`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PsychometricKind {
    /// Cumulative Gaussian `Φ((x - threshold) / sigma)`.
    CumulativeNormal {
        /// Stimulus level at the inflection point (`Φ = 0.5`).
        threshold: f64,
        /// Spread (standard deviation `σ > 0`).
        sigma: f64,
    },
    /// Weibull function `1 - exp(-(x / threshold)^slope)` for `x >= 0`.
    Weibull {
        /// Scale / threshold parameter `α > 0` where `1 - exp(-1) ≈ 0.6321`.
        threshold: f64,
        /// Steepness / slope exponent `β > 0`.
        slope: f64,
    },
}

/// A psychometric function `ψ(x) = γ + (1 - γ - λ) · F(x)` with guess rate
/// `γ` (e.g. `0.5` for 2AFC, `0.0` for yes/no) and lapse rate `λ`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PsychometricFunction {
    /// Underlying sigmoid family.
    pub kind: PsychometricKind,
    /// Lower asymptote (guess rate `γ ∈ [0, 1)`).
    pub guess: f64,
    /// Upper lapse rate (`λ ∈ [0, 1)` with `γ + λ < 1`).
    pub lapse: f64,
}

impl PsychometricFunction {
    /// Creates a cumulative-normal psychometric function.
    pub fn try_cumulative_normal(
        threshold: f64,
        sigma: f64,
        guess: f64,
        lapse: f64,
    ) -> Result<Self, PerceptionError> {
        let threshold = check_finite("threshold", threshold)?;
        let sigma = check_positive("sigma", sigma)?;
        let (guess, lapse) = check_asymptotes(guess, lapse)?;
        Ok(Self {
            kind: PsychometricKind::CumulativeNormal { threshold, sigma },
            guess,
            lapse,
        })
    }

    /// Creates a Weibull psychometric function (defined on `x >= 0`).
    pub fn try_weibull(
        threshold: f64,
        slope: f64,
        guess: f64,
        lapse: f64,
    ) -> Result<Self, PerceptionError> {
        let threshold = check_positive("threshold", threshold)?;
        let slope = check_positive("slope", slope)?;
        let (guess, lapse) = check_asymptotes(guess, lapse)?;
        Ok(Self {
            kind: PsychometricKind::Weibull { threshold, slope },
            guess,
            lapse,
        })
    }

    /// Evaluates response probability `ψ(x)` at stimulus level `x`.
    pub fn eval(self, x: f64) -> f64 {
        let core = match self.kind {
            PsychometricKind::CumulativeNormal { threshold, sigma } => {
                normal_cdf((x - threshold) / sigma)
            }
            PsychometricKind::Weibull { threshold, slope } => {
                if x <= 0.0 {
                    0.0
                } else {
                    1.0 - float::exp(-float::powf(x / threshold, slope))
                }
            }
        };
        self.guess + (1.0 - self.guess - self.lapse) * core
    }

    /// Finds the stimulus level `x` where `ψ(x) = target_p`.
    ///
    /// `target_p` must lie strictly between `guess` and `1 - lapse`.
    pub fn inverse(self, target_p: f64) -> Result<f64, PerceptionError> {
        let p = check_open_rate("target_p", target_p)?;
        let upper = 1.0 - self.lapse;
        if p <= self.guess || p >= upper {
            return Err(PerceptionError::RateOutOfRange {
                name: "target_p",
                value: p,
            });
        }
        let f = (p - self.guess) / (1.0 - self.guess - self.lapse);
        match self.kind {
            PsychometricKind::CumulativeNormal { threshold, sigma } => {
                Ok(threshold + sigma * inverse_normal_cdf(f)?)
            }
            PsychometricKind::Weibull { threshold, slope } => {
                let inner = -float::ln(1.0 - f);
                Ok(threshold * float::powf(inner, 1.0 / slope))
            }
        }
    }
}

fn check_asymptotes(guess: f64, lapse: f64) -> Result<(f64, f64), PerceptionError> {
    let g = check_non_negative("guess", guess)?;
    let l = check_non_negative("lapse", lapse)?;
    if g + l >= 1.0 {
        return Err(PerceptionError::RateOutOfRange {
            name: "guess + lapse",
            value: g + l,
        });
    }
    Ok((g, l))
}

/// Levitt transformed up–down staircase rule: step down (harder) after `down`
/// consecutive correct responses, and step up (easier) after `up` consecutive
/// incorrect responses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StaircaseRule {
    /// Consecutive correct responses needed to decrease stimulus intensity.
    pub down: u32,
    /// Consecutive incorrect responses needed to increase stimulus intensity.
    pub up: u32,
}

impl StaircaseRule {
    /// Creates a validated up–down rule (`down >= 1`, `up >= 1`).
    pub fn try_new(down: u32, up: u32) -> Result<Self, PerceptionError> {
        if down == 0 || up == 0 {
            return Err(PerceptionError::InvalidStaircaseRule { down, up });
        }
        Ok(Self { down, up })
    }

    /// 1-down 1-up rule targeting `50.0%` correct.
    pub const fn one_down_one_up() -> Self {
        Self { down: 1, up: 1 }
    }

    /// 2-down 1-up rule targeting `√0.5 ≈ 70.71%` correct (Levitt 1971).
    pub const fn two_down_one_up() -> Self {
        Self { down: 2, up: 1 }
    }

    /// 3-down 1-up rule targeting `0.5^(1/3) ≈ 79.37%` correct (Levitt 1971).
    pub const fn three_down_one_up() -> Self {
        Self { down: 3, up: 1 }
    }

    /// Asymptotic target response probability `p` where `P(step down) = P(step up)`.
    ///
    /// For any `D`-down 1-up rule this is exact: `p = 0.5^(1/D)`. For general
    /// `(D, U)` it solves `p^D = (1 - p)^U` via bisection.
    pub fn target_proportion(self) -> f64 {
        if self.up == 1 {
            return float::powf(0.5, 1.0 / self.down as f64);
        }
        let mut lo = 0.0;
        let mut hi = 1.0;
        for _ in 0..64 {
            let mid = 0.5 * (lo + hi);
            let p_down = float::powf(mid, self.down as f64);
            let p_up = float::powf(1.0 - mid, self.up as f64);
            if p_down < p_up {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        0.5 * (lo + hi)
    }
}
