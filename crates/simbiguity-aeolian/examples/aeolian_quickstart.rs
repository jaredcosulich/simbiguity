//! # Aeolian quickstart: Bagnold saltation threshold and cube-law flux
//!
//! Evaluates Bagnold's (1941) fluid threshold friction velocity
//! `u*t = A · √(((ρs − ρ) / ρ) · g · d) ≈ 0.230 m/s` and equilibrium saltation
//! mass flux `q = C · √(d / D) · (ρ / g) · u*³` (`≈ 0.01439 kg/(m·s)` at
//! `u* = 0.4 m/s`, scaling by `8×` when `u*` doubles to `0.8 m/s`) for standard
//! `0.25 mm` quartz sand, then steps an `8 × 8` `DuneField` with a `Snapshot`
//! restore to verify the field's mean flux matches the analytic cube law.
//!
//! Reuses the worked-example scenarios from `tests/acceptance.rs`
//! (`sand_threshold_friction_velocity` and `bagnold_flux_cube_law`).
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-aeolian --example aeolian_quickstart
//! ```

use simbiguity_aeolian::{
    bagnold_flux, threshold_friction_velocity, AeolianError, AeolianInput, DuneField,
    GrainMaterial, DEFAULT_SEED,
};
use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::Vec2;

struct Quickstart {
    u_threshold: f64,
    analytic_flux_04: f64,
    analytic_ratio: f64,
    field_flux_04: f64,
    field_ratio: f64,
}

fn run() -> Result<Quickstart, AeolianError> {
    let sand = GrainMaterial::sand();
    let u_threshold = threshold_friction_velocity(&sand);
    let analytic_flux_04 = bagnold_flux(&sand, 0.4);
    let analytic_ratio = bagnold_flux(&sand, 0.8) / analytic_flux_04;

    let flat = vec![0.5; 64];
    let mut field = DuneField::new(8, 8, &flat, 1.0, sand)?.with_seed(DEFAULT_SEED);
    let initial = field.snapshot();

    field.apply(AeolianInput::SetUniformWind {
        u_star: 0.4,
        wind_dir_xz: Vec2::new(1.0, 0.0),
    });
    field.step(Seconds(1.0));
    let field_flux_04 = field.state().mean_flux_kg_m_s;

    field.restore(&initial);
    field.apply(AeolianInput::SetUniformWind {
        u_star: 0.8,
        wind_dir_xz: Vec2::new(1.0, 0.0),
    });
    field.step(Seconds(1.0));
    let field_ratio = field.state().mean_flux_kg_m_s / field_flux_04;

    Ok(Quickstart {
        u_threshold,
        analytic_flux_04,
        analytic_ratio,
        field_flux_04,
        field_ratio,
    })
}

fn main() -> Result<(), AeolianError> {
    let q = run()?;
    println!("Bagnold saltation for 0.25 mm quartz sand (C = 1.8, A = 0.1)");
    println!(
        "  threshold u*t:         {:.4} m/s        (textbook 0.230 m/s)",
        q.u_threshold
    );
    println!(
        "  analytic flux (0.4):   {:.5} kg/(m·s)  (textbook 0.01439 kg/(m·s))",
        q.analytic_flux_04
    );
    println!(
        "  DuneField flux (0.4):  {:.5} kg/(m·s)  (8x8 flat bed, 1 s step)",
        q.field_flux_04
    );
    println!(
        "  cube-law ratio (2x u*): {:.4} analytic, {:.4} DuneField (textbook 2^3 = 8.0000)",
        q.analytic_ratio, q.field_ratio
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// For 0.25 mm quartz sand, Bagnold's threshold friction velocity is
    /// 0.230 m/s, the equilibrium flux at u* = 0.4 m/s is 0.01439 kg/(m*s),
    /// and doubling u* to 0.8 m/s multiplies both the analytic and stepped
    /// DuneField mass flux by 8.
    #[test]
    fn bagnold_threshold_and_cube_law_match_dune_field() {
        let q = run().expect("aeolian quickstart parameters are valid");
        assert!(
            (q.u_threshold - 0.230).abs() <= 0.002,
            "u*t = {}",
            q.u_threshold
        );
        assert!(
            (q.analytic_flux_04 - 0.01439).abs() <= 1e-4,
            "analytic flux = {}",
            q.analytic_flux_04
        );
        assert!(
            (q.field_flux_04 - q.analytic_flux_04).abs() <= 1e-12,
            "field flux = {}",
            q.field_flux_04
        );
        assert!(
            (q.analytic_ratio - 8.0).abs() <= 1e-9,
            "analytic ratio = {}",
            q.analytic_ratio
        );
        assert!(
            (q.field_ratio - 8.0).abs() <= 1e-9,
            "field ratio = {}",
            q.field_ratio
        );
    }
}
