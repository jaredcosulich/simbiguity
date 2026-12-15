//! Canonical determinism probe and snapshot-replay verification for
//! `simbiguity-aeolian`.

use simbiguity_aeolian::{DuneField, GrainMaterial};
use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_math::Vec2;

const DT: Seconds = Seconds(1800.0);

fn build_sim(scenario: u32, seed: u32) -> Option<DuneField> {
    let nx = 16usize;
    let nz = 12usize;
    let mut heights = vec![0.0; nx * nz];
    let cx = (nx as f64 - 1.0) * 0.5;
    let cz = (nz as f64 - 1.0) * 0.5;
    for iz in 0..nz {
        for ix in 0..nx {
            let dx = (ix as f64 - cx) / 5.0;
            let dz = (iz as f64 - cz) / 4.0;
            let mound = (1.0 - (dx * dx + dz * dz)).max(0.0);
            heights[iz * nx + ix] = 0.6 + 1.4 * mound;
        }
    }

    let material = match scenario {
        0 => GrainMaterial::sand(),
        1 => GrainMaterial::fresh_snow(),
        _ => GrainMaterial::fine_sand(),
    };
    let mut sim = DuneField::new(nx, nz, &heights, 1.0, material)
        .ok()?
        .with_seed(u64::from(seed));
    sim.set_uniform_friction_velocity(0.45).ok()?;
    let dir = if scenario == 0 {
        Vec2::new(1.0, 0.0)
    } else {
        Vec2::new(1.0, 0.35)
    };
    sim.set_wind_direction(dir).ok()?;
    Some(sim)
}

fn fingerprint_sim(sim: &DuneField) -> u64 {
    let st = sim.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.elapsed_s)
        .f64(st.total_volume_m3)
        .f64(st.max_height_m)
        .f64(st.mean_flux_kg_m_s)
        .f64s(sim.sand_depths());
    fp.finish()
}

/// Steps the aeolian dune field `steps` times and returns its 64-bit fingerprint.
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    fingerprint_sim(&sim)
}

/// Steps the aeolian dune field `steps` times, verifies `Snapshot` replay across
/// `k` steps, and returns the post-replay fingerprint (or `0` on mismatch).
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
    /// Verifies native aeolian determinism probe and snapshot replay against `determinism.toml`.
    #[test]
    fn determinism_golden_matches() {
        let result = simbiguity_core::determinism::check_golden(
            include_str!("../determinism.toml"),
            super::probe,
            super::replay,
        );
        let mismatches = usize::from(result.is_err());
        assert_eq!(
            mismatches,
            0,
            "native probe/replay mismatches: {}",
            result.err().unwrap_or_default()
        );
    }
}
