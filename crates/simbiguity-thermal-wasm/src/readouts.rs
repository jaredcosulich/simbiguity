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

use std::string::String;

use simbiguity_plot::json::{hex, push_fixed, push_u64, push_u64_padded2, quote};

use crate::fin::write_fin_readouts;
use crate::view::Kind;
use crate::{View, COLORS};

/// A duration as a learner would say it: `"45 s"`, `"12 min 30 s"`,
/// `"3 h 05 min"`.
pub fn duration(seconds: f64) -> String {
    let mut out = String::new();
    write_duration(&mut out, seconds);
    out
}

fn write_duration(out: &mut String, seconds: f64) {
    let s = seconds.max(0.0) as u64;
    if s < 60 {
        push_u64(out, s);
        out.push_str(" s");
    } else if s < 3600 {
        push_u64(out, s / 60);
        out.push_str(" min ");
        push_u64_padded2(out, s % 60);
        out.push_str(" s");
    } else {
        push_u64(out, s / 3600);
        out.push_str(" h ");
        push_u64_padded2(out, (s % 3600) / 60);
        out.push_str(" min");
    }
}

/// A thermal resistance in K/W with sensible precision.
pub fn resistance(conductance: f64) -> String {
    let mut out = String::new();
    write_resistance(&mut out, conductance);
    out
}

fn write_resistance(out: &mut String, conductance: f64) {
    if conductance <= 0.0 {
        out.push_str("open (no heat flows)");
        return;
    }
    let r = 1.0 / conductance;
    let dec = if r >= 10.0 {
        0
    } else if r >= 0.1 {
        2
    } else {
        4
    };
    push_fixed(out, r, dec);
    out.push_str(" K/W");
}

/// The readouts for `view`, in the shape the module docs describe.
pub fn json(view: &View) -> String {
    let scene = view.scene();
    let mut out = String::with_capacity(512);
    let mut circuit = String::with_capacity(256);
    let (_, unit) = view.kind().time_unit();

    out.push_str("{\"time\":\"");
    write_duration(&mut out, view.time());
    out.push_str("\",\"axes\":\"Temperature in °C (up) against ");
    if view.kind() == Kind::Fin {
        out.push_str("distance along the fin in mm");
    } else {
        out.push_str("time in ");
        out.push_str(unit);
    }
    out.push_str(" (across)\",\"heater\":");
    out.push_str(heater_json(scene.heater.is_some(), view.heater_on()));
    out.push_str(",\"heaterWatts\":\"");
    push_fixed(&mut out, scene.heater_watts, 0);
    out.push_str(" W\",\"probes\":[");
    write_probes(view, &mut out, &mut circuit);
    if let Some(node) = scene.heater {
        let watts = scene.network.power(node).unwrap_or(0.0);
        push_circuit_sep(&mut circuit);
        circuit.push_str("{\"part\":\"heater\",\"as\":\"current source\",\"value\":\"");
        push_fixed(&mut circuit, watts, 0);
        circuit.push_str(" W\"}");
    }
    out.push_str("],\"gauges\":[");
    write_gauges(view, &mut out, &mut circuit);
    out.push_str("],\"circuit\":[");
    out.push_str(&circuit);
    out.push(']');
    if view.kind() == Kind::Fin {
        out.push_str(",\"fin\":");
        write_fin_readouts(view, &mut out);
    }
    out.push('}');
    out
}

/// One row of the circuit table: `part` acts `as` a circuit element of
/// `value`.
pub fn circuit_entry(part: &str, role: &str, value: &str) -> String {
    let mut out = String::new();
    out.push('{');
    out.push_str("\"part\":");
    out.push_str(&quote(part));
    out.push_str(",\"as\":");
    out.push_str(&quote(role));
    out.push_str(",\"value\":");
    out.push_str(&quote(value));
    out.push('}');
    out
}

/// The circuit role of a probed node: a mass is a capacitor of its heat
/// capacity, a boundary a battery holding its temperature.
pub fn node_as_circuit(capacity: Option<f64>, celsius: f64) -> (&'static str, String) {
    let mut value = String::new();
    match capacity {
        Some(c) => {
            push_fixed(&mut value, c, 0);
            value.push_str(" J/K");
            ("capacitor", value)
        }
        None => {
            value.push_str("held at ");
            push_fixed(&mut value, celsius, 1);
            value.push_str(" °C");
            ("battery", value)
        }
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

fn push_circuit_sep(buf: &mut String) {
    if !buf.is_empty() {
        buf.push(',');
    }
}

/// Appends the probes list body and each probe's circuit role.
fn write_probes(view: &View, out: &mut String, circuit: &mut String) {
    let net = &view.scene().network;
    for (i, p) in view.scene().probes.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let t = view.celsius(p.node);
        let qname = quote(p.name);
        out.push_str("{\"name\":");
        out.push_str(&qname);
        out.push_str(",\"celsius\":\"");
        push_fixed(out, t, 1);
        out.push_str(" °C\",\"color\":\"");
        out.push_str(&hex(COLORS[i % COLORS.len()]));
        out.push_str("\"}");
        push_circuit_sep(circuit);
        match net.capacity(p.node).ok().flatten() {
            Some(c) => {
                circuit.push_str("{\"part\":");
                circuit.push_str(&qname);
                circuit.push_str(",\"as\":\"capacitor\",\"value\":\"");
                push_fixed(circuit, c, 0);
                circuit.push_str(" J/K\"}");
            }
            None => {
                circuit.push_str("{\"part\":");
                circuit.push_str(&qname);
                circuit.push_str(",\"as\":\"battery\",\"value\":\"held at ");
                push_fixed(circuit, t, 1);
                circuit.push_str(" °C\"}");
            }
        }
    }
}

/// Appends the gauges list body and each watched link's circuit resistor.
fn write_gauges(view: &View, out: &mut String, circuit: &mut String) {
    let net = &view.scene().network;
    for (i, g) in view.scene().gauges.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let q = net.flow(g.link).unwrap_or(0.0);
        let qname = quote(g.name);
        out.push_str("{\"name\":");
        out.push_str(&qname);
        out.push_str(",\"watts\":\"");
        push_fixed(out, q, 1);
        out.push_str(" W\"}");
        push_circuit_sep(circuit);
        circuit.push_str("{\"part\":");
        circuit.push_str(&qname);
        circuit.push_str(",\"as\":\"resistor\",\"value\":\"");
        write_resistance(circuit, net.conductance(g.link).unwrap_or(0.0));
        circuit.push_str("\"}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::Kind;

    /// Durations read the way a person says them: seconds under a minute,
    /// minutes and seconds under an hour, then hours and minutes.
    #[test]
    fn duration_reads_like_speech() {
        assert_eq!(duration(45.9), "45 s");
        assert_eq!(duration(750.0), "12 min 30 s");
        assert_eq!(duration(3.0 * 3600.0 + 300.0), "3 h 05 min");
        assert_eq!(duration(-5.0), "0 s");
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
        assert!(!text.contains("\"fin\":"));
    }

    /// Cooling-fin readouts describe distance axes in mm and attach the fin
    /// comparison object with network and closed-form values.
    #[test]
    fn fin_readouts_include_distance_axes_and_fin_object() {
        let view = View::new(Kind::Fin).unwrap();
        let text = json(&view);
        assert!(text.contains("distance along the fin in mm"), "{text}");
        assert!(text.contains("\"fin\":{"), "{text}");
        assert!(text.contains("\"simHeat\":\"2.54 W\""), "{text}");
    }
}
