//! Annual JABOWA/SORTIE stand dynamics: diameter growth with light & crowding
//! modifiers, suppression & senescence mortality, seed-rain recruitment, and
//! stand-level disturbance.

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::Vec3;

use crate::forest::canopy::StandCanopy;
use crate::forest::traits::{
    clamp_f64, crown_base_height, crown_radius_from_dbh, establishment_factor, height_from_dbh,
    light_growth_modifier, optimal_dbh_increment_cm, species_index, stem_basal_area_m2,
    tree_biomass_kg, ForestTraits, SPECIES_COUNT,
};
use crate::forest::{FallenTree, ForestTree, ForestYearRecord};
use crate::species::SpeciesKind;

/// Reference cell carrying basal area (m²/ha) above which crowding slows growth.
const CELL_BA_CAPACITY_M2_HA: f64 = 72.0;

/// Maximum living stems per cell permitted by recruitment (avoids runaway
/// seedling clouds while allowing dense young thickets).
const MAX_RECRUIT_STEMS_PER_CELL: u32 = 10;

/// Maximum historical fallen logs kept for rendering and gap storytelling.
const MAX_FALLEN_LOG_HISTORY: usize = 160;

/// Runs one annual growth and mortality pass across all living trees.
pub(crate) fn grow_and_thin_trees(
    trees: &mut Vec<ForestTree>,
    fallen: &mut Vec<FallenTree>,
    canopy: &StandCanopy,
    rng: &mut Rng,
    year: u32,
) {
    let mut i = 0usize;
    while i < trees.len() {
        let tree = &mut trees[i];
        let traits = ForestTraits::for_species(tree.species);
        let (ix, iz) = canopy.position_to_cell(tree.position.x, tree.position.z);
        let local_ba = canopy.local_basal_area_m2_ha(ix, iz);

        let d_opt = optimal_dbh_increment_cm(tree.diameter_cm, tree.height_m, &traits);
        let r_light = light_growth_modifier(tree.light, &traits);
        let r_crowd = clamp_f64(1.0 - local_ba / CELL_BA_CAPACITY_M2_HA, 0.08, 1.0);
        let d_inc = d_opt * r_light * r_crowd;

        tree.diameter_cm = (tree.diameter_cm + d_inc).min(traits.max_diameter_cm);
        tree.height_m = height_from_dbh(tree.diameter_cm, &traits);
        tree.crown_radius_m = crown_radius_from_dbh(tree.diameter_cm, &traits);
        tree.crown_base_m = crown_base_height(tree.height_m, &traits);
        tree.age_years = tree.age_years.saturating_add(1);

        // Slow-growth / shade-suppression stress tracking (Botkin et al. 1972).
        let min_vigorous_inc = (0.06_f64).max(0.16 * d_opt);
        let light_floor = if traits.is_shade_tolerant {
            0.018
        } else if traits.is_pioneer {
            0.26
        } else {
            0.10
        };
        if d_inc < min_vigorous_inc || tree.light < light_floor {
            tree.stress_years = tree.stress_years.saturating_add(1);
        } else {
            tree.stress_years = 0;
        }

        let p_mort = annual_mortality_probability(tree, &traits, local_ba);
        if rng.next_f64() < p_mort {
            let dead = trees.swap_remove(i);
            record_fallen(fallen, &dead, year, rng);
        } else {
            i += 1;
        }
    }
}

/// Computes annual mortality probability combining low vigorous background
/// mortality, Weibull-like late-life senescence approaching `max_age_years`,
/// and JABOWA slow-growth / shade suppression mortality.
fn annual_mortality_probability(tree: &ForestTree, traits: &ForestTraits, local_ba: f64) -> f64 {
    let max_age = f64::from(traits.max_age_years.max(10));
    let age_f = f64::from(tree.age_years);
    if age_f >= max_age * 1.15 {
        return 1.0;
    }

    // Low background hazard for vigorous young trees (~0.4%/yr), rising smoothly
    // with senescence past 65% of species longevity so short-lived pioneers turn
    // over on schedule while vigorous canopy dominants survive to maturity.
    let age_frac = age_f / max_age;
    let mut p = 0.003 + 0.008 * age_frac * age_frac;
    if age_frac > 0.65 {
        let sen = (age_frac - 0.65) / 0.50;
        p += 0.24 * sen * sen;
    }

    // Suppression mortality (JABOWA slow-growth rule: ~36.8% annual hazard
    // when growth stalls under heavy shade or intense self-thinning crowding).
    if tree.stress_years >= 2 {
        let base_stress = if traits.is_shade_tolerant {
            0.20
        } else {
            0.368
        };
        let stress_ramp = if tree.stress_years >= 3 {
            base_stress
        } else {
            base_stress * 0.60
        };
        p = 1.0 - (1.0 - p) * (1.0 - stress_ramp);
    }

    // Severe local overcrowding accelerates self-thinning of shaded stems.
    if local_ba > CELL_BA_CAPACITY_M2_HA * 0.78 && tree.light < 0.50 {
        let over = clamp_f64((local_ba / CELL_BA_CAPACITY_M2_HA) - 0.78, 0.0, 1.5);
        let p_thin = clamp_f64(0.32 * over * (1.0 - tree.light), 0.0, 0.55);
        p = 1.0 - (1.0 - p) * (1.0 - p_thin);
    }

    clamp_f64(p, 0.0, 1.0)
}

/// Recruits new seedlings across open and shaded cells based on per-cell floor
/// light and each pool species' seed rain and shade tolerance.
pub(crate) fn recruit_seedlings(
    trees: &mut Vec<ForestTree>,
    next_id: &mut u32,
    canopy: &StandCanopy,
    species_pool: &[SpeciesKind],
    rng: &mut Rng,
    year: u32,
) {
    let cell_area_ha = canopy.cell_area_m2 / 10_000.0;
    for iz in 0..canopy.nz {
        for ix in 0..canopy.nx {
            let ci = canopy.cell_index(ix, iz);
            if canopy.cell_stem_count[ci] >= MAX_RECRUIT_STEMS_PER_CELL {
                continue;
            }
            let floor_light = canopy.floor_light[ci];
            let mut added_in_cell = 0u32;

            for &sp in species_pool {
                if canopy.cell_stem_count[ci] + added_in_cell >= MAX_RECRUIT_STEMS_PER_CELL {
                    break;
                }
                let traits = ForestTraits::for_species(sp);
                let est = establishment_factor(floor_light, &traits);
                if est <= 0.0 {
                    continue;
                }
                let expected = traits.seed_rain_per_ha * cell_area_ha * est;
                let whole = expected as u32;
                let frac = expected - f64::from(whole);
                let count = whole + u32::from(rng.next_f64() < frac);
                let capped = count.min(3);

                for _ in 0..capped {
                    if canopy.cell_stem_count[ci] + added_in_cell >= MAX_RECRUIT_STEMS_PER_CELL {
                        break;
                    }
                    let px = (ix as f64 + rng.next_f64()) * canopy.cell_w;
                    let pz = (iz as f64 + rng.next_f64()) * canopy.cell_d;
                    let init_d = 0.8 + 0.6 * rng.next_f64();
                    let h = height_from_dbh(init_d, &traits);
                    let r = crown_radius_from_dbh(init_d, &traits);
                    let cb = crown_base_height(h, &traits);
                    let id = *next_id;
                    *next_id = next_id.wrapping_add(1);
                    trees.push(ForestTree {
                        id,
                        species: sp,
                        position: Vec3::new(px, 0.0, pz),
                        diameter_cm: init_d,
                        height_m: h,
                        crown_radius_m: r,
                        crown_base_m: cb,
                        age_years: 0,
                        birth_year: year,
                        light: floor_light,
                        stress_years: 0,
                    });
                    added_in_cell += 1;
                }
            }
        }
    }
}

/// Records a felled or dead canopy tree as a fallen log (skipping tiny twigs).
pub(crate) fn record_fallen(
    fallen: &mut Vec<FallenTree>,
    dead: &ForestTree,
    year: u32,
    rng: &mut Rng,
) {
    if dead.diameter_cm < 6.0 {
        return;
    }
    let fall_angle_rad = rng.next_f64() * core::f64::consts::TAU;
    if fallen.len() >= MAX_FALLEN_LOG_HISTORY {
        fallen.remove(0);
    }
    fallen.push(FallenTree {
        id: dead.id,
        species: dead.species,
        position: dead.position,
        diameter_cm: dead.diameter_cm,
        height_m: dead.height_m,
        birth_year: dead.birth_year,
        fell_year: year,
        fall_angle_rad,
    });
}

/// Summarises the current living stand into a compact [`ForestYearRecord`].
pub(crate) fn summarize_year(
    year: u32,
    trees: &[ForestTree],
    canopy: &StandCanopy,
) -> ForestYearRecord {
    let area_ha = (canopy.extent[0] * canopy.extent[1]) / 10_000.0;
    let inv_ha = if area_ha > 0.0 { 1.0 / area_ha } else { 0.0 };
    let mut ba = [0.0_f64; SPECIES_COUNT];
    let mut stems = [0u32; SPECIES_COUNT];
    let mut total_mass_kg = 0.0_f64;

    for t in trees {
        let si = species_index(t.species);
        let traits = ForestTraits::for_species(t.species);
        ba[si] += stem_basal_area_m2(t.diameter_cm) * inv_ha;
        stems[si] = stems[si].saturating_add(1);
        total_mass_kg += tree_biomass_kg(t.diameter_cm, t.height_m, &traits);
    }

    let n_cells = canopy.floor_light.len().max(1) as f64;
    let mean_light = canopy.floor_light.iter().sum::<f64>() / n_cells;
    let mean_lai = canopy.cell_lai.iter().sum::<f64>() / n_cells;
    let count = trees.len();
    let mean_mass_kg = if count > 0 {
        total_mass_kg / count as f64
    } else {
        0.0
    };
    let density_per_ha = count as f64 * inv_ha;

    ForestYearRecord {
        year,
        basal_area_m2_ha: ba,
        stem_counts: stems,
        tree_count: count as u32,
        density_per_ha,
        mean_mass_kg,
        mean_floor_light: mean_light,
        mean_lai,
    }
}
