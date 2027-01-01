//! Parameters, observable state, external inputs, and snapshots for [`super::NetworkEpidemic`].

use alloc::vec::Vec;
use simbiguity_core::Rng;

use crate::error::EpidemicsError;
use crate::interventions::{TimedIntervention, VaccinationStrategy};

use super::{HealthStatus, PersonId};

/// Parameters controlling disease dynamics on a [`super::ContactNetwork`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NetworkEpidemicParams {
    /// Per-contact transmission hazard rate (`beta_c`, inverse time units).
    pub beta_per_contact: f64,
    /// Latent incubation rate (`sigma`); `0.0` selects SIR (no exposed state),
    /// while `sigma > 0.0` selects SEIR.
    pub sigma: f64,
    /// Recovery rate (`gamma`, inverse time units).
    pub gamma: f64,
    /// Fraction by which an isolated person's outgoing transmission is cut (`0..=1`).
    pub isolation_reduction: f64,
}

impl NetworkEpidemicParams {
    /// Creates validated SIR network parameters.
    pub fn new(beta_per_contact: f64, gamma: f64) -> Result<Self, EpidemicsError> {
        if !beta_per_contact.is_finite() || beta_per_contact < 0.0 {
            return Err(EpidemicsError::InvalidParameter("beta_per_contact"));
        }
        if !gamma.is_finite() || gamma <= 0.0 {
            return Err(EpidemicsError::InvalidParameter("gamma"));
        }
        Ok(Self {
            beta_per_contact,
            sigma: 0.0,
            gamma,
            isolation_reduction: 0.95,
        })
    }

    /// Creates network parameters calibrated from a target `r0`, recovery rate
    /// `gamma`, and the contact network's mean `excess_degree` (`κ = (<k²> - <k>) / <k>`).
    ///
    /// Following Newman (2002, *Spread of epidemic disease on networks*,
    /// Phys. Rev. E 66, 016128), the network basic reproduction number is
    /// `R0_net = T * κ` where the continuous-time per-contact transmissibility
    /// is `T = β / (β + γ)`. Inverting gives `T = r0 / κ` and
    /// `β = γ * T / (1 - T)`. Returns [`EpidemicsError::InvalidParameter`]
    /// (`"r0"`) when `r0 >= excess_degree` because `T < 1` is unreachable with
    /// a finite hazard rate.
    pub fn from_r0(r0: f64, gamma: f64, excess_degree: f64) -> Result<Self, EpidemicsError> {
        if !r0.is_finite() || r0 < 0.0 {
            return Err(EpidemicsError::InvalidParameter("r0"));
        }
        if !gamma.is_finite() || gamma <= 0.0 {
            return Err(EpidemicsError::InvalidParameter("gamma"));
        }
        if !excess_degree.is_finite() || excess_degree <= 0.0 {
            return Err(EpidemicsError::InvalidParameter("excess_degree"));
        }
        if r0 >= excess_degree {
            return Err(EpidemicsError::InvalidParameter("r0"));
        }
        let t = r0 / excess_degree;
        let beta_per_contact = gamma * t / (1.0 - t);
        Self::new(beta_per_contact, gamma)
    }

    /// Enables SEIR latency with incubation rate `sigma > 0`.
    pub fn with_latency(mut self, sigma: f64) -> Result<Self, EpidemicsError> {
        if !sigma.is_finite() || sigma < 0.0 {
            return Err(EpidemicsError::InvalidParameter("sigma"));
        }
        self.sigma = sigma;
        Ok(self)
    }

    /// Sets the outgoing-transmission reduction applied to isolated cases (`0..=1`).
    pub fn with_isolation_reduction(mut self, reduction: f64) -> Result<Self, EpidemicsError> {
        if !reduction.is_finite() || !(0.0..=1.0).contains(&reduction) {
            return Err(EpidemicsError::InvalidParameter("isolation_reduction"));
        }
        self.isolation_reduction = reduction;
        Ok(self)
    }
}

/// Observable snapshot of a [`super::NetworkEpidemic`] at the current tick.
#[derive(Debug, Clone, PartialEq)]
pub struct NetworkEpidemicState {
    /// Elapsed simulation time.
    pub time: f64,
    /// Number of susceptible individuals.
    pub susceptible: u32,
    /// Number of latently exposed individuals (SEIR mode).
    pub exposed: u32,
    /// Number of currently infectious individuals.
    pub infected: u32,
    /// Number of individuals who recovered after infection.
    pub recovered: u32,
    /// Number of individuals immunised by vaccination.
    pub vaccinated: u32,
    /// Number of individuals currently isolated.
    pub isolated: u32,
    /// Total population `S + E + I + R + V`.
    pub total_population: u32,
    /// Peak concurrent `infected` count observed so far.
    pub peak_infected: u32,
    /// Cumulative number of individuals ever infected (excluding vaccinated-only).
    pub total_ever_infected: u32,
    /// Current distancing transmission multiplier (`1.0` = no distancing).
    pub transmission_scale: f64,
    /// Current automatic case-isolation probability (`0.0..=1.0`).
    pub isolation_rate: f64,
    /// Per-person health status, indexed by `PersonId::index()`.
    pub statuses: Vec<HealthStatus>,
    /// Per-person isolation flag, indexed by `PersonId::index()`.
    pub isolated_flags: Vec<bool>,
}

/// External inputs applied to a [`super::NetworkEpidemic`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NetworkEpidemicInput {
    /// Vaccinates `coverage` fraction (`0..=1`) of the population using `strategy`.
    Vaccinate {
        /// Selection rule (random, hub-targeted, or ring).
        strategy: VaccinationStrategy,
        /// Target fraction of total population to vaccinate (`0.0..=1.0`).
        coverage: f64,
    },
    /// Vaccinates one specific individual if currently susceptible.
    VaccinatePerson(PersonId),
    /// Infects one specific individual if currently susceptible.
    InfectPerson(PersonId),
    /// Sets the distancing transmission multiplier (`0.0..=10.0`).
    SetDistancing(f64),
    /// Sets automatic case-isolation probability (`0.0..=1.0`).
    SetIsolationRate(f64),
    /// Sets or clears isolation on one specific individual.
    IsolatePerson(PersonId, bool),
    /// Schedules an intervention to trigger automatically once `state.time >= trigger_time`.
    Schedule(TimedIntervention),
}

/// Saved state for [`super::NetworkEpidemic`] supporting bit-exact `Snapshot::restore`.
#[derive(Debug, Clone, PartialEq)]
pub struct NetworkEpidemicSnapshot {
    pub(crate) params: NetworkEpidemicParams,
    pub(crate) state: NetworkEpidemicState,
    pub(crate) active_exposed: Vec<PersonId>,
    pub(crate) active_infected: Vec<PersonId>,
    pub(crate) scheduled: Vec<TimedIntervention>,
    pub(crate) rng: Rng,
}
