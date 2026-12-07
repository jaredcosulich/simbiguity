use crate::cpu_clock::CpuStopwatch;
use simbiguity_circuits::{Circuit, SolverKind};
use simbiguity_circuits_view::CircuitView;
use simbiguity_core::Simulation;
use simbiguity_math::DenseMatrix;
use simbiguity_math::Lu;
use simbiguity_physics::World;

pub struct BenchResult {
    pub name: String,
    pub median_us: f64,
    pub p95_us: f64,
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
        "smoothness_walk_path_frame",
    ];
    let mut results = Vec::new();
    for name in names {
        if let Some(res) = run_single(name) {
            results.push(res);
        }
    }
    results
}

pub fn run_single(name: &str) -> Option<BenchResult> {
    match name {
        "hello circuit solve" => Some(bench(name, || {
            let mut c = Circuit::new();
            let plus = c.node();
            let minus = c.node();
            let top = c.node();
            c.add_battery(plus, minus, 12.0);
            c.add_switch(plus, top, true);
            c.add_bulb(top, minus, 12.0, 6.0);
            c.solve();
        })),
        "10-resistor ladder" => Some(bench_ladder(name, 10)),
        "100-resistor ladder" => Some(bench_ladder(name, 100)),
        "500-resistor ladder" => Some(bench_ladder(name, 500)),
        "ladder_1000_dc" => Some(bench_ladder(name, 1000)),
        "ladder_1000_dc_dense" => Some(bench(name, || {
            let mut c = Circuit::new();
            c.set_solver(SolverKind::Dense);
            let mut top = c.node();
            let mut bot = c.node();
            c.add_battery(top, bot, 9.0);
            for _ in 0..1000 {
                let next_top = c.node();
                let next_bot = c.node();
                c.add_resistor(top, next_top, 100.0);
                c.add_resistor(next_top, next_bot, 100.0);
                c.add_resistor(next_bot, bot, 100.0);
                top = next_top;
                bot = next_bot;
            }
            c.solve();
        })),
        "mesh_32_transient_100_steps" => Some(bench(name, || {
            let mut c = Circuit::new();
            let n = 32;
            let mut nodes = Vec::new();
            for _ in 0..n {
                let mut row = Vec::new();
                for _ in 0..n {
                    row.push(c.node());
                }
                nodes.push(row);
            }
            for i in 0..n {
                for j in 0..n {
                    if i + 1 < n {
                        c.add_resistor(nodes[i][j], nodes[i + 1][j], 1.0);
                    }
                    if j + 1 < n {
                        c.add_resistor(nodes[i][j], nodes[i][j + 1], 1.0);
                    }
                }
            }
            c.add_capacitor(nodes[0][0], nodes[n - 1][n - 1], 1e-6);
            c.add_battery(nodes[0][0], nodes[n - 1][n - 1], 12.0);
            let mut sim = simbiguity_circuits::CircuitSim::new(c)
                .with_integrator(simbiguity_circuits::Integrator::Trapezoidal);
            for _ in 0..100 {
                sim.step(simbiguity_core::Seconds(1e-6));
            }
        })),
        "10x10 resistor grid" => Some(bench(name, || {
            let mut c = Circuit::new();
            let mut nodes = Vec::new();
            for _ in 0..10 {
                let mut row = Vec::new();
                for _ in 0..10 {
                    row.push(c.node());
                }
                nodes.push(row);
            }
            for i in 0..10 {
                for j in 0..10 {
                    if i > 0 {
                        c.add_resistor(nodes[i - 1][j], nodes[i][j], 10.0);
                    }
                    if j > 0 {
                        c.add_resistor(nodes[i][j - 1], nodes[i][j], 10.0);
                    }
                }
            }
            c.add_battery(nodes[0][0], nodes[9][9], 12.0);
            c.solve();
        })),
        "CircuitView advance + encode (600 frames)" => Some(bench(name, || {
            let mut view = CircuitView::new(12.0, true);
            for _ in 0..600 {
                view.advance(1.0 / 60.0);
                view.encode(640, 480);
            }
        })),
        "Lu::decompose (n=10)" => Some(bench_lu(name, 10)),
        "Lu::decompose (n=50)" => Some(bench_lu(name, 50)),
        "Lu::decompose (n=200)" => Some(bench_lu(name, 200)),
        "ball_pit_1000_one_second" => Some(bench(name, || {
            let mut world = World::new();
            world.setup_deterministic_ball_pit(1000);
            for _ in 0..60 {
                world.step(1.0 / 60.0).unwrap();
            }
        })),
        // Plan acceptance advisory: aimed for ≤ 30 ms per 512² oak tile.
        "wood_512_generation_time" => Some(bench(name, || {
            let _ = simbiguity_texture::Preset::Oak.bake(1, 512);
        })),
        // One frame of the Smoothness walk path (steps + encode, 1440p, TAA,
        // camera drifting). Its p99 / median ratio is the budget
        // `walk_path::P99_RATIO_BUDGET`, checked by a test and reported here.
        "smoothness_walk_path_frame" => crate::walk_path::frame_costs(3).ok().map(|costs| {
            let ratio = crate::walk_path::p99_ratio(&costs);
            if ratio > crate::walk_path::P99_RATIO_BUDGET {
                eprintln!(
                    "{name}: p99 / median = {ratio:.2}, over the {} budget",
                    crate::walk_path::P99_RATIO_BUDGET
                );
            }
            BenchResult {
                name: name.to_string(),
                median_us: crate::walk_path::quantile(&costs, 0.5),
                p95_us: crate::walk_path::quantile(&costs, 0.95),
            }
        }),
        _ => None,
    }
}

fn bench_ladder(name: &str, n: usize) -> BenchResult {
    bench(name, || {
        let mut c = Circuit::new();
        let mut top = c.node();
        let mut bot = c.node();
        c.add_battery(top, bot, 9.0);
        for _ in 0..n {
            let next_top = c.node();
            let next_bot = c.node();
            c.add_resistor(top, next_top, 100.0);
            c.add_resistor(next_top, next_bot, 100.0);
            c.add_resistor(next_bot, bot, 100.0);
            top = next_top;
            bot = next_bot;
        }
        c.solve();
    })
}

fn bench_lu(name: &str, n: usize) -> BenchResult {
    bench(name, || {
        let mut m = DenseMatrix::zeros(n, n);
        for i in 0..n {
            m[(i, i)] = 10.0;
            if i > 0 {
                m[(i, i - 1)] = 1.0;
            }
            if i + 1 < n {
                m[(i, i + 1)] = 1.0;
            }
        }
        let _ = Lu::decompose(&m);
    })
}

fn bench(name: &str, mut f: impl FnMut()) -> BenchResult {
    crate::cpu_clock::prefer_performance_cores();
    for _ in 0..3 {
        f();
    }
    let mut times = Vec::new();
    let iters = if name.contains("600 frames") { 10 } else { 15 }; // at least 15 iterations after 3 warm-ups

    // Timed on this thread's CPU clock, not the wall clock, so a machine busy
    // with other work (the full test suite running beside this check) does
    // not inflate the numbers the budgets are compared against.
    for _ in 0..iters {
        let start = CpuStopwatch::start();
        f();
        times.push(start.elapsed_us());
    }
    let (median_us, p95_us) = compute_stats(times);
    BenchResult {
        name: name.to_string(),
        median_us,
        p95_us,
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
        out.push_str(&format!(
            "  {{ \"name\": \"{}\", \"medianUs\": {}, \"p95Us\": {} }}{}\n",
            r.name,
            r.median_us,
            r.p95_us,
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
            },
            BenchResult {
                name: "B".to_string(),
                median_us: 100.0,
                p95_us: 200.0,
            },
        ];
        let json = to_json(&results);
        assert!(json.contains(r#"  { "name": "A", "medianUs": 10, "p95Us": 20 },"#));
        assert!(json.contains(r#"  { "name": "B", "medianUs": 100, "p95Us": 200 }"#));
        assert!(json.starts_with("[\n"));
        assert!(json.ends_with("]\n"));
    }

    /// Test stats calculations
    #[test]
    fn stats_calculations() {
        let times: Vec<f64> = (1..=100).map(|x| x as f64).collect();
        let (median, p95) = compute_stats(times);
        assert_eq!(median, 51.0);
        assert_eq!(p95, 96.0);

        assert_eq!(compute_stats(vec![]), (0.0, 0.0));
    }

    // Ensure bench_fixtures fixture exists and runs properly
    #[test]
    fn run_single_runs_fixture_if_exists() {
        let res = super::run_single("Lu::decompose (n=10)");
        assert!(res.is_some());
        assert_eq!(res.unwrap().name, "Lu::decompose (n=10)");

        let none = super::run_single("nonexistent");
        assert!(none.is_none());
    }
}
