//! # Chemistry quickstart: first-order half-life decay
//!
//! Computes the first-order rate constant `k = ln 2 / t½` for a 10 s half-life,
//! checks that `remaining_after(k, 10.0)` leaves exactly half (`0.5`), and
//! steps the same decay through [`Reactions`] via [`Simulation::step`] and
//! [`Snapshot`] for 10 one-second ticks to verify both agree.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-chemistry --example chemistry_quickstart
//! ```

use simbiguity_chemistry::rates::{rate_from_half_life, remaining_after};
use simbiguity_chemistry::{Basis, ChemistryError, Conditions, RateLaw, Reaction, Reactions};
use simbiguity_core::{Seconds, Simulation, Snapshot};

struct Quickstart {
    rate_per_s: f64,
    analytic_remaining: f64,
    simulated_remaining: f64,
}

fn run() -> Result<Quickstart, ChemistryError> {
    let half_life_s = 10.0;
    let rate_per_s = rate_from_half_life(half_life_s);
    let analytic_remaining = remaining_after(rate_per_s, half_life_s);

    let decay = Reaction {
        name: "first-order decay",
        law: RateLaw::from_half_life(half_life_s),
        thresholds: &[],
        basis: Basis::Measured,
        source: "first-order half-life definition",
    };
    let mut reactions = Reactions::new();
    let id = reactions.add(decay, 0.0, Conditions::default())?;
    for _ in 0..10 {
        reactions.step(Seconds(1.0));
    }
    let snap = reactions.snapshot();
    let simulated_remaining = 1.0 - snap.progress(id)?;

    Ok(Quickstart {
        rate_per_s,
        analytic_remaining,
        simulated_remaining,
    })
}

fn main() -> Result<(), ChemistryError> {
    let q = run()?;
    println!(
        "First-order decay with half-life t_1/2 = 10.0 s (k = {:.6} /s)",
        q.rate_per_s
    );
    println!(
        "  analytic remaining at t = 10 s:  {:.6} (textbook 0.500000)",
        q.analytic_remaining
    );
    println!(
        "  stepped Reactions remaining:     {:.6} (10 steps of 1.0 s)",
        q.simulated_remaining
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// After one 10-second half-life, both the closed-form rate law
    /// `remaining_after(rate_from_half_life(10.0), 10.0)` and a stepped
    /// `Reactions` simulation leave exactly half (`0.5`) of the material.
    #[test]
    fn one_half_life_leaves_half() {
        let q = run().expect("half-life decay parameters are valid");
        assert!(
            (q.rate_per_s - core::f64::consts::LN_2 / 10.0).abs() < 1e-12,
            "rate = {}",
            q.rate_per_s
        );
        assert!(
            (q.analytic_remaining - 0.5).abs() < 1e-12,
            "analytic remaining = {}",
            q.analytic_remaining
        );
        assert!(
            (q.simulated_remaining - 0.5).abs() < 1e-12,
            "simulated remaining = {}",
            q.simulated_remaining
        );
    }
}
