//! # Rhythms quickstart: sub-critical Kuramoto `PhaseNetwork`
//!
//! For a Lorentzian natural-frequency distribution with half-width `γ = 0.5`,
//! the peak density is `g(ω₀) = 1 / (π γ)`, so Kuramoto's critical coupling is
//! `K_c = 2 / (π g(ω₀)) = 2γ = 1.0 rad/s`. Setting uniform coupling `K = 0.5`
//! below `K_c` keeps the population incoherent (`r∞ = 0`, finite-`N` order
//! parameter `r` small, matching acceptance test
//! `kuramoto_below_critical_stays_incoherent`).
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-rhythms --example rhythms_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation};
use simbiguity_rhythms::{FrequencyDistribution, PhaseNetwork, RhythmsError};

struct Quickstart {
    critical_coupling: f64,
    theoretical_order: f64,
    mean_order_r: f64,
    final_order_r: f64,
}

fn run() -> Result<Quickstart, RhythmsError> {
    let dist = FrequencyDistribution::Lorentzian {
        center: 2.0,
        gamma: 0.5,
    };
    let coupling = 0.5;
    let critical_coupling = dist.critical_coupling();
    let theoretical_order = dist.theoretical_order(coupling).unwrap_or(f64::NAN);

    let mut net = PhaseNetwork::from_distribution(500, dist, coupling, 101)?;
    let dt = Seconds(0.02);
    for _ in 0..200 {
        net.step(dt);
    }
    let samples = 50usize;
    let mut r_sum = 0.0;
    for _ in 0..samples {
        net.step(dt);
        r_sum += net.state().order.r;
    }

    Ok(Quickstart {
        critical_coupling,
        theoretical_order,
        mean_order_r: r_sum / (samples as f64),
        final_order_r: net.state().order.r,
    })
}

fn main() -> Result<(), RhythmsError> {
    let q = run()?;
    println!(
        "Kuramoto PhaseNetwork below critical coupling (Lorentzian γ = 0.5, K = 0.5, N = 500)"
    );
    println!(
        "  critical coupling K_c:  {:.4} rad/s (textbook 2 / (π g(0)) = 2γ = 1.0000)",
        q.critical_coupling
    );
    println!(
        "  theoretical order r∞:   {:.4}       (incoherent for K < K_c)",
        q.theoretical_order
    );
    println!(
        "  simulated mean order r: {:.4}       (final r = {:.4}, finite-N O(1/√N))",
        q.mean_order_r, q.final_order_r
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With Lorentzian half-width gamma = 0.5 (K_c = 1.0) and sub-critical
    /// coupling K = 0.5, the Kuramoto order parameter stays incoherent near
    /// zero instead of synchronizing.
    #[test]
    fn subcritical_kuramoto_network_stays_incoherent() {
        let q = run().expect("Kuramoto quickstart parameters are valid");
        assert!(
            (q.critical_coupling - 1.0).abs() < 1e-12,
            "K_c = {}",
            q.critical_coupling
        );
        assert!(
            q.theoretical_order.abs() < 1e-12,
            "r_inf = {}",
            q.theoretical_order
        );
        assert!(
            q.mean_order_r < 0.2 && q.final_order_r < 0.25,
            "expected incoherent r, got mean = {:.4}, final = {:.4}",
            q.mean_order_r,
            q.final_order_r
        );
    }
}
