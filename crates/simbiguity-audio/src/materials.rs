//! What a material does to sound, read from the shared catalog.
//!
//! This module keeps no table of its own: every number comes from
//! [`simbiguity_materials`], so the oak floor a renderer draws is the oak
//! floor this crate hears.

use crate::error::AudioError;
use simbiguity_materials::{find, transmission_loss_db, Material, MaterialError, OCTAVE_BANDS_HZ};

fn material(id: &str) -> Result<&'static Material, AudioError> {
    find(id).map_err(|_| AudioError::Material("unknown material id"))
}

fn from_catalog(e: MaterialError) -> AudioError {
    match e {
        MaterialError::UnknownMaterial => AudioError::Material("unknown material id"),
        MaterialError::NoData(what) => AudioError::Material(what),
        MaterialError::InvalidParameter(what) => AudioError::InvalidParameter(what),
    }
}

/// The absorption coefficients α of material `id` at the six octave bands
/// ([`crate::BANDS_HZ`]): the fraction of sound energy its surface soaks up
/// instead of reflecting. Brick is about 0.03 (it reflects 97%); wool carpet
/// at 2 kHz is 0.6.
pub fn absorption(id: &str) -> Result<[f64; 6], AudioError> {
    material(id)?
        .sound
        .absorption
        .map(|a| a.value)
        .ok_or(AudioError::Material("sound absorption"))
}

/// The transmission loss in dB at each octave band of a wall, pane or door
/// of material `id` at its typical thickness: how many decibels quieter a
/// sound is on the far side. From the mass law, so heavy materials block
/// more, and every material blocks high notes more than low ones.
pub fn transmission_loss(id: &str) -> Result<[f64; 6], AudioError> {
    let m = material(id)?;
    let mut out = [0.0; 6];
    for (o, f) in out.iter_mut().zip(OCTAVE_BANDS_HZ) {
        // The mass law can dip below zero for very light panels at low
        // notes; a real panel never makes a sound louder, so clamp at 0 dB.
        *o = transmission_loss_db(m, f).map_err(from_catalog)?.max(0.0);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Brick reflects almost everything: the catalog gives α = 0.03 at
    /// 125 Hz rising to 0.07 at 4 kHz. Reading it here must give exactly the
    /// catalog's numbers, because this crate keeps no table of its own.
    #[test]
    fn brick_absorption_comes_from_the_catalog() {
        assert_eq!(
            absorption("brick").unwrap(),
            [0.03, 0.03, 0.03, 0.04, 0.05, 0.07]
        );
    }

    /// Wool carpet absorbs far more than brick at every band above the
    /// lowest: soft, porous materials turn sound into a little heat.
    #[test]
    fn carpet_absorbs_more_than_brick() {
        let carpet = absorption("wool-carpet").unwrap();
        let brick = absorption("brick").unwrap();
        assert!(carpet[2..].iter().zip(&brick[2..]).all(|(c, b)| c > b));
    }

    /// The mass law: every octave up, a panel blocks more. So an oak door's
    /// transmission loss must rise (or hold) from 125 Hz to 4 kHz, and is
    /// never negative.
    #[test]
    fn transmission_loss_rises_with_pitch() {
        let tl = transmission_loss("oak").unwrap();
        assert!(tl.iter().all(|&x| x >= 0.0));
        assert!(tl.windows(2).all(|w| w[1] >= w[0]), "{tl:?}");
        assert!(tl[5] > tl[0]);
    }

    /// A heavier wall blocks more sound than a lighter one: brick beats oak
    /// at 500 Hz.
    #[test]
    fn heavier_walls_block_more() {
        assert!(transmission_loss("brick").unwrap()[2] > transmission_loss("oak").unwrap()[2]);
    }

    /// An id the catalog has never heard of is an error, not silence.
    #[test]
    fn unknown_ids_are_refused() {
        assert_eq!(
            absorption("unobtainium"),
            Err(AudioError::Material("unknown material id"))
        );
        assert!(transmission_loss("unobtainium").is_err());
    }

    /// Air has no absorption table (it is not a surface), so asking for one
    /// is refused with a message that says what is missing.
    #[test]
    fn materials_without_sound_data_are_refused() {
        assert_eq!(
            absorption("air"),
            Err(AudioError::Material("sound absorption"))
        );
    }

    /// The shared catalog reports its own errors; `from_catalog` translates
    /// each into the audio engine's error so callers only ever see one
    /// kind. An unknown id and missing data are both material problems
    /// (keeping the catalog's description of what was missing), while a bad
    /// number stays a bad number.
    #[test]
    fn catalog_errors_become_audio_errors() {
        assert_eq!(
            from_catalog(MaterialError::UnknownMaterial),
            AudioError::Material("unknown material id")
        );
        assert_eq!(
            from_catalog(MaterialError::NoData("sound absorption")),
            AudioError::Material("sound absorption")
        );
        assert_eq!(
            from_catalog(MaterialError::InvalidParameter("frequency")),
            AudioError::InvalidParameter("frequency")
        );
    }
}
