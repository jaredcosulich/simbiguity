//! Determinism probe, snapshot-replay verification, and state fingerprinting
//! for `simbiguity-chemistry-wasm`.

use simbiguity_chemistry::flames::{PARAFFIN_DENSITY, PARAFFIN_WAX};
use simbiguity_chemistry::{Flame, FlameInput};
use simbiguity_core::determinism::replay_check;
use simbiguity_core::{Fingerprint, Seconds, Simulation};

use crate::running::Running;

const DT: Seconds = Seconds(0.05);

fn build_sim(scenario: u32, seed: u32) -> Option<Flame> {
    let mut flame =
        Flame::candle(PARAFFIN_WAX, 0.10, 0.022, PARAFFIN_DENSITY, u64::from(seed)).ok()?;
    let air_speed = if scenario == 0 { 0.25 } else { 0.45 };
    flame.apply(FlameInput::AirSpeed(air_speed));
    Some(flame)
}

pub(crate) fn fingerprint_flame(flame: &Flame) -> u64 {
    let st = flame.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.time)
        .u8(u8::from(st.lit))
        .f64(st.fuel_left)
        .f64(st.wick_excess)
        .f64(st.burn_rate)
        .f64(st.heat_output)
        .f64(st.luminous_flux)
        .f64(st.colour_temperature)
        .f64(st.smoke_rate)
        .f64(st.lean)
        .f64(st.tip[0])
        .f64(st.tip[1]);
    fp.finish()
}

pub(crate) fn fingerprint_running(running: &Running) -> u64 {
    let mut fp = Fingerprint::new();
    match running {
        Running::Reactions(v) => {
            let st = v.scene().reactions.state();
            fp.u32(0)
                .f64(st.time)
                .usize(st.progress.len())
                .f64s(&st.progress)
                .f64(v.scene().condition());
        }
        Running::Flame(v) => {
            fp.u32(1).u64(fingerprint_flame(&v.scene().flame));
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
    fingerprint_flame(&sim)
}

pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    replay_check(&mut sim, DT, k, fingerprint_flame).unwrap_or(0)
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
