//! Individual-based SIR/SEIR epidemic simulator over a [`ContactNetwork`].

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::{float, Vec3};

use crate::error::EpidemicsError;
use crate::interventions::{
    coverage_to_count, select_vaccination_targets, InterventionAction, TimedIntervention,
};

use super::graph::ContactNetwork;
use super::types::{
    NetworkEpidemicInput, NetworkEpidemicParams, NetworkEpidemicSnapshot, NetworkEpidemicState,
};
use super::{HealthStatus, PersonId};

/// Deterministic, seeded SIR/SEIR epidemic spreading over a [`ContactNetwork`].
///
/// Implements [`Simulation`] and [`Snapshot`] for lockstep stepping beside
/// other engines, and offers cheap point queries (`status_of`, `is_isolated`,
/// `infection_pressure_at`, `nearest_person`) so a game can sample illness
/// around a character without copying the population.
#[derive(Debug, Clone, PartialEq)]
pub struct NetworkEpidemic {
    network: ContactNetwork,
    params: NetworkEpidemicParams,
    state: NetworkEpidemicState,
    active_exposed: Vec<PersonId>,
    active_infected: Vec<PersonId>,
    scheduled: Vec<TimedIntervention>,
    rng: Rng,
    /// Scratch buffer reused each tick to avoid per-step allocations.
    scratch_new_cases: Vec<PersonId>,
}

impl NetworkEpidemic {
    /// Creates a new network epidemic seeded with `seed` and an initial list
    /// of `patient_zero` individuals.
    pub fn new(
        network: ContactNetwork,
        params: NetworkEpidemicParams,
        initial_infected: &[PersonId],
        seed: u64,
    ) -> Result<Self, EpidemicsError> {
        Self::with_rng(network, params, initial_infected, Rng::new(seed))
    }

    /// Creates a new network epidemic with a caller-supplied [`Rng`].
    pub fn with_rng(
        network: ContactNetwork,
        params: NetworkEpidemicParams,
        initial_infected: &[PersonId],
        rng: Rng,
    ) -> Result<Self, EpidemicsError> {
        let n = network.person_count();
        if n == 0 {
            return Err(EpidemicsError::EmptyPopulation);
        }
        let mut statuses = vec![HealthStatus::Susceptible; n];
        let mut active_infected = Vec::new();
        for &id in initial_infected {
            if id.index() >= n {
                return Err(EpidemicsError::InvalidPerson(id.as_u32()));
            }
            if statuses[id.index()] == HealthStatus::Susceptible {
                statuses[id.index()] = HealthStatus::Infected;
                active_infected.push(id);
            }
        }
        active_infected.sort_unstable();
        let infected_count = active_infected.len() as u32;
        let susceptible_count = (n as u32).saturating_sub(infected_count);

        Ok(Self {
            network,
            params,
            state: NetworkEpidemicState {
                time: 0.0,
                susceptible: susceptible_count,
                exposed: 0,
                infected: infected_count,
                recovered: 0,
                vaccinated: 0,
                isolated: 0,
                total_population: n as u32,
                peak_infected: infected_count,
                total_ever_infected: infected_count,
                transmission_scale: 1.0,
                isolation_rate: 0.0,
                statuses,
                isolated_flags: vec![false; n],
            },
            active_exposed: Vec::new(),
            active_infected,
            scheduled: Vec::new(),
            rng,
            scratch_new_cases: Vec::new(),
        })
    }

    /// Returns the underlying contact network.
    pub fn network(&self) -> &ContactNetwork {
        &self.network
    }

    /// Returns the epidemic parameters.
    pub fn params(&self) -> &NetworkEpidemicParams {
        &self.params
    }

    /// Returns `true` if any exposed or infectious individuals remain.
    pub fn is_active(&self) -> bool {
        self.state.infected > 0 || self.state.exposed > 0
    }

    /// Cheap point query: returns one person's current [`HealthStatus`].
    pub fn status_of(&self, id: PersonId) -> Option<HealthStatus> {
        self.state.statuses.get(id.index()).copied()
    }

    /// Cheap point query: returns whether `id` is currently isolated.
    pub fn is_isolated(&self, id: PersonId) -> bool {
        self.state
            .isolated_flags
            .get(id.index())
            .copied()
            .unwrap_or(false)
    }

    /// Cheap spatial query: sums distance-weighted infection pressure around
    /// `point` within `radius` (useful for coupling to a game character or room).
    pub fn infection_pressure_at(&self, point: Vec3, radius: f64) -> f64 {
        if !radius.is_finite() || radius <= 0.0 {
            return 0.0;
        }
        let r_sq = radius * radius;
        let mut pressure = 0.0;
        for &id in &self.active_infected {
            let Some(pos) = self.network.position(id) else {
                continue;
            };
            let diff = pos - point;
            let d_sq = diff.length_squared();
            if d_sq <= r_sq {
                let weight = 1.0 - float::sqrt(d_sq) / radius;
                let iso_mult = if self.is_isolated(id) {
                    1.0 - self.params.isolation_reduction
                } else {
                    1.0
                };
                pressure += weight * iso_mult * self.state.transmission_scale;
            }
        }
        pressure
    }

    /// Cheap spatial query: returns the nearest individual to `point` and their
    /// Euclidean distance.
    pub fn nearest_person(&self, point: Vec3) -> Option<(PersonId, f64)> {
        let mut best: Option<(PersonId, f64)> = None;
        for (idx, &pos) in self.network.positions().iter().enumerate() {
            let d_sq = (pos - point).length_squared();
            let better = match best {
                None => true,
                Some((_, best_d_sq)) => d_sq < best_d_sq,
            };
            if better {
                best = Some((PersonId::new(idx as u32), d_sq));
            }
        }
        best.map(|(id, d_sq)| (id, float::sqrt(d_sq)))
    }

    /// Fraction of the population ever infected (`total_ever_infected / N`).
    pub fn final_attack_rate(&self) -> f64 {
        f64::from(self.state.total_ever_infected) / f64::from(self.state.total_population)
    }

    /// Estimates the instantaneous effective reproduction number on the network
    /// using Newman's (2002, *Spread of epidemic disease on networks*,
    /// Phys. Rev. E 66, 016128) bond-percolation relation `T * κ * (S / N)`,
    /// where `T = β_eff / (β_eff + γ)` is the continuous-time per-contact
    /// transmissibility and `κ = (<k²> - <k>) / <k>` is the mean excess degree.
    pub fn effective_r(&self) -> f64 {
        let sus_frac = f64::from(self.state.susceptible) / f64::from(self.state.total_population);
        let beta_eff = self.params.beta_per_contact * self.state.transmission_scale;
        let t = beta_eff / (beta_eff + self.params.gamma);
        t * self.network.excess_degree() * sus_frac
    }

    fn apply_action(&mut self, action: InterventionAction) {
        match action {
            InterventionAction::Vaccinate { strategy, coverage } => {
                let target = coverage_to_count(coverage, self.network.person_count());
                let chosen = select_vaccination_targets(
                    &self.network,
                    &self.state.statuses,
                    strategy,
                    target,
                    &mut self.rng,
                );
                for id in chosen {
                    self.vaccinate_person(id);
                }
            }
            InterventionAction::SetDistancing(scale) => {
                if scale.is_finite() {
                    self.state.transmission_scale = float::clamp_f64(scale, 0.0, 10.0);
                }
            }
            InterventionAction::SetIsolationRate(rate) => {
                if rate.is_finite() {
                    let r = float::clamp_f64(rate, 0.0, 1.0);
                    self.state.isolation_rate = r;
                    if r > 0.0 {
                        for idx in 0..self.active_infected.len() {
                            let id = self.active_infected[idx];
                            if !self.state.isolated_flags[id.index()] && self.rng.chance(r) {
                                self.state.isolated_flags[id.index()] = true;
                                self.state.isolated += 1;
                            }
                        }
                    } else {
                        self.state.isolated_flags.fill(false);
                        self.state.isolated = 0;
                    }
                }
            }
        }
    }

    fn vaccinate_person(&mut self, id: PersonId) {
        let idx = id.index();
        if idx < self.state.statuses.len() && self.state.statuses[idx] == HealthStatus::Susceptible
        {
            self.state.statuses[idx] = HealthStatus::Vaccinated;
            self.state.susceptible = self.state.susceptible.saturating_sub(1);
            self.state.vaccinated += 1;
        }
    }

    fn infect_person(&mut self, id: PersonId) {
        let idx = id.index();
        if idx < self.state.statuses.len() && self.state.statuses[idx] == HealthStatus::Susceptible
        {
            self.state.statuses[idx] = HealthStatus::Infected;
            self.state.susceptible = self.state.susceptible.saturating_sub(1);
            self.state.infected += 1;
            self.state.total_ever_infected += 1;
            if self.state.infected > self.state.peak_infected {
                self.state.peak_infected = self.state.infected;
            }
            self.active_infected.push(id);
            self.maybe_isolate(idx);
        }
    }

    fn maybe_isolate(&mut self, idx: usize) {
        if self.state.isolation_rate > 0.0 && self.rng.chance(self.state.isolation_rate) {
            self.state.isolated_flags[idx] = true;
            self.state.isolated += 1;
        }
    }

    fn fire_due_interventions(&mut self) {
        let now = self.state.time;
        let mut idx = 0;
        while idx < self.scheduled.len() {
            if self.scheduled[idx].trigger_time <= now + 1e-12 {
                let due = self.scheduled.remove(idx);
                self.apply_action(due.action);
            } else {
                idx += 1;
            }
        }
    }

    fn collect_transmissions(&mut self, p_trans: f64, p_trans_iso: f64) {
        self.scratch_new_cases.clear();
        for &inf_id in &self.active_infected {
            let p = if self.state.isolated_flags[inf_id.index()] {
                p_trans_iso
            } else {
                p_trans
            };
            if p <= 0.0 {
                continue;
            }
            for &nbr in self.network.contacts(inf_id) {
                if self.state.statuses[nbr.index()] == HealthStatus::Susceptible
                    && self.rng.chance(p)
                {
                    self.scratch_new_cases.push(nbr);
                }
            }
        }
        self.scratch_new_cases.sort_unstable();
        self.scratch_new_cases.dedup();
    }

    fn step_exposed_and_recoveries(&mut self, p_prog: f64, p_rec: f64) -> Vec<PersonId> {
        let mut progressed: Vec<PersonId> = Vec::new();
        if !self.active_exposed.is_empty() && p_prog > 0.0 {
            let mut next_exposed = Vec::with_capacity(self.active_exposed.len());
            for &exp_id in &self.active_exposed {
                if self.rng.chance(p_prog) {
                    progressed.push(exp_id);
                } else {
                    next_exposed.push(exp_id);
                }
            }
            self.active_exposed = next_exposed;
        }

        let mut next_infected = Vec::with_capacity(self.active_infected.len());
        for &inf_id in &self.active_infected {
            let idx = inf_id.index();
            if self.rng.chance(p_rec) {
                self.state.statuses[idx] = HealthStatus::Recovered;
                self.state.infected = self.state.infected.saturating_sub(1);
                self.state.recovered += 1;
                if self.state.isolated_flags[idx] {
                    self.state.isolated_flags[idx] = false;
                    self.state.isolated = self.state.isolated.saturating_sub(1);
                }
            } else {
                next_infected.push(inf_id);
            }
        }
        self.active_infected = next_infected;
        progressed
    }

    fn commit_cases(&mut self, progressed: Vec<PersonId>) {
        for id in progressed {
            let idx = id.index();
            self.state.statuses[idx] = HealthStatus::Infected;
            self.state.exposed = self.state.exposed.saturating_sub(1);
            self.state.infected += 1;
            self.active_infected.push(id);
            self.maybe_isolate(idx);
        }

        let use_seir = self.params.sigma > 0.0;
        let new_cases_len = self.scratch_new_cases.len();
        for i in 0..new_cases_len {
            let id = self.scratch_new_cases[i];
            let idx = id.index();
            if self.state.statuses[idx] != HealthStatus::Susceptible {
                continue;
            }
            self.state.susceptible = self.state.susceptible.saturating_sub(1);
            self.state.total_ever_infected += 1;
            if use_seir {
                self.state.statuses[idx] = HealthStatus::Exposed;
                self.state.exposed += 1;
                self.active_exposed.push(id);
            } else {
                self.state.statuses[idx] = HealthStatus::Infected;
                self.state.infected += 1;
                self.active_infected.push(id);
                self.maybe_isolate(idx);
            }
        }
    }
}

impl Simulation for NetworkEpidemic {
    type State = NetworkEpidemicState;
    type Input = NetworkEpidemicInput;

    fn step(&mut self, dt: Seconds) {
        let dt_val = dt.get();
        if !dt_val.is_finite() || dt_val <= 0.0 {
            return;
        }
        self.fire_due_interventions();
        self.state.time += dt_val;

        if !self.is_active() {
            self.fire_due_interventions();
            return;
        }

        let beta_eff = self.params.beta_per_contact * self.state.transmission_scale;
        let p_trans = if beta_eff > 0.0 {
            1.0 - float::exp(-beta_eff * dt_val)
        } else {
            0.0
        };
        let p_trans_iso = if beta_eff > 0.0 {
            let iso_beta = beta_eff * (1.0 - self.params.isolation_reduction);
            1.0 - float::exp(-iso_beta * dt_val)
        } else {
            0.0
        };
        let p_rec = 1.0 - float::exp(-self.params.gamma * dt_val);
        let p_prog = if self.params.sigma > 0.0 {
            1.0 - float::exp(-self.params.sigma * dt_val)
        } else {
            0.0
        };

        self.collect_transmissions(p_trans, p_trans_iso);
        let progressed = self.step_exposed_and_recoveries(p_prog, p_rec);
        self.commit_cases(progressed);

        if self.state.infected > self.state.peak_infected {
            self.state.peak_infected = self.state.infected;
        }
        self.fire_due_interventions();
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            NetworkEpidemicInput::Vaccinate { strategy, coverage } => {
                self.apply_action(InterventionAction::Vaccinate { strategy, coverage });
            }
            NetworkEpidemicInput::VaccinatePerson(id) => self.vaccinate_person(id),
            NetworkEpidemicInput::InfectPerson(id) => self.infect_person(id),
            NetworkEpidemicInput::SetDistancing(scale) => {
                self.apply_action(InterventionAction::SetDistancing(scale));
            }
            NetworkEpidemicInput::SetIsolationRate(rate) => {
                self.apply_action(InterventionAction::SetIsolationRate(rate));
            }
            NetworkEpidemicInput::IsolatePerson(id, isolated) => {
                let idx = id.index();
                if idx < self.state.isolated_flags.len() {
                    let prev = self.state.isolated_flags[idx];
                    if prev != isolated {
                        self.state.isolated_flags[idx] = isolated;
                        if isolated {
                            self.state.isolated += 1;
                        } else {
                            self.state.isolated = self.state.isolated.saturating_sub(1);
                        }
                    }
                }
            }
            NetworkEpidemicInput::Schedule(timed) => {
                if timed.trigger_time.is_finite() {
                    if timed.trigger_time <= self.state.time + 1e-12 {
                        self.apply_action(timed.action);
                    } else {
                        self.scheduled.push(timed);
                    }
                }
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for NetworkEpidemic {
    type Snapshot = NetworkEpidemicSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        NetworkEpidemicSnapshot {
            params: self.params,
            state: self.state.clone(),
            active_exposed: self.active_exposed.clone(),
            active_infected: self.active_infected.clone(),
            scheduled: self.scheduled.clone(),
            rng: self.rng.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        self.params = snapshot.params;
        self.state = snapshot.state.clone();
        self.active_exposed = snapshot.active_exposed.clone();
        self.active_infected = snapshot.active_infected.clone();
        self.scheduled = snapshot.scheduled.clone();
        self.rng = snapshot.rng.clone();
    }
}
