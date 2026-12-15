//! Canonical determinism probe and snapshot-replay verification for
//! `simbiguity-aurora`.

use simbiguity_aurora::{AuroraConfig, AuroraCurtainSim, AuroraInput};
use simbiguity_core::{Fingerprint, Seconds, Simulation};

const DT: Seconds = Seconds(0.1);

fn build_sim(scenario: u32, seed: u32) -> Option<AuroraCurtainSim> {
    let (kp_index, electron_energy_kev, shear_rate) = match scenario {
        0 => (3.5, 3.0, 0.55),
        1 => (7.0, 8.0, 0.95),
        _ => (1.5, 1.2, 0.35),
    };
    let config = AuroraConfig {
        ray_count: 32,
        kp_index,
        electron_energy_kev,
        shear_rate,
        span: 100.0,
        seed: u64::from(seed),
    };
    let mut sim = AuroraCurtainSim::new(config).ok()?;
    if scenario == 1 {
        sim.apply(AuroraInput::TriggerSubstormPulse(1.0));
    }
    Some(sim)
}

fn fingerprint_sim(sim: &AuroraCurtainSim) -> u64 {
    let st = sim.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.time_s)
        .f64(st.kp_index)
        .f64(st.electron_energy_kev)
        .f64(st.shear_rate)
        .f64(st.substorm_pulse);
    for r in &st.rays {
        fp.f64(r.x)
            .f64(r.z)
            .f64(r.vx)
            .f64(r.vz)
            .f64(r.flux)
            .f64(r.alfven_phase)
            .f64(r.fold_curl);
    }
    fp.finish()
}

/// Steps the aurora curtain simulation `steps` times and returns its 64-bit fingerprint.
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    fingerprint_sim(&sim)
}

/// Steps the aurora curtain simulation `steps` times, verifies `Snapshot` replay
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
    /// Verifies native aurora determinism probe and snapshot replay against `determinism.toml`.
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
