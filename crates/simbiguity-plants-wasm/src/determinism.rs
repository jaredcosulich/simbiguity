//! Determinism probe, snapshot-replay verification, and golden-hash test for
//! `simbiguity-plants-wasm`.

use simbiguity_core::determinism::replay_check;
use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_math::Vec3;
use simbiguity_plants::{Plant, PlantInput, Species};

const DT: Seconds = Seconds(1.0);

fn build_sim(scenario: u32, seed: u32) -> Option<Plant> {
    let species = if scenario == 1 {
        Species::birch()
    } else {
        Species::oak()
    };
    let mut plant = Plant::new(species, u64::from(seed)).ok()?;
    plant.apply(PlantInput::SetLightDirection(Vec3::new(0.25, 0.94, 0.22)));
    Some(plant)
}

pub(crate) fn fingerprint_plant(plant: &Plant) -> u64 {
    let st = plant.state();
    let mut fp = Fingerprint::new();
    fp.u32(st.age_years)
        .f64(st.day_of_year)
        .f64(st.temperature_c)
        .f64(st.height_m)
        .f64(st.crown_width_m)
        .usize(st.branch_count)
        .usize(st.leaf_count);
    for b in plant.branches() {
        fp.usize(b.id)
            .f64(b.start.x)
            .f64(b.start.y)
            .f64(b.start.z)
            .f64(b.end.x)
            .f64(b.end.y)
            .f64(b.end.z)
            .f64(b.radius)
            .u32(b.order)
            .f64(b.exposure);
    }
    for l in plant.leaves() {
        fp.f64(l.position.x)
            .f64(l.position.y)
            .f64(l.position.z)
            .f64(l.scale)
            .f32s(&l.color);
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
    fingerprint_plant(&sim)
}

pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    replay_check(&mut sim, DT, k, fingerprint_plant).unwrap_or(0)
}

/// Deterministic probe: builds scenario `scenario` from `seed`, steps it
/// `steps` times, and returns the 64-bit FNV-1a state fingerprint.
#[no_mangle]
pub extern "C" fn plants_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    probe(scenario, seed, steps)
}

/// Deterministic snapshot-replay check: builds scenario `scenario` from `seed`,
/// steps it `steps` times, snapshots, steps `k` times, restores, steps `k`
/// times again, and returns the matching fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn plants_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    replay(scenario, seed, steps, k)
}

/// Deterministic 64-bit FNV-1a fingerprint of garden handle `h`'s focal plant
/// state, or `0` for an invalid handle.
#[no_mangle]
pub extern "C" fn plants_fingerprint(h: u32) -> u64 {
    if h == 0 {
        return 0;
    }
    crate::SLOTS.with(|slots| {
        let slots = slots.borrow();
        match slots.get((h - 1) as usize).and_then(Option::as_ref) {
            Some(view) => fingerprint_plant(&view.plant),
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
