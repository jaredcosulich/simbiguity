//! Eight bands: a spectrum cheap enough to render with.
//!
//! An 81-sample spectrum per light and per surface is too much to shade
//! every pixel with 60 times a second, but plain red-green-blue cannot
//! show metamerism at all: an RGB "colour" has already been squeezed
//! through the eye, so the information that makes two greens part in
//! daylight is gone.
//!
//! The compromise is **8 bands** ([`Bands`]): the visible range cut into
//! eight slices, each holding the *average* of the spectrum across it.
//! Shading multiplies light by surface band by band, exactly as the full
//! spectrum does wavelength by wavelength, and a fixed 8 × 3 table
//! ([`band_xyz_weights`]) turns the eight products into XYZ.
//!
//! The band edges ([`BAND_EDGES_NM`]) are narrow where the eye tells
//! colours apart best (480–640 nm) and wide at the dim ends. They were
//! chosen by searching for the edges that keep every pigment in
//! [`crate::pigments`] closest to its full-spectrum colour under
//! illuminants A and D65: the worst is ΔE₀₀ ≈ 1.5 (this module's tests
//! hold it under 2). Under much redder light (a 1900 K candle) the error
//! grows to about 3.

use crate::cie::{colour_matching, Xyz};
use crate::error::ColourError;
use crate::spectrum::{Spectrum, SAMPLES};

/// How many bands.
pub const BANDS: usize = 8;

/// Where each band starts and ends, nanometres: band `b` covers
/// `BAND_EDGES_NM[b] ≤ λ < BAND_EDGES_NM[b + 1]` (the last includes 780).
pub const BAND_EDGES_NM: [f64; BANDS + 1] = [
    380.0, 410.0, 480.0, 525.0, 570.0, 600.0, 640.0, 700.0, 780.0,
];

/// Which band sample `i` (wavelength [`Spectrum::wavelength`]`(i)`) falls in.
pub fn band_of_sample(i: usize) -> usize {
    let nm = Spectrum::wavelength(i);
    (0..BANDS)
        .rev()
        .find(|&b| nm >= BAND_EDGES_NM[b])
        .unwrap_or(0)
}

/// A spectrum reduced to the average in each of the 8 bands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bands(pub [f64; BANDS]);

impl Bands {
    /// The average of `spectrum` across each band.
    pub fn from_spectrum(spectrum: &Spectrum) -> Bands {
        let mut sum = [0.0; BANDS];
        let mut count = [0usize; BANDS];
        for (i, v) in spectrum.values.iter().enumerate() {
            let b = band_of_sample(i);
            sum[b] += v;
            count[b] += 1;
        }
        let mut out = [0.0; BANDS];
        for b in 0..BANDS {
            out[b] = if count[b] > 0 {
                sum[b] / count[b] as f64
            } else {
                0.0
            };
        }
        Bands(out)
    }

    /// Band by band, `self × other`: a lit surface.
    pub fn product(&self, other: &Bands) -> Bands {
        let mut out = self.0;
        for (a, b) in out.iter_mut().zip(other.0) {
            *a *= b;
        }
        Bands(out)
    }

    /// The tristimulus values of this banded light ([`band_xyz_weights`]).
    pub fn xyz(&self) -> Xyz {
        let mut xyz = [0.0; 3];
        for (v, row) in self.0.iter().zip(band_xyz_weights()) {
            for (sum, w) in xyz.iter_mut().zip(row) {
                *sum += v * w;
            }
        }
        Xyz::new(xyz[0], xyz[1], xyz[2])
    }

    /// The colour of a surface with banded reflectance `self` under the
    /// banded light `light`, scaled so a perfect white has `Y = 1`: the
    /// banded twin of [`crate::cie::surface_xyz`].
    pub fn surface_xyz(&self, light: &Bands) -> Result<Xyz, ColourError> {
        let white = light.xyz().y;
        if !(white > 0.0 && white.is_finite()) {
            return Err(ColourError::NoLight);
        }
        let c = light.product(self).xyz();
        Ok(Xyz::new(c.x / white, c.y / white, c.z / white))
    }
}

/// The 8 × 3 table that turns banded light into XYZ: row `b` is the sum
/// of the CIE 1931 colour-matching functions over the 5 nm samples in
/// band `b` ([`summed_band_weights`] recomputes it; a test checks they
/// agree). Multiplying a band's average by its row gives that band's share
/// of X, Y and Z. Written out, rather than summed at run time, so the
/// renderer can shade in bands without carrying the full 81-row table.
pub const BAND_XYZ: [[f64; 3]; BANDS] = [
    [0.052997, 0.001476, 0.251310011],   // 380–410 nm
    [3.31329, 0.51941, 17.8446201],      // 410–480 nm
    [0.30927001, 3.32644, 3.08008009],   // 480–525 nm
    [3.3693499, 8.4729002, 0.184100007], // 525–570 nm
    [5.5825, 5.0056, 0.009050001],       // 570–600 nm
    [6.8389499, 3.326, 0.00235],         // 600–640 nm
    [1.86621, 0.705433, 3e-05],          // 640–700 nm
    [0.038958399, 0.01406859, 0.0],      // 700–780 nm
];

/// [`BAND_XYZ`]: the weights that turn banded light into XYZ.
pub fn band_xyz_weights() -> [[f64; 3]; BANDS] {
    BAND_XYZ
}

/// The band weights summed afresh from the colour-matching table: what
/// [`BAND_XYZ`] was written out from.
pub fn summed_band_weights() -> [[f64; 3]; BANDS] {
    let mut w = [[0.0; 3]; BANDS];
    for i in 0..SAMPLES {
        let b = band_of_sample(i);
        let bar = colour_matching(i);
        for k in 0..3 {
            w[b][k] += bar[k];
        }
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cie::light_xyz;
    use crate::difference::{delta_e_2000, lab_under, Lab};
    use crate::pigments::PIGMENTS;

    /// Every 5 nm sample belongs to exactly one band, in order, and the
    /// bands cover 380–780 nm with none empty.
    #[test]
    fn every_sample_has_one_band() {
        assert_eq!(band_of_sample(0), 0);
        assert_eq!(band_of_sample(SAMPLES - 1), BANDS - 1);
        let mut last = 0;
        let mut seen = [false; BANDS];
        for i in 0..SAMPLES {
            let b = band_of_sample(i);
            assert!(b >= last);
            last = b;
            seen[b] = true;
        }
        assert!(seen.iter().all(|s| *s));
    }

    /// A flat spectrum stays flat, and the weights reproduce the full
    /// spectrum's XYZ for any light that is flat within each band: for
    /// equal-energy light, banded and full XYZ agree to 1e-9.
    #[test]
    fn flat_light_is_exact() {
        let e = Spectrum::constant(1.0);
        assert_eq!(Bands::from_spectrum(&e), Bands([1.0; BANDS]));
        let full = light_xyz(&e);
        let banded = Bands::from_spectrum(&e).xyz();
        for (a, b) in full.to_array().iter().zip(banded.to_array()) {
            assert!((a - b).abs() < 1e-9);
        }
    }

    /// The renderer's 8 bands track the full 5 nm calculation: for every
    /// historical pigment, under a tungsten bulb (A) and daylight (D65),
    /// the banded colour is within ΔE₀₀ 2.0 of the full-spectrum colour.
    #[test]
    fn eight_bands_track_full_spectrum() {
        let mut worst: f64 = 0.0;
        for light in [Spectrum::illuminant_a(), Spectrum::d65()] {
            let lb = Bands::from_spectrum(&light);
            // Each eye adapts to its own white: the banded eye to the
            // banded light's white.
            let white = Bands([1.0; BANDS]).surface_xyz(&lb).unwrap();
            for p in &PIGMENTS {
                let full = lab_under(&p.reflectance, &light).unwrap();
                let xyz = Bands::from_spectrum(&p.reflectance)
                    .surface_xyz(&lb)
                    .unwrap();
                let banded = Lab::from_xyz(xyz, white);
                worst = worst.max(delta_e_2000(full, banded));
            }
        }
        assert!(worst <= 2.0, "worst ΔE00 = {worst}");
    }

    /// The written-out band table is exactly the colour-matching functions
    /// summed over each band (to 1e-8, the rounding of the written digits),
    /// and `band_xyz_weights` hands out that same table.
    #[test]
    fn band_table_is_the_summed_colour_matching_functions() {
        let summed = summed_band_weights();
        let weights = band_xyz_weights();
        for b in 0..BANDS {
            for k in 0..3 {
                assert!((BAND_XYZ[b][k] - summed[b][k]).abs() < 1e-8, "band {b}");
                assert_eq!(weights[b][k], BAND_XYZ[b][k]);
            }
        }
    }

    /// A banded surface under a light with no light at all has no colour.
    #[test]
    fn no_light_no_colour() {
        let dark = Bands([0.0; BANDS]);
        assert_eq!(
            Bands([0.5; BANDS]).surface_xyz(&dark),
            Err(ColourError::NoLight)
        );
    }
}
