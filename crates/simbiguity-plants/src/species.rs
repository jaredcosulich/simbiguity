//! Botanical species parameter sets: oak, birch, maple, pine, apple and hedge.
//!
//! Each [`Species`] captures the architectural and phenological traits that
//! distinguish one tree or shrub from another without hard-coding geometry:
//! crown envelope proportions, apical dominance, phototropism strength, shade
//! tolerance, Leonardo pipe-model exponent, leaf geometry, bark colour, and
//! seasonal pigment dynamics.

use crate::error::PlantError;
pub use crate::root_traits::RootTraits;

/// Named botanical species presets built into `simbiguity-plants`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpeciesKind {
    /// English oak (*Quercus robur*): broad dome in open fields, tall narrow
    /// crown in crowded stands; russet-amber autumn leaves.
    Oak,
    /// Silver birch (*Betula pendula*): slender graceful oval crown, pale
    /// white bark, bright golden-yellow autumn leaves.
    Birch,
    /// Sugar / red maple (*Acer rubrum*): broad rounded crown, strong autumn
    /// anthocyanin synthesis producing glowing crimson foliage.
    Maple,
    /// Scots pine (*Pinus sylvestris*): evergreen conifer with strong apical
    /// dominance, conical tiered crown, and persistent needles year-round.
    Pine,
    /// Orchard apple (*Malus domestica*): compact low-branching spreading
    /// crown, pale spring foliage and warm golden autumn leaves.
    Apple,
    /// Hornbeam / boxwood hedge shrub: low, dense, multi-stemmed bushy crown
    /// with fine twigs from near ground level.
    Hedge,
    /// European beech (*Fagus sylvatica*): shade-tolerant climax tree with
    /// smooth silver-grey bark, dense dome crown, and copper-bronze autumn leaves.
    Beech,
}

impl SpeciesKind {
    /// All seven built-in species in stable display order.
    pub const ALL: [SpeciesKind; 7] = [
        SpeciesKind::Oak,
        SpeciesKind::Birch,
        SpeciesKind::Maple,
        SpeciesKind::Pine,
        SpeciesKind::Apple,
        SpeciesKind::Hedge,
        SpeciesKind::Beech,
    ];

    /// Stable lowercase slug for URL hashes and UI labels.
    pub const fn slug(self) -> &'static str {
        match self {
            SpeciesKind::Oak => "oak",
            SpeciesKind::Birch => "birch",
            SpeciesKind::Maple => "maple",
            SpeciesKind::Pine => "pine",
            SpeciesKind::Apple => "apple",
            SpeciesKind::Hedge => "hedge",
            SpeciesKind::Beech => "beech",
        }
    }

    /// Human-readable display name.
    pub const fn name(self) -> &'static str {
        match self {
            SpeciesKind::Oak => "Oak",
            SpeciesKind::Birch => "Birch",
            SpeciesKind::Maple => "Maple",
            SpeciesKind::Pine => "Pine",
            SpeciesKind::Apple => "Apple",
            SpeciesKind::Hedge => "Hedge shrub",
            SpeciesKind::Beech => "Beech",
        }
    }

    /// Parses a species slug (case-insensitive) into a [`SpeciesKind`].
    pub fn from_slug(slug: &str) -> Option<SpeciesKind> {
        match slug {
            "oak" | "Oak" => Some(SpeciesKind::Oak),
            "birch" | "Birch" => Some(SpeciesKind::Birch),
            "maple" | "Maple" => Some(SpeciesKind::Maple),
            "pine" | "Pine" => Some(SpeciesKind::Pine),
            "apple" | "Apple" => Some(SpeciesKind::Apple),
            "hedge" | "Hedge" | "shrub" => Some(SpeciesKind::Hedge),
            "beech" | "Beech" => Some(SpeciesKind::Beech),
            _ => None,
        }
    }

    /// Constructs the full [`Species`] parameter set for this preset.
    pub const fn species(self) -> Species {
        match self {
            SpeciesKind::Oak => Species::oak(),
            SpeciesKind::Birch => Species::birch(),
            SpeciesKind::Maple => Species::maple(),
            SpeciesKind::Pine => Species::pine(),
            SpeciesKind::Apple => Species::apple(),
            SpeciesKind::Hedge => Species::hedge(),
            SpeciesKind::Beech => Species::beech(),
        }
    }
}

/// Crown envelope shape governing where space-colonisation attraction points
/// appear around the growing tree.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CrownEnvelope {
    /// Fraction of total height where the crown base begins (`0..=0.6`).
    pub base_fraction: f64,
    /// Horizontal half-width to crown-height ratio when grown in open light.
    pub spread_ratio: f64,
    /// Vertical taper exponent (`< 1` = broad dome, `1` = ellipsoid, `> 1` = conical).
    pub shape_exponent: f64,
    /// Mature reference height reached around 50 years in open light, metres.
    pub mature_height_m: f64,
}

/// Architectural, physiological and optical parameters of a plant species.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Species {
    /// Preset identifier.
    pub kind: SpeciesKind,
    /// Crown envelope shape and mature size.
    pub crown: CrownEnvelope,
    /// Annual internode / shoot step length (metres).
    pub segment_length_m: f64,
    /// Attraction influence radius for space colonisation (metres).
    pub influence_radius_m: f64,
    /// Attraction kill distance for space colonisation (metres).
    pub kill_distance_m: f64,
    /// Strength of shoot bending toward the incident light direction (`0..=2`).
    pub phototropism: f64,
    /// Upward gravitropism / apical dominance bias (`0..=2`).
    pub apical_dominance: f64,
    /// Minimum shadow-grid light exposure `Q ∈ [0, 1]` needed for a bud to
    /// remain vigorous instead of self-pruning.
    pub shade_tolerance: f64,
    /// Pipe-model exponent `n` in `r_parent^n = Σ r_child^n` (`2.0` = exact
    /// Leonardo cross-sectional area conservation).
    pub pipe_exponent: f64,
    /// Radius of a terminal twig, metres.
    pub tip_radius_m: f64,
    /// Linear RGB bark albedo for rendering.
    pub bark_color: [f32; 3],
    /// Representative single leaf blade length, metres.
    pub leaf_size_m: f64,
    /// Leaves placed per terminal / outer shoot node.
    pub leaves_per_shoot: u32,
    /// True for evergreens (no winter abscission, high year-round chlorophyll).
    pub evergreen: bool,
    /// Peak summer chlorophyll *a* concentration (`µg/cm²`).
    pub summer_chl_a: f64,
    /// Peak summer chlorophyll *b* concentration (`µg/cm²`).
    pub summer_chl_b: f64,
    /// Carotenoid (β-carotene) concentration (`µg/cm²`).
    pub carotenoid: f64,
    /// Peak autumn anthocyanin concentration under cool bright weather (`µg/cm²`).
    pub autumn_anthocyanin: f64,
    /// PROSPECT leaf mesophyll structure parameter `N` (typically `1.2..=2.2`).
    pub mesophyll_n: f64,
    /// Typical spring bud-break day of year (`1..=365`).
    pub bud_break_doy: f64,
    /// Typical peak autumn colour day of year (`1..=365`).
    pub autumn_peak_doy: f64,
    /// Typical leaf-drop completion day of year (`1..=365`).
    pub leaf_drop_doy: f64,
    /// Below-ground root architecture and water-uptake parameters.
    pub roots: RootTraits,
}

impl Species {
    /// English oak (*Quercus robur*): broad spreading dome in open fields,
    /// strong light competition when crowded, russet-ochre autumn leaves.
    pub const fn oak() -> Species {
        Species {
            kind: SpeciesKind::Oak,
            crown: CrownEnvelope {
                base_fraction: 0.22,
                spread_ratio: 1.38,
                shape_exponent: 0.80,
                mature_height_m: 11.2,
            },
            segment_length_m: 0.44,
            influence_radius_m: 2.6,
            kill_distance_m: 0.58,
            phototropism: 0.48,
            apical_dominance: 0.16,
            shade_tolerance: 0.34,
            pipe_exponent: 2.0,
            tip_radius_m: 0.015,
            bark_color: [0.16, 0.115, 0.08],
            leaf_size_m: 0.78,
            leaves_per_shoot: 6,
            evergreen: false,
            summer_chl_a: 34.0,
            summer_chl_b: 11.5,
            carotenoid: 9.5,
            autumn_anthocyanin: 4.5,
            mesophyll_n: 1.55,
            bud_break_doy: 108.0,
            autumn_peak_doy: 295.0,
            leaf_drop_doy: 325.0,
            roots: RootTraits::oak(),
        }
    }

    /// Silver birch (*Betula pendula*): slender graceful oval crown, bright
    /// pale bark, golden-yellow autumn leaves (high carotenoids, no anthocyanins).
    pub const fn birch() -> Species {
        Species {
            kind: SpeciesKind::Birch,
            crown: CrownEnvelope {
                base_fraction: 0.26,
                spread_ratio: 0.54,
                shape_exponent: 1.05,
                mature_height_m: 11.0,
            },
            segment_length_m: 0.40,
            influence_radius_m: 2.0,
            kill_distance_m: 0.52,
            phototropism: 0.50,
            apical_dominance: 0.48,
            shade_tolerance: 0.38,
            pipe_exponent: 2.0,
            tip_radius_m: 0.011,
            bark_color: [0.76, 0.73, 0.67],
            leaf_size_m: 0.64,
            leaves_per_shoot: 6,
            evergreen: false,
            summer_chl_a: 28.0,
            summer_chl_b: 9.5,
            carotenoid: 11.0,
            autumn_anthocyanin: 0.3,
            mesophyll_n: 1.40,
            bud_break_doy: 102.0,
            autumn_peak_doy: 286.0,
            leaf_drop_doy: 314.0,
            roots: RootTraits::birch(),
        }
    }

    /// Red / sugar maple (*Acer rubrum*): broad rounded crown, rich crimson
    /// autumn foliage driven by high vacuolar anthocyanin synthesis.
    pub const fn maple() -> Species {
        Species {
            kind: SpeciesKind::Maple,
            crown: CrownEnvelope {
                base_fraction: 0.22,
                spread_ratio: 1.15,
                shape_exponent: 0.85,
                mature_height_m: 10.4,
            },
            segment_length_m: 0.42,
            influence_radius_m: 2.4,
            kill_distance_m: 0.56,
            phototropism: 0.48,
            apical_dominance: 0.22,
            shade_tolerance: 0.28,
            pipe_exponent: 2.0,
            tip_radius_m: 0.014,
            bark_color: [0.24, 0.20, 0.17],
            leaf_size_m: 0.82,
            leaves_per_shoot: 6,
            evergreen: false,
            summer_chl_a: 31.0,
            summer_chl_b: 10.5,
            carotenoid: 8.0,
            autumn_anthocyanin: 22.0,
            mesophyll_n: 1.45,
            bud_break_doy: 105.0,
            autumn_peak_doy: 288.0,
            leaf_drop_doy: 318.0,
            roots: RootTraits::maple(),
        }
    }

    /// Scots pine (*Pinus sylvestris*): evergreen conifer with conical crown,
    /// strong apical leader, warm reddish-brown bark and persistent needles.
    pub const fn pine() -> Species {
        Species {
            kind: SpeciesKind::Pine,
            crown: CrownEnvelope {
                base_fraction: 0.22,
                spread_ratio: 0.46,
                shape_exponent: 1.65,
                mature_height_m: 12.5,
            },
            segment_length_m: 0.44,
            influence_radius_m: 2.0,
            kill_distance_m: 0.54,
            phototropism: 0.40,
            apical_dominance: 0.72,
            shade_tolerance: 0.36,
            pipe_exponent: 2.0,
            tip_radius_m: 0.012,
            bark_color: [0.30, 0.16, 0.10],
            leaf_size_m: 0.68,
            leaves_per_shoot: 6,
            evergreen: true,
            summer_chl_a: 42.0,
            summer_chl_b: 14.0,
            carotenoid: 8.5,
            autumn_anthocyanin: 0.0,
            mesophyll_n: 1.80,
            bud_break_doy: 1.0,
            autumn_peak_doy: 300.0,
            leaf_drop_doy: 366.0,
            roots: RootTraits::pine(),
        }
    }

    /// Orchard apple (*Malus domestica*): compact, wide, low-forking crown.
    pub const fn apple() -> Species {
        Species {
            kind: SpeciesKind::Apple,
            crown: CrownEnvelope {
                base_fraction: 0.18,
                spread_ratio: 1.02,
                shape_exponent: 0.80,
                mature_height_m: 6.5,
            },
            segment_length_m: 0.30,
            influence_radius_m: 1.65,
            kill_distance_m: 0.42,
            phototropism: 0.58,
            apical_dominance: 0.22,
            shade_tolerance: 0.32,
            pipe_exponent: 2.0,
            tip_radius_m: 0.010,
            bark_color: [0.22, 0.16, 0.12],
            leaf_size_m: 0.58,
            leaves_per_shoot: 6,
            evergreen: false,
            summer_chl_a: 30.0,
            summer_chl_b: 10.0,
            carotenoid: 9.0,
            autumn_anthocyanin: 3.0,
            mesophyll_n: 1.45,
            bud_break_doy: 98.0,
            autumn_peak_doy: 292.0,
            leaf_drop_doy: 320.0,
            roots: RootTraits::apple(),
        }
    }

    /// Dense multi-stemmed hedge shrub (*Carpinus* / *Buxus* habit): low,
    /// broad branching from near ground level.
    pub const fn hedge() -> Species {
        Species {
            kind: SpeciesKind::Hedge,
            crown: CrownEnvelope {
                base_fraction: 0.06,
                spread_ratio: 1.15,
                shape_exponent: 0.72,
                mature_height_m: 2.8,
            },
            segment_length_m: 0.18,
            influence_radius_m: 1.0,
            kill_distance_m: 0.25,
            phototropism: 0.45,
            apical_dominance: 0.14,
            shade_tolerance: 0.22,
            pipe_exponent: 2.0,
            tip_radius_m: 0.006,
            bark_color: [0.20, 0.15, 0.11],
            leaf_size_m: 0.38,
            leaves_per_shoot: 6,
            evergreen: false,
            summer_chl_a: 36.0,
            summer_chl_b: 12.0,
            carotenoid: 8.5,
            autumn_anthocyanin: 2.0,
            mesophyll_n: 1.50,
            bud_break_doy: 96.0,
            autumn_peak_doy: 296.0,
            leaf_drop_doy: 328.0,
            roots: RootTraits::hedge(),
        }
    }

    /// European beech (*Fagus sylvatica*): tall, smooth silver-barked, deeply
    /// shade-tolerant climax tree casting a dense dome canopy with warm
    /// copper-bronze autumn foliage.
    pub const fn beech() -> Species {
        Species {
            kind: SpeciesKind::Beech,
            crown: CrownEnvelope {
                base_fraction: 0.24,
                spread_ratio: 1.20,
                shape_exponent: 0.82,
                mature_height_m: 12.4,
            },
            segment_length_m: 0.43,
            influence_radius_m: 2.5,
            kill_distance_m: 0.56,
            phototropism: 0.44,
            apical_dominance: 0.26,
            shade_tolerance: 0.14,
            pipe_exponent: 2.0,
            tip_radius_m: 0.013,
            bark_color: [0.44, 0.43, 0.41],
            leaf_size_m: 0.72,
            leaves_per_shoot: 7,
            evergreen: false,
            summer_chl_a: 38.0,
            summer_chl_b: 13.5,
            carotenoid: 9.0,
            autumn_anthocyanin: 6.0,
            mesophyll_n: 1.48,
            bud_break_doy: 112.0,
            autumn_peak_doy: 298.0,
            leaf_drop_doy: 332.0,
            roots: RootTraits::maple(),
        }
    }

    /// Validates all species fields, returning [`PlantError::InvalidSpecies`]
    /// if any parameter is non-finite or out of range.
    pub fn validate(&self) -> Result<(), PlantError> {
        if !(self.crown.mature_height_m.is_finite() && self.crown.mature_height_m > 0.2) {
            return Err(PlantError::InvalidSpecies("mature_height_m must be > 0.2"));
        }
        if !(self.crown.spread_ratio.is_finite() && self.crown.spread_ratio > 0.05) {
            return Err(PlantError::InvalidSpecies("spread_ratio must be > 0.05"));
        }
        if !(self.crown.base_fraction.is_finite()
            && (0.0..=0.8).contains(&self.crown.base_fraction))
        {
            return Err(PlantError::InvalidSpecies(
                "base_fraction must be in 0..=0.8",
            ));
        }
        if !(self.segment_length_m.is_finite() && self.segment_length_m > 0.01) {
            return Err(PlantError::InvalidSpecies(
                "segment_length_m must be > 0.01",
            ));
        }
        if !(self.influence_radius_m.is_finite() && self.influence_radius_m > self.kill_distance_m)
        {
            return Err(PlantError::InvalidSpecies(
                "influence_radius_m must exceed kill_distance_m",
            ));
        }
        if !(self.kill_distance_m.is_finite() && self.kill_distance_m > 0.0) {
            return Err(PlantError::InvalidSpecies("kill_distance_m must be > 0"));
        }
        if !(self.pipe_exponent.is_finite() && (1.0..=4.0).contains(&self.pipe_exponent)) {
            return Err(PlantError::InvalidSpecies("pipe_exponent must be in 1..=4"));
        }
        if !(self.tip_radius_m.is_finite() && self.tip_radius_m > 0.0) {
            return Err(PlantError::InvalidSpecies("tip_radius_m must be > 0"));
        }
        if !(self.leaf_size_m.is_finite() && self.leaf_size_m > 0.0) {
            return Err(PlantError::InvalidSpecies("leaf_size_m must be > 0"));
        }
        if !(self.mesophyll_n.is_finite() && self.mesophyll_n >= 1.0) {
            return Err(PlantError::InvalidSpecies("mesophyll_n must be >= 1.0"));
        }
        self.roots.validate()?;
        Ok(())
    }
}
