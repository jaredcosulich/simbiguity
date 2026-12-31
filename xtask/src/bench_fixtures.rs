use crate::cpu_clock::CpuStopwatch;
use simbiguity_core::{Rng, Simulation};
use simbiguity_fluids::grid::{Boundaries, Boundary, Grid};
use simbiguity_fluids::poisson::{
    project_with_sources, project_with_sources_scalar, Preconditioner, PressureSystem,
    SparseLuPressureSolver,
};
use simbiguity_fluids::{Liquid, LiquidInput, LiquidParams, Tap};
use simbiguity_math::Vec3;
use simbiguity_physics::cloth::{Cloth, ClothMaterial};
use simbiguity_physics::gjk::{support_scalar, support_soa};
use simbiguity_physics::World;
use simbiguity_texture::stone::marble;
use simbiguity_texture::wood::{wood, wood_scalar, Species};

/// Benchmark fixture name for the deterministic native calibration workload
/// (`simbiguity_core::timing::reference_work_loop`).
pub const CALIBRATION_WORK_LOOP_NAME: &str = "calibration_work_loop";

#[derive(Debug, Clone, Default)]
pub struct BenchResult {
    pub name: String,
    pub median_us: f64,
    pub p95_us: f64,
    pub p99_us: Option<f64>,
}

pub fn run_all() -> Vec<BenchResult> {
    let names = vec![
        "hello circuit solve",
        "10-resistor ladder",
        "100-resistor ladder",
        "500-resistor ladder",
        "ladder_1000_dc",
        "mesh_32_transient_100_steps",
        "10x10 resistor grid",
        "CircuitView advance + encode (600 frames)",
        "Lu::decompose (n=10)",
        "Lu::decompose (n=50)",
        "Lu::decompose (n=200)",
        "ball_pit_1000_one_second",
        "wood_512_generation_time",
        "wood_512_scalar",
        "marble_512_generation_time",
        "poisson_64_cubed_simd",
        "poisson_64_cubed_scalar",
        "poisson_mic0_64",
        "poisson_mgpcg_64",
        "poisson_cg_mic0_10_cubed",
        "poisson_sparselu_10_cubed",
        "poisson_sparselu_solve_10_cubed",
        "pour_glass_one_second",
        "pour_glass_one_second_full",
        "advect_32_cubed_simd",
        "advect_32_cubed_scalar",
        "cloth_64x64_simd",
        "cloth_64x64_scalar",
        "gjk_support_simd",
        "gjk_support_scalar",
        CALIBRATION_WORK_LOOP_NAME,
        "smoothness_walk_path_frame",
    ];
    let mut results = Vec::new();
    for name in names
        .into_iter()
        .chain(crate::stencil_bench::STENCIL_BENCH_NAMES.iter().copied())
    {
        if let Some(res) = run_single(name) {
            results.push(res);
        }
    }
    results
}

pub fn run_single(name: &str) -> Option<BenchResult> {
    if let Some(res) = crate::circuit_bench::run_single(name) {
        return Some(res);
    }
    match name {
        "ball_pit_1000_one_second" => Some(bench(name, || {
            let mut world = World::new();
            world.setup_deterministic_ball_pit(1000);
            for _ in 0..60 {
                world.step(1.0 / 60.0).unwrap();
            }
        })),
        // Plan acceptance: wood_512_simd_speedup >= 1.6x vs scalar.
        "wood_512_generation_time" => Some(bench(name, || {
            let _ = wood(&Species::OAK, 1, 512);
        })),
        "wood_512_scalar" => Some(bench(name, || {
            let _ = wood_scalar(&Species::OAK, 1, 512);
        })),
        // Plan acceptance (advisory): marble_512_generation_time <= 150 ms native release.
        "marble_512_generation_time" => Some(bench(name, || {
            let _ = marble(1, 512);
        })),
        // Plan acceptance: poisson_64_cubed_simd_speedup >= 1.4x vs scalar.
        "poisson_64_cubed_simd" => Some(bench_poisson_64_cubed(name, true)),
        "poisson_64_cubed_scalar" => Some(bench_poisson_64_cubed(name, false)),
        // Plan acceptance (target): poisson_mgpcg_64_speedup >= 3x vs MIC(0).
        "poisson_mic0_64" => Some(bench_poisson_preconditioner_64(name, Preconditioner::Mic0)),
        "poisson_mgpcg_64" => Some(bench_poisson_preconditioner_64(
            name,
            Preconditioner::Multigrid,
        )),
        // Build-time comparison: preconditioned CG (MIC(0)) vs direct SparseLu
        // on the same 10^3 open-top 3D pressure Poisson system.
        "poisson_cg_mic0_10_cubed" => Some(bench_poisson_cg_10_cubed(name)),
        "poisson_sparselu_10_cubed" => Some(bench_poisson_sparselu_10_cubed(name, true)),
        "poisson_sparselu_solve_10_cubed" => Some(bench_poisson_sparselu_10_cubed(name, false)),
        // Pouring into a glass for one simulated second: narrow-band vs full FLIP.
        "pour_glass_one_second" => Some(bench_pour_glass_one_second(name, 3)),
        "pour_glass_one_second_full" => Some(bench_pour_glass_one_second(name, 0)),
        // Fluids semi-Lagrangian advection on 32^3 grid: SIMD vs scalar.
        "advect_32_cubed_simd" => Some(bench_advect_32_cubed(name, true)),
        "advect_32_cubed_scalar" => Some(bench_advect_32_cubed(name, false)),
        // Plan acceptance (advisory): cloth_64x64_simd_speedup >= 1.3x vs scalar.
        "cloth_64x64_simd" => Some(bench_cloth_64x64(name, true)),
        "cloth_64x64_scalar" => Some(bench_cloth_64x64(name, false)),
        // GJK support search over 256 hull points: SIMD vs scalar.
        "gjk_support_simd" => Some(bench_gjk_support(name, true)),
        "gjk_support_scalar" => Some(bench_gjk_support(name, false)),
        // Deterministic calibration workload timed on the same CPU thread so
        // frame-cost ratios (`max_cal_ratio`) hold across machines.
        CALIBRATION_WORK_LOOP_NAME => Some(bench(name, || {
            std::hint::black_box(simbiguity_core::timing::reference_work_loop(
                crate::walk_path::CALIBRATION_ITERS,
            ));
        })),
        // One frame of the Smoothness walk path (steps + encode, 1440p, TAA,
        // camera drifting). Its p95/median, p99/median, and calibration ratios
        // are enforced by `walk_path` tests and `xtask check-bench`.
        "smoothness_walk_path_frame" => bench_smoothness_walk_path_frame(name),
        other => crate::stencil_bench::run_single(other),
    }
}

pub(crate) fn summarize_walk_path_frame(
    name: &str,
    costs: &[f64],
    cal_us: f64,
) -> (BenchResult, Vec<String>) {
    let median_us = crate::walk_path::quantile(costs, 0.5);
    let p95_us = crate::walk_path::quantile(costs, 0.95);
    let p99_us = crate::walk_path::quantile(costs, 0.99);
    let r95 = crate::walk_path::p95_ratio(costs);
    let r99 = crate::walk_path::p99_ratio(costs);
    let cal_p95 = crate::walk_path::calibration_ratio(p95_us, cal_us);
    let cal_p99 = crate::walk_path::calibration_ratio(p99_us, cal_us);
    let mut warnings = Vec::new();
    if r95 > crate::walk_path::P95_RATIO_BUDGET {
        warnings.push(format!(
            "{name}: p95 / median = {r95:.2}, over the {} budget",
            crate::walk_path::P95_RATIO_BUDGET
        ));
    }
    if r99 > crate::walk_path::P99_RATIO_BUDGET {
        warnings.push(format!(
            "{name}: p99 / median = {r99:.2}, over the {} budget",
            crate::walk_path::P99_RATIO_BUDGET
        ));
    }
    if cal_p95 > crate::walk_path::P95_CALIBRATION_RATIO_BUDGET {
        warnings.push(format!(
            "{name}: p95 / calibration = {cal_p95:.2}, over the {} budget",
            crate::walk_path::P95_CALIBRATION_RATIO_BUDGET
        ));
    }
    if cal_p99 > crate::walk_path::P99_CALIBRATION_RATIO_BUDGET {
        warnings.push(format!(
            "{name}: p99 / calibration = {cal_p99:.2}, over the {} budget",
            crate::walk_path::P99_CALIBRATION_RATIO_BUDGET
        ));
    }
    let result = BenchResult {
        name: name.to_string(),
        median_us,
        p95_us,
        p99_us: Some(p99_us),
    };
    (result, warnings)
}

fn bench_smoothness_walk_path_frame(name: &str) -> Option<BenchResult> {
    crate::walk_path::frame_costs::<simbiguity_physics_view::smooth::Smooth>(3)
        .ok()
        .map(|costs| {
            let cal_us = crate::walk_path::calibration_cost_us();
            let (result, warnings) = summarize_walk_path_frame(name, &costs, cal_us);
            for line in warnings {
                eprintln!("{line}");
            }
            result
        })
}

fn bench_poisson_64_cubed(name: &str, use_simd: bool) -> BenchResult {
    let g = Grid::new(64, 64, 64, 1.0 / 64.0, Boundaries::closed()).unwrap();
    let system = PressureSystem::new(&g);
    let mut rng = Rng::new(0x51a0_6464);
    let u_init = [
        (0..g.face_dims(0).iter().product::<usize>())
            .map(|_| rng.next_f64() * 2.0 - 1.0)
            .collect::<Vec<_>>(),
        (0..g.face_dims(1).iter().product::<usize>())
            .map(|_| rng.next_f64() * 2.0 - 1.0)
            .collect::<Vec<_>>(),
        (0..g.face_dims(2).iter().product::<usize>())
            .map(|_| rng.next_f64() * 2.0 - 1.0)
            .collect::<Vec<_>>(),
    ];
    let mut u = u_init.clone();
    let mut phi = vec![0.0; g.cell_count()];
    bench_with_counts(name, 1, 5, || {
        for a in 0..3 {
            u[a].copy_from_slice(&u_init[a]);
        }
        phi.fill(0.0);
        let stats = if use_simd {
            project_with_sources(&g, &system, &mut u, &mut phi, &[], 1e-6, 100)
        } else {
            project_with_sources_scalar(&g, &system, &mut u, &mut phi, &[], 1e-6, 100)
        };
        std::hint::black_box(stats);
    })
}

fn bench_poisson_preconditioner_64(name: &str, preconditioner: Preconditioner) -> BenchResult {
    let mut b = Boundaries::closed();
    b.y[1] = Boundary::Open;
    let g = Grid::new(64, 64, 64, 1.0 / 64.0, b).unwrap();
    let system = PressureSystem::new_with(&g, preconditioner);
    let mut rng = Rng::new(0x6464_a9c6);
    let u_init = [
        (0..g.face_dims(0).iter().product::<usize>())
            .map(|_| rng.next_f64() * 0.2 - 0.1)
            .collect::<Vec<_>>(),
        (0..g.face_dims(1).iter().product::<usize>())
            .map(|f| {
                let [i, j, k] = g.face_ijk(1, f);
                let dx = i as f64 / 64.0 - 0.5;
                let dz = k as f64 / 64.0 - 0.5;
                let r2 = dx * dx + dz * dz;
                let plume = if r2 < 0.04 && j > 4 && j < 48 {
                    1.0 - r2 / 0.04
                } else {
                    0.0
                };
                plume + (rng.next_f64() * 0.2 - 0.1)
            })
            .collect::<Vec<_>>(),
        (0..g.face_dims(2).iter().product::<usize>())
            .map(|_| rng.next_f64() * 0.2 - 0.1)
            .collect::<Vec<_>>(),
    ];
    let mut u = u_init.clone();
    let mut phi = vec![0.0; g.cell_count()];
    bench_with_counts(name, 1, 5, || {
        for a in 0..3 {
            u[a].copy_from_slice(&u_init[a]);
        }
        phi.fill(0.0);
        let stats = project_with_sources(&g, &system, &mut u, &mut phi, &[], 1e-6, 400);
        std::hint::black_box(stats);
    })
}

fn open_top_plume_10_cubed() -> (Grid, [Vec<f64>; 3]) {
    let mut b = Boundaries::closed();
    b.y[1] = Boundary::Open;
    let g = Grid::new(10, 10, 10, 0.1, b).unwrap();
    let mut rng = Rng::new(0x1010_501e);
    let u_init = [
        (0..g.face_dims(0).iter().product::<usize>())
            .map(|_| rng.next_f64() * 0.2 - 0.1)
            .collect::<Vec<_>>(),
        (0..g.face_dims(1).iter().product::<usize>())
            .map(|f| {
                let [i, j, k] = g.face_ijk(1, f);
                let dx = i as f64 / 10.0 - 0.5;
                let dz = k as f64 / 10.0 - 0.5;
                let r2 = dx * dx + dz * dz;
                let plume = if r2 < 0.08 && j > 1 && j < 8 {
                    1.0 - r2 / 0.08
                } else {
                    0.0
                };
                plume + (rng.next_f64() * 0.2 - 0.1)
            })
            .collect::<Vec<_>>(),
        (0..g.face_dims(2).iter().product::<usize>())
            .map(|_| rng.next_f64() * 0.2 - 0.1)
            .collect::<Vec<_>>(),
    ];
    (g, u_init)
}

fn bench_poisson_cg_10_cubed(name: &str) -> BenchResult {
    let (g, u_init) = open_top_plume_10_cubed();
    let system = PressureSystem::new_with(&g, Preconditioner::Mic0);
    let mut u = u_init.clone();
    let mut phi = vec![0.0; g.cell_count()];
    bench_with_counts(name, 2, 15, || {
        for a in 0..3 {
            u[a].copy_from_slice(&u_init[a]);
        }
        phi.fill(0.0);
        let stats = project_with_sources(&g, &system, &mut u, &mut phi, &[], 1e-8, 400);
        std::hint::black_box(stats);
    })
}

fn bench_poisson_sparselu_10_cubed(name: &str, include_factor: bool) -> BenchResult {
    let (g, u_init) = open_top_plume_10_cubed();
    let system = PressureSystem::new_with(&g, Preconditioner::Mic0);
    let mut solver = SparseLuPressureSolver::new(&system).unwrap();
    let mut u = u_init.clone();
    let mut phi = vec![0.0; g.cell_count()];
    let (warmups, iters) = if include_factor { (1, 5) } else { (2, 15) };
    bench_with_counts(name, warmups, iters, || {
        for a in 0..3 {
            u[a].copy_from_slice(&u_init[a]);
        }
        phi.fill(0.0);
        let stats = if include_factor {
            solver
                .factor_and_project(&g, &system, &mut u, &mut phi, &[])
                .unwrap()
        } else {
            solver
                .solve_and_project(&g, &system, &mut u, &mut phi, &[])
                .unwrap()
        };
        std::hint::black_box(stats);
    })
}

fn bench_pour_glass_one_second(name: &str, narrow_band_cells: usize) -> BenchResult {
    bench_with_counts(name, 1, 3, || {
        let mut params = LiquidParams::water(64, 64, 1, 0.005, 1.0 / 120.0);
        params.pressure_tolerance = 1e-5;
        params.max_iterations = 200;
        params.narrow_band_cells = narrow_band_cells;
        params.preconditioner = Preconditioner::Multigrid;
        let mut liquid = Liquid::new(params).unwrap();
        // A glass sitting in the lower-left corner of the box.
        liquid.add_solid_box([0.0, 0.0, 0.0], [0.16, 0.015, 1.0]);
        liquid.add_solid_box([0.0, 0.0, 0.0], [0.015, 0.20, 1.0]);
        liquid.add_solid_box([0.145, 0.0, 0.0], [0.16, 0.20, 1.0]);
        liquid.fill_box([0.015, 0.015, 0.0], [0.145, 0.14, 1.0]);
        liquid.apply(LiquidInput::AddTap(Tap {
            centre: [0.08, 0.24, 0.0],
            radius: 0.008,
            velocity: [0.0, -0.5, 0.0],
            rate: 1.5e-5,
        }));
        for _ in 0..120 {
            liquid.advance();
        }
        std::hint::black_box(liquid.volume());
    })
}

fn bench_advect_32_cubed(name: &str, use_simd: bool) -> BenchResult {
    let g = Grid::new(32, 32, 32, 1.0 / 32.0, Boundaries::closed()).unwrap();
    let mut rng = Rng::new(0x51a0_3232);
    let u = [
        (0..g.face_dims(0).iter().product::<usize>())
            .map(|_| rng.next_f64() * 0.5 - 0.25)
            .collect::<Vec<_>>(),
        (0..g.face_dims(1).iter().product::<usize>())
            .map(|_| rng.next_f64() * 0.5 - 0.25)
            .collect::<Vec<_>>(),
        (0..g.face_dims(2).iter().product::<usize>())
            .map(|_| rng.next_f64() * 0.5 - 0.25)
            .collect::<Vec<_>>(),
    ];
    let q: Vec<f64> = (0..g.cell_count()).map(|_| rng.next_f64()).collect();
    bench_with_counts(name, 2, 7, || {
        let out = if use_simd {
            simbiguity_fluids::advect::advect(&g, &u, &q, 1.0 / 60.0)
        } else {
            simbiguity_fluids::advect::advect_scalar(&g, &u, &q, 1.0 / 60.0)
        };
        std::hint::black_box(out);
    })
}

fn bench_cloth_64x64(name: &str, use_simd: bool) -> BenchResult {
    let mut base = Cloth::grid(
        Vec3::new(0.0, 2.0, 0.0),
        Vec3::new(2.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 2.0),
        64,
        64,
        1.0,
        ClothMaterial::default(),
    )
    .unwrap();
    base.pin(0).unwrap();
    base.pin(64).unwrap();
    let gravity = Vec3::new(0.0, -9.81, 0.0);
    bench_with_counts(name, 1, 3, || {
        let mut c = base.clone();
        for _ in 0..60 {
            if use_simd {
                c.step(1.0 / 60.0, gravity).unwrap();
            } else {
                c.step_scalar(1.0 / 60.0, gravity).unwrap();
            }
        }
        std::hint::black_box(c.positions[0]);
    })
}

fn bench_gjk_support(name: &str, use_simd: bool) -> BenchResult {
    let mut rng = Rng::new(0x51a0_614c);
    let points: Vec<Vec3> = (0..256)
        .map(|_| {
            Vec3::new(
                rng.next_f64() * 2.0 - 1.0,
                rng.next_f64() * 2.0 - 1.0,
                rng.next_f64() * 2.0 - 1.0,
            )
        })
        .collect();
    let xs: Vec<f64> = points.iter().map(|p| p.x).collect();
    let ys: Vec<f64> = points.iter().map(|p| p.y).collect();
    let zs: Vec<f64> = points.iter().map(|p| p.z).collect();
    let dirs: Vec<Vec3> = (0..2000)
        .map(|_| {
            Vec3::new(
                rng.next_f64() * 2.0 - 1.0,
                rng.next_f64() * 2.0 - 1.0,
                rng.next_f64() * 2.0 - 1.0,
            )
        })
        .collect();
    bench(name, || {
        let mut acc = 0.0;
        for &d in &dirs {
            if use_simd {
                let idx = support_soa(&xs, &ys, &zs, d);
                acc += xs[idx];
            } else {
                let p = support_scalar(&points, d);
                acc += p.x;
            }
        }
        std::hint::black_box(acc);
    })
}

/// `(speedup_label, simd_fixture, scalar_fixture)` pairs for every SIMD kernel
/// benchmarked against its scalar twin.
pub const SIMD_SPEEDUP_PAIRS: &[(&str, &str, &str)] = &[
    (
        "wood_512_simd_speedup",
        "wood_512_generation_time",
        "wood_512_scalar",
    ),
    (
        "poisson_64_cubed_simd_speedup",
        "poisson_64_cubed_simd",
        "poisson_64_cubed_scalar",
    ),
    (
        "poisson_mgpcg_64_speedup",
        "poisson_mgpcg_64",
        "poisson_mic0_64",
    ),
    (
        "poisson_cg_vs_sparselu_speedup",
        "poisson_cg_mic0_10_cubed",
        "poisson_sparselu_10_cubed",
    ),
    (
        "advect_32_cubed_simd_speedup",
        "advect_32_cubed_simd",
        "advect_32_cubed_scalar",
    ),
    (
        "cloth_64x64_simd_speedup",
        "cloth_64x64_simd",
        "cloth_64x64_scalar",
    ),
    (
        "gjk_support_simd_speedup",
        "gjk_support_simd",
        "gjk_support_scalar",
    ),
    (
        "morphogenesis_256_simd_speedup",
        "morphogenesis_256_simd",
        "morphogenesis_256_scalar",
    ),
    (
        "wildfire_512_simd_speedup",
        "wildfire_512_simd",
        "wildfire_512_scalar",
    ),
    ("lava_256_simd_speedup", "lava_256_simd", "lava_256_scalar"),
    (
        "glaciers_256_simd_speedup",
        "glaciers_256_simd",
        "glaciers_256_scalar",
    ),
    (
        "avalanche_128_simd_speedup",
        "avalanche_128_simd",
        "avalanche_128_scalar",
    ),
    ("surf_128_simd_speedup", "surf_128_simd", "surf_128_scalar"),
    ("ice_256_simd_speedup", "ice_256_simd", "ice_256_scalar"),
    (
        "hurricanes_256_simd_speedup",
        "hurricanes_256_simd",
        "hurricanes_256_scalar",
    ),
    (
        "aeolian_256_simd_speedup",
        "aeolian_256_simd",
        "aeolian_256_scalar",
    ),
    ("life_256_simd_speedup", "life_256_simd", "life_256_scalar"),
];

/// Computes `(name, speedup_ratio)` for every SIMD-vs-scalar kernel pair.
/// Ratio budgets hold across machines.
pub fn simd_speedup_summary(results: &[BenchResult]) -> Vec<(&'static str, f64)> {
    let find = |k: &str| results.iter().find(|r| r.name == k).map(|r| r.median_us);
    SIMD_SPEEDUP_PAIRS
        .iter()
        .filter_map(|&(label, simd_k, scalar_k)| {
            let simd = find(simd_k)?;
            let scalar = find(scalar_k)?;
            (simd > 0.0).then_some((label, scalar / simd))
        })
        .collect()
}

pub(crate) fn bench(name: &str, f: impl FnMut()) -> BenchResult {
    let iters = if name.contains("600 frames") {
        10
    } else if name.contains("wood_512") {
        7
    } else {
        15
    };
    let warmups = if name.contains("wood_512") { 1 } else { 3 };
    bench_with_counts(name, warmups, iters, f)
}

pub(crate) fn bench_with_counts(
    name: &str,
    warmups: usize,
    iters: usize,
    mut f: impl FnMut(),
) -> BenchResult {
    bench_with_setup(name, warmups, iters, || (), |()| f())
}

pub(crate) fn bench_with_setup<T>(
    name: &str,
    warmups: usize,
    iters: usize,
    mut setup: impl FnMut() -> T,
    mut f: impl FnMut(&mut T),
) -> BenchResult {
    crate::cpu_clock::prefer_performance_cores();
    for _ in 0..warmups {
        let mut state = setup();
        f(&mut state);
    }
    let mut times = Vec::new();

    // Timed on this thread's CPU clock, not the wall clock, so a machine busy
    // with other work (the full test suite running beside this check) does
    // not inflate the numbers the budgets are compared against. Setup and
    // teardown happen outside the stopwatch so cloning large grids does not
    // dilute kernel ratios.
    for _ in 0..iters {
        let mut state = setup();
        let start = CpuStopwatch::start();
        f(&mut state);
        times.push(start.elapsed_us());
        drop(state);
    }
    let (median_us, p95_us) = compute_stats(times);
    BenchResult {
        name: name.to_string(),
        median_us,
        p95_us,
        p99_us: None,
    }
}

pub fn compute_stats(mut times: Vec<f64>) -> (f64, f64) {
    if times.is_empty() {
        return (0.0, 0.0);
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = times[times.len() / 2];
    let p95 = times[(times.len() as f64 * 0.95) as usize];
    (median, p95)
}

pub fn to_json(results: &[BenchResult]) -> String {
    let mut out = String::new();
    out.push_str("[\n");
    for (i, r) in results.iter().enumerate() {
        let p99_part = match r.p99_us {
            Some(p99) => format!(", \"p99Us\": {}", p99),
            None => String::new(),
        };
        out.push_str(&format!(
            "  {{ \"name\": \"{}\", \"medianUs\": {}, \"p95Us\": {}{} }}{}\n",
            r.name,
            r.median_us,
            r.p95_us,
            p99_part,
            if i + 1 < results.len() { "," } else { "" }
        ));
    }
    out.push_str("]\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Test json shapes
    #[test]
    fn to_json_shape() {
        let results = vec![
            BenchResult {
                name: "A".to_string(),
                median_us: 10.0,
                p95_us: 20.0,
                ..Default::default()
            },
            BenchResult {
                name: "B".to_string(),
                median_us: 100.0,
                p95_us: 200.0,
                ..Default::default()
            },
        ];
        let json = to_json(&results);
        assert!(json.contains(r#"  { "name": "A", "medianUs": 10, "p95Us": 20 },"#));
        assert!(json.contains(r#"  { "name": "B", "medianUs": 100, "p95Us": 200 }"#));
        assert!(json.starts_with("[\n"));
        assert!(json.ends_with("]\n"));
    }

    /// Verifies `to_json` includes `"p99Us"` only when `BenchResult::p99_us` is
    /// populated so existing rows keep their compact JSON schema.
    #[test]
    fn to_json_emits_optional_p99_only_when_present() {
        let results = vec![
            BenchResult {
                name: "with_p99".to_string(),
                median_us: 80.0,
                p95_us: 88.0,
                p99_us: Some(92.0),
            },
            BenchResult {
                name: "without_p99".to_string(),
                median_us: 50.0,
                p95_us: 55.0,
                p99_us: None,
            },
        ];
        let json = to_json(&results);
        assert!(
            json.contains(r#"  { "name": "with_p99", "medianUs": 80, "p95Us": 88, "p99Us": 92 },"#),
            "{json}"
        );
        assert!(
            json.contains(r#"  { "name": "without_p99", "medianUs": 50, "p95Us": 55 }"#),
            "{json}"
        );
    }

    /// Verifies `summarize_walk_path_frame` computes median, p95, and p99
    /// quantiles and emits warnings only for exceeded tail or calibration
    /// ratios.
    #[test]
    fn summarize_walk_path_frame_computes_quantiles_and_budget_warnings() {
        let steady = vec![100.0; 100];
        let (res, warnings) =
            summarize_walk_path_frame("smoothness_walk_path_frame", &steady, 200.0);
        assert_eq!(res.name, "smoothness_walk_path_frame");
        assert_eq!(res.median_us, 100.0);
        assert_eq!(res.p95_us, 100.0);
        assert_eq!(res.p99_us, Some(100.0));
        assert!(warnings.is_empty(), "{warnings:?}");

        let mut spiky = vec![100.0; 94];
        spiky.extend([160.0; 4]);
        spiky.extend([250.0; 2]);
        let (res2, warnings2) =
            summarize_walk_path_frame("smoothness_walk_path_frame", &spiky, 30.0);
        assert_eq!(res2.median_us, 100.0);
        assert_eq!(res2.p95_us, 160.0);
        assert_eq!(res2.p99_us, Some(250.0));
        assert_eq!(warnings2.len(), 4, "{warnings2:?}");
        assert!(warnings2.iter().any(|w| w.contains("p95 / median")));
        assert!(warnings2.iter().any(|w| w.contains("p99 / median")));
        assert!(warnings2.iter().any(|w| w.contains("p95 / calibration")));
        assert!(warnings2.iter().any(|w| w.contains("p99 / calibration")));
    }

    /// For the timings 1 to 100, `compute_stats` reports a median of 51 and a
    /// 95th percentile of 96, and an empty list gives (0, 0) instead of
    /// dividing by zero.
    #[test]
    fn stats_calculations() {
        let times: Vec<f64> = (1..=100).map(|x| x as f64).collect();
        let (median, p95) = compute_stats(times);
        assert_eq!(median, 51.0);
        assert_eq!(p95, 96.0);

        assert_eq!(compute_stats(vec![]), (0.0, 0.0));
    }

    /// `run_single` runs a named benchmark fixture when it exists (`Lu::decompose
    /// (n=10)`) and returns `None` for an unknown fixture name.
    #[test]
    fn run_single_runs_fixture_if_exists() {
        let res = super::run_single("Lu::decompose (n=10)");
        assert!(res.is_some());
        assert_eq!(res.unwrap().name, "Lu::decompose (n=10)");

        let none = super::run_single("nonexistent");
        assert!(none.is_none());
    }

    /// `simd_speedup_summary` computes `scalar / simd` speedup ratios for every
    /// present SIMD/scalar benchmark pair and skips incomplete or zero-time rows.
    #[test]
    fn simd_speedup_summary_computes_scalar_over_simd_ratios() {
        let results = vec![
            BenchResult {
                name: "wood_512_generation_time".to_string(),
                median_us: 100.0,
                p95_us: 110.0,
                ..Default::default()
            },
            BenchResult {
                name: "wood_512_scalar".to_string(),
                median_us: 200.0,
                p95_us: 220.0,
                ..Default::default()
            },
            BenchResult {
                name: "poisson_64_cubed_simd".to_string(),
                median_us: 0.0,
                p95_us: 0.0,
                ..Default::default()
            },
            BenchResult {
                name: "poisson_64_cubed_scalar".to_string(),
                median_us: 500.0,
                p95_us: 510.0,
                ..Default::default()
            },
        ];
        assert_eq!(
            simd_speedup_summary(&results),
            vec![("wood_512_simd_speedup", 2.0)]
        );
    }

    /// GJK support benchmark fixture runs both SIMD and scalar paths and
    /// produces finite, ordered timing statistics.
    #[test]
    fn bench_gjk_support_runs_simd_and_scalar() {
        for (name, use_simd) in [("gjk_support_simd", true), ("gjk_support_scalar", false)] {
            let res = bench_gjk_support(name, use_simd);
            assert_eq!(res.name, name);
            assert!(res.median_us.is_finite() && res.median_us >= 0.0);
            assert!(res.p95_us.is_finite() && res.p95_us >= res.median_us);
        }
    }

    /// Semi-Lagrangian 32^3 advection benchmark fixture runs cleanly and
    /// records finite, ordered timing statistics.
    #[test]
    fn bench_advect_32_cubed_runs_cleanly() {
        let res = bench_advect_32_cubed("advect_32_cubed_simd", true);
        assert_eq!(res.name, "advect_32_cubed_simd");
        assert!(res.median_us.is_finite() && res.median_us >= 0.0);
        assert!(res.p95_us.is_finite() && res.p95_us >= res.median_us);
    }

    /// 64x64 cloth benchmark fixture steps cleanly and records finite,
    /// ordered timing statistics.
    #[test]
    #[ignore = "xtask_perf"]
    fn bench_cloth_64x64_runs_cleanly() {
        let _heavy = crate::test_support::shared_heavy_cpu();
        let res = bench_cloth_64x64("cloth_64x64_simd", true);
        assert_eq!(res.name, "cloth_64x64_simd");
        assert!(res.median_us.is_finite() && res.median_us >= 0.0);
        assert!(res.p95_us.is_finite() && res.p95_us >= res.median_us);
    }

    /// 64^3 Poisson projection benchmark fixture runs cleanly and records
    /// finite, ordered timing statistics.
    #[test]
    #[ignore = "xtask_perf"]
    fn bench_poisson_64_cubed_runs_cleanly() {
        let _heavy = crate::test_support::shared_heavy_cpu();
        let res = bench_poisson_64_cubed("poisson_64_cubed_simd", true);
        assert_eq!(res.name, "poisson_64_cubed_simd");
        assert!(res.median_us.is_finite() && res.median_us >= 0.0);
        assert!(res.p95_us.is_finite() && res.p95_us >= res.median_us);
    }

    /// 64^3 Poisson multigrid preconditioner benchmark fixture runs cleanly
    /// and records finite, ordered timing statistics.
    #[test]
    #[ignore = "xtask_perf"]
    fn bench_poisson_preconditioner_64_runs_cleanly() {
        let _heavy = crate::test_support::shared_heavy_cpu();
        let res = bench_poisson_preconditioner_64("poisson_mgpcg_64", Preconditioner::Multigrid);
        assert_eq!(res.name, "poisson_mgpcg_64");
        assert!(res.median_us.is_finite() && res.median_us >= 0.0);
        assert!(res.p95_us.is_finite() && res.p95_us >= res.median_us);
    }

    /// Narrow-band glass-pouring liquid benchmark fixture runs cleanly and
    /// records finite, ordered timing statistics.
    #[test]
    #[ignore = "xtask_perf"]
    fn bench_pour_glass_one_second_runs_cleanly() {
        let _heavy = crate::test_support::shared_heavy_cpu();
        let res = bench_pour_glass_one_second("pour_glass_one_second", 3);
        assert_eq!(res.name, "pour_glass_one_second");
        assert!(res.median_us.is_finite() && res.median_us >= 0.0);
        assert!(res.p95_us.is_finite() && res.p95_us >= res.median_us);
    }

    /// 10^3 open-top CG and SparseLu pressure-solve benchmark fixtures dispatch
    /// cleanly via `run_single` and produce a valid `poisson_cg_vs_sparselu_speedup`
    /// ratio in `simd_speedup_summary`.
    #[test]
    fn bench_poisson_cg_and_sparselu_10_cubed_run_cleanly() {
        let cg = super::run_single("poisson_cg_mic0_10_cubed").expect("cg fixture exists");
        let lu =
            super::run_single("poisson_sparselu_10_cubed").expect("sparselu factor fixture exists");
        let lu_solve = super::run_single("poisson_sparselu_solve_10_cubed")
            .expect("sparselu solve fixture exists");
        for (res, expected) in [
            (&cg, "poisson_cg_mic0_10_cubed"),
            (&lu, "poisson_sparselu_10_cubed"),
            (&lu_solve, "poisson_sparselu_solve_10_cubed"),
        ] {
            assert_eq!(res.name, expected);
            assert!(res.median_us.is_finite() && res.median_us > 0.0);
            assert!(res.p95_us.is_finite() && res.p95_us >= res.median_us);
        }
        let summary = simd_speedup_summary(&[cg, lu, lu_solve]);
        assert!(
            summary
                .iter()
                .any(|&(k, ratio)| k == "poisson_cg_vs_sparselu_speedup"
                    && ratio.is_finite()
                    && ratio > 0.0),
            "expected poisson_cg_vs_sparselu_speedup in {summary:?}"
        );
    }
}
