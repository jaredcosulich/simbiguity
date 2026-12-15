//! Unified determinism contract for `simbiguity-films-wasm`.

use simbiguity_core::determinism::{replay_check, Fingerprint};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_films::{DrainageParams, DrainingFilm};

use crate::presets::BUBBLE_RADIUS_M;

const DET_DT_SECONDS: f64 = 0.5;

#[inline(never)]
fn build_and_step(scenario: u32, seed: u32, steps: u32) -> Option<DrainingFilm> {
    let params = if scenario % 2 == 0 {
        DrainageParams::studio_bubble(BUBBLE_RADIUS_M)
    } else {
        DrainageParams::vertical_gravity(0.08, 1200.0, 64)
    };
    let mut film = DrainingFilm::new(params, u64::from(seed)).ok()?;
    for _ in 0..steps {
        film.step(Seconds(DET_DT_SECONDS));
    }
    Some(film)
}

#[inline(never)]
fn fingerprint_film(film: &DrainingFilm) -> u64 {
    let st = film.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.time_s)
        .u64(st.steps)
        .u64(u64::from(st.ruptured))
        .f64(st.time_to_black_s.unwrap_or(-1.0))
        .f64s(&st.thickness_m)
        .u64(film.fingerprint());
    fp.finish()
}

fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(film) = build_and_step(scenario, seed, steps) else {
        return 0;
    };
    fingerprint_film(&film)
}

fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut film) = build_and_step(scenario, seed, steps) else {
        return 0;
    };
    replay_check(&mut film, Seconds(DET_DT_SECONDS), k, fingerprint_film).unwrap_or(0)
}

/// Builds a seeded draining soap-film simulation, advances it `steps` fixed
/// steps, and returns its canonical FNV-1a 64 fingerprint.
#[no_mangle]
pub extern "C" fn films_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    probe(scenario, seed, steps)
}

/// Runs to `steps`, snapshots, advances `k` steps, restores, advances `k`
/// steps again, and returns the second fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn films_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    replay(scenario, seed, steps, k)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Native films probe and snapshot-replay fingerprints match `determinism.toml`.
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
