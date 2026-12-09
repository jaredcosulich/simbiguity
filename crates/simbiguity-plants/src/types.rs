//! Data structures describing grown branches, leaves, inputs, states, and snapshots.

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::{Quat, Vec3};

use crate::leaf_optics::{LeafOptics, SeasonState};
use crate::light::NeighbourCanopy;
use crate::species::Species;

/// One woody branch segment in a grown [`crate::Plant`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BranchSegment {
    /// Segment / node index (`0` is the trunk base).
    pub id: usize,
    /// Parent segment index (`None` for the root segment).
    pub parent: Option<usize>,
    /// Start point of the segment in plant-local coordinates (y up), metres.
    pub start: Vec3,
    /// End point of the segment in plant-local coordinates (y up), metres.
    pub end: Vec3,
    /// Cross-sectional radius of this segment computed by Leonardo's pipe
    /// model (`r_parent^n = Σ r_child^n`), metres.
    pub radius: f64,
    /// Radius at `start` (parent's radius at a continuation, or `radius` at a
    /// fork) for smooth tapered tube meshing, metres.
    pub radius_start: f64,
    /// Branching order (`0` = main stem, `1` = primary boughs, …).
    pub order: u32,
    /// Tree age when this segment was grown, years.
    pub age_grown: u32,
    /// Last evaluated light exposure `Q ∈ [0, 1]` at `end`.
    pub exposure: f64,
}

/// One oriented, pigment-coloured leaf on a [`crate::Plant`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Leaf {
    /// World/plant-local leaf attachment position, metres.
    pub position: Vec3,
    /// Unit quaternion orienting the leaf blade.
    pub rotation: Quat,
    /// Blade length scale, metres.
    pub scale: f64,
    /// Linear sRGB reflected colour under CIE D65 daylight (`0..=1`).
    pub color: [f32; 3],
    /// Linear sRGB back-lit transmitted colour under CIE D65 daylight (`0..=1`).
    pub transmitted_color: [f32; 3],
    /// Local light exposure `Q ∈ [0, 1]` where the leaf grew.
    pub exposure: f64,
    /// Index of the [`BranchSegment`] carrying this leaf.
    pub branch_id: usize,
}

/// Internal skeleton node during space colonisation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GrowthNode {
    pub(crate) parent: Option<usize>,
    pub(crate) position: Vec3,
    pub(crate) direction: Vec3,
    pub(crate) order: u32,
    pub(crate) age_grown: u32,
    pub(crate) exposure: f64,
    pub(crate) shade_years: u32,
}

/// Input commands accepted by [`crate::Plant`] through [`simbiguity_core::Simulation::apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum PlantInput {
    /// Sets the growing-season light direction (unit vector toward the sun).
    SetLightDirection(Vec3),
    /// Sets day of year (`1..=366`) and ambient air temperature (°C).
    SetSeason {
        /// Day of year (`1..=366`).
        day_of_year: f64,
        /// Ambient air temperature, °C.
        temperature_c: f64,
    },
    /// Replaces the neighbouring canopies shading this plant.
    SetNeighbours(Vec<NeighbourCanopy>),
    /// Immediately grows `years` annual growth flushes using the current light
    /// direction and neighbours.
    GrowYears(u32),
}

/// Read-only summary of a [`crate::Plant`]'s current state for [`simbiguity_core::Simulation::state`].
#[derive(Debug, Clone, PartialEq)]
pub struct PlantState {
    /// Current age in growing seasons (years).
    pub age_years: u32,
    /// Current day of year (`1..=366`).
    pub day_of_year: f64,
    /// Current ambient temperature, °C.
    pub temperature_c: f64,
    /// Total height above ground, metres.
    pub height_m: f64,
    /// Horizontal crown width (diameter), metres.
    pub crown_width_m: f64,
    /// Number of woody branch segments.
    pub branch_count: usize,
    /// Number of currently attached leaves.
    pub leaf_count: usize,
    /// Current foliar optical properties.
    pub optics: LeafOptics,
    /// Current seasonal phenology state.
    pub season: SeasonState,
}

/// Exact save/restore snapshot of a [`crate::Plant`] for [`simbiguity_core::Snapshot`].
#[derive(Debug, Clone, PartialEq)]
pub struct PlantSnapshot {
    pub(crate) species: Species,
    pub(crate) seed: u64,
    pub(crate) rng: Rng,
    pub(crate) age_years: u32,
    pub(crate) day_of_year: f64,
    pub(crate) temperature_c: f64,
    pub(crate) light_dir: Vec3,
    pub(crate) nodes: Vec<GrowthNode>,
    pub(crate) neighbours: Vec<NeighbourCanopy>,
    pub(crate) year_accumulator: f64,
}
