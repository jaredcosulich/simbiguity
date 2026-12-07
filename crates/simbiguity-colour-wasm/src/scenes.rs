//! What each demo scene shows, as JSON text for the page.
//!
//! Every colour is worked out here, in Rust, and handed to the page as a
//! `#rrggbb` string ready for CSS; every curve as numbers from 0 to 1.
//! The page only paints them. The building blocks (lights, `#rrggbb`,
//! curves, JSON strings) are in [`crate::json`].

use std::format;
use std::string::String;
use std::vec::Vec;

use simbiguity_colour::bands::Bands;
use simbiguity_colour::blackbody::blackbody_rgb;
use simbiguity_colour::{
    adapt, delta_e_2000, difference_under, lamplight_greens, pigment_by_id, surface_xyz,
    white_point, ColourError, Lab, Paint, Spectrum, PIGMENTS,
};

use crate::json::{curve, hex, light_json, light_spectrum, quote, seen_hex, verdict};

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
    let mut recipe = Vec::new();
    for (id, w) in &pair.recipe {
        let p = pigment_by_id(id)?;
        recipe.push(format!(
            "{{\"id\":{},\"name\":{},\"percent\":{:.1}}}",
            quote(p.id),
            quote(p.name),
            w * 100.0
        ));
    }
    Ok(format!(
        "{{\"light\":{},\"original\":{{\"name\":\"Green earth and chalk, 2 : 1\",\"hex\":{},\"curve\":{}}},\
         \"copy\":{{\"name\":\"The restorer's mix\",\"recipe\":[{}],\"hex\":{},\"curve\":{}}},\
         \"deltaE\":{:.2},\"deltaEBands\":{:.2},\"verdict\":{}}}",
        light_json(kelvin, &light),
        quote(&seen_hex(&pair.original, &light)?),
        curve(&pair.original),
        recipe.join(","),
        quote(&seen_hex(&pair.copy, &light)?),
        curve(&pair.copy),
        de,
        de_bands,
        quote(verdict(de)),
    ))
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
    let mut items = Vec::new();
    for i in 0..=steps {
        let f = i as f64 / steps as f64;
        let paint = Paint::mix(&[(blue, 1.0 - f), (yellow, f)])?.reflectance();
        let mut additive = [0.0; 3];
        for k in 0..3 {
            additive[k] = (1.0 - f) * blue_rgb[k] + f * yellow_rgb[k];
        }
        items.push(format!(
            "{{\"yellow\":{f:.3},\"hex\":{},\"additive\":{}}}",
            quote(&hex(rgb(&paint)?)),
            quote(&hex(additive))
        ));
    }
    Ok(format!(
        "{{\"light\":{},\"blue\":{},\"yellow\":{},\"steps\":[{}]}}",
        light_json(kelvin, &light),
        quote(blue.name),
        quote(yellow.name),
        items.join(",")
    ))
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
    let mut strip = Vec::new();
    for i in 0..n {
        let k = from + (to - from) * i as f64 / (n - 1) as f64;
        strip.push(format!(
            "{{\"kelvin\":{k:.0},\"hex\":{}}}",
            quote(&hex(blackbody_rgb(k)))
        ));
    }
    let marks: Vec<String> = BLACKBODY_MARKS
        .iter()
        .filter(|(_, k)| (from..=to).contains(k))
        .map(|(name, k)| {
            format!(
                "{{\"name\":{},\"kelvin\":{k:.0},\"at\":{:.4},\"hex\":{}}}",
                quote(name),
                (k - from) / (to - from),
                quote(&hex(blackbody_rgb(*k)))
            )
        })
        .collect();
    Ok(format!(
        "{{\"from\":{from:.0},\"to\":{to:.0},\"strip\":[{}],\"marks\":[{}]}}",
        strip.join(","),
        marks.join(",")
    ))
}

/// Vermilion darkened and carmine lake faded by `amount` (`0..=1`), under
/// the light `kelvin`: each as new and aged, with the difference.
pub fn fading(amount: f64, kelvin: f64) -> Result<String, ColourError> {
    let light = light_spectrum(kelvin)?;
    let vermilion = Paint::from_pigment(pigment_by_id("vermilion")?);
    let black = Paint::from_pigment(pigment_by_id("bone_black")?);
    let carmine = Paint::from_pigment(pigment_by_id("carmine_lake")?);
    let item = |name: &str,
                change: &str,
                new: &Paint,
                aged: &Paint|
     -> Result<String, ColourError> {
        let (n, a) = (new.reflectance(), aged.reflectance());
        let de = difference_under(&n, &a, &light)?;
        Ok(format!(
            "{{\"name\":{},\"change\":{},\"new\":{},\"aged\":{},\"deltaE\":{de:.2},\"verdict\":{}}}",
            quote(name),
            quote(change),
            quote(&seen_hex(&n, &light)?),
            quote(&seen_hex(&a, &light)?),
            quote(verdict(de))
        ))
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
    Ok(format!(
        "{{\"amount\":{amount:.3},\"light\":{},\"swatches\":[{v},{c}]}}",
        light_json(kelvin, &light)
    ))
}

/// Every pigment under the light `kelvin`: name, history, colour and
/// reflectance curve.
pub fn palette(kelvin: f64) -> Result<String, ColourError> {
    let light = light_spectrum(kelvin)?;
    let mut items = Vec::new();
    for p in &PIGMENTS {
        items.push(format!(
            "{{\"id\":{},\"name\":{},\"note\":{},\"hex\":{},\"curve\":{}}}",
            quote(p.id),
            quote(p.name),
            quote(p.note),
            quote(&seen_hex(&p.reflectance, &light)?),
            curve(&p.reflectance)
        ));
    }
    Ok(format!(
        "{{\"light\":{},\"binder\":{},\"pigments\":[{}]}}",
        light_json(kelvin, &light),
        quote(simbiguity_colour::pigments::BINDER),
        items.join(",")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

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
