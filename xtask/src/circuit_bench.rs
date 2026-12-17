//! Circuit solver and dense LU benchmark fixtures extracted from `bench_fixtures`.

use simbiguity_circuits::{Circuit, SolverKind};
use simbiguity_circuits_view::CircuitView;
use simbiguity_core::Simulation;
use simbiguity_math::{DenseMatrix, Lu};

use crate::bench_fixtures::{bench, BenchResult};

/// Runs a circuit or LU benchmark fixture if `name` matches.
pub(crate) fn run_single(name: &str) -> Option<BenchResult> {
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
