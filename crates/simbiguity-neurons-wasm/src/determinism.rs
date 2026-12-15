//! Determinism probe, snapshot-replay verification, and golden-hash test for
//! `simbiguity-neurons-wasm`.

use simbiguity_core::determinism::replay_check;
use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_neurons::{HhInput, HhParams, HodgkinHuxley};

const DT: Seconds = Seconds(0.000_05);

fn build_sim(scenario: u32, seed: u32) -> Option<HodgkinHuxley> {
    let params = if scenario == 1 {
        HhParams::squid_1952().at_temperature(18.5)
    } else {
        HhParams::squid_1952()
    };
    let mut sim = HodgkinHuxley::try_new(params)
        .ok()?
        .with_noise(u64::from(seed), 0.5)
        .ok()?;
    sim.apply(HhInput::SetCurrent(15.0 + f64::from(seed % 5)));
    Some(sim)
}

fn fingerprint_sim(sim: &HodgkinHuxley) -> u64 {
    let st = sim.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.voltage_mv)
        .f64(st.m)
        .f64(st.h)
        .f64(st.n)
        .f64(st.time_ms)
        .f64(st.i_na_ua_per_cm2)
        .f64(st.i_k_ua_per_cm2)
        .f64(st.i_l_ua_per_cm2)
        .u64(st.spike_count);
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
