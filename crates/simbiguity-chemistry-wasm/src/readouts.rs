//! The words and numbers beside the charts, formatted here so the page only
//! copies them into place.
//!
//! [`json`] describes a running scene as
//!
//! ```text
//! { "time": "4 min 10 s", "axes": "…", "conditionAxes": "…",
//!   "lamp": "on" | "off" | null,
//!   "condition": { "name": "paper temperature", "value": "149.8 °C" },
//!   "reactions": [{ "name": "ink", "color": "#8c521f", "progress": "52.3 %",
//!                   "seen": "readable", "halfLife": "2 min 44 s",
//!                   "basis": "fitted", "source": "…" }, …] }
//! ```

use std::format;
use std::string::String;

use simbiguity_chemistry::rates::{half_life, SECONDS_PER_DAY, SECONDS_PER_YEAR};
use simbiguity_chemistry::scenes::{Driver, Probe};
use simbiguity_chemistry::{Basis, ReactionId, Reactions};
use simbiguity_plot::json::{hex, push_item, quote};

use crate::kind::Which;
use crate::view::View;

/// A span of time as a learner would say it, from seconds to millennia:
/// `"45 s"`, `"12 min 30 s"`, `"3 h 05 min"`, `"12 days"`, `"7.4 years"`,
/// `"1600 years"`; `"never"` for an infinite or undefined span.
pub fn span(seconds: f64) -> String {
    if !seconds.is_finite() {
        return String::from("never");
    }
    let s = seconds.max(0.0);
    let years = s / SECONDS_PER_YEAR;
    if s < 60.0 {
        format!("{} s", s as u64)
    } else if s < 3600.0 {
        let s = s as u64;
        format!("{} min {:02} s", s / 60, s % 60)
    } else if s < 2.0 * SECONDS_PER_DAY {
        let s = s as u64;
        format!("{} h {:02} min", s / 3600, (s % 3600) / 60)
    } else if years < 1.0 {
        format!("{:.0} days", s / SECONDS_PER_DAY)
    } else if years < 100.0 {
        format!("{years:.1} years")
    } else if years < 1e6 {
        format!("{years:.0} years")
    } else {
        format!("{years:.1e} years")
    }
}

/// The lamp state for the page: `null` with no lamp, else `"on"` or `"off"`.
pub fn lamp_json(lamp: Option<bool>) -> &'static str {
    match lamp {
        None => "null",
        Some(true) => "\"on\"",
        Some(false) => "\"off\"",
    }
}

/// The driver's number, named and formatted: `("paper temperature",
/// "149.8 °C")`.
pub fn condition(driver: &Driver, value: f64) -> (&'static str, String) {
    match driver {
        Driver::Lamp(_) => ("paper temperature", format!("{value:.1} °C")),
        Driver::Window { .. } => ("light received", format!("{value:.1} million lux·hours")),
        Driver::Decay => ("activity left", format!("{value:.2} % of new")),
    }
}

/// `"measured"` or `"fitted"`.
pub fn basis(b: Basis) -> &'static str {
    match b {
        Basis::Measured => "measured",
        Basis::Fitted => "fitted",
    }
}

/// What a person would see of reaction `id` now: its furthest visible
/// change, or `"no visible change"`.
pub fn seen(reactions: &Reactions, id: ReactionId) -> &'static str {
    reactions
        .visible_change(id)
        .ok()
        .flatten()
        .map_or("no visible change", |t| t.name)
}

/// One row of the readouts' `reactions` list: probe `i` (`probe`) of
/// `view`, with its colour, progress, what is seen, half-life now and
/// source.
pub fn reaction_json(view: &View, i: usize, probe: &Probe) -> String {
    let r = &view.scene().reactions;
    let (b, source) = r
        .reaction(probe.id)
        .map_or(("", ""), |x| (basis(x.basis), x.source));
    let k = r.rate(probe.id).unwrap_or(0.0);
    format!(
        "{{\"name\":{},\"color\":\"{}\",\"progress\":\"{:.1} %\",\"seen\":{},\"halfLife\":{},\"basis\":\"{b}\",\"source\":{}}}",
        quote(probe.name),
        hex(view.kind().color(i)),
        view.percent(i),
        quote(seen(r, probe.id)),
        quote(&span(half_life(k))),
        quote(source)
    )
}

/// The readouts for `view`, in the shape the module docs describe.
pub fn json(view: &View) -> String {
    let scene = view.scene();
    let mut reactions = String::new();
    for (i, p) in scene.probes.iter().enumerate() {
        push_item(&mut reactions, reaction_json(view, i, p));
    }
    let (name, value) = condition(&scene.driver, scene.condition());
    let kind = view.kind();
    format!(
        "{{\"time\":{},\"axes\":{},\"conditionAxes\":{},\"lamp\":{},\"condition\":{{\"name\":{},\"value\":{}}},\"reactions\":[{reactions}]}}",
        quote(&span(view.time())),
        quote(&kind.caption(Which::Progress)),
        quote(&kind.caption(Which::Condition)),
        lamp_json(scene.lamp_on()),
        quote(name),
        quote(&value)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kind::Kind;

    /// Spans read the way a person says them, from seconds to millennia,
    /// and an infinite half-life (a reaction that is not running) reads
    /// "never".
    #[test]
    fn span_reads_like_speech() {
        assert_eq!(span(45.9), "45 s");
        assert_eq!(span(750.0), "12 min 30 s");
        assert_eq!(span(3.0 * 3600.0 + 300.0), "3 h 05 min");
        assert_eq!(span(12.0 * SECONDS_PER_DAY), "12 days");
        assert_eq!(span(7.4 * SECONDS_PER_YEAR), "7.4 years");
        assert_eq!(span(1600.0 * SECONDS_PER_YEAR), "1600 years");
        assert_eq!(span(1.0e7 * SECONDS_PER_YEAR), "1.0e7 years");
        assert_eq!(span(f64::INFINITY), "never");
        assert_eq!(span(-5.0), "0 s");
    }

    /// The lamp is `null` for a scene without one, else "on" or "off".
    #[test]
    fn lamp_json_has_three_states() {
        assert_eq!(lamp_json(None), "null");
        assert_eq!(lamp_json(Some(true)), "\"on\"");
        assert_eq!(lamp_json(Some(false)), "\"off\"");
    }

    /// Each driver's number is named and given its unit.
    #[test]
    fn condition_names_and_formats_the_driver() {
        assert_eq!(
            condition(&Driver::Window { lux: 1.0 }, 12.345),
            ("light received", String::from("12.3 million lux·hours"))
        );
        assert_eq!(
            condition(&Driver::Decay, 95.761),
            ("activity left", String::from("95.76 % of new"))
        );
    }

    /// Measured and fitted entries are labelled so a reader knows which
    /// numbers came straight from a reference.
    #[test]
    fn basis_labels_measured_and_fitted() {
        assert_eq!(basis(Basis::Measured), "measured");
        assert_eq!(basis(Basis::Fitted), "fitted");
    }

    /// Fresh ink shows nothing yet; after ten minutes by the lamp it is
    /// readable.
    #[test]
    fn seen_names_the_visible_change() {
        let mut view = View::new(Kind::Letter).unwrap();
        let ink = view.scene().probes[0].id;
        assert_eq!(seen(&view.scene().reactions, ink), "no visible change");
        view.advance(600.0).unwrap();
        assert_eq!(seen(&view.scene().reactions, ink), "readable");
    }

    /// One reaction row carries every field the page's tables show, with
    /// the radium's measured half-life of 1600 years.
    #[test]
    fn reaction_json_has_every_field() {
        let view = View::new(Kind::Radium).unwrap();
        let probe = view.scene().probes[0];
        let row = reaction_json(&view, 0, &probe);
        assert!(row.starts_with("{\"name\":\"radium-226\""), "{row}");
        assert!(row.contains("\"progress\":\"0.0 %\""), "{row}");
        assert!(row.contains("\"halfLife\":\"1600 years\""), "{row}");
        assert!(row.contains("\"basis\":\"measured\""), "{row}");
        assert!(row.contains(&std::format!(
            "\"color\":\"{}\"",
            hex(Kind::Radium.color(0))
        )));
    }

    /// The whole readout lists every probe and both chart captions, and
    /// a scene without a lamp says so with `null`.
    #[test]
    fn json_lists_every_probe() {
        let view = View::new(Kind::Painting).unwrap();
        let text = json(&view);
        assert_eq!(text.matches("\"name\":").count(), 3 + 1);
        assert!(text.contains("\"lamp\":null"));
        assert!(text.contains("\"conditionAxes\":\"Light received"));
        assert!(text.starts_with("{\"time\":\"0 s\""));
    }
}
