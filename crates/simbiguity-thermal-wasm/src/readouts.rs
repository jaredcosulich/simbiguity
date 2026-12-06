//! The words and numbers beside the chart, formatted here so the page only
//! copies them into place.
//!
//! [`json`] describes a running scene as
//!
//! ```text
//! { "time": "12 min 30 s", "heater": "on" | "off" | null, "heaterWatts": "1500 W",
//!   "probes":  [{ "name": "tea", "celsius": "42.1 °C", "color": "#d9401a" }, …],
//!   "gauges":  [{ "name": "off the open top", "watts": "1.1 W" }, …],
//!   "circuit": [{ "part": "tea", "as": "capacitor", "value": "1046 J/K" }, …] }
//! ```
//!
//! The `circuit` list is the same network read as an electric circuit: each
//! mass is a capacitor (its heat capacity), each boundary a battery holding
//! a fixed temperature, the heater a current source, and each watched link a
//! resistor of `1/G` kelvin per watt.

use std::format;
use std::string::String;

use crate::{View, COLORS};

/// Writes `s` as a JSON string literal (quotes, backslashes and control
/// characters escaped).
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A duration as a learner would say it: `"45 s"`, `"12 min 30 s"`,
/// `"3 h 05 min"`.
pub fn duration(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s < 60 {
        format!("{s} s")
    } else if s < 3600 {
        format!("{} min {:02} s", s / 60, s % 60)
    } else {
        format!("{} h {:02} min", s / 3600, (s % 3600) / 60)
    }
}

/// An RGBA colour (linear 0..1) as `#rrggbb`.
pub fn hex(c: [f32; 4]) -> String {
    let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
}

/// A thermal resistance in K/W with sensible precision.
pub fn resistance(conductance: f64) -> String {
    if conductance <= 0.0 {
        return String::from("open (no heat flows)");
    }
    let r = 1.0 / conductance;
    if r >= 10.0 {
        format!("{r:.0} K/W")
    } else if r >= 0.1 {
        format!("{r:.2} K/W")
    } else {
        format!("{r:.4} K/W")
    }
}

/// The chart's tick labels as `[[text, x, y], …]` for `plot-labels.js`,
/// skipping any that fell off the chart.
pub fn labels_json(labels: &[(String, f64, f64)]) -> String {
    let mut out = String::from("[");
    for (text, x, y) in labels
        .iter()
        .filter(|(_, x, y)| x.is_finite() && y.is_finite())
    {
        if out.len() > 1 {
            out.push(',');
        }
        out.push_str(&format!("[{},{x},{y}]", quote(text)));
    }
    out.push(']');
    out
}

/// The readouts for `view`, in the shape the module docs describe.
pub fn json(view: &View) -> String {
    let scene = view.scene();
    let mut circuit = String::new();
    let probes = probes_json(view, &mut circuit);
    if let Some(node) = scene.heater {
        let watts = scene.network.power(node).unwrap_or(0.0);
        push_item(
            &mut circuit,
            circuit_entry("heater", "current source", &format!("{watts:.0} W")),
        );
    }
    let gauges = gauges_json(view, &mut circuit);
    let (_, unit) = view.kind().time_unit();
    let axes = format!("Temperature in °C (up) against time in {unit} (across)");
    format!(
        "{{\"time\":{},\"axes\":{},\"heater\":{},\"heaterWatts\":\"{:.0} W\",\"probes\":[{probes}],\"gauges\":[{gauges}],\"circuit\":[{circuit}]}}",
        quote(&duration(view.time())),
        quote(&axes),
        heater_json(scene.heater.is_some(), view.heater_on()),
        scene.heater_watts
    )
}

/// Appends `item` to a JSON list body, with a comma before every item but
/// the first.
pub fn push_item(list: &mut String, item: String) {
    if !list.is_empty() {
        list.push(',');
    }
    list.push_str(&item);
}

/// One row of the circuit table: `part` acts `as` a circuit element of
/// `value`.
pub fn circuit_entry(part: &str, role: &str, value: &str) -> String {
    format!(
        "{{\"part\":{},\"as\":{},\"value\":{}}}",
        quote(part),
        quote(role),
        quote(value)
    )
}

/// The circuit role of a probed node: a mass is a capacitor of its heat
/// capacity, a boundary a battery holding its temperature.
pub fn node_as_circuit(capacity: Option<f64>, celsius: f64) -> (&'static str, String) {
    match capacity {
        Some(c) => ("capacitor", format!("{c:.0} J/K")),
        None => ("battery", format!("held at {celsius:.1} °C")),
    }
}

/// The heater state for the page: `null` with no heater, else `"on"` or
/// `"off"`.
pub fn heater_json(has_heater: bool, on: bool) -> &'static str {
    match (has_heater, on) {
        (false, _) => "null",
        (true, true) => "\"on\"",
        (true, false) => "\"off\"",
    }
}

/// The probes list body (name, °C, curve colour), adding each probe's
/// circuit role to `circuit` as it goes.
fn probes_json(view: &View, circuit: &mut String) -> String {
    let net = &view.scene().network;
    let mut probes = String::new();
    for (i, p) in view.scene().probes.iter().enumerate() {
        let t = view.celsius(p.node);
        push_item(
            &mut probes,
            format!(
                "{{\"name\":{},\"celsius\":\"{t:.1} °C\",\"color\":\"{}\"}}",
                quote(p.name),
                hex(COLORS[i % COLORS.len()])
            ),
        );
        let (role, value) = node_as_circuit(net.capacity(p.node).ok().flatten(), t);
        push_item(circuit, circuit_entry(p.name, role, &value));
    }
    probes
}

/// The gauges list body (name, W), adding each watched link to `circuit`
/// as a resistor.
fn gauges_json(view: &View, circuit: &mut String) -> String {
    let net = &view.scene().network;
    let mut gauges = String::new();
    for g in &view.scene().gauges {
        let q = net.flow(g.link).unwrap_or(0.0);
        push_item(
            &mut gauges,
            format!("{{\"name\":{},\"watts\":\"{q:.1} W\"}}", quote(g.name)),
        );
        let r = resistance(net.conductance(g.link).unwrap_or(0.0));
        push_item(circuit, circuit_entry(g.name, "resistor", &r));
    }
    gauges
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::Kind;

    /// Quotes, backslashes and control characters are escaped so any name
    /// is a valid JSON string; ordinary text and symbols like ° and ²
    /// pass through untouched.
    #[test]
    fn quote_escapes_json_specials() {
        assert_eq!(quote("tea"), "\"tea\"");
        assert_eq!(quote("18 m² at 5 °C"), "\"18 m² at 5 °C\"");
        assert_eq!(quote("a\"b\\c"), "\"a\\\"b\\\\c\"");
        assert_eq!(quote("x\ny"), "\"x\\u000ay\"");
    }

    /// Durations read the way a person says them: seconds under a minute,
    /// minutes and seconds under an hour, then hours and minutes.
    #[test]
    fn duration_reads_like_speech() {
        assert_eq!(duration(45.9), "45 s");
        assert_eq!(duration(750.0), "12 min 30 s");
        assert_eq!(duration(3.0 * 3600.0 + 300.0), "3 h 05 min");
        assert_eq!(duration(-5.0), "0 s");
    }

    /// Colours become CSS hex: full red is `#ff0000`, and out-of-range
    /// channels are clamped rather than wrapping.
    #[test]
    fn hex_turns_rgba_into_css() {
        assert_eq!(hex([1.0, 0.0, 0.0, 1.0]), "#ff0000");
        assert_eq!(hex([0.5, 2.0, -1.0, 1.0]), "#80ff00");
    }

    /// Resistance is shown as 1/G with sensible digits: a 0.5 W/K link is
    /// 2.00 K/W, a leaky 36 W/K wall 0.0278 K/W, a 0.02 W/K gap 50 K/W, and
    /// a link carrying nothing is "open".
    #[test]
    fn resistance_picks_its_precision() {
        assert_eq!(resistance(0.5), "2.00 K/W");
        assert_eq!(resistance(36.0), "0.0278 K/W");
        assert_eq!(resistance(0.02), "50 K/W");
        assert_eq!(resistance(0.0), "open (no heat flows)");
    }

    /// Tick labels become `[[text, x, y], …]`, dropping any whose position
    /// is not a finite number.
    #[test]
    fn labels_json_skips_unplaceable_labels() {
        let labels = vec![
            (String::from("0"), 10.0, 20.0),
            (String::from("bad"), f64::NAN, 0.0),
            (String::from("30"), 50.5, 20.0),
        ];
        assert_eq!(labels_json(&labels), "[[\"0\",10,20],[\"30\",50.5,20]]");
        assert_eq!(labels_json(&[]), "[]");
    }

    /// List bodies get commas between items, never before the first.
    #[test]
    fn push_item_separates_with_commas() {
        let mut list = String::new();
        push_item(&mut list, String::from("1"));
        push_item(&mut list, String::from("2"));
        assert_eq!(list, "1,2");
    }

    /// The circuit reading of the network: a mass is a capacitor of its
    /// heat capacity, a boundary a battery at its temperature, and each
    /// row is a small JSON object.
    #[test]
    fn circuit_rows_name_the_analogous_part() {
        assert_eq!(
            node_as_circuit(Some(1045.4), 50.0),
            ("capacitor", String::from("1045 J/K"))
        );
        assert_eq!(
            node_as_circuit(None, 20.04),
            ("battery", String::from("held at 20.0 °C"))
        );
        assert_eq!(
            circuit_entry("tea", "capacitor", "1045 J/K"),
            "{\"part\":\"tea\",\"as\":\"capacitor\",\"value\":\"1045 J/K\"}"
        );
    }

    /// The heater field is `null` when there is nothing to switch, so the
    /// page can hide the button.
    #[test]
    fn heater_json_is_null_without_a_heater() {
        assert_eq!(heater_json(false, true), "null");
        assert_eq!(heater_json(true, true), "\"on\"");
        assert_eq!(heater_json(true, false), "\"off\"");
    }

    /// The tea's readouts at the start: time 0 s, no heater, the tea at
    /// 80.0 °C in the first colour, and the mug read as a capacitor in the
    /// circuit list.
    #[test]
    fn tea_readouts_describe_the_starting_cup() {
        let view = View::new(Kind::Tea).unwrap();
        let text = json(&view);
        assert!(text.starts_with("{\"time\":\"0 s\""), "{text}");
        assert!(text.contains("\"heater\":null"));
        assert!(text.contains("{\"name\":\"tea\",\"celsius\":\"80.0 °C\",\"color\":\"#d9401a\"}"));
        assert!(text.contains("\"part\":\"mug\",\"as\":\"capacitor\""));
        assert!(text.contains("\"part\":\"room\",\"as\":\"battery\""));
        assert!(text.contains("against time in min"));
    }

    /// The room's readouts carry the fire as a current source and each
    /// heat-loss path as a resistor, with the heater on.
    #[test]
    fn room_readouts_show_the_fire_and_its_resistors() {
        let view = View::new(Kind::Room).unwrap();
        let text = json(&view);
        assert!(text.contains("\"heater\":\"on\",\"heaterWatts\":\"1500 W\""));
        assert!(
            text.contains("{\"part\":\"heater\",\"as\":\"current source\",\"value\":\"1500 W\"}")
        );
        assert!(text.contains("\"part\":\"out in draughts\",\"as\":\"resistor\""));
        assert!(text.contains("against time in h"));
    }
}
