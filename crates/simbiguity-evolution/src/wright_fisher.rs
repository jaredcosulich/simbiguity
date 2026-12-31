//! Exact, seeded Wright-Fisher population simulator with multi-line replicate
//! stepping, fixation/loss bookkeeping, conditional fixation times, and
//! bit-exact [`Simulation`] / [`Snapshot`] support.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float::floor;

use crate::binomial::{sample_binomial, BinomialSampler};
use crate::error::EvolutionError;
use crate::selection::{deterministic_step, Fitness, Mutation};

/// Observable summary of a [`Population`] replicate ensemble.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PopulationState {
    /// Current generation number.
    pub generation: u64,
    /// Diploid population size `N` (`2N` allele copies per line).
    pub n: u32,
    /// Number of independent replicate lines.
    pub line_count: usize,
    /// Mean allele `A` frequency across all lines.
    pub mean_frequency: f64,
    /// Number of lines currently fixed for allele `A` (`count == 2N`).
    pub fixed_count: usize,
    /// Number of lines currently having lost allele `A` (`count == 0`).
    pub lost_count: usize,
    /// Number of lines still segregating (`0 < count < 2N`).
    pub polymorphic_count: usize,
}

/// External inputs accepted by [`Population`] via [`Simulation::apply`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PopulationInput {
    /// Updates genotype fitnesses.
    SetFitness(Fitness),
    /// Updates two-way mutation rates.
    SetMutation(Mutation),
}

/// Bit-exact save/restore snapshot of a [`Population`], including its [`Rng`].
#[derive(Debug, Clone, PartialEq)]
pub struct PopulationSnapshot {
    n: u32,
    lines: Vec<u32>,
    fixed_at: Vec<Option<u64>>,
    lost_at: Vec<Option<u64>>,
    fitness: Fitness,
    mutation: Mutation,
    generation: u64,
    gen_accumulator: f64,
    rng: Rng,
    state_cache: PopulationState,
}

/// Exact Wright-Fisher simulator stepping one or many replicate diploid
/// populations (`2N` allele copies each) in a flat `Vec<u32>`.
#[derive(Debug, Clone, PartialEq)]
pub struct Population {
    /// Diploid population size `N`.
    pub n: u32,
    /// Allele `A` copy count (`0..=2N`) for each replicate line.
    pub lines: Vec<u32>,
    /// Generation at which each line first reached fixation (`2N`), if ever.
    fixed_at: Vec<Option<u64>>,
    /// Generation at which each line first reached loss (`0`), if ever.
    lost_at: Vec<Option<u64>>,
    /// Diploid genotype fitnesses applied before binomial sampling.
    pub fitness: Fitness,
    /// Two-way mutation rates applied after selection and before sampling.
    pub mutation: Mutation,
    generation: u64,
    gen_accumulator: f64,
    rng: Rng,
    state_cache: PopulationState,
}

impl Population {
    /// Creates `num_lines` independent Wright-Fisher replicate populations of
    /// diploid size `n`, each starting with `initial_count` copies of allele `A`
    /// (`0..=2n`).
    pub fn new(
        n: u32,
        num_lines: usize,
        initial_count: u32,
        fitness: Fitness,
        mutation: Mutation,
        seed: u64,
    ) -> Result<Self, EvolutionError> {
        if n == 0 {
            return Err(EvolutionError::InvalidPopulationSize);
        }
        if num_lines == 0 {
            return Err(EvolutionError::InvalidLineCount);
        }
        let two_n = n.saturating_mul(2);
        if initial_count > two_n {
            return Err(EvolutionError::InvalidParameter {
                name: "initial_count",
                value: f64::from(initial_count),
            });
        }
        let fitness = Fitness::new(fitness.w_dom, fitness.w_het, fitness.w_rec)?;
        let mutation = Mutation::new(mutation.forward, mutation.backward)?;

        let fixed_init = if initial_count == two_n {
            Some(0)
        } else {
            None
        };
        let lost_init = if initial_count == 0 { Some(0) } else { None };

        let mut pop = Self {
            n,
            lines: vec![initial_count; num_lines],
            fixed_at: vec![fixed_init; num_lines],
            lost_at: vec![lost_init; num_lines],
            fitness,
            mutation,
            generation: 0,
            gen_accumulator: 0.0,
            rng: Rng::new(seed),
            state_cache: PopulationState {
                generation: 0,
                n,
                line_count: num_lines,
                mean_frequency: f64::from(initial_count) / f64::from(two_n),
                fixed_count: if initial_count == two_n { num_lines } else { 0 },
                lost_count: if initial_count == 0 { num_lines } else { 0 },
                polymorphic_count: if initial_count > 0 && initial_count < two_n {
                    num_lines
                } else {
                    0
                },
            },
        };
        pop.refresh_state();
        Ok(pop)
    }

    /// Convenience constructor starting every line at the nearest integer copy
    /// count to allele frequency `p0 ∈ [0, 1]`.
    pub fn from_frequency(
        n: u32,
        num_lines: usize,
        p0: f64,
        fitness: Fitness,
        mutation: Mutation,
        seed: u64,
    ) -> Result<Self, EvolutionError> {
        if !p0.is_finite() || !(0.0..=1.0).contains(&p0) {
            return Err(EvolutionError::InvalidFrequency {
                name: "p0",
                value: p0,
            });
        }
        if n == 0 {
            return Err(EvolutionError::InvalidPopulationSize);
        }
        let two_n = n.saturating_mul(2);
        let initial_count = floor(p0 * f64::from(two_n) + 0.5) as u32;
        Self::new(
            n,
            num_lines,
            initial_count.min(two_n),
            fitness,
            mutation,
            seed,
        )
    }

    /// Advances every replicate line by one discrete Wright-Fisher generation.
    pub fn step_generation(&mut self) {
        let two_n = self.n.saturating_mul(2);
        let inv_two_n = 1.0 / f64::from(two_n);
        let zero_mut = self.mutation.is_zero();
        let neutral = self.fitness.is_neutral();
        self.generation = self.generation.saturating_add(1);
        let gen = self.generation;

        let mut sampler_cache: [Option<(u32, BinomialSampler)>; 128] = [None; 128];
        let use_cache = self.lines.len() >= 128;

        for idx in 0..self.lines.len() {
            let count = self.lines[idx];
            if zero_mut && (count == 0 || count == two_n) {
                continue;
            }
            let next_count = if use_cache {
                let slot = &mut sampler_cache[(count as usize) & 127];
                if let Some((cached_count, sampler)) = slot {
                    if *cached_count == count {
                        sampler.sample(&mut self.rng)
                    } else {
                        let p = f64::from(count) * inv_two_n;
                        let p_next = if neutral && zero_mut {
                            p
                        } else {
                            deterministic_step(p, self.fitness, self.mutation)
                        };
                        let mut fresh = BinomialSampler::new(two_n, p_next);
                        let draw = fresh.sample(&mut self.rng);
                        *slot = Some((count, fresh));
                        draw
                    }
                } else {
                    let p = f64::from(count) * inv_two_n;
                    let p_next = if neutral && zero_mut {
                        p
                    } else {
                        deterministic_step(p, self.fitness, self.mutation)
                    };
                    let mut fresh = BinomialSampler::new(two_n, p_next);
                    let draw = fresh.sample(&mut self.rng);
                    *slot = Some((count, fresh));
                    draw
                }
            } else {
                let p = f64::from(count) * inv_two_n;
                let p_next = if neutral && zero_mut {
                    p
                } else {
                    deterministic_step(p, self.fitness, self.mutation)
                };
                sample_binomial(&mut self.rng, two_n, p_next)
            };
            self.lines[idx] = next_count;
            if next_count == two_n && self.fixed_at[idx].is_none() {
                self.fixed_at[idx] = Some(gen);
            } else if next_count == 0 && self.lost_at[idx].is_none() {
                self.lost_at[idx] = Some(gen);
            }
        }
        self.refresh_state();
    }

    /// Advances all replicate lines by `generations` generations.
    pub fn step_generations(&mut self, generations: u64) {
        for _ in 0..generations {
            self.step_generation();
        }
    }

    /// Steps until every line has either fixed or lost allele `A`, or until
    /// `max_generations` additional generations have elapsed.
    pub fn run_until_absorbed(&mut self, max_generations: u64) -> u64 {
        let mut ran = 0;
        while ran < max_generations && self.state_cache.polymorphic_count > 0 {
            self.step_generation();
            ran += 1;
        }
        ran
    }

    /// Current allele `A` frequency `count / (2N)` of replicate `line`.
    pub fn allele_frequency(&self, line: usize) -> f64 {
        let two_n = f64::from(self.n.saturating_mul(2));
        self.lines.get(line).map_or(0.0, |&c| f64::from(c) / two_n)
    }

    /// Current integer copy count (`0..=2N`) of replicate `line`.
    pub fn allele_count(&self, line: usize) -> u32 {
        self.lines.get(line).copied().unwrap_or(0)
    }

    /// Number of lines currently fixed for allele `A` (`count == 2N`).
    pub fn fixed_count(&self) -> usize {
        self.state_cache.fixed_count
    }

    /// Number of lines currently having lost allele `A` (`count == 0`).
    pub fn lost_count(&self) -> usize {
        self.state_cache.lost_count
    }

    /// Number of lines still polymorphic (`0 < count < 2N`).
    pub fn polymorphic_count(&self) -> usize {
        self.state_cache.polymorphic_count
    }

    /// Fraction of lines currently fixed for allele `A`.
    pub fn fixation_fraction(&self) -> f64 {
        if self.lines.is_empty() {
            0.0
        } else {
            self.fixed_count() as f64 / self.lines.len() as f64
        }
    }

    /// Mean allele `A` frequency across all replicate lines.
    pub fn mean_frequency(&self) -> f64 {
        self.state_cache.mean_frequency
    }

    /// Mean expected heterozygosity `2p(1 - p)` across all replicate lines,
    /// including absorbed (fixed or lost) lines which contribute `0.0`.
    pub fn mean_heterozygosity(&self) -> f64 {
        if self.lines.is_empty() {
            return 0.0;
        }
        let two_n_u32 = self.n.saturating_mul(2);
        if two_n_u32 == 0 {
            return 0.0;
        }
        let two_n = f64::from(two_n_u32);
        let mut sum = 0.0;
        for &c in &self.lines {
            let copies = f64::from(c);
            let alt = f64::from(two_n_u32.saturating_sub(c));
            sum += copies * alt;
        }
        (2.0 * sum) / (two_n * two_n * self.lines.len() as f64)
    }

    /// Current generation number.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Number of replicate lines.
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// Generation at which `line` first fixed, if any.
    pub fn fixation_time(&self, line: usize) -> Option<u64> {
        self.fixed_at.get(line).copied().flatten()
    }

    /// Mean number of generations to fixation across all lines that have fixed.
    pub fn mean_fixation_time(&self) -> Option<f64> {
        let mut sum: u64 = 0;
        let mut count: u64 = 0;
        for &t in &self.fixed_at {
            if let Some(gen) = t {
                sum = sum.saturating_add(gen);
                count += 1;
            }
        }
        if count == 0 {
            None
        } else {
            Some(sum as f64 / count as f64)
        }
    }

    /// All recorded fixation times (in generations) for fixed lines.
    pub fn fixation_times(&self) -> Vec<u64> {
        self.fixed_at.iter().filter_map(|&t| t).collect()
    }

    /// Updates genotype fitnesses after validation.
    pub fn set_fitness(&mut self, fitness: Fitness) -> Result<(), EvolutionError> {
        self.fitness = Fitness::new(fitness.w_dom, fitness.w_het, fitness.w_rec)?;
        Ok(())
    }

    /// Updates mutation rates after validation.
    pub fn set_mutation(&mut self, mutation: Mutation) -> Result<(), EvolutionError> {
        self.mutation = Mutation::new(mutation.forward, mutation.backward)?;
        Ok(())
    }

    /// Bit-exact 64-bit FNV-1a fingerprint of the entire population state.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |hash: &mut u64, word: u64| {
            for b in word.to_le_bytes() {
                *hash ^= u64::from(b);
                *hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        };
        mix(&mut h, u64::from(self.n));
        mix(&mut h, self.generation);
        mix(&mut h, self.fitness.w_dom.to_bits());
        mix(&mut h, self.fitness.w_het.to_bits());
        mix(&mut h, self.fitness.w_rec.to_bits());
        mix(&mut h, self.mutation.forward.to_bits());
        mix(&mut h, self.mutation.backward.to_bits());
        for &c in &self.lines {
            mix(&mut h, u64::from(c));
        }
        for &t in &self.fixed_at {
            mix(&mut h, t.unwrap_or(u64::MAX));
        }
        h
    }

    fn refresh_state(&mut self) {
        let two_n = self.n.saturating_mul(2);
        let mut sum: u64 = 0;
        let mut fixed = 0usize;
        let mut lost = 0usize;
        for &c in &self.lines {
            sum = sum.saturating_add(u64::from(c));
            if c == two_n {
                fixed += 1;
            } else if c == 0 {
                lost += 1;
            }
        }
        let total_lines = self.lines.len();
        let mean = if total_lines == 0 {
            0.0
        } else {
            sum as f64 / (total_lines as f64 * f64::from(two_n))
        };
        self.state_cache = PopulationState {
            generation: self.generation,
            n: self.n,
            line_count: total_lines,
            mean_frequency: mean,
            fixed_count: fixed,
            lost_count: lost,
            polymorphic_count: total_lines.saturating_sub(fixed + lost),
        };
    }
}

impl Simulation for Population {
    type State = PopulationState;
    type Input = PopulationInput;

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
            PopulationInput::SetFitness(f) => {
                let _ = self.set_fitness(f);
            }
            PopulationInput::SetMutation(m) => {
                let _ = self.set_mutation(m);
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state_cache
    }
}

impl Snapshot for Population {
    type Snapshot = PopulationSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        PopulationSnapshot {
            n: self.n,
            lines: self.lines.clone(),
            fixed_at: self.fixed_at.clone(),
            lost_at: self.lost_at.clone(),
            fitness: self.fitness,
            mutation: self.mutation,
            generation: self.generation,
            gen_accumulator: self.gen_accumulator,
            rng: self.rng.clone(),
            state_cache: self.state_cache,
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        self.n = snapshot.n;
        self.lines = snapshot.lines.clone();
        self.fixed_at = snapshot.fixed_at.clone();
        self.lost_at = snapshot.lost_at.clone();
        self.fitness = snapshot.fitness;
        self.mutation = snapshot.mutation;
        self.generation = snapshot.generation;
        self.gen_accumulator = snapshot.gen_accumulator;
        self.rng = snapshot.rng.clone();
        self.state_cache = snapshot.state_cache;
    }
}
