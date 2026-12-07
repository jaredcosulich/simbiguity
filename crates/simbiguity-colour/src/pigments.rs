//! Historical artists' pigments, as measured reflectance spectra.
//!
//! A painter's colours are powders ground into a binder. Each powder
//! absorbs some wavelengths and scatters the rest back out, and its
//! reflectance spectrum is its fingerprint: conservators identify the
//! pigments in a painting by shining light on it and measuring exactly
//! this curve (fibre-optic reflectance spectroscopy, **FORS**).
//!
//! The 23 pigments here span the painter's palette from the cave walls
//! to the 1800s, each under a stable id (`"vermilion"`, `"lead_white"`)
//! that other crates, such as `simbiguity-materials`, can use to name a
//! paint's pigments.
//!
//! **Where the numbers come from.** Every spectrum is a real measurement
//! from the open CHSOS *Pigments Checker* FORS database: the pigment
//! ground in an acrylic binder ([`BINDER`]) and brushed onto card. Two
//! pigments the palette would like are missing from that set; their
//! nearest measured relatives stand in, and say so in [`Pigment::note`]:
//! gamboge for Indian yellow, malachite for emerald green.
//!
//! **What the numbers are not.** A brushed swatch on card is not an
//! infinitely thick layer, so the lightest pigments read a little low
//! (lead white is 55–68 %, where a thick lead white layer reaches 85 %)
//! and the card shows through the most transparent glazes. The
//! [`Pigment::scattering`] values, which [`crate::paint`] needs to mix
//! paints, are *estimates*: relative hiding power, lead white = 1, chosen
//! from the painters' literature (opaque lead white and vermilion,
//! transparent lakes and Prussian blue), not measured here.

use crate::error::ColourError;
use crate::pigment_data::REFLECTANCE;
use crate::spectrum::Spectrum;

/// The binder every spectrum in this table was measured in.
pub const BINDER: &str = "acrylic, brushed on cardboard";

/// One pigment: who it is, how it reflects light, and how strongly it
/// scatters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pigment {
    /// Stable id, lower case with underscores (`"prussian_blue"`).
    pub id: &'static str,
    /// The painter's name for it.
    pub name: &'static str,
    /// A sentence of history: what it is and when it was used.
    pub note: &'static str,
    /// The sample's name in the source database.
    pub source_sample: &'static str,
    /// Estimated scattering strength relative to lead white (`1`): how
    /// well a layer of it hides what is underneath. Lakes and Prussian
    /// blue are transparent (about 0.1), earths and vermilion opaque.
    pub scattering: f64,
    /// Measured reflectance of the masstone (the pure pigment in binder),
    /// a fraction at each wavelength.
    pub reflectance: Spectrum,
}

const fn pigment(
    row: usize,
    id: &'static str,
    name: &'static str,
    source_sample: &'static str,
    scattering: f64,
    note: &'static str,
) -> Pigment {
    Pigment {
        id,
        name,
        note,
        source_sample,
        scattering,
        reflectance: Spectrum::new(REFLECTANCE[row]),
    }
}

/// Every pigment in the table, roughly from white through red, yellow,
/// green and blue to brown and black.
pub static PIGMENTS: [Pigment; 23] = [
    pigment(0, "lead_white", "Lead white", "lead white", 1.0,
        "Basic lead carbonate: the painter's main white from antiquity until zinc and titanium whites replaced it in the 1800s and 1900s."),
    pigment(1, "chalk", "Chalk", "chalk", 0.35,
        "Calcium carbonate: a cheap white for grounds, and nearly transparent in oil."),
    pigment(2, "vermilion", "Vermilion", "vermilion nat", 0.6,
        "Mercury sulfide, ground from the mineral cinnabar: the brilliant opaque red of the Middle Ages, which can darken in light."),
    pigment(3, "red_ochre", "Red ochre", "red ochre", 0.5,
        "Iron oxide clay: one of the first colours ever painted, on cave walls 40 000 years ago."),
    pigment(4, "red_lead", "Red lead", "red lead", 0.6,
        "Lead tetroxide, made by roasting lead white: the orange-red of medieval manuscripts (minium, hence 'miniature')."),
    pigment(5, "madder_lake", "Madder lake", "madder lake", 0.08,
        "A transparent red dye from madder root fixed onto a white base, used as a glaze since antiquity; it fades in light."),
    pigment(6, "carmine_lake", "Carmine lake", "carmine lake", 0.08,
        "A crimson dye from cochineal insects, prized after 1500 and notoriously fugitive in light."),
    pigment(7, "gamboge", "Gamboge (for Indian yellow)", "gamboge", 0.08,
        "A transparent yellow gum resin from Southeast Asia. It stands in here for Indian yellow, which the source does not include."),
    pigment(8, "yellow_ochre", "Yellow ochre", "yellow ochre", 0.45,
        "Hydrated iron oxide clay: a stable, earthy yellow used in every period."),
    pigment(9, "lead_tin_yellow", "Lead-tin yellow", "lead tin y I", 0.7,
        "Lead stannate (type I): the bright lemon yellow of 1400s–1700s painting, then forgotten until the 1940s."),
    pigment(10, "naples_yellow", "Naples yellow", "naples yellow", 0.6,
        "Lead antimonate: a warm, opaque yellow, common from the 1700s."),
    pigment(11, "orpiment", "Orpiment", "orpiment", 0.4,
        "Arsenic sulfide, a golden mineral: brilliant, poisonous, and unstable next to copper and lead pigments."),
    pigment(12, "verdigris", "Verdigris", "verdigris", 0.2,
        "Copper acetate, scraped from copper sheets hung over vinegar: a vivid green that browns with age."),
    pigment(13, "green_earth", "Green earth", "green earth", 0.3,
        "Terre verte, a greenish clay: the underpaint for flesh in medieval Italian panels."),
    pigment(14, "malachite", "Malachite (for emerald green)", "malachite", 0.3,
        "Copper carbonate mineral, the oldest bright green. It stands in here for emerald green, which the source does not include."),
    pigment(15, "viridian", "Viridian", "viridian", 0.25,
        "Hydrated chromium oxide, from 1859: a cool, transparent, permanent green."),
    pigment(16, "ultramarine", "Ultramarine (natural)", "ultramarine b nat", 0.25,
        "Ground lapis lazuli from Afghanistan, once dearer than gold and kept for the Virgin's robe."),
    pigment(17, "smalt", "Smalt", "smalt", 0.3,
        "Blue cobalt glass, ground: a cheap blue of the 1500s and 1600s that often turns grey in oil."),
    pigment(18, "azurite", "Azurite", "azurite", 0.35,
        "Blue copper carbonate mineral: the everyday blue of medieval and Renaissance Europe."),
    pigment(19, "indigo", "Indigo", "indigo", 0.1,
        "A plant dye from woad or the indigo plant, a dark transparent blue."),
    pigment(20, "prussian_blue", "Prussian blue", "prussian blue", 0.1,
        "Iron ferrocyanide, made by accident in Berlin in 1704: the first modern synthetic pigment, intensely strong."),
    pigment(21, "raw_umber", "Raw umber", "raw umber", 0.3,
        "A brown earth of iron and manganese oxides, from Umbria."),
    pigment(22, "bone_black", "Bone black", "bone black", 0.3,
        "Charred animal bone: the usual black of oil painters."),
];

/// The pigment with id `id`, or [`ColourError::UnknownPigment`].
pub fn pigment_by_id(id: &str) -> Result<&'static Pigment, ColourError> {
    PIGMENTS
        .iter()
        .find(|p| p.id == id)
        .ok_or(ColourError::UnknownPigment)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cie::surface_xyz;
    use crate::cie::white_point;
    use crate::difference::Lab;

    /// Ids are unique, so naming a pigment always means one thing.
    #[test]
    fn ids_are_unique() {
        for (i, a) in PIGMENTS.iter().enumerate() {
            for b in &PIGMENTS[i + 1..] {
                assert_ne!(a.id, b.id);
            }
        }
        assert_eq!(pigment_by_id("vermilion").unwrap().name, "Vermilion");
        assert_eq!(
            pigment_by_id("unobtainium"),
            Err(ColourError::UnknownPigment)
        );
    }

    /// Every measured value is a real reflectance, between 0 and 1, and
    /// every scattering estimate is positive.
    #[test]
    fn reflectances_are_fractions() {
        for p in &PIGMENTS {
            assert!(p.scattering > 0.0, "{}", p.id);
            for v in p.reflectance.values {
                assert!((0.0..=1.0).contains(&v), "{} has {v}", p.id);
            }
        }
    }

    /// The measurements behave like the colours they are named for: in
    /// daylight vermilion is red (a* > 30), lead-tin yellow is yellow
    /// (b* > 20; the type I sample is a pale lemon), ultramarine is blue
    /// (b* < −20), viridian is green (a* < −10), and bone black is dark
    /// (L* < 20). Only Prussian blue is darker still: used neat it absorbs
    /// so strongly that it looks almost black, which is why painters
    /// always let it down with white.
    #[test]
    fn the_spectra_have_the_right_colours() {
        let d65 = Spectrum::d65();
        let white = white_point(&d65).unwrap();
        let lab = |id: &str| {
            let p = pigment_by_id(id).unwrap();
            Lab::from_xyz(surface_xyz(&p.reflectance, &d65).unwrap(), white)
        };
        assert!(lab("vermilion").a > 30.0, "{:?}", lab("vermilion"));
        assert!(
            lab("lead_tin_yellow").b > 20.0,
            "{:?}",
            lab("lead_tin_yellow")
        );
        assert!(lab("ultramarine").b < -20.0, "{:?}", lab("ultramarine"));
        assert!(lab("viridian").a < -10.0, "{:?}", lab("viridian"));
        let black = lab("bone_black").l;
        assert!(black < 20.0);
        for p in PIGMENTS.iter().filter(|p| p.id != "prussian_blue") {
            assert!(lab(p.id).l >= black, "{}", p.id);
        }
        assert!(lab("prussian_blue").l < black);
    }

    /// Vermilion's signature is a sharp step: almost nothing reflected
    /// below 580 nm, about half above 610 nm. That cliff is how a
    /// conservator recognises it.
    #[test]
    fn vermilion_has_its_sharp_red_edge() {
        let r = pigment_by_id("vermilion").unwrap().reflectance;
        assert!(r.at(550.0) < 0.12, "{}", r.at(550.0));
        assert!(r.at(620.0) > 0.4, "{}", r.at(620.0));
    }

    /// `pigment` assembles one table entry: the names and history you pass
    /// in, plus the measured reflectance from row `row` of the spectral
    /// data. Building vermilion from row 2 by hand must give exactly the
    /// entry in the table, so the names and the measurements can never
    /// drift apart.
    #[test]
    fn pigment_joins_names_to_their_measured_row() {
        let v = pigment(2, "vermilion", "Vermilion", "vermilion nat", 0.6, "a note");
        assert_eq!(v.id, "vermilion");
        assert_eq!(v.name, "Vermilion");
        assert_eq!(v.source_sample, "vermilion nat");
        assert_eq!(v.scattering, 0.6);
        assert_eq!(v.note, "a note");
        assert_eq!(v.reflectance.values, REFLECTANCE[2]);
        assert_eq!(v.reflectance, PIGMENTS[2].reflectance);
    }
}
