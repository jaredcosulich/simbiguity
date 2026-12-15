//! Determinism probe, snapshot-replay verification, and state fingerprinting
//! for `simbiguity-locomotion-wasm`.

use simbiguity_core::determinism::replay_check;
use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_locomotion::Animal;

const DT: Seconds = Seconds(1.0 / 60.0);

fn build_sim(scenario: u32, seed: u32) -> Animal {
    let mut animal = if scenario == 0 {
        let mut a = Animal::horse(u64::from(seed));
        a.set_target_speed(3.8);
        a
    } else {
        let mut a = Animal::human(u64::from(seed));
        a.set_target_speed(2.4);
        a
    };
    <Animal as Simulation>::step(&mut animal, DT);
    animal
}

pub(crate) fn fingerprint_animal(animal: &Animal) -> u64 {
    let st = <Animal as Simulation>::state(animal);
    let mut fp = Fingerprint::new();
    fp.f64s(&[
        st.time,
        st.position.x,
        st.position.y,
        st.position.z,
        st.velocity.x,
        st.velocity.y,
        st.velocity.z,
        st.speed,
        st.froude_number,
        st.duty_factor,
        st.stride_frequency_hz,
        st.pitch_rad,
    ])
    .usize(st.leg_count);
    for i in 0..st.leg_count {
        let fc = &st.foot_contacts[i];
        let la = &st.leg_angles[i];
        fp.u8(u8::from(fc.in_contact))
            .f64s(&[fc.phase, la.hip_rad, la.knee_rad]);
    }
    fp.finish()
}

pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let mut sim = build_sim(scenario, seed);
    for _ in 0..steps {
        <Animal as Simulation>::step(&mut sim, DT);
    }
    fingerprint_animal(&sim)
}

pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let mut sim = build_sim(scenario, seed);
    for _ in 0..steps {
        <Animal as Simulation>::step(&mut sim, DT);
    }
    replay_check(&mut sim, DT, k, fingerprint_animal).unwrap_or(0)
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
