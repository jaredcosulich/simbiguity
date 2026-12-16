//! # Plants quickstart: Leonardo's pipe model, golden angle, cantilever sway, and oak growth
//!
//! Verifies three textbook botanical invariants from `src/lib.rs`:
//!
//! - Leonardo's pipe model (`n = 2`) on a 3–4–5 fork gives parent radius
//!   `0.05 m` with zero area residual (`pipe_model_area_conserved_at_forks`).
//! - Golden-angle spiral phyllotaxis gives `360° * (1 - 1/φ) ≈ 137.508°`
//!   (`phyllotaxis_golden_angle`).
//! - A circular oak rod (`L = 2 m, r = 2 cm, E = 12 GPa, ρ = 700 kg/m³`)
//!   vibrates at a first cantilever mode of `5.79 Hz ± 1%`
//!   (`cantilever_first_mode_frequency`).
//!
//! Then grows an oak `Plant` for 5 seasons via `Simulation::step`, takes a
//! `Snapshot`, verifies pipe-area conservation across all grown forks, and
//! confirms exact snapshot restore (`simulation_and_snapshot_round_trip`).
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-plants --example plants_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_plants::{
    area_conservation_residual, cantilever_first_mode_hz, golden_angle_deg, parent_radius, Plant,
    PlantError, Species,
};

struct Quickstart {
    pipe_parent_m: f64,
    pipe_residual: f64,
    golden_deg: f64,
    cantilever_hz: f64,
    oak_age_years: u32,
    oak_height_m: f64,
    oak_pipe_residual: f64,
    restored_age_years: u32,
}

fn run() -> Result<Quickstart, PlantError> {
    let pipe_parent_m = parent_radius(&[0.03, 0.04], 2.0, 0.01);
    let pipe_residual = area_conservation_residual(pipe_parent_m, &[0.03, 0.04]);
    let golden_deg = golden_angle_deg();
    let cantilever_hz = cantilever_first_mode_hz(2.0, 0.02, 12.0e9, 700.0);

    let mut oak = Plant::new(Species::oak(), 42)?;
    for _ in 0..5 {
        oak.step(Seconds(1.0));
    }
    let snap = oak.snapshot();
    let oak_age_years = oak.state().age_years;
    let oak_height_m = oak.state().height_m;
    let oak_pipe_residual = oak.max_pipe_area_residual();

    oak.step(Seconds(1.0));
    oak.restore(&snap);
    let restored_age_years = oak.state().age_years;

    Ok(Quickstart {
        pipe_parent_m,
        pipe_residual,
        golden_deg,
        cantilever_hz,
        oak_age_years,
        oak_height_m,
        oak_pipe_residual,
        restored_age_years,
    })
}

fn main() -> Result<(), PlantError> {
    let q = run()?;
    println!("Botanical laws & 5-year oak growth");
    println!(
        "  3-4-5 pipe fork parent radius: {:.4} m (textbook 0.0500 m, residual {:.1e})",
        q.pipe_parent_m, q.pipe_residual
    );
    println!(
        "  golden divergence angle:       {:.3} deg (textbook 137.508 deg)",
        q.golden_deg
    );
    println!(
        "  oak rod cantilever f1:         {:.3} Hz (textbook 5.79 Hz +/- 1%)",
        q.cantilever_hz
    );
    println!(
        "  5-year oak: age = {} yr (restored {} yr), height = {:.2} m, max fork residual = {:.1e}",
        q.oak_age_years, q.restored_age_years, q.oak_height_m, q.oak_pipe_residual
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Leonardo's pipe model gives exact 3–4–5 area conservation, phyllotaxis
    /// matches the 137.508° golden angle, an oak rod's first mode is 5.79 Hz,
    /// and a 5-year stepped oak preserves pipe area and restores its snapshot.
    #[test]
    fn pipe_model_golden_angle_cantilever_and_oak_growth() {
        let q = run().expect("plants quickstart parameters are valid");
        assert!(
            (q.pipe_parent_m - 0.05).abs() <= 1e-12,
            "pipe_parent_m = {}",
            q.pipe_parent_m
        );
        assert!(
            q.pipe_residual.abs() <= 1e-9,
            "pipe_residual = {}",
            q.pipe_residual
        );
        assert!(
            (q.golden_deg - 137.508).abs() <= 0.001,
            "golden_deg = {}",
            q.golden_deg
        );
        let rel_f1 = (q.cantilever_hz - 5.79).abs() / 5.79;
        assert!(
            rel_f1 <= 0.01,
            "cantilever_hz = {:.4} Hz (rel_err = {:.4})",
            q.cantilever_hz,
            rel_f1
        );
        assert_eq!(q.oak_age_years, 5);
        assert_eq!(q.restored_age_years, 5);
        assert!(q.oak_height_m > 0.5, "oak_height_m = {}", q.oak_height_m);
        assert!(
            q.oak_pipe_residual.abs() <= 1e-9,
            "oak_pipe_residual = {}",
            q.oak_pipe_residual
        );
    }
}
