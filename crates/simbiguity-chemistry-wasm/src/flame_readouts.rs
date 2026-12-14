//! The words and numbers beside a flame scene's charts, formatted here so
//! the page only copies them into place.
//!
//! [`json`] describes a running flame scene as
//!
//! ```text
//! { "time": "1 h 02 min", "axes": "…", "secondAxes": "…",
//!   "door": "open" | "shut" | null, "wick": 0.6 | null,
//!   "lit": true, "colour": "#ffa040",
//!   "rows": [["Light given", "12.6 lm (about 1 candle)"], …],
//!   "fuel": { "name": "…", "basis": "measured", "source": "…" } }
//! ```

use std::string::String;

use simbiguity_chemistry::flicker::{puffing_frequency, ROOM_KELVIN};
use simbiguity_chemistry::{kelvin_to_celsius, Flame};
use simbiguity_core::Simulation;
use simbiguity_plot::json::{hex, push_fixed, push_item, quote};

use crate::flame_kind::{FlameChart, FlameKind};
use crate::flame_picture::flame_colour;
use crate::flame_view::FlameView;
use crate::readouts::{basis, span};

/// Lumens in one candle's light: one candela in every direction, 4π.
pub const CANDLE_LUMENS: f64 = 4.0 * core::f64::consts::PI;

fn fixed_suffix(value: f64, decimals: u32, suffix: &str) -> String {
    let mut out = String::with_capacity(16 + suffix.len());
    push_fixed(&mut out, value, decimals);
    out.push_str(suffix);
    out
}

/// Formats a number of candles' light ("about 1 candle").
pub fn candles(lumens: f64) -> String {
    let n = lumens / CANDLE_LUMENS;
    let mut out = String::with_capacity(32);
    push_fixed(&mut out, lumens, 1);
    if !(0.95..1.05).contains(&n) {
        out.push_str(" lm (about ");
        push_fixed(&mut out, n, 1);
        out.push_str(" candles)");
    } else {
        out.push_str(" lm (about 1 candle)");
    }
    out
}

/// The fuel left, in grams, and for a candle how much of it is left too.
pub fn fuel_left_text(fuel_left: f64, candle_length: Option<f64>) -> String {
    let grams = fuel_left * 1000.0;
    let mut out = String::with_capacity(32);
    push_fixed(&mut out, grams, 1);
    match candle_length {
        Some(l) => {
            out.push_str(" g (");
            push_fixed(&mut out, l * 100.0, 1);
            out.push_str(" cm of candle)");
        }
        None => out.push_str(" g"),
    }
    out
}

/// How long the fuel left lasts at the rate it is burning, or a dash for a
/// flame that is not burning.
pub fn burns_out_text(fuel_left: f64, burn_rate: f64) -> String {
    if burn_rate > 0.0 {
        span(fuel_left / burn_rate)
    } else {
        String::from("—")
    }
}

/// The door for the page: `null` with no door, else `"open"` or `"shut"`.
pub fn door_json(door: Option<bool>) -> &'static str {
    match door {
        None => "null",
        Some(true) => "\"open\"",
        Some(false) => "\"shut\"",
    }
}

/// The wick setting for the page, as a number, or `null` for the scenes
/// whose wick cannot be turned.
pub fn wick_json(kind: FlameKind, setting: f64) -> String {
    if kind == FlameKind::Lamp {
        fixed_suffix(setting, 2, "")
    } else {
        String::from("null")
    }
}

/// Formats a plume temperature above room temperature (`ROOM_KELVIN`):
/// absolute Celsius plus the excess in kelvin, e.g. `"212 °C (+192 K)"`.
pub fn plume_temp_text(excess: f64) -> String {
    let mut out = String::with_capacity(24);
    push_fixed(&mut out, kelvin_to_celsius(ROOM_KELVIN + excess), 0);
    out.push_str(" °C (+");
    push_fixed(&mut out, excess, 0);
    out.push_str(" K)");
    out
}

/// The table rows, as a JSON list of `[what, how much]` pairs: light,
/// heat, colour, burning, fuel left, burn-out time, smoke, flicker, lean,
/// air at the flame, the plume speed and temperatures above, and radiant
/// heat at 10 cm.
pub fn rows(flame: &Flame) -> String {
    let s = flame.state();
    let mut rows = String::new();
    let mut row = |name: &str, value: String| {
        let mut entry = String::with_capacity(name.len() + value.len() + 8);
        entry.push('[');
        entry.push_str(&quote(name));
        entry.push(',');
        entry.push_str(&quote(&value));
        entry.push(']');
        push_item(&mut rows, entry);
    };
    row("Light given", candles(s.luminous_flux));
    row("Heat given", fixed_suffix(s.heat_output, 0, " W"));
    row(
        "Colour temperature",
        fixed_suffix(s.colour_temperature, 0, " K"),
    );
    row(
        "Burning",
        fixed_suffix(s.burn_rate * 3.6e6, 2, " g of fuel an hour"),
    );
    row(
        "Fuel left",
        fuel_left_text(s.fuel_left, flame.candle_length()),
    );
    row("Burns out in", burns_out_text(s.fuel_left, s.burn_rate));
    row(
        "Smoke",
        fixed_suffix(s.smoke_rate * 3.6e9, 1, " mg of soot an hour"),
    );
    row(
        "Flicker",
        fixed_suffix(puffing_frequency(flame.fuel().flame_diameter), 1, " Hz"),
    );
    row("Lean", fixed_suffix(s.lean.to_degrees(), 0, "°"));
    row(
        "Air at the flame",
        fixed_suffix(flame.air_speed(), 2, " m/s"),
    );
    row(
        "Hot air rising 50 cm above",
        fixed_suffix(flame.plume_speed(0.5), 2, " m/s"),
    );
    let excess_10 = flame
        .plume_excess_temperature(0.10, ROOM_KELVIN)
        .unwrap_or(0.0);
    let excess_20 = flame
        .plume_excess_temperature(0.20, ROOM_KELVIN)
        .unwrap_or(0.0);
    let radiant_10 = flame.radiant_flux(0.10).unwrap_or(0.0);
    row("Plume temperature 10 cm above", plume_temp_text(excess_10));
    row("Plume temperature 20 cm above", plume_temp_text(excess_20));
    row(
        "Radiant heat at 10 cm",
        fixed_suffix(radiant_10, 0, " W/m²"),
    );
    rows
}

/// The readouts JSON for `view` (shape in the module docs).
pub fn json(view: &FlameView) -> String {
    let scene = view.scene();
    let flame = &scene.flame;
    let s = flame.state();
    let fuel = flame.fuel();
    let kind = view.kind();
    let rgb = flame_colour(s.colour_temperature);
    let row_list = rows(flame);
    let mut out = String::with_capacity(256 + row_list.len());
    out.push_str("{\"time\":");
    out.push_str(&quote(&span(scene.time())));
    out.push_str(",\"axes\":");
    out.push_str(&quote(&kind.caption(FlameChart::Light)));
    out.push_str(",\"secondAxes\":");
    out.push_str(&quote(&kind.caption(FlameChart::Second)));
    out.push_str(",\"door\":");
    out.push_str(door_json(scene.door_open()));
    out.push_str(",\"wick\":");
    out.push_str(&wick_json(kind, flame.setting()));
    out.push_str(",\"lit\":");
    out.push_str(if s.lit { "true" } else { "false" });
    out.push_str(",\"colour\":\"");
    out.push_str(&hex([rgb[0], rgb[1], rgb[2], 1.0]));
    out.push_str("\",\"rows\":[");
    out.push_str(&row_list);
    out.push_str("],\"fuel\":{\"name\":");
    out.push_str(&quote(fuel.name));
    out.push_str(",\"basis\":\"");
    out.push_str(basis(fuel.basis));
    out.push_str("\",\"source\":");
    out.push_str(&quote(fuel.source));
    out.push_str("}}");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_chemistry::flame_scenes::household_candle;
    use std::format;

    /// 12.6 lm is one candle's light (4π lumens); 126 lm is ten.
    #[test]
    fn candles_counts_candles_of_light() {
        assert_eq!(candles(CANDLE_LUMENS), "12.6 lm (about 1 candle)");
        assert_eq!(
            candles(10.0 * CANDLE_LUMENS),
            "125.7 lm (about 10.0 candles)"
        );
        assert_eq!(candles(0.0), "0.0 lm (about 0.0 candles)");
    }

    /// A candle's fuel is told in grams and centimetres of candle; a
    /// lamp's in grams alone.
    #[test]
    fn fuel_left_text_names_the_candle_length() {
        assert_eq!(
            fuel_left_text(0.0342, Some(0.1)),
            "34.2 g (10.0 cm of candle)"
        );
        assert_eq!(fuel_left_text(0.25, None), "250.0 g");
    }

    /// 34.2 g at 6.86 g an hour lasts just under five hours; a flame that
    /// is not burning never burns out.
    #[test]
    fn burns_out_text_divides_fuel_by_rate() {
        assert_eq!(burns_out_text(0.0342, 80.0 / 42.0e6), "4 h 59 min");
        assert_eq!(burns_out_text(0.0342, 0.0), "—");
    }

    /// Door and wick become JSON the page can test for null.
    #[test]
    fn door_and_wick_json() {
        assert_eq!(door_json(None), "null");
        assert_eq!(door_json(Some(true)), "\"open\"");
        assert_eq!(door_json(Some(false)), "\"shut\"");
        assert_eq!(wick_json(FlameKind::Lamp, 0.6), "0.60");
        assert_eq!(wick_json(FlameKind::Door, 0.6), "null");
    }

    /// Plume excess temperatures are formatted as Celsius above room
    /// temperature alongside the kelvin excess.
    #[test]
    fn plume_temp_text_formats_celsius_and_excess() {
        assert_eq!(plume_temp_text(0.0), "20 °C (+0 K)");
        assert_eq!(plume_temp_text(191.6), "212 °C (+192 K)");
        assert_eq!(plume_temp_text(800.0), "820 °C (+800 K)");
    }

    /// A fresh household candle reads one candle's light, 80 W, 1900 K,
    /// 6.86 g an hour, plume temperatures at 10 and 20 cm, and radiant heat
    /// at 10 cm, in fourteen rows.
    #[test]
    fn rows_describe_a_fresh_candle() {
        let text = rows(&household_candle().unwrap());
        assert!(text.contains("[\"Light given\",\"12.6 lm (about 1 candle)\"]"));
        assert!(text.contains("[\"Heat given\",\"80 W\"]"));
        assert!(text.contains("[\"Colour temperature\",\"1900 K\"]"));
        assert!(text.contains("6.86 g of fuel an hour"));
        assert!(text.contains("[\"Plume temperature 10 cm above\",\"212 °C (+192 K)\"]"));
        assert!(text.contains("[\"Plume temperature 20 cm above\",\"77 °C (+57 K)\"]"));
        assert!(text.contains("[\"Radiant heat at 10 cm\",\"191 W/m²\"]"));
        assert_eq!(text.matches("],[").count(), 13);
    }

    /// Putting a candle out drops its plume temperature readouts to room
    /// temperature (+0 K) and its radiant flux to 0 W/m².
    #[test]
    fn plume_rows_drop_to_zero_when_candle_is_put_out() {
        let mut candle = household_candle().unwrap();
        candle.put_out();
        candle.step(simbiguity_core::Seconds(1.0));
        let text = rows(&candle);
        assert!(text.contains("[\"Plume temperature 10 cm above\",\"20 °C (+0 K)\"]"));
        assert!(text.contains("[\"Plume temperature 20 cm above\",\"20 °C (+0 K)\"]"));
        assert!(text.contains("[\"Radiant heat at 10 cm\",\"0 W/m²\"]"));
    }

    /// Turning a flame's wick setting down cools its plume temperature rows
    /// and reduces its radiant heat readout proportionally.
    #[test]
    fn plume_rows_cool_when_wick_is_turned_down() {
        let full = household_candle().unwrap();
        let mut turned_down = household_candle().unwrap();
        turned_down
            .set_setting(0.5)
            .expect("0.5 is a valid wick setting");
        turned_down.step(simbiguity_core::Seconds(1.0));

        let full_10 = full.plume_excess_temperature(0.10, ROOM_KELVIN).unwrap();
        let low_10 = turned_down
            .plume_excess_temperature(0.10, ROOM_KELVIN)
            .unwrap();
        let low_20 = turned_down
            .plume_excess_temperature(0.20, ROOM_KELVIN)
            .unwrap();
        let low_rad = turned_down.radiant_flux(0.10).unwrap();
        assert!(low_10 < full_10);

        let text = rows(&turned_down);
        assert!(text.contains(&format!(
            "[\"Plume temperature 10 cm above\",\"{}\"]",
            plume_temp_text(low_10)
        )));
        assert!(text.contains(&format!(
            "[\"Plume temperature 20 cm above\",\"{}\"]",
            plume_temp_text(low_20)
        )));
        assert!(text.contains(&format!(
            "[\"Radiant heat at 10 cm\",\"{low_rad:.0} W/m²\"]"
        )));
    }
}
