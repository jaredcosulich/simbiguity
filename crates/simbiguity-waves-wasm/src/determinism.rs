//! Determinism probe, snapshot-replay verification, and golden-hash test for
//! `simbiguity-waves-wasm`.

use simbiguity_core::determinism::replay_check;
use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_waves::{StringParams, Tank, WaveString};

const DT_VAL: f64 = 1.0 / 16_384.0;
const DT: Seconds = Seconds(DT_VAL);

fn build_sim(scenario: u32, seed: u32) -> Option<WaveString> {
    let params = StringParams {
        length: 0.65,
        wave_speed: 130.0,
        damping: if scenario == 1 { 0.0 } else { 1.2 },
        segments: 64,
        dt: DT_VAL,
        ..StringParams::default()
    };
    let mut sim = WaveString::new(params).ok()?;
    let pos = (0.2 + f64::from(seed % 5) * 0.1) * params.length;
    sim.pluck(pos, 0.005);
    Some(sim)
}

pub(crate) fn fingerprint_line(displacement: &[f64], scale: f64) -> u64 {
    let mut fp = Fingerprint::new();
    fp.f64(scale).usize(displacement.len()).f64s(displacement);
    fp.finish()
}

pub(crate) fn fingerprint_tank(tank: &Tank) -> u64 {
    let mut fp = Fingerprint::new();
    let field = tank.field();
    fp.u64(tank.steps())
        .f64(tank.time())
        .usize(field.len())
        .f64s(field);
    fp.finish()
}

fn fingerprint_sim(sim: &WaveString) -> u64 {
    let line = sim.line();
    let disp = line.displacement();
    let mut fp = Fingerprint::new();
    fp.f64(line.time()).usize(disp.len()).f64s(disp);
    fp.finish()
}

pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    fingerprint_sim(&sim)
}

pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    replay_check(&mut sim, DT, k, fingerprint_sim).unwrap_or(0)
}

/// Deterministic probe: builds scenario `scenario` from `seed`, steps it
/// `steps` times, and returns the 64-bit FNV-1a state fingerprint.
#[no_mangle]
pub extern "C" fn waves_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    probe(scenario, seed, steps)
}

/// Deterministic snapshot-replay check: builds scenario `scenario` from `seed`,
/// steps it `steps` times, snapshots, steps `k` times, restores, steps `k`
/// times again, and returns the matching fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn waves_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    replay(scenario, seed, steps, k)
}

/// Deterministic 64-bit FNV-1a fingerprint of string, pipe, or tank handle
/// `h`'s simulation state, or `0` for an invalid handle.
#[no_mangle]
pub extern "C" fn waves_fingerprint(h: u32) -> u64 {
    crate::with_session(
        h,
        || 0,
        |s| match s {
            crate::Session::Line(l) => fingerprint_line(l.instrument.displacement(), l.scale),
            crate::Session::Tank(t) => fingerprint_tank(&t.tank),
        },
    )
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
