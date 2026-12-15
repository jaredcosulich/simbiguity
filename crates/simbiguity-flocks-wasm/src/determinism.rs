//! Determinism probe, snapshot-replay verification, and state fingerprinting
//! for `simbiguity-flocks-wasm`.

use simbiguity_core::determinism::replay_check;
use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_flocks::{Bounds, Flock, Species};

const DT: Seconds = Seconds(1.0 / 60.0);

fn build_sim(scenario: u32, seed: u32) -> Option<Flock> {
    let (species, bounds) = if scenario == 0 {
        (Species::starling(), Bounds::murmuration())
    } else {
        (Species::sardine(), Bounds::school())
    };
    Flock::new(species, 16, bounds, u64::from(seed)).ok()
}

use crate::view::{Engine, FlocksView};

pub(crate) fn fingerprint_flock(flock: &Flock) -> u64 {
    let st = flock.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.time).u64(st.steps).usize(st.boids.len());
    for b in &st.boids {
        fp.f64(b.position.x)
            .f64(b.position.y)
            .f64(b.position.z)
            .f64(b.velocity.x)
            .f64(b.velocity.y)
            .f64(b.velocity.z)
            .f64(b.bank_rad)
            .f64(b.agitation);
    }
    fp.f64(st.predator.position.x)
        .f64(st.predator.position.y)
        .f64(st.predator.position.z);
    fp.finish()
}

pub(crate) fn fingerprint_view(view: &FlocksView) -> u64 {
    let mut fp = Fingerprint::new();
    fp.f64(view.elapsed_s).u64(view.step_count);
    match &view.engine {
        Engine::Boids(flock) => {
            fp.u32(0).u64(fingerprint_flock(flock));
        }
        Engine::Vicsek(sim) => {
            let st = sim.state();
            fp.u32(1)
                .u64(st.steps)
                .f64(st.order_parameter)
                .usize(st.agents.len());
            for a in &st.agents {
                fp.f64(a.x).f64(a.y).f64(a.theta);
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
    fingerprint_flock(&sim)
}

pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    replay_check(&mut sim, DT, k, fingerprint_flock).unwrap_or(0)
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
