//! Determinism probe and snapshot-replay verification for
//! `simbiguity-hemodynamics-wasm`.

use simbiguity_core::determinism::replay_check;
use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_hemodynamics::{Balloon, BalloonInput, BalloonParams};

const DT: Seconds = Seconds(0.05);

fn build_sim(scenario: u32, seed: u32) -> Option<Balloon> {
    let params = if scenario == 0 {
        BalloonParams::friston_3t()
    } else {
        BalloonParams::friston_1_5t()
    };
    let mut sim = Balloon::try_new(params).ok()?;
    let drive = 1.0 + 0.05 * f64::from(seed % 20);
    sim.apply(BalloonInput::SetNeuralActivity(drive));
    Some(sim)
}

fn fingerprint_sim(sim: &Balloon) -> u64 {
    let st = sim.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.time_s)
        .f64(st.signal)
        .f64(st.flow)
        .f64(st.volume)
        .f64(st.deoxy_hb)
        .f64(st.bold);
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
