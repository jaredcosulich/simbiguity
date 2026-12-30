//! # Physics quickstart: free fall under Earth gravity
//!
//! Drops a 1 kg point mass from rest at `y = 10 m` under Earth gravity
//! (`g = 9.81 m/s²`), steps [`World`] for `t = 1.0 s` (60 fixed ticks of
//! `1/60 s`) via [`Simulation::step`] and [`Snapshot`], and verifies the
//! textbook kinematics:
//!
//! - distance fallen: `y = 0.5 * g * t² = 4.905 m`
//! - downward speed: `v = g * t = 9.81 m/s`
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-physics --example physics_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::Vec3;
use simbiguity_physics::{PhysicsError, World};

struct Quickstart {
    analytic_drop_m: f64,
    simulated_drop_m: f64,
    simulated_speed_mps: f64,
}

fn run() -> Result<Quickstart, PhysicsError> {
    let g = 9.81;
    let start_y = 10.0;
    let mut world = World::new();
    let ball = world.add_particle(1.0, Vec3::new(0.0, start_y, 0.0), false)?;

    for _ in 0..60 {
        Simulation::step(&mut world, Seconds(1.0 / 60.0));
    }
    let snap = Snapshot::snapshot(&world);
    let simulated_drop_m = start_y - snap.particles[ball.index()].position.y;
    let simulated_speed_mps = -snap.particles[ball.index()].velocity.y;

    Ok(Quickstart {
        analytic_drop_m: 0.5 * g,
        simulated_drop_m,
        simulated_speed_mps,
    })
}

fn main() -> Result<(), PhysicsError> {
    let q = run()?;
    println!("Free fall from rest for t = 1.0 s under g = 9.81 m/s^2");
    println!(
        "  distance fallen: {:.4} m   (textbook 0.5*g*t^2 = {:.4} m)",
        q.simulated_drop_m, q.analytic_drop_m
    );
    println!(
        "  downward speed:  {:.4} m/s (textbook g*t       = 9.8100 m/s)",
        q.simulated_speed_mps
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Falling from rest for 1 s under g = 9.81 m/s² drops exactly
    /// `0.5 * g * t² = 4.905 m` and reaches `9.81 m/s`; velocity Verlet
    /// integrates constant acceleration without truncation error.
    #[test]
    fn free_fall_one_second_drops_half_g() {
        let q = run().expect("free-fall world parameters are valid");
        assert!(
            (q.simulated_drop_m - q.analytic_drop_m).abs() < 1e-9,
            "simulated drop = {} m, expected {} m",
            q.simulated_drop_m,
            q.analytic_drop_m
        );
        assert!(
            (q.simulated_speed_mps - 9.81).abs() < 1e-9,
            "simulated speed = {} m/s",
            q.simulated_speed_mps
        );
    }
}
