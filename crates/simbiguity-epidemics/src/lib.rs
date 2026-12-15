//! # simbiguity-epidemics
//!
//! Epidemic spread on populations and contact networks: deterministic
//! Kermack–McKendrick SIR and SEIR compartments, exact final-size and
//! herd-immunity formulas, seeded stochastic Gillespie SIR for small towns,
//! and individual-based spread over Erdős–Rényi, Barabási–Albert,
//! Watts–Strogatz, and caller-supplied contact graphs with vaccination,
//! isolation, and distancing interventions.
//!
//! All simulation types implement [`simbiguity_core::Simulation`] and
//! [`simbiguity_core::Snapshot`] so an epidemic can be stepped on its own or
//! in lockstep beside other engines.
//!
//! # Quickstart
//!
//! See `examples/epidemics_quickstart.rs` for the full stepped `Seir` example
//! (`cargo run -p simbiguity-epidemics --example epidemics_quickstart`).
//!
//! ```
//! use simbiguity_epidemics::{final_size, herd_immunity_threshold};
//!
//! let z = final_size(2.0).unwrap();
//! let p_c = herd_immunity_threshold(2.0).unwrap();
//! assert!((z - 0.79681213).abs() < 1e-4);
//! assert!((p_c - 0.5).abs() < 1e-12);
//! ```

#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::float;

pub mod compartments;
pub mod error;
pub mod gillespie;
pub mod interventions;
pub mod network;

pub use compartments::{Seir, SeirInput, SeirParams, SeirState};
pub use error::EpidemicsError;
pub use gillespie::{GillespieInput, GillespieSir, GillespieSirParams, GillespieState};
pub use interventions::{InterventionAction, TimedIntervention, VaccinationStrategy};
pub use network::{
    ContactNetwork, HealthStatus, NetworkEpidemic, NetworkEpidemicInput, NetworkEpidemicParams,
    NetworkEpidemicSnapshot, NetworkEpidemicState, PersonId,
};

/// Computes the basic reproduction number `R0 = beta / gamma` for a well-mixed
/// SIR or SEIR model.
///
/// `beta` is the transmission rate (1 / day or 1 / s, matching `gamma`), and
/// `gamma` is the recovery rate (must be finite and strictly positive).
pub fn basic_reproduction_number(beta: f64, gamma: f64) -> Result<f64, EpidemicsError> {
    if !beta.is_finite() || beta < 0.0 {
        return Err(EpidemicsError::InvalidParameter("beta"));
    }
    if !gamma.is_finite() || gamma <= 0.0 {
        return Err(EpidemicsError::InvalidParameter("gamma"));
    }
    Ok(beta / gamma)
}

/// Computes the effective reproduction number `R_eff = R0 * susceptible_fraction`.
pub fn effective_reproduction_number(
    r0: f64,
    susceptible_fraction: f64,
) -> Result<f64, EpidemicsError> {
    if !r0.is_finite() || r0 < 0.0 {
        return Err(EpidemicsError::InvalidParameter("r0"));
    }
    if !susceptible_fraction.is_finite() || !(0.0..=1.0).contains(&susceptible_fraction) {
        return Err(EpidemicsError::InvalidParameter("susceptible_fraction"));
    }
    Ok(r0 * susceptible_fraction)
}

/// Computes the critical herd-immunity threshold `p_c = max(0, 1 - 1 / R0)`.
///
/// When at least this fraction of a well-mixed population is immune before an
/// outbreak begins, the effective reproduction number satisfies `R_eff <= 1`
/// and no macroscopic epidemic can grow.
pub fn herd_immunity_threshold(r0: f64) -> Result<f64, EpidemicsError> {
    if !r0.is_finite() || r0 < 0.0 {
        return Err(EpidemicsError::InvalidParameter("r0"));
    }
    if r0 <= 1.0 {
        return Ok(0.0);
    }
    Ok(1.0 - 1.0 / r0)
}

/// Solves the Kermack–McKendrick final-size equation `z = 1 - exp(-R0 * z)`
/// for the fraction `z` of a fully susceptible well-mixed population eventually
/// infected by an epidemic with basic reproduction number `r0`.
///
/// For `r0 <= 1`, returns `0.0`. For `r0 > 1`, Newton–Raphson iteration on the
/// strictly convex residual `g(z) = z - 1 + exp(-R0 * z)` converges
/// monotonically from above to full `f64` precision.
pub fn final_size(r0: f64) -> Result<f64, EpidemicsError> {
    if !r0.is_finite() || r0 < 0.0 {
        return Err(EpidemicsError::InvalidParameter("r0"));
    }
    if r0 <= 1.0 {
        return Ok(0.0);
    }
    let mut z = 1.0 - float::exp(-r0);
    for _ in 0..64 {
        let e = float::exp(-r0 * z);
        let g = z - 1.0 + e;
        if float::abs(g) < 1e-15 {
            break;
        }
        let dg = 1.0 - r0 * e;
        if float::abs(dg) < 1e-15 {
            break;
        }
        let next = z - g / dg;
        if float::abs(next - z) < 1e-15 {
            z = next;
            break;
        }
        z = float::clamp_f64(next, 0.0, 1.0);
    }
    Ok(z)
}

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

    fn derivatives(&self, s: f64, i: f64) -> (f64, f64, f64) {
        let beta_eff = self.params.beta * self.state.transmission_scale;
        let inv_n = 1.0 / self.params.population;
        let inf = beta_eff * s * i * inv_n;
        let rec = self.params.gamma * i;
        (-inf, inf - rec, rec)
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
