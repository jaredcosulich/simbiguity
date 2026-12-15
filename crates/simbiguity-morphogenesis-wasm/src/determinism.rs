//! Determinism probe, snapshot-replay verification, and state fingerprinting
//! for `simbiguity-morphogenesis-wasm`.

use simbiguity_core::determinism::replay_check;
use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_morphogenesis::{Domain, Pattern, Preset};

const DT: Seconds = Seconds(0.05);

fn build_sim(scenario: u32, seed: u32) -> Option<Pattern> {
    let preset = if scenario == 0 {
        Preset::Leopard
    } else {
        Preset::Zebra
    };
    let domain = Domain::plane(16, 16, 1.0).ok()?;
    let mut pat = Pattern::new(preset.model(), domain, u64::from(seed)).ok()?;
    pat.seed_noise(0.05);
    Some(pat)
}

pub(crate) fn mix_pattern(fp: &mut Fingerprint, pat: &Pattern) {
    let st = pat.state();
    fp.usize(pat.width())
        .usize(pat.height())
        .f64(st.elapsed)
        .f64(st.scale)
        .f64s(pat.u_field())
        .f64s(pat.v_field());
}

pub(crate) fn fingerprint_scene(body: &Pattern, tail: &Pattern, preset_code: u32) -> u64 {
    let mut fp = Fingerprint::new();
    fp.u32(preset_code);
    mix_pattern(&mut fp, body);
    mix_pattern(&mut fp, tail);
    fp.finish()
}

fn fingerprint_sim(pat: &Pattern) -> u64 {
    let mut fp = Fingerprint::new();
    mix_pattern(&mut fp, pat);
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

/// Runs determinism scenario `scenario` with `seed` for `steps` fixed steps
/// and returns its FNV-1a 64-bit state fingerprint.
#[no_mangle]
pub extern "C" fn morphogenesis_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    probe(scenario, seed, steps)
}

/// Runs determinism scenario `scenario` with `seed` for `steps` steps, then
/// verifies snapshot/restore replay over `k` additional steps (returning `0`
/// on mismatch).
#[no_mangle]
pub extern "C" fn morphogenesis_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    replay(scenario, seed, steps, k)
}

/// Returns the FNV-1a 64-bit state fingerprint of the active morphogenesis
/// body and tail patterns, or `0` when no scene is loaded.
#[no_mangle]
pub extern "C" fn morphogenesis_fingerprint() -> u64 {
    unsafe {
        crate::SCENE
            .as_ref()
            .map_or(0, |s| fingerprint_scene(&s.body, &s.tail, s.preset_code))
    }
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
