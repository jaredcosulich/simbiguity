//! Sunlight through the atmosphere: how much gets through, and what colour
//! it is when it reaches the ground.
//!
//! Above the air the sun gives about 128 000 lux. On the way down two
//! things take light out of the direct beam:
//!
//! - **Air molecules** scatter short wavelengths far more than long ones
//!   (Rayleigh scattering, optical depth ∝ λ⁻⁴): blue is scattered about
//!   five times as much as red. That scattered blue is the sky.
//! - **Aerosols** (dust, haze, water droplets) scatter more evenly
//!   (Ångström's law, ∝ λ⁻¹·³). The haze dial, *turbidity*, says how much
//!   there is: 2 is a very clear mountain day, 3 a clear day, 6 a hazy one.
//!
//! What gets through falls off exponentially with the path length (the
//! Beer–Lambert law): `T = exp(−τ · m)`, where `τ` is the optical depth
//! straight up and `m` the [`air_mass`], how many times longer the slant
//! path is. A low sun's path is long, so most of the blue is gone: sunsets
//! are red.

use simbiguity_math::float::{exp, ln, sin_cos};

use crate::error::{in_range, SkyError};

/// Illuminance from the sun above the atmosphere on a surface facing it,
/// lux (the photometric solar constant, about 128 klx at the mean
/// Earth–Sun distance).
pub const SOLAR_ILLUMINANCE: f64 = 128_000.0;

/// The wavelengths, micrometres, that stand in for the red, green and
/// blue channels.
pub const WAVELENGTHS: [f64; 3] = [0.680, 0.550, 0.440];

/// The lowest and highest turbidity accepted. Below 1.7 there would be
/// less than no haze; above 10 the clear-sky formulas (and the Preetham
/// sky fit) no longer describe the sky.
pub const TURBIDITY_RANGE: (f64, f64) = (1.7, 10.0);

/// `x` raised to `p`, for `x > 0`.
pub(crate) fn powf(x: f64, p: f64) -> f64 {
    exp(p * ln(x))
}

/// How many atmospheres of air the sun's light crosses at `elevation`
/// degrees, relative to straight up (Kasten and Young, 1989).
///
/// For a flat sky this would be `1 / sin(elevation)`, which blows up at the
/// horizon. The Earth's air is a curved shell, so the real path stays
/// finite: about 38 atmospheres at the horizon. Kasten and Young's fit
/// `m = 1 / (sin h + 0.50572 · (h + 6.07995)^−1.6364)` follows the real
/// path to within half a percent all the way down. Elevations below 0 are
/// treated as 0 and above 90 as 90.
pub fn air_mass(elevation: f64) -> f64 {
    let h = if elevation.is_nan() {
        0.0
    } else {
        elevation.clamp(0.0, 90.0)
    };
    let (s, _) = sin_cos(h.to_radians());
    1.0 / (s + 0.50572 * powf(h + 6.07995, -1.6364))
}

/// Rayleigh (air molecule) optical depth straight up at sea level for
/// light of wavelength `micrometres` (Leckner, 1978).
pub fn rayleigh_depth(micrometres: f64) -> f64 {
    0.008735 * powf(micrometres, -4.08)
}

/// Aerosol optical depth straight up for light of wavelength
/// `micrometres` at haze `turbidity`, from Ångström's law `β · λ^−α` with
/// `α = 1.3` and `β = 0.04608 · T − 0.04586` (the turbidity relation from
/// Preetham, Shirley and Smits, 1999).
pub fn aerosol_depth(micrometres: f64, turbidity: f64) -> f64 {
    let beta = (0.04608 * turbidity - 0.04586).max(0.0);
    beta * powf(micrometres, -1.3)
}

/// The direct sunlight reaching the ground.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sunlight {
    /// Illuminance on a surface facing the sun, lux. 0 when the sun is
    /// below the horizon.
    pub lux: f64,
    /// Linear RGB colour scaled to unit luminance, so `lux · color` is the
    /// light in each channel. Goes from near white overhead to orange and
    /// red near the horizon.
    pub color: [f64; 3],
    /// Fraction of each channel's light that gets through, `0..=1`.
    pub transmittance: [f64; 3],
    /// The [`air_mass`] the light crossed.
    pub air_mass: f64,
}

/// Luminance (brightness to the eye) of a linear RGB colour, with the
/// Rec. 709 / sRGB weights.
pub fn luminance(rgb: [f64; 3]) -> f64 {
    0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
}

/// Direct sunlight at the ground for a sun at `elevation` degrees through
/// air of haze `turbidity` (see [`TURBIDITY_RANGE`]).
///
/// Each channel keeps `exp(−m · (τ_air + τ_haze))` of its light; the
/// illuminance is the luminance of what is left times
/// [`SOLAR_ILLUMINANCE`]. Ozone absorption and the yearly change in the
/// Earth–Sun distance (±3%) are left out.
pub fn sunlight(elevation: f64, turbidity: f64) -> Result<Sunlight, SkyError> {
    let turbidity = in_range(
        turbidity,
        TURBIDITY_RANGE.0,
        TURBIDITY_RANGE.1,
        SkyError::InvalidParameter("turbidity must be 1.7..=10"),
    )?;
    if !elevation.is_finite() {
        return Err(SkyError::InvalidParameter("elevation must be finite"));
    }
    let m = air_mass(elevation);
    let mut t = [0.0; 3];
    for (c, &lambda) in WAVELENGTHS.iter().enumerate() {
        t[c] = exp(-m * (rayleigh_depth(lambda) + aerosol_depth(lambda, turbidity)));
    }
    let y = luminance(t);
    let color = if y > 0.0 {
        [t[0] / y, t[1] / y, t[2] / y]
    } else {
        [1.0, 1.0, 1.0]
    };
    let lux = if elevation > 0.0 {
        SOLAR_ILLUMINANCE * y
    } else {
        0.0
    };
    Ok(Sunlight {
        lux,
        color,
        transmittance: t,
        air_mass: m,
    })
}

/// How many degrees the sun must sink for twilight to dim tenfold.
///
/// Light on the ground falls from about 400 lx at sunset to about 3 lx at
/// the end of civil twilight (sun 6° down): about 133 times over 6°, so
/// tenfold every 6 / log₁₀ 133 ≈ 2.8°.
pub const TWILIGHT_DEGREES_PER_DECADE: f64 = 2.8;

/// How much of the sky's sunset light is left while the sun is at
/// `elevation` degrees, `0..=1`: 1 with the sun up, then a tenfold drop for
/// every [`TWILIGHT_DEGREES_PER_DECADE`] it sinks, and 0 past −18°, the end
/// of astronomical twilight (true night).
///
/// The sky models here describe a sun above the horizon. After sunset the
/// sky still glows from light scattered high in the atmosphere; this fade,
/// fitted to how fast twilight darkens, stands in for that. It is for
/// display, not a model of twilight's colours.
pub fn twilight_fade(elevation: f64) -> f64 {
    if elevation.is_nan() || elevation < -18.0 {
        0.0
    } else if elevation >= 0.0 {
        1.0
    } else {
        exp(elevation / TWILIGHT_DEGREES_PER_DECADE * core::f64::consts::LN_10)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Straight up, sunlight crosses exactly one atmosphere: Kasten–Young
    /// gives 1 / (1 + 0.50572 · 96.08^−1.6364) = 0.9997.
    #[test]
    fn air_mass_at_zenith_is_one() {
        assert!((air_mass(90.0) - 1.0).abs() < 1e-3, "{}", air_mass(90.0));
    }

    /// At 30° up the flat-sky answer 1 / sin 30° = 2 is already good:
    /// Kasten–Young gives 1.994. At the horizon the flat answer would be
    /// infinite, but the curved shell of air gives about 38.
    #[test]
    fn air_mass_grows_toward_the_horizon_but_stays_finite() {
        assert!((air_mass(30.0) - 1.994).abs() < 0.002, "{}", air_mass(30.0));
        assert!((air_mass(0.0) - 37.92).abs() < 0.1, "{}", air_mass(0.0));
        assert_eq!(air_mass(-5.0), air_mass(0.0));
        assert_eq!(air_mass(f64::NAN), air_mass(0.0));
    }

    /// Rayleigh scattering goes as wavelength^−4: blue light (440 nm) has
    /// (680/440)^4.08 ≈ 5.9 times the optical depth of red (680 nm), which
    /// is why the sky is blue.
    #[test]
    fn air_scatters_blue_about_six_times_more_than_red() {
        let ratio = rayleigh_depth(0.440) / rayleigh_depth(0.680);
        assert!((ratio - 5.9).abs() < 0.1, "{ratio}");
        assert!(aerosol_depth(0.55, 6.0) > aerosol_depth(0.55, 2.0));
    }

    /// As the sun drops its light crosses more air, so less gets through
    /// and blue is lost faster than red: illuminance falls and the
    /// red-to-blue ratio of the light rises. That is a red sunset.
    #[test]
    fn low_sun_is_dimmer_and_redder() {
        let mut last = sunlight(90.0, 3.0).unwrap();
        for el in [60.0, 30.0, 10.0, 3.0] {
            let s = sunlight(el, 3.0).unwrap();
            assert!(s.lux < last.lux, "dimmer at {el}");
            let red_blue = s.color[0] / s.color[2];
            assert!(red_blue > last.color[0] / last.color[2], "redder at {el}");
            last = s;
        }
        // Overhead on a clear day: roughly 100 klx (published figures are
        // 90–110 klx for direct sun).
        let noon = sunlight(90.0, 3.0).unwrap();
        assert!((80_000.0..115_000.0).contains(&noon.lux), "{}", noon.lux);
        assert!((luminance(noon.color) - 1.0).abs() < 1e-12);
    }

    /// More haze takes more light out of the beam, so the same sun is
    /// dimmer on a hazy day than a clear one.
    #[test]
    fn haze_dims_the_sun() {
        let clear = sunlight(40.0, 2.0).unwrap();
        let hazy = sunlight(40.0, 6.0).unwrap();
        assert!(hazy.lux < clear.lux);
    }

    /// A sun below the horizon sends no direct light, and haze outside
    /// 1.7..=10 or a non-finite elevation is refused.
    #[test]
    fn set_sun_gives_no_beam_and_bad_inputs_are_refused() {
        assert_eq!(sunlight(-2.0, 3.0).unwrap().lux, 0.0);
        assert!(matches!(
            sunlight(30.0, 1.0),
            Err(SkyError::InvalidParameter(_))
        ));
        assert!(sunlight(30.0, 11.0).is_err());
        assert!(sunlight(f64::INFINITY, 3.0).is_err());
    }

    /// Twilight fades tenfold for every 2.8° the sun sinks: all of it with
    /// the sun up, a tenth at −2.8°, a hundredth at −5.6°, and none past
    /// −18°, astronomical night.
    #[test]
    fn twilight_fades_tenfold_every_2_8_degrees() {
        assert_eq!(twilight_fade(5.0), 1.0);
        assert!((twilight_fade(-2.8) - 0.1).abs() < 1e-12);
        assert!((twilight_fade(-5.6) - 0.01).abs() < 1e-12);
        assert_eq!(twilight_fade(-18.5), 0.0);
        assert_eq!(twilight_fade(f64::NAN), 0.0);
    }
}
