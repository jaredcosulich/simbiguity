//! Browser WASM view state for individual-based forest gap dynamics
//! ([`simbiguity_plants::Forest`]): packed tree & fallen-log instance buffers,
//! Beer–Lambert forest-floor light grid, 500-year species composition history,
//! keyframe snapshots for instant scrubbing, and on-demand `to_plant` expansion.

use std::string::String;
use std::vec::Vec;

use simbiguity_core::{Rng, Snapshot};
use simbiguity_math::Vec3;
use simbiguity_plants::{
    forest::{species_index, ForestSnapshot},
    self_thinning_slope, Forest, PlantError, SpeciesKind,
};
use simbiguity_plot::json::{push_fixed, push_u64};

/// Floats per recorded year in [`ForestView::history_ptr`]:
/// `[year, ba_birch, ba_pine, ba_oak, ba_maple, ba_beech, total_ba, stems, density_ha, mean_mass_kg, floor_light, mean_lai]`.
pub const HISTORY_STRIDE: usize = 12;

/// Floats per fallen log in [`ForestView::fallen_ptr`]:
/// `[x, z, dbh_cm, height_m, species_code, fell_year, fall_angle_rad, id]`.
pub const FALLEN_STRIDE: usize = 8;

/// Built-in forest demo presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForestPreset {
    /// Bare clearing (`60 × 60 m`) progressing from pioneer birch thicket to beech climax.
    Succession = 0,
    /// Mature forest struck by a central windthrow storm at year 220, showing gap recovery.
    StormGap = 1,
    /// Overcrowded even-aged birch plantation (`40 × 40 m`) self-thinning along Yoda's −3/2 law.
    Plantation = 2,
}

impl ForestPreset {
    /// Decodes a numeric WASM preset code (`0..=2`).
    pub const fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Succession),
            1 => Some(Self::StormGap),
            2 => Some(Self::Plantation),
            _ => None,
        }
    }

    /// Stable lowercase slug for URL hashes and readouts.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Succession => "succession",
            Self::StormGap => "storm-gap",
            Self::Plantation => "plantation",
        }
    }

    /// Stand extent `[width_x_m, depth_z_m]` for this preset.
    pub const fn extent(self) -> [f64; 2] {
        match self {
            Self::Succession | Self::StormGap => [60.0, 60.0],
            Self::Plantation => [40.0, 40.0],
        }
    }
}

/// Complete browser view owning a [`Forest`] simulation and its flat typed-array
/// transfer buffers.
pub struct ForestView {
    preset: ForestPreset,
    seed: u64,
    /// Underlying deterministic forest gap simulation.
    pub forest: Forest,
    /// Snapshots cached every 25 years for fast backward scrubbing.
    keyframes: Vec<(u32, ForestSnapshot)>,
    storm_triggered: bool,
    last_felled_id: u32,
    last_felled_species: &'static str,
    last_felled_dbh: f64,
    last_felled_height: f64,
    last_felled_age: u32,
    instances_buf: Vec<f32>,
    fallen_buf: Vec<f32>,
    light_grid_buf: Vec<f32>,
    history_buf: Vec<f32>,
    text: String,
}

impl ForestView {
    /// Creates a new forest view for `preset` and `seed`.
    pub fn new(preset: ForestPreset, seed: u64) -> Result<Self, PlantError> {
        let mut forest = Forest::new(preset.extent(), seed)?;
        if preset == ForestPreset::Plantation {
            seed_overcrowded_plantation(&mut forest, seed)?;
        }
        let snap0 = forest.snapshot();
        let mut view = Self {
            preset,
            seed,
            forest,
            keyframes: std::vec![(0, snap0)],
            storm_triggered: false,
            last_felled_id: 0,
            last_felled_species: "",
            last_felled_dbh: 0.0,
            last_felled_height: 0.0,
            last_felled_age: 0,
            instances_buf: Vec::new(),
            fallen_buf: Vec::new(),
            light_grid_buf: Vec::new(),
            history_buf: Vec::new(),
            text: String::new(),
        };
        view.sync_buffers();
        Ok(view)
    }

    /// Advances the stand by `years` annual steps (capped at year 500).
    pub fn step_years(&mut self, years: u32) {
        let target = self.forest.year().saturating_add(years).min(500);
        self.advance_to(target);
        self.sync_buffers();
    }

    /// deterministically scrubs the forest to `target_year` (`0..=500`), using
    /// cached 25-year keyframes when scrubbing backward.
    pub fn set_year(&mut self, target_year: u32) {
        let target = target_year.min(500);
        let cur = self.forest.year();
        if target == cur {
            return;
        }
        if target < cur {
            let mut best_idx = 0usize;
            for (i, (yr, _)) in self.keyframes.iter().enumerate() {
                if *yr <= target {
                    best_idx = i;
                } else {
                    break;
                }
            }
            let (snap_yr, snap) = self.keyframes[best_idx].clone();
            self.forest.restore(&snap);
            if self.preset == ForestPreset::StormGap && snap_yr < 220 {
                self.storm_triggered = false;
            }
            if target < 220 && self.preset == ForestPreset::StormGap {
                self.last_felled_id = 0;
            }
        }
        self.advance_to(target);
        self.sync_buffers();
    }

    fn advance_to(&mut self, target: u32) {
        while self.forest.year() < target {
            self.forest.step_year();
            let yr = self.forest.year();
            if self.preset == ForestPreset::StormGap && yr == 220 && !self.storm_triggered {
                let ext = self.forest.extent();
                self.forest
                    .windthrow(Vec3::new(ext[0] * 0.5, 0.0, ext[1] * 0.5), 14.5, 0.96);
                self.storm_triggered = true;
            }
            if yr % 25 == 0 && !self.keyframes.iter().any(|(k, _)| *k == yr) {
                self.keyframes.push((yr, self.forest.snapshot()));
            }
        }
    }

    fn invalidate_future_keyframes(&mut self) {
        let cur = self.forest.year();
        self.keyframes.retain(|(yr, _)| *yr <= cur);
    }

    /// Triggers a windthrow patch centered at `(cx, cz)` with `radius` and `severity`.
    pub fn trigger_storm(&mut self, cx: f64, cz: f64, radius: f64, severity: f64) -> usize {
        self.invalidate_future_keyframes();
        let felled = self
            .forest
            .windthrow(Vec3::new(cx, 0.0, cz), radius, severity);
        self.sync_buffers();
        felled
    }

    /// Applies cell-level disturbance over `[ix0..=ix1] × [iz0..=iz1]`.
    pub fn disturb_rect(&mut self, ix0: u32, iz0: u32, ix1: u32, iz1: u32) -> usize {
        self.invalidate_future_keyframes();
        let (nx, nz) = self.forest.grid_dims();
        let x0 = (ix0 as usize).min(nx.saturating_sub(1));
        let z0 = (iz0 as usize).min(nz.saturating_sub(1));
        let x1 = (ix1 as usize).min(nx.saturating_sub(1));
        let z1 = (iz1 as usize).min(nz.saturating_sub(1));
        let mut cells = Vec::new();
        for iz in z0..=z1 {
            for ix in x0..=x1 {
                cells.push((ix, iz));
            }
        }
        let felled = self.forest.disturb(&cells);
        self.sync_buffers();
        felled
    }

    /// Fells the nearest/tallest tree around `(x, z)` and records its details.
    pub fn fell_at(&mut self, x: f64, z: f64) -> u32 {
        self.invalidate_future_keyframes();
        let Some(id) = self.forest.fell_nearest(Vec3::new(x, 0.0, z), 5.5) else {
            return 0;
        };
        if let Some(f) = self.forest.fallen_trees().iter().rev().find(|t| t.id == id) {
            self.last_felled_id = f.id;
            self.last_felled_species = f.species.name();
            self.last_felled_dbh = f.diameter_cm;
            self.last_felled_height = f.height_m;
            self.last_felled_age = f.fell_year.saturating_sub(f.birth_year);
        }
        self.sync_buffers();
        id
    }

    /// Expands `tree_id` via [`Forest::to_plant`] and serializes its full 3D
    /// branch/leaf summary into `self.text`.
    pub fn inspect_tree_as_plant(&mut self, tree_id: u32) -> Result<usize, PlantError> {
        let tree = self
            .forest
            .trees()
            .iter()
            .copied()
            .find(|t| t.id == tree_id)
            .ok_or(PlantError::InvalidParameter("unknown forest tree_id"))?;
        let plant = self.forest.to_plant(tree_id)?;
        self.text.clear();
        self.text.push_str("{\"id\":");
        push_u64(&mut self.text, u64::from(tree.id));
        self.text.push_str(",\"species\":\"");
        self.text.push_str(tree.species.name());
        self.text.push('"');
        push_kv_u64(&mut self.text, "birthYear", u64::from(tree.birth_year));
        push_kv_u64(&mut self.text, "ageYears", u64::from(tree.age_years));
        push_kv_fixed(&mut self.text, "dbhCm", tree.diameter_cm, 1);
        push_kv_fixed(&mut self.text, "heightM", tree.height_m, 1);
        push_kv_fixed(&mut self.text, "light", tree.light, 2);
        push_kv_u64(
            &mut self.text,
            "plantBranches",
            plant.branches().len() as u64,
        );
        push_kv_u64(&mut self.text, "plantLeaves", plant.leaves().len() as u64);
        push_kv_fixed(&mut self.text, "plantHeightM", plant.height(), 2);
        push_kv_fixed(&mut self.text, "plantCrownM", plant.crown_width(), 2);
        self.text.push('}');
        Ok(self.text.len())
    }

    fn sync_buffers(&mut self) {
        self.forest.pack_instances(&mut self.instances_buf);

        self.fallen_buf.clear();
        let fallen = self.forest.fallen_trees();
        self.fallen_buf.reserve(fallen.len() * FALLEN_STRIDE);
        for f in fallen {
            self.fallen_buf.push(f.position.x as f32);
            self.fallen_buf.push(f.position.z as f32);
            self.fallen_buf.push(f.diameter_cm as f32);
            self.fallen_buf.push(f.height_m as f32);
            self.fallen_buf.push(species_index(f.species) as f32);
            self.fallen_buf.push(f.fell_year as f32);
            self.fallen_buf.push(f.fall_angle_rad as f32);
            self.fallen_buf.push(f.id as f32);
        }

        self.light_grid_buf.clear();
        for &v in self.forest.floor_light_grid() {
            self.light_grid_buf.push(v as f32);
        }

        self.history_buf.clear();
        let hist = self.forest.history();
        self.history_buf.reserve(hist.len() * HISTORY_STRIDE);
        for rec in hist {
            let ba_birch = rec.basal_area_m2_ha[species_index(SpeciesKind::Birch)];
            let ba_pine = rec.basal_area_m2_ha[species_index(SpeciesKind::Pine)];
            let ba_oak = rec.basal_area_m2_ha[species_index(SpeciesKind::Oak)];
            let ba_maple = rec.basal_area_m2_ha[species_index(SpeciesKind::Maple)];
            let ba_beech = rec.basal_area_m2_ha[species_index(SpeciesKind::Beech)];
            let total_ba: f64 = rec.basal_area_m2_ha.iter().sum();
            self.history_buf.push(rec.year as f32);
            self.history_buf.push(ba_birch as f32);
            self.history_buf.push(ba_pine as f32);
            self.history_buf.push(ba_oak as f32);
            self.history_buf.push(ba_maple as f32);
            self.history_buf.push(ba_beech as f32);
            self.history_buf.push(total_ba as f32);
            self.history_buf.push(rec.tree_count as f32);
            self.history_buf.push(rec.density_per_ha as f32);
            self.history_buf.push(rec.mean_mass_kg as f32);
            self.history_buf.push(rec.mean_floor_light as f32);
            self.history_buf.push(rec.mean_lai as f32);
        }
    }

    /// Computes live Yoda self-thinning slope across closed-canopy thinning years.
    fn compute_yoda_slope(&self) -> f64 {
        let hist = self.forest.history();
        let mut peak_density = 0.0_f64;
        let mut samples = Vec::new();
        for rec in hist {
            if rec.density_per_ha > peak_density {
                peak_density = rec.density_per_ha;
            }
            if rec.year >= 12
                && rec.tree_count >= 25
                && rec.density_per_ha < peak_density * 0.88
                && rec.mean_lai >= 1.5
                && rec.mean_mass_kg > 1.0
            {
                samples.push((rec.density_per_ha, rec.mean_mass_kg));
            }
        }
        self_thinning_slope(&samples)
    }

    /// Writes live stand readouts as compact JSON without `core::fmt`.
    pub fn write_readouts(&mut self) -> usize {
        self.text.clear();
        let ext = self.forest.extent();
        let (nx, nz) = self.forest.grid_dims();
        let trees = self.forest.trees();
        let mut max_h = 0.0_f64;
        let mut max_dbh = 0.0_f64;
        for t in trees {
            if t.height_m > max_h {
                max_h = t.height_m;
            }
            if t.diameter_cm > max_dbh {
                max_dbh = t.diameter_cm;
            }
        }
        let ba = self.forest.basal_area_by_species();
        let total_ba: f64 = ba.iter().map(|(_, v)| *v).sum();
        let density_ha = if self.forest.area_ha() > 0.0 {
            trees.len() as f64 / self.forest.area_ha()
        } else {
            0.0
        };
        let last_rec = self.forest.history().last();
        let mean_light = last_rec.map_or(1.0, |r| r.mean_floor_light);
        let mean_lai = last_rec.map_or(0.0, |r| r.mean_lai);
        let mean_mass = last_rec.map_or(0.0, |r| r.mean_mass_kg);
        let yoda = self.compute_yoda_slope();

        self.text.push_str("{\"preset\":\"");
        self.text.push_str(self.preset.slug());
        self.text.push('"');
        push_kv_u64(&mut self.text, "seed", self.seed);
        push_kv_u64(&mut self.text, "year", u64::from(self.forest.year()));
        push_kv_fixed(&mut self.text, "extentX", ext[0], 1);
        push_kv_fixed(&mut self.text, "extentZ", ext[1], 1);
        push_kv_u64(&mut self.text, "gridNx", nx as u64);
        push_kv_u64(&mut self.text, "gridNz", nz as u64);
        push_kv_u64(&mut self.text, "treeCount", trees.len() as u64);
        push_kv_u64(
            &mut self.text,
            "fallenCount",
            self.forest.fallen_trees().len() as u64,
        );
        push_kv_fixed(&mut self.text, "densityHa", density_ha, 0);
        push_kv_fixed(&mut self.text, "totalBa", total_ba, 2);
        push_kv_fixed(
            &mut self.text,
            "baBirch",
            ba[species_index(SpeciesKind::Birch)].1,
            2,
        );
        push_kv_fixed(
            &mut self.text,
            "baPine",
            ba[species_index(SpeciesKind::Pine)].1,
            2,
        );
        push_kv_fixed(
            &mut self.text,
            "baOak",
            ba[species_index(SpeciesKind::Oak)].1,
            2,
        );
        push_kv_fixed(
            &mut self.text,
            "baMaple",
            ba[species_index(SpeciesKind::Maple)].1,
            2,
        );
        push_kv_fixed(
            &mut self.text,
            "baBeech",
            ba[species_index(SpeciesKind::Beech)].1,
            2,
        );
        push_kv_fixed(
            &mut self.text,
            "pioneerStemShare",
            self.forest.pioneer_stem_share(),
            3,
        );
        push_kv_fixed(
            &mut self.text,
            "tolerantBaShare",
            self.forest.shade_tolerant_basal_area_share(),
            3,
        );
        push_kv_fixed(&mut self.text, "meanFloorLight", mean_light, 3);
        push_kv_fixed(&mut self.text, "meanLai", mean_lai, 2);
        push_kv_fixed(&mut self.text, "meanMassKg", mean_mass, 1);
        push_kv_fixed(&mut self.text, "maxHeightM", max_h, 1);
        push_kv_fixed(&mut self.text, "maxDbhCm", max_dbh, 1);
        push_kv_fixed(&mut self.text, "yodaSlope", yoda, 2);
        push_kv_u64(
            &mut self.text,
            "lastFelledId",
            u64::from(self.last_felled_id),
        );
        self.text.push_str(",\"lastFelledSpecies\":\"");
        self.text.push_str(self.last_felled_species);
        self.text.push('"');
        push_kv_fixed(&mut self.text, "lastFelledDbhCm", self.last_felled_dbh, 1);
        push_kv_fixed(
            &mut self.text,
            "lastFelledHeightM",
            self.last_felled_height,
            1,
        );
        push_kv_u64(
            &mut self.text,
            "lastFelledAge",
            u64::from(self.last_felled_age),
        );
        self.text.push('}');
        self.text.len()
    }

    /// Pointer to packed living tree instances (`10` floats per tree).
    pub fn instances_ptr(&self) -> *const f32 {
        self.instances_buf.as_ptr()
    }

    /// Float length of the packed living tree instance buffer.
    pub fn instances_len(&self) -> usize {
        self.instances_buf.len()
    }

    /// Pointer to packed fallen logs (`8` floats per log).
    pub fn fallen_ptr(&self) -> *const f32 {
        self.fallen_buf.as_ptr()
    }

    /// Float length of the packed fallen log buffer.
    pub fn fallen_len(&self) -> usize {
        self.fallen_buf.len()
    }

    /// Pointer to the `nx × nz` forest-floor relative light grid.
    pub fn light_grid_ptr(&self) -> *const f32 {
        self.light_grid_buf.as_ptr()
    }

    /// Float length of the forest-floor light grid.
    pub fn light_grid_len(&self) -> usize {
        self.light_grid_buf.len()
    }

    /// Pointer to the species composition history buffer (`12` floats per year).
    pub fn history_ptr(&self) -> *const f32 {
        self.history_buf.as_ptr()
    }

    /// Float length of the species composition history buffer.
    pub fn history_len(&self) -> usize {
        self.history_buf.len()
    }

    /// Pointer to the UTF-8 JSON readout buffer.
    pub fn text_ptr(&self) -> *const u8 {
        self.text.as_ptr()
    }
}

/// Plants a dense even-aged Scots pine plantation (`900` stems on `40 × 40 m`)
/// with natural recruitment disabled so canopy closure drives classic Yoda −3/2
/// self-thinning.
pub(crate) fn seed_overcrowded_plantation(
    forest: &mut Forest,
    seed: u64,
) -> Result<(), PlantError> {
    forest.set_recruitment(false);
    let ext = forest.extent();
    let mut rng = Rng::new(seed ^ 0xA5A5_5A5A_1357_2468);
    let cols = 30usize;
    let rows = 30usize;
    let dx = ext[0] / cols as f64;
    let dz = ext[1] / rows as f64;
    for r in 0..rows {
        for c in 0..cols {
            let x = ((c as f64 + 0.15 + 0.70 * rng.next_f64()) * dx)
                .max(0.2)
                .min(ext[0] - 0.2);
            let z = ((r as f64 + 0.15 + 0.70 * rng.next_f64()) * dz)
                .max(0.2)
                .min(ext[1] - 0.2);
            // Small natural initial diameter variation seeds asymmetric light competition.
            let dbh = 2.0 + 1.6 * rng.next_f64();
            forest.plant_tree_with_dbh(SpeciesKind::Pine, Vec3::new(x, 0.0, z), dbh)?;
        }
    }
    Ok(())
}

#[inline(never)]
fn push_kv_fixed(out: &mut String, key: &str, value: f64, decimals: u32) {
    out.push_str(",\"");
    out.push_str(key);
    out.push_str("\":");
    push_fixed(out, value, decimals);
}

#[inline(never)]
fn push_kv_u64(out: &mut String, key: &str, value: u64) {
    out.push_str(",\"");
    out.push_str(key);
    out.push_str("\":");
    push_u64(out, value);
}
