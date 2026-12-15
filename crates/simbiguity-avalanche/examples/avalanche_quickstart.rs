//! # Avalanche quickstart: Voellmy-Salm terminal speed and 2D slope flow
//!
//! Evaluates the analytical Voellmy-Salm terminal velocity
//! `v_∞ = sqrt(ξ h (sin θ − μ cos θ))` on a 30° dry-snow chute, checks
//! Coulomb stick-stop arrest on a gentle 8° runout slope, and steps a
//! deterministic `AvalancheField` with `Snapshot::restore`.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-avalanche --example avalanche_quickstart
//! ```

use simbiguity_avalanche::{
    voellmy_terminal_velocity, will_arrest, AvalancheError, AvalancheField, VoellmyParams,
    DEG_TO_RAD,
};
use simbiguity_core::{Seconds, Simulation, Snapshot};

struct Quickstart {
    terminal_speed: f64,
    arrests_on_gentle_slope: bool,
    restored_time: f64,
}

fn run() -> Result<Quickstart, AvalancheError> {
    let mut params = VoellmyParams::dry_snow();
    params.mu = 0.20;
    params.xi = 1500.0;
    let terminal_speed = voellmy_terminal_velocity(params.mu, params.xi, 2.0, 30.0 * DEG_TO_RAD);
    let arrests_on_gentle_slope = will_arrest(params.mu, 8.0 * DEG_TO_RAD);

    let (w, h, dx) = (16usize, 8usize, 5.0);
    let slope_tan = (30.0 * DEG_TO_RAD).tan();
    let mut bed = Vec::with_capacity(w * h);
    for _iz in 0..h {
        for ix in 0..w {
            bed.push(1000.0 - slope_tan * (ix as f64 + 0.5) * dx);
        }
    }
    let mut field = AvalancheField::new(w, h, &bed, dx, params, 1)?;
    let snap = field.snapshot();
    for _ in 0..10 {
        field.step(Seconds(0.05));
    }
    field.restore(&snap);
    let restored_time = field.state().elapsed_s;

    Ok(Quickstart {
        terminal_speed,
        arrests_on_gentle_slope,
        restored_time,
    })
}

fn main() -> Result<(), AvalancheError> {
    let q = run()?;
    println!("Voellmy-Salm avalanche quickstart (h = 2 m, 30 deg slope, mu = 0.20, xi = 1500)");
    println!("  Terminal speed: {:.2} m/s", q.terminal_speed);
    println!("  Arrests at 8 deg: {}", q.arrests_on_gentle_slope);
    println!("  Restored time: {:.2} s", q.restored_time);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies Voellmy-Salm terminal velocity, gentle-slope stick-stop arrest,
    /// and AvalancheField snapshot restoration.
    #[test]
    fn avalanche_quickstart_matches_voellmy_salm() {
        let q = run().expect("avalanche quickstart parameters are valid");
        let expected =
            (1500.0 * 2.0 * ((30.0 * DEG_TO_RAD).sin() - 0.20 * (30.0 * DEG_TO_RAD).cos())).sqrt();
        assert!((q.terminal_speed - expected).abs() < 1e-9);
        assert!(q.arrests_on_gentle_slope);
        assert_eq!(q.restored_time, 0.0);
    }
}
