//! Deterministic well-mixed SIR compartmental model integrated by sub-stepped RK4.

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::float;

use crate::error::EpidemicsError;

/// Parameters for a deterministic well-mixed [`Sir`] model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SirParams {
    /// Transmission rate (inverse time units, e.g. 1 / day).
    pub beta: f64,
    /// Recovery rate (inverse time units, e.g. 1 / day).
    pub gamma: f64,
    /// Total population size `N = S + I + R`.
    pub population: f64,
}

impl SirParams {
    /// Creates validated SIR parameters.
    pub fn new(beta: f64, gamma: f64, population: f64) -> Result<Self, EpidemicsError> {
        if !beta.is_finite() || beta < 0.0 {
            return Err(EpidemicsError::InvalidParameter("beta"));
        }
        if !gamma.is_finite() || gamma <= 0.0 {
            return Err(EpidemicsError::InvalidParameter("gamma"));
        }
        if !population.is_finite() || population <= 0.0 {
            return Err(EpidemicsError::EmptyPopulation);
        }
        Ok(Self {
            beta,
            gamma,
            population,
        })
    }

    /// Creates SIR parameters from `R0`, recovery rate `gamma`, and `population`.
    pub fn from_r0(r0: f64, gamma: f64, population: f64) -> Result<Self, EpidemicsError> {
        if !r0.is_finite() || r0 < 0.0 {
            return Err(EpidemicsError::InvalidParameter("r0"));
        }
        Self::new(r0 * gamma, gamma, population)
    }

    /// Returns the basic reproduction number `R0 = beta / gamma`.
    pub fn r0(&self) -> f64 {
        self.beta / self.gamma
    }
}

/// Observable state of a deterministic [`Sir`] simulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SirState {
    /// Elapsed simulation time (in the same time units as `1 / gamma`).
    pub time: f64,
    /// Number of susceptible individuals `S`.
    pub susceptible: f64,
    /// Number of currently infected individuals `I`.
    pub infected: f64,
    /// Number of recovered or vaccinated individuals `R`.
    pub recovered: f64,
    /// Highest infected count observed so far.
    pub peak_infected: f64,
    /// Simulation time at which `peak_infected` occurred.
    pub peak_time: f64,
    /// Susceptible count `S` at the epidemic peak (analytically `N / R0`).
    pub susceptible_at_peak: f64,
    /// Current transmission multiplier from distancing (1.0 = no distancing).
    pub transmission_scale: f64,
}

/// External inputs that adjust a running [`Sir`] simulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SirInput {
    /// Scales transmission by a factor in `[0, 1]` (e.g. `0.5` for 50% distancing).
    SetTransmissionScale(f64),
    /// Replaces the baseline transmission rate `beta` (ignored if negative or non-finite).
    SetBeta(f64),
    /// Replaces the recovery rate `gamma` (ignored if non-positive or non-finite).
    SetGamma(f64),
    /// Moves a fraction of currently susceptible individuals directly into `R`.
    VaccinateFraction(f64),
}

/// Deterministic well-mixed SIR compartmental model integrated by sub-stepped RK4.
#[derive(Debug, Clone, PartialEq)]
pub struct Sir {
    params: SirParams,
    state: SirState,
    peak_crossed: bool,
}

impl Sir {
    /// Creates an SIR simulation with `initial_infected` infected individuals and
    /// the remainder susceptible.
    pub fn new(params: SirParams, initial_infected: f64) -> Result<Self, EpidemicsError> {
        Self::with_initial_recovered(params, initial_infected, 0.0)
    }

    /// Creates an SIR simulation with explicit `initial_infected` and
    /// `initial_recovered` (or pre-vaccinated) counts.
    pub fn with_initial_recovered(
        params: SirParams,
        initial_infected: f64,
        initial_recovered: f64,
    ) -> Result<Self, EpidemicsError> {
        if !initial_infected.is_finite() || initial_infected < 0.0 {
            return Err(EpidemicsError::InvalidParameter("initial_infected"));
        }
        if !initial_recovered.is_finite() || initial_recovered < 0.0 {
            return Err(EpidemicsError::InvalidParameter("initial_recovered"));
        }
        if initial_infected + initial_recovered > params.population {
            return Err(EpidemicsError::InvalidParameter("initial_counts"));
        }
        let susceptible = params.population - initial_infected - initial_recovered;
        Ok(Self {
            params,
            state: SirState {
                time: 0.0,
                susceptible,
                infected: initial_infected,
                recovered: initial_recovered,
                peak_infected: initial_infected,
                peak_time: 0.0,
                susceptible_at_peak: susceptible,
                transmission_scale: 1.0,
            },
            peak_crossed: false,
        })
    }

    /// Returns the model parameters.
    pub fn params(&self) -> &SirParams {
        &self.params
    }

    /// Returns the current effective reproduction number `R_eff`.
    pub fn effective_r(&self) -> f64 {
        let beta_eff = self.params.beta * self.state.transmission_scale;
        (beta_eff / self.params.gamma) * (self.state.susceptible / self.params.population)
    }

    /// Returns the fraction of the population that has recovered (or been infected
    /// and recovered).
    pub fn attack_rate(&self) -> f64 {
        self.state.recovered / self.params.population
    }

    /// Returns the Kermack–McKendrick first integral
    /// `H = S + I - (N / R0) * ln(S)` for the current state.
    ///
    /// Along any unforced trajectory with constant transmission and recovery
    /// rates (`R0 = (beta * transmission_scale) / gamma > 0`), `H` is conserved
    /// exactly. Returns `f64::INFINITY` when `S <= 0` or `R0 <= 0` so the
    /// result is never `NaN`.
    pub fn kermack_mckendrick_invariant(&self) -> f64 {
        let s = self.state.susceptible;
        let r0 = (self.params.beta * self.state.transmission_scale) / self.params.gamma;
        if s <= 0.0 || r0 <= 0.0 {
            return f64::INFINITY;
        }
        s + self.state.infected - (self.params.population / r0) * float::ln(s)
    }

    fn derivatives(&self, s: f64, i: f64) -> (f64, f64, f64) {
        let beta_eff = self.params.beta * self.state.transmission_scale;
        let inv_n = 1.0 / self.params.population;
        let inf = beta_eff * s * i * inv_n;
        let rec = self.params.gamma * i;
        (-inf, inf - rec, rec)
    }

    fn update_peak(&mut self, prev: (f64, f64, f64), next: (f64, f64, f64), t0: f64, h: f64) {
        let (s0, i0, di0) = prev;
        let (s1, i1, di1) = next;
        if !self.peak_crossed && di0 > 0.0 && di1 <= 0.0 {
            let denom = di0 - di1;
            let frac = if denom > 0.0 {
                float::clamp_f64(di0 / denom, 0.0, 1.0)
            } else {
                0.5
            };
            let s_peak = s0 + frac * (s1 - s0);
            let i_peak = i0 + frac * (i1 - i0) + 0.5 * frac * (1.0 - frac) * h * (di0 - di1);
            let t_peak = t0 + frac * h;
            if i_peak >= self.state.peak_infected {
                self.state.peak_infected = i_peak;
                self.state.peak_time = t_peak;
                self.state.susceptible_at_peak = s_peak;
            }
            self.peak_crossed = true;
        } else if i1 > self.state.peak_infected {
            self.state.peak_infected = i1;
            self.state.peak_time = t0 + h;
            self.state.susceptible_at_peak = s1;
        }
    }

    fn substep(&mut self, h: f64) {
        let s0 = self.state.susceptible;
        let i0 = self.state.infected;
        let t0 = self.state.time;
        let (_, di0, _) = self.derivatives(s0, i0);

        let (ks1, ki1, _) = self.derivatives(s0, i0);
        let (ks2, ki2, _) = self.derivatives(s0 + 0.5 * h * ks1, i0 + 0.5 * h * ki1);
        let (ks3, ki3, _) = self.derivatives(s0 + 0.5 * h * ks2, i0 + 0.5 * h * ki2);
        let (ks4, ki4, _) = self.derivatives(s0 + h * ks3, i0 + h * ki3);

        let mut s1 = s0 + (h / 6.0) * (ks1 + 2.0 * ks2 + 2.0 * ks3 + ks4);
        let mut i1 = i0 + (h / 6.0) * (ki1 + 2.0 * ki2 + 2.0 * ki3 + ki4);
        s1 = float::clamp_f64(s1, 0.0, self.params.population);
        i1 = float::clamp_f64(i1, 0.0, self.params.population - s1);
        let r1 = (self.params.population - s1 - i1).max(0.0);

        let (_, di1, _) = self.derivatives(s1, i1);
        self.update_peak((s0, i0, di0), (s1, i1, di1), t0, h);

        self.state.time = t0 + h;
        self.state.susceptible = s1;
        self.state.infected = i1;
        self.state.recovered = r1;
    }
}

impl Simulation for Sir {
    type State = SirState;
    type Input = SirInput;

    fn step(&mut self, dt: Seconds) {
        let dt_val = dt.get();
        if !dt_val.is_finite() || dt_val <= 0.0 {
            return;
        }
        let max_rate =
            (self.params.beta * self.state.transmission_scale + self.params.gamma).max(1.0);
        let max_h = 0.05 / max_rate;
        let ratio = dt_val / max_h;
        let substeps = (-float::floor(-ratio)).max(1.0) as u32;
        let h = dt_val / f64::from(substeps);
        for _ in 0..substeps {
            self.substep(h);
        }
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            SirInput::SetTransmissionScale(scale) => {
                if scale.is_finite() {
                    self.state.transmission_scale = float::clamp_f64(scale, 0.0, 10.0);
                }
            }
            SirInput::SetBeta(beta) => {
                if beta.is_finite() && beta >= 0.0 {
                    self.params.beta = beta;
                }
            }
            SirInput::SetGamma(gamma) => {
                if gamma.is_finite() && gamma > 0.0 {
                    self.params.gamma = gamma;
                }
            }
            SirInput::VaccinateFraction(frac) => {
                if frac.is_finite() && frac > 0.0 {
                    let f = float::clamp_f64(frac, 0.0, 1.0);
                    let moved = self.state.susceptible * f;
                    self.state.susceptible -= moved;
                    self.state.recovered =
                        (self.params.population - self.state.susceptible - self.state.infected)
                            .max(0.0);
                }
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for Sir {
    type Snapshot = Sir;

    fn snapshot(&self) -> Self::Snapshot {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.clone();
    }
}
