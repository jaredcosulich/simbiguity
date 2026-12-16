//! Unified determinism contract for `simbiguity-evolution-wasm`.

use simbiguity_core::determinism::{replay_check, Fingerprint};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_evolution::{bark_lightness_from_soot, Mutation, PepperedMoth, PredatorModel};

#[inline(never)]
fn build_and_step(scenario: u32, seed: u32, steps: u32) -> Option<PepperedMoth> {
    let soot = match scenario % 3 {
        0 => 0.95,
        1 => 0.05,
        _ => 0.50,
    };
    let predator = PredatorModel::new(0.45, 0.24).ok()?;
    let mutation = Mutation::new(1e-4, 1e-4).ok()?;
    let mut moth = PepperedMoth::new(
        Some(500),
        0.01,
        bark_lightness_from_soot(soot),
        predator,
        1.0,
        mutation,
        u64::from(seed),
    )
    .ok()?;
    for _ in 0..steps {
        moth.step(Seconds(1.0));
    }
    Some(moth)
}

#[inline(never)]
fn fingerprint_moth(moth: &PepperedMoth) -> u64 {
    let st = moth.state();
    let mut fp = Fingerprint::new();
    fp.u64(st.generation)
        .f64(st.carbonaria_allele)
        .f64(st.melanic_phenotype)
        .f64(st.bark_lightness)
        .f64(st.survival_typica)
        .f64(st.survival_carbonaria)
        .f64(st.selection_against_typica)
        .u64(moth.fingerprint());
    fp.finish()
}

fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(moth) = build_and_step(scenario, seed, steps) else {
        return 0;
    };
    fingerprint_moth(&moth)
}

fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut moth) = build_and_step(scenario, seed, steps) else {
        return 0;
    };
    replay_check(&mut moth, Seconds(1.0), k, fingerprint_moth).unwrap_or(0)
}

/// Builds a seeded finite-population peppered moth woodland simulation,
/// advances it `steps` generations, and returns its canonical FNV-1a 64
/// fingerprint.
#[no_mangle]
pub extern "C" fn evolution_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    probe(scenario, seed, steps)
}

/// Runs to `steps`, snapshots, advances `k` generations, restores, advances
/// `k` generations again, and returns the second fingerprint (or `0` on
/// mismatch).
#[no_mangle]
pub extern "C" fn evolution_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    replay(scenario, seed, steps, k)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Native evolution probe and snapshot-replay fingerprints match `determinism.toml`.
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
