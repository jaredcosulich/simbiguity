//! # Perception quickstart: constant Weber fraction and SDT observer
//!
//! Demonstrates Weber's law (`ΔI / I = k = 0.02` for lifted weights, giving
//! `ΔI = 2 g` at `100 g` and `ΔI = 10 g` at `500 g`, matching acceptance test
//! `weber_jnd`), queries an unbiased signal-detection `Observer` at
//! `d' = 2.0, c = 0.0` (exact rates `H ≈ 0.8413, FA ≈ 0.1587`, matching
//! `d_prime_from_rates` and `unbiased_criterion_is_zero`), and steps a seeded
//! 400-trial `DetectionSim` through `Simulation::step`.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-perception --example perception_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation};
use simbiguity_perception::{
    criterion, d_prime, jnd, weber_fraction, DetectionSim, Modality, Observer, PerceptionError,
};

struct Quickstart {
    jnd_100g: f64,
    jnd_500g: f64,
    ratio_100g: f64,
    ratio_500g: f64,
    expected_hit: f64,
    expected_fa: f64,
    analytic_d_prime: f64,
    analytic_criterion: f64,
    empirical_d_prime: f64,
    trials: usize,
}

fn run() -> Result<Quickstart, PerceptionError> {
    let k = Modality::Heaviness.weber_fraction();
    let jnd_100g = jnd(100.0, k)?;
    let jnd_500g = jnd(500.0, k)?;
    let ratio_100g = weber_fraction(jnd_100g, 100.0)?;
    let ratio_500g = weber_fraction(jnd_500g, 500.0)?;

    let observer = Observer::try_new(2.0, 0.0)?;
    let (expected_hit, expected_fa) = observer.expected_rates();
    let analytic_d_prime = d_prime(expected_hit, expected_fa)?;
    let analytic_criterion = criterion(expected_hit, expected_fa)?;

    let mut sim = DetectionSim::try_new(observer, 0.5, 42)?;
    for _ in 0..400 {
        sim.step(Seconds(1.0));
    }
    let state = sim.state();
    let trials = state.signal_trials + state.noise_trials;
    let empirical_d_prime = state.estimated_sdt().map_or(0.0, |(dp, _)| dp);

    Ok(Quickstart {
        jnd_100g,
        jnd_500g,
        ratio_100g,
        ratio_500g,
        expected_hit,
        expected_fa,
        analytic_d_prime,
        analytic_criterion,
        empirical_d_prime,
        trials,
    })
}

fn main() -> Result<(), PerceptionError> {
    let q = run()?;
    println!("Weber's law for lifted weights (k = 0.02):");
    println!(
        "  at 100 g: JND = {:.2} g, ΔI/I = {:.4} (textbook 2.00 g, 0.0200)",
        q.jnd_100g, q.ratio_100g
    );
    println!(
        "  at 500 g: JND = {:.2} g, ΔI/I = {:.4} (textbook 10.00 g, 0.0200)",
        q.jnd_500g, q.ratio_500g
    );
    println!("Signal detection observer (d' = 2.0, c = 0.0):");
    println!(
        "  expected rates:  H = {:.4}, FA = {:.4} (textbook 0.8413, 0.1587)",
        q.expected_hit, q.expected_fa
    );
    println!(
        "  analytic SDT:    d' = {:.4}, c = {:.4} (textbook 2.0000, 0.0000)",
        q.analytic_d_prime, q.analytic_criterion
    );
    println!(
        "  simulated ({} trials): estimated d' = {:.3}",
        q.trials, q.empirical_d_prime
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Doubling or quintupling a baseline weight scales the just-noticeable
    /// difference proportionally so the Weber fraction stays 0.02, while an
    /// unbiased d' = 2.0 observer produces 84.13% hits and 15.87% false alarms.
    #[test]
    fn weber_fraction_stays_constant_and_observer_matches_d_prime() {
        let q = run().expect("perception quickstart parameters are valid");
        assert!(
            (q.jnd_100g - 2.0).abs() < 1e-12,
            "jnd_100g = {}",
            q.jnd_100g
        );
        assert!(
            (q.jnd_500g - 10.0).abs() < 1e-12,
            "jnd_500g = {}",
            q.jnd_500g
        );
        assert!(
            (q.ratio_100g - 0.02).abs() < 1e-15 && (q.ratio_500g - 0.02).abs() < 1e-15,
            "ratios = ({}, {})",
            q.ratio_100g,
            q.ratio_500g
        );
        assert!(
            (q.expected_hit - 0.8413).abs() < 1e-3 && (q.expected_fa - 0.1587).abs() < 1e-3,
            "expected rates = ({}, {})",
            q.expected_hit,
            q.expected_fa
        );
        assert!((q.analytic_d_prime - 2.0).abs() < 1e-12);
        assert!(q.analytic_criterion.abs() < 1e-12);
        assert_eq!(q.trials, 400);
        assert!(
            (1.0..3.0).contains(&q.empirical_d_prime),
            "empirical d' = {}",
            q.empirical_d_prime
        );
    }
}
