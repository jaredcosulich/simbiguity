//! Adaptive Levitt up–down staircase simulation (`Staircase`), step modes,
//! trial history, and [`Simulation`] / [`Snapshot`] implementations.

use alloc::vec::Vec;
use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};

use crate::error::{check_finite, check_positive, PerceptionError};
use crate::psychometric::{PsychometricFunction, StaircaseRule};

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
