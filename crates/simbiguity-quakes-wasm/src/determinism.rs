//! Canonical determinism probe and snapshot-replay verification for
//! `simbiguity-quakes`.

use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_quakes::{BkConfig, Fault, FaultStateKind, OfcConfig};

const DT: Seconds = Seconds(0.25);

fn build_sim(scenario: u32, seed: u32) -> Option<Fault> {
    if scenario == 0 {
        let cfg = OfcConfig {
            width: 12,
            height: 12,
            alpha: 0.20,
            loading_rate: 1.0,
            max_catalog_events: 256,
            ..OfcConfig::default()
        };
        Fault::ofc(cfg, u64::from(seed)).ok()
    } else {
        let cfg = BkConfig {
            count: 10,
            driver_velocity: 0.4,
            ..BkConfig::default()
        };
        Fault::burridge_knopoff(cfg, u64::from(seed)).ok()
    }
}

fn fingerprint_sim(sim: &Fault) -> u64 {
    let st = sim.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.time_s).usize(st.event_count);
    match &st.kind {
        FaultStateKind::Ofc(ofc) => {
            fp.u64(ofc.total_events)
                .f64(ofc.cumulative_drive_stress)
                .f64s(&ofc.stress);
        }
        FaultStateKind::BurridgeKnopoff(bk) => {
            fp.u64(bk.total_events)
                .f64(bk.driver_pos)
                .f64s(&bk.positions)
                .f64s(&bk.velocities);
        }
        FaultStateKind::SingleBlock(sb) => {
            fp.f64(sb.block_pos).f64(sb.block_vel).f64(sb.driver_pos);
        }
    }
    fp.finish()
}

/// Steps the fault simulation `steps` times and returns its 64-bit fingerprint.
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    fingerprint_sim(&sim)
}

/// Steps the fault simulation `steps` times, verifies `Snapshot` replay across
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
    /// Verifies native quakes determinism probe and snapshot replay against `determinism.toml`.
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
