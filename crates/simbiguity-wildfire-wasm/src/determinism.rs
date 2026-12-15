//! Canonical determinism probe and snapshot-replay verification for
//! `simbiguity-wildfire`.

use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_wildfire::{CellBurnState, TerrainGrid, Wildfire};

const DT: Seconds = Seconds(4.0);

fn build_sim(scenario: u32, seed: u32) -> Option<Wildfire> {
    let (grid, fuel_code, wx, wz) = if scenario == 0 {
        (
            TerrainGrid::tilted_x(24, 24, 10.0, 0.15).ok()?,
            4u16,
            6.0,
            1.5,
        )
    } else {
        (TerrainGrid::flat(24, 24, 10.0).ok()?, 1u16, 4.5, 0.0)
    };
    let mut sim = Wildfire::uniform(grid, fuel_code, u64::from(seed)).ok()?;
    sim.set_dead_moisture(0.05).ok()?;
    sim.set_wind(wx, wz).ok()?;
    sim.ignite_cell(6, 12).ok()?;
    Some(sim)
}

fn fingerprint_sim(sim: &Wildfire) -> u64 {
    let st = sim.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.elapsed_s)
        .usize(st.burning_cells)
        .usize(st.burned_cells)
        .usize(st.spot_ignitions)
        .f64(st.affected_area_m2);
    for &b in sim.burn_states() {
        let code = match b {
            CellBurnState::Unburned => 0u8,
            CellBurnState::Burning => 1u8,
            CellBurnState::Burned => 2u8,
        };
        fp.u8(code);
    }
    fp.f64s(sim.arrival_times())
        .f64s(sim.intensity_map())
        .f64s(sim.flame_length_map());
    fp.finish()
}

/// Steps the wildfire simulation `steps` times and returns its 64-bit fingerprint.
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    fingerprint_sim(&sim)
}

/// Steps the wildfire simulation `steps` times, verifies `Snapshot` replay
/// across `k` steps, and returns the post-replay fingerprint (or `0` on mismatch).
pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    simbiguity_core::determinism::replay_check(&mut sim, DT, k, fingerprint_sim).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    /// Verifies native wildfire determinism probe and snapshot replay against `determinism.toml`.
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
