//! Deterministic well-mixed SEIR compartmental model integrated by sub-stepped RK4.

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::float;

use crate::error::EpidemicsError;

/// Parameters for a deterministic well-mixed [`Seir`] model with an exposed
/// (latent, non-infectious) compartment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SeirParams {
    /// Transmission rate (inverse time units).
    pub beta: f64,
    /// Incubation / progression rate from Exposed to Infected (`1 / latent_period`).
    pub sigma: f64,
    /// Recovery rate (`1 / infectious_period`).
    pub gamma: f64,
    /// Total population size `N = S + E + I + R`.
    pub population: f64,
}

impl SeirParams {
    /// Creates validated SEIR parameters.
    pub fn new(beta: f64, sigma: f64, gamma: f64, population: f64) -> Result<Self, EpidemicsError> {
        if !beta.is_finite() || beta < 0.0 {
            return Err(EpidemicsError::InvalidParameter("beta"));
        }
        if !sigma.is_finite() || sigma <= 0.0 {
            return Err(EpidemicsError::InvalidParameter("sigma"));
        }
        if !gamma.is_finite() || gamma <= 0.0 {
            return Err(EpidemicsError::InvalidParameter("gamma"));
        }
        if !population.is_finite() || population <= 0.0 {
            return Err(EpidemicsError::EmptyPopulation);
        }
        Ok(Self {
            beta,
            sigma,
            gamma,
            population,
        })
    }

    /// Creates SEIR parameters from `R0`, incubation rate `sigma`, recovery rate `gamma`, and `population`.
    pub fn from_r0(
        r0: f64,
        sigma: f64,
        gamma: f64,
        population: f64,
    ) -> Result<Self, EpidemicsError> {
        if !r0.is_finite() || r0 < 0.0 {
            return Err(EpidemicsError::InvalidParameter("r0"));
        }
        Self::new(r0 * gamma, sigma, gamma, population)
    }

    /// Returns the basic reproduction number `R0 = beta / gamma`.
    pub fn r0(&self) -> f64 {
        self.beta / self.gamma
    }
}

/// Observable state of a deterministic [`Seir`] simulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SeirState {
    /// Elapsed simulation time.
    pub time: f64,
    /// Susceptible count `S`.
    pub susceptible: f64,
    /// Exposed (latently infected) count `E`.
    pub exposed: f64,
    /// Currently infectious count `I`.
    pub infected: f64,
    /// Recovered or vaccinated count `R`.
    pub recovered: f64,
    /// Peak infectious count observed so far.
    pub peak_infected: f64,
    /// Time of peak infectious count.
    pub peak_time: f64,
    /// Susceptible count when `I` peaked.
    pub susceptible_at_peak: f64,
    /// Current transmission multiplier from distancing.
    pub transmission_scale: f64,
}

/// External inputs that adjust a running [`Seir`] simulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SeirInput {
    /// Scales transmission by a factor in `[0, 1]` (or up to 10).
    SetTransmissionScale(f64),
    /// Replaces baseline transmission rate `beta`.
    SetBeta(f64),
    /// Replaces incubation rate `sigma`.
    SetSigma(f64),
    /// Replaces recovery rate `gamma`.
    SetGamma(f64),
    /// Moves a fraction of currently susceptible individuals into `R`.
    VaccinateFraction(f64),
}

/// Deterministic well-mixed SEIR compartmental model integrated by sub-stepped RK4.
#[derive(Debug, Clone, PartialEq)]
pub struct Seir {
    params: SeirParams,
    state: SeirState,
}

impl Seir {
    /// Creates an SEIR simulation with `initial_infected` infectious individuals
    /// and zero initially exposed or recovered.
    pub fn new(params: SeirParams, initial_infected: f64) -> Result<Self, EpidemicsError> {
        Self::with_initial_counts(params, 0.0, initial_infected, 0.0)
    }

    /// Creates an SEIR simulation with explicit initial exposed, infected, and recovered counts.
    pub fn with_initial_counts(
        params: SeirParams,
        initial_exposed: f64,
        initial_infected: f64,
        initial_recovered: f64,
    ) -> Result<Self, EpidemicsError> {
        if !initial_exposed.is_finite() || initial_exposed < 0.0 {
            return Err(EpidemicsError::InvalidParameter("initial_exposed"));
        }
        if !initial_infected.is_finite() || initial_infected < 0.0 {
            return Err(EpidemicsError::InvalidParameter("initial_infected"));
        }
        if !initial_recovered.is_finite() || initial_recovered < 0.0 {
            return Err(EpidemicsError::InvalidParameter("initial_recovered"));
        }
        if initial_exposed + initial_infected + initial_recovered > params.population {
            return Err(EpidemicsError::InvalidParameter("initial_counts"));
        }
        let susceptible =
            params.population - initial_exposed - initial_infected - initial_recovered;
        Ok(Self {
            params,
            state: SeirState {
                time: 0.0,
                susceptible,
                exposed: initial_exposed,
                infected: initial_infected,
                recovered: initial_recovered,
                peak_infected: initial_infected,
                peak_time: 0.0,
                susceptible_at_peak: susceptible,
                transmission_scale: 1.0,
            },
        })
    }

    /// Returns the model parameters.
    pub fn params(&self) -> &SeirParams {
        &self.params
    }

    /// Returns the current effective reproduction number `R_eff`.
    pub fn effective_r(&self) -> f64 {
        let beta_eff = self.params.beta * self.state.transmission_scale;
        (beta_eff / self.params.gamma) * (self.state.susceptible / self.params.population)
    }

    /// Returns the recovered fraction `R / N`.
    pub fn attack_rate(&self) -> f64 {
        self.state.recovered / self.params.population
    }

    fn derivatives(&self, s: f64, e: f64, i: f64) -> (f64, f64, f64) {
        let beta_eff = self.params.beta * self.state.transmission_scale;
        let inf = beta_eff * s * i / self.params.population;
        let prog = self.params.sigma * e;
        let rec = self.params.gamma * i;
        (-inf, inf - prog, prog - rec)
    }

    fn substep(&mut self, h: f64) {
        let s0 = self.state.susceptible;
        let e0 = self.state.exposed;
        let i0 = self.state.infected;

        let (ks1, ke1, ki1) = self.derivatives(s0, e0, i0);
        let (ks2, ke2, ki2) =
            self.derivatives(s0 + 0.5 * h * ks1, e0 + 0.5 * h * ke1, i0 + 0.5 * h * ki1);
        let (ks3, ke3, ki3) =
            self.derivatives(s0 + 0.5 * h * ks2, e0 + 0.5 * h * ke2, i0 + 0.5 * h * ki2);
        let (ks4, ke4, ki4) = self.derivatives(s0 + h * ks3, e0 + h * ke3, i0 + h * ki3);

        let n = self.params.population;
        let s1 = float::clamp_f64(s0 + (h / 6.0) * (ks1 + 2.0 * ks2 + 2.0 * ks3 + ks4), 0.0, n);
        let e1 = float::clamp_f64(
            e0 + (h / 6.0) * (ke1 + 2.0 * ke2 + 2.0 * ke3 + ke4),
            0.0,
            n - s1,
        );
        let i1 = float::clamp_f64(
            i0 + (h / 6.0) * (ki1 + 2.0 * ki2 + 2.0 * ki3 + ki4),
            0.0,
            n - s1 - e1,
        );
        let r1 = (n - s1 - e1 - i1).max(0.0);

        self.state.time += h;
        self.state.susceptible = s1;
        self.state.exposed = e1;
        self.state.infected = i1;
        self.state.recovered = r1;

        if i1 > self.state.peak_infected {
            self.state.peak_infected = i1;
            self.state.peak_time = self.state.time;
            self.state.susceptible_at_peak = s1;
        }
    }
}

impl Simulation for Seir {
    type State = SeirState;
    type Input = SeirInput;

    fn step(&mut self, dt: Seconds) {
        let dt_val = dt.get();
        if !dt_val.is_finite() || dt_val <= 0.0 {
            return;
        }
        let max_rate = (self.params.beta * self.state.transmission_scale
            + self.params.sigma
            + self.params.gamma)
            .max(1.0);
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
            SeirInput::SetTransmissionScale(scale) => {
                if scale.is_finite() {
                    self.state.transmission_scale = float::clamp_f64(scale, 0.0, 10.0);
                }
            }
            SeirInput::SetBeta(beta) => {
                if beta.is_finite() && beta >= 0.0 {
                    self.params.beta = beta;
                }
            }
            SeirInput::SetSigma(sigma) => {
                if sigma.is_finite() && sigma > 0.0 {
                    self.params.sigma = sigma;
                }
            }
            SeirInput::SetGamma(gamma) => {
                if gamma.is_finite() && gamma > 0.0 {
                    self.params.gamma = gamma;
                }
            }
            SeirInput::VaccinateFraction(frac) => {
                if frac.is_finite() && frac > 0.0 {
                    let f = float::clamp_f64(frac, 0.0, 1.0);
                    let moved = self.state.susceptible * f;
                    self.state.susceptible -= moved;
                    self.state.recovered = (self.params.population
                        - self.state.susceptible
                        - self.state.exposed
                        - self.state.infected)
                        .max(0.0);
                }
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for Seir {
    type Snapshot = Seir;

    fn snapshot(&self) -> Self::Snapshot {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.clone();
    }
}
