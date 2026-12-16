//! Mutation-selection balance for recessive and partially dominant deleterious
//! alleles.

use simbiguity_math::float::sqrt;

use crate::error::EvolutionError;
use crate::selection::{deterministic_step, Fitness, Mutation};

/// Equilibrium frequency `q̂ = √(μ / s)` of a completely recessive deleterious
/// allele (`h = 0`) maintained by forward mutation `μ` against selection `s`.
pub fn recessive_equilibrium(mu: f64, s: f64) -> Result<f64, EvolutionError> {
    if !mu.is_finite() || !(0.0..=1.0).contains(&mu) {
        return Err(EvolutionError::InvalidMutationRate {
            name: "mu",
            value: mu,
        });
    }
    if !s.is_finite() || s <= 0.0 || s > 1.0 {
        return Err(EvolutionError::InvalidParameter {
            name: "s",
            value: s,
        });
    }
    Ok(sqrt(mu / s).clamp(0.0, 1.0))
}

/// Equilibrium frequency `q̂ = μ / (h · s)` of a partially dominant deleterious
/// allele (`h > 0`) maintained by forward mutation `μ` against selection `s`.
pub fn partially_dominant_equilibrium(mu: f64, h: f64, s: f64) -> Result<f64, EvolutionError> {
    if !mu.is_finite() || !(0.0..=1.0).contains(&mu) {
        return Err(EvolutionError::InvalidMutationRate {
            name: "mu",
            value: mu,
        });
    }
    if !h.is_finite() || h <= 0.0 || h > 1.0 {
        return Err(EvolutionError::InvalidParameter {
            name: "h",
            value: h,
        });
    }
    if !s.is_finite() || s <= 0.0 || s > 1.0 {
        return Err(EvolutionError::InvalidParameter {
            name: "s",
            value: s,
        });
    }
    Ok((mu / (h * s)).clamp(0.0, 1.0))
}

/// Iterates exact diploid selection + one-way forward mutation (`A → a` at `μ`)
/// for `generations` steps starting from deleterious allele frequency `q0`,
/// returning the resulting deleterious allele frequency `q`.
pub fn iterate_balance(
    q0: f64,
    mu: f64,
    h: f64,
    s: f64,
    generations: u32,
) -> Result<f64, EvolutionError> {
    if !q0.is_finite() || !(0.0..=1.0).contains(&q0) {
        return Err(EvolutionError::InvalidFrequency {
            name: "q0",
            value: q0,
        });
    }
    let fitness = Fitness::deleterious_recessive(s, h)?;
    let mutation = Mutation::new(mu, 0.0)?;
    let mut p = 1.0 - q0;
    for _ in 0..generations {
        p = deterministic_step(p, fitness, mutation);
    }
    Ok((1.0 - p).clamp(0.0, 1.0))
}
