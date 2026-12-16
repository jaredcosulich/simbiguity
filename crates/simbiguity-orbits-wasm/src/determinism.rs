//! Unified determinism contract for `simbiguity-orbits-wasm`.

use simbiguity_core::determinism::{replay_check, Fingerprint};
use simbiguity_core::{Rng, Seconds, Simulation};
use simbiguity_math::Vec3;
use simbiguity_orbits::{System, AU, DAY};

const DET_DT_SECONDS: f64 = 0.5 * DAY;

#[inline(never)]
fn build_and_step(scenario: u32, seed: u32, steps: u32) -> Option<System> {
    let mut sys = if scenario % 2 == 0 {
        System::solar_system_j2000()
    } else {
        System::outer_solar_system_with_pluto_j2000()
    };
    let mut rng = Rng::new(u64::from(seed).wrapping_add(1));
    if scenario % 2 == 0 {
        // Seed 8 massless test particles near Jupiter with seed-driven offsets.
        let jup = *sys.bodies().get(5)?;
        for _ in 0..8 {
            let dr = Vec3::new(rng.normal(), rng.normal(), rng.normal() * 0.2) * (0.04 * AU);
            let dv = Vec3::new(rng.normal(), rng.normal(), rng.normal() * 0.1) * 80.0;
            sys.add_test_particle(jup.pos + dr, jup.vel + dv).ok()?;
        }
    }
    for _ in 0..steps {
        sys.step(Seconds(DET_DT_SECONDS));
    }
    Some(sys)
}

#[inline(never)]
fn fingerprint_system(sys: &System) -> u64 {
    let st = sys.state();
    let mut fp = Fingerprint::new();
    fp.f64(st.time_s).u64(st.steps);
    for b in &st.bodies {
        fp.f64(b.gm)
            .f64(b.pos.x)
            .f64(b.pos.y)
            .f64(b.pos.z)
            .f64(b.vel.x)
            .f64(b.vel.y)
            .f64(b.vel.z);
    }
    for p in &st.particles {
        fp.f64(p.pos.x)
            .f64(p.pos.y)
            .f64(p.pos.z)
            .f64(p.vel.x)
            .f64(p.vel.y)
            .f64(p.vel.z);
    }
    fp.u64(sys.fingerprint());
    fp.finish()
}

fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(sys) = build_and_step(scenario, seed, steps) else {
        return 0;
    };
    fingerprint_system(&sys)
}

fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut sys) = build_and_step(scenario, seed, steps) else {
        return 0;
    };
    replay_check(&mut sys, Seconds(DET_DT_SECONDS), k, fingerprint_system).unwrap_or(0)
}

/// Builds a seeded J2000 solar-system n-body simulation, advances it `steps`
/// fixed half-day Yoshida4 steps, and returns its canonical FNV-1a 64
/// fingerprint.
#[no_mangle]
pub extern "C" fn orbits_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    probe(scenario, seed, steps)
}

/// Runs to `steps`, snapshots, advances `k` steps, restores, advances `k`
/// steps again, and returns the second fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn orbits_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    replay(scenario, seed, steps, k)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Native orbits probe and snapshot-replay fingerprints match `determinism.toml`.
    #[test]
    fn determinism_golden_matches() {
        simbiguity_core::determinism::check_golden(
            include_str!("../determinism.toml"),
            probe,
            replay,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }
}
