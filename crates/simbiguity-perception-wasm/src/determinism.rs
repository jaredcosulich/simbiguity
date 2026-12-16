//! Determinism probe, snapshot-replay verification, and golden-hash test for
//! `simbiguity-perception-wasm`.

use simbiguity_core::determinism::replay_check;
use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_perception::{PsychometricFunction, Staircase, StaircaseRule, StaircaseStepMode};

const DT: Seconds = Seconds(1.0);

fn build_sim(scenario: u32, seed: u32) -> Option<Staircase> {
    let rule = if scenario == 1 {
        StaircaseRule::three_down_one_up()
    } else {
        StaircaseRule::two_down_one_up()
    };
    let observer = PsychometricFunction::try_cumulative_normal(0.18, 0.06, 0.5, 0.02).ok()?;
    let sim = Staircase::try_new(
        rule,
        0.34,
        StaircaseStepMode::Linear(0.02),
        0.01,
        0.80,
        u64::from(seed),
    )
    .ok()?
    .with_model_observer(observer);
    Some(sim)
}

fn fingerprint_sim(sim: &Staircase) -> u64 {
    let st = sim.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.current_stimulus)
        .usize(st.trials_completed)
        .u32(st.correct_streak)
        .u32(st.incorrect_streak)
        .usize(st.reversals.len())
        .f64s(&st.reversals)
        .usize(st.history.len());
    for trial in &st.history {
        fp.usize(trial.trial_index)
            .f64(trial.stimulus)
            .u8(u8::from(trial.correct))
            .u8(u8::from(trial.reversal));
    }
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
