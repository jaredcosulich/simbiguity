//! # Moisture quickstart: Magnus–Tetens vapour pressure and Hall & Hoff sorptivity
//!
//! Evaluates the Magnus–Tetens saturation vapour pressure at `20 °C`
//! (`e_s(20 °C) ≈ 2.339 kPa`, citing `magnus_saturation_pressure_20c` in
//! `src/lib.rs`), then steps a `200x1` porous `Sheet` (`S = 0.1 mm/√s`)
//! for `100 s` from a saturated left edge via `Simulation::step`, takes a
//! `Snapshot`, and compares the simulated cumulative capillary uptake against
//! Hall & Hoff's square-root law `i(100 s) = S * sqrt(100) = 1.0 mm` (citing
//! `sorptivity_uptake_after_100_seconds` in `src/lib.rs`).
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-moisture --example moisture_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_moisture::{
    saturation_vapour_pressure_kpa, Boundary, MoistureError, Sheet, SheetMaterial,
};

struct Quickstart {
    es_20c_kpa: f64,
    uptake_100s_mm: f64,
    elapsed_s: f64,
}

fn run() -> Result<Quickstart, MoistureError> {
    let es_20c_kpa = saturation_vapour_pressure_kpa(20.0);

    let mat = SheetMaterial::porous(0.40, 0.1e-3, 0.35, 1.0e-3)?;
    let mut sheet = Sheet::new(200, 1, 0.05e-3, mat)?
        .with_evaporation(false)
        .with_boundary(Boundary::SaturatedLeft);
    for _ in 0..200 {
        sheet.step(Seconds(0.5));
    }
    let snap = sheet.snapshot();
    let uptake_100s_mm = snap.uptake_depth() * 1.0e3;
    let elapsed_s = snap.state().time_s;

    Ok(Quickstart {
        es_20c_kpa,
        uptake_100s_mm,
        elapsed_s,
    })
}

fn main() -> Result<(), MoistureError> {
    let q = run()?;
    println!("Magnus-Tetens vapour pressure & Hall-Hoff sorptivity uptake");
    println!(
        "  e_s(20 C):               {:.4} kPa (textbook 2.3390 kPa, +/- 0.5%)",
        q.es_20c_kpa
    );
    println!(
        "  uptake after {:.0} s:      {:.4} mm  (textbook S*sqrt(100) = 1.0000 mm, +/- 3%)",
        q.elapsed_s, q.uptake_100s_mm
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At 20 °C the Magnus–Tetens saturation vapour pressure matches 2.339 kPa
    /// within 0.5%, and a porous sheet with sorptivity `0.1 mm/√s` absorbs
    /// `1.0 mm` of water after `100 s` within 3%.
    #[test]
    fn magnus_pressure_and_sorptivity_uptake() {
        let q = run().expect("moisture quickstart parameters are valid");
        let es_rel = (q.es_20c_kpa - 2.339).abs() / 2.339;
        assert!(
            es_rel <= 0.005,
            "e_s(20 C) = {:.5} kPa (rel err {:.4}%)",
            q.es_20c_kpa,
            es_rel * 100.0
        );
        assert!((q.elapsed_s - 100.0).abs() < 1e-9);
        let uptake_rel = (q.uptake_100s_mm - 1.0).abs();
        assert!(
            uptake_rel <= 0.03,
            "uptake_100s_mm = {:.5} mm (expected 1.0 +/- 3%)",
            q.uptake_100s_mm
        );
    }
}
