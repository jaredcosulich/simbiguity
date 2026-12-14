//! Acceptance and unit tests for individual-based forest gap dynamics,
//! Beer–Lambert canopy extinction, ecological succession, Yoda's −3/2
//! self-thinning rule, disturbance, and on-demand `Forest::to_plant` LOD.

extern crate std;

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::Vec3;

use super::traits::establishment_factor;
use super::{
    beer_lambert_light, crown_base_height, crown_leaf_area_m2, crown_radius_from_dbh,
    height_from_dbh, light_growth_modifier, optimal_dbh_increment_cm,
    self_thinning_slope as calc_self_thinning_slope, species_index, stem_basal_area_m2,
    tree_biomass_kg, Forest, ForestInput, ForestTraits, FOREST_INSTANCE_STRIDE,
};
use crate::species::{Species, SpeciesKind};

/// Acceptance test (`beer_lambert_canopy_light`):
/// `exp(-k * LAI)` with `k = 0.5` and `LAI = 4.0` equals `exp(-2.0) ≈ 0.135335283` within `±1e-9`.
#[test]
fn beer_lambert_canopy_light() {
    let expected = (-2.0_f64).exp();
    let got = beer_lambert_light(0.5, 4.0);
    assert!(
        (got - 0.1353).abs() < 1e-4,
        "expected ~0.1353 (exp(-2.0)), got {got:.12}"
    );
    assert!(
        (got - expected).abs() <= 1e-9,
        "expected {expected:.12}, got {got:.12}"
    );
    assert!((beer_lambert_light(0.5, 0.0) - 1.0).abs() <= 1e-12);
    assert!((beer_lambert_light(-1.0, 4.0) - 1.0).abs() <= 1e-12);
    assert_eq!(beer_lambert_light(f64::NAN, 4.0), 0.0);
}

/// Acceptance test (`pioneers_fill_a_fresh_gap`):
/// A bare clearing colonized from year 0 has pioneer stems exceeding 50% share at year 10.
#[test]
fn pioneers_fill_a_fresh_gap() {
    let mut forest = Forest::new([60.0, 60.0], 42).expect("valid forest");
    forest.step_years(10);
    let share = forest.pioneer_stem_share();
    assert!(
        !forest.trees().is_empty(),
        "clearing should recruit trees by year 10"
    );
    assert!(
        share > 0.5,
        "expected pioneer stem share > 0.5 at year 10, got {share:.3}"
    );
}

/// Acceptance test (`shade_tolerant_species_win_late`):
/// After 300 years of light competition, shade-tolerant climax species (beech, maple)
/// exceed 50% of stand basal area.
#[test]
fn shade_tolerant_species_win_late() {
    let mut forest = Forest::new([60.0, 60.0], 42).expect("valid forest");
    forest.step_years(300);
    let share = forest.shade_tolerant_basal_area_share();
    let total_ba = forest.state().total_basal_area_m2_ha;
    assert!(
        total_ba > 15.0,
        "expected mature closed forest basal area > 15 m²/ha, got {total_ba:.2}"
    );
    assert!(
        share > 0.5,
        "expected shade-tolerant basal area share > 0.5 at year 300, got {share:.3}"
    );
}

/// Acceptance test (`self_thinning_slope`):
/// An overcrowded even-aged plantation (900 Scots pine on 40 × 40 m with recruitment off)
/// self-thins along Yoda's −3/2 power law (`slope = −1.5 ± 0.3`).
#[test]
fn self_thinning_slope() {
    let mut forest = Forest::new([40.0, 40.0], 42).expect("valid plantation");
    forest.set_recruitment(false);
    let mut rng = Rng::new(42 ^ 0xA5A5_5A5A_1357_2468);
    let dx = 40.0 / 30.0;
    let dz = 40.0 / 30.0;
    for r in 0..30 {
        for c in 0..30 {
            let x = (c as f64 + 0.15 + 0.70 * rng.next_f64()) * dx;
            let z = (r as f64 + 0.15 + 0.70 * rng.next_f64()) * dz;
            let dbh = 2.0 + 1.6 * rng.next_f64();
            forest
                .plant_tree_with_dbh(SpeciesKind::Pine, Vec3::new(x, 0.0, z), dbh)
                .expect("plant pine");
        }
    }
    forest.step_years(120);

    let mut peak_density = 0.0_f64;
    let mut samples = Vec::new();
    for rec in forest.history() {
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
    assert!(
        samples.len() >= 10,
        "expected >= 10 thinning observations, got {}",
        samples.len()
    );
    let slope = calc_self_thinning_slope(&samples);
    assert!(
        (slope - (-1.5)).abs() <= 0.3,
        "expected Yoda self-thinning slope in [-1.8, -1.2], got {slope:.3}"
    );
}

/// Acceptance test (`forest_deterministic`):
/// Two forests initialized with the same seed and subjected to identical steps
/// and disturbances produce bit-identical trees, fallen logs, and histories.
#[test]
fn forest_deterministic() {
    let run = || {
        let mut f = Forest::new([50.0, 50.0], 2026).expect("forest");
        f.step_years(40);
        f.disturb(&[(2, 2), (2, 3), (3, 2), (3, 3)]);
        f.windthrow(Vec3::new(35.0, 0.0, 35.0), 8.0, 0.8);
        f.step_years(25);
        f
    };
    let a = run();
    let b = run();
    assert_eq!(a.trees(), b.trees());
    assert_eq!(a.fallen_trees(), b.fallen_trees());
    assert_eq!(a.history(), b.history());
    assert_eq!(a.state(), b.state());
}

/// Advisory real-time budget test (`forest_5000_trees_year`):
/// Stepping a 5,000-tree forest stand by one simulated year completes within 16 ms.
#[test]
#[ignore = "realtime_budget"]
fn forest_5000_trees_year() {
    let mut forest = Forest::new([100.0, 100.0], 777).expect("1 ha forest");
    forest.set_recruitment(false);
    let mut rng = Rng::new(777);
    let pool = [
        SpeciesKind::Birch,
        SpeciesKind::Pine,
        SpeciesKind::Oak,
        SpeciesKind::Maple,
        SpeciesKind::Beech,
    ];
    for i in 0..5_000 {
        let sp = pool[i % pool.len()];
        let x = rng.next_f64() * 100.0;
        let z = rng.next_f64() * 100.0;
        let dbh = 2.0 + 35.0 * rng.next_f64();
        forest
            .plant_tree_with_dbh(sp, Vec3::new(x, 0.0, z), dbh)
            .expect("plant");
    }
    // Warm up internal buffers before timing individual annual steps.
    forest.step_year();

    let mut samples_ms = Vec::with_capacity(5);
    for _ in 0..5 {
        let start = std::time::Instant::now();
        forest.step_year();
        samples_ms.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    samples_ms.sort_by(|a, b| a.total_cmp(b));
    let median_ms = samples_ms[samples_ms.len() / 2];
    assert!(
        median_ms <= 16.0,
        "5000-tree forest step_year median took {median_ms:.3} ms (budget <= 16.0 ms)"
    );
}

/// Validates allometric trait helpers, shade-response ordering, and self-thinning regression edge cases.
#[test]
fn traits_allometry_and_self_thinning_helpers() {
    for &kind in &SpeciesKind::ALL {
        let t = ForestTraits::for_species(kind);
        assert_eq!(t.kind, kind);
        assert!(height_from_dbh(0.5, &t) >= 0.45);
        assert!((height_from_dbh(t.max_diameter_cm, &t) - t.max_height_m).abs() < 1e-6);
        assert!(crown_radius_from_dbh(10.0, &t) >= 0.18);
        assert!(crown_radius_from_dbh(500.0, &t) <= t.max_crown_radius_m);
        assert!(crown_base_height(20.0, &t) > 0.0 && crown_base_height(20.0, &t) < 20.0);
        assert!(crown_leaf_area_m2(3.0, &t) > 0.0);
        assert!(tree_biomass_kg(20.0, 15.0, &t) > 0.0);
        assert!(optimal_dbh_increment_cm(10.0, height_from_dbh(10.0, &t), &t) > 0.0);
        assert!(species_index(kind) < SpeciesKind::ALL.len());
    }

    // Beech is strictly more shade-tolerant than Birch at low light.
    let birch = ForestTraits::for_species(SpeciesKind::Birch);
    let beech = ForestTraits::for_species(SpeciesKind::Beech);
    assert!(light_growth_modifier(0.08, &beech) > light_growth_modifier(0.08, &birch));
    assert_eq!(establishment_factor(0.10, &birch), 0.0);
    assert!(establishment_factor(0.10, &beech) > 0.0);
    assert!((stem_basal_area_m2(100.0) - core::f64::consts::FRAC_PI_4).abs() < 1e-12);

    // Exact power-law regression M = 1000 * N^(-1.5) returns -1.5; degenerate inputs return 0.0.
    let exact: Vec<(f64, f64)> = [100.0_f64, 400.0, 1600.0]
        .iter()
        .map(|&n| (n, 1000.0 * n.powf(-1.5)))
        .collect();
    assert!((calc_self_thinning_slope(&exact) - (-1.5)).abs() < 1e-12);
    assert_eq!(calc_self_thinning_slope(&[]), 0.0);
    assert_eq!(
        calc_self_thinning_slope(&[(100.0, 10.0), (100.0, 20.0)]),
        0.0
    );
    assert_eq!(
        calc_self_thinning_slope(&[(-1.0, 10.0), (f64::NAN, 20.0)]),
        0.0
    );

    // Beech species preset validates and resolves by slug.
    assert_eq!(SpeciesKind::from_slug("beech"), Some(SpeciesKind::Beech));
    assert!(Species::beech().validate().is_ok());
}

/// Verifies `Simulation`, `Snapshot`, `disturb`, `windthrow`, `fell_tree`,
/// `fell_nearest`, point queries, instance packing, and `to_plant` 3D expansion.
#[test]
fn forest_simulation_snapshot_disturbance_and_to_plant() {
    assert!(Forest::new([2.0, 20.0], 1).is_err());
    assert!(Forest::new([f64::NAN, 20.0], 1).is_err());

    let mut forest = Forest::new([48.0, 48.0], 99).expect("forest");
    assert_eq!(forest.extent(), [48.0, 48.0]);
    assert_eq!(forest.seed(), 99);
    assert!(forest.set_extinction_k(0.0).is_err());
    assert!(forest.set_extinction_k(0.5).is_ok());
    assert!(forest
        .plant_tree_with_dbh(SpeciesKind::Beech, Vec3::new(10.0, 0.0, 10.0), 0.0)
        .is_err());

    forest.set_species_pool(&[SpeciesKind::Birch, SpeciesKind::Beech]);
    forest.apply(ForestInput::SetLightDirection(Vec3::new(0.2, 0.95, 0.2)));
    forest.apply(ForestInput::PlantSeedling {
        species: SpeciesKind::Beech,
        position: Vec3::new(24.0, 0.0, 24.0),
    });
    forest.apply(ForestInput::StepYears(35));
    assert_eq!(forest.year(), 35);
    assert!(forest.canopy_height_at(24.0, 24.0) > 1.0);
    let floor_l = forest.light_at(Vec3::new(24.0, 0.2, 24.0));
    let top_l = forest.light_at(Vec3::new(24.0, 45.0, 24.0));
    assert!(floor_l <= top_l && (top_l - 1.0).abs() < 1e-12);

    // Snapshot round-trip produces bit-identical replay via Simulation::step.
    let snap = forest.snapshot();
    forest.step(Seconds(5.5));
    assert_eq!(forest.year(), 40);
    let trees_a = forest.trees().to_vec();
    forest.restore(&snap);
    assert_eq!(forest.year(), 35);
    forest.step(Seconds(5.5));
    assert_eq!(forest.trees(), trees_a.as_slice());

    // Disturb a patch of cells (both full and partial severity) and verify local basal area query.
    let center_cell = forest.cell_for_position(Vec3::new(24.0, 0.0, 24.0));
    let mut canopy_check = super::canopy::StandCanopy::new(forest.extent());
    let mut trees_copy = forest.trees().to_vec();
    canopy_check.evaluate_stand(&mut trees_copy, 0.5, Vec3::Y);
    assert!(canopy_check.local_basal_area_m2_ha(center_cell.0, center_cell.1) >= 0.0);
    let partial_felled = forest.disturb_with_severity(&[(0, 0)], 0.5);
    assert!(partial_felled <= trees_copy.len());
    let gap_cells = vec![
        center_cell,
        (center_cell.0.saturating_sub(1), center_cell.1),
    ];
    let felled_by_disturb = forest.disturb(&gap_cells);
    assert!(felled_by_disturb > 0 || forest.trees().is_empty());

    // Expand a surviving living tree to a full 3D Plant via Forest::to_plant.
    let sample_id = forest
        .trees()
        .iter()
        .max_by(|a, b| a.height_m.total_cmp(&b.height_m))
        .expect("at least one surviving tree")
        .id;
    let plant = forest.to_plant(sample_id).expect("expand to 3D plant");
    assert!(!plant.branches().is_empty());
    assert!(!plant.leaves().is_empty());
    assert!(forest.to_plant(999_999).is_err());

    // Pack instances and verify stride and tree count.
    let mut buf = Vec::new();
    forest.pack_instances(&mut buf);
    assert_eq!(buf.len(), forest.trees().len() * FOREST_INSTANCE_STRIDE);

    // Fell nearest and specific tree IDs.
    let target_pos = forest.trees()[0].position;
    let felled_id = forest.fell_nearest(target_pos, 6.0);
    assert!(felled_id.is_some());
    assert!(!forest.fell_tree(999_999));

    // Basal area & stem count arrays align with SpeciesKind::ALL.
    assert_eq!(forest.basal_area_by_species().len(), SpeciesKind::ALL.len());
    assert_eq!(
        forest.stem_counts_by_species().len(),
        SpeciesKind::ALL.len()
    );
    assert_eq!(
        forest.floor_light_grid().len(),
        forest.grid_dims().0 * forest.grid_dims().1
    );
}
