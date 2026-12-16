//! Determinism probe and snapshot-replay verification for
//! `simbiguity-learn-wasm`.

use simbiguity_core::determinism::replay_check;
use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_learn::{MlpConfig, MlpTrainer};
use simbiguity_math::mat::DenseMatrix;

const DT: Seconds = Seconds(1.0);

fn build_sim(scenario: u32, seed: u32) -> Option<MlpTrainer> {
    let data = vec![
        1.2, -0.8, 0.5, 0.2, // class 0
        1.0, -0.6, 0.7, -0.1, // class 0
        0.9, -1.1, 0.4, 0.3, // class 0
        1.3, -0.5, 0.6, 0.1, // class 0
        -1.1, 0.9, -0.5, -0.2, // class 1
        -0.9, 1.1, -0.6, 0.1, // class 1
        -1.2, 0.7, -0.4, -0.3, // class 1
        -1.0, 0.8, -0.7, -0.1, // class 1
    ];
    let x = DenseMatrix::from_row_major(8, 4, data)?;
    let labels = vec![0, 0, 0, 0, 1, 1, 1, 1];
    let config = MlpConfig {
        hidden_dim: if scenario == 0 { 4 } else { 6 },
        learning_rate: 0.25,
        l2: 1e-4,
        max_steps: 16,
        seed: u64::from(seed),
    };
    MlpTrainer::new(x, labels, 2, config).ok()
}

fn fingerprint_sim(sim: &MlpTrainer) -> u64 {
    let st = sim.state();
    let mut fp = Fingerprint::new();
    fp.usize(st.step)
        .f64(st.loss)
        .f64(st.train_accuracy)
        .f64s(&st.model.b1)
        .f64s(&st.model.b2);
    for r in 0..st.model.w1.rows() {
        fp.f64s(st.model.w1.row(r));
    }
    for r in 0..st.model.w2.rows() {
        fp.f64s(st.model.w2.row(r));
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
