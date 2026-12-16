//! Determinism probe, snapshot-replay verification, and golden-hash test for
//! `simbiguity-physics-wasm`.

use simbiguity_core::determinism::replay_check;
use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_math::vec::Vec3;
use simbiguity_physics::World;

const DT: Seconds = Seconds(1.0 / 60.0);

fn build_sim(scenario: u32, seed: u32) -> Option<World> {
    let mut world = World::new();
    match scenario {
        1 => {
            world.setup_box_drop().ok()?;
        }
        _ => {
            let pivot = world
                .add_particle(1.0, Vec3::new(0.0, 5.0, 0.0), true)
                .ok()?;
            let bob = world
                .add_particle(1.0, Vec3::new(4.0, 5.0, 0.0), false)
                .ok()?;
            world.add_rod(pivot, bob, 4.0).ok()?;
            if let Some(p) = world.particles.get_mut(bob) {
                p.velocity = Vec3::new(0.0, f64::from(seed % 11) * 0.1, 0.0);
            }
        }
    }
    Some(world)
}

pub(crate) fn fingerprint_world(world: &World) -> u64 {
    let mut fp = Fingerprint::new();
    fp.f64(world.time).usize(world.particles.len());
    for p in &world.particles {
        fp.f64(p.position.x)
            .f64(p.position.y)
            .f64(p.position.z)
            .f64(p.velocity.x)
            .f64(p.velocity.y)
            .f64(p.velocity.z);
    }
    fp.usize(world.bodies.len());
    for b in &world.bodies {
        fp.f64(b.position.x)
            .f64(b.position.y)
            .f64(b.position.z)
            .f64(b.orientation.w)
            .f64(b.orientation.x)
            .f64(b.orientation.y)
            .f64(b.orientation.z)
            .f64(b.linear_velocity.x)
            .f64(b.linear_velocity.y)
            .f64(b.linear_velocity.z)
            .f64(b.angular_velocity.x)
            .f64(b.angular_velocity.y)
            .f64(b.angular_velocity.z);
    }
    fp.finish()
}

pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        Simulation::step(&mut sim, DT);
    }
    fingerprint_world(&sim)
}

pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        Simulation::step(&mut sim, DT);
    }
    replay_check(&mut sim, DT, k, fingerprint_world).unwrap_or(0)
}

/// Deterministic probe: builds scenario `scenario` from `seed`, steps it
/// `steps` times, and returns the 64-bit FNV-1a state fingerprint.
#[no_mangle]
pub extern "C" fn physics_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    probe(scenario, seed, steps)
}

/// Deterministic snapshot-replay check: builds scenario `scenario` from `seed`,
/// steps it `steps` times, snapshots, steps `k` times, restores, steps `k`
/// times again, and returns the matching fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn physics_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    replay(scenario, seed, steps, k)
}

/// Deterministic 64-bit FNV-1a fingerprint of session `h`'s physics world
/// state, or `0` for an invalid handle.
#[no_mangle]
pub extern "C" fn physics_fingerprint(h: u32) -> u64 {
    crate::SLOTS.with(|slots| {
        let slots = slots.borrow();
        match (h as usize)
            .checked_sub(1)
            .and_then(|i| slots.get(i))
            .and_then(Option::as_ref)
        {
            Some(session) => fingerprint_world(&session.world),
            None => 0,
        }
    })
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
