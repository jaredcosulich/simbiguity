//! Determinism probe, snapshot-replay verification, and state fingerprinting
//! for `simbiguity-life-wasm`.

use simbiguity_core::determinism::replay_check;
use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_life::LotkaVolterra;

const DT: Seconds = Seconds(0.1);

fn build_sim(scenario: u32, seed: u32) -> Option<LotkaVolterra> {
    let base_prey = if scenario == 0 { 6.0 } else { 8.0 };
    let prey = base_prey + 0.05 * f64::from(seed % 20);
    LotkaVolterra::classic(prey, 1.8).ok()
}

use crate::view::{LifeView, SceneKind};

pub(crate) fn fingerprint_lv(sim: &LotkaVolterra) -> u64 {
    let st = sim.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.time).u64(st.steps).f64(st.prey).f64(st.predators);
    fp.finish()
}

pub(crate) fn fingerprint_view(view: &LifeView) -> u64 {
    let mut fp = Fingerprint::new();
    fp.u32(view.kind as u32).u64(view.seed);
    match view.kind {
        SceneKind::Cycles => {
            fp.u64(fingerprint_lv(&view.lv));
        }
        SceneKind::Garden => {
            fp.f64(view.garden.time())
                .f64(view.garden.aphids())
                .f64(view.garden.ladybirds())
                .f64(view.garden.birds());
        }
        SceneKind::Vines | SceneKind::Mendel => {
            fp.u32(view.cross_report.mode)
                .u64(view.cross_report.total)
                .u64(view.cross_report.seed)
                .f64(view.cross_report.chi2)
                .usize(view.cross_report.observed_counts.len());
            for &c in &view.cross_report.observed_counts {
                fp.u64(c);
            }
        }
        SceneKind::Daisyworld => {
            view.daisy.mix_fingerprint(&mut fp);
        }
        SceneKind::Spatial => {
            if let Some(sp) = view.spatial.as_ref() {
                sp.mix_fingerprint(&mut fp);
            }
        }
    }
    fp.finish()
}

pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    fingerprint_lv(&sim)
}

pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    replay_check(&mut sim, DT, k, fingerprint_lv).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    /// Native probe and snapshot-replay outputs match the committed golden
    /// fingerprints in `determinism.toml`.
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
