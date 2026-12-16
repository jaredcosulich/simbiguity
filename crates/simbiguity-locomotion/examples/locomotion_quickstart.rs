//! # Locomotion quickstart: inverted-pendulum walk ceiling, pigeon stall speed, and stepped human
//!
//! Evaluates Alexander's inverted-pendulum walking ceiling
//! `v_max = sqrt(g * L) ≈ 2.971 m/s` at `L = 0.9 m` (citing
//! `inverted_pendulum_max_walk_speed` in `tests/acceptance.rs`) and the rock
//! pigeon minimum flight speed `V_min ≈ 8.44 m/s` for `m = 0.40 kg`,
//! `S = 0.060 m²`, `C_L,max = 1.5` (citing `pigeon_minimum_flight_speed` in
//! `tests/acceptance.rs`), then steps an `Animal::human` walker through 1 s
//! via `Simulation::step` and takes a `Snapshot` (mirroring
//! `walking_duty_factor_above_half`).
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-locomotion --example locomotion_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_locomotion::{
    max_walk_speed, minimum_flight_speed, Animal, AnimalInput, Gait, LocomotionError,
    AIR_DENSITY_SEA_LEVEL, GRAVITY,
};

struct Quickstart {
    v_walk_max_m_s: f64,
    v_pigeon_min_m_s: f64,
    human_gait: Gait,
    human_duty_factor: f64,
    human_distance_m: f64,
}

fn run() -> Result<Quickstart, LocomotionError> {
    let v_walk_max_m_s = max_walk_speed(0.9, GRAVITY)?;
    let v_pigeon_min_m_s = minimum_flight_speed(0.40, 0.060, 1.5, AIR_DENSITY_SEA_LEVEL, GRAVITY);

    let mut human = Animal::human(42);
    human.apply(AnimalInput::SetTargetSpeed(1.35));
    let dt = Seconds::from_hz(60.0);
    for _ in 0..60 {
        Simulation::step(&mut human, dt);
    }
    let snap = human.snapshot();
    let state = snap.state();

    Ok(Quickstart {
        v_walk_max_m_s,
        v_pigeon_min_m_s,
        human_gait: state.gait,
        human_duty_factor: state.duty_factor,
        human_distance_m: state.position.x,
    })
}

fn main() -> Result<(), LocomotionError> {
    let q = run()?;
    println!("Biomechanics ceilings & stepped human walk");
    println!(
        "  inverted-pendulum v_max (L = 0.9 m): {:.3} m/s (textbook sqrt(g*L) = 2.971 m/s)",
        q.v_walk_max_m_s
    );
    println!(
        "  pigeon minimum flight speed V_min:   {:.3} m/s (textbook 8.44 m/s)",
        q.v_pigeon_min_m_s
    );
    println!(
        "  human walk (1 s at 1.35 m/s):        gait = {:?}, duty factor = {:.3} (> 0.5), x = {:.3} m",
        q.human_gait, q.human_duty_factor, q.human_distance_m
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The inverted-pendulum ceiling at `L = 0.9 m` is `2.971 ± 0.005 m/s`, a
    /// rock pigeon stalls below `8.44 ± 0.01 m/s`, and a stepped human walking
    /// at `1.35 m/s` stays in `Gait::Walk` with duty factor strictly above 0.5.
    #[test]
    fn pendulum_ceiling_pigeon_stall_and_walking_human() {
        let q = run().expect("locomotion quickstart parameters are valid");
        assert!(
            (q.v_walk_max_m_s - 2.971).abs() <= 0.005,
            "v_walk_max_m_s = {}",
            q.v_walk_max_m_s
        );
        assert!(
            (q.v_pigeon_min_m_s - 8.44).abs() <= 0.01,
            "v_pigeon_min_m_s = {}",
            q.v_pigeon_min_m_s
        );
        assert_eq!(q.human_gait, Gait::Walk);
        assert!(
            q.human_duty_factor > 0.5,
            "human_duty_factor = {}",
            q.human_duty_factor
        );
        assert!(
            q.human_distance_m > 0.5,
            "human_distance_m = {}",
            q.human_distance_m
        );
    }
}
