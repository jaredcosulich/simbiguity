//! Hardy-Weinberg equilibrium: genotype expectations, one-generation random
//! mating, Wright's heterozygote deficit `F`, and 1-df χ² goodness-of-fit test.

use simbiguity_math::float::{exp, sqrt};

use crate::error::EvolutionError;

/// Diploid genotype frequencies `(f_AA, f_Aa, f_aa)` for a biallelic locus.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GenotypeFreqs {
    /// Frequency of homozygotes for allele `A` (`AA`).
    pub hom_dom: f64,
    /// Frequency of heterozygotes (`Aa`).
    pub het: f64,
    /// Frequency of homozygotes for allele `a` (`aa`).
    pub hom_rec: f64,
}

impl GenotypeFreqs {
    /// Constructs a validated triple of genotype frequencies summing to ~1.
    pub fn new(hom_dom: f64, het: f64, hom_rec: f64) -> Result<Self, EvolutionError> {
        for (name, val) in [("hom_dom", hom_dom), ("het", het), ("hom_rec", hom_rec)] {
            if !val.is_finite() || !(0.0..=1.0).contains(&val) {
                return Err(EvolutionError::InvalidFrequency { name, value: val });
            }
        }
        let sum = hom_dom + het + hom_rec;
        if sum <= 0.0 || !sum.is_finite() {
            return Err(EvolutionError::InvalidParameter {
                name: "genotype_sum",
                value: sum,
            });
        }
        Ok(Self {
            hom_dom: hom_dom / sum,
            het: het / sum,
            hom_rec: hom_rec / sum,
        })
    }

    /// Frequency `p` of allele `A` (`f_AA + f_Aa / 2`).
    pub fn allele_p(self) -> f64 {
        self.hom_dom + 0.5 * self.het
    }

    /// Frequency `q = 1 - p` of allele `a` (`f_aa + f_Aa / 2`).
    pub fn allele_q(self) -> f64 {
        self.hom_rec + 0.5 * self.het
    }
}

/// Result of a Hardy-Weinberg χ² goodness-of-fit test (1 degree of freedom).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HwTest {
    /// Estimated allele frequency `p̂ = (2·n_AA + n_Aa) / (2N)`.
    pub p_hat: f64,
    /// Expected genotype counts `[E_AA, E_Aa, E_aa]` under Hardy-Weinberg.
    pub expected: [f64; 3],
    /// Pearson χ² test statistic (`df = 1`).
    pub chi_squared: f64,
    /// Upper-tail p-value `P(χ²_1 >= chi_squared) = erfc(√(χ² / 2))`.
    pub p_value: f64,
    /// Wright's fixation index / heterozygote deficit `F = 1 - H_obs / H_exp`.
    pub inbreeding_f: f64,
}

/// Returns Hardy-Weinberg genotype frequencies `(p², 2pq, q²)` for allele
/// frequency `p ∈ [0, 1]`.
pub fn expected_genotypes(p: f64) -> Result<GenotypeFreqs, EvolutionError> {
    if !p.is_finite() || !(0.0..=1.0).contains(&p) {
        return Err(EvolutionError::InvalidFrequency {
            name: "p",
            value: p,
        });
    }
    let q = 1.0 - p;
    Ok(GenotypeFreqs {
        hom_dom: p * p,
        het: 2.0 * p * q,
        hom_rec: q * q,
    })
}

/// Computes the allele frequency `p` of `A` from a set of genotype frequencies.
pub fn allele_frequency(genotypes: GenotypeFreqs) -> f64 {
    genotypes.allele_p()
}

/// Performs one generation of random mating in an infinite population without
/// selection, mutation, or migration, immediately reaching Hardy-Weinberg
/// equilibrium `(p², 2pq, q²)`.
pub fn random_mating(genotypes: GenotypeFreqs) -> Result<GenotypeFreqs, EvolutionError> {
    let normalized = GenotypeFreqs::new(genotypes.hom_dom, genotypes.het, genotypes.hom_rec)?;
    expected_genotypes(normalized.allele_p())
}

/// Wright's heterozygote deficit (inbreeding coefficient) `F = 1 - H_obs / H_exp`.
///
/// Positive `F` indicates a deficit of heterozygotes (inbreeding or Wahlund
/// substructure); negative `F` indicates heterozygote excess. Returns `0.0`
/// for monomorphic populations (`p = 0` or `p = 1`).
pub fn heterozygote_deficit(genotypes: GenotypeFreqs) -> f64 {
    let sum = genotypes.hom_dom + genotypes.het + genotypes.hom_rec;
    if !sum.is_finite() || sum <= 0.0 {
        return 0.0;
    }
    let h_obs = genotypes.het / sum;
    let p = (genotypes.hom_dom + 0.5 * genotypes.het) / sum;
    let h_exp = 2.0 * p * (1.0 - p);
    if h_exp <= 1e-15 {
        0.0
    } else {
        1.0 - h_obs / h_exp
    }
}

/// Pearson χ² test of observed diploid counts `(n_AA, n_Aa, n_aa)` against
/// Hardy-Weinberg equilibrium (1 degree of freedom).
pub fn chi_squared_hw(n_dom: u64, n_het: u64, n_rec: u64) -> Result<HwTest, EvolutionError> {
    let total = n_dom.saturating_add(n_het).saturating_add(n_rec);
    if total == 0 {
        return Err(EvolutionError::ZeroTotalCount);
    }
    let n = total as f64;
    let p_hat = (2.0 * (n_dom as f64) + (n_het as f64)) / (2.0 * n);
    let q_hat = 1.0 - p_hat;
    let expected = [
        n * p_hat * p_hat,
        n * 2.0 * p_hat * q_hat,
        n * q_hat * q_hat,
    ];
    let observed = [n_dom as f64, n_het as f64, n_rec as f64];

    let mut chi_squared = 0.0;
    for i in 0..3 {
        if expected[i] > 0.0 {
            let diff = observed[i] - expected[i];
            chi_squared += (diff * diff) / expected[i];
        }
    }
    let h_exp = 2.0 * p_hat * q_hat;
    let inbreeding_f = if h_exp <= 1e-15 {
        0.0
    } else {
        1.0 - (observed[1] / n) / h_exp
    };
    let p_value = erfc_approx(sqrt(chi_squared * 0.5));

    Ok(HwTest {
        p_hat,
        expected,
        chi_squared,
        p_value,
        inbreeding_f,
    })
}

/// Complementary error function `erfc(x)` for `x >= 0` using Abramowitz &
/// Stegun 7.1.26 (maximum absolute error `< 1.5e-7`).
fn erfc_approx(x: f64) -> f64 {
    if !x.is_finite() {
        return 0.0;
    }
    if x <= 0.0 {
        return 1.0;
    }
    let t = 1.0 / (1.0 + 0.3275911 * x);
    let poly = t
        * (0.254_829_592
            + t * (-0.284_496_736
                + t * (1.421_413_741 + t * (-1.453_152_027 + t * 1.061_405_429))));
    (poly * exp(-x * x)).clamp(0.0, 1.0)
}
