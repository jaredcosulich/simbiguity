//! Unified determinism contract for `simbiguity-avalanche-wasm`.

use simbiguity_avalanche::AvalancheField;
use simbiguity_core::determinism::{replay_check, Fingerprint};
use simbiguity_core::{Seconds, Simulation};

use crate::presets::{build_preset_field_seeded, PresetKind};

const DET_DT_S: f64 = 0.25;

fn build_probe_field(scenario: u32, seed: u32) -> Option<AvalancheField> {
    let kind = PresetKind::from_code(scenario % 4)?;
    let (field, _) =
        build_preset_field_seeded(kind, kind.default_slab_depth(), 0.0, u64::from(seed)).ok()?;
    Some(field)
}

fn fingerprint_field(field: &AvalancheField) -> u64 {
    let mut fp = Fingerprint::new();
    fp.u64(field.fingerprint());
    fp.finish()
}

fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut field) = build_probe_field(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        field.step(Seconds(DET_DT_S));
    }
    fingerprint_field(&field)
}

fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut field) = build_probe_field(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        field.step(Seconds(DET_DT_S));
    }
    replay_check(&mut field, Seconds(DET_DT_S), k, fingerprint_field).unwrap_or(0)
}

/// Builds a fixed seeded avalanche scenario, steps it `steps` times at fixed
/// `dt = 0.25 s`, and returns its canonical FNV-1a 64 fingerprint.
#[no_mangle]
pub extern "C" fn avalanche_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    probe(scenario, seed, steps)
}

/// Runs to `steps`, snapshots, steps `k`, restores, steps `k` again, and
/// returns the second fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn avalanche_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    replay(scenario, seed, steps, k)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Native avalanche probe and snapshot-replay fingerprints match `determinism.toml`.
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
