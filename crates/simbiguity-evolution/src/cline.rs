//! Spatial clines across a 1D stepping-stone chain of demes linked by
//! nearest-neighbour migration `m` (dispersal scale `σ = √m` demes per
//! generation) and spatially varying selection.
//!
//! At migration-selection balance across an environmental step (e.g. sooty city
//! beside clean countryside), the cline width scales as `σ / √s`
//! (Haldane 1948; Slatkin 1973).

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float::{floor, sqrt};

use crate::binomial::sample_binomial;
pub use crate::cline_theory::{step_cline_frequency, step_cline_width};
use crate::error::EvolutionError;
use crate::selection::{deterministic_step, Fitness, Mutation};

/// Observable summary of a 1D stepping-stone [`Cline`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClineState {
    /// Current generation number.
    pub generation: u64,
    /// Number of demes in the chain.
    pub deme_count: usize,
    /// Nearest-neighbour total migration rate `m` (`σ = √m`).
    pub migration: f64,
    /// Inverse maximum spatial slope `w = 1 / max_i |p_i − p_{i+1}|`, in demes.
    pub width_demes: f64,
    /// Mean allele `A` frequency across all demes.
    pub mean_frequency: f64,
}

/// External inputs accepted by [`Cline`] via [`Simulation::apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum ClineInput {
    /// Updates total nearest-neighbour migration rate `m ∈ [0, 0.5]`.
    SetMigration(f64),
    /// Replaces per-deme diploid fitnesses (length must match `deme_count`).
    SetFitnessPerDeme(Vec<Fitness>),
}

/// Bit-exact save/restore snapshot of a [`Cline`].
#[derive(Debug, Clone, PartialEq)]
pub struct ClineSnapshot {
    demes: Vec<f64>,
    fitness_per_deme: Vec<Fitness>,
    migration: f64,
    deme_n: Option<u32>,
    mutation: Mutation,
    generation: u64,
    gen_accumulator: f64,
    rng: Rng,
    state_cache: ClineState,
}

/// 1D stepping-stone chain of demes with nearest-neighbour migration,
/// per-deme diploid selection, optional mutation, and optional finite-`N`
/// Wright-Fisher drift.
#[derive(Debug, Clone, PartialEq)]
pub struct Cline {
    demes: Vec<f64>,
    scratch: Vec<f64>,
    fitness_per_deme: Vec<Fitness>,
    migration: f64,
    deme_n: Option<u32>,
    mutation: Mutation,
    generation: u64,
    gen_accumulator: f64,
    rng: Rng,
    state_cache: ClineState,
}

impl Cline {
    /// Creates a spatial cline from explicit initial per-deme frequencies and
    /// per-deme diploid fitnesses.
    ///
    /// `migration` is the total fraction `m ∈ [0, 0.5]` of each deme replaced
    /// by nearest neighbours (`m/2` from the left, `m/2` from the right, with
    /// reflecting boundaries), giving single-generation dispersal standard
    /// deviation `σ = √m` demes.
    pub fn new(
        initial_demes: Vec<f64>,
        fitness_per_deme: Vec<Fitness>,
        migration: f64,
        deme_n: Option<u32>,
        mutation: Mutation,
        seed: u64,
    ) -> Result<Self, EvolutionError> {
        if initial_demes.len() < 2 {
            return Err(EvolutionError::InvalidDemeCount);
        }
        if fitness_per_deme.len() != initial_demes.len() {
            return Err(EvolutionError::InvalidParameter {
                name: "fitness_per_deme.len",
                value: fitness_per_deme.len() as f64,
            });
        }
        if !migration.is_finite() || !(0.0..=0.5).contains(&migration) {
            return Err(EvolutionError::InvalidParameter {
                name: "migration",
                value: migration,
            });
        }
        if let Some(size) = deme_n {
            if size == 0 {
                return Err(EvolutionError::InvalidPopulationSize);
            }
        }
        for &p in &initial_demes {
            if !p.is_finite() || !(0.0..=1.0).contains(&p) {
                return Err(EvolutionError::InvalidFrequency {
                    name: "initial_deme_p",
                    value: p,
                });
            }
        }
        let mut validated_fit = Vec::with_capacity(fitness_per_deme.len());
        for f in fitness_per_deme {
            validated_fit.push(Fitness::new(f.w_dom, f.w_het, f.w_rec)?);
        }
        let mutation = Mutation::new(mutation.forward, mutation.backward)?;
        let len = initial_demes.len();
        let mut cline = Self {
            demes: initial_demes,
            scratch: vec![0.0; len],
            fitness_per_deme: validated_fit,
            migration,
            deme_n,
            mutation,
            generation: 0,
            gen_accumulator: 0.0,
            rng: Rng::new(seed),
            state_cache: ClineState {
                generation: 0,
                deme_count: len,
                migration,
                width_demes: 0.0,
                mean_frequency: 0.5,
            },
        };
        cline.refresh_state();
        Ok(cline)
    }

    /// Convenience constructor for a symmetric environmental step: the left
    /// half of the chain favours allele `A` with genic selection `+s`
    /// (`1 + s, 1, 1 − s`) and the right half favours allele `a` with `-s`
    /// (`1 − s, 1, 1 + s`).
    pub fn step_environment(
        num_demes: usize,
        migration: f64,
        s: f64,
        deme_n: Option<u32>,
        seed: u64,
    ) -> Result<Self, EvolutionError> {
        if num_demes < 2 {
            return Err(EvolutionError::InvalidDemeCount);
        }
        if !s.is_finite() || s <= 0.0 || s >= 1.0 {
            return Err(EvolutionError::InvalidParameter {
                name: "s",
                value: s,
            });
        }
        let split = num_demes / 2;
        let fit_left = Fitness::new(1.0 + s, 1.0, 1.0 - s)?;
        let fit_right = Fitness::new(1.0 - s, 1.0, 1.0 + s)?;
        let mut initial = Vec::with_capacity(num_demes);
        let mut fitness = Vec::with_capacity(num_demes);
        for i in 0..num_demes {
            if i < split {
                initial.push(0.9);
                fitness.push(fit_left);
            } else {
                initial.push(0.1);
                fitness.push(fit_right);
            }
        }
        Self::new(initial, fitness, migration, deme_n, Mutation::none(), seed)
    }

    /// Advances every deme by one generation: nearest-neighbour migration
    /// (reflecting boundaries), then local diploid selection + mutation, then
    /// optional Wright-Fisher binomial sampling.
    pub fn step_generation(&mut self) {
        let len = self.demes.len();
        let half_m = 0.5 * self.migration;

        for i in 0..len {
            let p_c = self.demes[i];
            let p_l = if i > 0 { self.demes[i - 1] } else { p_c };
            let p_r = if i + 1 < len { self.demes[i + 1] } else { p_c };
            let p_mig = (1.0 - self.migration) * p_c + half_m * (p_l + p_r);
            let p_det = deterministic_step(p_mig, self.fitness_per_deme[i], self.mutation);
            self.scratch[i] = match self.deme_n {
                None => p_det,
                Some(size) => {
                    let two_n = size.saturating_mul(2);
                    let count = sample_binomial(&mut self.rng, two_n, p_det);
                    f64::from(count) / f64::from(two_n)
                }
            };
        }
        self.demes.copy_from_slice(&self.scratch);
        self.generation = self.generation.saturating_add(1);
        self.refresh_state();
    }

    /// Advances the cline by `generations` generations.
    pub fn step_generations(&mut self, generations: u64) {
        for _ in 0..generations {
            self.step_generation();
        }
    }

    /// Current allele `A` frequency in `deme`.
    pub fn cline_frequency(&self, deme: usize) -> f64 {
        self.demes.get(deme).copied().unwrap_or(0.0)
    }

    /// Slice of current allele frequencies across all demes.
    pub fn frequencies(&self) -> &[f64] {
        &self.demes
    }

    /// Number of demes in the chain.
    pub fn deme_count(&self) -> usize {
        self.demes.len()
    }

    /// Dispersal scale `σ = √m` in demes per generation.
    pub fn dispersal_sigma(&self) -> f64 {
        sqrt(self.migration)
    }

    /// Cline width `w = 1 / max_i |p_i − p_{i+1}|` (in demes), the standard
    /// inverse maximum slope measure (Slatkin 1973).
    pub fn cline_width(&self) -> f64 {
        let mut max_slope = 0.0_f64;
        for pair in self.demes.windows(2) {
            let slope = (pair[0] - pair[1]).abs();
            if slope > max_slope {
                max_slope = slope;
            }
        }
        if max_slope <= 1e-12 {
            self.demes.len() as f64
        } else {
            1.0 / max_slope
        }
    }

    /// Updates nearest-neighbour migration rate `m ∈ [0, 0.5]`.
    pub fn set_migration(&mut self, migration: f64) -> Result<(), EvolutionError> {
        if !migration.is_finite() || !(0.0..=0.5).contains(&migration) {
            return Err(EvolutionError::InvalidParameter {
                name: "migration",
                value: migration,
            });
        }
        self.migration = migration;
        self.refresh_state();
        Ok(())
    }

    /// Replaces the per-deme fitness vector.
    pub fn set_fitness_per_deme(&mut self, fitness: Vec<Fitness>) -> Result<(), EvolutionError> {
        if fitness.len() != self.demes.len() {
            return Err(EvolutionError::InvalidParameter {
                name: "fitness_per_deme.len",
                value: fitness.len() as f64,
            });
        }
        let mut validated = Vec::with_capacity(fitness.len());
        for f in fitness {
            validated.push(Fitness::new(f.w_dom, f.w_het, f.w_rec)?);
        }
        self.fitness_per_deme = validated;
        Ok(())
    }

    /// Current generation number.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Bit-exact 64-bit FNV-1a fingerprint of the cline state.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |hash: &mut u64, word: u64| {
            for b in word.to_le_bytes() {
                *hash ^= u64::from(b);
                *hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        };
        mix(&mut h, self.generation);
        mix(&mut h, self.migration.to_bits());
        for &p in &self.demes {
            mix(&mut h, p.to_bits());
        }
        h
    }

    fn refresh_state(&mut self) {
        let sum: f64 = self.demes.iter().copied().sum();
        let mean = if self.demes.is_empty() {
            0.0
        } else {
            sum / (self.demes.len() as f64)
        };
        self.state_cache = ClineState {
            generation: self.generation,
            deme_count: self.demes.len(),
            migration: self.migration,
            width_demes: self.cline_width(),
            mean_frequency: mean,
        };
    }
}

impl Simulation for Cline {
    type State = ClineState;
    type Input = ClineInput;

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
            ClineInput::SetMigration(m) => {
                let _ = self.set_migration(m);
            }
            ClineInput::SetFitnessPerDeme(f) => {
                let _ = self.set_fitness_per_deme(f);
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state_cache
    }
}

impl Snapshot for Cline {
    type Snapshot = ClineSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        ClineSnapshot {
            demes: self.demes.clone(),
            fitness_per_deme: self.fitness_per_deme.clone(),
            migration: self.migration,
            deme_n: self.deme_n,
            mutation: self.mutation,
            generation: self.generation,
            gen_accumulator: self.gen_accumulator,
            rng: self.rng.clone(),
            state_cache: self.state_cache,
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        self.demes = snapshot.demes.clone();
        self.scratch.resize(self.demes.len(), 0.0);
        self.fitness_per_deme = snapshot.fitness_per_deme.clone();
        self.migration = snapshot.migration;
        self.deme_n = snapshot.deme_n;
        self.mutation = snapshot.mutation;
        self.generation = snapshot.generation;
        self.gen_accumulator = snapshot.gen_accumulator;
        self.rng = snapshot.rng.clone();
        self.state_cache = snapshot.state_cache;
    }
}
