//! Unified determinism contract for `simbiguity-surf-wasm`.

use simbiguity_core::determinism::{replay_check, Fingerprint};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_surf::{SurfParams, SurfZone, DEFAULT_BOTTOM_FRICTION, MCCOWAN_GAMMA};

use crate::presets::{build_bathymetry, PresetKind, CELL_SIZE_M, GRID_H, GRID_W};

const DET_DT_S: f64 = 0.2;

fn build_probe_surf(scenario: u32, seed: u32) -> Option<SurfZone> {
    let kind = PresetKind::from_code(scenario % 4)?;
    let (h0, period, angle_deg, slope, _) = kind.defaults();
    let params = SurfParams {
        width: GRID_W,
        height: GRID_H,
        cell_size: CELL_SIZE_M,
        offshore_height: h0,
        wave_period: period,
        offshore_angle_rad: angle_deg.to_radians(),
        beach_slope: slope,
        gamma_b: MCCOWAN_GAMMA,
        bottom_friction: DEFAULT_BOTTOM_FRICTION,
        seed: u64::from(seed),
    };
    let bed = build_bathymetry(kind, slope);
    SurfZone::new(params, bed).ok()
}

#[inline(never)]
fn feed_fp_slice(fp: &mut Fingerprint, slice: &[f64]) {
    fp.f64s(slice);
}

#[inline(never)]
fn fingerprint_surf(sim: &SurfZone) -> u64 {
    let mut fp = Fingerprint::new();
    for slice in [
        sim.surface_elevation(),
        sim.vel_x(),
        sim.vel_z(),
        sim.foam(),
        sim.dye(),
        sim.wetness(),
    ] {
        feed_fp_slice(&mut fp, slice);
    }
    fp.finish()
}

fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut sim) = build_probe_surf(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(Seconds(DET_DT_S));
    }
    fingerprint_surf(&sim)
}

fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut sim) = build_probe_surf(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(Seconds(DET_DT_S));
    }
    replay_check(&mut sim, Seconds(DET_DT_S), k, fingerprint_surf).unwrap_or(0)
}

/// Builds a fixed seeded coastal surf scenario, steps it `steps` times at
/// fixed `dt = 0.2 s`, and returns its canonical FNV-1a 64 fingerprint.
#[no_mangle]
pub extern "C" fn surf_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    probe(scenario, seed, steps)
}

/// Runs to `steps`, snapshots, steps `k`, restores, steps `k` again, and
/// returns the second fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn surf_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    replay(scenario, seed, steps, k)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Native surf probe and snapshot-replay fingerprints match `determinism.toml`.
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
