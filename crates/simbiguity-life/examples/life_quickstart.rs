//! # Life quickstart: Lotka–Volterra coexistence equilibrium
//!
//! Initializes a classic [`LotkaVolterra`] predator–prey system
//! (`α = 1.1, β = 0.4, δ = 0.1, γ = 0.4`) at its interior equilibrium
//! `(x*, y*) = (γ/δ, α/β) = (4.0, 2.75)`, steps it for `t = 10.0` (longer than
//! one linearized cycle `2π / √(α·γ) ≈ 9.47`) via [`Simulation::step`] and
//! [`Snapshot`], and verifies that both populations stay fixed at equilibrium.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-life --example life_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_life::{LifeError, LotkaVolterra, LotkaVolterraParams};

struct Quickstart {
    eq_prey: f64,
    eq_predators: f64,
    final_prey: f64,
    final_predators: f64,
}

fn run() -> Result<Quickstart, LifeError> {
    let params = LotkaVolterraParams::classic();
    let eq_prey = params.gamma / params.delta;
    let eq_predators = params.alpha / params.beta;
    let mut lv = LotkaVolterra::new(params, eq_prey, eq_predators)?;

    for _ in 0..100 {
        lv.step(Seconds(0.1));
    }
    let snap = lv.snapshot();
    let final_prey = snap.state().prey;
    let final_predators = snap.state().predators;

    Ok(Quickstart {
        eq_prey,
        eq_predators,
        final_prey,
        final_predators,
    })
}

fn main() -> Result<(), LifeError> {
    let q = run()?;
    println!("Lotka-Volterra classic equilibrium (alpha=1.1, beta=0.4, delta=0.1, gamma=0.4)");
    println!(
        "  equilibrium (gamma/delta, alpha/beta): ({:.4}, {:.4})",
        q.eq_prey, q.eq_predators
    );
    println!(
        "  after t = 10.0 (100 RK4 steps):        ({:.4}, {:.4})",
        q.final_prey, q.final_predators
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Starting a Lotka–Volterra system at its exact interior equilibrium
    /// `(γ/δ, α/β) = (4.0, 2.75)` makes both derivatives vanish, so stepping
    /// past a full linearized period keeps both populations fixed to 1e-12.
    #[test]
    fn lotka_volterra_equilibrium_stays_fixed() {
        let q = run().expect("classic Lotka-Volterra equilibrium parameters are valid");
        assert!(
            (q.eq_prey - 4.0).abs() < 1e-12 && (q.eq_predators - 2.75).abs() < 1e-12,
            "equilibrium = ({}, {})",
            q.eq_prey,
            q.eq_predators
        );
        assert!(
            (q.final_prey - q.eq_prey).abs() < 1e-12,
            "final prey = {}, expected {}",
            q.final_prey,
            q.eq_prey
        );
        assert!(
            (q.final_predators - q.eq_predators).abs() < 1e-12,
            "final predators = {}, expected {}",
            q.final_predators,
            q.eq_predators
        );
    }
}
