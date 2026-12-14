//! Individual-based forest gap dynamics and ecological succession
//! (JABOWA, Botkin et al. 1972; SORTIE, Pacala et al. 1996).
//!
//! Hundreds or thousands of individual trees compete for sunlight through a
//! Beer–Lambert canopy extinction grid coupled with [`crate::ShadowGrid`]:
//! fast, light-demanding pioneers (birch, pine) flood open clearings and gaps,
//! shade-tolerant climax species (beech, maple) establish beneath them and
//! eventually dominate stand basal area, overcrowded stands self-thin along
//! Yoda's −3/2 power law, and any individual tree can be expanded on demand
//! into a full 3D [`crate::Plant`] shaped by its living forest neighbours.

pub mod canopy;
mod disturbance;
pub mod dynamics;
pub mod traits;
mod types;

#[cfg(test)]
mod tests;

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::Vec3;

use crate::error::PlantError;
use crate::species::SpeciesKind;

use canopy::StandCanopy;
use dynamics::{grow_and_thin_trees, recruit_seedlings, summarize_year};
use traits::clamp_f64;

pub use traits::{
    beer_lambert_light, crown_base_height, crown_leaf_area_m2, crown_radius_from_dbh,
    height_from_dbh, light_growth_modifier, optimal_dbh_increment_cm, self_thinning_slope,
    species_index, stem_basal_area_m2, tree_biomass_kg, ForestTraits, DEFAULT_EXTINCTION_K,
    SPECIES_COUNT,
};
pub use types::{
    FallenTree, ForestInput, ForestSnapshot, ForestState, ForestTree, ForestYearRecord,
    DEFAULT_SUCCESSION_POOL, FOREST_INSTANCE_STRIDE,
};

/// Deterministic individual-based forest gap model (`JABOWA` / `SORTIE`).
#[derive(Debug, Clone)]
pub struct Forest {
    extent: [f64; 2],
    seed: u64,
    rng: Rng,
    year: u32,
    next_id: u32,
    trees: Vec<ForestTree>,
    fallen: Vec<FallenTree>,
    light_dir: Vec3,
    extinction_k: f64,
    recruitment_enabled: bool,
    species_pool: Vec<SpeciesKind>,
    canopy: StandCanopy,
    history: Vec<ForestYearRecord>,
    state_cache: ForestState,
    year_accumulator: f64,
}

impl Forest {
    /// Creates an empty bare-clearing forest stand covering
    /// `[0, extent[0]] × [0, extent[1]]` metres, deterministically seeded by `seed`.
    pub fn new(extent: [f64; 2], seed: u64) -> Result<Self, PlantError> {
        if !(extent[0].is_finite() && extent[1].is_finite() && extent[0] >= 4.0 && extent[1] >= 4.0)
        {
            return Err(PlantError::InvalidParameter(
                "forest extent dimensions must be finite and >= 4 m",
            ));
        }
        let canopy = StandCanopy::new(extent);
        let light_dir = Vec3::new(0.28, 0.90, 0.34).normalize().unwrap_or(Vec3::Y);
        let init_rec = ForestYearRecord {
            year: 0,
            basal_area_m2_ha: [0.0; SPECIES_COUNT],
            stem_counts: [0; SPECIES_COUNT],
            tree_count: 0,
            density_per_ha: 0.0,
            mean_mass_kg: 0.0,
            mean_floor_light: 1.0,
            mean_lai: 0.0,
        };
        let state_cache = ForestState {
            year: 0,
            tree_count: 0,
            fallen_count: 0,
            total_basal_area_m2_ha: 0.0,
            mean_floor_light: 1.0,
            mean_lai: 0.0,
            basal_area_by_species: [0.0; SPECIES_COUNT],
            stem_counts_by_species: [0; SPECIES_COUNT],
        };
        Ok(Self {
            extent,
            seed,
            rng: Rng::new(seed),
            year: 0,
            next_id: 1,
            trees: Vec::new(),
            fallen: Vec::new(),
            light_dir,
            extinction_k: DEFAULT_EXTINCTION_K,
            recruitment_enabled: true,
            species_pool: DEFAULT_SUCCESSION_POOL.to_vec(),
            canopy,
            history: vec![init_rec],
            state_cache,
            year_accumulator: 0.0,
        })
    }

    /// Stand width and depth `[extent_x_m, extent_z_m]`.
    pub fn extent(&self) -> [f64; 2] {
        self.extent
    }

    /// Stand area in hectares (`extent_x * extent_z / 10_000`).
    pub fn area_ha(&self) -> f64 {
        (self.extent[0] * self.extent[1]) / 10_000.0
    }

    /// Deterministic seed used to construct this stand.
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// Current simulated year.
    pub fn year(&self) -> u32 {
        self.year
    }

    /// Living trees currently standing in the forest.
    pub fn trees(&self) -> &[ForestTree] {
        &self.trees
    }

    /// Recent fallen canopy trees (from windthrow, disturbance, felling, or senescence).
    pub fn fallen_trees(&self) -> &[FallenTree] {
        &self.fallen
    }

    /// Annual stand composition time series recorded from year 0.
    pub fn history(&self) -> &[ForestYearRecord] {
        &self.history
    }

    /// Horizontal canopy/disturbance grid dimensions `(nx, nz)`.
    pub fn grid_dims(&self) -> (usize, usize) {
        (self.canopy.nx, self.canopy.nz)
    }

    /// Maps a world `(x, z)` position to its canopy/disturbance cell `(ix, iz)`.
    pub fn cell_for_position(&self, pos: Vec3) -> (usize, usize) {
        self.canopy.position_to_cell(pos.x, pos.z)
    }

    /// Forest-floor relative light grid (`nx * nz`, row-major `ix + nx * iz`).
    pub fn floor_light_grid(&self) -> &[f64] {
        &self.canopy.floor_light
    }

    /// Enables or disables natural annual seedling recruitment (useful for
    /// pure even-aged self-thinning plantation experiments).
    pub fn set_recruitment(&mut self, enabled: bool) {
        self.recruitment_enabled = enabled;
    }

    /// Overrides the species pool available for natural seed-rain recruitment.
    pub fn set_species_pool(&mut self, pool: &[SpeciesKind]) {
        self.species_pool.clear();
        self.species_pool.extend_from_slice(pool);
    }

    /// Sets the Beer–Lambert canopy extinction coefficient `k` (default `0.5`).
    pub fn set_extinction_k(&mut self, k: f64) -> Result<(), PlantError> {
        if !(k.is_finite() && k > 0.0 && k <= 2.0) {
            return Err(PlantError::InvalidParameter(
                "extinction_k must be finite and in (0, 2]",
            ));
        }
        self.extinction_k = k;
        Ok(())
    }

    /// Plants a single seedling of `species` at `position` (`x, z` within extent)
    /// and returns its unique `tree_id`.
    pub fn plant_seedling(
        &mut self,
        species: SpeciesKind,
        position: Vec3,
    ) -> Result<u32, PlantError> {
        self.plant_tree_with_dbh(species, position, 1.2)
    }

    /// Plants a tree of `species` at `position` with initial stem DBH `diameter_cm`.
    pub fn plant_tree_with_dbh(
        &mut self,
        species: SpeciesKind,
        position: Vec3,
        diameter_cm: f64,
    ) -> Result<u32, PlantError> {
        if !(position.is_finite() && diameter_cm.is_finite() && diameter_cm > 0.0) {
            return Err(PlantError::InvalidParameter(
                "seedling position and diameter_cm must be finite and positive",
            ));
        }
        let px = clamp_f64(position.x, 0.0, self.extent[0]);
        let pz = clamp_f64(position.z, 0.0, self.extent[1]);
        let traits = ForestTraits::for_species(species);
        let d = diameter_cm.min(traits.max_diameter_cm);
        let h = height_from_dbh(d, &traits);
        let r = crown_radius_from_dbh(d, &traits);
        let cb = crown_base_height(h, &traits);
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        let light = self
            .canopy
            .light_at(Vec3::new(px, h * 0.75, pz), self.extinction_k);
        self.trees.push(ForestTree {
            id,
            species,
            position: Vec3::new(px, 0.0, pz),
            diameter_cm: d,
            height_m: h,
            crown_radius_m: r,
            crown_base_m: cb,
            age_years: 0,
            birth_year: self.year,
            light,
            stress_years: 0,
        });
        self.sync_state_cache();
        Ok(id)
    }

    /// Advances the forest by one annual JABOWA/SORTIE step: canopy light
    /// calculation, diameter/height growth, stress & longevity mortality, and
    /// natural seedling recruitment.
    pub fn step_year(&mut self) {
        self.canopy
            .evaluate_stand(&mut self.trees, self.extinction_k, self.light_dir);
        self.year = self.year.saturating_add(1);
        grow_and_thin_trees(
            &mut self.trees,
            &mut self.fallen,
            &self.canopy,
            &mut self.rng,
            self.year,
        );
        if self.recruitment_enabled && !self.species_pool.is_empty() {
            recruit_seedlings(
                &mut self.trees,
                &mut self.next_id,
                &self.canopy,
                &self.species_pool,
                &mut self.rng,
                self.year,
            );
        }
        self.canopy
            .evaluate_stand(&mut self.trees, self.extinction_k, self.light_dir);
        let rec = summarize_year(self.year, &self.trees, &self.canopy);
        self.history.push(rec);
        self.sync_state_cache();
    }

    /// Convenience helper advancing `years` consecutive annual steps.
    pub fn step_years(&mut self, years: u32) {
        for _ in 0..years {
            self.step_year();
        }
    }

    /// Basal area (`m²/ha`) per species in [`SpeciesKind::ALL`] order.
    pub fn basal_area_by_species(&self) -> [(SpeciesKind, f64); SPECIES_COUNT] {
        let mut out = [(SpeciesKind::Oak, 0.0_f64); SPECIES_COUNT];
        for (i, &kind) in SpeciesKind::ALL.iter().enumerate() {
            out[i] = (kind, self.state_cache.basal_area_by_species[i]);
        }
        out
    }

    /// Living stem count per species in [`SpeciesKind::ALL`] order.
    pub fn stem_counts_by_species(&self) -> [(SpeciesKind, u32); SPECIES_COUNT] {
        let mut out = [(SpeciesKind::Oak, 0u32); SPECIES_COUNT];
        for (i, &kind) in SpeciesKind::ALL.iter().enumerate() {
            out[i] = (kind, self.state_cache.stem_counts_by_species[i]);
        }
        out
    }

    /// Share (`0..=1`) of living stems belonging to pioneer species (birch, pine).
    pub fn pioneer_stem_share(&self) -> f64 {
        if self.trees.is_empty() {
            return 0.0;
        }
        let pioneers = self
            .trees
            .iter()
            .filter(|t| ForestTraits::for_species(t.species).is_pioneer)
            .count();
        pioneers as f64 / self.trees.len() as f64
    }

    /// Share (`0..=1`) of total stand basal area belonging to shade-tolerant
    /// climax species (beech, maple, hedge).
    pub fn shade_tolerant_basal_area_share(&self) -> f64 {
        let total = self.state_cache.total_basal_area_m2_ha;
        if total <= 1e-12 {
            return 0.0;
        }
        let mut tolerant = 0.0;
        for (i, &kind) in SpeciesKind::ALL.iter().enumerate() {
            if ForestTraits::for_species(kind).is_shade_tolerant {
                tolerant += self.state_cache.basal_area_by_species[i];
            }
        }
        clamp_f64(tolerant / total, 0.0, 1.0)
    }

    /// Cheap O(1) point query returning relative canopy light `I / I_0 ∈ [0, 1]`
    /// at world point `pos`.
    pub fn light_at(&self, pos: Vec3) -> f64 {
        self.canopy.light_at(pos, self.extinction_k)
    }

    /// Cheap O(1) point query returning maximum canopy height (m) at `(x, z)`.
    pub fn canopy_height_at(&self, x: f64, z: f64) -> f64 {
        let (ix, iz) = self.canopy.position_to_cell(x, z);
        self.canopy.cell_max_height[self.canopy.cell_index(ix, iz)]
    }

    /// Packs all living trees into a flat `f32` instance buffer (`10` floats per tree):
    /// `[x, z, diameter_cm, height_m, crown_radius_m, crown_base_m, species_code, light, age_years, id]`.
    pub fn pack_instances(&self, out: &mut Vec<f32>) {
        out.clear();
        out.reserve(self.trees.len() * FOREST_INSTANCE_STRIDE);
        for t in &self.trees {
            out.push(t.position.x as f32);
            out.push(t.position.z as f32);
            out.push(t.diameter_cm as f32);
            out.push(t.height_m as f32);
            out.push(t.crown_radius_m as f32);
            out.push(t.crown_base_m as f32);
            out.push(species_index(t.species) as f32);
            out.push(t.light as f32);
            out.push(t.age_years as f32);
            out.push(t.id as f32);
        }
    }

    pub(super) fn sync_state_cache(&mut self) {
        let rec = summarize_year(self.year, &self.trees, &self.canopy);
        let total_ba: f64 = rec.basal_area_m2_ha.iter().sum();
        self.state_cache = ForestState {
            year: self.year,
            tree_count: self.trees.len(),
            fallen_count: self.fallen.len(),
            total_basal_area_m2_ha: total_ba,
            mean_floor_light: rec.mean_floor_light,
            mean_lai: rec.mean_lai,
            basal_area_by_species: rec.basal_area_m2_ha,
            stem_counts_by_species: rec.stem_counts,
        };
    }
}

impl Simulation for Forest {
    type State = ForestState;
    type Input = ForestInput;

    fn state(&self) -> &Self::State {
        &self.state_cache
    }

    /// Advances simulation time where `1.0` second corresponds to one forest year,
    /// firing [`Forest::step_year`] for each whole accumulated year.
    fn step(&mut self, dt: Seconds) {
        if !(dt.0.is_finite() && dt.0 > 0.0) {
            return;
        }
        self.year_accumulator += dt.0;
        while self.year_accumulator >= 1.0 {
            self.year_accumulator -= 1.0;
            self.step_year();
        }
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            ForestInput::StepYears(n) => self.step_years(n),
            ForestInput::PlantSeedling { species, position } => {
                let _ = self.plant_seedling(species, position);
            }
            ForestInput::DisturbCells(cells) => {
                self.disturb(&cells);
            }
            ForestInput::Windthrow {
                center,
                radius_m,
                severity,
            } => {
                self.windthrow(center, radius_m, severity);
            }
            ForestInput::FellTree(id) => {
                self.fell_tree(id);
            }
            ForestInput::SetRecruitment(enabled) => {
                self.set_recruitment(enabled);
            }
            ForestInput::SetLightDirection(dir) => {
                if let Some(u) = dir.normalize() {
                    if u.is_finite() {
                        self.light_dir = u;
                    }
                }
            }
        }
    }
}

impl Snapshot for Forest {
    type Snapshot = ForestSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        ForestSnapshot {
            extent: self.extent,
            seed: self.seed,
            rng: self.rng.clone(),
            year: self.year,
            next_id: self.next_id,
            trees: self.trees.clone(),
            fallen: self.fallen.clone(),
            light_dir: self.light_dir,
            extinction_k: self.extinction_k,
            recruitment_enabled: self.recruitment_enabled,
            species_pool: self.species_pool.clone(),
            year_accumulator: self.year_accumulator,
            history: self.history.clone(),
        }
    }

    fn restore(&mut self, snap: &Self::Snapshot) {
        self.extent = snap.extent;
        self.seed = snap.seed;
        self.rng = snap.rng.clone();
        self.year = snap.year;
        self.next_id = snap.next_id;
        self.trees = snap.trees.clone();
        self.fallen = snap.fallen.clone();
        self.light_dir = snap.light_dir;
        self.extinction_k = snap.extinction_k;
        self.recruitment_enabled = snap.recruitment_enabled;
        self.species_pool = snap.species_pool.clone();
        self.year_accumulator = snap.year_accumulator;
        self.history = snap.history.clone();
        self.canopy = StandCanopy::new(self.extent);
        self.canopy
            .evaluate_stand(&mut self.trees, self.extinction_k, self.light_dir);
        self.sync_state_cache();
    }
}
