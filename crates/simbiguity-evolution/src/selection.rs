//! Diploid natural selection, two-way mutation, and Kimura's diffusion
//! reference formulas for fixation probability and neutral fixation time.

use simbiguity_math::float::{exp, ln};

use crate::error::EvolutionError;

/// Diploid genotype relative fitnesses `(w_AA, w_Aa, w_aa)` for allele `A`
/// (frequency `p`) and allele `a` (frequency `q = 1 − p`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fitness {
    /// Fitness of homozygote `AA`.
    pub w_dom: f64,
    /// Fitness of heterozygote `Aa`.
    pub w_het: f64,
    /// Fitness of homozygote `aa`.
    pub w_rec: f64,
}

impl Default for Fitness {
    fn default() -> Self {
        Self::neutral()
    }
}

impl Fitness {
    /// Neutral fitness `(1, 1, 1)`.
    pub const fn neutral() -> Self {
        Self {
            w_dom: 1.0,
            w_het: 1.0,
            w_rec: 1.0,
        }
    }

    /// Constructs validated genotype fitnesses (`w >= 0`, finite, not all zero).
    pub fn new(w_dom: f64, w_het: f64, w_rec: f64) -> Result<Self, EvolutionError> {
        for (name, val) in [("w_dom", w_dom), ("w_het", w_het), ("w_rec", w_rec)] {
            if !val.is_finite() || val < 0.0 {
                return Err(EvolutionError::InvalidFitness { name, value: val });
            }
        }
        if w_dom + w_het + w_rec <= 0.0 {
            return Err(EvolutionError::InvalidFitness {
                name: "w_sum",
                value: 0.0,
            });
        }
        Ok(Self {
            w_dom,
            w_het,
            w_rec,
        })
    }

    /// Genic (additive) selection favoring allele `A`: `(1 + 2s, 1 + s, 1)`.
    ///
    /// Matches Kimura's fixation probability `u(p) = (1 − e^{−4Nsp}) / (1 − e^{−4Ns})`.
    pub fn genic(s: f64) -> Result<Self, EvolutionError> {
        if !s.is_finite() || 1.0 + 2.0 * s < 0.0 || 1.0 + s < 0.0 {
            return Err(EvolutionError::InvalidParameter {
                name: "s",
                value: s,
            });
        }
        Self::new(1.0 + 2.0 * s, 1.0 + s, 1.0)
    }

    /// Multiplicative selection favoring allele `A`: `((1 + s)², 1 + s, 1)`.
    ///
    /// Turns the diploid selection recursion into the exact geometric odds
    /// law `p' / q' = (1 + s) · (p / q)`. Requires `s` finite and `1 + s >= 0`.
    pub fn multiplicative(s: f64) -> Result<Self, EvolutionError> {
        if !s.is_finite() || 1.0 + s < 0.0 {
            return Err(EvolutionError::InvalidParameter {
                name: "s",
                value: s,
            });
        }
        let r = 1.0 + s;
        Self::new(r * r, r, 1.0)
    }

    /// Heterozygote advantage (overdominance): `(1 − s, 1, 1 − t)` with
    /// selection coefficients `s, t ∈ [0, 1]` against `AA` and `aa`.
    pub fn overdominant(s: f64, t: f64) -> Result<Self, EvolutionError> {
        validate_unit_interval("s", s)?;
        validate_unit_interval("t", t)?;
        Self::new(1.0 - s, 1.0, 1.0 - t)
    }

    /// Dominant allele `A` with selection coefficient `s` against recessive `aa`:
    /// `(1, 1, 1 − s)`.
    pub fn dominant(s: f64) -> Result<Self, EvolutionError> {
        if !s.is_finite() || s > 1.0 {
            return Err(EvolutionError::InvalidParameter {
                name: "s",
                value: s,
            });
        }
        Self::new(1.0, 1.0, 1.0 - s)
    }

    /// Selection against a recessive or partially dominant allele `a` with
    /// dominance coefficient `h ∈ [0, 1]` and selection `s ∈ [0, 1]`:
    /// `w_AA = 1`, `w_Aa = 1 − hs`, `w_aa = 1 − s`.
    pub fn deleterious_recessive(s: f64, h: f64) -> Result<Self, EvolutionError> {
        validate_unit_interval("s", s)?;
        validate_unit_interval("h", h)?;
        Self::new(1.0, 1.0 - h * s, 1.0 - s)
    }

    /// Returns `true` when all three genotypes have identical fitness.
    pub fn is_neutral(self) -> bool {
        self.w_dom == self.w_het && self.w_het == self.w_rec
    }
}

/// Two-way mutation rates between alleles `A` and `a`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mutation {
    /// Forward mutation rate `μ`: probability that `A` mutates to `a` per generation.
    pub forward: f64,
    /// Backward mutation rate `ν`: probability that `a` mutates to `A` per generation.
    pub backward: f64,
}

impl Default for Mutation {
    fn default() -> Self {
        Self::none()
    }
}

impl Mutation {
    /// Zero mutation (`μ = 0, ν = 0`).
    pub const fn none() -> Self {
        Self {
            forward: 0.0,
            backward: 0.0,
        }
    }

    /// Constructs validated two-way mutation rates (`0..=1`).
    pub fn new(forward: f64, backward: f64) -> Result<Self, EvolutionError> {
        if !forward.is_finite() || !(0.0..=1.0).contains(&forward) {
            return Err(EvolutionError::InvalidMutationRate {
                name: "forward",
                value: forward,
            });
        }
        if !backward.is_finite() || !(0.0..=1.0).contains(&backward) {
            return Err(EvolutionError::InvalidMutationRate {
                name: "backward",
                value: backward,
            });
        }
        Ok(Self { forward, backward })
    }

    /// Returns `true` if both forward and backward mutation rates are zero.
    pub fn is_zero(self) -> bool {
        self.forward == 0.0 && self.backward == 0.0
    }
}

/// Post-selection allele frequency `p'` of allele `A` under diploid viability
/// selection `fitness` from Hardy-Weinberg zygotes `(p², 2pq, q²)`.
pub fn selection_step(p: f64, fitness: Fitness) -> f64 {
    let p = p.clamp(0.0, 1.0);
    let q = 1.0 - p;
    let w_a = p * fitness.w_dom + q * fitness.w_het;
    let w_b = p * fitness.w_het + q * fitness.w_rec;
    let w_bar = p * w_a + q * w_b;
    if w_bar <= 0.0 || !w_bar.is_finite() {
        p
    } else {
        ((p * w_a) / w_bar).clamp(0.0, 1.0)
    }
}

/// Single-generation deterministic change `Δp = p' − p` due to diploid
/// selection alone.
pub fn delta_p(p: f64, fitness: Fitness) -> f64 {
    selection_step(p, fitness) - p.clamp(0.0, 1.0)
}

/// Applies one deterministic generation of diploid selection followed by
/// two-way mutation (`A → a` at `μ`, `a → A` at `ν`).
pub fn deterministic_step(p: f64, fitness: Fitness, mutation: Mutation) -> f64 {
    let p_sel = selection_step(p, fitness);
    let p_mut = p_sel * (1.0 - mutation.forward) + (1.0 - p_sel) * mutation.backward;
    p_mut.clamp(0.0, 1.0)
}

/// Kimura's (1962) diffusion approximation for the probability that a genic
/// allele with selection coefficient `s` starting at frequency `p` eventually
/// fixes in a diploid population of effective size `N`:
///
/// `u(p) = (1 − e^{−4Nsp}) / (1 − e^{−4Ns})`.
///
/// Smoothly reduces to `p` as `s → 0`, and approaches `2s` for a single new
/// mutant (`p = 1 / 2N`) when `s` is small and `4Ns ≫ 1`.
pub fn fixation_probability(n: u32, s: f64, p: f64) -> f64 {
    let p = p.clamp(0.0, 1.0);
    if p == 0.0 || p == 1.0 || n == 0 || !s.is_finite() {
        return p;
    }
    let alpha = 4.0 * f64::from(n) * s;
    if alpha.abs() < 1e-7 {
        // First-order Taylor expansion around alpha = 0 avoids 0/0 cancellation.
        return (p + 0.5 * alpha * p * (1.0 - p)).clamp(0.0, 1.0);
    }
    let num = 1.0 - exp(-alpha * p);
    let den = 1.0 - exp(-alpha);
    (num / den).clamp(0.0, 1.0)
}

/// Kimura & Ohta's (1969) diffusion formula for the conditional mean number of
/// generations until fixation of a neutral allele starting at frequency `p` in
/// a diploid population of size `N`:
///
/// `t̄₁(p) = −4N · ((1 − p) / p) · ln(1 − p)`.
///
/// Approaches `4N` generations as `p → 0` (a single new mutant `p = 1 / 2N`).
pub fn mean_fixation_time_neutral(n: u32, p: f64) -> f64 {
    if n == 0 || !p.is_finite() {
        return 0.0;
    }
    let p = p.clamp(0.0, 1.0);
    if p >= 1.0 {
        return 0.0;
    }
    if p < 1e-9 {
        return 4.0 * f64::from(n) * (1.0 - 0.5 * p);
    }
    -4.0 * f64::from(n) * ((1.0 - p) / p) * ln(1.0 - p)
}

/// Validates that a selection or dominance coefficient is finite and lies in `[0, 1]`.
fn validate_unit_interval(name: &'static str, value: f64) -> Result<(), EvolutionError> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(EvolutionError::InvalidParameter { name, value });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `validate_unit_interval` accepts finite `[0, 1]` boundaries and
    /// interior values while rejecting negative, above-one, and non-finite inputs.
    #[test]
    fn validate_unit_interval_accepts_closed_unit_and_rejects_out_of_range() {
        assert!(validate_unit_interval("s", 0.0).is_ok());
        assert!(validate_unit_interval("s", 0.5).is_ok());
        assert!(validate_unit_interval("s", 1.0).is_ok());

        for bad in [
            -1e-12,
            1.0 + 1e-12,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            assert!(matches!(
                validate_unit_interval("s", bad),
                Err(EvolutionError::InvalidParameter { name: "s", .. })
            ));
        }
    }
}
