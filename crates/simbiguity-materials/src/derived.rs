//! Small helpers every engine would otherwise rewrite: head-on reflectance,
//! how fast heat spreads, mass, how much a room soaks up sound, how long it
//! rings, and how much a wall blocks.

use crate::{in_range, Material, MaterialError, Transmission, OCTAVE_BANDS_HZ};
use simbiguity_math::float::ln;

/// The fraction of light a smooth surface reflects when seen straight on,
/// from its index of refraction `n` (in air):
///
/// `F0 = ((n − 1) / (n + 1))²`
///
/// Glass (n = 1.5) gives 0.04: a window reflects 4% head on, which is why
/// you see a faint reflection of yourself. Water (1.333) gives about 2%.
/// Renderers start the Fresnel curve from this value.
pub fn fresnel_f0(ior: f64) -> Result<f64, MaterialError> {
    let n = in_range(ior, 1.0, 10.0, "index of refraction")?;
    let r = (n - 1.0) / (n + 1.0);
    Ok(r * r)
}

/// Converts a transmissive material's glTF-style attenuation colour and
/// reference distance into Beer–Lambert absorption coefficients `σ_a` (`m⁻¹`)
/// per linear RGB channel: `σ_a = −ln(color) / distance`.
pub fn attenuation_coefficients(t: &Transmission) -> Result<[f64; 3], MaterialError> {
    let d = in_range(
        t.attenuation_distance.value,
        f64::MIN_POSITIVE,
        f64::MAX,
        "attenuation distance",
    )?;
    let mut out = [0.0; 3];
    for (o, c) in out.iter_mut().zip(t.attenuation_color.value) {
        let clamped = in_range(c, 0.0, 1.0, "attenuation color")?;
        *o = if clamped >= 1.0 {
            0.0
        } else {
            -ln(clamped.max(1e-6)) / d
        };
    }
    Ok(out)
}

/// Thermal diffusivity `α = k / (ρ·c)` in m²/s: how fast a temperature
/// change spreads through the material. Metals spread heat thousands of
/// times faster than wood, which is why a brass handle warms through
/// quickly and an oak one does not.
pub fn thermal_diffusivity(m: &Material) -> f64 {
    m.heat.conductivity.value / (m.mechanics.density.value * m.heat.specific_heat.value)
}

/// Mass in kg of `volume_m3` cubic metres of the material: `m = ρ·V`.
/// A cubic metre of water is a tonne.
pub fn mass(m: &Material, volume_m3: f64) -> Result<f64, MaterialError> {
    let v = in_range(volume_m3, 0.0, f64::MAX, "volume")?;
    Ok(m.mechanics.density.value * v)
}

/// Sabine absorption area `A = S·α` in m² (metric sabins), per octave band,
/// of `surface_m2` square metres of the material. Add the areas of every
/// surface in a room to get its total absorption.
pub fn absorption_area(m: &Material, surface_m2: f64) -> Result<[f64; 6], MaterialError> {
    let s = in_range(surface_m2, 0.0, f64::MAX, "surface area")?;
    let alpha = m
        .sound
        .absorption
        .ok_or(MaterialError::NoData("sound absorption"))?
        .value;
    let mut out = [0.0; 6];
    for (o, a) in out.iter_mut().zip(alpha) {
        *o = s * a;
    }
    Ok(out)
}

/// Sabine's reverberation time `T60 = 0.161 · V / A` in seconds: how long a
/// room of `volume_m3` with total absorption `area_m2` takes for a sound to
/// fade by 60 dB. A bare stone hall rings for seconds; a carpeted bedroom
/// for well under one.
pub fn reverberation_time(volume_m3: f64, area_m2: f64) -> Result<f64, MaterialError> {
    let v = in_range(volume_m3, 0.0, f64::MAX, "volume")?;
    let a = in_range(area_m2, f64::MIN_POSITIVE, f64::MAX, "absorption area")?;
    Ok(0.161 * v / a)
}

/// Sound transmission loss in dB through a panel of the material at its
/// typical barrier thickness, at `frequency_hz`, by the field-incidence
/// mass law:
///
/// `TL = 20·log10(m_s · f) − 47`, with `m_s = ρ · thickness` in kg/m².
///
/// Doubling the mass or the frequency adds 6 dB. Real walls fall short of
/// this at their coincidence frequency and wherever air leaks round a door,
/// so treat it as an upper estimate (Long, *Architectural Acoustics*, ch. 9).
pub fn transmission_loss_db(m: &Material, frequency_hz: f64) -> Result<f64, MaterialError> {
    let f = in_range(
        frequency_hz,
        OCTAVE_BANDS_HZ[0] / 2.0,
        OCTAVE_BANDS_HZ[5] * 2.0,
        "frequency",
    )?;
    let t = m
        .sound
        .barrier_thickness
        .ok_or(MaterialError::NoData("barrier thickness"))?
        .value;
    let surface_density = m.mechanics.density.value * t;
    Ok(20.0 * log10(surface_density * f) - 47.0)
}

/// Base-10 logarithm from the deterministic natural log: `log10 x = ln x / ln 10`.
fn log10(x: f64) -> f64 {
    ln(x) / core::f64::consts::LN_10
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::find;

    /// The textbook case: glass with n = 1.5 reflects ((0.5)/(2.5))² = 4%
    /// of the light that hits it straight on.
    #[test]
    fn glass_reflects_four_percent_head_on() {
        assert!((fresnel_f0(1.5).unwrap() - 0.04).abs() < 1e-9);
    }

    /// Water's catalog index 1.333 gives (0.333/2.333)² ≈ 2.04%, half what
    /// glass reflects: why a still pond is a dimmer mirror than a window.
    #[test]
    fn water_reflects_two_percent_head_on() {
        let n = find("water").unwrap().look.unwrap().ior.unwrap().value;
        assert!((fresnel_f0(n).unwrap() - 0.0204).abs() < 1e-4);
    }

    /// n = 1 (air into air) reflects nothing; n below 1 or NaN is refused.
    #[test]
    fn fresnel_edges() {
        assert_eq!(fresnel_f0(1.0), Ok(0.0));
        assert!(fresnel_f0(0.5).is_err());
        assert!(fresnel_f0(f64::NAN).is_err());
    }

    /// A cubic metre of water weighs a tonne, the textbook fact behind the
    /// original definition of the kilogram.
    #[test]
    fn cubic_metre_of_water_has_a_mass_of_a_tonne() {
        let water = find("water").unwrap();
        assert!((mass(water, 1.0).unwrap() - 1000.0).abs() < 1e-9);
        assert_eq!(
            mass(water, -1.0),
            Err(MaterialError::InvalidParameter("volume"))
        );
    }

    /// Oak's diffusivity is k/(ρc) = 0.17 / (700 × 2385) ≈ 1.02e-7 m²/s,
    /// and copper spreads heat over a thousand times faster.
    #[test]
    fn copper_spreads_heat_far_faster_than_oak() {
        let oak = thermal_diffusivity(find("oak").unwrap());
        assert!((oak - 0.17 / (700.0 * 2385.0)).abs() < 1e-18);
        let copper = thermal_diffusivity(find("copper").unwrap());
        assert!(copper / oak > 1000.0);
    }

    /// 20 m² of carpet at 1 kHz (α = 0.37) adds 7.4 m² of absorption; in a
    /// 50 m³ room with that alone, Sabine gives 0.161 × 50 / 7.4 ≈ 1.09 s.
    #[test]
    fn carpet_absorption_and_sabine_reverberation() {
        let a = absorption_area(find("wool-carpet").unwrap(), 20.0).unwrap();
        assert!((a[3] - 7.4).abs() < 1e-12);
        let t = reverberation_time(50.0, a[3]).unwrap();
        assert!((t - 0.161 * 50.0 / 7.4).abs() < 1e-12);
        assert_eq!(
            absorption_area(find("air").unwrap(), 1.0),
            Err(MaterialError::NoData("sound absorption"))
        );
        assert!(reverberation_time(50.0, 0.0).is_err());
    }

    /// A 4 mm pane is 10 kg/m², so at 500 Hz the mass law gives
    /// 20·log10(5000) − 47 ≈ 27.0 dB, and doubling the frequency adds 6 dB.
    #[test]
    fn mass_law_for_a_window_pane() {
        let glass = find("glass").unwrap();
        let at_500 = transmission_loss_db(glass, 500.0).unwrap();
        assert!((at_500 - (20.0 * 5000f64.log10() - 47.0)).abs() < 1e-9);
        let at_1k = transmission_loss_db(glass, 1000.0).unwrap();
        assert!((at_1k - at_500 - 20.0 * 2f64.log10()).abs() < 1e-9);
        assert!(transmission_loss_db(find("marble").unwrap(), 500.0).is_err());
        assert!(transmission_loss_db(glass, 10.0).is_err());
    }

    /// Our deterministic log10 agrees with the platform's to rounding, on
    /// powers of ten and in between.
    #[test]
    fn log10_matches_std() {
        for x in [1.0, 10.0, 1000.0, 5000.0, 0.01, 2.0] {
            assert!((log10(x) - x.log10()).abs() < 1e-12, "{x}");
        }
    }

    /// Beer–Lambert absorption coefficients `σ_a = -ln(c) / d` are higher in
    /// red and blue than green for bottle glass, positive for water, and reject
    /// invalid non-positive attenuation distances.
    #[test]
    fn attenuation_coefficients_match_beer_lambert_definition() {
        let bottle_tx = find("bottle-glass")
            .unwrap()
            .look
            .unwrap()
            .transmission
            .unwrap();
        let bottle = attenuation_coefficients(&bottle_tx).unwrap();
        assert!(bottle[0] > bottle[1] && bottle[2] > bottle[1]);
        let water_tx = find("water").unwrap().look.unwrap().transmission.unwrap();
        let water = attenuation_coefficients(&water_tx).unwrap();
        // Water absorbs red much faster than blue.
        assert!(water[0] > water[2] && water[2] > 0.0);
        let mut bad = water_tx;
        bad.attenuation_distance.value = 0.0;
        assert_eq!(
            attenuation_coefficients(&bad),
            Err(MaterialError::InvalidParameter("attenuation distance"))
        );
    }
}
