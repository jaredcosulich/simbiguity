//! Unified determinism contract for `simbiguity-hurricanes-wasm`.

use simbiguity_core::determinism::{replay_check, Fingerprint};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_hurricanes::{Storm, StormConfig, StormEnvironment};

const DET_DT_SECONDS: f64 = 1800.0;

#[inline(never)]
fn build_and_step(scenario: u32, seed: u32, steps: u32) -> Option<Storm> {
    let lat = if scenario % 2 == 0 { 20.0 } else { -20.0 };
    let config = StormConfig {
        grid_width: 32,
        grid_height: 32,
        lat_deg: lat,
        ..StormConfig::default()
    };
    let env = StormEnvironment::default();
    let mut storm = Storm::new(config, env, u64::from(seed)).ok()?;
    for _ in 0..steps {
        storm.step(Seconds(DET_DT_SECONDS));
    }
    Some(storm)
}

#[inline(never)]
fn fingerprint_storm(storm: &Storm) -> u64 {
    let st = storm.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.time_s)
        .f64(st.center_m.x)
        .f64(st.center_m.y)
        .f64(st.central_pressure_hpa)
        .f64(st.vmax_m_s)
        .f64(st.rmax_m)
        .f64(st.potential_intensity_m_s)
        .f64(st.hours_over_land)
        .u64(storm.fingerprint());
    fp.finish()
}

fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(storm) = build_and_step(scenario, seed, steps) else {
        return 0;
    };
    fingerprint_storm(&storm)
}

fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut storm) = build_and_step(scenario, seed, steps) else {
        return 0;
    };
    replay_check(&mut storm, Seconds(DET_DT_SECONDS), k, fingerprint_storm).unwrap_or(0)
}

/// Builds a seeded tropical-cyclone simulation, advances it `steps` fixed
/// 30-minute steps, and returns its canonical FNV-1a 64 fingerprint.
#[no_mangle]
pub extern "C" fn hurricanes_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    probe(scenario, seed, steps)
}

/// Runs to `steps`, snapshots, advances `k` steps, restores, advances `k`
/// steps again, and returns the second fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn hurricanes_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    replay(scenario, seed, steps, k)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Native hurricane probe and snapshot-replay fingerprints match `determinism.toml`.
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
