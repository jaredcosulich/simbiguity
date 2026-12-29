//! Acceptance and unit tests for spatial reaction–diffusion population dynamics.

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_life::{
    fisher_wave_speed, Garden, GardenParams, HabitatCell, HabitatGrid, LifeError, LocalDynamics,
    LotkaVolterra, LotkaVolterraParams, RosenzweigMacArthurParams, SpatialInput,
    SpatialPopulations, SpeciesConfig, SpeciesRole,
};
use simbiguity_math::Vec3;

/// With zero diffusion and zero advection, every cell of a Lotka–Volterra
/// spatial grid matches the point `LotkaVolterra` model to within `<= 1e-12`.
#[test]
fn no_diffusion_matches_point_model() {
    let grid = HabitatGrid::new(4, 3, 1.0).unwrap();
    let habitat = vec![HabitatCell::uniform(10.0); grid.len()];
    let species = vec![
        SpeciesConfig::prey(0.0, 0.0, 0.0),
        SpeciesConfig::predator(0.0, 0.0, 0.0),
    ];
    let mut spatial = SpatialPopulations::with_dynamics(
        grid,
        habitat,
        species,
        LocalDynamics::LotkaVolterra(LotkaVolterraParams::classic()),
    )
    .unwrap();

    // Give each cell a distinct initial (prey, predator) pair and track its exact point model.
    let mut points = Vec::with_capacity(grid.len());
    for iz in 0..grid.nz {
        for ix in 0..grid.nx {
            let x0 = 3.0 + 0.7 * (ix as f64) + 0.4 * (iz as f64);
            let y0 = 1.2 + 0.3 * (ix as f64) + 0.5 * (iz as f64);
            spatial.set_cell_density(ix, iz, 0, x0).unwrap();
            spatial.set_cell_density(ix, iz, 1, y0).unwrap();
            points.push(LotkaVolterra::classic(x0, y0).unwrap());
        }
    }

    for _ in 0..60 {
        spatial.try_step(Seconds(0.25)).unwrap();
        for pt in &mut points {
            pt.try_step(Seconds(0.25)).unwrap();
        }
    }

    let prey_slice = spatial.species_slice(0).unwrap();
    let pred_slice = spatial.species_slice(1).unwrap();
    let mut max_err = 0.0_f64;
    for (i, pt) in points.iter().enumerate() {
        let ex = (prey_slice[i] - pt.prey()).abs();
        let ey = (pred_slice[i] - pt.predators()).abs();
        max_err = max_err.max(ex).max(ey);
    }
    assert!(
        max_err <= 1e-12,
        "zero-diffusion spatial Lotka-Volterra drifted from point model by {max_err:e}"
    );
}

/// A Fisher–KPP logistic invasion wave with `r = 1.0` and `D = 0.25` travels
/// at the theoretical minimal speed `2 * sqrt(r * D) = 1.0` within `+-5%`.
#[test]
fn fisher_invasion_wave_speed() {
    let r = 1.0;
    let d = 0.25;
    let expected = fisher_wave_speed(r, d);
    assert!((expected - 1.0).abs() <= 1e-12);
    assert_eq!(fisher_wave_speed(0.0, d), 0.0);
    assert_eq!(fisher_wave_speed(r, -1.0), 0.0);

    // 1D strip (`nx = 320, nz = 1, dx = 0.25`, length 80) minimizes curvature and grid dispersion.
    let grid = HabitatGrid::new(320, 1, 0.25).unwrap();
    let habitat = vec![HabitatCell::uniform(1.0); grid.len()];
    let species = vec![SpeciesConfig::prey(d, 0.0, 0.0)];
    let mut sim = SpatialPopulations::with_dynamics(
        grid,
        habitat,
        species,
        LocalDynamics::Logistic { growth_rate: r },
    )
    .unwrap();

    // Seed a steep step profile at the left edge so the minimal-speed front develops.
    for ix in 0..24 {
        sim.set_cell_density(ix, 0, 0, 1.0).unwrap();
    }

    let front_x = |s: &SpatialPopulations| -> f64 {
        let u = s.species_slice(0).unwrap();
        let dx = s.grid().cell_size;
        for ix in 1..s.grid().nx {
            if u[ix - 1] >= 0.5 && u[ix] < 0.5 {
                let frac = (u[ix - 1] - 0.5) / (u[ix - 1] - u[ix]);
                return ((ix - 1) as f64 + 0.5 + frac) * dx;
            }
        }
        0.0
    };

    // Let the initial step relax to the asymptotic Fisher-KPP travelling-wave profile.
    for _ in 0..40 {
        sim.try_step(Seconds(0.5)).unwrap();
    }
    let t1 = sim.time();
    let x1 = front_x(&sim);

    for _ in 0..60 {
        sim.try_step(Seconds(0.5)).unwrap();
    }
    let t2 = sim.time();
    let x2 = front_x(&sim);

    let speed = (x2 - x1) / (t2 - t1);
    let rel_err = (speed - expected).abs() / expected;
    assert!(
        rel_err <= 0.05,
        "measured Fisher-KPP wave speed {speed:.4} differed from {expected:.4} by {:.2}% (> 5%)",
        rel_err * 100.0
    );
}

/// Pure diffusion in a closed box (including interior barriers and variable
/// movement costs) conserves total population to `<= 1e-12` relative error.
#[test]
fn populations_conserved_by_diffusion() {
    let grid = HabitatGrid::new(32, 24, 0.5).unwrap();
    let mut habitat = Vec::with_capacity(grid.len());
    for iz in 0..grid.nz {
        for ix in 0..grid.nx {
            if ix == 15 && iz > 4 && iz < 19 {
                habitat.push(HabitatCell::barrier());
            } else {
                let cost = 1.0 + 0.5 * ((ix + iz) % 3) as f64;
                habitat.push(HabitatCell::new(1.0, cost).unwrap());
            }
        }
    }
    let species = vec![
        SpeciesConfig::prey(0.45, 0.0, 0.0),
        SpeciesConfig::predator(0.25, 0.0, 0.0),
    ];
    let mut sim =
        SpatialPopulations::with_dynamics(grid, habitat, species, LocalDynamics::DiffusionOnly)
            .unwrap();

    sim.release_patch(3.0, 3.0, 2.5, 0, 120.0).unwrap();
    sim.release_patch(12.0, 8.0, 2.0, 1, 75.0).unwrap();
    sim.add_refuge(&[(5, 5), (5, 6), (6, 5), (6, 6)]);

    let total0_prey = sim.total(0);
    let total0_pred = sim.total(1);
    assert!(total0_prey > 100.0 && total0_pred > 50.0);

    for _ in 0..80 {
        sim.try_step(Seconds(0.25)).unwrap();
    }

    let rel_err_prey = (sim.total(0) - total0_prey).abs() / total0_prey;
    let rel_err_pred = (sim.total(1) - total0_pred).abs() / total0_pred;
    assert!(
        rel_err_prey <= 1e-12 && rel_err_pred <= 1e-12,
        "diffusion failed to conserve mass: prey err={rel_err_prey:e}, pred err={rel_err_pred:e}"
    );
}

/// Adding a predator-free prey refuge raises the minimum prey population
/// experienced across an oscillatory boom-bust cycle (`min_with / min_without > 1.0`).
#[test]
fn refuge_raises_minimum_prey() {
    let run_case = |with_refuge: bool| -> f64 {
        let grid = HabitatGrid::new(32, 32, 0.5).unwrap();
        let habitat = vec![HabitatCell::uniform(1.0); grid.len()];
        let rm = RosenzweigMacArthurParams {
            prey_growth: 1.0,
            predation_rate: 1.45,
            half_saturation: 0.16,
            conversion: 0.65,
            predator_mortality: 0.22,
        };
        let species = vec![
            SpeciesConfig::prey(0.18, 0.0, 0.55),
            SpeciesConfig::predator(0.18, 0.0, 0.55),
        ];
        let mut sim = SpatialPopulations::with_dynamics(
            grid,
            habitat,
            species,
            LocalDynamics::RosenzweigMacArthur(rm),
        )
        .unwrap();

        if with_refuge {
            let mut cells = Vec::new();
            for iz in 11..=20 {
                for ix in 11..=20 {
                    cells.push((ix, iz));
                }
            }
            sim.add_refuge(&cells);
        }

        let mut min_prey = sim.total(0);
        for _ in 0..100 {
            sim.try_step(Seconds(0.35)).unwrap();
            let cur = sim.total(0);
            if cur < min_prey {
                min_prey = cur;
            }
        }
        min_prey
    };

    let min_without = run_case(false);
    let min_with = run_case(true);
    let ratio = min_with / min_without.max(1e-12);
    assert!(
        ratio > 1.0,
        "expected refuge to raise minimum prey (ratio > 1.0), got {ratio:.4} (with={min_with:.4}, without={min_without:.4})"
    );
}

/// Advisory performance regression guard: stepping a 256x256 spatial population
/// grid stays within a machine-independent same-run ratio against
/// `throughput_reference_work_loop` across interleaved rounds.
///
/// Reference iterations (`800_000`) are sized to ~74% of 5 steps (~9.5 ms vs
/// ~12.7 ms on 2.20 GHz Broadwell x86_64) across 5 interleaved rounds so
/// parallel test contention lands evenly on both sides.
/// Measured x86_64 baseline: ~1.35× (`MAX_RATIO = 3.0`, ~2.2× headroom).
#[test]
#[ignore = "same_run_ratio"]
fn spatial_256x256_step() {
    let grid = HabitatGrid::new(256, 256, 1.0).unwrap();
    let habitat = vec![HabitatCell::uniform(1.0); grid.len()];
    let species = vec![
        SpeciesConfig::prey(0.20, 0.0, 0.45),
        SpeciesConfig::predator(0.20, 0.0, 0.25),
    ];
    let mut sim = SpatialPopulations::with_dynamics(
        grid,
        habitat,
        species,
        LocalDynamics::RosenzweigMacArthur(RosenzweigMacArthurParams::spirals()),
    )
    .unwrap();

    // Warm up caches before timing interleaved rounds.
    for _ in 0..5 {
        sim.try_step(Seconds(1.0 / 60.0)).unwrap();
    }

    const ROUNDS: usize = 5;
    const STEPS_PER_ROUND: usize = 5;
    const REF_ITERS: u32 = 800_000;
    // Measured on Broadwell x86_64 (~1.35× median; ~12.7 ms vs ~9.5 ms ref);
    // 3.0× gives ~2.2× headroom across x86_64/ARM and parallel CI load.
    const MAX_RATIO: f64 = 3.0;

    let measurement = simbiguity_core::timing::measure_interleaved_ratio(
        ROUNDS,
        || {
            for _ in 0..STEPS_PER_ROUND {
                sim.try_step(Seconds(1.0 / 60.0)).unwrap();
            }
        },
        || {
            let _ = simbiguity_core::timing::throughput_reference_work_loop(REF_ITERS);
        },
    );
    let total_prey = sim.total(0);
    assert!(total_prey.is_finite() && total_prey > 0.0);
    if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
        &measurement,
        MAX_RATIO,
        cfg!(not(coverage)),
        "spatial_256x256_step",
    ) {
        panic!("{msg}");
    }
}

/// Advection up the carrying-capacity gradient migrates a herd toward richer
/// grazing as habitat shifts seasonally via `update_habitat_with`.
#[test]
fn seasonal_migration_follows_habitat_gradient() {
    let grid = HabitatGrid::new(20, 20, 1.0).unwrap();
    let habitat = vec![HabitatCell::uniform(1.0); grid.len()];
    let species = vec![SpeciesConfig::prey(0.15, 2.5, 0.0)];
    let mut sim =
        SpatialPopulations::with_dynamics(grid, habitat, species, LocalDynamics::DiffusionOnly)
            .unwrap();

    // Concentrate grazing in the north (high z) and release herd in the south.
    sim.update_habitat_with(|_x, z| {
        let k = 0.2 + 1.5 * (z / 20.0);
        HabitatCell::uniform(k)
    })
    .unwrap();
    sim.release_patch(10.0, 4.0, 3.0, 0, 50.0).unwrap();

    let center_z = |s: &SpatialPopulations| -> f64 {
        let u = s.species_slice(0).unwrap();
        let g = s.grid();
        let mut num = 0.0;
        let mut den = 0.0;
        for iz in 0..g.nz {
            let wz = g.origin_z + (iz as f64 + 0.5) * g.cell_size;
            for ix in 0..g.nx {
                let d = u[iz * g.nx + ix];
                num += d * wz;
                den += d;
            }
        }
        num / den
    };

    let z0 = center_z(&sim);
    for _ in 0..40 {
        sim.try_step(Seconds(0.5)).unwrap();
    }
    let z1 = center_z(&sim);
    assert!(
        z1 > z0 + 2.0,
        "expected herd to migrate north toward higher K ({z0:.2} -> {z1:.2})"
    );
}

/// Seeded demographic noise is deterministic for a given seed, supports local
/// extinction of tiny populations, and preserves `Snapshot` bit-exact restore.
#[test]
fn stochastic_noise_determinism_queries_and_traits() {
    let grid = HabitatGrid::new(12, 12, 0.5)
        .unwrap()
        .with_origin(-3.0, -3.0)
        .unwrap();
    assert_eq!(grid.len(), 144);
    assert!(!grid.is_empty());
    assert!((grid.cell_area() - 0.25).abs() <= 1e-12);
    assert!((grid.width() - 6.0).abs() <= 1e-12);
    assert!((grid.depth() - 6.0).abs() <= 1e-12);
    assert!(HabitatCell::barrier().is_barrier());
    assert!(!HabitatCell::uniform(1.0).is_barrier());
    assert_eq!(grid.cell_center(0, 0), (-2.75, -2.75));
    assert_eq!(grid.world_to_cell(-2.75, -2.75), Some((0, 0)));
    assert_eq!(grid.world_to_cell(99.0, 0.0), None);
    assert_eq!(grid.world_to_cell(f64::NAN, 0.0), None);

    let habitat = vec![HabitatCell::uniform(1.0); grid.len()];
    let species = vec![
        SpeciesConfig::prey(0.12, 0.0, 0.4),
        SpeciesConfig::predator(0.12, 0.0, 0.3),
    ];

    let mut sim_a = SpatialPopulations::new(grid, habitat.clone(), species.clone())
        .unwrap()
        .with_seed(777)
        .with_stochastic(0.08, 777)
        .unwrap();
    let mut sim_b = SpatialPopulations::new(grid, habitat, species)
        .unwrap()
        .with_stochastic(0.08, 777)
        .unwrap();

    let snap = sim_a.snapshot();
    for _ in 0..10 {
        sim_a.step(Seconds(0.2));
        sim_b.step(Seconds(0.2));
    }
    assert_eq!(sim_a.species_slice(0), sim_b.species_slice(0));
    assert_eq!(sim_a.species_slice(1), sim_b.species_slice(1));

    // Point queries, Vec3 query, circular valley count, and Simulation::apply
    let d_center = sim_a.density_at(0.0, 0.0, 0);
    let d_vec3 = sim_a.density_at_vec3(Vec3::new(0.0, 5.0, 0.0), 0);
    assert!((d_center - d_vec3).abs() <= 1e-12);
    assert_eq!(sim_a.density_at(99.0, 0.0, 0), 0.0);
    assert_eq!(sim_a.density_at(0.0, 0.0, 99), 0.0);
    assert!(sim_a.population_in_circle(0.0, 0.0, 2.0, 0) > 0.0);
    assert_eq!(sim_a.population_in_circle(0.0, 0.0, -1.0, 0), 0.0);
    assert_eq!(sim_a.population_in_circle(0.0, 0.0, 2.0, 99), 0.0);
    assert_eq!(sim_a.total(99), 0.0);
    assert_eq!(sim_a.mean_density(99), 0.0);

    let before = sim_a.total(0);
    sim_a.apply(SpatialInput::Release {
        x: 0.0,
        z: 0.0,
        species: 0,
        amount: 5.0,
    });
    assert!((sim_a.total(0) - (before + 5.0)).abs() <= 1e-9);

    sim_a.apply(SpatialInput::AddRefuge(vec![(5, 5), (6, 6)]));
    assert!(sim_a.refuge_mask()[5 * 12 + 5]);
    assert_eq!(sim_a.species_slice(1).unwrap()[5 * 12 + 5], 0.0);
    sim_a.apply(SpatialInput::ClearRefuge(vec![(5, 5)]));
    assert!(!sim_a.refuge_mask()[5 * 12 + 5]);
    sim_a.clear_refuge(&[(6, 6)]);
    assert!(!sim_a.refuge_mask()[6 * 12 + 6]);

    sim_a.apply(SpatialInput::SetStochastic {
        noise: 0.0,
        seed: 1,
    });
    assert_eq!(sim_a.state().stochastic_noise, 0.0);
    sim_a.apply(SpatialInput::SetHabitat(vec![
        HabitatCell::uniform(2.0);
        grid.len()
    ]));
    assert_eq!(sim_a.habitat()[0].carrying_capacity, 2.0);

    sim_a.restore(&snap);
    assert_eq!(sim_a, snap);
}

/// Three-species `LocalDynamics::Garden` on a spatial grid with zero diffusion
/// matches the point `Garden` model to machine precision, and validation guards
/// reject invalid grid, habitat, species, dynamics, and release arguments.
#[test]
fn garden_spatial_match_and_validation_errors() {
    let grid = HabitatGrid::new(2, 2, 1.0).unwrap();
    let habitat = vec![HabitatCell::uniform(2000.0); grid.len()];
    let species = vec![
        SpeciesConfig::new(SpeciesRole::Prey, 0.0, 0.0, 520.0).unwrap(),
        SpeciesConfig::new(SpeciesRole::Predator, 0.0, 0.0, 32.0).unwrap(),
        SpeciesConfig::new(SpeciesRole::TopPredator, 0.0, 0.0, 4.0).unwrap(),
    ];
    let mut sp = SpatialPopulations::new(grid, habitat, species).unwrap();
    assert_eq!(
        sp.dynamics(),
        LocalDynamics::Garden(GardenParams::conservatory())
    );

    let mut pt = Garden::balanced().unwrap();
    for _ in 0..30 {
        sp.try_step(Seconds(1.0)).unwrap();
        pt.try_step(Seconds(1.0)).unwrap();
    }
    assert!((sp.species_slice(0).unwrap()[0] - pt.aphids()).abs() <= 1e-10);
    assert!((sp.species_slice(1).unwrap()[0] - pt.ladybirds()).abs() <= 1e-10);
    assert!((sp.species_slice(2).unwrap()[0] - pt.birds()).abs() <= 1e-10);

    // Validation checks across types
    assert_eq!(
        HabitatGrid::new(0, 4, 1.0),
        Err(LifeError::InvalidParameter("nx"))
    );
    assert_eq!(
        HabitatGrid::new(4, 0, 1.0),
        Err(LifeError::InvalidParameter("nz"))
    );
    assert_eq!(
        HabitatGrid::new(4, 4, 0.0),
        Err(LifeError::InvalidParameter("cell_size"))
    );
    assert_eq!(
        grid.with_origin(f64::NAN, 0.0),
        Err(LifeError::InvalidParameter("origin"))
    );
    assert_eq!(
        HabitatCell::new(-1.0, 1.0),
        Err(LifeError::InvalidParameter("carrying_capacity"))
    );
    assert_eq!(
        HabitatCell::new(1.0, 0.5),
        Err(LifeError::InvalidParameter("movement_cost"))
    );
    assert_eq!(
        SpeciesConfig::new(SpeciesRole::Prey, -0.1, 0.0, 1.0),
        Err(LifeError::InvalidParameter("diffusion"))
    );
    assert_eq!(
        SpeciesConfig::new(SpeciesRole::Prey, 0.1, -0.1, 1.0),
        Err(LifeError::InvalidParameter("advection"))
    );
    assert_eq!(
        SpeciesConfig::new(SpeciesRole::Prey, 0.1, 0.0, -1.0),
        Err(LifeError::InvalidParameter("initial_density"))
    );

    let rm = RosenzweigMacArthurParams::spirals();
    assert!(rm.equilibrium(1.0).is_some());
    assert!(rm.equilibrium(0.0).is_none());
    let mut bad_rm = rm;
    bad_rm.prey_growth = 0.0;
    assert!(bad_rm.validate().is_err());

    assert_eq!(sp.try_step(Seconds(-0.1)), Err(LifeError::InvalidTimeStep));
    sp.try_step(Seconds(0.0)).unwrap();
    assert!(sp.release(0.5, 0.5, 9, 1.0).is_err());
    assert!(sp.release(0.5, 0.5, 0, -1.0).is_err());
    assert!(sp.release(99.0, 0.5, 0, 1.0).is_err());
    assert!(sp.release_patch(0.5, 0.5, 0.0, 0, 1.0).is_err());
    assert!(sp.set_cell_density(0, 0, 9, 1.0).is_err());
    assert!(sp.set_cell_density(0, 0, 0, -1.0).is_err());
    assert!(sp.set_cell_density(99, 0, 0, 1.0).is_err());
    assert!(sp.set_habitat(vec![]).is_err());
    assert!(sp.set_stochastic(-0.1, 1).is_err());
}

/// Stiff spatial diffusion far above the explicit CFL limit (`4*D*dt/dx² >> 1`)
/// runs in a single conservative ADI pass per step, stays non-negative, keeps
/// zero density inside barriers and predator refuges, conserves total mass to
/// `<= 1e-12`, and agrees closely with fine explicit substeps.
#[test]
fn stiff_implicit_adi_diffusion_conserves_mass_and_beats_explicit_cfl() {
    let grid = HabitatGrid::new(24, 20, 0.25).unwrap();
    let mut habitat = Vec::with_capacity(grid.len());
    for iz in 0..grid.nz {
        for ix in 0..grid.nx {
            if ix == 11 && iz > 3 && iz < 16 {
                habitat.push(HabitatCell::barrier());
            } else {
                habitat.push(HabitatCell::new(1.0, 1.0 + 0.25 * ((ix + iz) % 2) as f64).unwrap());
            }
        }
    }
    let species = vec![
        SpeciesConfig::prey(2.0, 0.0, 0.0),
        SpeciesConfig::predator(1.5, 0.0, 0.0),
    ];
    let mut stiff = SpatialPopulations::with_dynamics(
        grid,
        habitat.clone(),
        species.clone(),
        LocalDynamics::DiffusionOnly,
    )
    .unwrap();
    let mut fine =
        SpatialPopulations::with_dynamics(grid, habitat, species, LocalDynamics::DiffusionOnly)
            .unwrap();

    stiff.release_patch(1.5, 2.0, 1.0, 0, 80.0).unwrap();
    stiff.release_patch(4.5, 3.0, 1.0, 1, 50.0).unwrap();
    stiff.add_refuge(&[(4, 4), (4, 5), (5, 4), (5, 5)]);

    fine.release_patch(1.5, 2.0, 1.0, 0, 80.0).unwrap();
    fine.release_patch(4.5, 3.0, 1.0, 1, 50.0).unwrap();
    fine.add_refuge(&[(4, 4), (4, 5), (5, 4), (5, 5)]);

    let prey0 = stiff.total(0);
    let pred0 = stiff.total(1);

    // Explicit CFL for D=2.0, dx=0.25 is 0.75 / 128 ≈ 0.00586.
    // Step stiff ADI at dt = 0.05 (8.5× above explicit CFL) vs fine explicit dt = 0.0025.
    for _ in 0..10 {
        stiff.try_step(Seconds(0.05)).unwrap();
        for _ in 0..20 {
            fine.try_step(Seconds(0.0025)).unwrap();
        }
    }

    assert!((stiff.total(0) - prey0).abs() / prey0 <= 1e-12);
    assert!((stiff.total(1) - pred0).abs() / pred0 <= 1e-12);

    let stiff_prey = stiff.species_slice(0).unwrap();
    let fine_prey = fine.species_slice(0).unwrap();
    let stiff_pred = stiff.species_slice(1).unwrap();
    assert!(stiff_prey.iter().all(|&v| v.is_finite() && v >= 0.0));
    assert!(stiff_pred.iter().all(|&v| v.is_finite() && v >= 0.0));
    // Zero leakage into barrier cells and predator refuge cells.
    assert_eq!(stiff_prey[8 * grid.nx + 11], 0.0);
    assert_eq!(stiff_pred[4 * grid.nx + 4], 0.0);

    let peak = fine_prey.iter().copied().fold(0.0_f64, f64::max);
    let max_diff = stiff_prey
        .iter()
        .zip(fine_prey)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f64, f64::max);
    assert!(
        max_diff / peak < 0.08,
        "stiff ADI drifted too far from fine reference: max_diff={max_diff:.4}, peak={peak:.4}"
    );
}
