//! # Wildfire quickstart: Rothermel Fuel Model 1 spread and flat-grid fire
//!
//! Evaluates Rothermel's (1972) surface spread equation for Anderson (1982)
//! Fuel Model 1 (short grass, 1 ft) at 8% dead fuel moisture:
//!
//! - no-wind, no-slope base spread rate: `R_0 ≈ 0.0202 m/s` (`≈ 3.6 ch/h`),
//!   with `φ_w = 0` and `φ_s = 0`
//! - 5 mi/h (`2.2352 m/s`) midflame wind: matches BehavePlus / Anderson (1982)
//!   Table 2 (`78 ch/h = 0.4359 m/s`, within ±5%; see acceptance test
//!   `fuel_model_1_spread_matches_behaveplus`)
//! - moisture of extinction (`M_x = 12%`): exact `0.0 m/s` spread (see
//!   acceptance test `fire_stops_at_moisture_of_extinction`)
//!
//! Also steps a tiny 17×17 flat `Wildfire` grid under calm conditions via
//! `Simulation::step`.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-wildfire --example wildfire_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation};
use simbiguity_wildfire::{
    spread_rate, FuelModel, FuelMoisture, TerrainGrid, Wildfire, WildfireError,
};

struct Quickstart {
    calm_spread_m_s: f64,
    calm_base_m_s: f64,
    windy_spread_m_s: f64,
    extinguished_m_s: f64,
    affected_cells: usize,
    affected_area_m2: f64,
}

fn run() -> Result<Quickstart, WildfireError> {
    let fm1 = FuelModel::anderson(1)?;
    let moisture = FuelMoisture::uniform_dead(0.08, 0.60, 1.00);
    let calm = spread_rate(fm1, moisture, 0.0, 0.0)?;
    let windy = spread_rate(fm1, moisture, 5.0 * 0.447_04, 0.0)?;
    let extinguished = spread_rate(
        fm1,
        FuelMoisture::uniform_dead(fm1.moisture_of_extinction, 0.60, 1.00),
        0.0,
        0.0,
    )?;

    let grid = TerrainGrid::flat(17, 17, 4.0)?;
    let mut fire = Wildfire::uniform(grid, 1, 42)?;
    fire.set_spotting_enabled(false);
    fire.set_dead_moisture(0.08)?;
    let _ = fire.ignite_cell(8, 8)?;
    for _ in 0..20 {
        fire.step(Seconds(20.0));
    }
    let state = fire.state();

    Ok(Quickstart {
        calm_spread_m_s: calm.spread_rate_m_s,
        calm_base_m_s: calm.base_spread_rate_m_s,
        windy_spread_m_s: windy.spread_rate_m_s,
        extinguished_m_s: extinguished.spread_rate_m_s,
        affected_cells: state.burned_cells + state.burning_cells,
        affected_area_m2: state.affected_area_m2,
    })
}

fn main() -> Result<(), WildfireError> {
    let q = run()?;
    let behaveplus_m_s = 78.0 * 0.005_588;
    println!("Rothermel (1972) Anderson Fuel Model 1 (short grass, 8% dead moisture)");
    println!(
        "  no-wind, no-slope R_0: {:.4} m/s (base {:.4} m/s, {:.2} ch/h, textbook ~0.0202 m/s)",
        q.calm_spread_m_s,
        q.calm_base_m_s,
        q.calm_spread_m_s / 0.005_588
    );
    println!(
        "  5 mi/h midflame wind:  {:.4} m/s ({:.1} ch/h, BehavePlus {:.4} m/s / 78 ch/h)",
        q.windy_spread_m_s,
        q.windy_spread_m_s / 0.005_588,
        behaveplus_m_s
    );
    println!(
        "  at M_x = 12% moisture: {:.4} m/s (textbook 0.0000 m/s)",
        q.extinguished_m_s
    );
    println!(
        "  17x17 flat calm grid after 400 s: {} cells affected ({:.1} m^2)",
        q.affected_cells, q.affected_area_m2
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Anderson Fuel Model 1 at 8% dead moisture spreads at R_0 ~= 0.0202 m/s
    /// with no wind or slope, matches BehavePlus 78 ch/h at 5 mi/h wind, drops
    /// to zero at 12% moisture of extinction, and expands on a flat grid.
    #[test]
    fn fuel_model_1_no_wind_and_behaveplus_spread() {
        let q = run().expect("wildfire quickstart parameters are valid");
        assert!(
            (q.calm_spread_m_s - q.calm_base_m_s).abs() < 1e-12,
            "calm spread {} != base {}",
            q.calm_spread_m_s,
            q.calm_base_m_s
        );
        assert!(
            (q.calm_spread_m_s - 0.0202).abs() < 0.002,
            "calm FM1 R_0 = {}",
            q.calm_spread_m_s
        );
        let behaveplus_m_s = 78.0 * 0.005_588;
        assert!(
            (q.windy_spread_m_s / behaveplus_m_s - 1.0).abs() <= 0.05,
            "windy FM1 = {} vs BehavePlus {}",
            q.windy_spread_m_s,
            behaveplus_m_s
        );
        assert_eq!(q.extinguished_m_s, 0.0);
        assert!(
            q.affected_cells > 1 && q.affected_area_m2 > 16.0,
            "expected calm fire to spread beyond ignition cell, got {} cells ({} m^2)",
            q.affected_cells,
            q.affected_area_m2
        );
    }
}
