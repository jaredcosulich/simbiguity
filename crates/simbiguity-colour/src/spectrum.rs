//! Light and surfaces as spectra: how much of each wavelength there is.
//!
//! A lamp gives off some light at every wavelength; a painted surface
//! sends back some fraction of each. Both are a [`Spectrum`]: 81 numbers,
//! one for every 5 nm from 380 nm (deep violet) to 780 nm (deep red).
//! Light reaching the eye from the surface is the product of the two,
//! wavelength by wavelength ([`Spectrum::product`]).
//!
//! The eye then squeezes that whole curve into just three numbers
//! ([`crate::cie`]). Squeezing 81 numbers into 3 throws information away,
//! so two quite different curves can land on the same three numbers and
//! look identical. That is **metamerism**, and it is why two paints that
//! match by lamplight can part company in daylight: change the lamp, and
//! the products change by different amounts.
//!
//! Standard lights:
//! - [`Spectrum::d65`]: average north-sky daylight, the CIE's table.
//! - [`Spectrum::illuminant_a`]: a household tungsten bulb, defined by the
//!   CIE as Planck's law for a black body at 2856 K.
//! - [`Spectrum::blackbody`]: any hot glowing body (a candle flame is about
//!   1900 K, a dim filament 2200 K, the sun's surface 5800 K).

use simbiguity_math::float;

use crate::error::{positive, ColourError};
use crate::tables;

pub use crate::fresnel::{
    conductor_fresnel, conductor_fresnel_sp, dielectric_fresnel, dielectric_fresnel_sp,
    spectrum_to_linear_srgb, thin_film_reflectance, thin_film_reflectance_nm, ComplexIndex,
};

/// The shortest wavelength sampled, nanometres.
pub const START_NM: f64 = 380.0;
/// The spacing between samples, nanometres.
pub const STEP_NM: f64 = 5.0;
/// How many samples a spectrum holds: 380, 385, …, 780 nm.
pub const SAMPLES: usize = 81;

/// The second radiation constant `c₂ = hc/k` (CODATA 2018), metre-kelvin.
pub const C2: f64 = 1.438_776_877e-2;

/// The value of `c₂` the CIE used when it defined illuminant A in 1931,
/// metre-kelvin. With this value the bulb's temperature is 2848 K; with
/// today's [`C2`] the same curve is 2856 K, the number usually quoted.
pub const C2_ILLUMINANT_A: f64 = 1.435e-2;

/// Values at 81 wavelengths, 380–780 nm in 5 nm steps: a light's
/// relative power, or a surface's reflectance (`0..=1`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spectrum {
    /// The value at each wavelength; index `i` is [`Spectrum::wavelength`]`(i)`.
    pub values: [f64; SAMPLES],
}

impl Spectrum {
    /// A spectrum from its 81 values.
    pub const fn new(values: [f64; SAMPLES]) -> Spectrum {
        Spectrum { values }
    }

    /// The same value at every wavelength: a perfectly grey surface, or
    /// "equal-energy" light (CIE illuminant E).
    pub const fn constant(value: f64) -> Spectrum {
        Spectrum {
            values: [value; SAMPLES],
        }
    }

    /// The wavelength of sample `i`, nanometres.
    pub fn wavelength(i: usize) -> f64 {
        START_NM + STEP_NM * i as f64
    }

    /// A spectrum built by asking `f` for the value at each wavelength (nm).
    pub fn from_fn(mut f: impl FnMut(f64) -> f64) -> Spectrum {
        let mut values = [0.0; SAMPLES];
        for (i, v) in values.iter_mut().enumerate() {
            *v = f(Spectrum::wavelength(i));
        }
        Spectrum { values }
    }

    /// The value at any wavelength `nm`, read off straight lines between
    /// samples; outside 380–780 nm the end value is used.
    pub fn at(&self, nm: f64) -> f64 {
        let t = (nm - START_NM) / STEP_NM;
        if t.is_nan() || t <= 0.0 {
            return self.values[0];
        }
        if t >= (SAMPLES - 1) as f64 {
            return self.values[SAMPLES - 1];
        }
        let i = float::floor(t) as usize;
        let f = t - i as f64;
        self.values[i] * (1.0 - f) + self.values[i + 1] * f
    }

    /// Wavelength by wavelength, `self × other`: the light a surface
    /// sends back when this light falls on it.
    pub fn product(&self, other: &Spectrum) -> Spectrum {
        let mut values = self.values;
        for (v, o) in values.iter_mut().zip(other.values) {
            *v *= o;
        }
        Spectrum { values }
    }

    /// Every value multiplied by `k`: a brighter or dimmer copy.
    pub fn scaled(&self, k: f64) -> Spectrum {
        Spectrum {
            values: self.values.map(|v| v * k),
        }
    }

    /// CIE standard illuminant D65: average daylight with the sun and a
    /// clear north sky, about 6500 K. The white point of sRGB screens.
    pub fn d65() -> Spectrum {
        Spectrum::new(tables::D65)
    }

    /// CIE standard illuminant D50: horizon daylight used for graphic arts
    /// and ICC profile connection spaces, constructed from the CIE 15:2004
    /// daylight basis functions `S₀`, `S₁`, `S₂` at correlated colour
    /// temperature 5003 K (scaled to 100 at 560 nm).
    pub fn d50() -> Spectrum {
        let t = 5003.0_f64;
        let x_d = -4.6070e9 / (t * t * t) + 2.9678e6 / (t * t) + 0.09911e3 / t + 0.244063;
        let y_d = -3.000 * x_d * x_d + 2.870 * x_d - 0.275;
        let m = 0.0241 + 0.2562 * x_d - 0.7341 * y_d;
        let m1 = (-1.3515 - 1.7703 * x_d + 5.9114 * y_d) / m;
        let m2 = (0.0300 - 31.4424 * x_d + 30.0717 * y_d) / m;
        let mut values = [0.0; SAMPLES];
        for (i, v) in values.iter_mut().enumerate() {
            *v = tables::DAYLIGHT_S0[i] + m1 * tables::DAYLIGHT_S1[i] + m2 * tables::DAYLIGHT_S2[i];
        }
        Spectrum { values }
    }

    /// CIE standard illuminant A: a gas-filled tungsten bulb. It is
    /// *defined* as Planck's law at 2848 K with the 1931 constant
    /// [`C2_ILLUMINANT_A`] (equivalent to 2856 K today), scaled to 100 at
    /// 560 nm.
    pub fn illuminant_a() -> Spectrum {
        planck_spectrum(2848.0, C2_ILLUMINANT_A)
    }

    /// The light of an ideal black body at `kelvin` (Planck's law), scaled
    /// to 100 at 560 nm. Only the shape matters for colour. Fails for a
    /// temperature that is not finite and positive.
    pub fn blackbody(kelvin: f64) -> Result<Spectrum, ColourError> {
        let kelvin = positive(kelvin, "temperature")?;
        Ok(planck_spectrum(kelvin, C2))
    }
}

/// Planck's law `B(λ, T) ∝ λ⁻⁵ / (exp(c₂/λT) − 1)` with radiation
/// constant `c2`, scaled to 100 at 560 nm.
fn planck_spectrum(kelvin: f64, c2: f64) -> Spectrum {
    let b = |nm: f64| {
        let l = nm * 1e-9;
        let l2 = l * l;
        1.0 / (l2 * l2 * l * (float::exp(c2 / (l * kelvin)) - 1.0))
    };
    let reference = b(560.0);
    Spectrum::from_fn(|nm| 100.0 * b(nm) / reference)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The samples run from 380 nm to 780 nm in 5 nm steps: 81 of them,
    /// with sample 36 at 560 nm.
    #[test]
    fn samples_cover_the_visible_range() {
        assert_eq!(Spectrum::wavelength(0), 380.0);
        assert_eq!(Spectrum::wavelength(36), 560.0);
        assert_eq!(Spectrum::wavelength(SAMPLES - 1), 780.0);
    }

    /// Reading between samples follows a straight line: halfway from 380
    /// (value 0) to 385 nm (value 1) is 0.5. Outside the range the end
    /// value is used, so asking for ultraviolet does not invent numbers.
    #[test]
    fn at_interpolates_between_samples() {
        let s = Spectrum::from_fn(|nm| (nm - 380.0) / 5.0);
        assert!((s.at(382.5) - 0.5).abs() < 1e-12);
        assert_eq!(s.at(300.0), 0.0);
        assert_eq!(s.at(900.0), 80.0);
        assert_eq!(s.at(f64::NAN), 0.0);
    }

    /// A surface reflecting half of everything, lit by a light of 100,
    /// sends back 50 at every wavelength: the product is taken sample by
    /// sample.
    #[test]
    fn product_multiplies_wavelength_by_wavelength() {
        let light = Spectrum::constant(100.0);
        let grey = Spectrum::constant(0.5);
        assert_eq!(light.product(&grey), Spectrum::constant(50.0));
        assert_eq!(grey.scaled(2.0), Spectrum::constant(1.0));
    }

    /// Every standard light here is scaled to exactly 100 at 560 nm, the
    /// CIE convention, so their shapes can be compared directly.
    #[test]
    fn standard_lights_are_100_at_560_nm() {
        assert!((Spectrum::d65().values[36] - 100.0).abs() < 1e-9);
        assert!((Spectrum::illuminant_a().values[36] - 100.0).abs() < 1e-9);
        let candle = Spectrum::blackbody(1900.0).unwrap();
        assert!((candle.values[36] - 100.0).abs() < 1e-9);
    }

    /// A tungsten bulb is far redder than daylight: illuminant A gives off
    /// about 13 times more at 700 nm than at 400 nm, while D65 gives off a
    /// little less. (CIE table: A is 14.708 at 400 nm and 241.675 at
    /// 780 nm.)
    #[test]
    fn tungsten_is_redder_than_daylight() {
        let a = Spectrum::illuminant_a();
        assert!((a.values[4] - 14.708).abs() < 0.01, "{}", a.values[4]);
        assert!((a.values[80] - 241.675).abs() < 0.01, "{}", a.values[80]);
        let d = Spectrum::d65();
        assert!(a.at(700.0) / a.at(400.0) > 13.0);
        assert!(d.at(700.0) / d.at(400.0) < 1.0);
    }

    /// A black body needs a real temperature: zero, negative or NaN
    /// kelvin is refused rather than producing infinities.
    #[test]
    fn blackbody_refuses_nonsense_temperatures() {
        assert!(Spectrum::blackbody(0.0).is_err());
        assert!(Spectrum::blackbody(-5.0).is_err());
        assert!(Spectrum::blackbody(f64::NAN).is_err());
    }
}
