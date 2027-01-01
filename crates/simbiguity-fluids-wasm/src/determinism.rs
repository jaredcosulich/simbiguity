//! Determinism probe, snapshot-replay verification, and state fingerprinting
//! for `simbiguity-fluids-wasm`.

use simbiguity_core::determinism::replay_check;
use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_fluids::{Emitter, Fluid, FluidInput, FluidParams, Liquid};

const DT_S: f64 = 0.02;
const DT: Seconds = Seconds(DT_S);

fn build_sim(scenario: u32, seed: u32) -> Option<Fluid> {
    let mut params = FluidParams::air(8, 8, 1, 0.05, DT_S);
    params.seed = u64::from(seed);
    params.vorticity = 1.5;
    params.pressure_tolerance = 1e-6;
    params.max_iterations = 64;
    let mut fluid = Fluid::new(params).ok()?;
    let temperature = if scenario == 0 { 260.0 } else { 320.0 };
    fluid.apply(FluidInput::AddEmitter(Emitter {
        centre: [0.2, 0.08, 0.025],
        radius: 0.05,
        smoke_rate: 4.0,
        temperature,
        velocity: [0.0, 0.35, 0.0],
        jitter: 0.05,
    }));
    Some(fluid)
}

pub(crate) fn fingerprint_fluid(fluid: &Fluid) -> u64 {
    let st = fluid.fields();
    let mut fp = Fingerprint::new();
    fp.f64(st.time)
        .u64(st.steps)
        .f64s(&st.u[0])
        .f64s(&st.u[1])
        .f64s(&st.u[2])
        .f64s(&st.smoke)
        .f64s(&st.temperature)
        .f64s(&st.pressure);
    fp.finish()
}

pub(crate) fn fingerprint_liquid(liquid: &Liquid) -> u64 {
    let st = liquid.fields();
    let mut fp = Fingerprint::new();
    fp.f64(st.time)
        .u64(st.steps)
        .usize(st.particles.len())
        .f64s(&st.u[0])
        .f64s(&st.u[1])
        .f64s(&st.u[2])
        .f64s(&st.pressure);
    for p in &st.particles {
        fp.f64s(&p.position).f64s(&p.velocity);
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
    fingerprint_fluid(&sim)
}

pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    replay_check(&mut sim, DT, k, fingerprint_fluid).unwrap_or(0)
}

/// Runs determinism scenario `scenario` with `seed` for `steps` fixed steps
/// and returns its FNV-1a 64-bit state fingerprint.
#[no_mangle]
pub extern "C" fn fluids_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    probe(scenario, seed, steps)
}

/// Runs determinism scenario `scenario` with `seed` for `steps` steps, then
/// verifies snapshot/restore replay over `k` additional steps (returning `0`
/// on mismatch).
#[no_mangle]
pub extern "C" fn fluids_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    replay(scenario, seed, steps, k)
}

/// Returns the FNV-1a 64-bit state fingerprint of fluid session `h` (room,
/// tank, or pool), or `0` for an invalid or freed handle.
#[no_mangle]
pub extern "C" fn fluids_fingerprint(h: u32) -> u64 {
    if h == 0 {
        return 0;
    }
    crate::with_slots_ref(
        |slots| match slots.get((h - 1) as usize).and_then(Option::as_ref) {
            Some(slot) => match &slot.session {
                crate::Session::Room(r) => fingerprint_fluid(&r.fluid),
                crate::Session::Tank(t) => fingerprint_fluid(&t.fluid),
                crate::Session::Pool(p) => fingerprint_liquid(&p.liquid),
                crate::Session::Surface(v) => fingerprint_liquid(&v.liquid),
            },
            None => 0,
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

    /// Required acceptance test `fluids_state_hash_unchanged`:
    /// verifies the committed 64-bit FNV-1a fluid state hash (`determinism.toml`)
    /// and snapshot-replay parity remain bit-identical after all solver
    /// optimizations (0 diff).
    #[test]
    fn fluids_state_hash_unchanged() {
        simbiguity_core::determinism::check_golden(
            include_str!("../determinism.toml"),
            super::probe,
            super::replay,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let fp = super::fluids_det_probe(0, 1, 8);
        assert_eq!(fp, 10_410_605_048_409_439_277u64);
        let fp12 = super::fluids_det_probe(0, 1, 12);
        assert_eq!(super::fluids_det_replay(0, 1, 8, 4), fp12);
        assert_eq!(super::fluids_fingerprint(0), 0);
    }
}
