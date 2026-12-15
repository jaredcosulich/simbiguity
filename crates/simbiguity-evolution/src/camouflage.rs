//! Peppered moth (*Biston betularia*) camouflage-predation model.
//!
//! Selection is not a hand-tuned dial: each morph has a wing reflectance, bark
//! lightness comes from the environment (e.g. lichen cover vs. coal soot), and
//! avian predation reduces survival as reflectance contrast `ΔL` grows:
//!
//! `survival(L_bark, morph) = 1 − m_max · (1 − exp(−(ΔL / σ)² / 2))`.

use simbiguity_math::float::{exp, sqrt};

use crate::error::EvolutionError;
use crate::selection::{deterministic_step, Fitness, Mutation};

pub use crate::moth_sim::{
    PepperedMoth, PepperedMothInput, PepperedMothSnapshot, PepperedMothState,
};

/// Wing colour morph of the peppered moth (*Biston betularia*).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MothMorph {
    /// Pale lichen-speckled wild-type morph (*f. typica*, genotype `cc`).
    Typica,
    /// Intermediate mottled morph (*f. insularia*).
    Insularia,
    /// Dark melanic morph (*f. carbonaria*, dominant genotypes `CC` and `Cc`).
    Carbonaria,
}

impl MothMorph {
    /// Mean visible wing reflectance `L ∈ [0, 1]` of this morph.
    pub const fn wing_reflectance(self) -> f64 {
        match self {
            Self::Typica => 0.50,
            Self::Insularia => 0.28,
            Self::Carbonaria => 0.06,
        }
    }
}

/// Visual bird-predation parameters governing camouflage contrast detection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PredatorModel {
    /// Maximum per-generation predation mortality `m_max ∈ [0, 1)` for a
    /// maximally conspicuous moth.
    pub max_mortality: f64,
    /// Visual contrast discrimination scale `σ > 0` (smaller `σ` = sharper bird
    /// vision that spots subtle mismatches).
    pub discrimination: f64,
}

impl Default for PredatorModel {
    fn default() -> Self {
        Self {
            max_mortality: 0.45,
            discrimination: 0.24,
        }
    }
}

impl PredatorModel {
    /// Constructs a validated [`PredatorModel`].
    pub fn new(max_mortality: f64, discrimination: f64) -> Result<Self, EvolutionError> {
        if !max_mortality.is_finite() || !(0.0..1.0).contains(&max_mortality) {
            return Err(EvolutionError::InvalidParameter {
                name: "max_mortality",
                value: max_mortality,
            });
        }
        if !discrimination.is_finite() || discrimination <= 0.0 {
            return Err(EvolutionError::InvalidParameter {
                name: "discrimination",
                value: discrimination,
            });
        }
        Ok(Self {
            max_mortality,
            discrimination,
        })
    }
}

/// Per-generation survival probability of a moth of `morph` resting on bark of
/// reflectance `bark_lightness ∈ [0, 1]` under visual `predator`:
///
/// `1 − m_max · (1 − exp(−(ΔL / σ)² / 2))`.
pub fn predation_survival(bark_lightness: f64, morph: MothMorph, predator: PredatorModel) -> f64 {
    let dl = bark_lightness.clamp(0.0, 1.0) - morph.wing_reflectance();
    let ratio = dl / predator.discrimination.max(1e-9);
    let camouflage = exp(-0.5 * ratio * ratio);
    (1.0 - predator.max_mortality.clamp(0.0, 0.999) * (1.0 - camouflage)).clamp(1e-6, 1.0)
}

/// Diploid genotype fitnesses `(w_CC, w_Cc, w_cc)` derived from camouflage
/// predation on `bark_lightness`, where `dominance ∈ [0, 1]` sets the
/// heterozygote phenotype (`1.0` = completely dominant *carbonaria*, `0.5` =
/// additive / *insularia*-like intermediate, `0.0` = recessive).
pub fn camouflage_fitness(bark_lightness: f64, predator: PredatorModel, dominance: f64) -> Fitness {
    let w_carb = predation_survival(bark_lightness, MothMorph::Carbonaria, predator);
    let w_typ = predation_survival(bark_lightness, MothMorph::Typica, predator);
    let h = dominance.clamp(0.0, 1.0);
    let w_het = w_typ + h * (w_carb - w_typ);
    Fitness {
        w_dom: w_carb,
        w_het,
        w_rec: w_typ,
    }
}

/// Effective selection coefficient `s = 1 − w_typica / w_carbonaria` against
/// *typica*. Positive on dark sooty bark, zero when bark lightness is halfway
/// between the two morph reflectances, and negative on pale lichen bark.
pub fn selection_against_typica(bark_lightness: f64, predator: PredatorModel) -> f64 {
    let w_carb = predation_survival(bark_lightness, MothMorph::Carbonaria, predator);
    let w_typ = predation_survival(bark_lightness, MothMorph::Typica, predator);
    1.0 - w_typ / w_carb
}

/// Effective selection coefficient `s = 1 − w_carbonaria / w_typica` against
/// *carbonaria*. Positive on pale lichen bark and zero at equal contrast.
pub fn selection_against_carbonaria(bark_lightness: f64, predator: PredatorModel) -> f64 {
    let w_carb = predation_survival(bark_lightness, MothMorph::Carbonaria, predator);
    let w_typ = predation_survival(bark_lightness, MothMorph::Typica, predator);
    1.0 - w_carb / w_typ
}

/// Maps a normalised soot index (`0.0` = clean lichen bark, `1.0` = heavily
/// soot-blackened industrial bark) to bark lightness `L_bark ∈ [0.07, 0.48]`.
pub fn bark_lightness_from_soot(soot: f64) -> f64 {
    let s = soot.clamp(0.0, 1.0);
    0.48 - 0.41 * s
}

/// Stylized historical soot curve for industrial Manchester (`1800..=2020`):
/// low before 1848, rising sharply through the late 19th century, staying dark
/// until the 1956 Clean Air Act, and clearing into the 2000s.
pub fn manchester_soot_for_year(year: f64) -> f64 {
    if !year.is_finite() {
        return 0.05;
    }
    if year <= 1840.0 {
        0.04
    } else if year <= 1895.0 {
        let t = (year - 1840.0) / 55.0;
        let smooth = t * t * (3.0 - 2.0 * t);
        0.04 + 0.92 * smooth
    } else if year <= 1956.0 {
        0.96
    } else if year <= 2005.0 {
        let t = (year - 1956.0) / 49.0;
        let smooth = t * t * (3.0 - 2.0 * t);
        0.96 - 0.90 * smooth
    } else {
        0.06
    }
}

/// Exact number of discrete generations required for dominant *carbonaria*
/// (`w_CC = w_Cc = 1`, `w_cc = 1 − s`) to sweep from `start_melanic` phenotype
/// frequency (e.g. `0.01`) to at least `target_melanic` (e.g. `0.99`).
///
/// Reproduces Haldane's (1924) benchmark: with `s = 1/3` (*typica* fitness
/// `2/3`, *carbonaria* 1.5× advantage), the sweep from 1% to 99% melanic takes
/// **45** generations.
pub fn haldane_sweep_generations(
    start_melanic: f64,
    target_melanic: f64,
    s_against_typica: f64,
) -> Result<u32, EvolutionError> {
    if !start_melanic.is_finite() || !(0.0..1.0).contains(&start_melanic) || start_melanic <= 0.0 {
        return Err(EvolutionError::InvalidFrequency {
            name: "start_melanic",
            value: start_melanic,
        });
    }
    if !target_melanic.is_finite()
        || !(0.0..1.0).contains(&target_melanic)
        || target_melanic <= start_melanic
    {
        return Err(EvolutionError::InvalidFrequency {
            name: "target_melanic",
            value: target_melanic,
        });
    }
    let fitness = Fitness::dominant(s_against_typica)?;
    if s_against_typica <= 0.0 {
        return Err(EvolutionError::InvalidParameter {
            name: "s_against_typica",
            value: s_against_typica,
        });
    }
    let mut p = 1.0 - sqrt(1.0 - start_melanic);
    let mut gens: u32 = 0;
    while gens < 100_000 {
        let q = 1.0 - p;
        let melanic = 1.0 - q * q;
        if melanic >= target_melanic {
            return Ok(gens);
        }
        p = deterministic_step(p, fitness, Mutation::none());
        gens += 1;
    }
    Ok(gens)
}
