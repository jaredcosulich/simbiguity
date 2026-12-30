//! Determinism probe and replay check for `simbiguity-materials-wasm`.

use simbiguity_core::Fingerprint;

use crate::json;

/// Evaluates deterministic material catalog queries for `(scenario, seed, steps)`
/// and returns their 64-bit FNV-1a [`Fingerprint`].
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let all = simbiguity_materials::all();
    let n = all.len();
    if n == 0 {
        return 0;
    }
    let idx_a = ((seed as usize).wrapping_add(steps as usize)) % n;
    let idx_b = ((seed as usize)
        .wrapping_mul(7)
        .wrapping_add(steps as usize)
        .wrapping_add(1))
        % n;
    let finish = json::decode_finish(steps % 4).unwrap_or(simbiguity_materials::Finish::Raw);
    let wetness = f64::from(steps % 5) * 0.25;

    let mut fp = Fingerprint::new();
    fp.u32(scenario).u32(seed).u32(steps);
    let entry = json::entry_json(&all[idx_a]);
    fp.usize(entry.len()).bytes(entry.as_bytes());
    let fric = json::friction_json(&all[idx_a], &all[idx_b]);
    fp.usize(fric.len()).bytes(fric.as_bytes());
    if let Ok(surf) = json::surface_json(&all[idx_a], finish, wetness) {
        fp.usize(surf.len()).bytes(surf.as_bytes());
    }
    fp.finish()
}

/// Runs [`probe`] twice at `steps + k` and returns the fingerprint when both
/// runs match bit-for-bit, or `0` on mismatch.
pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let total = steps.saturating_add(k);
    let a = probe(scenario, seed, total);
    let b = probe(scenario, seed, total);
    if a == b {
        b
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    /// Native probe and replay outputs match the committed golden fingerprints
    /// in `determinism.toml`.
    #[test]
    fn determinism_golden_matches() {
        simbiguity_core::determinism::check_golden(
            include_str!("../determinism.toml"),
            super::probe,
            super::replay,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }

    /// Replay at `(steps, k)` matches a direct probe at `steps + k` and varies
    /// across distinct seeds.
    #[test]
    fn replay_matches_probe_at_steps_plus_k() {
        let p = super::probe(0, 4, 7);
        let r = super::replay(0, 4, 5, 2);
        assert_eq!(p, r);
        assert_ne!(p, super::probe(0, 5, 7));
    }
}
