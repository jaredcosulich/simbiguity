//! The small pieces of JSON text a page reads beside a chart: quoted
//! strings, CSS colours, comma-separated lists and the tick labels
//! `plot-labels.js` places over the canvas.
//!
//! Bridges hand the page ready-made JSON so the JavaScript only parses and
//! copies it; these helpers are shared by every bridge that draws a chart.

use alloc::string::String;

const HEX: &[u8; 16] = b"0123456789abcdef";

fn push_hex_byte(out: &mut String, byte: u8) {
    out.push(HEX[(byte >> 4) as usize] as char);
    out.push(HEX[(byte & 0x0f) as usize] as char);
}

/// Writes `s` as a JSON string literal (quotes, backslashes and control
/// characters escaped).
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                out.push_str("\\u00");
                push_hex_byte(&mut out, c as u8);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// An RGBA colour (linear 0..1) as CSS `#rrggbb`, each channel clamped.
pub fn hex(c: [f32; 4]) -> String {
    let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let mut out = String::with_capacity(7);
    out.push('#');
    push_hex_byte(&mut out, b(c[0]));
    push_hex_byte(&mut out, b(c[1]));
    push_hex_byte(&mut out, b(c[2]));
    out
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
        out.push('[');
        out.push_str(&quote(text));
        out.push(',');
        crate::num_fmt::push_fixed_f64(&mut out, *x, 4, true);
        out.push(',');
        crate::num_fmt::push_fixed_f64(&mut out, *y, 4, true);
        out.push(']');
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

/// Appends an unsigned 64-bit integer in base 10 without `core::fmt`.
pub fn push_u64(out: &mut String, n: u64) {
    crate::num_fmt::push_u64(out, n);
}

/// Appends a zero-padded two-digit unsigned integer (`00`..`99`) without `core::fmt`.
pub fn push_u64_padded2(out: &mut String, n: u64) {
    if n < 10 {
        out.push('0');
    }
    crate::num_fmt::push_u64(out, n);
}

/// Appends `value` in fixed-point decimal notation with `decimals` fractional
/// digits (`0..=6`) without linking `core::fmt` or `flt2dec`.
pub fn push_fixed(out: &mut String, value: f64, decimals: u32) {
    crate::num_fmt::push_fixed_f64(out, value, decimals, false);
}

/// Appends `value` in scientific notation (`1.0e7`, `3.21e-4`) with `decimals`
/// fractional digits (`0..=6`) without linking `core::fmt` or `flt2dec`.
pub fn push_sci(out: &mut String, value: f64, decimals: u32) {
    crate::num_fmt::push_sci_f64(out, value, decimals);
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

    /// Verifies the public `core::fmt`-free number helpers (`push_u64`,
    /// `push_u64_padded2`, `push_fixed`, `push_sci`) format typical values,
    /// leading-zero minutes/seconds, fixed decimals, and scientific exponents.
    #[test]
    fn push_numeric_helpers_format_without_core_fmt() {
        let mut s = String::new();
        push_u64(&mut s, 42);
        s.push(':');
        push_u64_padded2(&mut s, 5);
        s.push(':');
        push_u64_padded2(&mut s, 12);
        assert_eq!(s, "42:05:12");

        let mut f = String::new();
        push_fixed(&mut f, -3.456, 2);
        assert_eq!(f, "-3.46");

        let mut sci = String::new();
        push_sci(&mut sci, 2.5e-5, 2);
        assert_eq!(sci, "2.50e-5");
    }
}
