//! Canonical determinism probe and snapshot-replay verification for
//! `simbiguity-glaciers`.

use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_glaciers::{Glacier, GlacierInput, SECONDS_PER_YEAR};

const DT: Seconds = Seconds(SECONDS_PER_YEAR * 0.5);

fn build_sim(scenario: u32, seed: u32) -> Option<Glacier> {
    let w = 16usize;
    let h = 12usize;
    let mut bed = vec![0.0; w * h];
    let mut initial_h = vec![0.0; w * h];
    let cz = (h as f64 - 1.0) * 0.5;
    for iz in 0..h {
        let dz = (iz as f64 - cz) / cz;
        for ix in 0..w {
            let frac = ix as f64 / (w as f64 - 1.0);
            let z_bed = 3300.0 - 1100.0 * frac + 220.0 * dz * dz;
            let idx = iz * w + ix;
            bed[idx] = z_bed;
            if z_bed > 2750.0 {
                initial_h[idx] = ((z_bed - 2750.0) * 0.12).min(60.0);
            }
        }
    }

    let mut sim = Glacier::new(w, h, &bed, 150.0).ok()?;
    sim.set_seed(u64::from(seed));
    sim.set_thickness(&initial_h).ok()?;
    if scenario == 1 {
        sim.set_climate(2.0, 0.85).ok()?;
    } else {
        sim.set_climate(0.0, 1.0).ok()?;
    }
    sim.apply(GlacierInput::PerturbSnow { amplitude_m: 1.5 });
    Some(sim)
}

fn fingerprint_sim(sim: &Glacier) -> u64 {
    let mut fp = Fingerprint::new();
    fp.f64(sim.elapsed_seconds())
        .f64s(sim.thickness())
        .f64s(sim.abrasion_rate())
        .f64s(sim.basal_sliding());
    fp.finish()
}

/// Steps the glacier simulation `steps` times and returns its 64-bit fingerprint.
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    fingerprint_sim(&sim)
}

/// Steps the glacier simulation `steps` times, verifies `Snapshot` replay across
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
    /// Verifies native glaciers determinism probe and snapshot replay against `determinism.toml`.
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
