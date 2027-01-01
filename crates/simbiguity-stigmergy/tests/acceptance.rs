//! Physical acceptance tests for `simbiguity-stigmergy`, proving every row of
//! the plan's acceptance table and every `proves` entry in `capabilities.toml`:
//!
//! 1. `equal_trails_give_even_choice`: Deneubourg rule at `A = B` equals `0.5 ± 1e-12`.
//! 2. `double_bridge_short_branch_wins`: share of ants on the short branch exceeds `0.8`
//!    at branch ratio `2.0` after initial symmetric exploration.
//! 3. `trail_decay_exact`: total pheromone `÷ M_0 (1 - rho)^n` equals `1.0 ± 1e-9`
//!    on a periodic box with diffusion and no deposition.
//! 4. `tube_network_solves_maze`: converged path length `÷` Dijkstra shortest path
//!    equals `1.0 ± 1e-6` on Nakagaki's multi-route maze.
//! 5. `stigmergy_deterministic`: identical seeds and `Snapshot::restore` produce
//!    bit-identical trails, agents, and conductivities (`0` diff).
//! 6. `colony_2000_ants_step`: real-time budget `<= 2.0 ms` per step for 2,000 ants
//!    (raw per-step p99/max via `FramePacingStats::record`, `#[ignore = "realtime_budget"]`).

use simbiguity_core::timing::FramePacingStats;
use simbiguity_core::{FixedClock, Lockstep, Seconds, Simulation, Snapshot};
use simbiguity_stigmergy::{
    deneubourg_choice_probability, BoundaryMode, Colony, ColonyConfig, ColonyInput, FoodSource,
    Nest, OatFlake, SlimeMould, SlimeMouldConfig, SlimeMouldInput, StigmergyError, TrailField,
    TubeNetwork, TubeNetworkInput, CHANNEL_FOOD, CHANNEL_HOME,
};

/// Deneubourg's two-branch choice rule `P_A = (k + A)^n / ((k + A)^n + (k + B)^n)`
/// returns `0.5 ± 1e-12` whenever `A == B`, and monotonically favours the stronger
/// branch while obeying `P(A, B) + P(B, A) = 1`.
#[test]
fn equal_trails_give_even_choice() {
    for &conc in &[0.0, 0.05, 1.0, 12.5, 500.0] {
        for &k in &[0.01, 0.2, 20.0] {
            for &n in &[1.0, 2.0, 3.0] {
                let p = deneubourg_choice_probability(conc, conc, k, n);
                assert!(
                    (p - 0.5).abs() <= 1e-12,
                    "expected 0.5 +- 1e-12 for A=B={conc}, k={k}, n={n}, got {p}"
                );
            }
        }
    }

    // Symmetry and monotonicity when A != B.
    let p_ab = deneubourg_choice_probability(4.0, 1.0, 0.2, 2.0);
    let p_ba = deneubourg_choice_probability(1.0, 4.0, 0.2, 2.0);
    assert!(p_ab > 0.85, "stronger branch should dominate, got {p_ab}");
    assert!((p_ab + p_ba - 1.0).abs() <= 1e-12);
    // Degenerate/non-finite inputs fall back safely.
    assert!((deneubourg_choice_probability(f64::NAN, -1.0, -5.0, 0.0) - 0.5).abs() <= 1e-12);
}

/// In Goss & Deneubourg's (1989) asymmetric double-bridge experiment with branch
/// length ratio 2:1, ants initially explore both bridges and then lock > 80% of
/// bridge traffic onto the shorter upper branch without any leader or map.
#[test]
fn double_bridge_short_branch_wins() {
    let mut colony = Colony::double_bridge(2.0, 320, 42).expect("build double bridge");
    let dt = Seconds(1.0 / 30.0);

    // Early exploration phase: ants enter both branches before food pheromone locks in.
    for _ in 0..45 {
        colony.step(dt);
    }
    let early = colony.state().clone();
    assert!(
        early.short_branch_ants > 0 && early.long_branch_ants > 0,
        "early traffic should explore both branches (short={}, long={})",
        early.short_branch_ants,
        early.long_branch_ants
    );

    // Continue to convergence.
    for _ in 45..500 {
        colony.step(dt);
    }
    let share = colony.short_branch_share();
    assert!(
        share > 0.8,
        "expected short-branch share > 0.8 after 500 steps, got {share:.4} (short={}, long={})",
        colony.state().short_branch_ants,
        colony.state().long_branch_ants
    );
    assert!(
        colony.state().food_delivered > 0,
        "colony should deliver food back to nest"
    );
}

/// On a periodic box with mass-conserving 5-point diffusion and no deposition,
/// total pheromone decays as `M_n = M_0 (1 - rho)^n` with ratio `1.0 ± 1e-9`.
#[test]
fn trail_decay_exact() {
    let mut field = TrailField::new(32, 24, 1.0, 2)
        .expect("build periodic trail field")
        .with_boundary(BoundaryMode::Periodic);

    // Seed an asymmetric multi-peak initial distribution on channel 0.
    field.deposit(0, 5.5, 4.5, 12.0);
    field.deposit(0, 0.2, 23.7, 7.25);
    field.deposit(0, 31.8, 0.1, 4.75);
    field.deposit(0, 16.0, 12.0, 19.5);
    field.deposit(1, 10.0, 10.0, 5.0);

    let m0 = field.total_mass(0);
    assert!(m0 > 40.0);

    let diffusion = 0.32;
    let rho = 0.04;
    let steps = 80u32;

    for _ in 0..steps {
        field
            .diffuse_and_evaporate(diffusion, rho, None)
            .expect("diffuse and evaporate");
    }

    let expected = m0 * (1.0 - rho).powi(steps as i32);
    let ratio = field.total_mass(0) / expected;
    assert!(
        (ratio - 1.0).abs() <= 1e-9,
        "expected decay ratio 1.0 +- 1e-9, got {ratio:.12} (mass={}, expected={expected})",
        field.total_mass(0)
    );

    // With zero evaporation, diffusion alone conserves total mass to machine precision.
    let m_before = field.total_mass(1);
    for _ in 0..50 {
        field
            .diffuse_and_evaporate(0.4, 0.0, None)
            .expect("pure diffusion");
    }
    let conserved_ratio = field.total_mass(1) / m_before;
    assert!(
        (conserved_ratio - 1.0).abs() <= 1e-12,
        "pure diffusion must conserve mass, got ratio {conserved_ratio:.15}"
    );
}

/// Tero et al. (2007) adaptive Poiseuille tube network solves Nakagaki's
/// multi-route maze with dead ends and detours until the active tube network
/// matches Dijkstra's exact shortest path within `1.0 ± 1e-6`.
#[test]
fn tube_network_solves_maze() {
    let mut net = TubeNetwork::nakagaki_maze().expect("build nakagaki maze");
    let dijkstra = net
        .dijkstra_shortest_path_length()
        .expect("maze should be connected");
    assert!(
        (dijkstra - 110.0).abs() <= 1e-9,
        "expected 110.0 m shortest path, got {dijkstra}"
    );

    for _ in 0..160 {
        net.step(Seconds(0.18));
    }

    let active_len = net.active_tube_length(0.05);
    let active_ratio = active_len / dijkstra;
    assert!(
        (active_ratio - 1.0).abs() <= 1e-6,
        "expected converged active length / Dijkstra == 1.0 +- 1e-6, got {active_ratio:.9} (active={active_len}, dijkstra={dijkstra})"
    );

    let (path, traced_len) = net
        .converged_path()
        .expect("dominant path should reach sink");
    assert_eq!(path.first().copied(), Some(net.source()));
    assert_eq!(path.last().copied(), Some(net.sink()));
    let path_ratio = traced_len / dijkstra;
    assert!(
        (path_ratio - 1.0).abs() <= 1e-6,
        "expected traced path / Dijkstra == 1.0 +- 1e-6, got {path_ratio:.9}"
    );
}

/// Same seed produces bit-identical trails, agents, and tube conductivities
/// across separate runs AND across `Snapshot::snapshot` / `Snapshot::restore`.
#[test]
fn stigmergy_deterministic() {
    let dt = Seconds(1.0 / 30.0);

    // 1. Colony determinism + Snapshot/restore bit-exactness.
    let mut c1 = Colony::foraging_arena(180, 12345).expect("c1");
    let mut c2 = Colony::foraging_arena(180, 12345).expect("c2");
    for _ in 0..40 {
        c1.step(dt);
        c2.step(dt);
    }
    let snap = c1.snapshot();
    for _ in 0..40 {
        c1.step(dt);
        c2.step(dt);
    }
    assert_eq!(
        c1.trail().channel_slice(CHANNEL_HOME).unwrap(),
        c2.trail().channel_slice(CHANNEL_HOME).unwrap()
    );
    assert_eq!(
        c1.trail().channel_slice(CHANNEL_FOOD).unwrap(),
        c2.trail().channel_slice(CHANNEL_FOOD).unwrap()
    );
    assert_eq!(c1.ants(), c2.ants());
    assert_eq!(c1.state(), c2.state());

    // Rewind c1 to step 40 and replay 40 steps: must match c2 bit-for-bit.
    c1.restore(&snap);
    for _ in 0..40 {
        c1.step(dt);
    }
    assert_eq!(
        c1.trail().channel_slice(CHANNEL_FOOD).unwrap(),
        c2.trail().channel_slice(CHANNEL_FOOD).unwrap()
    );
    assert_eq!(c1.ants(), c2.ants());

    // 2. SlimeMould determinism + Snapshot/restore bit-exactness.
    let mut s1 = SlimeMould::oat_flake_network(400, 777).expect("s1");
    let mut s2 = SlimeMould::oat_flake_network(400, 777).expect("s2");
    for _ in 0..20 {
        s1.step(dt);
        s2.step(dt);
    }
    let s_snap = s1.snapshot();
    for _ in 0..20 {
        s1.step(dt);
        s2.step(dt);
    }
    assert_eq!(
        s1.trail().channel_slice(0).unwrap(),
        s2.trail().channel_slice(0).unwrap()
    );
    assert_eq!(s1.agents(), s2.agents());
    s1.restore(&s_snap);
    for _ in 0..20 {
        s1.step(dt);
    }
    assert_eq!(
        s1.trail().channel_slice(0).unwrap(),
        s2.trail().channel_slice(0).unwrap()
    );

    // 3. TubeNetwork determinism + Snapshot/restore bit-exactness.
    let mut t1 = TubeNetwork::nakagaki_maze().expect("t1");
    let mut t2 = TubeNetwork::nakagaki_maze().expect("t2");
    for _ in 0..15 {
        t1.step(Seconds(0.18));
        t2.step(Seconds(0.18));
    }
    let t_snap = t1.snapshot();
    for _ in 0..15 {
        t1.step(Seconds(0.18));
        t2.step(Seconds(0.18));
    }
    assert_eq!(t1.edges(), t2.edges());
    t1.restore(&t_snap);
    for _ in 0..15 {
        t1.step(Seconds(0.18));
    }
    assert_eq!(t1.edges(), t2.edges());
}

/// Moving food in the foraging arena lets evaporation clear the abandoned trail
/// while the colony builds a fresh trail to the new food coordinates.
#[test]
fn moving_food_erases_old_trail_and_builds_new_one() {
    let mut colony = Colony::foraging_arena(320, 42).expect("foraging arena");
    let dt = Seconds(1.0 / 30.0);
    for _ in 0..220 {
        colony.step(dt);
    }
    let old_peak = colony.food_trail_at(78.0, 24.0);
    assert!(old_peak > 0.1, "expected initial food trail near old food");

    colony.apply(ColonyInput::MoveFood {
        index: 0,
        x: 76.0,
        z: 50.0,
    });
    for _ in 0..260 {
        colony.step(dt);
    }
    let decayed_old = colony.food_trail_at(78.0, 24.0);
    let new_peak = colony.food_trail_at(76.0, 50.0);
    assert!(
        new_peak > decayed_old * 2.0,
        "new food trail ({new_peak:.3}) should exceed faded old trail ({decayed_old:.3})"
    );
}

/// Covers error paths, `TrailField` zero-flux obstacles & bilinear point queries,
/// `SlimeMould` inputs, `TubeNetwork` mutations & trail stamping, and `Lockstep`.
#[test]
fn unit_invariants_errors_and_lockstep() {
    // TrailField validation & obstacle zero-flux barrier.
    assert!(matches!(
        TrailField::new(1, 8, 1.0, 1),
        Err(StigmergyError::InvalidGrid { .. })
    ));
    assert!(matches!(
        TrailField::new(8, 8, -1.0, 1),
        Err(StigmergyError::InvalidParameter {
            name: "cell_size",
            ..
        })
    ));
    let mut tf = TrailField::new(10, 6, 1.0, 1)
        .unwrap()
        .with_max_concentration(10.0)
        .unwrap();
    tf.deposit(0, 2.5, 3.5, 25.0);
    assert!((tf.cell(0, 2, 3) - 10.0).abs() <= 1e-12);
    assert!(tf.trail_at(0, 2.5, 3.5) > 5.0);
    assert!(matches!(
        tf.channel_slice(3),
        Err(StigmergyError::InvalidChannel { .. })
    ));
    // Vertical obstacle wall at x = 5 must prevent any pheromone leaking to x >= 6.
    let mut wall = vec![false; 60];
    for iz in 0..6 {
        wall[iz * 10 + 5] = true;
    }
    for _ in 0..30 {
        tf.diffuse_and_evaporate(0.4, 0.0, Some(&wall)).unwrap();
    }
    assert_eq!(tf.cell(0, 6, 3), 0.0);
    assert_eq!(tf.cell(0, 7, 3), 0.0);
    assert_eq!(tf.world_to_cell(2.5, 3.5), Some((2, 3)));
    assert!(tf.max_value(0) > 0.0);
    tf.set_cell(0, 1, 1, 4.5);
    assert!((tf.cell(0, 1, 1) - 4.5).abs() <= 1e-12);
    tf.channel_slice_mut(0).unwrap()[0] = 2.0;
    assert!((tf.cell(0, 0, 0) - 2.0).abs() <= 1e-12);
    tf.clear_channel(0).unwrap();
    assert_eq!(tf.total_mass(0), 0.0);

    // Colony validation & obstacle / input handling.
    let bad_cfg = ColonyConfig {
        ant_count: 0,
        ..ColonyConfig::default()
    };
    assert!(matches!(
        Colony::new(
            bad_cfg,
            Nest {
                x: 10.0,
                z: 10.0,
                radius: 3.0
            },
            vec![]
        ),
        Err(StigmergyError::NoAgents)
    ));
    assert!(matches!(
        Colony::double_bridge(9.0, 50, 1),
        Err(StigmergyError::InvalidParameter {
            name: "branch_ratio",
            ..
        })
    ));
    let mut col = Colony::foraging_arena(40, 7).unwrap();
    col.set_obstacle_cell(20, 20, true);
    assert!(col.is_blocked(20.5, 20.5));
    col.paint_obstacle_circle(30.0, 30.0, 3.0, true);
    assert!(col.is_blocked(30.0, 30.0));
    col.apply(ColonyInput::AddFood(FoodSource::new(
        60.0, 48.0, 4.0, 500.0,
    )));
    assert_eq!(col.food_sources().len(), 2);
    assert!(col.food_remaining() > 20_000.0);
    col.apply(ColonyInput::SetEvaporation(0.02));
    col.apply(ColonyInput::SetDiffusion(0.15));
    col.apply(ColonyInput::ClearObstacles);
    assert!(!col.is_blocked(30.0, 30.0));

    // SlimeMould validation, inputs & Lockstep stepping.
    assert!(matches!(
        SlimeMould::new(
            SlimeMouldConfig {
                agent_count: 0,
                ..SlimeMouldConfig::default()
            },
            vec![]
        ),
        Err(StigmergyError::NoAgents)
    ));
    let mut mould = SlimeMould::oat_flake_network(200, 11).unwrap();
    mould.apply(SlimeMouldInput::AddFood(OatFlake::new(
        50.0, 20.0, 2.0, 5.0,
    )));
    mould.apply(SlimeMouldInput::MoveFood {
        index: 0,
        x: 45.0,
        z: 30.0,
    });
    mould.apply(SlimeMouldInput::SetEvaporation(0.06));
    mould.apply(SlimeMouldInput::SetSensorDistance(5.5));
    let mut lockstep = Lockstep::new(FixedClock::new(Seconds(1.0 / 30.0)));
    let stepped = lockstep.advance(Seconds(0.1), &mut [&mut col, &mut mould]);
    assert_eq!(stepped.steps, 3);
    assert!(col.home_trail_at(col.nest().x, col.nest().z) > 0.0);
    assert!(mould.trail_at(45.0, 30.0) > 0.0);

    // TubeNetwork error handling, grid maze, step_flow, Euclidean edges, mu/gamma, reset, and trail stamping.
    let grid = [[1, 1, 1], [1, 0, 1], [1, 1, 1]];
    let mut mini = TubeNetwork::from_grid_maze(&grid, (0, 0), (2, 2), 5.0, 0.0, 0.0).unwrap();
    mini.step_flow(0.2).unwrap();
    assert_eq!(mini.state().steps, 1);
    let mut g = TubeNetwork::new()
        .with_mu(1.0)
        .unwrap()
        .with_gamma(1.0)
        .unwrap();
    let a = g.add_node(0.0, 0.0).unwrap();
    let b = g.add_node(10.0, 0.0).unwrap();
    let c = g.add_node(5.0, 8.0).unwrap();
    g.add_euclidean_edge(a, b).unwrap();
    g.add_euclidean_edge(a, c).unwrap();
    g.add_euclidean_edge(c, b).unwrap();
    assert!(matches!(
        g.set_source_sink(a, a),
        Err(StigmergyError::InvalidSourceSink)
    ));
    assert!(matches!(
        g.set_source_sink(a, simbiguity_stigmergy::TubeNodeId(9)),
        Err(StigmergyError::InvalidNode { .. })
    ));
    assert!(matches!(
        g.add_edge(a, a, 1.0, 1.0),
        Err(StigmergyError::InvalidEdge { .. })
    ));
    g.set_source_sink(a, b).unwrap();
    for _ in 0..40 {
        g.step(Seconds(0.2));
    }
    let mut stamped = TrailField::new(16, 16, 1.0, 1).unwrap();
    g.stamp_into_trail(&mut stamped, 0);
    assert!(stamped.total_mass(0) > 0.0);
    g.apply(TubeNetworkInput::SetMu(1.2));
    g.apply(TubeNetworkInput::SetGamma(0.9));
    g.apply(TubeNetworkInput::ResetConductivities(1.0));
    assert_eq!(g.state().steps, 0);
}

/// Real-time advisory budget: stepping a 2,000-ant colony stays `<= 2.0 ms` per
/// step (raw per-step p99 and max via `FramePacingStats::record`, no averaging).
#[test]
#[ignore = "realtime_budget"]
fn colony_2000_ants_step() {
    const BUDGET_MS: f64 = 2.0;
    const FRAMES: usize = 120;

    let mut colony = Colony::foraging_arena(2_000, 42).expect("build 2000-ant colony");
    let dt = Seconds(1.0 / 30.0);

    // Warm up caches before sampling individual steps.
    for _ in 0..5 {
        colony.step(dt);
    }

    let stats = FramePacingStats::record(FRAMES, |_frame| {
        colony.step(dt);
    });
    std::println!("{}", stats.summary("colony_2000_ants_step"));
    stats
        .check_budget(BUDGET_MS, true, "colony_2000_ants_step")
        .unwrap_or_else(|e| panic!("{e}"));
}
