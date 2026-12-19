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
    Forest, PlantError, SpeciesKind,
};

use crate::forest_readouts::{
    compute_forest_fingerprint, write_stand_readouts, write_tree_inspection, LastFelledInfo,
};
use crate::forest_scene::ForestScene;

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
    last_felled: LastFelledInfo,
    instances_buf: Vec<f32>,
    fallen_buf: Vec<f32>,
    light_grid_buf: Vec<f32>,
    history_buf: Vec<f32>,
    text: String,
    scene_3d: Option<ForestScene>,
    last_pick: [f64; 2],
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
            last_felled: LastFelledInfo::default(),
            instances_buf: Vec::new(),
            fallen_buf: Vec::new(),
            light_grid_buf: Vec::new(),
            history_buf: Vec::new(),
            text: String::new(),
            scene_3d: None,
            last_pick: [0.0; 2],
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
                self.last_felled.id = 0;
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
            self.last_felled = LastFelledInfo {
                id: f.id,
                species: f.species.name(),
                dbh_cm: f.diameter_cm,
                height_m: f.height_m,
                age: f.fell_year.saturating_sub(f.birth_year),
            };
        }
        self.sync_buffers();
        id
    }

    /// Expands `tree_id` via [`Forest::to_plant`] and serializes its full 3D
    /// branch/leaf summary into `self.text`.
    pub fn inspect_tree_as_plant(&mut self, tree_id: u32) -> Result<usize, PlantError> {
        write_tree_inspection(&mut self.text, &self.forest, tree_id)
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
        if let Some(sc) = self.scene_3d.as_mut() {
            sc.mark_dirty();
        }
    }

    /// Writes live stand readouts as compact JSON without `core::fmt`.
    pub fn write_readouts(&mut self) -> usize {
        write_stand_readouts(
            &mut self.text,
            self.preset,
            self.seed,
            &self.forest,
            self.last_felled,
        )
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

    /// Lazily constructs and returns the 3D [`ForestScene`] for this stand.
    pub fn ensure_scene_3d(&mut self) -> &mut ForestScene {
        let preset = self.preset;
        let forest = &self.forest;
        self.scene_3d
            .get_or_insert_with(|| ForestScene::new(forest, preset))
    }

    /// Returns a read-only reference to the 3D scene if it has been constructed.
    pub fn scene_3d(&self) -> Option<&ForestScene> {
        self.scene_3d.as_ref()
    }

    /// Encodes one 3D frame for a viewport of `width × height` pixels and
    /// returns the command buffer word count.
    pub fn encode_3d(&mut self, width: u32, height: u32) -> usize {
        let preset = self.preset;
        let forest = &self.forest;
        let sc = self
            .scene_3d
            .get_or_insert_with(|| ForestScene::new(forest, preset));
        sc.encode(forest, width, height)
    }

    /// Orbits the 3D camera by `(d_yaw, d_pitch)` radians.
    pub fn orbit_3d(&mut self, d_yaw: f64, d_pitch: f64) {
        self.ensure_scene_3d().camera.orbit(d_yaw, d_pitch);
    }

    /// Zooms the 3D camera distance by `factor`.
    pub fn zoom_3d(&mut self, factor: f64) {
        self.ensure_scene_3d().camera.zoom(factor);
    }

    /// Sets the 3D orbit camera pose directly (preset viewpoints).
    pub fn set_camera_3d(&mut self, yaw: f64, pitch: f64, distance: f64, target_y: f64) {
        let sc = self.ensure_scene_3d();
        sc.camera.yaw = yaw;
        sc.camera.pitch = pitch;
        sc.camera.distance = distance;
        sc.camera.target.y = target_y;
        sc.camera.clamp();
    }

    /// Sets the view-only seasonal day of year (`1..=366`) and air temperature (°C).
    pub fn set_season_3d(&mut self, day_of_year: f64, temp_c: f64) -> Result<(), PlantError> {
        self.ensure_scene_3d().apply_season(day_of_year, temp_c)
    }

    /// Sets the view-only sun hour UTC (`5..=21`) for sky and shadow shafts.
    pub fn set_sun_hour_3d(&mut self, hour_utc: f64) -> Result<(), PlantError> {
        self.ensure_scene_3d().set_sun_hour(hour_utc)
    }

    /// Enables or disables rolling hillside terrain on the 3D forest scene.
    pub fn set_hillside_3d(&mut self, enabled: bool) {
        self.ensure_scene_3d().set_hillside(enabled);
    }

    /// Serialises progressive CC0 `.sbtex` texture bindings JSON into `self.text`
    /// and returns its UTF-8 byte length.
    pub fn write_texture_bindings_3d(&mut self) -> usize {
        let json = self.ensure_scene_3d().texture_bindings_json();
        self.text = json;
        self.text.len()
    }

    /// Ray-picks the 3D forest floor through `(ndc_x, ndc_y)` and stores the
    /// hit `(x, z)` in `self.last_pick`. Returns `true` on hit.
    pub fn pick_ground_3d(&mut self, ndc_x: f64, ndc_y: f64) -> bool {
        let hit = self.ensure_scene_3d().pick(ndc_x, ndc_y);
        if let Some(xz) = hit {
            self.last_pick = xz;
            true
        } else {
            false
        }
    }

    /// World X coordinate (metres) of the last successful 3D ground pick.
    pub fn last_pick_x(&self) -> f64 {
        self.last_pick[0]
    }

    /// World Z coordinate (metres) of the last successful 3D ground pick.
    pub fn last_pick_z(&self) -> f64 {
        self.last_pick[1]
    }

    /// Deterministic 64-bit FNV-1a fingerprint of the simulation state
    /// (independent of view-only 3D season/camera state).
    pub fn fingerprint(&self) -> u64 {
        compute_forest_fingerprint(&self.forest)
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
