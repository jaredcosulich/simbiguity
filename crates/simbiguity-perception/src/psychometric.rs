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

use alloc::vec::Vec;
use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;

use crate::detection::{inverse_normal_cdf, normal_cdf};
use crate::error::{
    check_finite, check_non_negative, check_open_rate, check_positive, PerceptionError,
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

/// How the staircase adjusts stimulus intensity on each step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StaircaseStepMode {
    /// Add or subtract a fixed step size `delta > 0`.
    Linear(f64),
    /// Multiply or divide by a fixed factor `ratio > 1.0`.
    Geometric(f64),
}

impl StaircaseStepMode {
    /// Validates the step mode.
    pub fn validate(self) -> Result<Self, PerceptionError> {
        match self {
            Self::Linear(delta) => {
                check_positive("step_delta", delta)?;
                Ok(Self::Linear(delta))
            }
            Self::Geometric(ratio) => {
                if ratio.is_finite() && ratio > 1.0 {
                    Ok(Self::Geometric(ratio))
                } else {
                    Err(PerceptionError::NonPositiveValue {
                        name: "step_ratio (> 1)",
                        value: ratio,
                    })
                }
            }
        }
    }

    fn step_down(self, current: f64, min_val: f64) -> f64 {
        let next = match self {
            Self::Linear(d) => current - d,
            Self::Geometric(r) => current / r,
        };
        next.max(min_val)
    }

    fn step_up(self, current: f64, max_val: f64) -> f64 {
        let next = match self {
            Self::Linear(d) => current + d,
            Self::Geometric(r) => current * r,
        };
        next.min(max_val)
    }
}

/// Direction of the previous stimulus change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    Up,
    Down,
}

/// Record of one completed staircase trial.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StaircaseTrial {
    /// Zero-based trial index.
    pub trial_index: usize,
    /// Stimulus level presented on this trial.
    pub stimulus: f64,
    /// Whether the observer answered correctly / detected the target.
    pub correct: bool,
    /// Whether this trial caused a direction reversal.
    pub reversal: bool,
}

/// Observable state of a running [`Staircase`].
#[derive(Debug, Clone, PartialEq)]
pub struct StaircaseState {
    /// Active up–down rule.
    pub rule: StaircaseRule,
    /// Active step size / ratio.
    pub step_mode: StaircaseStepMode,
    /// Stimulus level queued for the next trial.
    pub current_stimulus: f64,
    /// Minimum allowed stimulus level.
    pub min_stimulus: f64,
    /// Maximum allowed stimulus level.
    pub max_stimulus: f64,
    /// Total completed trials.
    pub trials_completed: usize,
    /// Consecutive correct count since last stimulus change.
    pub correct_streak: u32,
    /// Consecutive incorrect count since last stimulus change.
    pub incorrect_streak: u32,
    /// Most recent trial response, if any.
    pub last_response: Option<bool>,
    /// Stimulus levels at every direction reversal.
    pub reversals: Vec<f64>,
    /// Complete trial-by-trial history.
    pub history: Vec<StaircaseTrial>,
}

impl StaircaseState {
    /// Estimates the converged threshold as the arithmetic mean of reversals,
    /// discarding the first 2 burn-in reversals once at least 6 reversals have
    /// been recorded. Returns `None` if no reversal has occurred yet.
    pub fn estimated_threshold(&self) -> Option<f64> {
        if self.reversals.is_empty() {
            return None;
        }
        let skip = if self.reversals.len() >= 6 { 2 } else { 0 };
        let tail = &self.reversals[skip..];
        let sum: f64 = tail.iter().copied().sum();
        Some(sum / tail.len() as f64)
    }
}

/// Inputs accepted by [`Staircase`] via [`Simulation::apply`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StaircaseInput {
    /// Supply an external (e.g. human) response for the next [`Simulation::step`].
    Respond(bool),
    /// Attach or detach a model observer used when no external response is queued.
    SetModelObserver(Option<PsychometricFunction>),
    /// Change the step mode for subsequent transitions (ignored if invalid).
    SetStepMode(StaircaseStepMode),
}

/// A Levitt adaptive up–down staircase implementing [`Simulation`] and [`Snapshot`].
///
/// Each [`Simulation::step`] executes one trial: if an external response was
/// queued via [`StaircaseInput::Respond`], it uses that response; otherwise,
/// if a model [`PsychometricFunction`] is attached, it draws a seeded response
/// from its internal [`Rng`].
#[derive(Debug, Clone, PartialEq)]
pub struct Staircase {
    state: StaircaseState,
    last_direction: Option<Direction>,
    pending_response: Option<bool>,
    model_observer: Option<PsychometricFunction>,
    rng: Rng,
}

impl Staircase {
    /// Creates a new staircase starting at `initial_stimulus` clamped within
    /// `[min_stimulus, max_stimulus]`.
    pub fn try_new(
        rule: StaircaseRule,
        initial_stimulus: f64,
        step_mode: StaircaseStepMode,
        min_stimulus: f64,
        max_stimulus: f64,
        seed: u64,
    ) -> Result<Self, PerceptionError> {
        let step_mode = step_mode.validate()?;
        let lo = check_finite("min_stimulus", min_stimulus)?;
        let hi = check_finite("max_stimulus", max_stimulus)?;
        if lo >= hi {
            return Err(PerceptionError::InvalidRange { lo, hi });
        }
        let init =
            simbiguity_math::clamp_f64(check_finite("initial_stimulus", initial_stimulus)?, lo, hi);
        if matches!(step_mode, StaircaseStepMode::Geometric(_)) && lo <= 0.0 {
            return Err(PerceptionError::NonPositiveValue {
                name: "min_stimulus (geometric staircase)",
                value: lo,
            });
        }
        Ok(Self {
            state: StaircaseState {
                rule,
                step_mode,
                current_stimulus: init,
                min_stimulus: lo,
                max_stimulus: hi,
                trials_completed: 0,
                correct_streak: 0,
                incorrect_streak: 0,
                last_response: None,
                reversals: Vec::new(),
                history: Vec::new(),
            },
            last_direction: None,
            pending_response: None,
            model_observer: None,
            rng: Rng::new(seed),
        })
    }

    /// Builder that attaches a model observer for automated staircase runs.
    pub fn with_model_observer(mut self, observer: PsychometricFunction) -> Self {
        self.model_observer = Some(observer);
        self
    }

    /// Directly records one response (equivalent to queuing
    /// [`StaircaseInput::Respond`] and stepping once) and returns the recorded trial.
    pub fn record_response(&mut self, correct: bool) -> StaircaseTrial {
        let stimulus = self.state.current_stimulus;
        let trial_index = self.state.trials_completed;
        self.state.trials_completed += 1;
        self.state.last_response = Some(correct);

        let mut new_dir: Option<Direction> = None;
        if correct {
            self.state.correct_streak += 1;
            self.state.incorrect_streak = 0;
            if self.state.correct_streak >= self.state.rule.down {
                self.state.correct_streak = 0;
                self.state.current_stimulus = self
                    .state
                    .step_mode
                    .step_down(stimulus, self.state.min_stimulus);
                new_dir = Some(Direction::Down);
            }
        } else {
            self.state.incorrect_streak += 1;
            self.state.correct_streak = 0;
            if self.state.incorrect_streak >= self.state.rule.up {
                self.state.incorrect_streak = 0;
                self.state.current_stimulus = self
                    .state
                    .step_mode
                    .step_up(stimulus, self.state.max_stimulus);
                new_dir = Some(Direction::Up);
            }
        }

        let mut reversal = false;
        if let Some(dir) = new_dir {
            if let Some(prev) = self.last_direction {
                if prev != dir {
                    reversal = true;
                    self.state.reversals.push(stimulus);
                }
            }
            self.last_direction = Some(dir);
        }

        let trial = StaircaseTrial {
            trial_index,
            stimulus,
            correct,
            reversal,
        };
        self.state.history.push(trial);
        trial
    }
}

impl Simulation for Staircase {
    type State = StaircaseState;
    type Input = StaircaseInput;

    fn step(&mut self, _dt: Seconds) {
        let response = if let Some(r) = self.pending_response.take() {
            Some(r)
        } else {
            self.model_observer
                .map(|obs| self.rng.chance(obs.eval(self.state.current_stimulus)))
        };
        if let Some(correct) = response {
            self.record_response(correct);
        }
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            StaircaseInput::Respond(correct) => self.pending_response = Some(correct),
            StaircaseInput::SetModelObserver(obs) => self.model_observer = obs,
            StaircaseInput::SetStepMode(mode) => {
                if mode.validate().is_ok() {
                    self.state.step_mode = mode;
                }
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for Staircase {
    type Snapshot = Staircase;

    fn snapshot(&self) -> Self::Snapshot {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.clone();
    }
}
