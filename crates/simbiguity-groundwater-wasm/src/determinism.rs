//! Unified determinism contract for `simbiguity-groundwater-wasm`.

use std::vec;

use simbiguity_core::determinism::{replay_check, Fingerprint};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_groundwater::{
    AquiferConfig, AquiferMode, GroundwaterConfig, GroundwaterSim, KarstConfig, SpeleothemConfig,
    SECONDS_PER_YEAR,
};

const DET_DT_SECONDS: f64 = SECONDS_PER_YEAR * 50.0;

#[inline(never)]
fn build_and_step(scenario: u32, seed: u32, steps: u32) -> Option<GroundwaterSim> {
    let transient_aquifer = scenario % 2 == 1;
    let cfg = GroundwaterConfig {
        seed: u64::from(seed),
        aquifer: AquiferConfig::new(12, 6, 20.0, AquiferMode::Unconfined, 2.0e-5),
        karst: KarstConfig::default(),
        speleothems: vec![SpeleothemConfig::default()],
        transient_aquifer,
    };
    let mut sim = GroundwaterSim::new(cfg).ok()?;
    sim.aquifer_mut().set_left_head(18.0).ok()?;
    sim.aquifer_mut().set_right_head(10.0).ok()?;
    for _ in 0..steps {
        sim.step(Seconds(DET_DT_SECONDS));
    }
    Some(sim)
}

#[inline(never)]
fn fingerprint_sim(sim: &GroundwaterSim) -> u64 {
    let st = sim.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.elapsed_seconds).f64s(st.aquifer.heads());
    for e in st.karst.edges() {
        fp.f64(e.aperture_m).f64(e.discharge_m3_s);
    }
    for s in &st.speleothems {
        fp.f64(s.stalactite_length_m())
            .f64(s.stalagmite_height_m())
            .f64(s.stalagmite_radius_m());
    }
    fp.u64(sim.state_hash());
    fp.finish()
}

fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(sim) = build_and_step(scenario, seed, steps) else {
        return 0;
    };
    fingerprint_sim(&sim)
}

fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut sim) = build_and_step(scenario, seed, steps) else {
        return 0;
    };
    replay_check(&mut sim, Seconds(DET_DT_SECONDS), k, fingerprint_sim).unwrap_or(0)
}

/// Builds a seeded coupled aquifer, karst, and speleothem simulation, advances
/// it `steps` fixed steps, and returns its canonical FNV-1a 64 fingerprint.
#[no_mangle]
pub extern "C" fn groundwater_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    probe(scenario, seed, steps)
}

/// Runs to `steps`, snapshots, advances `k` steps, restores, advances `k`
/// steps again, and returns the second fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn groundwater_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    replay(scenario, seed, steps, k)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Native groundwater probe and snapshot-replay fingerprints match `determinism.toml`.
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
