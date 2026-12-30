//! Exact stochastic continuous-time Markov chain SIR (Gillespie / modified
//! next-reaction method) for finite populations, seeded via [`simbiguity_core::Rng`].
//!
//! Unlike the deterministic ODE, a small town can experience **stochastic
//! fade-out** even when `R0 > 1`: starting from a single case, the first event
//! can be a recovery (probability `1 / (1 + R0)` for a large susceptible pool),
//! extinguishing the outbreak immediately.

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;

use crate::error::EpidemicsError;

/// Parameters for a stochastic [`GillespieSir`] model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GillespieSirParams {
    /// Per-capita transmission rate `beta` (same units as `gamma`).
    pub beta: f64,
    /// Per-capita recovery rate `gamma`.
    pub gamma: f64,
    /// Discrete population size `N = S + I + R`.
    pub population: u32,
}

impl GillespieSirParams {
    /// Creates validated Gillespie SIR parameters.
    pub fn new(beta: f64, gamma: f64, population: u32) -> Result<Self, EpidemicsError> {
        if !beta.is_finite() || beta < 0.0 {
            return Err(EpidemicsError::InvalidParameter("beta"));
        }
        if !gamma.is_finite() || gamma <= 0.0 {
            return Err(EpidemicsError::InvalidParameter("gamma"));
        }
        if population == 0 {
            return Err(EpidemicsError::EmptyPopulation);
        }
        Ok(Self {
            beta,
            gamma,
            population,
        })
    }

    /// Creates Gillespie SIR parameters from `R0`, recovery rate `gamma`, and `population`.
    pub fn from_r0(r0: f64, gamma: f64, population: u32) -> Result<Self, EpidemicsError> {
        if !r0.is_finite() || r0 < 0.0 {
            return Err(EpidemicsError::InvalidParameter("r0"));
        }
        Self::new(r0 * gamma, gamma, population)
    }

    /// Basic reproduction number `R0 = beta / gamma`.
    pub fn r0(&self) -> f64 {
        self.beta / self.gamma
    }

    /// Analytic Whittle (1955) branching-process probability that a stochastic
    /// SIR outbreak starting from `initial_infected` cases fades out early
    /// (a minor outbreak) in a large susceptible population:
    /// `min(1, 1 / R0)^initial_infected`.
    ///
    /// For `R0 <= 1` every outbreak is subcritical and returns `1.0`. For
    /// `initial_infected == 0`, returns `1.0`.
    pub fn minor_outbreak_probability(&self, initial_infected: u32) -> f64 {
        let r0 = self.r0();
        if r0 <= 1.0 || initial_infected == 0 {
            return 1.0;
        }
        let mut base = 1.0 / r0;
        let mut exp = initial_infected;
        let mut result = 1.0;
        while exp > 0 {
            if exp & 1 == 1 {
                result *= base;
            }
            exp >>= 1;
            if exp > 0 {
                base *= base;
            }
        }
        result
    }
}

/// Observable state of a [`GillespieSir`] stochastic epidemic.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GillespieState {
    /// Elapsed simulation time.
    pub time: f64,
    /// Discrete number of susceptible individuals.
    pub susceptible: u32,
    /// Discrete number of currently infected individuals.
    pub infected: u32,
    /// Discrete number of recovered or vaccinated individuals.
    pub recovered: u32,
    /// Total population `N = S + I + R`.
    pub total_population: u32,
    /// Highest infected count reached so far.
    pub peak_infected: u32,
    /// Cumulative number of stochastic transition events fired.
    pub events: u64,
    /// Current transmission multiplier from distancing.
    pub transmission_scale: f64,
}

/// External inputs applied to a [`GillespieSir`] simulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GillespieInput {
    /// Scales transmission by a factor in `[0, 10]` (e.g. `0.5` halves transmission).
    SetTransmissionScale(f64),
    /// Moves up to `count` currently susceptible individuals directly to recovered (immune).
    VaccinateCount(u32),
    /// Moves up to `count` currently susceptible individuals into infected.
    InfectCount(u32),
}

/// Exact stochastic SIR process stepped through the fixed-step [`Simulation`]
/// contract via Gibson–Bruck's modified next-reaction method.
#[derive(Debug, Clone, PartialEq)]
pub struct GillespieSir {
    params: GillespieSirParams,
    state: GillespieState,
    rng: Rng,
    /// Unit-exponential (`Exp(1)`) budget remaining until the next reaction fires.
    remaining_exp: f64,
}

fn draw_unit_exp(rng: &mut Rng) -> f64 {
    // 1.0 - [0, 1) lies strictly in (0, 1], so ln never sees zero.
    let u = 1.0 - rng.next_f64();
    -float::ln(u)
}

impl GillespieSir {
    /// Creates a seeded stochastic SIR simulation with `initial_infected` cases.
    pub fn new(
        params: GillespieSirParams,
        initial_infected: u32,
        seed: u64,
    ) -> Result<Self, EpidemicsError> {
        Self::with_rng(params, initial_infected, 0, Rng::new(seed))
    }

    /// Creates a stochastic SIR simulation with explicit initial recovered count
    /// and a caller-supplied [`Rng`].
    pub fn with_rng(
        params: GillespieSirParams,
        initial_infected: u32,
        initial_recovered: u32,
        mut rng: Rng,
    ) -> Result<Self, EpidemicsError> {
        let total = u64::from(initial_infected) + u64::from(initial_recovered);
        if total > u64::from(params.population) {
            return Err(EpidemicsError::InvalidParameter("initial_counts"));
        }
        let susceptible = params.population - initial_infected - initial_recovered;
        let remaining_exp = draw_unit_exp(&mut rng);
        Ok(Self {
            params,
            state: GillespieState {
                time: 0.0,
                susceptible,
                infected: initial_infected,
                recovered: initial_recovered,
                total_population: params.population,
                peak_infected: initial_infected,
                events: 0,
                transmission_scale: 1.0,
            },
            rng,
            remaining_exp,
        })
    }

    /// Returns the model parameters.
    pub fn params(&self) -> &GillespieSirParams {
        &self.params
    }

    /// Returns `true` when zero infected individuals remain.
    pub fn is_extinct(&self) -> bool {
        self.state.infected == 0
    }

    /// Returns the cumulative fraction recovered `R / N`.
    pub fn attack_rate(&self) -> f64 {
        f64::from(self.state.recovered) / f64::from(self.state.total_population)
    }

    /// Returns the instantaneous effective reproduction number.
    pub fn effective_r(&self) -> f64 {
        let beta_eff = self.params.beta * self.state.transmission_scale;
        (beta_eff / self.params.gamma)
            * (f64::from(self.state.susceptible) / f64::from(self.state.total_population))
    }

    fn propensities(&self) -> (f64, f64) {
        if self.state.infected == 0 {
            return (0.0, 0.0);
        }
        let beta_eff = self.params.beta * self.state.transmission_scale;
        let n = f64::from(self.state.total_population);
        let inf = beta_eff * f64::from(self.state.susceptible) * f64::from(self.state.infected) / n;
        let rec = self.params.gamma * f64::from(self.state.infected);
        (inf, rec)
    }
}

impl Simulation for GillespieSir {
    type State = GillespieState;
    type Input = GillespieInput;

    fn step(&mut self, dt: Seconds) {
        let mut dt_rem = dt.get();
        if !dt_rem.is_finite() || dt_rem <= 0.0 {
            return;
        }
        let target_time = self.state.time + dt_rem;

        // Guard against pathological infinite loops on zero-wait draws.
        let max_events = u64::from(self.state.total_population)
            .saturating_mul(4)
            .max(16);
        let mut fired_this_step = 0u64;

        while dt_rem > 0.0 && fired_this_step < max_events {
            let (a_inf, a_rec) = self.propensities();
            let a_tot = a_inf + a_rec;
            if a_tot <= 0.0 {
                self.state.time = target_time;
                break;
            }
            let wait = self.remaining_exp / a_tot;
            if wait <= dt_rem {
                self.state.time += wait;
                dt_rem -= wait;
                if self.rng.next_f64() * a_tot < a_inf && self.state.susceptible > 0 {
                    self.state.susceptible -= 1;
                    self.state.infected += 1;
                    if self.state.infected > self.state.peak_infected {
                        self.state.peak_infected = self.state.infected;
                    }
                } else if self.state.infected > 0 {
                    self.state.infected -= 1;
                    self.state.recovered += 1;
                }
                self.state.events += 1;
                fired_this_step += 1;
                self.remaining_exp = draw_unit_exp(&mut self.rng);
            } else {
                self.remaining_exp -= a_tot * dt_rem;
                self.state.time = target_time;
                break;
            }
        }
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            GillespieInput::SetTransmissionScale(scale) => {
                if scale.is_finite() {
                    self.state.transmission_scale = float::clamp_f64(scale, 0.0, 10.0);
                }
            }
            GillespieInput::VaccinateCount(count) => {
                let moved = count.min(self.state.susceptible);
                self.state.susceptible -= moved;
                self.state.recovered += moved;
            }
            GillespieInput::InfectCount(count) => {
                let moved = count.min(self.state.susceptible);
                self.state.susceptible -= moved;
                self.state.infected += moved;
                if self.state.infected > self.state.peak_infected {
                    self.state.peak_infected = self.state.infected;
                }
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for GillespieSir {
    type Snapshot = GillespieSir;

    fn snapshot(&self) -> Self::Snapshot {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `GillespieSirParams` validates rates and population and computes `r0`.
    #[test]
    fn gillespie_params_validation() {
        assert_eq!(
            GillespieSirParams::new(-0.1, 0.2, 50),
            Err(EpidemicsError::InvalidParameter("beta"))
        );
        assert_eq!(
            GillespieSirParams::new(0.4, 0.0, 50),
            Err(EpidemicsError::InvalidParameter("gamma"))
        );
        assert_eq!(
            GillespieSirParams::new(0.4, 0.2, 0),
            Err(EpidemicsError::EmptyPopulation)
        );
        assert_eq!(
            GillespieSirParams::from_r0(-1.0, 0.2, 50),
            Err(EpidemicsError::InvalidParameter("r0"))
        );
        let p = GillespieSirParams::from_r0(2.4, 0.2, 100).unwrap();
        assert!((p.r0() - 2.4).abs() < 1e-12);
    }

    /// `GillespieSirParams::minor_outbreak_probability` returns `1.0` for `R0 <= 1`
    /// and `initial_infected == 0`, and exact `(1 / R0)^initial_infected` for `R0 > 1`.
    #[test]
    fn gillespie_minor_outbreak_probability_formula() {
        for &r0 in &[0.0, 0.8, 1.0] {
            let p = GillespieSirParams::from_r0(r0, 0.2, 1_000).unwrap();
            for i0 in [0, 1, 2, 5] {
                assert_eq!(p.minor_outbreak_probability(i0), 1.0);
            }
        }

        let p2 = GillespieSirParams::from_r0(2.0, 0.2, 1_000).unwrap();
        assert_eq!(p2.minor_outbreak_probability(0), 1.0);
        assert!((p2.minor_outbreak_probability(1) - 0.5).abs() < 1e-15);
        assert!((p2.minor_outbreak_probability(2) - 0.25).abs() < 1e-15);
        assert!((p2.minor_outbreak_probability(3) - 0.125).abs() < 1e-15);
        assert!((p2.minor_outbreak_probability(10) - (1.0 / 1024.0)).abs() < 1e-15);

        let p15 = GillespieSirParams::from_r0(1.5, 0.2, 1_000).unwrap();
        assert_eq!(p15.minor_outbreak_probability(0), 1.0);
        assert!((p15.minor_outbreak_probability(1) - (2.0 / 3.0)).abs() < 1e-15);
        assert!((p15.minor_outbreak_probability(2) - (4.0 / 9.0)).abs() < 1e-15);
        assert!((p15.minor_outbreak_probability(3) - (8.0 / 27.0)).abs() < 1e-15);
    }

    /// `GillespieSir` handles inputs, extinction, conservation, and bit-exact snapshots.
    #[test]
    fn gillespie_inputs_extinction_and_snapshot() {
        let p = GillespieSirParams::from_r0(2.5, 0.2, 100).unwrap();
        assert_eq!(
            GillespieSir::with_rng(p, 80, 30, Rng::new(1)),
            Err(EpidemicsError::InvalidParameter("initial_counts"))
        );

        let mut sim = GillespieSir::new(p, 5, 42).unwrap();
        assert_eq!(sim.params(), &p);
        assert!(!sim.is_extinct());
        assert!(sim.effective_r() > 2.0);
        sim.step(Seconds(0.0));
        assert_eq!(sim.state().time, 0.0);

        sim.apply(GillespieInput::VaccinateCount(20));
        assert_eq!(sim.state().recovered, 20);
        sim.apply(GillespieInput::InfectCount(3));
        assert_eq!(sim.state().infected, 8);
        sim.apply(GillespieInput::SetTransmissionScale(0.5));
        assert!((sim.state().transmission_scale - 0.5).abs() < 1e-12);

        let snap = sim.snapshot();
        for _ in 0..200 {
            sim.step(Seconds(0.5));
        }
        assert!(sim.is_extinct());
        assert!(sim.attack_rate() >= 0.2);
        assert_eq!(
            sim.state().susceptible + sim.state().infected + sim.state().recovered,
            100
        );
        // Stepping after extinction advances time cleanly without events.
        let prev_events = sim.state().events;
        sim.step(Seconds(2.0));
        assert_eq!(sim.state().events, prev_events);

        sim.restore(&snap);
        assert_eq!(sim, snap);
    }
}
