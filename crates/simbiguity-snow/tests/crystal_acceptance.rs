//! Acceptance, physical morphology, symmetry, determinism, and game-scale
//! real-time budget tests for `simbiguity_snow::crystal`.

use std::time::Instant;

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::Vec3;
use simbiguity_snow::{
    axial_to_xy, nakaya_conditions, xy_to_axial, Crystal, CrystalHabit, CrystalInput, CrystalModel,
    GravnerGriffeathParams, SnowError, DEFAULT_CRYSTAL_RADIUS,
};

/// State vs its 60° rotation is bit-exact (`0.0` max difference) for both
/// Reiter (2005) and Gravner–Griffeath (2009) across multi-step growth.
#[test]
fn crystal_has_six_fold_symmetry() {
    let mut reiter = Crystal::reiter(1.0, 0.4, 0.001).unwrap();
    for _ in 0..160 {
        reiter.grow_step();
    }
    assert!(reiter.frozen_count() > 40);
    assert_eq!(reiter.rotation_60_max_diff(), 0.0);

    // Explicitly verify every frozen cell (q, r) matches all five 60° rotations.
    for &(q, r) in reiter.coords() {
        if reiter.is_frozen(q, r) {
            let mut rq = q;
            let mut rr = r;
            for _ in 0..5 {
                let (nq, nr) = (-rr, rq + rr);
                assert!(
                    reiter.is_frozen(nq, nr),
                    "missing 60° partner ({nq}, {nr}) for frozen ({q}, {r})"
                );
                assert_eq!(
                    reiter.sample_axial(q, r).to_bits(),
                    reiter.sample_axial(nq, nr).to_bits()
                );
                rq = nq;
                rr = nr;
            }
        }
    }

    let mut gg =
        Crystal::gravner_griffeath_with_radius(GravnerGriffeathParams::dendrite(), 24).unwrap();
    for _ in 0..180 {
        gg.grow_step();
    }
    assert!(gg.frozen_count() > 15);
    assert_eq!(gg.rotation_60_max_diff(), 0.0);
}

/// Reiter (2005) with low ambient vapor `β = 0.4, γ = 0.001` grows a branched
/// six-armed stellar dendrite (`CrystalHabit::Dendrite`).
#[test]
fn reiter_low_beta_grows_dendrite() {
    let mut crystal = Crystal::reiter(1.0, 0.4, 0.001).unwrap();
    for _ in 0..420 {
        crystal.grow_step();
    }
    assert_eq!(
        crystal.habit(),
        CrystalHabit::Dendrite,
        "expected Dendrite for β=0.4, γ=0.001; got {:?} (fill={:.3}, max_r={})",
        crystal.habit(),
        crystal.fill_ratio(),
        crystal.max_radius()
    );
    assert!(crystal.max_radius() >= 10);
    assert!(crystal.fill_ratio() < 0.62);
}

/// Reiter (2005) with high ambient vapor `β = 0.9` grows a hexagonal plate
/// (`CrystalHabit::Plate`), both at low `γ = 0.001` (sectored plate) and at
/// Nakaya −2 °C (compact solid plate).
#[test]
fn reiter_high_beta_grows_plate() {
    let mut crystal = Crystal::reiter(1.0, 0.9, 0.001).unwrap();
    for _ in 0..40 {
        crystal.grow_step();
    }
    assert_eq!(
        crystal.habit(),
        CrystalHabit::Plate,
        "expected Plate for β=0.9, γ=0.001; got {:?} (fill={:.3}, max_r={})",
        crystal.habit(),
        crystal.fill_ratio(),
        crystal.max_radius()
    );
    assert!(crystal.max_radius() >= 6);
    assert_eq!(u8::from(crystal.habit() == CrystalHabit::Plate), 1);
    assert_eq!(crystal.rotation_60_max_diff(), 0.0);

    let mut warm_plate = Crystal::from_conditions(CrystalModel::Reiter, -2.0, 0.12, 48).unwrap();
    for _ in 0..24 {
        warm_plate.grow_step();
    }
    assert_eq!(warm_plate.habit(), CrystalHabit::Plate);
    assert!(
        warm_plate.fill_ratio() > 0.70,
        "expected solid −2 °C plate fill_ratio > 0.70, got {:.3}",
        warm_plate.fill_ratio()
    );
}

/// Atmospheric conditions at −15 °C in humid cloud air (Nakaya–Libbrecht
/// dendrite regime) grow a branched stellar dendrite.
#[test]
fn minus_15c_humid_is_dendritic() {
    let cond = nakaya_conditions(-15.0, 0.24);
    assert_eq!(cond.expected_habit, CrystalHabit::Dendrite);

    let mut crystal =
        Crystal::from_conditions(CrystalModel::Reiter, -15.0, 0.24, DEFAULT_CRYSTAL_RADIUS)
            .unwrap();
    for _ in 0..380 {
        crystal.grow_step();
    }
    assert_eq!(
        crystal.habit(),
        CrystalHabit::Dendrite,
        "expected Dendrite at -15°C humid; got {:?} (fill={:.3}, max_r={})",
        crystal.habit(),
        crystal.fill_ratio(),
        crystal.max_radius()
    );
    assert_eq!(u8::from(crystal.habit() == CrystalHabit::Dendrite), 1);
    assert_eq!(crystal.rotation_60_max_diff(), 0.0);
}

/// Identical inputs and seeds produce bit-identical fingerprints and masks, and
/// `Snapshot::snapshot` / `restore` resumes identically.
#[test]
fn crystal_deterministic() {
    let path = [(-2.0, 0.12, 14), (-15.0, 0.25, 160)];
    let mut a = Crystal::from_conditions(CrystalModel::Reiter, -2.0, 0.12, 32)
        .unwrap()
        .with_seed(99);
    let mut b = Crystal::from_conditions(CrystalModel::Reiter, -2.0, 0.12, 32)
        .unwrap()
        .with_seed(99);
    a.grow_through(&path);
    b.grow_through(&path);
    assert_eq!(a.fingerprint(), b.fingerprint());
    assert_eq!(a.mask(), b.mask());

    // Gravner-Griffeath with seeded noise (sigma > 0) is also bit-exact deterministic.
    let mut gg_params = GravnerGriffeathParams::plate();
    gg_params.sigma = 0.04;
    let mut ga = Crystal::gravner_griffeath_with_radius(gg_params, 16)
        .unwrap()
        .with_seed(12345);
    let mut gb = Crystal::gravner_griffeath_with_radius(gg_params, 16)
        .unwrap()
        .with_seed(12345);
    for _ in 0..40 {
        ga.grow_step();
        gb.grow_step();
    }
    assert_eq!(ga.fingerprint(), gb.fingerprint());
    assert_eq!(ga.mask(), gb.mask());
}

/// Gravner–Griffeath (2009) reproduces distinct compact plate and dendritic
/// regimes, responds to `set_conditions`, and preserves 60° symmetry.
#[test]
fn gravner_griffeath_grows_plate_and_dendrite_with_exact_symmetry() {
    let mut plate =
        Crystal::gravner_griffeath_with_radius(GravnerGriffeathParams::plate(), 20).unwrap();
    for _ in 0..140 {
        plate.grow_step();
    }
    assert_eq!(plate.model(), CrystalModel::GravnerGriffeath);
    assert_eq!(plate.model().as_str(), "gravner-griffeath");
    assert_eq!(plate.habit(), CrystalHabit::Plate);
    assert!(plate.frozen_count() > 25);
    assert_eq!(plate.rotation_60_max_diff(), 0.0);

    let mut dend =
        Crystal::from_conditions(CrystalModel::GravnerGriffeath, -15.0, 0.25, 24).unwrap();
    for _ in 0..220 {
        dend.grow_step();
    }
    assert!(dend.frozen_count() > 12);
    assert_eq!(dend.rotation_60_max_diff(), 0.0);
    assert!(dend.fill_ratio() < plate.fill_ratio());

    // Changing layer conditions preserves existing ice and updates ambient vapor.
    let before_frozen = dend.frozen_count();
    dend.set_conditions(-2.0, 0.14);
    assert_eq!(dend.frozen_count(), before_frozen);
    assert_eq!(
        dend.gravner_griffeath_params().rho,
        GravnerGriffeathParams::from_conditions(-2.0, 0.14).rho
    );
}

/// Multi-layer descent records a dense plate core surrounded by open dendritic
/// arms, with frozen step timestamps separating the two cloud layers.
#[test]
fn multi_layer_grow_through_records_plate_core_and_dendritic_arms() {
    let mut flake = Crystal::from_conditions(CrystalModel::Reiter, -2.0, 0.12, 48).unwrap();
    flake.grow_through(&[(-2.0, 0.12, 14), (-15.0, 0.25, 220)]);

    assert_eq!(flake.rotation_60_max_diff(), 0.0);
    assert_eq!(flake.habit(), CrystalHabit::Dendrite);
    assert!(flake.max_radius() > 12);

    // Core cells froze during layer 1 (steps 1..=15); outer tips froze in layer 2 (> 15).
    let steps = flake.frozen_steps();
    let core_cells = steps.iter().filter(|&&s| (1..=15).contains(&s)).count();
    let arm_cells = steps.iter().filter(|&&s| s > 15).count();
    assert!(
        core_cells >= 19,
        "expected dense plate core, got {core_cells}"
    );
    assert!(
        arm_cells > 40,
        "expected outer dendritic arms, got {arm_cells}"
    );
}

/// Nakaya–Libbrecht morphology bands cover plates, columns, needles, dendrites,
/// and cold regimes, and safely clamp non-finite inputs.
#[test]
fn nakaya_conditions_covers_all_bands_and_clamps_non_finite() {
    assert_eq!(
        nakaya_conditions(-2.0, 0.12).expected_habit,
        CrystalHabit::Plate
    );
    assert_eq!(
        nakaya_conditions(-5.5, 0.05).expected_habit,
        CrystalHabit::Column
    );
    assert_eq!(
        nakaya_conditions(-5.5, 0.20).expected_habit,
        CrystalHabit::Needle
    );
    assert_eq!(
        nakaya_conditions(-15.0, 0.04).expected_habit,
        CrystalHabit::Plate
    );
    assert_eq!(nakaya_conditions(-15.0, 0.08).temp_c, -15.0);
    assert_eq!(
        nakaya_conditions(-15.0, 0.24).expected_habit,
        CrystalHabit::Dendrite
    );
    assert_eq!(
        nakaya_conditions(-28.0, 0.08).expected_habit,
        CrystalHabit::Column
    );
    assert_eq!(
        nakaya_conditions(-28.0, 0.22).expected_habit,
        CrystalHabit::Plate
    );

    let clamped = nakaya_conditions(f64::NAN, f64::INFINITY);
    assert_eq!(clamped.temp_c, -15.0);
    assert_eq!(clamped.supersaturation, 0.18);

    assert_eq!(CrystalHabit::Plate.as_str(), "plate");
    assert_eq!(CrystalHabit::Column.as_str(), "column");
    assert_eq!(CrystalHabit::Needle.as_str(), "needle");
    assert_eq!(CrystalHabit::Dendrite.as_str(), "dendrite");
    assert_eq!(CrystalModel::Reiter.as_str(), "reiter");
}

/// Needle (−5 °C humid) and Column (−5 °C dry / −28 °C dry) habits emerge via
/// prismatic `c / a` aspect evolution.
#[test]
fn needle_and_column_habits_emerge_in_prismatic_regimes() {
    let mut needle = Crystal::from_conditions(CrystalModel::Reiter, -5.0, 0.20, 24).unwrap();
    for _ in 0..24 {
        needle.grow_step();
    }
    assert_eq!(needle.habit(), CrystalHabit::Needle);
    assert!(needle.c_to_a_ratio() >= 3.0);

    let mut column = Crystal::from_conditions(CrystalModel::Reiter, -5.5, 0.05, 24).unwrap();
    for _ in 0..24 {
        column.grow_step();
    }
    assert_eq!(column.habit(), CrystalHabit::Column);
    assert!(column.c_to_a_ratio() >= 1.25 && column.c_to_a_ratio() < 3.0);
}

/// Axial <-> Cartesian transforms round-trip cleanly and O(1) point queries
/// agree with the frozen lattice without allocating buffers.
#[test]
fn axial_transforms_and_point_queries_match_lattice() {
    for r in -6i32..=6 {
        for q in -6i32..=6 {
            if (q + r).abs() <= 6 {
                let [x, y] = axial_to_xy(q, r);
                assert_eq!(xy_to_axial(x, y), (q, r));
            }
        }
    }

    let mut crystal = Crystal::reiter_with_radius(1.0, 0.9, 0.04, 16).unwrap();
    for _ in 0..10 {
        crystal.grow_step();
    }
    assert_eq!(crystal.radius(), 16);
    assert_eq!(crystal.cell_count(), 1 + 3 * 16 * 17);
    assert!(crystal.is_frozen(0, 0));
    assert!(!crystal.is_frozen(100, 100));
    assert!(crystal.sample_axial(0, 0) >= 1.0);
    assert_eq!(crystal.sample_axial(100, 100), 0.0);
    assert!(crystal.sample_xy(0.0, 0.0) >= 1.0);
    assert_eq!(crystal.sample_xy(5.0, 5.0), 0.0);
    assert!(crystal.sample_point_3d(Vec3::new(0.0, 0.0, 0.0)) >= 1.0);
    assert_eq!(crystal.sample_point_3d(Vec3::new(0.0, 0.0, 10.0)), 0.0);
}

/// `Simulation` and `Snapshot` traits support fixed-step stepping, all
/// `CrystalInput` variants, and bit-exact rollback/replay.
#[test]
fn simulation_and_snapshot_traits_support_lockstep_and_inputs() {
    let mut crystal = Crystal::reiter_with_radius(1.0, 0.5, 0.002, 20)
        .unwrap()
        .with_step_dt(0.5)
        .unwrap();

    // Non-positive or NaN dt is a safe no-op.
    crystal.step(Seconds(0.0));
    crystal.step(Seconds(-1.0));
    crystal.step(Seconds(f64::NAN));
    assert_eq!(crystal.step_count(), 0);

    crystal.step(Seconds(2.5));
    assert_eq!(crystal.step_count(), 5);
    assert_eq!(crystal.state().step_count, 5);

    let snap = crystal.snapshot();
    crystal.apply(CrystalInput::ReiterParams {
        alpha: 1.0,
        beta: 0.88,
        gamma: 0.03,
    });
    assert_eq!(crystal.reiter_params(), (1.0, 0.88, 0.03));
    crystal.step(Seconds(3.0));
    let diverged_fp = crystal.fingerprint();

    crystal.restore(&snap);
    assert_eq!(crystal.step_count(), 5);
    assert_ne!(crystal.fingerprint(), diverged_fp);

    crystal.apply(CrystalInput::Conditions {
        temp_c: -2.0,
        supersaturation: 0.12,
    });
    crystal.apply(CrystalInput::GravnerGriffeathParams(
        GravnerGriffeathParams::plate(),
    ));
    crystal.apply(CrystalInput::Reset);
    assert_eq!(crystal.step_count(), 0);
    assert_eq!(crystal.frozen_count(), 1);
}

/// `random_flake` produces distinct, deterministic, exact-60°-symmetric flakes
/// for different seeds, and `rasterize_rgba` renders crystal & prism-inset pixels.
#[test]
fn random_flake_and_rasterize_rgba_work_cleanly() {
    let f1 = Crystal::random_flake(101, -14.0, 0.20, 24, 12).unwrap();
    let f1_again = Crystal::random_flake(101, -14.0, 0.20, 24, 12).unwrap();
    let f2 = Crystal::random_flake(202, -14.0, 0.20, 24, 12).unwrap();
    assert_eq!(f1.fingerprint(), f1_again.fingerprint());
    assert_ne!(f1.fingerprint(), f2.fingerprint());
    assert_eq!(f1.rotation_60_max_diff(), 0.0);
    assert_eq!(f2.rotation_60_max_diff(), 0.0);

    // Rasterize a needle crystal (triggers both frozen cell shading and prism inset).
    let mut needle = Crystal::from_conditions(CrystalModel::Reiter, -5.0, 0.20, 16).unwrap();
    for _ in 0..18 {
        needle.grow_step();
    }
    let mut buf = vec![0u8; 64 * 64 * 4];
    needle.rasterize_rgba(64, 64, &mut buf);
    assert!(buf.chunks_exact(4).all(|px| px[3] == 255));
    // Bright crystal pixels exist (> 170 in blue channel) as well as dark backdrop (< 90 in red).
    assert!(buf.chunks_exact(4).any(|px| px[2] > 170));
    assert!(buf.chunks_exact(4).any(|px| px[0] < 90));

    // Undersized buffer is a safe no-op.
    let mut tiny = [0u8; 4];
    needle.rasterize_rgba(64, 64, &mut tiny);
    assert_eq!(tiny, [0, 0, 0, 0]);
}

/// Parameter validation rejects out-of-range and non-finite inputs cleanly.
#[test]
fn invalid_parameters_return_snow_error() {
    assert_eq!(
        Crystal::reiter(0.0, 0.5, 0.001).unwrap_err(),
        SnowError::InvalidParameter("alpha")
    );
    assert_eq!(
        Crystal::reiter(1.0, 1.5, 0.001).unwrap_err(),
        SnowError::InvalidParameter("beta")
    );
    assert_eq!(
        Crystal::reiter(1.0, 0.5, -0.1).unwrap_err(),
        SnowError::InvalidParameter("gamma")
    );
    assert_eq!(
        Crystal::reiter_with_radius(1.0, 0.5, 0.001, 2).unwrap_err(),
        SnowError::InvalidParameter("radius")
    );
    assert_eq!(
        Crystal::reiter(1.0, 0.5, 0.001)
            .unwrap()
            .with_step_dt(0.0)
            .unwrap_err(),
        SnowError::InvalidParameter("step_dt_s")
    );

    let mut bad_gg = GravnerGriffeathParams::dendrite();
    bad_gg.rho = 0.0;
    assert_eq!(
        Crystal::gravner_griffeath(bad_gg).unwrap_err(),
        SnowError::InvalidParameter("rho")
    );
}

/// Game-scale real-time budget: stepping a Reiter crystal (`R = 24`, 1,801 cells)
/// plus 64 continuous point queries stays within a 4 ms per-step real-time budget.
#[test]
#[ignore = "realtime_budget"]
fn crystal_game_scale_step() {
    const BUDGET_MS: f64 = 4.0;
    let mut crystal = Crystal::reiter_with_radius(1.0, 0.45, 0.001, 24).unwrap();
    // Warm up a few steps so diffusion & freezing branches are active.
    for _ in 0..10 {
        crystal.grow_step();
    }

    let mut step_times_ms = Vec::with_capacity(40);
    let mut acc = 0.0;
    for i in 0..40 {
        let t0 = Instant::now();
        crystal.grow_step();
        for k in 0..64 {
            let a = (i * 64 + k) as f64 * 0.013;
            acc += crystal.sample_xy(a.sin() * 0.5, a.cos() * 0.5);
        }
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        step_times_ms.push(elapsed_ms);
    }
    assert!(acc.is_finite());

    step_times_ms.sort_by(|a, b| a.total_cmp(b));
    let p99_ms = step_times_ms[(step_times_ms.len() * 99) / 100];
    assert!(
        p99_ms <= BUDGET_MS,
        "crystal game-scale step p99 {p99_ms:.3} ms exceeded {BUDGET_MS:.1} ms budget"
    );
}
