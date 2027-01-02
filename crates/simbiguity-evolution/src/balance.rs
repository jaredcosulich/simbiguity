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
    validate_positive_unit("s", s)?;
    Ok(sqrt(mu / s).clamp(0.0, 1.0))
}

/// Interior equilibrium frequency `p̂ = t / (s + t)` of allele `A` under
/// heterozygote advantage `w = (1 − s, 1, 1 − t)` with `s, t ∈ (0, 1]`.
pub fn overdominant_equilibrium(s: f64, t: f64) -> Result<f64, EvolutionError> {
    validate_positive_unit("s", s)?;
    validate_positive_unit("t", t)?;
    Ok(t / (s + t))
}

/// Local per-generation contraction factor
/// `λ = 1 − (s · t / (s + t)) / w̄(p̂)` around the interior overdominant
/// equilibrium `p̂ = t / (s + t)` where `w̄(p̂) = 1 − s · t / (s + t)`.
pub fn overdominant_contraction(s: f64, t: f64) -> Result<f64, EvolutionError> {
    validate_positive_unit("s", s)?;
    validate_positive_unit("t", t)?;
    let load = (s * t) / (s + t);
    let w_bar = 1.0 - load;
    Ok(1.0 - load / w_bar)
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
    validate_positive_unit("h", h)?;
    validate_positive_unit("s", s)?;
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

/// Validates that a selection or dominance parameter is finite and lies in `(0, 1]`.
fn validate_positive_unit(name: &'static str, value: f64) -> Result<(), EvolutionError> {
    if !value.is_finite() || value <= 0.0 || value > 1.0 {
        return Err(EvolutionError::InvalidParameter { name, value });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `validate_positive_unit` accepts finite `(0, 1]` values and
    /// rejects zero, negative, above-one, and non-finite inputs.
    #[test]
    fn validate_positive_unit_accepts_half_open_unit_and_rejects_invalid() {
        assert!(validate_positive_unit("s", 1e-12).is_ok());
        assert!(validate_positive_unit("s", 0.3).is_ok());
        assert!(validate_positive_unit("s", 1.0).is_ok());

        for bad in [
            0.0,
            -0.1,
            1.0 + 1e-12,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            assert!(matches!(
                validate_positive_unit("t", bad),
                Err(EvolutionError::InvalidParameter { name: "t", .. })
            ));
        }
    }
}
