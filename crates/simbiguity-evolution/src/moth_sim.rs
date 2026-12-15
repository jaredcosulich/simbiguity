//! [`PepperedMoth`] woodland population simulator implementing
//! [`Simulation`] and [`Snapshot`].

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float::floor;

use crate::binomial::sample_binomial;
use crate::camouflage::{
    bark_lightness_from_soot, camouflage_fitness, predation_survival, MothMorph, PredatorModel,
};
use crate::error::EvolutionError;
use crate::selection::{deterministic_step, Mutation};

/// Observable state of a [`PepperedMoth`] woodland population.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PepperedMothState {
    /// Elapsed generations.
    pub generation: u64,
    /// Frequency `p` of the dark *carbonaria* allele `C`.
    pub carbonaria_allele: f64,
    /// Phenotype frequency of dark melanic moths (`p² + 2p(1−p)` under
    /// complete dominance).
    pub melanic_phenotype: f64,
    /// Current bark lightness `L_bark ∈ [0, 1]`.
    pub bark_lightness: f64,
    /// Per-generation survival of *typica* on the current bark.
    pub survival_typica: f64,
    /// Per-generation survival of *carbonaria* on the current bark.
    pub survival_carbonaria: f64,
    /// Effective selection coefficient `s` against *typica* (negative when
    /// *typica* is favoured on pale bark).
    pub selection_against_typica: f64,
}

/// External inputs accepted by [`PepperedMoth`] via [`Simulation::apply`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PepperedMothInput {
    /// Sets bark lightness directly (`0..=1`).
    SetBarkLightness(f64),
    /// Sets bark lightness from a soot index (`0..=1`).
    SetSoot(f64),
    /// Updates avian predator parameters.
    SetPredator(PredatorModel),
    /// Sets dominance of *carbonaria* (`0..=1`, default `1.0`).
    SetDominance(f64),
}

/// Complete save/restore snapshot of [`PepperedMoth`].
#[derive(Debug, Clone, PartialEq)]
pub struct PepperedMothSnapshot {
    n: Option<u32>,
    p: f64,
    bark_lightness: f64,
    predator: PredatorModel,
    dominance: f64,
    mutation: Mutation,
    generation: u64,
    gen_accumulator: f64,
    rng: Rng,
    state_cache: PepperedMothState,
}

/// Woodland population of peppered moths (*Biston betularia*) evolving under
/// bark-camouflage predation, optional mutation, and optional Wright-Fisher
/// genetic drift (`n = Some(N)`).
#[derive(Debug, Clone, PartialEq)]
pub struct PepperedMoth {
    /// Finite diploid population size `N`, or `None` for deterministic infinite `N`.
    n: Option<u32>,
    p: f64,
    bark_lightness: f64,
    predator: PredatorModel,
    dominance: f64,
    mutation: Mutation,
    generation: u64,
    gen_accumulator: f64,
    rng: Rng,
    state_cache: PepperedMothState,
}

impl PepperedMoth {
    /// Creates a new peppered moth population starting at *carbonaria* allele
    /// frequency `p0` on bark of reflectance `bark_lightness`.
    pub fn new(
        n: Option<u32>,
        p0: f64,
        bark_lightness: f64,
        predator: PredatorModel,
        dominance: f64,
        mutation: Mutation,
        seed: u64,
    ) -> Result<Self, EvolutionError> {
        if let Some(size) = n {
            if size == 0 {
                return Err(EvolutionError::InvalidPopulationSize);
            }
        }
        if !p0.is_finite() || !(0.0..=1.0).contains(&p0) {
            return Err(EvolutionError::InvalidFrequency {
                name: "p0",
                value: p0,
            });
        }
        if !bark_lightness.is_finite() || !(0.0..=1.0).contains(&bark_lightness) {
            return Err(EvolutionError::InvalidFrequency {
                name: "bark_lightness",
                value: bark_lightness,
            });
        }
        let predator = PredatorModel::new(predator.max_mortality, predator.discrimination)?;
        if !dominance.is_finite() || !(0.0..=1.0).contains(&dominance) {
            return Err(EvolutionError::InvalidParameter {
                name: "dominance",
                value: dominance,
            });
        }
        let mutation = Mutation::new(mutation.forward, mutation.backward)?;

        let mut sim = Self {
            n,
            p: p0,
            bark_lightness,
            predator,
            dominance,
            mutation,
            generation: 0,
            gen_accumulator: 0.0,
            rng: Rng::new(seed),
            state_cache: PepperedMothState {
                generation: 0,
                carbonaria_allele: p0,
                melanic_phenotype: 0.0,
                bark_lightness,
                survival_typica: 1.0,
                survival_carbonaria: 1.0,
                selection_against_typica: 0.0,
            },
        };
        sim.refresh_state();
        Ok(sim)
    }

    /// Advances the moth population by one generation.
    pub fn step_generation(&mut self) {
        let fitness = camouflage_fitness(self.bark_lightness, self.predator, self.dominance);
        let p_det = deterministic_step(self.p, fitness, self.mutation);
        self.p = match self.n {
            None => p_det,
            Some(size) => {
                let two_n = size.saturating_mul(2);
                let count = sample_binomial(&mut self.rng, two_n, p_det);
                f64::from(count) / f64::from(two_n)
            }
        };
        self.generation = self.generation.saturating_add(1);
        self.refresh_state();
    }

    /// Advances the population by `generations` generations.
    pub fn step_generations(&mut self, generations: u64) {
        for _ in 0..generations {
            self.step_generation();
        }
    }

    /// Sets the bark lightness `L_bark ∈ [0, 1]` and refreshes derived fitnesses.
    pub fn set_bark_lightness(&mut self, bark_lightness: f64) -> Result<(), EvolutionError> {
        if !bark_lightness.is_finite() || !(0.0..=1.0).contains(&bark_lightness) {
            return Err(EvolutionError::InvalidFrequency {
                name: "bark_lightness",
                value: bark_lightness,
            });
        }
        self.bark_lightness = bark_lightness;
        self.refresh_state();
        Ok(())
    }

    /// Sets the predator parameters.
    pub fn set_predator(&mut self, predator: PredatorModel) -> Result<(), EvolutionError> {
        self.predator = PredatorModel::new(predator.max_mortality, predator.discrimination)?;
        self.refresh_state();
        Ok(())
    }

    /// Sets dominance of *carbonaria* (`0..=1`).
    pub fn set_dominance(&mut self, dominance: f64) -> Result<(), EvolutionError> {
        if !dominance.is_finite() || !(0.0..=1.0).contains(&dominance) {
            return Err(EvolutionError::InvalidParameter {
                name: "dominance",
                value: dominance,
            });
        }
        self.dominance = dominance;
        self.refresh_state();
        Ok(())
    }

    /// Sets finite diploid population size (`Some(N)`) or deterministic mode (`None`).
    pub fn set_population_size(&mut self, n: Option<u32>) -> Result<(), EvolutionError> {
        if let Some(size) = n {
            if size == 0 {
                return Err(EvolutionError::InvalidPopulationSize);
            }
        }
        self.n = n;
        Ok(())
    }

    /// Current *carbonaria* allele frequency `p`.
    pub fn carbonaria_allele(&self) -> f64 {
        self.p
    }

    /// Current melanic phenotype frequency (`p² + 2p(1 − p)` for dominant
    /// *carbonaria*, interpolating with `dominance`).
    pub fn melanic_phenotype(&self) -> f64 {
        self.state_cache.melanic_phenotype
    }

    /// Current bark lightness `L_bark`.
    pub fn bark_lightness(&self) -> f64 {
        self.bark_lightness
    }

    /// Current generation number.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Bit-exact 64-bit FNV-1a fingerprint of the moth simulation state.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |hash: &mut u64, word: u64| {
            for b in word.to_le_bytes() {
                *hash ^= u64::from(b);
                *hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        };
        mix(&mut h, u64::from(self.n.unwrap_or(0)));
        mix(&mut h, self.generation);
        mix(&mut h, self.p.to_bits());
        mix(&mut h, self.bark_lightness.to_bits());
        mix(&mut h, self.predator.max_mortality.to_bits());
        mix(&mut h, self.predator.discrimination.to_bits());
        mix(&mut h, self.dominance.to_bits());
        h
    }

    fn refresh_state(&mut self) {
        let p = self.p.clamp(0.0, 1.0);
        let q = 1.0 - p;
        let melanic = p * p + 2.0 * p * q * self.dominance;
        let s_typ = predation_survival(self.bark_lightness, MothMorph::Typica, self.predator);
        let s_carb = predation_survival(self.bark_lightness, MothMorph::Carbonaria, self.predator);
        self.state_cache = PepperedMothState {
            generation: self.generation,
            carbonaria_allele: p,
            melanic_phenotype: melanic.clamp(0.0, 1.0),
            bark_lightness: self.bark_lightness,
            survival_typica: s_typ,
            survival_carbonaria: s_carb,
            selection_against_typica: 1.0 - s_typ / s_carb,
        };
    }
}

impl Simulation for PepperedMoth {
    type State = PepperedMothState;
    type Input = PepperedMothInput;

    fn step(&mut self, dt: Seconds) {
        let dt_s = dt.get();
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return;
        }
        self.gen_accumulator += dt_s;
        let whole = floor(self.gen_accumulator) as u64;
        if whole > 0 {
            self.gen_accumulator -= whole as f64;
            self.step_generations(whole);
        }
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            PepperedMothInput::SetBarkLightness(l) => {
                let _ = self.set_bark_lightness(l);
            }
            PepperedMothInput::SetSoot(s) => {
                let _ = self.set_bark_lightness(bark_lightness_from_soot(s));
            }
            PepperedMothInput::SetPredator(pred) => {
                let _ = self.set_predator(pred);
            }
            PepperedMothInput::SetDominance(h) => {
                let _ = self.set_dominance(h);
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state_cache
    }
}

impl Snapshot for PepperedMoth {
    type Snapshot = PepperedMothSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        PepperedMothSnapshot {
            n: self.n,
            p: self.p,
            bark_lightness: self.bark_lightness,
            predator: self.predator,
            dominance: self.dominance,
            mutation: self.mutation,
            generation: self.generation,
            gen_accumulator: self.gen_accumulator,
            rng: self.rng.clone(),
            state_cache: self.state_cache,
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        self.n = snapshot.n;
        self.p = snapshot.p;
        self.bark_lightness = snapshot.bark_lightness;
        self.predator = snapshot.predator;
        self.dominance = snapshot.dominance;
        self.mutation = snapshot.mutation;
        self.generation = snapshot.generation;
        self.gen_accumulator = snapshot.gen_accumulator;
        self.rng = snapshot.rng.clone();
        self.state_cache = snapshot.state_cache;
    }
}
