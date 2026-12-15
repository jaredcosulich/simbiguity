//! # Epidemics quickstart: Kermack–McKendrick final size and SEIR outbreak
//!
//! Solves the Kermack–McKendrick final-size equation `z = 1 - exp(-R0 * z)`
//! for `R0 = 2.0`, steps a deterministic `Seir` population of 10,000 people
//! through the outbreak, and compares the simulated attack rate against the
//! analytic final size (`≈ 0.7968`) and the herd-immunity threshold
//! (`1 - 1 / R0 = 0.50`).
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-epidemics --example epidemics_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_epidemics::{final_size, herd_immunity_threshold, EpidemicsError, Seir, SeirParams};

struct Quickstart {
    analytic_final_size: f64,
    simulated_attack_rate: f64,
    herd_immunity: f64,
}

fn run() -> Result<Quickstart, EpidemicsError> {
    let r0 = 2.0;
    let analytic_final_size = final_size(r0)?;
    let herd_immunity = herd_immunity_threshold(r0)?;

    let params = SeirParams::from_r0(r0, 0.5, 0.2, 10_000.0)?;
    let mut sim = Seir::new(params, 1.0)?;
    for _ in 0..300 {
        sim.step(Seconds(1.0));
    }
    let snap = sim.snapshot();
    let simulated_attack_rate = snap.state().recovered / params.population;

    Ok(Quickstart {
        analytic_final_size,
        simulated_attack_rate,
        herd_immunity,
    })
}

fn main() -> Result<(), EpidemicsError> {
    let q = run()?;
    println!("Kermack-McKendrick outbreak at R0 = 2.0");
    println!(
        "  analytic final size:   {:.4} (root of z = 1 - exp(-2z), textbook 0.7968)",
        q.analytic_final_size
    );
    println!(
        "  SEIR simulated final:  {:.4} (10,000-person deterministic run)",
        q.simulated_attack_rate
    );
    println!(
        "  herd-immunity threshold: {:.2}% (textbook 1 - 1/R0 = 50.00%)",
        q.herd_immunity * 100.0
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At R0 = 2.0, the Kermack-McKendrick final-size equation and a stepped
    /// deterministic SEIR run both infect about 79.68% of the population, with
    /// an exact 50% herd-immunity threshold.
    #[test]
    fn r0_two_infects_about_eighty_percent() {
        let q = run().expect("SEIR quickstart parameters are valid");
        assert!(
            (q.analytic_final_size - 0.7968).abs() < 1e-4,
            "analytic final size = {}",
            q.analytic_final_size
        );
        assert!(
            (q.simulated_attack_rate - 0.7968).abs() < 1e-4,
            "simulated attack rate = {}",
            q.simulated_attack_rate
        );
        assert!(
            (q.herd_immunity - 0.5).abs() < 1e-12,
            "herd immunity = {}",
            q.herd_immunity
        );
    }
}
