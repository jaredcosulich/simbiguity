//! Cross-crate acceptance test verifying that `simbiguity-props`'s candle
//! matches `simbiguity-chemistry`'s `PARAFFIN_WAX` fuel without introducing
//! an Engine dependency into the Presentation props crate.

use simbiguity::chemistry::flames::{Flame, PARAFFIN_DENSITY, PARAFFIN_WAX};
use simbiguity::prelude::Simulation;
use simbiguity::props::clutter::candlestick;

/// Required acceptance test: the candlestick's candle diameter and exposed
/// `flame_diameter` match `PARAFFIN_WAX.flame_diameter` (`0.0225 m ± 5%`),
/// the flame position sits at the wick tip, and `to_prop_lit()` places the
/// emissive flame directly at `flame_position`.
#[test]
fn candle_matches_the_paraffin_fuel() {
    let expected = 0.0225_f64;
    let tol = expected * 0.05;

    // 1. Verify PARAFFIN_WAX itself matches the 0.0225 m ± 5% reference.
    assert!(
        (PARAFFIN_WAX.flame_diameter - expected).abs() <= tol,
        "PARAFFIN_WAX.flame_diameter {} outside 0.0225 ± 5%",
        PARAFFIN_WAX.flame_diameter
    );

    // 2. Verify candlestick geometry and metadata against PARAFFIN_WAX across seeds.
    for seed in [101_u64, 202, 303] {
        let cs = candlestick(seed).unwrap();
        assert!(
            (cs.flame_diameter - PARAFFIN_WAX.flame_diameter).abs() <= tol,
            "candlestick flame_diameter {} differs from PARAFFIN_WAX {} by > 5%",
            cs.flame_diameter,
            PARAFFIN_WAX.flame_diameter
        );

        let wax_part = cs
            .candle
            .parts
            .iter()
            .find(|p| p.material == "paraffin-wax")
            .expect("candle must use paraffin-wax catalog material");
        let wax_size = wax_part.mesh.bounds().size();
        assert!(
            (wax_size.x - PARAFFIN_WAX.flame_diameter).abs() <= tol
                && (wax_size.z - PARAFFIN_WAX.flame_diameter).abs() <= tol,
            "wax diameter ({:.5}, {:.5}) differs from PARAFFIN_WAX.flame_diameter {:.5} by > 5%",
            wax_size.x,
            wax_size.z,
            PARAFFIN_WAX.flame_diameter
        );

        // 3. Flame position sits right at the exposed cotton wick tip.
        let wick_part = cs
            .candle
            .parts
            .iter()
            .find(|p| p.material == "linen")
            .expect("candle must have a cotton/linen wick part");
        let wb = wick_part.mesh.bounds();
        assert!(
            cs.flame_position.x >= wb.min.x - 1e-4 && cs.flame_position.x <= wb.max.x + 1e-4,
            "flame_position.x {} not aligned with wick x ∈ [{}, {}]",
            cs.flame_position.x,
            wb.min.x,
            wb.max.x
        );
        assert!(
            cs.flame_position.z >= wb.min.z - 1e-4 && cs.flame_position.z <= wb.max.z + 1e-4,
            "flame_position.z {} not aligned with wick z ∈ [{}, {}]",
            cs.flame_position.z,
            wb.min.z,
            wb.max.z
        );
        assert!(
            cs.flame_position.y >= wb.min.y && cs.flame_position.y <= wb.max.y + 1e-4,
            "flame_position.y {} not on wick y ∈ [{}, {}]",
            cs.flame_position.y,
            wb.min.y,
            wb.max.y
        );

        // 4. Lit candlestick places the emissive flame mesh directly at flame_position.
        let lit = cs.to_prop_lit();
        let flame_part = lit
            .parts
            .iter()
            .find(|p| p.emissive > 0.0)
            .expect("lit candlestick must emit an emissive flame part");
        let fb = flame_part.mesh.bounds();
        assert!(
            (fb.min.y - cs.flame_position.y).abs() <= 1e-4,
            "emissive flame base y {} != flame_position.y {}",
            fb.min.y,
            cs.flame_position.y
        );

        // 5. Candle shaft dimensions instantiate a valid chemistry Flame with PARAFFIN_WAX.
        let flame = Flame::candle(
            PARAFFIN_WAX,
            wax_size.y,
            cs.flame_diameter,
            PARAFFIN_DENSITY,
            seed,
        )
        .expect("candlestick geometry must construct a valid PARAFFIN_WAX Flame");
        assert!(flame.state().lit);
    }
}
