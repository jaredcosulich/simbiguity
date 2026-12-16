//! Canonical determinism probe and snapshot-replay verification for
//! `simbiguity-lightning`.

use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_lightning::{Discharge, GridConfig};

const DT: Seconds = Seconds(0.05);

fn build_sim(scenario: u32, seed: u32) -> Option<Discharge> {
    let (cfg, eta) = if scenario == 0 {
        (GridConfig::cloud_to_ground_2d(24, 24, 1.5), 2.0)
    } else {
        (GridConfig::radial_2d(25, 1.0), 1.5)
    };
    let mut sim = Discharge::new(cfg, eta, u64::from(seed)).ok()?;
    sim.set_steps_per_second(60.0);
    Some(sim)
}

fn fingerprint_sim(sim: &Discharge) -> u64 {
    let st = sim.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.time)
        .usize(st.steps_grown)
        .u8(u8::from(st.contacted));
    for seg in sim.segments() {
        fp.usize(seg.from_cell[0])
            .usize(seg.from_cell[1])
            .usize(seg.to_cell[0])
            .usize(seg.to_cell[1])
            .f64(seg.current);
    }
    fp.f64s(sim.potentials());
    fp.finish()
}

/// Steps the lightning discharge `steps` times and returns its 64-bit fingerprint.
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    fingerprint_sim(&sim)
}

/// Steps the lightning discharge `steps` times, verifies `Snapshot` replay across
/// `k` steps, and returns the post-replay fingerprint (or `0` on mismatch).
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
    /// Verifies native lightning determinism probe and snapshot replay against `determinism.toml`.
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
