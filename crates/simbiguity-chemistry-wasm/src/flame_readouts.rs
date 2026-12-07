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

use std::format;
use std::string::String;

use simbiguity_chemistry::flicker::puffing_frequency;
use simbiguity_chemistry::Flame;
use simbiguity_core::Simulation;
use simbiguity_plot::json::{hex, push_item, quote};

use crate::flame_kind::{FlameChart, FlameKind};
use crate::flame_picture::flame_colour;
use crate::flame_view::FlameView;
use crate::readouts::{basis, span};

/// Lumens in one candle's light: one candela in every direction, 4π.
pub const CANDLE_LUMENS: f64 = 4.0 * core::f64::consts::PI;

/// Formats a number of candles' light ("about 1 candle").
pub fn candles(lumens: f64) -> String {
    let n = lumens / CANDLE_LUMENS;
    if !(0.95..1.05).contains(&n) {
        format!("{lumens:.1} lm (about {n:.1} candles)")
    } else {
        format!("{lumens:.1} lm (about 1 candle)")
    }
}

/// The fuel left, in grams, and for a candle how much of it is left too.
pub fn fuel_left_text(fuel_left: f64, candle_length: Option<f64>) -> String {
    let grams = fuel_left * 1000.0;
    match candle_length {
        Some(l) => format!("{grams:.1} g ({:.1} cm of candle)", l * 100.0),
        None => format!("{grams:.1} g"),
    }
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
        format!("{setting:.2}")
    } else {
        String::from("null")
    }
}

/// The table rows, as a JSON list of `[what, how much]` pairs: light,
/// heat, colour, burning, fuel left, burn-out time, smoke, flicker, lean,
/// air at the flame and the plume above.
pub fn rows(flame: &Flame) -> String {
    let s = flame.state();
    let mut rows = String::new();
    let mut row = |name: &str, value: String| {
        push_item(&mut rows, format!("[{},{}]", quote(name), quote(&value)));
    };
    row("Light given", candles(s.luminous_flux));
    row("Heat given", format!("{:.0} W", s.heat_output));
    row(
        "Colour temperature",
        format!("{:.0} K", s.colour_temperature),
    );
    row(
        "Burning",
        format!("{:.2} g of fuel an hour", s.burn_rate * 3.6e6),
    );
    row(
        "Fuel left",
        fuel_left_text(s.fuel_left, flame.candle_length()),
    );
    row("Burns out in", burns_out_text(s.fuel_left, s.burn_rate));
    row(
        "Smoke",
        format!("{:.1} mg of soot an hour", s.smoke_rate * 3.6e9),
    );
    row(
        "Flicker",
        format!("{:.1} Hz", puffing_frequency(flame.fuel().flame_diameter)),
    );
    row("Lean", format!("{:.0}°", s.lean.to_degrees()));
    row("Air at the flame", format!("{:.2} m/s", flame.air_speed()));
    row(
        "Hot air rising 50 cm above",
        format!("{:.2} m/s", flame.plume_speed(0.5)),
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
    format!(
        "{{\"time\":{},\"axes\":{},\"secondAxes\":{},\"door\":{},\"wick\":{},\"lit\":{},\"colour\":\"{}\",\"rows\":[{}],\"fuel\":{{\"name\":{},\"basis\":\"{}\",\"source\":{}}}}}",
        quote(&span(scene.time())),
        quote(&kind.caption(FlameChart::Light)),
        quote(&kind.caption(FlameChart::Second)),
        door_json(scene.door_open()),
        wick_json(kind, flame.setting()),
        s.lit,
        hex([rgb[0], rgb[1], rgb[2], 1.0]),
        rows(flame),
        quote(fuel.name),
        basis(fuel.basis),
        quote(fuel.source),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_chemistry::flame_scenes::household_candle;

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

    /// A fresh household candle reads one candle's light, 80 W, 1900 K and
    /// 6.86 g an hour, in eleven rows.
    #[test]
    fn rows_describe_a_fresh_candle() {
        let text = rows(&household_candle().unwrap());
        assert!(text.contains("[\"Light given\",\"12.6 lm (about 1 candle)\"]"));
        assert!(text.contains("[\"Heat given\",\"80 W\"]"));
        assert!(text.contains("[\"Colour temperature\",\"1900 K\"]"));
        assert!(text.contains("6.86 g of fuel an hour"));
        assert_eq!(text.matches("],[").count(), 10);
    }
}
