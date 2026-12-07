//! The small pieces of JSON text a page reads beside a chart: quoted
//! strings, CSS colours, comma-separated lists and the tick labels
//! `plot-labels.js` places over the canvas.
//!
//! Bridges hand the page ready-made JSON so the JavaScript only parses and
//! copies it; these helpers are shared by every bridge that draws a chart.

use alloc::format;
use alloc::string::String;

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

/// An RGBA colour (linear 0..1) as CSS `#rrggbb`, each channel clamped.
pub fn hex(c: [f32; 4]) -> String {
    let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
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

/// Appends `item` to a JSON list body, with a comma before every item but
/// the first.
pub fn push_item(list: &mut String, item: String) {
    if !list.is_empty() {
        list.push(',');
    }
    list.push_str(&item);
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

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

    /// Colours become CSS hex: full red is `#ff0000`, and out-of-range
    /// channels are clamped rather than wrapping.
    #[test]
    fn hex_turns_rgba_into_css() {
        assert_eq!(hex([1.0, 0.0, 0.0, 1.0]), "#ff0000");
        assert_eq!(hex([0.5, 2.0, -1.0, 1.0]), "#80ff00");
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
}
