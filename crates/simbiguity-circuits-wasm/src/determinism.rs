//! Determinism probe, snapshot-replay verification, and golden-hash test for
//! `simbiguity-circuits-wasm`.
//!
//! Scenarios:
//! - `0` (`hello`): 12 V battery, closed switch, 12 V / 6 W bulb (migrated from
//!   the legacy `golden-hashes.json` with its exact `16452471488581957077` value).
//! - `1` (`wheatstone`): unbalanced Wheatstone bridge with 5 resistors.
//! - `2` (`rc`): 5 V RC charging circuit stepped transiently.
//! - `3` (`view3d`): transient RC circuit plus rendered chart command buffer.

use simbiguity_circuits::{Circuit, CircuitSim, Component, ComponentId};
use simbiguity_core::determinism::replay_check;
use simbiguity_core::{Fingerprint, Seconds, Simulation};

const DT: Seconds = Seconds(0.01);

fn build_scenario(scenario: u32, seed: u32) -> (CircuitSim, Vec<ComponentId>) {
    let mut c = Circuit::new();
    let mut parts = Vec::new();
    match scenario {
        0 => {
            // Legacy `hello` fixture: 12 V battery, closed switch, 12 V / 6 W bulb.
            let p = c.node();
            let m = c.node();
            let t = c.node();
            parts.push(c.add(Component::battery(12.0), p, m));
            parts.push(c.add(Component::Switch { closed: true }, p, t));
            parts.push(c.add(Component::bulb(12.0, 6.0), t, m));
        }
        1 => {
            // Wheatstone bridge.
            let top = c.node();
            let bot = c.node();
            let left = c.node();
            let right = c.node();
            let emf = 10.0 + f64::from(seed % 5);
            parts.push(c.add(Component::battery(emf), top, bot));
            parts.push(c.add(Component::Resistor { r: 100.0 }, top, left));
            parts.push(c.add(Component::Resistor { r: 200.0 }, left, bot));
            parts.push(c.add(Component::Resistor { r: 150.0 }, top, right));
            parts.push(c.add(Component::Resistor { r: 350.0 }, right, bot));
            parts.push(c.add(Component::Resistor { r: 50.0 }, left, right));
        }
        2 | 3 => {
            // RC charging circuit (scenario 3 also encodes a draw-command buffer).
            let src = c.node();
            let mid = c.node();
            let gnd = c.node();
            let emf = 5.0 + f64::from(seed % 4);
            parts.push(c.add(Component::battery(emf), src, gnd));
            parts.push(c.add(Component::Resistor { r: 1000.0 }, src, mid));
            parts.push(c.add(Component::capacitor(1.0e-3), mid, gnd));
        }
        _ => {
            // Fallback: deterministic divider scaled by seed.
            let p = c.node();
            let m = c.node();
            let mid = c.node();
            parts.push(c.add(Component::battery(9.0 + f64::from(seed % 7)), p, m));
            parts.push(c.add(Component::Resistor { r: 220.0 }, p, mid));
            parts.push(c.add(Component::Resistor { r: 330.0 }, mid, m));
        }
    }
    (CircuitSim::new(c), parts)
}

fn fingerprint_results(sim: &CircuitSim, parts: &[ComponentId]) -> u64 {
    let mut fp = Fingerprint::new();
    let analysis = sim.state();
    for &id in parts {
        let row = match analysis.solution() {
            Some(s) => [
                s.voltage_across(id).unwrap_or(f64::NAN),
                s.current(id),
                s.power(id),
                s.brightness(id).unwrap_or(f64::NAN),
            ],
            None => [f64::NAN; crate::RESULT_STRIDE],
        };
        fp.f64s(&row);
    }
    fp.finish()
}

fn fingerprint_with_view3d(sim: &CircuitSim, parts: &[ComponentId]) -> u64 {
    let base = fingerprint_results(sim, parts);
    let mut series = simbiguity_plot::Series::new(32);
    let analysis = sim.state();
    let cap_v = parts
        .get(2)
        .and_then(|&id| analysis.solution().and_then(|s| s.voltage_across(id)))
        .unwrap_or(0.0);
    let t = sim.time().0;
    series.push(0.0, 0.0);
    series.push(t * 0.5, cap_v * 0.5);
    series.push(t, cap_v);
    let chart = simbiguity_plot::Chart {
        axes: simbiguity_plot::Axes {
            x_min: 0.0,
            x_max: 5.0,
            y_min: 0.0,
            y_max: 10.0,
            px_x: 0.0,
            px_y: 0.0,
            px_w: 320.0,
            px_h: 200.0,
        },
        series: vec![(&series, [1.0, 0.0, 0.0, 1.0])],
    };
    let mut cmd = simbiguity_render::CommandBuffer::new();
    let (meshes, _labels) = chart.draw(&mut cmd, 0);

    let mut fp = Fingerprint::new();
    fp.u64(base);
    for &w in cmd.words() {
        fp.u32(w);
    }
    for m in &meshes {
        fp.f32s(&m.vertices);
    }
    fp.finish()
}

fn fingerprint_for(scenario: u32, sim: &CircuitSim, parts: &[ComponentId]) -> u64 {
    if scenario == 3 {
        fingerprint_with_view3d(sim, parts)
    } else {
        fingerprint_results(sim, parts)
    }
}

pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let (mut sim, parts) = build_scenario(scenario, seed);
    if steps == 0 {
        sim.solve();
    } else {
        for _ in 0..steps {
            sim.step(DT);
        }
    }
    fingerprint_for(scenario, &sim, &parts)
}

pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let (mut sim, parts) = build_scenario(scenario, seed);
    for _ in 0..steps {
        sim.step(DT);
    }
    replay_check(&mut sim, DT, k, |s| fingerprint_for(scenario, s, &parts)).unwrap_or(0)
}

/// Bit-exact 64-bit FNV-1a fingerprint of the circuit handle's current solved
/// results buffer (or `0` for an invalid handle).
#[no_mangle]
pub extern "C" fn circuits_fingerprint(h: u32) -> u64 {
    let mut digest = 0u64;
    let status = crate::with_slot(h, |s| {
        let mut fp = Fingerprint::new();
        fp.f64s(&s.results);
        digest = fp.finish();
        crate::status::OK
    });
    if status == crate::status::OK {
        digest
    } else {
        0
    }
}

/// Runs a fixed seeded circuit scenario for `steps` steps and returns its
/// canonical 64-bit FNV-1a fingerprint.
#[no_mangle]
pub extern "C" fn circuits_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    probe(scenario, seed, steps)
}

/// Runs a fixed seeded circuit scenario for `steps` steps, snapshots, steps
/// `k` times, restores, steps `k` times again, and returns the second
/// fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn circuits_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    replay(scenario, seed, steps, k)
}

#[cfg(test)]
mod tests {
    use super::{probe, replay};
    use crate::circuits_det_probe;

    /// Native probe and snapshot-replay outputs match the committed golden
    /// fingerprints in `determinism.toml`.
    #[test]
    fn determinism_golden_matches() {
        simbiguity_core::determinism::check_golden(
            include_str!("../determinism.toml"),
            probe,
            replay,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }

    /// The migrated `hello` golden retains its exact historical fingerprint
    /// `16452471488581957077` from the legacy `golden-hashes.json`.
    #[test]
    fn circuits_hello_golden_unchanged_by_migration() {
        let cases = simbiguity_core::determinism::parse_golden(include_str!("../determinism.toml"))
            .expect("determinism.toml parses");
        let hello = cases
            .iter()
            .find(|c| c.scenario == 0)
            .expect("hello scenario 0 exists");
        assert_eq!(hello.fingerprint, 16_452_471_488_581_957_077);
        assert_eq!(
            circuits_det_probe(hello.scenario, hello.seed, hello.steps),
            16_452_471_488_581_957_077
        );
    }
}
