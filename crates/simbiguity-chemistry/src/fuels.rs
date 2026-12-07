//! The fuels people burned for light and warmth, and the flame each makes.
//!
//! Each [`Fuel`] is a row of measured or estimated numbers: how much heat a
//! kilogram releases, how big and hot its usual flame is, how much light
//! and soot it gives. [`crate::flames::Flame`] burns one of them.
//!
//! The rows run from a single candle (80 W) to an open fire (8 kW), so a
//! learner can compare them directly: a paraffin lamp gives about ten
//! candles' light for under four candles' heat, which is why lamps replaced
//! candles; a coal fire gives a hundred candles' heat and almost no light.

use crate::catalog::Basis;
use crate::flicker::puffing_frequency;

/// The density of paraffin wax, kg/m³.
pub const PARAFFIN_DENSITY: f64 = 900.0;

/// A fuel and the flame it usually makes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fuel {
    /// What it is called.
    pub name: &'static str,
    /// Heat released by burning one kilogram, J/kg.
    pub heat_of_combustion: f64,
    /// Heat output of its usual flame (one candle, one lamp at full wick,
    /// one gas jet, one grate fire), W.
    pub power: f64,
    /// Colour temperature of the flame's light, K.
    pub colour_temperature: f64,
    /// Visible light per watt of heat, lm/W.
    pub luminous_efficacy: f64,
    /// Soot made per kilogram of fuel burned, kg/kg.
    pub smoke_yield: f64,
    /// Width of the flame at its base, m (sets the flicker frequency).
    pub flame_diameter: f64,
    /// Visible flame height, m.
    pub flame_height: f64,
    /// Air speed that blows the flame out, m/s.
    pub blow_out_speed: f64,
    /// Oxygen fraction below which it goes out.
    pub limiting_oxygen: f64,
    /// How fast an untrimmed wick grows longer than it should, m/s. Zero
    /// for the plaited wicks of modern candles, which curl over and burn
    /// away; tallow candles' straight cotton wicks had to be "snuffed"
    /// (trimmed) every quarter of an hour or so.
    pub wick_growth: f64,
    /// How much of a draught reaches the flame (1 bare, about 0.2 inside a
    /// lamp's glass chimney).
    pub exposure: f64,
    /// Whether the numbers are measured or estimated.
    pub basis: Basis,
    /// Where the numbers come from.
    pub source: &'static str,
}

impl Fuel {
    /// The burning rate of its usual flame, kg/s: `power / ΔH`.
    pub fn burn_rate(&self) -> f64 {
        self.power / self.heat_of_combustion
    }

    /// Its usual luminous flux, lm.
    pub fn luminous_flux(&self) -> f64 {
        self.power * self.luminous_efficacy
    }

    /// The flame's puffing (flicker) frequency in still air, Hz.
    pub fn flicker_frequency(&self) -> f64 {
        puffing_frequency(self.flame_diameter)
    }
}

/// A paraffin-wax candle: 42 MJ/kg, 80 W, one candela.
pub const PARAFFIN_WAX: Fuel = Fuel {
    name: "paraffin wax candle",
    heat_of_combustion: 42.0e6,
    power: 80.0,
    colour_temperature: 1900.0,
    luminous_efficacy: 4.0 * core::f64::consts::PI / 80.0,
    smoke_yield: 0.001,
    flame_diameter: 0.0225,
    flame_height: 0.04,
    blow_out_speed: 2.0,
    limiting_oxygen: 0.16,
    wick_growth: 0.0,
    exposure: 1.0,
    basis: Basis::Measured,
    source: "Hamins, Bundy & Dillon, Characterization of candle flames, J. Fire Prot. Eng. 15 (2005): about 80 W; colour temperature 1850–1930 K; one candela by definition of the old unit",
};

/// A beeswax candle: burns a little slower and cleaner than paraffin.
pub const BEESWAX: Fuel = Fuel {
    name: "beeswax candle",
    heat_of_combustion: 41.0e6,
    power: 70.0,
    colour_temperature: 1900.0,
    luminous_efficacy: 0.17,
    smoke_yield: 0.0005,
    flame_diameter: 0.0225,
    flame_height: 0.038,
    blow_out_speed: 2.0,
    limiting_oxygen: 0.16,
    wick_growth: 0.0,
    exposure: 1.0,
    basis: Basis::Fitted,
    source: "Estimated from paraffin: heat of combustion of waxy esters about 41 MJ/kg; beeswax burns roughly 10 % slower",
};

/// A tallow candle: animal fat, cheaper, redder, smokier, and its wick has
/// to be snuffed.
pub const TALLOW: Fuel = Fuel {
    name: "tallow candle",
    heat_of_combustion: 39.5e6,
    power: 75.0,
    colour_temperature: 1800.0,
    luminous_efficacy: 0.12,
    smoke_yield: 0.004,
    flame_diameter: 0.0225,
    flame_height: 0.04,
    blow_out_speed: 2.0,
    limiting_oxygen: 0.16,
    wick_growth: 1.0e-5,
    exposure: 1.0,
    basis: Basis::Fitted,
    source: "Heat of combustion of animal fat about 39.5 MJ/kg; dimmer and smokier than wax and needing snuffing every 15–30 min (Faraday, The Chemical History of a Candle, 1861)",
};

/// Paraffin (kerosene) in a flat-wick lamp with a glass chimney, at full
/// wick: about 24 g/h and ten candles' light.
pub const LAMP_OIL: Fuel = Fuel {
    name: "paraffin oil lamp",
    heat_of_combustion: 43.1e6,
    power: 290.0,
    colour_temperature: 2000.0,
    luminous_efficacy: 0.43,
    smoke_yield: 0.002,
    flame_diameter: 0.03,
    flame_height: 0.05,
    blow_out_speed: 6.0,
    limiting_oxygen: 0.15,
    wick_growth: 0.0,
    exposure: 0.2,
    basis: Basis::Fitted,
    source: "Kerosene 43.1 MJ/kg; a 10-line lamp burns about 0.03 L/h (24 g/h) for about 10 candles; the chimney shields the flame",
};

/// Coal gas at a fishtail burner: 5 cubic feet an hour for sixteen candles.
pub const COAL_GAS: Fuel = Fuel {
    name: "coal gas fishtail jet",
    heat_of_combustion: 36.0e6,
    power: 700.0,
    colour_temperature: 1950.0,
    luminous_efficacy: 0.29,
    smoke_yield: 0.0005,
    flame_diameter: 0.05,
    flame_height: 0.06,
    blow_out_speed: 4.0,
    limiting_oxygen: 0.13,
    wick_growth: 0.0,
    exposure: 1.0,
    basis: Basis::Fitted,
    source: "Town gas about 18 MJ/m³ at 0.5 kg/m³; the 1860 Metropolitan Gas Act's standard: 5 ft³/h for 16 candles",
};

/// Air-dried oak logs on a hearth.
pub const OAK: Fuel = Fuel {
    name: "oak log fire",
    heat_of_combustion: 15.0e6,
    power: 8000.0,
    colour_temperature: 1300.0,
    luminous_efficacy: 0.02,
    smoke_yield: 0.01,
    flame_diameter: 0.3,
    flame_height: 0.4,
    blow_out_speed: 15.0,
    limiting_oxygen: 0.14,
    wick_growth: 0.0,
    exposure: 1.0,
    basis: Basis::Fitted,
    source: "Wood at 20 % moisture about 15 MJ/kg; an open fire burns about 2 kg/h",
};

/// Bituminous coal in a grate.
pub const COAL: Fuel = Fuel {
    name: "coal fire",
    heat_of_combustion: 28.0e6,
    power: 7000.0,
    colour_temperature: 1200.0,
    luminous_efficacy: 0.01,
    smoke_yield: 0.03,
    flame_diameter: 0.3,
    flame_height: 0.2,
    blow_out_speed: 15.0,
    limiting_oxygen: 0.14,
    wick_growth: 0.0,
    exposure: 1.0,
    basis: Basis::Fitted,
    source: "Bituminous coal about 28 MJ/kg; a grate burns about 1 kg/h; open coal fires made London's smoke",
};

/// Every fuel in the table.
pub const FUELS: [Fuel; 7] = [PARAFFIN_WAX, BEESWAX, TALLOW, LAMP_OIL, COAL_GAS, OAK, COAL];

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    /// The textbook candle: 80 W from wax that releases 42 MJ per kilogram
    /// burns 80 / 42 000 000 kg every second, which is 6.86 g an hour.
    #[test]
    fn eighty_watt_candle_burns_its_wax() {
        let grams_per_hour = PARAFFIN_WAX.burn_rate() * 3600.0 * 1000.0;
        assert!(
            close(grams_per_hour, 6.857, 6.86 * 0.01),
            "{grams_per_hour}"
        );
    }

    /// A candle gives about one candela in every direction, 4π ≈ 12.6
    /// lumens: the old unit of light was literally "one candle".
    #[test]
    fn candle_luminous_flux() {
        assert!(close(PARAFFIN_WAX.luminous_flux(), 12.6, 3.0));
        assert!(close(
            PARAFFIN_WAX.luminous_flux(),
            4.0 * core::f64::consts::PI,
            1e-9
        ));
    }

    /// The puffing law f = 1.5/√D gives a 2.25 cm candle flame 10 Hz, the
    /// flicker high-speed cameras record.
    #[test]
    fn candle_flicker_frequency() {
        assert!(close(PARAFFIN_WAX.flicker_frequency(), 10.0, 2.0));
    }

    /// A candle flame's light matches a black body near 1900 K, much
    /// redder than a 2700 K tungsten bulb.
    #[test]
    fn candle_flame_colour_temperature() {
        assert!(close(PARAFFIN_WAX.colour_temperature, 1900.0, 100.0));
    }

    /// Every row is physically sensible: positive heat and power, light
    /// under 1 lm/W (flames are poor lamps), an oxygen limit below fresh
    /// air, and a source cited.
    #[test]
    fn every_fuel_row_is_sensible() {
        for fuel in FUELS {
            assert!(fuel.heat_of_combustion > 1.0e6, "{}", fuel.name);
            assert!(fuel.power > 0.0 && fuel.burn_rate() > 0.0, "{}", fuel.name);
            assert!(fuel.luminous_efficacy < 1.0, "{}", fuel.name);
            assert!(fuel.limiting_oxygen < 0.2095, "{}", fuel.name);
            assert!((0.0..=1.0).contains(&fuel.exposure), "{}", fuel.name);
            assert!(!fuel.source.is_empty(), "{}", fuel.name);
        }
    }

    /// Why oil lamps replaced candles: a paraffin lamp gives far more light
    /// per watt of heat than a wax candle, and a log fire far less.
    #[test]
    fn a_lamp_is_a_better_light_than_a_candle_or_a_fire() {
        let per_watt = |f: &Fuel| f.luminous_flux() / f.power;
        assert!(per_watt(&LAMP_OIL) > 2.0 * per_watt(&PARAFFIN_WAX));
        assert!(per_watt(&OAK) < per_watt(&PARAFFIN_WAX));
        assert!(LAMP_OIL.luminous_flux() > 9.0 * PARAFFIN_WAX.luminous_flux());
    }

    /// A bigger flame puffs more slowly: a 30 cm log fire flickers under
    /// 3 Hz, a candle near 10.
    #[test]
    fn bigger_flames_flicker_more_slowly() {
        assert!(OAK.flicker_frequency() < 3.0);
        assert!(OAK.flicker_frequency() < PARAFFIN_WAX.flicker_frequency());
    }
}
