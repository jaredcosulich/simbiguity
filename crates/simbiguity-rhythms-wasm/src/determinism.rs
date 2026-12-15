//! Determinism probe, snapshot-replay verification, and golden-hash test for
//! `simbiguity-rhythms-wasm`.

use simbiguity_core::determinism::replay_check;
use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_rhythms::{FrequencyDistribution, PhaseNetwork};

const DT: Seconds = Seconds(0.02);

fn build_sim(scenario: u32, seed: u32) -> Option<PhaseNetwork> {
    let gamma = if scenario == 1 { 0.35 } else { 0.5 };
    let dist = FrequencyDistribution::Lorentzian { center: 3.0, gamma };
    PhaseNetwork::from_distribution(16, dist, 2.0, u64::from(seed))
        .and_then(|net| net.with_noise(0.1))
        .ok()
}

fn fingerprint_sim(net: &PhaseNetwork) -> u64 {
    let st = net.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.time)
        .f64(st.order.r)
        .f64(st.order.psi)
        .usize(st.phases.len())
        .f64s(&st.phases)
        .f64s(&st.frequencies);
    fp.finish()
}

pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    fingerprint_sim(&sim)
}

pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    replay_check(&mut sim, DT, k, fingerprint_sim).unwrap_or(0)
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
