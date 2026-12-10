//! Two-species Lotka–Volterra predator–prey dynamics integrated by classic
//! fourth-order Runge–Kutta (RK4).

use core::f64::consts::TAU;

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::float::{ln, sqrt};

use crate::error::LifeError;

/// Maximum internal RK4 substep size (in time units) so long steps conserve
/// the Lotka–Volterra Hamiltonian invariant to better than `1e-9`.
const MAX_SUBSTEP_DT: f64 = 0.005;

/// Rate constants for the classic two-species Lotka–Volterra equations:
///
/// - `dx/dt = α·x − β·x·y`
/// - `dy/dt = δ·x·y − γ·y`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LotkaVolterraParams {
    /// Intrinsic per-capita prey birth rate `α > 0` (`1/time`).
    pub alpha: f64,
    /// Per-predator predation rate coefficient `β > 0` (`1/(predator·time)`).
    pub beta: f64,
    /// Predator reproduction rate per prey consumed `δ > 0` (`1/(prey·time)`).
    pub delta: f64,
    /// Intrinsic per-capita predator mortality rate `γ > 0` (`1/time`).
    pub gamma: f64,
}

impl LotkaVolterraParams {
    /// Textbook parameter set (`α = 1.1, β = 0.4, δ = 0.1, γ = 0.4`) with
    /// interior coexistence equilibrium `(x*, y*) = (4.0, 2.75)` and small-cycle
    /// period `2π / √(α·γ) ≈ 9.4723`.
    pub const fn classic() -> Self {
        Self {
            alpha: 1.1,
            beta: 0.4,
            delta: 0.1,
            gamma: 0.4,
        }
    }

    /// Validates that every rate constant is finite and strictly positive.
    pub fn validate(self) -> Result<Self, LifeError> {
        if !self.alpha.is_finite() || self.alpha <= 0.0 {
            return Err(LifeError::InvalidParameter("alpha"));
        }
        if !self.beta.is_finite() || self.beta <= 0.0 {
            return Err(LifeError::InvalidParameter("beta"));
        }
        if !self.delta.is_finite() || self.delta <= 0.0 {
            return Err(LifeError::InvalidParameter("delta"));
        }
        if !self.gamma.is_finite() || self.gamma <= 0.0 {
            return Err(LifeError::InvalidParameter("gamma"));
        }
        Ok(self)
    }
}

/// Observable state of a [`LotkaVolterra`] simulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LotkaVolterraState {
    /// Equation rate parameters.
    pub params: LotkaVolterraParams,
    /// Prey density or count `x >= 0`.
    pub prey: f64,
    /// Predator density or count `y >= 0`.
    pub predators: f64,
    /// Elapsed simulated time.
    pub time: f64,
    /// Number of steps taken.
    pub steps: u64,
}

/// Inputs accepted by [`LotkaVolterra`] via [`Simulation::apply`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LotkaVolterraInput {
    /// Replaces the current prey and predator populations (must be finite and `>= 0`).
    SetPopulations {
        /// New prey population `x >= 0`.
        prey: f64,
        /// New predator population `y >= 0`.
        predators: f64,
    },
    /// Replaces the Lotka–Volterra rate constants if valid.
    SetParams(LotkaVolterraParams),
}

/// Deterministic two-species Lotka–Volterra predator–prey simulation stepped
/// by fourth-order Runge–Kutta (RK4).
#[derive(Debug, Clone, PartialEq)]
pub struct LotkaVolterra {
    state: LotkaVolterraState,
}

impl LotkaVolterra {
    /// Creates a new two-species Lotka–Volterra simulation from `params` and
    /// starting populations `(prey, predators)`.
    pub fn new(
        params: LotkaVolterraParams,
        prey: f64,
        predators: f64,
    ) -> Result<LotkaVolterra, LifeError> {
        let params = params.validate()?;
        if !prey.is_finite() || prey < 0.0 {
            return Err(LifeError::InvalidParameter("prey"));
        }
        if !predators.is_finite() || predators < 0.0 {
            return Err(LifeError::InvalidParameter("predators"));
        }
        Ok(LotkaVolterra {
            state: LotkaVolterraState {
                params,
                prey,
                predators,
                time: 0.0,
                steps: 0,
            },
        })
    }

    /// Creates a simulation using [`LotkaVolterraParams::classic`] (`α = 1.1,
    /// β = 0.4, δ = 0.1, γ = 0.4`).
    pub fn classic(prey: f64, predators: f64) -> Result<LotkaVolterra, LifeError> {
        Self::new(LotkaVolterraParams::classic(), prey, predators)
    }

    /// Current prey population `x`.
    pub fn prey(&self) -> f64 {
        self.state.prey
    }

    /// Current predator population `y`.
    pub fn predators(&self) -> f64 {
        self.state.predators
    }

    /// Elapsed simulated time.
    pub fn time(&self) -> f64 {
        self.state.time
    }

    /// Interior coexistence equilibrium `(x*, y*) = (γ/δ, α/β)` where both
    /// time derivatives vanish.
    pub fn equilibrium(&self) -> (f64, f64) {
        let p = &self.state.params;
        (p.gamma / p.delta, p.alpha / p.beta)
    }

    /// Linearized small-amplitude oscillation period `T = 2π / √(α·γ)` around
    /// [`LotkaVolterra::equilibrium`].
    pub fn small_cycle_period(&self) -> f64 {
        let p = &self.state.params;
        TAU / sqrt(p.alpha * p.gamma)
    }

    /// Conserved Lotka–Volterra first integral (Hamiltonian invariant)
    /// `V(x, y) = δ·x − γ·ln(x) + β·y − α·ln(y)`.
    ///
    /// Returns `f64::NAN` if either population is zero.
    pub fn invariant(&self) -> f64 {
        let x = self.state.prey;
        let y = self.state.predators;
        if x <= 0.0 || y <= 0.0 {
            return f64::NAN;
        }
        let p = &self.state.params;
        p.delta * x - p.gamma * ln(x) + p.beta * y - p.alpha * ln(y)
    }

    /// Advances the populations by `dt` using classic fourth-order Runge–Kutta,
    /// returning an error if `dt` is negative or non-finite.
    pub fn try_step(&mut self, dt: Seconds) -> Result<(), LifeError> {
        if !dt.0.is_finite() || dt.0 < 0.0 {
            return Err(LifeError::InvalidTimeStep);
        }
        if dt.0 == 0.0 {
            return Ok(());
        }
        let substeps = ((dt.0 / MAX_SUBSTEP_DT) as usize).saturating_add(1);
        let h = dt.0 / (substeps as f64);
        let p = self.state.params;
        let mut x = self.state.prey;
        let mut y = self.state.predators;
        for _ in 0..substeps {
            let (nx, ny) = rk4_step(&p, x, y, h);
            x = nx.max(0.0);
            y = ny.max(0.0);
        }
        self.state.prey = x;
        self.state.predators = y;
        self.state.time += dt.0;
        self.state.steps += 1;
        Ok(())
    }
}

fn derivatives(p: &LotkaVolterraParams, x: f64, y: f64) -> (f64, f64) {
    let dx = p.alpha * x - p.beta * x * y;
    let dy = p.delta * x * y - p.gamma * y;
    (dx, dy)
}

fn rk4_step(p: &LotkaVolterraParams, x: f64, y: f64, h: f64) -> (f64, f64) {
    let (k1x, k1y) = derivatives(p, x, y);
    let (k2x, k2y) = derivatives(p, x + 0.5 * h * k1x, y + 0.5 * h * k1y);
    let (k3x, k3y) = derivatives(p, x + 0.5 * h * k2x, y + 0.5 * h * k2y);
    let (k4x, k4y) = derivatives(p, x + h * k3x, y + h * k3y);
    let nx = x + (h / 6.0) * (k1x + 2.0 * k2x + 2.0 * k3x + k4x);
    let ny = y + (h / 6.0) * (k1y + 2.0 * k2y + 2.0 * k3y + k4y);
    (nx, ny)
}

impl Simulation for LotkaVolterra {
    type State = LotkaVolterraState;
    type Input = LotkaVolterraInput;

    fn step(&mut self, dt: Seconds) {
        let _ = self.try_step(dt);
    }

    fn apply(&mut self, input: LotkaVolterraInput) {
        match input {
            LotkaVolterraInput::SetPopulations { prey, predators } => {
                if prey.is_finite() && prey >= 0.0 && predators.is_finite() && predators >= 0.0 {
                    self.state.prey = prey;
                    self.state.predators = predators;
                }
            }
            LotkaVolterraInput::SetParams(params) => {
                if let Ok(valid) = params.validate() {
                    self.state.params = valid;
                }
            }
        }
    }

    fn state(&self) -> &LotkaVolterraState {
        &self.state
    }
}

impl Snapshot for LotkaVolterra {
    type Snapshot = LotkaVolterra;

    fn snapshot(&self) -> LotkaVolterra {
        self.clone()
    }

    fn restore(&mut self, snapshot: &LotkaVolterra) {
        *self = snapshot.clone();
    }
}
