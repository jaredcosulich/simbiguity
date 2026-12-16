//! Canonical determinism probe and snapshot-replay verification for
//! `simbiguity-rivers`.

use simbiguity_core::{Fingerprint, Rng, Seconds, Simulation};
use simbiguity_rivers::{Boundary, RiverField};

const DT: Seconds = Seconds(0.25);

fn build_sim(scenario: u32, seed: u32) -> Option<RiverField> {
    let w = 16usize;
    let h = 12usize;
    let mut rng = Rng::new(u64::from(seed));
    let mut bed = vec![0.0; w * h];
    for iz in 0..h {
        let dz = iz as f64 - 5.5;
        for ix in 0..w {
            let slope = (w - 1 - ix) as f64 * 0.15;
            bed[iz * w + ix] = slope + 0.06 * dz * dz + rng.range(-0.02, 0.02);
        }
    }

    let manning_n = if scenario == 0 { 0.035 } else { 0.05 };
    let mut sim = RiverField::new(w, h, &bed, 2.0, manning_n)
        .ok()?
        .with_seed(u64::from(seed));
    sim.set_boundaries(
        Boundary::Closed,
        Boundary::Open,
        Boundary::Closed,
        Boundary::Closed,
    );
    for iz in 0..h {
        for ix in 0..4 {
            sim.set_depth(ix, iz, 0.8).ok()?;
        }
    }
    sim.add_source(1, 6, 4.0).ok()?;
    Some(sim)
}

fn fingerprint_sim(sim: &RiverField) -> u64 {
    let st = sim.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.time())
        .f64s(st.depth())
        .f64s(st.hu())
        .f64s(st.hv());
    fp.finish()
}

/// Steps the shallow-water river field `steps` times and returns its 64-bit fingerprint.
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    fingerprint_sim(&sim)
}

/// Steps the shallow-water river field `steps` times, verifies `Snapshot` replay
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
    /// Verifies native rivers determinism probe and snapshot replay against `determinism.toml`.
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
