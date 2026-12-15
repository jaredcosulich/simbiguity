//! # Wind quickstart: logarithmic boundary layer and 3D mass-consistent field
//!
//! Evaluates the neutral logarithmic boundary-layer wind profile
//! `u(z) = (u* / kappa) * ln(z / z0)` at `z = 10 m` with `u* = 0.5 m/s`,
//! `kappa = 0.41`, and short-grass roughness `z0 = 0.03 m`
//! (`u(10 m) = 7.084 m/s`, matching `tests::log_law_speed_at_10_m`), solves a
//! flat `16 × 16` `WindField` with that westerly mean wind, steps Taylor's
//! frozen turbulence advection forward by 2 seconds, and verifies
//! divergence-free flow (`max |div v| <= 1e-6 s^-1`) and `Snapshot::restore`.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-wind --example wind_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::Vec3;
use simbiguity_wind::{log_law_speed, WindError, WindField};

struct Quickstart {
    analytic_speed_m_s: f64,
    field_speed_m_s: f64,
    max_divergence: f64,
    advected_x_m: f64,
    restored_elapsed_s: f64,
}

fn run() -> Result<Quickstart, WindError> {
    let analytic_speed_m_s = log_law_speed(10.0, 0.5, 0.03, 0.0);

    let heights = vec![0.0; 16 * 16];
    let mut wf = WindField::uniform_roughness(16, 16, &heights, 20.0, 0.03, 7)?;
    wf.set_mean_wind(analytic_speed_m_s, 270.0, 10.0)?;
    let initial_snap = wf.snapshot();

    for _ in 0..4 {
        wf.step(Seconds(0.5));
    }
    let v = wf.mean_wind_at(Vec3::new(160.0, 10.0, 160.0));
    let field_speed_m_s = v.x.hypot(v.z);
    let max_divergence = wf.max_divergence();
    let advected_x_m = wf.state().advection_m.x;

    wf.restore(&initial_snap);
    let restored_elapsed_s = wf.state().elapsed_s;

    Ok(Quickstart {
        analytic_speed_m_s,
        field_speed_m_s,
        max_divergence,
        advected_x_m,
        restored_elapsed_s,
    })
}

fn main() -> Result<(), WindError> {
    let q = run()?;
    println!("Neutral log-law boundary layer (z = 10 m, u* = 0.5 m/s, z0 = 0.03 m)");
    println!(
        "  analytic log-law speed: {:.4} m/s (textbook 7.084 m/s)",
        q.analytic_speed_m_s
    );
    println!(
        "  3D field speed at 10 m: {:.4} m/s (16x16 WindField)",
        q.field_speed_m_s
    );
    println!(
        "  max discrete divergence: {:.3e} s^-1 (<= 1e-6 s^-1)",
        q.max_divergence
    );
    println!(
        "  2.0 s downwind advection: {:.4} m (expected {:.4} m)",
        q.advected_x_m,
        q.analytic_speed_m_s * 2.0
    );
    println!(
        "  snapshot restored time: {:.2} s (expected 0.00 s)",
        q.restored_elapsed_s
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At z = 10 m with u* = 0.5 m/s and z0 = 0.03 m, the neutral log-law and
    /// a 16x16 mass-consistent WindField both give 7.084 m/s with divergence
    /// <= 1e-6 s^-1 and exact downwind advection over 2 s.
    #[test]
    fn log_law_and_wind_field_match_ten_metre_benchmark() {
        let q = run().expect("wind quickstart parameters are valid");
        assert!(
            (q.analytic_speed_m_s - 7.084).abs() <= 0.005,
            "analytic speed = {:.6} m/s",
            q.analytic_speed_m_s
        );
        assert!(
            (q.field_speed_m_s - 7.084).abs() <= 0.05,
            "field speed = {:.4} m/s",
            q.field_speed_m_s
        );
        assert!(
            q.max_divergence <= 1e-6,
            "max divergence = {:e} s^-1",
            q.max_divergence
        );
        assert!(
            (q.advected_x_m - q.analytic_speed_m_s * 2.0).abs() <= 1e-9,
            "advection_x = {} m",
            q.advected_x_m
        );
        assert_eq!(q.restored_elapsed_s, 0.0);
    }
}
