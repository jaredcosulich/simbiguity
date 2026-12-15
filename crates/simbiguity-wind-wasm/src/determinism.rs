//! Canonical determinism probe and snapshot-replay verification for
//! `simbiguity-wind`.

use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_math::Vec3;
use simbiguity_wind::WindField;

const DT: Seconds = Seconds(0.5);

fn build_sim(scenario: u32, seed: u32) -> Option<WindField> {
    let nx = 8usize;
    let nz = 8usize;
    let cell_size = 25.0;
    let cx = nx as f64 * 0.5 * cell_size;
    let cz = nz as f64 * 0.5 * cell_size;
    let mut heights = vec![0.0; nx * nz];
    for iz in 0..nz {
        for ix in 0..nx {
            let dx = (ix as f64 + 0.5) * cell_size - cx;
            let dz = (iz as f64 + 0.5) * cell_size - cz;
            let r2 = (dx * dx + dz * dz) / (70.0 * 70.0);
            heights[iz * nx + ix] = 30.0 / (1.0 + r2);
        }
    }
    let z0 = vec![if scenario == 0 { 0.03 } else { 0.35 }; nx * nz];
    let mut sim = WindField::with_layers(
        nx,
        nz,
        6,
        120.0,
        &heights,
        cell_size,
        &z0,
        None,
        u64::from(seed),
    )
    .ok()?;
    let (speed, from_deg) = if scenario == 0 {
        (10.0, 270.0)
    } else {
        (14.0, 215.0)
    };
    sim.set_mean_wind(speed, from_deg, 10.0).ok()?;
    Some(sim)
}

fn fingerprint_sim(sim: &WindField) -> u64 {
    let st = sim.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.elapsed_s)
        .f64(st.advection_m.x)
        .f64(st.advection_m.y)
        .f64(st.max_divergence);
    let (wx, wz) = sim.world_extent();
    for iz in 0..4 {
        for ix in 0..4 {
            let x = (ix as f64 + 0.5) * wx * 0.25;
            let z = (iz as f64 + 0.5) * wz * 0.25;
            let y = sim.terrain_height_at(x, z) + 10.0;
            let p = Vec3::new(x, y, z);
            let v = sim.wind_at(p);
            fp.f64(v.x).f64(v.y).f64(v.z).f64(sim.gust_envelope_at(p));
        }
    }
    fp.finish()
}

/// Steps the wind field simulation `steps` times and returns its 64-bit fingerprint.
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    fingerprint_sim(&sim)
}

/// Steps the wind field simulation `steps` times, verifies `Snapshot` replay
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
    /// Verifies native wind determinism probe and snapshot replay against `determinism.toml`.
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
