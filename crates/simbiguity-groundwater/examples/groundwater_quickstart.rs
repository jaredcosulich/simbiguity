//! # Groundwater quickstart: Darcy flow, Dupuit mound, carbonate solubility & karst
//!
//! Exercises the four core physical pillars of `simbiguity-groundwater` headlessly:
//!
//! - 1D homogeneous confined Darcy column (`K = 1e-4 m/s`, `Δh = 10 m` over `1000 m`)
//!   reproducing `q = 1.0e-6 m/s` within `1e-12` relative error
//! - Unconfined Dupuit–Forchheimer water-table mound (`√(10² + (R/K)·500²) ≈ 18.71 m`)
//! - Plummer & Busenberg (1982) calcite solubility (`0.4388 mmol/L` at `25 °C`, `10^-3.5 atm`)
//! - Seeded cubic-law karst fracture network reaching `> 1000×` breakthrough flow gain
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-groundwater --example groundwater_quickstart
//! ```

use simbiguity_core::Rng;
use simbiguity_groundwater::{
    calcite_solubility_closed_form, Aquifer, AquiferConfig, AquiferMode, GroundwaterError,
    KarstConfig, KarstNetwork,
};

struct Quickstart {
    darcy_flux_m_s: f64,
    dupuit_peak_m: f64,
    calcite_mmol_l: f64,
    karst_flow_gain: f64,
}

fn run() -> Result<Quickstart, GroundwaterError> {
    let mut col = Aquifer::new(AquiferConfig::new(
        101,
        1,
        10.0,
        AquiferMode::Confined { thickness_m: 10.0 },
        1.0e-4,
    ))?;
    col.set_left_head(20.0)?;
    col.set_right_head(10.0)?;
    col.solve_steady()?;
    let darcy_flux_m_s = col.darcy_flux_x(50, 0).unwrap_or(0.0);

    let mut dupuit = Aquifer::new(AquiferConfig::new(
        101,
        1,
        10.0,
        AquiferMode::Unconfined,
        1.0e-5,
    ))?;
    dupuit.set_left_head(10.0)?;
    dupuit.set_right_head(10.0)?;
    dupuit.set_uniform_recharge(1.0e-8)?;
    dupuit.solve_steady()?;
    let dupuit_peak_m = dupuit.water_table_at(50, 0).unwrap_or(0.0);

    let calcite_mmol_l = calcite_solubility_closed_form(25.0, 10.0_f64.powf(-3.5))? * 1000.0;

    let mut rng = Rng::new(7);
    let mut karst = KarstNetwork::new(KarstConfig::default(), &mut rng)?;
    karst.step_years(10_000.0)?;
    let karst_flow_gain = karst.flow_gain();

    Ok(Quickstart {
        darcy_flux_m_s,
        dupuit_peak_m,
        calcite_mmol_l,
        karst_flow_gain,
    })
}

fn main() -> Result<(), GroundwaterError> {
    let q = run()?;
    println!("Caves & groundwater quickstart (simbiguity-groundwater)");
    println!(
        "  1D Darcy flux:        {:.6e} m/s (analytic 1.000000e-6 m/s)",
        q.darcy_flux_m_s
    );
    println!(
        "  Dupuit mound peak:    {:.3} m      (analytic 18.708 m)",
        q.dupuit_peak_m
    );
    println!(
        "  Calcite solubility:   {:.4} mmol/L (textbook 0.4388 mmol/L)",
        q.calcite_mmol_l
    );
    println!(
        "  Karst 10 kyr gain:    {:.1}x      (breakthrough >= 1000x)",
        q.karst_flow_gain
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Headless quickstart reproduces Darcy flux, Dupuit water-table mound,
    /// atmospheric calcite solubility, and karst conduit breakthrough.
    #[test]
    fn groundwater_quickstart_matches_physical_benchmarks() {
        let q = run().expect("groundwater quickstart runs cleanly");
        assert!((q.darcy_flux_m_s - 1.0e-6).abs() / 1.0e-6 <= 1.0e-12);
        assert!((q.dupuit_peak_m - 18.708_287).abs() / 18.708_287 <= 0.01);
        assert!((q.calcite_mmol_l - 0.4388).abs() / 0.4388 <= 1.0e-3);
        assert!(q.karst_flow_gain >= 1000.0);
    }
}
