//! Determinism probe, snapshot-replay verification, and golden-hash test for
//! `simbiguity-terrain-wasm`.

use simbiguity_core::determinism::replay_check;
use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_terrain::{EvolutionMode, LandscapeInput, LandscapeSim};

const DT: Seconds = Seconds(1.0);

fn build_sim(scenario: u32, seed: u32) -> Option<LandscapeSim> {
    let mut sim = LandscapeSim::new(16, 16, 20.0, u64::from(seed)).ok()?;
    if scenario == 1 {
        sim.apply(LandscapeInput::SetMode(EvolutionMode::Storm));
    } else {
        sim.params_mut().years_per_sim_second = 5_000.0;
    }
    Some(sim)
}

pub(crate) fn fingerprint_sim(sim: &LandscapeSim) -> u64 {
    let st = sim.state();
    let mut fp = Fingerprint::new();
    fp.usize(st.width)
        .usize(st.height)
        .f64(st.elapsed_years)
        .f64(st.elapsed_storm_seconds)
        .f64s(&st.heights)
        .f64s(&st.water_depth)
        .f64s(&st.sediment)
        .bytes(&st.layer_index);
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
