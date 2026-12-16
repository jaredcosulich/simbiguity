//! JSON readout serialization, `Forest::to_plant` inspection, Yoda self-thinning
//! slope calculation, and simulation-only FNV-1a fingerprinting for [`crate::forest::ForestView`].

use std::string::String;
use std::vec::Vec;

use simbiguity_plants::{
    forest::species_index, self_thinning_slope, Forest, PlantError, SpeciesKind,
};
use simbiguity_plot::json::{push_fixed, push_u64};

use crate::forest::ForestPreset;

/// Summary of the most recently felled individual tree for readout reporting.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LastFelledInfo {
    pub(crate) id: u32,
    pub(crate) species: &'static str,
    pub(crate) dbh_cm: f64,
    pub(crate) height_m: f64,
    pub(crate) age: u32,
}

impl Default for LastFelledInfo {
    fn default() -> Self {
        Self {
            id: 0,
            species: "",
            dbh_cm: 0.0,
            height_m: 0.0,
            age: 0,
        }
    }
}

/// Computes live Yoda self-thinning slope across closed-canopy thinning years.
pub(crate) fn compute_yoda_slope(forest: &Forest) -> f64 {
    let hist = forest.history();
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

/// Expands `tree_id` via [`Forest::to_plant`] and serializes its full 3D
/// branch/leaf summary into `out`.
pub(crate) fn write_tree_inspection(
    out: &mut String,
    forest: &Forest,
    tree_id: u32,
) -> Result<usize, PlantError> {
    let tree = forest
        .trees()
        .iter()
        .copied()
        .find(|t| t.id == tree_id)
        .ok_or(PlantError::InvalidParameter("unknown forest tree_id"))?;
    let plant = forest.to_plant(tree_id)?;
    out.clear();
    out.push_str("{\"id\":");
    push_u64(out, u64::from(tree.id));
    out.push_str(",\"species\":\"");
    out.push_str(tree.species.name());
    out.push('"');
    push_kv_u64(out, "birthYear", u64::from(tree.birth_year));
    push_kv_u64(out, "ageYears", u64::from(tree.age_years));
    push_kv_fixed(out, "dbhCm", tree.diameter_cm, 1);
    push_kv_fixed(out, "heightM", tree.height_m, 1);
    push_kv_fixed(out, "light", tree.light, 2);
    push_kv_u64(out, "plantBranches", plant.branches().len() as u64);
    push_kv_u64(out, "plantLeaves", plant.leaves().len() as u64);
    push_kv_fixed(out, "plantHeightM", plant.height(), 2);
    push_kv_fixed(out, "plantCrownM", plant.crown_width(), 2);
    out.push('}');
    Ok(out.len())
}

/// Writes live stand readouts as compact JSON into `out` without `core::fmt`.
pub(crate) fn write_stand_readouts(
    out: &mut String,
    preset: ForestPreset,
    seed: u64,
    forest: &Forest,
    last_felled: LastFelledInfo,
) -> usize {
    out.clear();
    let ext = forest.extent();
    let (nx, nz) = forest.grid_dims();
    let trees = forest.trees();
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
    let ba = forest.basal_area_by_species();
    let total_ba: f64 = ba.iter().map(|(_, v)| *v).sum();
    let density_ha = if forest.area_ha() > 0.0 {
        trees.len() as f64 / forest.area_ha()
    } else {
        0.0
    };
    let last_rec = forest.history().last();
    let mean_light = last_rec.map_or(1.0, |r| r.mean_floor_light);
    let mean_lai = last_rec.map_or(0.0, |r| r.mean_lai);
    let mean_mass = last_rec.map_or(0.0, |r| r.mean_mass_kg);
    let yoda = compute_yoda_slope(forest);

    out.push_str("{\"preset\":\"");
    out.push_str(preset.slug());
    out.push('"');
    push_kv_u64(out, "seed", seed);
    push_kv_u64(out, "year", u64::from(forest.year()));
    push_kv_fixed(out, "extentX", ext[0], 1);
    push_kv_fixed(out, "extentZ", ext[1], 1);
    push_kv_u64(out, "gridNx", nx as u64);
    push_kv_u64(out, "gridNz", nz as u64);
    push_kv_u64(out, "treeCount", trees.len() as u64);
    push_kv_u64(out, "fallenCount", forest.fallen_trees().len() as u64);
    push_kv_fixed(out, "densityHa", density_ha, 0);
    push_kv_fixed(out, "totalBa", total_ba, 2);
    push_kv_fixed(out, "baBirch", ba[species_index(SpeciesKind::Birch)].1, 2);
    push_kv_fixed(out, "baPine", ba[species_index(SpeciesKind::Pine)].1, 2);
    push_kv_fixed(out, "baOak", ba[species_index(SpeciesKind::Oak)].1, 2);
    push_kv_fixed(out, "baMaple", ba[species_index(SpeciesKind::Maple)].1, 2);
    push_kv_fixed(out, "baBeech", ba[species_index(SpeciesKind::Beech)].1, 2);
    push_kv_fixed(out, "pioneerStemShare", forest.pioneer_stem_share(), 3);
    push_kv_fixed(
        out,
        "tolerantBaShare",
        forest.shade_tolerant_basal_area_share(),
        3,
    );
    push_kv_fixed(out, "meanFloorLight", mean_light, 3);
    push_kv_fixed(out, "meanLai", mean_lai, 2);
    push_kv_fixed(out, "meanMassKg", mean_mass, 1);
    push_kv_fixed(out, "maxHeightM", max_h, 1);
    push_kv_fixed(out, "maxDbhCm", max_dbh, 1);
    push_kv_fixed(out, "yodaSlope", yoda, 2);
    push_kv_u64(out, "lastFelledId", u64::from(last_felled.id));
    out.push_str(",\"lastFelledSpecies\":\"");
    out.push_str(last_felled.species);
    out.push('"');
    push_kv_fixed(out, "lastFelledDbhCm", last_felled.dbh_cm, 1);
    push_kv_fixed(out, "lastFelledHeightM", last_felled.height_m, 1);
    push_kv_u64(out, "lastFelledAge", u64::from(last_felled.age));
    out.push('}');
    out.len()
}

/// Deterministic 64-bit FNV-1a fingerprint of the simulation state
/// (independent of view-only 3D season/camera state).
pub(crate) fn compute_forest_fingerprint(forest: &Forest) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0100_0000_01b3;
    let mut h = OFFSET;
    let mix_bytes = |h: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *h ^= u64::from(b);
            *h = h.wrapping_mul(PRIME);
        }
    };
    mix_bytes(&mut h, &forest.year().to_le_bytes());
    mix_bytes(&mut h, &(forest.trees().len() as u64).to_le_bytes());
    for t in forest.trees() {
        mix_bytes(&mut h, &t.id.to_le_bytes());
        mix_bytes(&mut h, &(species_index(t.species) as u32).to_le_bytes());
        mix_bytes(&mut h, &t.position.x.to_bits().to_le_bytes());
        mix_bytes(&mut h, &t.position.z.to_bits().to_le_bytes());
        mix_bytes(&mut h, &t.diameter_cm.to_bits().to_le_bytes());
        mix_bytes(&mut h, &t.height_m.to_bits().to_le_bytes());
        mix_bytes(&mut h, &t.crown_radius_m.to_bits().to_le_bytes());
        mix_bytes(&mut h, &t.crown_base_m.to_bits().to_le_bytes());
        mix_bytes(&mut h, &t.light.to_bits().to_le_bytes());
    }
    mix_bytes(&mut h, &(forest.fallen_trees().len() as u64).to_le_bytes());
    for f in forest.fallen_trees() {
        mix_bytes(&mut h, &f.id.to_le_bytes());
        mix_bytes(&mut h, &f.fell_year.to_le_bytes());
        mix_bytes(&mut h, &f.fall_angle_rad.to_bits().to_le_bytes());
    }
    for &v in forest.floor_light_grid() {
        mix_bytes(&mut h, &v.to_bits().to_le_bytes());
    }
    h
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
