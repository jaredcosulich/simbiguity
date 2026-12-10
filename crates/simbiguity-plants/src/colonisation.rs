//! Space colonisation tree growth (Runions, Lane & Prusinkiewicz 2007)
//! coupled with shadow-voxel light competition (Palubicki et al. 2009),
//! phototropism, Leonardo's pipe model, and golden-angle phyllotaxis.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::{float, Vec3};

use crate::canopy::{
    build_branches, build_leaves, build_shadow_grid, colonisation_step, crowding_factor,
    crown_targets, evaluate_node_exposure, sample_attractors, self_prune_shaded, StepParams,
    MAX_NODES,
};
use crate::error::PlantError;
use crate::leaf_optics::{model_leaf_optics, seasonal_pigments, LeafOptics, SeasonState};
use crate::light::NeighbourCanopy;
use crate::pipe_model::area_conservation_residual;
use crate::species::Species;
use crate::types::GrowthNode;

pub use crate::types::{BranchSegment, Leaf, PlantInput, PlantSnapshot, PlantState};

/// A deterministic simulated tree or shrub.
///
/// Grows year by year via space colonisation ([`Self::grow_year`]), thickens
/// branches by Leonardo's pipe model, arranges leaves at the golden angle, and
/// computes seasonal leaf colours from pigment absorption spectra.
#[derive(Debug, Clone)]
pub struct Plant {
    species: Species,
    seed: u64,
    rng: Rng,
    age_years: u32,
    day_of_year: f64,
    temperature_c: f64,
    light_dir: Vec3,
    nodes: Vec<GrowthNode>,
    branches: Vec<BranchSegment>,
    leaves: Vec<Leaf>,
    neighbours: Vec<NeighbourCanopy>,
    optics: LeafOptics,
    season: SeasonState,
    state_cache: PlantState,
    year_accumulator: f64,
}

impl Plant {
    /// Plants a deterministic seedling of `species` from `seed`.
    pub fn new(species: Species, seed: u64) -> Result<Plant, PlantError> {
        species.validate()?;
        let rng = Rng::new(seed);
        let init_h = (species.segment_length_m * 0.95).clamp(0.16, 0.50);
        let nodes = vec![
            GrowthNode {
                parent: None,
                position: Vec3::ZERO,
                direction: Vec3::Y,
                order: 0,
                age_grown: 0,
                exposure: 1.0,
                shade_years: 0,
            },
            GrowthNode {
                parent: Some(0),
                position: Vec3::new(0.0, init_h, 0.0),
                direction: Vec3::Y,
                order: 0,
                age_grown: 0,
                exposure: 1.0,
                shade_years: 0,
            },
        ];

        let day_of_year = 185.0;
        let temperature_c = 20.0;
        let season = seasonal_pigments(&species, day_of_year, temperature_c)?;
        let optics = model_leaf_optics(&season.pigments);

        let mut plant = Plant {
            species,
            seed,
            rng,
            age_years: 0,
            day_of_year,
            temperature_c,
            light_dir: Vec3::Y,
            nodes,
            branches: Vec::new(),
            leaves: Vec::new(),
            neighbours: Vec::new(),
            optics,
            season,
            state_cache: PlantState {
                age_years: 0,
                day_of_year,
                temperature_c,
                height_m: init_h,
                crown_width_m: 0.0,
                branch_count: 1,
                leaf_count: 0,
                optics,
                season,
            },
            year_accumulator: 0.0,
        };
        plant.rebuild_outputs();
        Ok(plant)
    }

    /// Species parameters of this plant.
    pub fn species(&self) -> &Species {
        &self.species
    }

    /// Seed used to initialize this plant.
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// Current age in growing seasons (years).
    pub fn age_years(&self) -> u32 {
        self.age_years
    }

    /// Woody branch segments in topological order (parents before children).
    pub fn branches(&self) -> &[BranchSegment] {
        &self.branches
    }

    /// Currently attached leaves with transforms and pigment-derived colours.
    pub fn leaves(&self) -> &[Leaf] {
        &self.leaves
    }

    /// Current leaf optical properties (reflectance/transmittance spectra & RGB).
    pub fn leaf_optics(&self) -> &LeafOptics {
        &self.optics
    }

    /// Current seasonal phenology state (day of year, leaf fraction, pigments).
    pub fn season_state(&self) -> &SeasonState {
        &self.season
    }

    /// Total tree height above ground, metres.
    pub fn height(&self) -> f64 {
        self.nodes
            .iter()
            .map(|n| n.position.y)
            .fold(0.0_f64, f64::max)
    }

    /// Maximum horizontal crown diameter, metres.
    pub fn crown_width(&self) -> f64 {
        let mut min_x = 0.0_f64;
        let mut max_x = 0.0_f64;
        let mut min_z = 0.0_f64;
        let mut max_z = 0.0_f64;
        for n in &self.nodes {
            min_x = min_x.min(n.position.x);
            max_x = max_x.max(n.position.x);
            min_z = min_z.min(n.position.z);
            max_z = max_z.max(n.position.z);
        }
        let dx = max_x - min_x;
        let dz = max_z - min_z;
        0.5 * (dx + dz)
    }

    /// Height-to-crown-width ratio (`height / max(crown_width, 0.1)`).
    pub fn aspect_ratio(&self) -> f64 {
        self.height() / self.crown_width().max(0.1)
    }

    /// Base radius of the main trunk, metres.
    pub fn trunk_radius(&self) -> f64 {
        self.branches
            .first()
            .map_or(self.species.tip_radius_m, |b| b.radius)
    }

    /// Length-weighted mean unit direction of all branch segments.
    pub fn mean_branch_direction(&self) -> Vec3 {
        let mut sum = Vec3::ZERO;
        for b in &self.branches {
            sum += b.end - b.start;
        }
        sum.normalize().unwrap_or(Vec3::Y)
    }

    /// Maximum cross-sectional area conservation residual `|r_parent² − Σ r_child²|`
    /// across every fork in the tree (zero when `pipe_exponent == 2.0`).
    pub fn max_pipe_area_residual(&self) -> f64 {
        let n = self.branches.len();
        let mut children: Vec<Vec<f64>> = vec![Vec::new(); n];
        for b in &self.branches {
            if let Some(p) = b.parent {
                if p < n {
                    children[p].push(b.radius);
                }
            }
        }
        let mut worst = 0.0_f64;
        for (i, ch) in children.iter().enumerate() {
            if ch.len() >= 2 {
                let res = area_conservation_residual(self.branches[i].radius, ch);
                if res > worst {
                    worst = res;
                }
            }
        }
        worst
    }

    /// Updates seasonal day of year (`1..=366`) and air temperature (°C),
    /// recomputing leaf pigments, spectra, and foliage retention without
    /// changing the woody skeleton.
    pub fn set_season(&mut self, day_of_year: f64, temperature_c: f64) -> Result<(), PlantError> {
        let season = seasonal_pigments(&self.species, day_of_year, temperature_c)?;
        self.day_of_year = day_of_year;
        self.temperature_c = temperature_c;
        self.season = season;
        self.optics = model_leaf_optics(&season.pigments);
        self.rebuild_leaves();
        self.update_state_cache();
        Ok(())
    }

    /// Simulates one annual growing season under incident light direction
    /// `light_dir` and neighbouring canopies `neighbours`.
    pub fn grow_year(
        &mut self,
        light_dir: Vec3,
        neighbours: &[NeighbourCanopy],
    ) -> Result<(), PlantError> {
        let Some(ld) = light_dir.normalize() else {
            return Err(PlantError::InvalidLightDirection);
        };
        if !ld.is_finite() {
            return Err(PlantError::InvalidLightDirection);
        }
        self.light_dir = ld;
        self.neighbours = neighbours.to_vec();
        self.age_years = self.age_years.saturating_add(1);

        // Compute how strongly neighbours crowd this tree horizontally and derive crown envelope.
        let crowd = crowding_factor(&self.species, neighbours);
        let targets = crown_targets(&self.species, self.age_years, crowd);
        let mut shadow = build_shadow_grid(&self.nodes, neighbours, &targets, ld);
        evaluate_node_exposure(&mut self.nodes, &shadow, &self.species, targets.target_h);

        let horiz_light = Vec3::new(ld.x, 0.0, ld.z);
        let mut active_attractors = sample_attractors(
            &mut self.rng,
            &self.species,
            &targets,
            horiz_light,
            &shadow,
            crowd,
        );

        // Run space colonisation iterations for this year's flush.
        let age_f = f64::from(self.age_years);
        let step_scale = (0.65 + 0.55 * (1.0 - float::exp(-0.12 * age_f))).min(1.15);
        let infl_r = self.species.influence_radius_m * 1.25;
        let kill_r = self.species.kill_distance_m * 0.95;
        let params = StepParams {
            species: &self.species,
            age_years: self.age_years,
            light_dir: ld,
            crowd,
            seg_len: self.species.segment_length_m * step_scale * (1.0 + 0.14 * crowd),
            infl_r2: infl_r * infl_r,
            kill_r2: kill_r * kill_r,
        };
        let sub_steps = if self.age_years <= 6 { 3 } else { 2 };
        for _ in 0..sub_steps {
            if self.nodes.len() >= MAX_NODES || active_attractors.is_empty() {
                break;
            }
            colonisation_step(
                &mut self.nodes,
                &mut active_attractors,
                &mut shadow,
                &params,
            );
        }

        // Self-prune lower branches that have been deeply shaded for several years.
        if self.age_years >= 6 && self.nodes.len() > 16 {
            self_prune_shaded(&mut self.nodes, crowd);
        }

        self.rebuild_outputs();
        Ok(())
    }

    /// Convenience helper to run `years` consecutive annual growth flushes.
    pub fn grow_years(
        &mut self,
        years: u32,
        light_dir: Vec3,
        neighbours: &[NeighbourCanopy],
    ) -> Result<(), PlantError> {
        for _ in 0..years {
            self.grow_year(light_dir, neighbours)?;
        }
        Ok(())
    }

    fn rebuild_outputs(&mut self) {
        self.branches = build_branches(&self.nodes, &self.species);
        self.rebuild_leaves();
        self.update_state_cache();
    }

    fn rebuild_leaves(&mut self) {
        self.leaves = build_leaves(
            &self.branches,
            &self.species,
            &self.season,
            &self.optics,
            self.height(),
            self.seed,
        );
    }

    fn update_state_cache(&mut self) {
        self.state_cache = PlantState {
            age_years: self.age_years,
            day_of_year: self.day_of_year,
            temperature_c: self.temperature_c,
            height_m: self.height(),
            crown_width_m: self.crown_width(),
            branch_count: self.branches.len(),
            leaf_count: self.leaves.len(),
            optics: self.optics,
            season: self.season,
        };
    }
}

impl Simulation for Plant {
    type State = PlantState;
    type Input = PlantInput;

    fn state(&self) -> &Self::State {
        &self.state_cache
    }

    /// Advances time by `dt` seconds where `1.0` second of simulation time
    /// corresponds to one growing season (year) when stepped through `Lockstep`,
    /// accumulating fractional time and firing [`Plant::grow_year`] each whole year.
    fn step(&mut self, dt: Seconds) {
        if !(dt.0.is_finite() && dt.0 > 0.0) {
            return;
        }
        self.year_accumulator += dt.0;
        let ld = self.light_dir;
        let neighbours = self.neighbours.clone();
        while self.year_accumulator >= 1.0 {
            self.year_accumulator -= 1.0;
            let _ = self.grow_year(ld, &neighbours);
        }
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            PlantInput::SetLightDirection(dir) => {
                if let Some(unit) = dir.normalize() {
                    if unit.is_finite() {
                        self.light_dir = unit;
                    }
                }
            }
            PlantInput::SetSeason {
                day_of_year,
                temperature_c,
            } => {
                let _ = self.set_season(day_of_year, temperature_c);
            }
            PlantInput::SetNeighbours(neighbours) => {
                self.neighbours = neighbours;
            }
            PlantInput::GrowYears(years) => {
                let ld = self.light_dir;
                let neighbours = self.neighbours.clone();
                let _ = self.grow_years(years, ld, &neighbours);
            }
        }
    }
}

impl Snapshot for Plant {
    type Snapshot = PlantSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        PlantSnapshot {
            species: self.species,
            seed: self.seed,
            rng: self.rng.clone(),
            age_years: self.age_years,
            day_of_year: self.day_of_year,
            temperature_c: self.temperature_c,
            light_dir: self.light_dir,
            nodes: self.nodes.clone(),
            neighbours: self.neighbours.clone(),
            year_accumulator: self.year_accumulator,
        }
    }

    fn restore(&mut self, snap: &Self::Snapshot) {
        self.species = snap.species;
        self.seed = snap.seed;
        self.rng = snap.rng.clone();
        self.age_years = snap.age_years;
        self.day_of_year = snap.day_of_year;
        self.temperature_c = snap.temperature_c;
        self.light_dir = snap.light_dir;
        self.nodes = snap.nodes.clone();
        self.neighbours = snap.neighbours.clone();
        self.year_accumulator = snap.year_accumulator;
        if let Ok(season) = seasonal_pigments(&self.species, self.day_of_year, self.temperature_c) {
            self.season = season;
            self.optics = model_leaf_optics(&season.pigments);
        }
        self.rebuild_outputs();
    }
}
