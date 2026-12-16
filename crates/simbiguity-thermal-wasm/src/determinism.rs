//! Determinism probe, snapshot-replay verification, and golden-hash test for
//! `simbiguity-thermal-wasm`.

use simbiguity_core::determinism::replay_check;
use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_thermal::{scenes, ThermalInput, ThermalNetwork};

const DT: Seconds = Seconds(1.0);

fn build_sim(scenario: u32, seed: u32) -> Option<ThermalNetwork> {
    let scene = match scenario {
        1 => scenes::fire_warms_room().ok()?,
        2 => scenes::lamp_and_shade().ok()?,
        _ => scenes::tea_cup().ok()?,
    };
    let mut net = scene.network;
    if let Some(probe) = scene.probes.first() {
        if let Ok(t0) = net.temperature(probe.node) {
            net.apply(ThermalInput::SetTemperature {
                node: probe.node,
                kelvin: t0 + f64::from(seed % 10) * 0.25,
            });
        }
    }
    Some(net)
}

pub(crate) fn fingerprint_network(net: &ThermalNetwork) -> u64 {
    let st = net.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.time)
        .usize(st.temperatures.len())
        .f64s(&st.temperatures)
        .usize(st.flows.len())
        .f64s(&st.flows);
    fp.finish()
}

pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    fingerprint_network(&sim)
}

pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    replay_check(&mut sim, DT, k, fingerprint_network).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    /// Native probe and snapshot-replay outputs match the committed golden
    /// fingerprints in `determinism.toml`.
    #[test]
    fn determinism_golden_matches() {
        simbiguity_core::determinism::check_golden(
            include_str!("../determinism.toml"),
            super::probe,
            super::replay,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }
}
