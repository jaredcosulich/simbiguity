//! Core data types, snapshots, and external inputs for the individual-based
//! forest gap model ([`super::Forest`]).

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::Vec3;

use super::traits::SPECIES_COUNT;
use crate::species::SpeciesKind;

/// Default succession species pool: early pioneers (birch, pine), mid-tolerant
/// canopy tree (oak), and shade-tolerant climax trees (maple, beech).
pub const DEFAULT_SUCCESSION_POOL: [SpeciesKind; 5] = [
    SpeciesKind::Birch,
    SpeciesKind::Pine,
    SpeciesKind::Oak,
    SpeciesKind::Maple,
    SpeciesKind::Beech,
];

/// Floats written per living tree by [`super::Forest::pack_instances`]:
/// `[x, z, diameter_cm, height_m, crown_radius_m, crown_base_m, species_code, light, age_years, id]`.
pub const FOREST_INSTANCE_STRIDE: usize = 10;

/// One living individual tree inside a [`super::Forest`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ForestTree {
    /// Stable unique identifier within this forest.
    pub id: u32,
    /// Botanical species preset.
    pub species: SpeciesKind,
    /// Trunk base position on the stand plane `(x, 0, z)`, metres.
    pub position: Vec3,
    /// Stem diameter at breast height (DBH), cm.
    pub diameter_cm: f64,
    /// Total height above ground, metres.
    pub height_m: f64,
    /// Horizontal crown radius, metres.
    pub crown_radius_m: f64,
    /// Height of live crown base above ground, metres.
    pub crown_base_m: f64,
    /// Tree age in simulated years.
    pub age_years: u32,
    /// Forest simulation year in which this tree sprouted or was planted.
    pub birth_year: u32,
    /// Relative canopy light `I / I_0 ∈ [0, 1]` received on the latest step.
    pub light: f64,
    /// Consecutive years of suppressed growth or deep shade.
    pub stress_years: u32,
}

/// Record of a fallen canopy tree for gap visualisation and ecological history.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FallenTree {
    /// Original tree identifier.
    pub id: u32,
    /// Species of the fallen tree.
    pub species: SpeciesKind,
    /// Original trunk base position, metres.
    pub position: Vec3,
    /// DBH at the year of death / felling, cm.
    pub diameter_cm: f64,
    /// Tree height at death / felling, metres.
    pub height_m: f64,
    /// Year the tree sprouted.
    pub birth_year: u32,
    /// Year the tree fell.
    pub fell_year: u32,
    /// Deterministic fall azimuth on the ground plane, radians.
    pub fall_angle_rad: f64,
}

/// Annual stand composition summary stored in [`super::Forest::history`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ForestYearRecord {
    /// Simulated year (`0` = initial state).
    pub year: u32,
    /// Basal area per species (`m²/ha`) indexed by [`super::species_index`].
    pub basal_area_m2_ha: [f64; SPECIES_COUNT],
    /// Living stem count per species indexed by [`super::species_index`].
    pub stem_counts: [u32; SPECIES_COUNT],
    /// Total living stems in the stand.
    pub tree_count: u32,
    /// Living stem density (`stems/ha`).
    pub density_per_ha: f64,
    /// Mean above-ground individual dry biomass (kg).
    pub mean_mass_kg: f64,
    /// Mean relative forest-floor light `I / I_0`.
    pub mean_floor_light: f64,
    /// Mean stand leaf area index (LAI).
    pub mean_lai: f64,
}

/// Public read-only summary state for [`simbiguity_core::Simulation::state`].
#[derive(Debug, Clone, PartialEq)]
pub struct ForestState {
    /// Current simulated year.
    pub year: u32,
    /// Number of living trees.
    pub tree_count: usize,
    /// Number of recorded fallen logs.
    pub fallen_count: usize,
    /// Total stand basal area (`m²/ha`).
    pub total_basal_area_m2_ha: f64,
    /// Mean forest-floor relative light `I / I_0`.
    pub mean_floor_light: f64,
    /// Mean stand leaf area index.
    pub mean_lai: f64,
    /// Basal area per species (`m²/ha`) indexed by [`super::species_index`].
    pub basal_area_by_species: [f64; SPECIES_COUNT],
    /// Living stems per species indexed by [`super::species_index`].
    pub stem_counts_by_species: [u32; SPECIES_COUNT],
}

/// External inputs applied to a [`super::Forest`] via [`simbiguity_core::Simulation::apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum ForestInput {
    /// Advance the forest by `n` whole years.
    StepYears(u32),
    /// Plant a seedling of `species` at `position`.
    PlantSeedling {
        /// Species to plant.
        species: SpeciesKind,
        /// Ground-plane position `(x, 0, z)` within the stand extent.
        position: Vec3,
    },
    /// Apply full disturbance (e.g. wildfire burned cells) to `(ix, iz)` grid cells.
    DisturbCells(Vec<(usize, usize)>),
    /// Apply windthrow over a circular patch `(center, radius_m)` with `severity ∈ [0, 1]`.
    Windthrow {
        /// Patch centre on the ground plane.
        center: Vec3,
        /// Patch radius, metres.
        radius_m: f64,
        /// Fraction of canopy trees felled (`0..=1`).
        severity: f64,
    },
    /// Fell a specific individual tree by `id`.
    FellTree(u32),
    /// Enable or disable natural annual seedling recruitment.
    SetRecruitment(bool),
    /// Update the prevailing growing-season sunlight direction vector.
    SetLightDirection(Vec3),
}

/// Bit-exact save/restore snapshot of a [`super::Forest`] for undo, replay, and lockstep.
#[derive(Debug, Clone, PartialEq)]
pub struct ForestSnapshot {
    pub(super) extent: [f64; 2],
    pub(super) seed: u64,
    pub(super) rng: Rng,
    pub(super) year: u32,
    pub(super) next_id: u32,
    pub(super) trees: Vec<ForestTree>,
    pub(super) fallen: Vec<FallenTree>,
    pub(super) light_dir: Vec3,
    pub(super) extinction_k: f64,
    pub(super) recruitment_enabled: bool,
    pub(super) species_pool: Vec<SpeciesKind>,
    pub(super) year_accumulator: f64,
    pub(super) history: Vec<ForestYearRecord>,
}
