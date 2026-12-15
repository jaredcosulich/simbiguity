//! Canonical determinism probe and snapshot-replay verification for
//! `simbiguity-lava`.

use simbiguity_core::{Fingerprint, Rng, Seconds, Simulation};
use simbiguity_lava::{Boundary, LavaFlow, LavaKind};

const DT: Seconds = Seconds(2.0);

fn build_sim(scenario: u32, seed: u32) -> Option<LavaFlow> {
    let w = 16usize;
    let h = 12usize;
    let mut rng = Rng::new(u64::from(seed));
    let mut bed = vec![0.0; w * h];
    for iz in 0..h {
        let dz = iz as f64 - 5.5;
        for ix in 0..w {
            let slope = (w - 1 - ix) as f64 * 1.4;
            bed[iz * w + ix] = slope + 0.18 * dz * dz + rng.range(-0.08, 0.08);
        }
    }

    let kind = if scenario == 0 {
        LavaKind::Basalt
    } else {
        LavaKind::Andesite
    };
    let mut sim = LavaFlow::new(w, h, &bed, 8.0, kind)
        .ok()?
        .with_seed(u64::from(seed))
        .with_boundary(Boundary::Open);
    let temp = kind.params().eruption_temp;
    sim.set_vent(2, 6, 18.0, temp).ok()?;
    Some(sim)
}

fn fingerprint_sim(sim: &LavaFlow) -> u64 {
    let st = sim.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.time())
        .f64s(st.thickness())
        .f64s(st.temperature())
        .f64s(st.crust());
    fp.finish()
}

/// Steps the lava flow simulation `steps` times and returns its 64-bit fingerprint.
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    fingerprint_sim(&sim)
}

/// Steps the lava flow simulation `steps` times, verifies `Snapshot` replay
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
    /// Verifies native lava determinism probe and snapshot replay against `determinism.toml`.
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
