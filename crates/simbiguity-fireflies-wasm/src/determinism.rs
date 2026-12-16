//! Unified determinism contract for `simbiguity-fireflies-wasm`.

use simbiguity_core::determinism::{replay_check, Fingerprint};
use simbiguity_core::Seconds;
use simbiguity_rhythms::Swarm;

use crate::presets::{build_swarm, PresetKind, FIELD_SIZE, SUBSTEP_S};
use crate::readouts::mix_swarm_fingerprint;

#[inline(never)]
fn build_and_step(scenario: u32, seed: u32, steps: u32) -> Option<Swarm> {
    let kind = PresetKind::from_code(scenario % 4)?;
    let mut cfg = kind.default_config();
    cfg.seed = u64::from(seed);
    let mut swarm = build_swarm(&cfg, FIELD_SIZE).ok()?;
    for _ in 0..steps {
        let _ = swarm.try_step(Seconds(SUBSTEP_S));
    }
    Some(swarm)
}

#[inline(never)]
fn fingerprint_swarm(swarm: &Swarm) -> u64 {
    let mut fp = Fingerprint::new();
    mix_swarm_fingerprint(&mut fp, swarm);
    fp.finish()
}

fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(swarm) = build_and_step(scenario, seed, steps) else {
        return 0;
    };
    fingerprint_swarm(&swarm)
}

fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut swarm) = build_and_step(scenario, seed, steps) else {
        return 0;
    };
    replay_check(&mut swarm, Seconds(SUBSTEP_S), k, fingerprint_swarm).unwrap_or(0)
}

/// Builds a fixed seeded firefly meadow swarm, steps it `steps` times at fixed
/// `dt = 1/120 s`, and returns its canonical FNV-1a 64 fingerprint.
#[no_mangle]
pub extern "C" fn fireflies_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    probe(scenario, seed, steps)
}

/// Runs to `steps`, snapshots, steps `k`, restores, steps `k` again, and
/// returns the second fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn fireflies_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    replay(scenario, seed, steps, k)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Native fireflies probe and snapshot-replay fingerprints match `determinism.toml`.
    #[test]
    fn determinism_golden_matches() {
        simbiguity_core::determinism::check_golden(
            include_str!("../determinism.toml"),
            probe,
            replay,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }
}
