//! Parallel determinism, golden hash parity, serial-executor overhead ratio,
//! and native 4-thread speedup tests for `simbiguity-fluids`.

use std::sync::Arc;
use std::time::Instant;

use simbiguity_core::parallel::{Executor, Serial, ThreadPool};
use simbiguity_core::timing::{check_ratio_budget, measure_interleaved_ratio};
use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_fluids::advect::{
    advect_faces_into, advect_faces_into_on, advect_pair_into, advect_pair_into_on,
};
use simbiguity_fluids::{
    project_on, project_with_preconditioner, project_with_preconditioner_on, Boundaries, Boundary,
    Emitter, Fluid, FluidInput, FluidParams, Grid, MultigridHierarchy, Preconditioner,
    PressureSystem,
};

fn fingerprint_fluid(fluid: &Fluid) -> u64 {
    let st = fluid.fields();
    let mut fp = Fingerprint::new();
    fp.f64(st.time)
        .u64(st.steps)
        .f64s(&st.u[0])
        .f64s(&st.u[1])
        .f64s(&st.u[2])
        .f64s(&st.smoke)
        .f64s(&st.temperature)
        .f64s(&st.pressure);
    fp.finish()
}

fn build_stirred_room(nx: usize) -> Fluid {
    let ny = nx;
    let nz = nx;
    let h = 1.0 / nx as f64;
    let mut params = FluidParams::air(nx, ny, nz, h, 0.02);
    params.boundaries = Boundaries::closed();
    params.boundaries.y[1] = Boundary::Open;
    params.vorticity = 1.8;
    params.pressure_tolerance = 1e-6;
    params.max_iterations = 80;
    params.preconditioner = Preconditioner::Multigrid;
    let mut fluid = Fluid::new(params).expect("valid room params");
    fluid.apply(FluidInput::AddEmitter(Emitter {
        centre: [0.5, 0.15, 0.5],
        radius: 0.12,
        smoke_rate: 4.0,
        temperature: 340.0,
        velocity: [0.1, 0.5, -0.05],
        jitter: 0.05,
    }));
    fluid
}

/// Required acceptance test (`fluids_room_hash_identical_serial_vs_pool`):
/// stepping the stirred 3D room at `nx = 24` and `nx = 64` for 100 steps with
/// `Serial` and `ThreadPool`s of 1, 2, 3, 4, and 8 threads yields bit-identical
/// 64-bit state hashes (0 differing bits).
#[test]
fn fluids_room_hash_identical_serial_vs_pool() {
    // Under `cargo llvm-cov` (`cfg(coverage)`), 600 instrumented steps of 64³
    // exceed 30+ minutes due to per-cell counter contention across threads;
    // keep both below-threshold (24³) and above-threshold (32³ > 28_000)
    // bit-identical sweeps so coverage hits every parallel path cleanly.
    #[cfg(not(coverage))]
    let cases: &[(usize, usize)] = &[(24, 100), (64, 100)];
    #[cfg(coverage)]
    let cases: &[(usize, usize)] = &[(24, 4), (32, 4)];

    #[cfg(not(coverage))]
    let thread_counts: &[usize] = &[1, 2, 3, 4, 8];
    #[cfg(coverage)]
    let thread_counts: &[usize] = &[1, 2, 4];

    for &(nx, steps) in cases {
        let mut serial_fluid = build_stirred_room(nx);
        assert_eq!(serial_fluid.threads(), 1);
        for _ in 0..steps {
            serial_fluid.advance();
        }
        let baseline = fingerprint_fluid(&serial_fluid);

        for &threads in thread_counts {
            let mut fluid = build_stirred_room(nx);
            let pool = Arc::new(ThreadPool::with_min_work(threads, 0));
            fluid.set_executor(pool as Arc<dyn Executor>);
            assert_eq!(fluid.threads(), threads);
            for _ in 0..steps {
                fluid.advance();
            }
            let hash = fingerprint_fluid(&fluid);
            assert_eq!(
                hash, baseline,
                "nx={nx}, steps={steps}, threads={threads}: hash {hash:#018x} != serial {baseline:#018x}"
            );
            fluid.clear_executor();
            assert_eq!(fluid.threads(), 1);
        }
    }
}

/// Required acceptance test (`fluids_room_hash_unchanged_from_golden`):
/// verifies the committed golden fingerprint in `crates/simbiguity-fluids-wasm/determinism.toml`
/// (`10410605048409439277`) is unchanged under both `Serial` and a 4-thread `ThreadPool`.
#[test]
fn fluids_room_hash_unchanged_from_golden() {
    let build_golden = || {
        let mut params = FluidParams::air(8, 8, 1, 0.05, 0.02);
        params.seed = 1;
        params.vorticity = 1.5;
        params.pressure_tolerance = 1e-6;
        params.max_iterations = 64;
        let mut fluid = Fluid::new(params).expect("valid golden params");
        fluid.apply(FluidInput::AddEmitter(Emitter {
            centre: [0.2, 0.08, 0.025],
            radius: 0.05,
            smoke_rate: 4.0,
            temperature: 260.0,
            velocity: [0.0, 0.35, 0.0],
            jitter: 0.05,
        }));
        fluid
    };

    const GOLDEN: u64 = 10_410_605_048_409_439_277;

    let mut serial = build_golden();
    for _ in 0..8 {
        serial.step(Seconds(0.02));
    }
    assert_eq!(fingerprint_fluid(&serial), GOLDEN);

    let mut pooled = build_golden();
    let pool = Arc::new(ThreadPool::with_min_work(4, 0));
    pooled.set_executor(pool as Arc<dyn Executor>);
    for _ in 0..8 {
        pooled.step(Seconds(0.02));
    }
    assert_eq!(fingerprint_fluid(&pooled), GOLDEN);
}

/// Target acceptance test (`serial_executor_overhead_ratio <= 1.03 +/- 0.02`):
/// measures the interleaved wall-clock ratio of `project_on(&Serial, ...)`
/// versus direct `project_with_preconditioner` on a 32³ grid to guard against
/// single-thread dispatch overhead regressions.
#[test]
#[ignore = "same_run_ratio"]
fn serial_executor_overhead_ratio() {
    let mut b = Boundaries::closed();
    b.y[1] = Boundary::Open;
    let grid = Grid::new(32, 32, 32, 1.0 / 32.0, b).expect("32^3 grid");
    let sys = PressureSystem::new_with(&grid, Preconditioner::Multigrid);
    let u_init: [Vec<f64>; 3] = [
        vec![0.1; grid.face_dims(0).iter().product()],
        vec![0.25; grid.face_dims(1).iter().product()],
        vec![-0.05; grid.face_dims(2).iter().product()],
    ];
    let mut u_subj = u_init.clone();
    let mut u_ref = u_init.clone();
    let mut phi_subj = vec![0.0; grid.cell_count()];
    let mut phi_ref = vec![0.0; grid.cell_count()];

    let m = measure_interleaved_ratio(
        9,
        || {
            for a in 0..3 {
                u_subj[a].copy_from_slice(&u_init[a]);
            }
            phi_subj.fill(0.0);
            let _ = project_on(&Serial, &grid, &sys, &mut u_subj, &mut phi_subj, 1e-6, 40);
        },
        || {
            for a in 0..3 {
                u_ref[a].copy_from_slice(&u_init[a]);
            }
            phi_ref.fill(0.0);
            let _ = project_with_preconditioner(
                &grid,
                &sys,
                &mut u_ref,
                &mut phi_ref,
                &[],
                Preconditioner::Multigrid,
                1e-6,
                40,
            );
        },
    );

    assert_eq!(
        phi_subj.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        phi_ref.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
    );
    let enforce = std::env::var_os("LLVM_PROFILE_FILE").is_none();
    let expected_ratio = 1.03;
    let tolerance = 0.02;
    check_ratio_budget(
        &m,
        expected_ratio + tolerance,
        enforce,
        "serial_executor_overhead_ratio",
    )
    .unwrap_or_else(|e| panic!("{e}"));
}

/// Directly verifies every public `_on` kernel (`advect_pair_into_on`,
/// `advect_faces_into_on`, `MultigridHierarchy::v_cycle_on`,
/// `PressureSystem::apply_on`, `project_with_preconditioner_on`) produces
/// bit-identical `f64::to_bits` output under a 4-thread pool versus serial.
#[test]
fn parallel_kernels_match_serial_directly() {
    let mut b = Boundaries::closed();
    b.y[1] = Boundary::Open;
    let grid = Grid::new(16, 16, 16, 1.0 / 16.0, b).expect("16^3 grid");
    let cells = grid.cell_count();
    let pool = ThreadPool::with_min_work(4, 0);

    let u: [Vec<f64>; 3] = [
        (0..grid.face_dims(0).iter().product::<usize>())
            .map(|i| ((i % 17) as f64 - 8.0) * 0.03)
            .collect(),
        (0..grid.face_dims(1).iter().product::<usize>())
            .map(|i| ((i % 13) as f64 - 6.0) * 0.04)
            .collect(),
        (0..grid.face_dims(2).iter().product::<usize>())
            .map(|i| ((i % 11) as f64 - 5.0) * 0.02)
            .collect(),
    ];
    let q0: Vec<f64> = (0..cells).map(|c| (c % 29) as f64 * 0.05).collect();
    let q1: Vec<f64> = (0..cells).map(|c| 293.0 + (c % 19) as f64).collect();

    // 1. advect_pair_into_on vs advect_pair_into
    let (mut s0, mut s1) = (vec![0.0; cells], vec![0.0; cells]);
    let (mut p0, mut p1) = (vec![0.0; cells], vec![0.0; cells]);
    advect_pair_into(&grid, &u, [&q0, &q1], 0.02, &mut s0, &mut s1);
    advect_pair_into_on(&pool, &grid, &u, [&q0, &q1], 0.02, &mut p0, &mut p1);
    assert_eq!(
        s0.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        p0.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
    );
    assert_eq!(
        s1.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        p1.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
    );

    // 2. advect_faces_into_on vs advect_faces_into
    for a in 0..3 {
        let flen = u[a].len();
        let mut fs = vec![0.0; flen];
        let mut fp = vec![0.0; flen];
        advect_faces_into(&grid, &u, a, 0.02, &mut fs);
        advect_faces_into_on(&pool, &grid, &u, a, 0.02, &mut fp);
        assert_eq!(
            fs.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            fp.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        );
    }

    // 3. PressureSystem::apply_on vs apply
    let sys = PressureSystem::new_with(&grid, Preconditioner::Multigrid);
    let mut ax_s = vec![0.0; cells];
    let mut ax_p = vec![0.0; cells];
    sys.apply(&q0, &mut ax_s);
    sys.apply_on(&pool, &q0, &mut ax_p);
    assert_eq!(
        ax_s.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        ax_p.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
    );

    // 4. MultigridHierarchy::v_cycle_on vs v_cycle
    let diag: Vec<f64> = (0..cells)
        .map(|c| if grid.solids()[c] { 0.0 } else { 6.0 })
        .collect();
    let plus = [vec![-1.0; cells], vec![-1.0; cells], vec![-1.0; cells]];
    let mg = MultigridHierarchy::build(&grid, &diag, &plus, None);
    let mut sc_s = mg.new_scratch();
    let mut sc_p = mg.new_scratch();
    let mut v_s = vec![0.0; cells];
    let mut v_p = vec![0.0; cells];
    mg.v_cycle(&q0, &mut v_s, &mut sc_s);
    mg.v_cycle_on(&pool, &q0, &mut v_p, &mut sc_p);
    assert_eq!(
        v_s.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        v_p.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
    );

    // 5. project_with_preconditioner_on vs project_with_preconditioner
    let mut u_s = u.clone();
    let mut u_p = u;
    let mut phi_s = vec![0.0; cells];
    let mut phi_p = vec![0.0; cells];
    let st_s = project_with_preconditioner(
        &grid,
        &sys,
        &mut u_s,
        &mut phi_s,
        &[],
        Preconditioner::Multigrid,
        1e-6,
        40,
    );
    let st_p = project_with_preconditioner_on(
        &pool,
        &grid,
        &sys,
        &mut u_p,
        &mut phi_p,
        &[],
        Preconditioner::Multigrid,
        1e-6,
        40,
    );
    assert_eq!(st_s.iterations, st_p.iterations);
    assert_eq!(
        phi_s.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        phi_p.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
    );
}

/// Target acceptance test (`fluids_room_64_pool4_speedup_native >= 2.5 +/- 0.3`):
/// measures native single-thread vs 4-thread `ThreadPool` speedup on the 64³
/// stirred room (`#[ignore = "realtime_budget"]`).
#[test]
#[ignore = "realtime_budget"]
fn fluids_room_64_pool4_speedup_native() {
    let mut serial = build_stirred_room(64);
    let mut pool4 = build_stirred_room(64);
    pool4.set_executor(Arc::new(ThreadPool::new(4)) as Arc<dyn Executor>);

    // Warm up 2 steps so solver caches and worker threads are hot.
    for _ in 0..2 {
        serial.advance();
        pool4.advance();
    }

    let steps = 12usize;
    let t_serial = Instant::now();
    for _ in 0..steps {
        serial.advance();
    }
    let serial_ms = t_serial.elapsed().as_secs_f64() * 1000.0;

    let t_pool = Instant::now();
    for _ in 0..steps {
        pool4.advance();
    }
    let pool_ms = t_pool.elapsed().as_secs_f64() * 1000.0;

    assert_eq!(fingerprint_fluid(&serial), fingerprint_fluid(&pool4));
    let speedup = serial_ms / pool_ms.max(1e-6);
    let expected_speedup = 2.5;
    let tolerance = 0.3;
    assert!(
        speedup >= expected_speedup - tolerance,
        "64^3 4-thread speedup {speedup:.2}x < {:.2}x (serial {serial_ms:.1} ms vs pool4 {pool_ms:.1} ms)",
        expected_speedup - tolerance
    );
}
