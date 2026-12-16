//! # Flocks quickstart: solitary starling inertial flight and snapshot replay
//!
//! Steps a single starling (`Flock::single`) with no neighbours, wind, or
//! predator at `v = (12.5, 0, 0) m/s` from `(-20, 26, 0) m` for `2.0 s`
//! (60 steps of `1/30 s`), verifying the textbook constant-velocity position
//! `x(2 s) = (-20 + 25, 26, 0) = (5, 26, 0) m`, unit polarization `φ = 1.0`,
//! and bit-exact [`Snapshot`] restore/replay from `t = 1.0 s`.
//!
//! Reuses the worked-example checks from `tests::single_bird_flies_straight`
//! and `tests::snapshot_restore_replays_identically`.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-flocks --example flocks_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_flocks::{Bounds, Flock, FlockError, Species};
use simbiguity_math::Vec3;

struct Quickstart {
    final_position: Vec3,
    final_velocity: Vec3,
    expected_position: Vec3,
    expected_velocity: Vec3,
    order_parameter: f64,
    replay_position_error: f64,
}

fn run() -> Result<Quickstart, FlockError> {
    let start_pos = Vec3::new(-20.0, 26.0, 0.0);
    let velocity = Vec3::new(12.5, 0.0, 0.0);
    let mut flock = Flock::single(
        Species::starling(),
        start_pos,
        velocity,
        Bounds::murmuration(),
        1,
    )?;

    let dt = 1.0 / 30.0;
    for _ in 0..30 {
        flock.step(Seconds(dt));
    }
    let midpoint = flock.snapshot();
    for _ in 0..30 {
        flock.step(Seconds(dt));
    }

    let boid = flock.state().boids[0];
    let final_position = boid.position;
    let final_velocity = boid.velocity;
    let order_parameter = flock.order_parameter();

    flock.restore(&midpoint);
    for _ in 0..30 {
        flock.step(Seconds(dt));
    }
    let replay_position_error = (flock.state().boids[0].position - final_position).length();

    Ok(Quickstart {
        final_position,
        final_velocity,
        expected_position: start_pos + velocity * 2.0,
        expected_velocity: velocity,
        order_parameter,
        replay_position_error,
    })
}

fn main() -> Result<(), FlockError> {
    let q = run()?;
    println!("Solitary starling in open murmuration bounds: 2.0 s at 12.5 m/s along +X");
    println!(
        "  final position:  ({:.3}, {:.3}, {:.3}) m (textbook ({:.3}, {:.3}, {:.3}) m)",
        q.final_position.x,
        q.final_position.y,
        q.final_position.z,
        q.expected_position.x,
        q.expected_position.y,
        q.expected_position.z,
    );
    println!(
        "  final velocity:  ({:.3}, {:.3}, {:.3}) m/s (textbook ({:.3}, {:.3}, {:.3}) m/s)",
        q.final_velocity.x,
        q.final_velocity.y,
        q.final_velocity.z,
        q.expected_velocity.x,
        q.expected_velocity.y,
        q.expected_velocity.z,
    );
    println!(
        "  polarization:    {:.6} (textbook 1.000000)",
        q.order_parameter
    );
    println!(
        "  snapshot replay: {:.3e} m error from t = 1.0 s restore",
        q.replay_position_error
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A solitary starling with no neighbours, wind, or predator flies dead
    /// straight from (-20, 26, 0) m to (5, 26, 0) m in 2 s at 12.5 m/s with
    /// polarization 1.0, and replays bit-identically from a mid-flight snapshot.
    #[test]
    fn solitary_starling_flies_straight_and_replays_from_snapshot() {
        let q = run().expect("single starling quickstart parameters are valid");
        assert!(
            (q.final_position - q.expected_position).length() < 1e-9,
            "position = {:?}",
            q.final_position
        );
        assert!(
            (q.final_velocity - q.expected_velocity).length() < 1e-12,
            "velocity = {:?}",
            q.final_velocity
        );
        assert!(
            (q.order_parameter - 1.0).abs() < 1e-12,
            "order = {}",
            q.order_parameter
        );
        assert_eq!(q.replay_position_error, 0.0);
    }
}
