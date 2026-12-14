//! The small pieces every scene's JSON is built from: which light, how to
//! name it, colours as `#rrggbb`, curves as numbers, and a ΔE₀₀ put into
//! words.
//!
//! **What "seen" means.** A swatch's colour is shown the way an eye
//! adapted to the light sees it: under a lamp, a white page still looks
//! white ([`seen_hex`]). The light's own colour (how orange a candle is to
//! a camera set for daylight) is shown separately ([`light_hex`]).

use std::string::String;

use simbiguity_colour::cie::{light_xyz, to_srgb8};
use simbiguity_colour::{adapt, surface_xyz, white_point, ColourError, Spectrum};

const HEX: &[u8; 16] = b"0123456789abcdef";

fn push_u64(out: &mut String, mut n: u64) {
    if n == 0 {
        out.push('0');
        return;
    }
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    while n > 0 {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    for &b in &buf[i..] {
        out.push(b as char);
    }
}

/// Appends `value` formatted with `decimals` fractional digits without `core::fmt`.
pub(crate) fn push_fixed(out: &mut String, value: f64, decimals: u32) {
    if !value.is_finite() {
        out.push('0');
        return;
    }
    let dec = decimals.min(6);
    let scale = 10_u64.pow(dec);
    let abs = value.abs();
    let scaled = (abs * (scale as f64) + 0.5) as u64;
    if value < 0.0 && scaled != 0 {
        out.push('-');
    }
    push_u64(out, scaled / scale);
    if dec > 0 {
        out.push('.');
        let mut frac = scaled % scale;
        let mut fbuf = [b'0'; 6];
        let mut idx = dec as usize;
        while idx > 0 {
            idx -= 1;
            fbuf[idx] = b'0' + (frac % 10) as u8;
            frac /= 10;
        }
        for &b in &fbuf[..dec as usize] {
            out.push(b as char);
        }
    }
}

/// The light a scene is seen under: `kelvin > 0` is a black body at that
/// temperature, anything else is CIE daylight D65.
pub fn light_spectrum(kelvin: f64) -> Result<Spectrum, ColourError> {
    if kelvin > 0.0 {
        Spectrum::blackbody(kelvin)
    } else {
        Ok(Spectrum::d65())
    }
}

/// A name for the light a person would recognise.
pub fn light_name(kelvin: f64) -> String {
    if kelvin.is_nan() || kelvin <= 0.0 {
        return String::from("Daylight (D65)");
    }
    let what = if kelvin < 2000.0 {
        "candle flame"
    } else if kelvin < 2500.0 {
        "oil lamp or dim filament"
    } else if kelvin < 3300.0 {
        "tungsten bulb"
    } else if kelvin < 5000.0 {
        "early morning sun"
    } else if kelvin < 7000.0 {
        "noon sun"
    } else {
        "blue sky"
    };
    let mut out = String::with_capacity(32);
    push_fixed(&mut out, kelvin, 0);
    out.push_str(" K (");
    out.push_str(what);
    out.push(')');
    out
}

/// `#rrggbb` for a linear sRGB colour.
pub fn hex(linear: [f64; 3]) -> String {
    let [r, g, b] = to_srgb8(linear);
    let mut out = String::with_capacity(7);
    out.push('#');
    for c in [r, g, b] {
        out.push(HEX[(c >> 4) as usize] as char);
        out.push(HEX[(c & 0x0f) as usize] as char);
    }
    out
}

/// How a surface looks under `light` to an adapted eye, as `#rrggbb`:
/// its XYZ under the light, carried to daylight's white by the Bradford
/// transform, then to sRGB.
pub fn seen_hex(reflectance: &Spectrum, light: &Spectrum) -> Result<String, ColourError> {
    let xyz = surface_xyz(reflectance, light)?;
    let seen = adapt(xyz, white_point(light)?, white_point(&Spectrum::d65())?);
    Ok(hex(seen.to_linear_srgb()))
}

/// The colour of the light itself, brightest channel at full, as a
/// daylight-balanced camera would record it.
pub fn light_hex(light: &Spectrum) -> String {
    let rgb = light_xyz(light)
        .normalised()
        .to_linear_srgb()
        .map(|c| c.max(0.0));
    let peak = rgb[0].max(rgb[1]).max(rgb[2]);
    if peak > 0.0 {
        hex(rgb.map(|c| c / peak))
    } else {
        hex([0.0; 3])
    }
}

/// A reflectance curve every 10 nm (41 numbers, 380–780 nm), to 3 places.
pub fn curve(s: &Spectrum) -> String {
    let mut out = String::with_capacity(260);
    out.push('[');
    for i in 0..=40 {
        if i > 0 {
            out.push(',');
        }
        push_fixed(&mut out, s.at(380.0 + 10.0 * i as f64), 3);
    }
    out.push(']');
    out
}

/// `text` as a JSON string, with quotes and backslashes escaped.
pub fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// What a ΔE₀₀ means to a person.
pub fn verdict(de: f64) -> &'static str {
    if de < 1.0 {
        "look the same"
    } else if de < 2.0 {
        "differ only to a trained eye"
    } else if de < 5.0 {
        "look noticeably different"
    } else {
        "look obviously different"
    }
}

/// The `light` object every scene starts with: its name, its kelvin (or
/// `null` for daylight) and its colour.
pub fn light_json(kelvin: f64, light: &Spectrum) -> String {
    let mut out = String::with_capacity(80);
    out.push_str("{\"name\":");
    out.push_str(&quote(&light_name(kelvin)));
    out.push_str(",\"kelvin\":");
    if kelvin > 0.0 {
        push_fixed(&mut out, kelvin, 0);
    } else {
        out.push_str("null");
    }
    out.push_str(",\"hex\":");
    out.push_str(&quote(&light_hex(light)));
    out.push('}');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Zero (or anything not positive) means daylight; a positive number
    /// is a black body at that temperature, so the two spectra differ.
    #[test]
    fn zero_kelvin_means_daylight() {
        assert_eq!(light_spectrum(0.0).unwrap(), Spectrum::d65());
        assert_eq!(light_spectrum(-5.0).unwrap(), Spectrum::d65());
        assert_eq!(
            light_spectrum(2200.0).unwrap(),
            Spectrum::blackbody(2200.0).unwrap()
        );
    }

    /// Lights get everyday names by temperature band: a 1900 K flame is a
    /// candle, 2856 K is a tungsten bulb, 0 is daylight, and NaN is never
    /// passed off as a temperature.
    #[test]
    fn lights_have_everyday_names() {
        assert_eq!(light_name(1900.0), "1900 K (candle flame)");
        assert_eq!(light_name(2200.0), "2200 K (oil lamp or dim filament)");
        assert_eq!(light_name(2856.0), "2856 K (tungsten bulb)");
        assert_eq!(light_name(4000.0), "4000 K (early morning sun)");
        assert_eq!(light_name(5772.0), "5772 K (noon sun)");
        assert_eq!(light_name(9940.0), "9940 K (blue sky)");
        assert_eq!(light_name(0.0), "Daylight (D65)");
        assert_eq!(light_name(f64::NAN), "Daylight (D65)");
    }

    /// Linear sRGB 1 is byte 255 and 0 is byte 0, written as two lower-case
    /// hex digits each; out-of-range values are clipped, never wrapped.
    #[test]
    fn hex_writes_css_colours() {
        assert_eq!(hex([1.0, 1.0, 1.0]), "#ffffff");
        assert_eq!(hex([0.0, 0.0, 0.0]), "#000000");
        assert_eq!(hex([1.0, 0.0, 0.0]), "#ff0000");
        assert_eq!(hex([2.0, -1.0, 0.0]), "#ff0000");
    }

    /// An adapted eye sees a perfect white as white under any light: the
    /// whole point of "seen" colour. A candle-lit white page is still white.
    #[test]
    fn white_is_white_to_an_adapted_eye() {
        let white = Spectrum::constant(1.0);
        for k in [0.0, 1900.0, 2856.0] {
            let light = light_spectrum(k).unwrap();
            let seen = seen_hex(&white, &light).unwrap();
            assert!(
                seen == "#ffffff" || seen == "#fefefe" || seen == "#fffffe",
                "{k}: {seen}"
            );
        }
    }

    /// The light's own colour, by contrast, is not adapted away: a candle
    /// is orange (more red than blue) and daylight is white.
    #[test]
    fn a_candle_is_orange_and_daylight_white() {
        let candle = light_hex(&Spectrum::blackbody(1900.0).unwrap());
        let r = u8::from_str_radix(&candle[1..3], 16).unwrap();
        let b = u8::from_str_radix(&candle[5..7], 16).unwrap();
        assert_eq!(r, 255, "{candle}");
        assert!(b < 100, "{candle}");
        assert_eq!(light_hex(&Spectrum::d65()), "#ffffff");
        assert_eq!(light_hex(&Spectrum::constant(0.0)), "#000000");
    }

    /// A curve is 41 numbers from 380 to 780 nm: a flat half-reflectance
    /// gives 41 copies of 0.500 in a JSON array.
    #[test]
    fn curves_are_41_samples() {
        let c = curve(&Spectrum::constant(0.5));
        assert!(c.starts_with("[0.500,") && c.ends_with(",0.500]"));
        assert_eq!(c.matches(',').count(), 40);
    }

    /// JSON strings escape quotes, backslashes and newlines, so a pigment
    /// note such as `"minium", hence 'miniature'` cannot break the page.
    #[test]
    fn quote_escapes_json() {
        assert_eq!(quote("plain"), "\"plain\"");
        assert_eq!(quote("say \"hi\""), "\"say \\\"hi\\\"\"");
        assert_eq!(quote("a\\b"), "\"a\\\\b\"");
        assert_eq!(quote("one\ntwo"), "\"one\\ntwo\"");
        assert_eq!(quote(""), "\"\"");
    }

    /// ΔE₀₀ thresholds from colour practice: under 1 nobody sees it, under
    /// 2 only a trained eye, under 5 it is noticeable, beyond that obvious.
    #[test]
    fn verdict_puts_delta_e_into_words() {
        assert_eq!(verdict(0.0), "look the same");
        assert_eq!(verdict(0.99), "look the same");
        assert_eq!(verdict(1.0), "differ only to a trained eye");
        assert_eq!(verdict(3.0), "look noticeably different");
        assert_eq!(verdict(5.56), "look obviously different");
    }

    /// The light object names the light, gives its kelvin (null for
    /// daylight, which is not a black body) and its colour.
    #[test]
    fn light_json_shape() {
        let lamp = light_spectrum(2200.0).unwrap();
        let j = light_json(2200.0, &lamp);
        assert!(j.starts_with(
            "{\"name\":\"2200 K (oil lamp or dim filament)\",\"kelvin\":2200,\"hex\":\"#"
        ));
        let day = light_json(0.0, &Spectrum::d65());
        assert_eq!(
            day,
            "{\"name\":\"Daylight (D65)\",\"kelvin\":null,\"hex\":\"#ffffff\"}"
        );
    }

    /// Verifies `push_fixed` and `push_u64` format integers, fixed-point
    /// decimals, negative values, `-0.0` suppression, and non-finite fallbacks.
    #[test]
    fn push_fixed_formats_integers_decimals_and_edge_cases() {
        let fmt = |v, d| {
            let mut s = String::new();
            push_fixed(&mut s, v, d);
            s
        };
        assert_eq!(fmt(0.0, 0), "0");
        assert_eq!(fmt(1900.0, 0), "1900");
        assert_eq!(fmt(0.5, 3), "0.500");
        assert_eq!(fmt(-12.346, 2), "-12.35");
        assert_eq!(fmt(-0.0001, 2), "0.00");
        assert_eq!(fmt(f64::NAN, 2), "0");
    }
}
