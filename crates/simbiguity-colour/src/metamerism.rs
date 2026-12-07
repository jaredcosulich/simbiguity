//! Metamerism: two paints that match by lamplight and part in daylight.
//!
//! A restorer touching up a medieval panel by candlelight mixes a green
//! from the pigments on their bench until it matches the old green
//! earth exactly. Next morning, in daylight, the patch stands out. Nothing
//! changed but the light.
//!
//! The eye reduces each spectrum to three numbers ([`crate::cie`]). The
//! restorer's mix has a different spectrum from the original, but under
//! the warm lamp the two products land on the same three numbers. Daylight
//! weights the wavelengths differently, the products change by different
//! amounts, and the three numbers come apart. Pairs like this are
//! **metamers**, and the tell-tale sign is that their reflectance curves
//! cross each other several times.
//!
//! [`lamplight_greens`] builds the pair used by the demo and the tests:
//! green earth with a little chalk, matched under a 2200 K lamp by
//! [`crate::paint::match_mix`] with ultramarine, orpiment, carmine lake
//! and chalk.

use alloc::vec::Vec;

use crate::error::ColourError;
use crate::paint::{match_mix, Paint};
use crate::pigments::{pigment_by_id, Pigment};
use crate::spectrum::Spectrum;

/// The lamp the greens are matched under: a black body at 2200 K, about
/// a dim tungsten filament or an oil lamp.
pub const LAMP_KELVIN: f64 = 2200.0;

/// The original green: green earth and chalk, 2 : 1.
pub const ORIGINAL: [(&str, f64); 2] = [("green_earth", 2.0), ("chalk", 1.0)];

/// The pigments the restorer matches it with.
pub const RESTORER_PIGMENTS: [&str; 4] = ["ultramarine", "orpiment", "carmine_lake", "chalk"];

/// A pair of paints that match under one light.
#[derive(Debug, Clone, PartialEq)]
pub struct MetamericPair {
    /// The original paint's reflectance.
    pub original: Spectrum,
    /// The matching paint's reflectance.
    pub copy: Spectrum,
    /// The copy's recipe: pigment ids with weights summing to 1.
    pub recipe: Vec<(&'static str, f64)>,
}

/// The two greens: green earth with chalk, and the mix of
/// [`RESTORER_PIGMENTS`] that matches it under a [`LAMP_KELVIN`] lamp.
pub fn lamplight_greens() -> Result<MetamericPair, ColourError> {
    let mut original = Vec::new();
    for (id, w) in ORIGINAL {
        original.push((pigment_by_id(id)?, w));
    }
    let original = Paint::mix(&original)?.reflectance();
    let lamp = Spectrum::blackbody(LAMP_KELVIN)?;
    let mut pigments: Vec<&Pigment> = Vec::new();
    for id in RESTORER_PIGMENTS {
        pigments.push(pigment_by_id(id)?);
    }
    let weights = match_mix(&original, &lamp, &pigments)?;
    let parts: Vec<(&Pigment, f64)> = pigments
        .iter()
        .copied()
        .zip(weights.iter().copied())
        .collect();
    let copy = Paint::mix(&parts)?.reflectance();
    let recipe = pigments.iter().map(|p| p.id).zip(weights).collect();
    Ok(MetamericPair {
        original,
        copy,
        recipe,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::difference::difference_under;

    /// Under the 2200 K lamp the restorer's green and the original are
    /// indistinguishable: ΔE₀₀ at most 1.0.
    #[test]
    fn metameric_pair_matches_under_lamp() {
        let pair = lamplight_greens().unwrap();
        let lamp = Spectrum::blackbody(LAMP_KELVIN).unwrap();
        let de = difference_under(&pair.original, &pair.copy, &lamp).unwrap();
        assert!(de <= 1.0, "ΔE00 under the lamp = {de}");
    }

    /// The same two paints in daylight (D65) are obviously different:
    /// ΔE₀₀ at least 5.0. Only the light changed.
    #[test]
    fn metameric_pair_differs_in_daylight() {
        let pair = lamplight_greens().unwrap();
        let de = difference_under(&pair.original, &pair.copy, &Spectrum::d65()).unwrap();
        assert!(de >= 5.0, "ΔE00 in daylight = {de}");
    }

    /// The sign of a metameric pair: the two reflectance curves cross
    /// each other at least three times across the visible range. (Curves
    /// that never cross cannot match under any light.)
    #[test]
    fn metamers_cross_at_least_three_times() {
        let pair = lamplight_greens().unwrap();
        let diff: Vec<f64> = (0..pair.original.values.len())
            .map(|i| pair.original.values[i] - pair.copy.values[i])
            .collect();
        let crossings = diff.windows(2).filter(|w| w[0] * w[1] < 0.0).count();
        assert!(crossings >= 3, "{crossings} crossings");
    }

    /// The recipe uses all four pigments in positive amounts summing to 1.
    #[test]
    fn the_recipe_is_a_real_mix() {
        let pair = lamplight_greens().unwrap();
        assert_eq!(pair.recipe.len(), 4);
        let total: f64 = pair.recipe.iter().map(|(_, w)| w).sum();
        assert!((total - 1.0).abs() < 1e-12);
        assert!(pair.recipe.iter().all(|(_, w)| *w > 0.0));
    }
}
