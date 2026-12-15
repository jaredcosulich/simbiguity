//! Unified determinism contract for `simbiguity-ice-wasm`.

use simbiguity_core::determinism::{replay_check, Fingerprint};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_ice::{ColumnConfig, ColumnForcing, ColumnInput, IceColumn, SECONDS_PER_DAY};

const DET_DT_SECONDS: f64 = SECONDS_PER_DAY * 0.5;

#[inline(never)]
fn build_and_step(scenario: u32, seed: u32, steps: u32) -> Option<IceColumn> {
    let salinity = if scenario % 2 == 0 { 0.0 } else { 35.0 };
    let init_t = if salinity >= 20.0 { -1.5 } else { 3.98 };
    let mut col = IceColumn::new(ColumnConfig {
        depth_m: 12.0,
        n_layers: 16,
        initial_temp_c: init_t,
        initial_salinity_psu: salinity,
        initial_black_ice_m: 0.05,
        seed: u64::from(seed),
        ..ColumnConfig::default()
    })
    .ok()?;
    col.apply(ColumnInput::Forcing(ColumnForcing {
        air_temp_c: -14.0,
        wind_speed_m_s: 4.5,
        snowfall_m_per_day: 0.015,
        ..ColumnForcing::default()
    }));
    for _ in 0..steps {
        col.step(Seconds(DET_DT_SECONDS));
    }
    Some(col)
}

#[inline(never)]
fn fingerprint_column(col: &IceColumn) -> u64 {
    let st = col.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.elapsed_s)
        .f64(st.black_ice_m)
        .f64(st.snow_ice_m)
        .f64(st.snow_depth_m)
        .f64(st.ice_surface_temp_c)
        .f64(st.freezing_degree_days)
        .f64(st.brine_rejected_g_m2)
        .f64s(&st.temp_c)
        .f64s(&st.salinity_psu)
        .u64(col.fingerprint());
    fp.finish()
}

fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(col) = build_and_step(scenario, seed, steps) else {
        return 0;
    };
    fingerprint_column(&col)
}

fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut col) = build_and_step(scenario, seed, steps) else {
        return 0;
    };
    replay_check(&mut col, Seconds(DET_DT_SECONDS), k, fingerprint_column).unwrap_or(0)
}

/// Builds a seeded frozen-lake or polar-sea column simulation, advances it
/// `steps` fixed steps, and returns its canonical FNV-1a 64 fingerprint.
#[no_mangle]
pub extern "C" fn ice_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    probe(scenario, seed, steps)
}

/// Runs to `steps`, snapshots, advances `k` steps, restores, advances `k`
/// steps again, and returns the second fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn ice_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    replay(scenario, seed, steps, k)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Native ice probe and snapshot-replay fingerprints match `determinism.toml`.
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
