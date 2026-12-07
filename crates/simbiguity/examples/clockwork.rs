//! # Clockwork: gears, a ratchet, a lever lock and a pendulum clock
//!
//! An old house is full of mechanisms. This example builds five of them
//! from rigid bodies, joints and couplings (`simbiguity::physics::mechanisms`)
//! and prints what each did next to the textbook answer:
//!
//! - a 21-tooth gear driving a 9-tooth one: 21/9 = 2⅓ turns per turn;
//! - a ratchet wound one turn, then held against 5 N·m trying to unwind it;
//! - a five-lever lock tried with the right key and a key cut 1 mm high
//!   at one step: the wrong key stops when the stump meets a lever;
//! - a balance: 0.2 kg at 0.3 m against 0.3 kg at 0.2 m;
//! - a seconds pendulum (0.994 m) driving an anchor escapement.
//!
//! The scenes are `simbiguity::physics::mechanism_scenes`, the same ones
//! the engine's tests check. Run it with:
//!
//! ```text
//! cargo run --release -p simbiguity --example clockwork
//! ```

use simbiguity::physics::error::PhysicsError;
use simbiguity::physics::mechanism_scenes::{
    clock_ticks, counterweighted_lever_acceleration, gear_pair_turns, keys, ratchet_holds, try_key,
};

fn main() -> Result<(), PhysicsError> {
    let gears = gear_pair_turns()?;
    println!("Gear pair 21:9");
    println!(
        "  driver {:.4} turns, follower {:.4} turns: {:.6} per turn (textbook 21/9 = {:.6})",
        gears.driver_turns,
        gears.follower_turns,
        gears.ratio(),
        21.0 / 9.0
    );

    let ratchet = ratchet_holds()?;
    println!("Ratchet, 20 teeth");
    println!(
        "  wound {} clicks; under 5 N·m back torque it slipped {:.2e} rad; pawl lifted, it ran back {:.2} rad",
        ratchet.clicks, ratchet.slipped, ratchet.released_slip
    );

    let (right, wrong) = keys();
    for (name, key) in [("right key", &right), ("wrong key", &wrong)] {
        let run = try_key(key)?;
        println!("Lever lock, {name}");
        println!(
            "  levers lifted to {:.1?} mm; key turned {:.0}°; bolt {:.1} mm: {}",
            run.lifts_mm(),
            run.key_angle.to_degrees(),
            run.bolt_travel * 1e3,
            if run.thrown { "OPEN" } else { "still locked" }
        );
    }

    let alpha = counterweighted_lever_acceleration(&[(0.2, 0.3), (0.3, -0.2)])?;
    println!("Balance: 0.2 kg at 0.3 m vs 0.3 kg at 0.2 m");
    println!("  angular acceleration {alpha:.2e} rad/s² (textbook 0)");

    let clock = clock_ticks(40.0)?;
    println!("Seconds-pendulum clock");
    println!(
        "  {} ticks, mean interval {:.4} s (textbook 1.0000 s), swinging ±{:.1}°",
        clock.intervals.len(),
        clock.mean_interval(),
        clock.amplitude.to_degrees()
    );
    Ok(())
}
