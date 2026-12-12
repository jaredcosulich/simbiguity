//! What each demo scene shows, as JSON text for the page.
//!
//! Every colour is worked out here, in Rust, and handed to the page as a
//! `#rrggbb` string ready for CSS; every curve as numbers from 0 to 1.
//! The page only paints them. The building blocks (lights, `#rrggbb`,
//! curves, JSON strings) are in [`crate::json`].

use std::string::String;

use simbiguity_colour::bands::Bands;
use simbiguity_colour::blackbody::blackbody_rgb;
use simbiguity_colour::{
    adapt, delta_e_2000, difference_under, lamplight_greens, pigment_by_id, surface_xyz,
    white_point, ColourError, Lab, Paint, Spectrum, PIGMENTS,
};

use crate::json::{curve, hex, light_json, light_spectrum, push_fixed, quote, seen_hex, verdict};

/// ΔE₀₀ between two surfaces under `light` as the renderer's 8 bands see
/// them.
fn banded_difference(a: &Spectrum, b: &Spectrum, light: &Spectrum) -> Result<f64, ColourError> {
    let lb = Bands::from_spectrum(light);
    let white = Bands([1.0; 8]).surface_xyz(&lb)?;
    let lab = |s: &Spectrum| -> Result<Lab, ColourError> {
        Ok(Lab::from_xyz(
            Bands::from_spectrum(s).surface_xyz(&lb)?,
            white,
        ))
    };
    Ok(delta_e_2000(lab(a)?, lab(b)?))
}

/// The two greens under the light `kelvin`: their colours, reflectance
/// curves, the copy's recipe, and how different they look (full spectrum
/// and the renderer's 8 bands).
pub fn metamerism(kelvin: f64) -> Result<String, ColourError> {
    let light = light_spectrum(kelvin)?;
    let pair = lamplight_greens()?;
    let de = difference_under(&pair.original, &pair.copy, &light)?;
    let de_bands = banded_difference(&pair.original, &pair.copy, &light)?;
    let mut out = String::with_capacity(1024);
    out.push_str("{\"light\":");
    out.push_str(&light_json(kelvin, &light));
    out.push_str(",\"original\":{\"name\":\"Green earth and chalk, 2 : 1\",\"hex\":");
    out.push_str(&quote(&seen_hex(&pair.original, &light)?));
    out.push_str(",\"curve\":");
    out.push_str(&curve(&pair.original));
    out.push_str("},\"copy\":{\"name\":\"The restorer's mix\",\"recipe\":[");
    for (i, (id, w)) in pair.recipe.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let p = pigment_by_id(id)?;
        out.push_str("{\"id\":");
        out.push_str(&quote(p.id));
        out.push_str(",\"name\":");
        out.push_str(&quote(p.name));
        out.push_str(",\"percent\":");
        push_fixed(&mut out, w * 100.0, 1);
        out.push('}');
    }
    out.push_str("],\"hex\":");
    out.push_str(&quote(&seen_hex(&pair.copy, &light)?));
    out.push_str(",\"curve\":");
    out.push_str(&curve(&pair.copy));
    out.push_str("},\"deltaE\":");
    push_fixed(&mut out, de, 2);
    out.push_str(",\"deltaEBands\":");
    push_fixed(&mut out, de_bands, 2);
    out.push_str(",\"verdict\":");
    out.push_str(&quote(verdict(de)));
    out.push('}');
    Ok(out)
}

/// Ultramarine and lead-tin yellow mixed in `steps + 1` proportions from
/// all blue to all yellow: the paint (Kubelka–Munk) beside what the same
/// proportions of *light* would give (an average of the two colours).
pub fn mixing(kelvin: f64, steps: u32) -> Result<String, ColourError> {
    if !(1..=40).contains(&steps) {
        return Err(ColourError::InvalidParameter("steps must be 1 to 40"));
    }
    let light = light_spectrum(kelvin)?;
    let blue = pigment_by_id("ultramarine")?;
    let yellow = pigment_by_id("lead_tin_yellow")?;
    let rgb = |s: &Spectrum| -> Result<[f64; 3], ColourError> {
        let xyz = surface_xyz(s, &light)?;
        Ok(adapt(xyz, white_point(&light)?, white_point(&Spectrum::d65())?).to_linear_srgb())
    };
    let blue_rgb = rgb(&blue.reflectance)?;
    let yellow_rgb = rgb(&yellow.reflectance)?;
    let mut out = String::with_capacity(256 + (steps as usize) * 56);
    out.push_str("{\"light\":");
    out.push_str(&light_json(kelvin, &light));
    out.push_str(",\"blue\":");
    out.push_str(&quote(blue.name));
    out.push_str(",\"yellow\":");
    out.push_str(&quote(yellow.name));
    out.push_str(",\"steps\":[");
    for i in 0..=steps {
        if i > 0 {
            out.push(',');
        }
        let f = i as f64 / steps as f64;
        let paint = Paint::mix(&[(blue, 1.0 - f), (yellow, f)])?.reflectance();
        let mut additive = [0.0; 3];
        for k in 0..3 {
            additive[k] = (1.0 - f) * blue_rgb[k] + f * yellow_rgb[k];
        }
        out.push_str("{\"yellow\":");
        push_fixed(&mut out, f, 3);
        out.push_str(",\"hex\":");
        out.push_str(&quote(&hex(rgb(&paint)?)));
        out.push_str(",\"additive\":");
        out.push_str(&quote(&hex(additive)));
        out.push('}');
    }
    out.push_str("]}");
    Ok(out)
}

/// Familiar glowing things and their temperatures, kelvin.
pub const BLACKBODY_MARKS: [(&str, f64); 7] = [
    ("Candle flame", 1900.0),
    ("Dimmed filament", 2200.0),
    ("Tungsten bulb", 2856.0),
    ("Betelgeuse", 3600.0),
    ("Arcturus", 4290.0),
    ("The Sun", 5772.0),
    ("Sirius", 9940.0),
];

/// The colour of a black body from `from` to `to` kelvin in `n` steps,
/// and the [`BLACKBODY_MARKS`] that fall in range.
pub fn blackbody(from: f64, to: f64, n: u32) -> Result<String, ColourError> {
    if !(from > 0.0 && to > from && to.is_finite()) || !(2..=400).contains(&n) {
        return Err(ColourError::InvalidParameter("temperature range"));
    }
    let mut out = String::with_capacity(256 + (n as usize) * 32);
    out.push_str("{\"from\":");
    push_fixed(&mut out, from, 0);
    out.push_str(",\"to\":");
    push_fixed(&mut out, to, 0);
    out.push_str(",\"strip\":[");
    for i in 0..n {
        if i > 0 {
            out.push(',');
        }
        let k = from + (to - from) * i as f64 / (n - 1) as f64;
        out.push_str("{\"kelvin\":");
        push_fixed(&mut out, k, 0);
        out.push_str(",\"hex\":");
        out.push_str(&quote(&hex(blackbody_rgb(k))));
        out.push('}');
    }
    out.push_str("],\"marks\":[");
    let mut first_mark = true;
    for (name, k) in BLACKBODY_MARKS
        .iter()
        .filter(|(_, k)| (from..=to).contains(k))
    {
        if !first_mark {
            out.push(',');
        }
        first_mark = false;
        out.push_str("{\"name\":");
        out.push_str(&quote(name));
        out.push_str(",\"kelvin\":");
        push_fixed(&mut out, *k, 0);
        out.push_str(",\"at\":");
        push_fixed(&mut out, (k - from) / (to - from), 4);
        out.push_str(",\"hex\":");
        out.push_str(&quote(&hex(blackbody_rgb(*k))));
        out.push('}');
    }
    out.push_str("]}");
    Ok(out)
}

/// Vermilion darkened and carmine lake faded by `amount` (`0..=1`), under
/// the light `kelvin`: each as new and aged, with the difference.
pub fn fading(amount: f64, kelvin: f64) -> Result<String, ColourError> {
    let light = light_spectrum(kelvin)?;
    let vermilion = Paint::from_pigment(pigment_by_id("vermilion")?);
    let black = Paint::from_pigment(pigment_by_id("bone_black")?);
    let carmine = Paint::from_pigment(pigment_by_id("carmine_lake")?);
    let item =
        |name: &str, change: &str, new: &Paint, aged: &Paint| -> Result<String, ColourError> {
            let (n, a) = (new.reflectance(), aged.reflectance());
            let de = difference_under(&n, &a, &light)?;
            let mut s = String::with_capacity(160);
            s.push_str("{\"name\":");
            s.push_str(&quote(name));
            s.push_str(",\"change\":");
            s.push_str(&quote(change));
            s.push_str(",\"new\":");
            s.push_str(&quote(&seen_hex(&n, &light)?));
            s.push_str(",\"aged\":");
            s.push_str(&quote(&seen_hex(&a, &light)?));
            s.push_str(",\"deltaE\":");
            push_fixed(&mut s, de, 2);
            s.push_str(",\"verdict\":");
            s.push_str(&quote(verdict(de)));
            s.push('}');
            Ok(s)
        };
    let v = item(
        "Vermilion",
        "darkens toward black mercury sulfide",
        &vermilion,
        &vermilion.aged_toward(amount, &black)?,
    )?;
    let c = item(
        "Carmine lake",
        "fades toward its white base",
        &carmine,
        &carmine.faded(amount)?,
    )?;
    let mut out = String::with_capacity(160 + v.len() + c.len());
    out.push_str("{\"amount\":");
    push_fixed(&mut out, amount, 3);
    out.push_str(",\"light\":");
    out.push_str(&light_json(kelvin, &light));
    out.push_str(",\"swatches\":[");
    out.push_str(&v);
    out.push(',');
    out.push_str(&c);
    out.push_str("]}");
    Ok(out)
}

/// Every pigment under the light `kelvin`: name, history, colour and
/// reflectance curve.
pub fn palette(kelvin: f64) -> Result<String, ColourError> {
    let light = light_spectrum(kelvin)?;
    let mut out = String::with_capacity(8192);
    out.push_str("{\"light\":");
    out.push_str(&light_json(kelvin, &light));
    out.push_str(",\"binder\":");
    out.push_str(&quote(simbiguity_colour::pigments::BINDER));
    out.push_str(",\"pigments\":[");
    for (i, p) in PIGMENTS.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"id\":");
        out.push_str(&quote(p.id));
        out.push_str(",\"name\":");
        out.push_str(&quote(p.name));
        out.push_str(",\"note\":");
        out.push_str(&quote(p.note));
        out.push_str(",\"hex\":");
        out.push_str(&quote(&seen_hex(&p.reflectance, &light)?));
        out.push_str(",\"curve\":");
        out.push_str(&curve(&p.reflectance));
        out.push('}');
    }
    out.push_str("]}");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::format;

    /// The number after `"key":` in `json` (enough for these flat answers).
    fn number(json: &str, key: &str) -> f64 {
        let tag = format!("\"{key}\":");
        let rest = &json[json.find(&tag).unwrap() + tag.len()..];
        let end = rest.find([',', '}']).unwrap();
        rest[..end].parse().unwrap()
    }

    /// The restorer's two greens match under the 2200 K lamp they were
    /// mixed under (ΔE₀₀ below 1: "look the same") and part in daylight
    /// (ΔE₀₀ above 5): metamerism, the heart of the demo.
    #[test]
    fn the_greens_match_by_lamplight_and_part_by_day() {
        let lamp = metamerism(2200.0).unwrap();
        assert!(number(&lamp, "deltaE") < 1.0, "{lamp}");
        assert!(lamp.contains("\"verdict\":\"look the same\""));
        let day = metamerism(0.0).unwrap();
        assert!(number(&day, "deltaE") > 5.0, "{day}");
        assert!(day.contains("\"kelvin\":null"));
        assert!(day.contains("\"recipe\":[{\"id\":"));
    }

    /// Mixing in 10 steps gives 11 swatches, from all blue (yellow 0) to
    /// all yellow (yellow 1); 0 steps or more than 40 is refused.
    #[test]
    fn mixing_gives_steps_plus_one_swatches() {
        let m = mixing(0.0, 10).unwrap();
        assert_eq!(m.matches("\"additive\"").count(), 11);
        assert!(m.contains("{\"yellow\":0.000,"));
        assert!(m.contains("{\"yellow\":1.000,"));
        assert!(mixing(0.0, 0).is_err());
        assert!(mixing(0.0, 41).is_err());
    }

    /// At the ends of the row, paint and light agree: all-blue paint is
    /// the blue whichever way you mix it. Only in between do they differ.
    #[test]
    fn mixing_ends_agree_with_light() {
        let m = mixing(0.0, 2).unwrap();
        let first = &m[m.find("{\"yellow\":0.000").unwrap()..];
        let hex_of = |s: &str, key: &str| {
            let tag = format!("\"{key}\":\"");
            let at = s.find(&tag).unwrap() + tag.len();
            String::from(&s[at..at + 7])
        };
        assert_eq!(hex_of(first, "hex"), hex_of(first, "additive"));
    }

    /// A strip of 120 black-body colours from 1500 K to 10 000 K, with
    /// every familiar mark in range placed between 0 and 1 along it. Bad
    /// ranges (backwards, zero, too few steps) are refused.
    #[test]
    fn blackbody_strip_and_marks() {
        let b = blackbody(1500.0, 10000.0, 120).unwrap();
        assert_eq!(b.matches("{\"kelvin\":").count(), 120);
        assert_eq!(b.matches("\"at\":").count(), BLACKBODY_MARKS.len());
        let narrow = blackbody(2000.0, 3000.0, 2).unwrap();
        assert_eq!(narrow.matches("\"at\":").count(), 2, "{narrow}");
        assert!(blackbody(3000.0, 2000.0, 10).is_err());
        assert!(blackbody(0.0, 2000.0, 10).is_err());
        assert!(blackbody(1000.0, 2000.0, 1).is_err());
    }

    /// No ageing means no change (ΔE₀₀ 0 for both swatches); full ageing
    /// changes both obviously. A negative amount is refused by the paint
    /// model.
    #[test]
    fn fading_grows_with_the_amount() {
        let none = fading(0.0, 0.0).unwrap();
        assert_eq!(none.matches("\"deltaE\":0.00").count(), 2, "{none}");
        let full = fading(1.0, 0.0).unwrap();
        assert_eq!(
            full.matches("look obviously different").count(),
            2,
            "{full}"
        );
        assert!(fading(-0.5, 0.0).is_err());
    }

    /// The palette lists all 23 pigments with their curves and the binder
    /// they were measured in.
    #[test]
    fn palette_lists_every_pigment() {
        let p = palette(2856.0).unwrap();
        assert_eq!(p.matches("\"curve\":[").count(), PIGMENTS.len());
        assert!(p.contains("\"id\":\"vermilion\""));
        assert!(p.contains("\"binder\":"));
    }
}
