//! # Fluids quickstart: incompressible pressure projection on a stirred 2D box
//!
//! Stirs a `24 × 24 × 1` closed box of room air (`0.05 m` cells, `dt = 0.02 s`)
//! with a localised push, steps [`Fluid`] through Stam's stable-fluids stages,
//! and verifies that pressure projection restores the textbook incompressibility
//! constraint `∇·u = 0` (`max |∇·u| ≤ 1e-8 s⁻¹`) while keeping kinetic energy
//! strictly positive and replaying bit-identically from a [`Snapshot`].
//!
//! Reuses the worked-example scenario from `stable::tests`
//! (`projection_leaves_the_velocity_divergence_free` and
//! `fluid_snapshot_restore_replay_is_bit_identical`).
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-fluids --example fluids_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_fluids::{Fluid, FluidError, FluidInput, FluidParams};

struct Quickstart {
    converged: bool,
    step1_max_divergence: f64,
    step4_max_divergence: f64,
    kinetic_energy: f64,
    replayed_identically: bool,
}

fn run() -> Result<Quickstart, FluidError> {
    let mut params = FluidParams::air(24, 24, 1, 0.05, 0.02);
    params.pressure_tolerance = 1e-10;
    let mut fluid = Fluid::new(params)?;

    fluid.apply(FluidInput::Push {
        centre: [0.6, 0.6, 0.025],
        radius: 0.4,
        velocity: [1.0, 0.5, 0.0],
    });
    fluid.step(Seconds(0.02));

    let converged = fluid.state().last_solve.converged;
    let step1_max_divergence = fluid.max_divergence();
    let after_push = fluid.snapshot();

    fluid.step(Seconds(0.06));
    let step4_max_divergence = fluid.max_divergence();
    let kinetic_energy = fluid.kinetic_energy();
    let expected_state = fluid.state().clone();

    fluid.restore(&after_push);
    fluid.step(Seconds(0.06));
    let replayed_identically = fluid.state() == &expected_state;

    Ok(Quickstart {
        converged,
        step1_max_divergence,
        step4_max_divergence,
        kinetic_energy,
        replayed_identically,
    })
}

fn main() -> Result<(), FluidError> {
    let q = run()?;
    println!("Stirred 24x24 incompressible 2D air box (dt = 0.02 s, cell = 0.05 m)");
    println!("  pressure solve converged: {}", q.converged);
    println!(
        "  max |div u| after step 1: {:.3e} s^-1 (textbook div u = 0, tolerance <= 1e-8)",
        q.step1_max_divergence
    );
    println!(
        "  max |div u| after step 4: {:.3e} s^-1 (textbook div u = 0, tolerance <= 1e-8)",
        q.step4_max_divergence
    );
    println!(
        "  kinetic energy (step 4):  {:.6} m^4/s^2",
        q.kinetic_energy
    );
    println!("  snapshot replay exact:    {}", q.replayed_identically);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stirring a closed 24x24 air box creates divergence that pressure
    /// projection drives below 1e-8 s^-1 while preserving swirling kinetic
    /// energy, and restoring a snapshot replays subsequent steps identically.
    #[test]
    fn stirred_box_stays_divergence_free_and_replays_from_snapshot() {
        let q = run().expect("24x24 fluid quickstart parameters are valid");
        assert!(q.converged, "pressure projection should converge");
        assert!(
            q.step1_max_divergence <= 1e-8,
            "step 1 max divergence = {:.3e}",
            q.step1_max_divergence
        );
        assert!(
            q.step4_max_divergence <= 1e-8,
            "step 4 max divergence = {:.3e}",
            q.step4_max_divergence
        );
        assert!(
            q.kinetic_energy > 0.0,
            "kinetic energy = {}",
            q.kinetic_energy
        );
        assert!(q.replayed_identically);
    }
}
