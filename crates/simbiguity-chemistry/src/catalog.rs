//! A small starter set of house-scale reactions, each with its source.
//!
//! Every entry says where its numbers come from and whether they are
//! **measured** (taken straight from a reference) or **fitted** (an
//! activation energy or sensitivity from the literature, scaled to match one
//! everyday observation that is stated in the entry). Fitted entries are
//! good teaching models, not lab data: they get the *shape* right (how much
//! faster at 180 °C than at 150 °C, which pigment goes first) and the
//! everyday timescale right, and no more.
//!
//! Each reaction also names its **visible changes**: progress levels at
//! which something a person would notice has happened ("the ink is
//! readable", "the paper is scorched"). A game asks
//! [`Reaction::visible_change`] instead of inventing its own cut-off.

use crate::error::{in_range, ChemistryError};
use crate::rates::{
    arrhenius_prefactor, celsius_to_kelvin, dose_constant_for, rate_to_reach, RateLaw,
    SECONDS_PER_YEAR,
};

/// Where a reaction's numbers come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    /// Taken straight from a reference.
    Measured,
    /// A literature activation energy or sensitivity, scaled to match one
    /// stated everyday observation.
    Fitted,
}

/// A named level of progress at which a change becomes noticeable.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Threshold {
    /// What a person would say ("readable", "scorched").
    pub name: &'static str,
    /// The progress, 0..1, at which it is true.
    pub progress: f64,
    /// Why this level: a source or a stated assumption.
    pub basis: &'static str,
}

/// One kind of change, with its rate law, visible changes and source.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reaction {
    /// What changes ("lemon-juice ink browns").
    pub name: &'static str,
    /// What sets its rate.
    pub law: RateLaw,
    /// Its visible changes, in increasing order of progress.
    pub thresholds: &'static [Threshold],
    /// Measured or fitted.
    pub basis: Basis,
    /// Where the numbers come from, and for a fitted entry what it was
    /// fitted to.
    pub source: &'static str,
}

impl Reaction {
    /// The furthest visible change reached at `progress`, if any.
    pub fn visible_change(&self, progress: f64) -> Option<&'static Threshold> {
        self.thresholds
            .iter()
            .rev()
            .find(|t| progress >= t.progress)
    }

    /// The visible change called `name`, if this reaction has one.
    pub fn threshold(&self, name: &str) -> Option<&'static Threshold> {
        self.thresholds.iter().find(|t| t.name == name)
    }
}

/// Progress at which a colour change is *just noticeable*: a 10 % loss (or
/// gain) of the colourant. An assumption, chosen to line up with the
/// "just noticeable fade" used by conservators (see [`blue_wool_jnf_dose`]).
pub const JUST_NOTICEABLE: f64 = 0.1;

/// The light dose, millions of lux·hours, that gives a *just noticeable
/// fade* to a colour of each ISO Blue Wool grade, 1 (most sensitive) to 8.
///
/// The Blue Wool standard is eight blue-dyed wool cloths, each about three
/// times more lightfast than the one before; a colour is graded by which
/// cloth fades with it. The doses here are the rounded figures conservators
/// use for planning (Michalski, Canadian Conservation Institute).
pub const BLUE_WOOL_JNF_MEGA_LUX_HOURS: [f64; 8] =
    [0.3, 1.0, 3.0, 10.0, 30.0, 100.0, 300.0, 1000.0];

/// The light dose, lux·hours, that gives a *just noticeable fade* to a
/// colour of ISO Blue Wool grade `grade` (1 = most sensitive, 8 = least),
/// from [`BLUE_WOOL_JNF_MEGA_LUX_HOURS`].
pub fn blue_wool_jnf_dose(grade: u8) -> Result<f64, ChemistryError> {
    let i = in_range(f64::from(grade), 1.0, 8.0, "Blue Wool grade")? as usize - 1;
    Ok(BLUE_WOOL_JNF_MEGA_LUX_HOURS[i] * 1e6)
}

/// A light-dose law scaled so a fresh colour reaches [`JUST_NOTICEABLE`]
/// after a dose of `dose` lux·hours.
fn jnf_light_law(dose: f64) -> RateLaw {
    RateLaw::LightDose {
        dose_constant: dose_constant_for(JUST_NOTICEABLE, dose),
    }
}

/// A light-dose law for a colour of Blue Wool grade `grade`, scaled so it
/// reaches [`JUST_NOTICEABLE`] at that grade's dose.
pub fn blue_wool_law(grade: u8) -> Result<RateLaw, ChemistryError> {
    Ok(jnf_light_law(blue_wool_jnf_dose(grade)?))
}

/// An Arrhenius law with activation energy `activation_energy` J/mol,
/// fitted so a fresh reaction reaches `progress` after `seconds` at
/// `celsius`.
pub fn fitted_arrhenius(
    activation_energy: f64,
    progress: f64,
    seconds: f64,
    celsius: f64,
) -> RateLaw {
    let kelvin = celsius_to_kelvin(celsius);
    RateLaw::Arrhenius {
        prefactor: arrhenius_prefactor(rate_to_reach(progress, seconds), activation_energy, kelvin),
        activation_energy,
    }
}

const INK_THRESHOLDS: &[Threshold] = &[
    Threshold {
        name: "faintly visible",
        progress: JUST_NOTICEABLE,
        basis: "assumption: a 10 % change in colour is just noticeable",
    },
    Threshold {
        name: "readable",
        progress: 0.5,
        basis: "assumption: half-browned strokes read clearly against paper",
    },
];

/// Invisible ink of lemon or onion juice browning as the paper is warmed.
///
/// The juice's sugars, helped by its acid, caramelise and take part in
/// Maillard browning at a lower temperature than the paper's cellulose, so
/// the writing darkens first. Activation energy 100 kJ/mol, in the middle
/// of the 84–125 kJ/mol range for non-enzymatic browning; fitted so the ink
/// is readable after 30 s at 180 °C (a hot iron or oven).
pub fn lemon_juice_ink() -> Reaction {
    Reaction {
        name: "lemon-juice ink browns",
        law: fitted_arrhenius(100_000.0, 0.5, 30.0, 180.0),
        thresholds: INK_THRESHOLDS,
        basis: Basis::Fitted,
        source: "Eₐ 100 kJ/mol from the 84–125 kJ/mol range for non-enzymatic browning \
                 (Labuza & Baisier, The kinetics of nonenzymatic browning, 1992); \
                 fitted: readable after 30 s at 180 °C",
    }
}

const PAPER_THRESHOLDS: &[Threshold] = &[
    Threshold {
        name: "yellowed",
        progress: JUST_NOTICEABLE,
        basis: "assumption: a 10 % change in colour is just noticeable",
    },
    Threshold {
        name: "scorched",
        progress: 0.5,
        basis: "assumption: half-way to fully browned reads as a scorch mark",
    },
];

/// Paper scorching: cellulose yellowing then browning as it is heated.
///
/// Activation energy 110 kJ/mol, the figure accelerated-ageing studies find
/// for the breakdown of cellulose in paper; fitted so paper is scorched
/// after 5 minutes in a 200 °C oven.
pub fn paper_scorch() -> Reaction {
    Reaction {
        name: "paper scorches",
        law: fitted_arrhenius(110_000.0, 0.5, 300.0, 200.0),
        thresholds: PAPER_THRESHOLDS,
        basis: Basis::Fitted,
        source: "Eₐ 110 kJ/mol for cellulose breakdown in paper (Zou, Uesaka & Gurnagul, \
                 Prediction of paper permanence by accelerated aging, Cellulose 3, 1996); \
                 fitted: scorched after 5 min at 200 °C",
    }
}

const DARKENING_THRESHOLDS: &[Threshold] = &[
    Threshold {
        name: "noticeably darker",
        progress: JUST_NOTICEABLE,
        basis: "assumption: a 10 % change in colour is just noticeable",
    },
    Threshold {
        name: "badly darkened",
        progress: 0.5,
        basis: "assumption: half the pigment converted",
    },
];

/// Lead white darkening to black lead sulfide in air carrying hydrogen
/// sulfide (coal smoke, gas lighting).
///
/// The rate depends on the air, not on light or (much) on temperature, so
/// it is a fixed first-order rate, fitted so a painting in a room heated by
/// coal is noticeably darker after 40 years.
pub fn lead_white_darkening() -> Reaction {
    Reaction {
        name: "lead white darkens",
        law: RateLaw::FirstOrder {
            rate: rate_to_reach(JUST_NOTICEABLE, 40.0 * SECONDS_PER_YEAR),
        },
        thresholds: DARKENING_THRESHOLDS,
        basis: Basis::Fitted,
        source: "Lead white + H₂S → black PbS (Gettens, Kühn & Chase, Lead White, \
                 Artists' Pigments vol. 2, 1993); fitted: noticeably darker after 40 years \
                 in coal-smoke air",
    }
}

const FADING_THRESHOLDS: &[Threshold] = &[
    Threshold {
        name: "just noticeably faded",
        progress: JUST_NOTICEABLE,
        basis: "the conservator's just noticeable fade, reached at the Blue Wool dose",
    },
    Threshold {
        name: "badly faded",
        progress: 0.5,
        basis: "assumption: half the colourant gone",
    },
];

/// Vermilion (mercury sulfide) darkening in light.
///
/// Vermilion is lightfast in most paintings but darkens in some, helped by
/// chlorides; here it is rated Blue Wool 5 (fitted, an assumption within
/// its reported range).
pub fn vermilion_darkening() -> Reaction {
    Reaction {
        name: "vermilion darkens",
        // Blue Wool 5 (index 4).
        law: jnf_light_law(BLUE_WOOL_JNF_MEGA_LUX_HOURS[4] * 1e6),
        thresholds: DARKENING_THRESHOLDS,
        basis: Basis::Fitted,
        source: "Light-induced darkening of vermilion (Gettens, Feller & Chase, Vermilion and \
                 Cinnabar, Artists' Pigments vol. 2, 1993); fitted: Blue Wool 5, just noticeable \
                 after 30 million lux·hours",
    }
}

/// An organic red lake (cochineal carmine) fading in light.
///
/// Carmine is among the most light-sensitive colours in a painting: Blue
/// Wool 2, just noticeably faded after a million lux·hours (about a year
/// beside a bright window).
pub fn red_lake_fading() -> Reaction {
    Reaction {
        name: "red lake fades",
        // Blue Wool 2 (index 1).
        law: jnf_light_law(BLUE_WOOL_JNF_MEGA_LUX_HOURS[1] * 1e6),
        thresholds: FADING_THRESHOLDS,
        basis: Basis::Fitted,
        source: "Carmine lake rated ISO Blue Wool 1–2 (Michalski, Agent of Deterioration: Light, \
                 Ultraviolet and Infrared, Canadian Conservation Institute); grade 2 used",
    }
}

/// The half-life of radium-226, in years.
pub const RADIUM_226_HALF_LIFE_YEARS: f64 = 1600.0;

const DECAY_THRESHOLDS: &[Threshold] = &[
    Threshold {
        name: "a tenth decayed",
        progress: 0.1,
        basis: "definition: 10 % of the atoms have decayed",
    },
    Threshold {
        name: "half decayed",
        progress: 0.5,
        basis: "definition: one half-life",
    },
];

/// Radium-226 decaying, as on an old luminous watch or clock dial.
///
/// Half-life 1600 years (measured). A dial dims much faster than this in
/// practice, because the radiation also wrecks the zinc sulfide that
/// glows; the radium itself is still nearly all there after a century.
pub fn radium_226_decay() -> Reaction {
    Reaction {
        name: "radium-226 decays",
        law: RateLaw::from_half_life(RADIUM_226_HALF_LIFE_YEARS * SECONDS_PER_YEAR),
        thresholds: DECAY_THRESHOLDS,
        basis: Basis::Measured,
        source: "Half-life 1600 ± 7 years (NNDC, National Nuclear Data Center, ENSDF)",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rates::{advance_progress, Conditions};

    fn progress_after(reaction: &Reaction, conditions: Conditions, seconds: f64) -> f64 {
        advance_progress(0.0, reaction.law.rate(conditions), seconds)
    }

    fn at_celsius(celsius: f64) -> Conditions {
        Conditions {
            kelvin: celsius_to_kelvin(celsius),
            lux: 0.0,
        }
    }

    /// Radium-226's half-life is 1600 years, so after exactly 1600 years
    /// half of it has decayed, whatever the temperature or light.
    #[test]
    fn radium_halves_in_sixteen_hundred_years() {
        let p = progress_after(
            &radium_226_decay(),
            Conditions::default(),
            1600.0 * SECONDS_PER_YEAR,
        );
        assert!((p - 0.5).abs() < 1e-9, "progress {p}");
    }

    /// Each Blue Wool grade needs about three times the dose of the one
    /// before: grade 1 fades noticeably at 0.3 million lux·hours, grade 8 at
    /// 1000 million. There is no grade 0 or 9.
    #[test]
    fn blue_wool_doses_cover_grades_one_to_eight() {
        assert_eq!(blue_wool_jnf_dose(1), Ok(0.3e6));
        assert_eq!(blue_wool_jnf_dose(8), Ok(1000e6));
        assert!(blue_wool_jnf_dose(0).is_err());
        assert!(blue_wool_jnf_dose(9).is_err());
    }

    /// A Blue Wool law reaches a just noticeable fade (10 %) exactly at its
    /// grade's dose: grade 3 is 3 million lux·hours, e.g. 1000 lux for 3000 h.
    #[test]
    fn blue_wool_law_is_just_noticeable_at_its_dose() {
        let law = blue_wool_law(3).unwrap_or(RateLaw::FirstOrder { rate: 0.0 });
        let lit = Conditions {
            lux: 1000.0,
            ..Conditions::default()
        };
        let p = advance_progress(0.0, law.rate(lit), 3000.0 * 3600.0);
        assert!((p - JUST_NOTICEABLE).abs() < 1e-12, "progress {p}");
    }

    /// The red lake is graded Blue Wool 2 and vermilion Blue Wool 5, so
    /// their laws are exactly the scale's laws for those grades.
    #[test]
    fn pigments_use_their_blue_wool_grades() {
        assert_eq!(Ok(red_lake_fading().law), blue_wool_law(2));
        assert_eq!(Ok(vermilion_darkening().law), blue_wool_law(5));
    }

    /// The fitted entries reproduce the observation they were fitted to:
    /// ink readable after 30 s at 180 °C, paper scorched after 5 min at
    /// 200 °C, lead white noticeably darker after 40 years.
    #[test]
    fn fitted_reactions_match_their_observations() {
        let ink = progress_after(&lemon_juice_ink(), at_celsius(180.0), 30.0);
        assert!((ink - 0.5).abs() < 1e-9, "ink {ink}");
        let paper = progress_after(&paper_scorch(), at_celsius(200.0), 300.0);
        assert!((paper - 0.5).abs() < 1e-9, "paper {paper}");
        let lead = progress_after(
            &lead_white_darkening(),
            Conditions::default(),
            40.0 * SECONDS_PER_YEAR,
        );
        assert!((lead - JUST_NOTICEABLE).abs() < 1e-9, "lead {lead}");
    }

    /// A law fitted to "half done after 60 s at 120 °C" reaches exactly half
    /// there, and keeps the activation energy it was given.
    #[test]
    fn fitted_arrhenius_reproduces_its_observation() {
        let law = fitted_arrhenius(90_000.0, 0.5, 60.0, 120.0);
        let p = advance_progress(0.0, law.rate(at_celsius(120.0)), 60.0);
        assert!((p - 0.5).abs() < 1e-12, "progress {p}");
        assert!(
            matches!(law, RateLaw::Arrhenius { activation_energy, .. } if activation_energy == 90_000.0)
        );
    }

    /// At the same temperature the ink browns far faster than the paper
    /// scorches: that gap is why heated invisible ink works at all.
    #[test]
    fn ink_is_faster_than_paper_at_the_same_heat() {
        let hot = at_celsius(150.0);
        assert!(lemon_juice_ink().law.rate(hot) > 10.0 * paper_scorch().law.rate(hot));
    }

    /// The visible change is the furthest threshold passed: nothing below
    /// 10 %, "faintly visible" from 10 %, "readable" from 50 %.
    #[test]
    fn visible_change_is_the_furthest_threshold_passed() {
        let ink = lemon_juice_ink();
        assert_eq!(ink.visible_change(0.05), None);
        assert_eq!(
            ink.visible_change(0.2).map(|t| t.name),
            Some("faintly visible")
        );
        assert_eq!(ink.visible_change(0.6).map(|t| t.name), Some("readable"));
    }

    /// A threshold can be looked up by name, and a name the reaction does
    /// not have gives nothing rather than a guess.
    #[test]
    fn threshold_is_found_by_name() {
        let paper = paper_scorch();
        assert_eq!(paper.threshold("scorched").map(|t| t.progress), Some(0.5));
        assert_eq!(paper.threshold("on fire"), None);
    }

    /// Every catalogue entry cites a source and lists its visible changes in
    /// increasing order of progress, all within 0..1.
    #[test]
    fn every_entry_is_sourced_and_ordered() {
        for r in [
            lemon_juice_ink(),
            paper_scorch(),
            lead_white_darkening(),
            vermilion_darkening(),
            red_lake_fading(),
            radium_226_decay(),
        ] {
            assert!(!r.source.is_empty(), "{}", r.name);
            assert!(!r.thresholds.is_empty(), "{}", r.name);
            assert!(
                r.thresholds
                    .windows(2)
                    .all(|w| w[0].progress < w[1].progress),
                "{}",
                r.name
            );
            assert!(
                r.thresholds
                    .iter()
                    .all(|t| t.progress > 0.0 && t.progress < 1.0),
                "{}",
                r.name
            );
        }
    }
}
