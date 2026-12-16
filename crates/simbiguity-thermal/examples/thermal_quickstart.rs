//! # Thermal quickstart: Newton cooling of a cup of tea
//!
//! Models an 80 °C cup of tea (`C = 300 J/K`) cooling into a fixed 20 °C room
//! through a `G = 0.5 W/K` conductance link (`τ = C / G = 600 s`), steps the
//! [`ThermalNetwork`] through [`Simulation::step`] and [`Snapshot`] for one
//! time constant, and compares the simulated temperature against Newton's
//! textbook formula `T(τ) = T_room + ΔT / e ≈ 42.07 °C`.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-thermal --example thermal_quickstart
//! ```

use core::f64::consts::E;
use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_thermal::{
    celsius_to_kelvin, kelvin_to_celsius, LinkKind, ThermalError, ThermalNetwork,
};

struct Quickstart {
    analytic_celsius: f64,
    simulated_celsius: f64,
    tau_seconds: f64,
}

fn run() -> Result<Quickstart, ThermalError> {
    let start_c = 80.0;
    let room_c = 20.0;
    let capacity = 300.0;
    let conductance = 0.5;
    let tau_seconds = capacity / conductance;
    let analytic_celsius = room_c + (start_c - room_c) / E;

    let mut net = ThermalNetwork::new();
    let tea = net.add_mass(capacity, celsius_to_kelvin(start_c))?;
    let room = net.add_boundary(celsius_to_kelvin(room_c))?;
    net.link(tea, room, LinkKind::Conductance(conductance))?;

    for _ in 0..600 {
        net.step(Seconds(1.0));
    }
    let snap = net.snapshot();
    let simulated_celsius = kelvin_to_celsius(snap.temperature(tea)?);

    Ok(Quickstart {
        analytic_celsius,
        simulated_celsius,
        tau_seconds,
    })
}

fn main() -> Result<(), ThermalError> {
    let q = run()?;
    println!(
        "Newton cooling of a cup of tea: 80 °C -> 20 °C room, tau = {:.0} s",
        q.tau_seconds
    );
    println!(
        "  analytic T(tau):   {:.2} °C (textbook T_room + dT/e = 42.07 °C)",
        q.analytic_celsius
    );
    println!(
        "  simulated T(tau):  {:.2} °C (600 backward-Euler 1 s steps)",
        q.simulated_celsius
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// After one thermal time constant (`τ = C / G = 600 s`), an 80 °C cup of
    /// tea in a 20 °C room cools to `T_room + ΔT / e ≈ 42.07 °C`, and 600
    /// one-second backward-Euler steps land within 0.05 °C of that exact value.
    #[test]
    fn tea_cools_by_one_over_e_after_one_time_constant() {
        let q = run().expect("tea cooling network parameters are valid");
        assert!(
            (q.tau_seconds - 600.0).abs() < 1e-12,
            "tau = {} s",
            q.tau_seconds
        );
        assert!(
            (q.analytic_celsius - 42.0728).abs() < 1e-3,
            "analytic T(tau) = {} °C",
            q.analytic_celsius
        );
        assert!(
            (q.simulated_celsius - q.analytic_celsius).abs() < 0.05,
            "simulated T(tau) = {} °C vs analytic {} °C",
            q.simulated_celsius,
            q.analytic_celsius
        );
    }
}
