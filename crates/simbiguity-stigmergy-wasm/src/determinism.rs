//! Canonical determinism probe and snapshot-replay verification for
//! `simbiguity-stigmergy`.

use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_stigmergy::{
    Colony, ColonyConfig, ColonyInput, FoodSource, Nest, CHANNEL_FOOD, CHANNEL_HOME,
};

const DT: Seconds = Seconds(1.0 / 30.0);

fn build_sim(scenario: u32, seed: u32) -> Option<Colony> {
    let config = ColonyConfig {
        width: 24,
        height: 18,
        cell_size: 1.0,
        ant_count: 48,
        evaporation: if scenario == 0 { 0.015 } else { 0.03 },
        seed: u64::from(seed),
        ..ColonyConfig::default()
    };
    let nest = Nest {
        x: 6.0,
        z: 9.0,
        radius: 2.5,
    };
    let foods = vec![FoodSource::new(18.0, 9.0, 2.5, 500.0)];
    let mut sim = Colony::new(config, nest, foods).ok()?;
    if scenario != 0 {
        sim.apply(ColonyInput::PaintObstacle {
            x: 12.0,
            z: 9.0,
            radius: 2.0,
            blocked: true,
        });
    }
    Some(sim)
}

fn fingerprint_sim(sim: &Colony) -> u64 {
    let st = sim.state();
    let mut fp = Fingerprint::new();
    fp.u64(st.steps)
        .f64(st.time)
        .u64(st.food_delivered)
        .f64(st.food_remaining);
    for ant in sim.ants() {
        fp.f64(ant.x)
            .f64(ant.z)
            .f64(ant.heading)
            .u8(u8::from(ant.carrying_food))
            .f64(ant.deposit_strength);
    }
    if let Ok(home) = sim.trail().channel_slice(CHANNEL_HOME) {
        fp.f64s(home);
    }
    if let Ok(food) = sim.trail().channel_slice(CHANNEL_FOOD) {
        fp.f64s(food);
    }
    fp.finish()
}

/// Steps the ant colony simulation `steps` times and returns its 64-bit fingerprint.
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    fingerprint_sim(&sim)
}

/// Steps the ant colony simulation `steps` times, verifies `Snapshot` replay
/// across `k` steps, and returns the post-replay fingerprint (or `0` on mismatch).
pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    simbiguity_core::determinism::replay_check(&mut sim, DT, k, fingerprint_sim).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    /// Verifies native stigmergy determinism probe and snapshot replay against `determinism.toml`.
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
