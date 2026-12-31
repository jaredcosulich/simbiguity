//! How much light there is at night: moonlight on the ground and the faint
//! glow of a moonless sky.
//!
//! The full Moon is the second-brightest thing in the sky, but it is still
//! 400 000 times fainter than the Sun: about a fifth of a lux under a full
//! moon high in a clear sky, against 100 000 lux of noon sunshine. The
//! eye copes by switching to the rod cells, which see no colour, which is
//! why moonlight looks silver-grey though it is really slightly redder than
//! sunlight (it is sunlight reflected off grey-brown rock).
//!
//! The steps, from Krisciunas and Schaefer (1991), *A model of the
//! brightness of moonlight*:
//!
//! 1. The Moon's brightness outside the air depends on its phase angle α:
//!    `m = −12.73 + 0.026·|α| + 4·10⁻⁹·α⁴` magnitudes. It dims faster than
//!    the lit fraction alone suggests: at first quarter half the disc is
//!    lit but it gives only about an eleventh of full moon's light, because
//!    shadows fill the craters when the sunlight comes in from the side.
//! 2. Its light loses `k` magnitudes per air mass on the way down (the
//!    extinction coefficient; 0.172 in the V band at a clear site).
//! 3. Magnitude becomes lux with the same scale as the Sun's: 5
//!    magnitudes is a factor of 100.
//!
//! With no moon a clear night is still not black: the upper atmosphere
//! glows faintly (*airglow*), and the stars and the zodiacal light add a
//! little. Together that is about a thousandth of a lux,
//! [`NIGHT_GLOW_LUX`].

use simbiguity_math::float::{ln, pow10, sin_cos};

use crate::atmosphere::{air_mass, SOLAR_ILLUMINANCE};
use crate::error::SkyError;
use crate::moon::{moon_position_jd, MoonPosition};
use crate::stars::color_temperature;
use crate::sun::{solar_position_jd, Place, UtcDateTime};

/// The Sun's apparent visual magnitude at 1 AU.
pub const SUN_MAGNITUDE: f64 = -26.74;

/// How much the Moon's light dims per air mass, magnitudes, in the V band
/// on a clear night (Krisciunas and Schaefer's value for Mauna Kea; lower
/// sites with more haze run 0.2–0.3).
pub const MOON_EXTINCTION: f64 = 0.172;

/// The Earth–Moon distance the magnitude formula is referred to, km.
pub const MOONLIGHT_REFERENCE_DISTANCE_KM: f64 = 384_400.0;

/// The Moon's B−V colour index: redder than the Sun's 0.65, because the
/// lunar surface reflects red a little better than blue.
pub const MOON_B_MINUS_V: f64 = 0.92;

/// Light on level ground from a clear, moonless sky far from towns, lux:
/// airglow, integrated starlight and zodiacal light together. Published
/// values run from about 0.0005 to 0.002 lux; 0.001 is the usual round
/// figure (see Leinert et al., *The 1997 reference of diffuse night sky
/// brightness*, A&AS 127, 1, 1998, for the parts).
pub const NIGHT_GLOW_LUX: f64 = 0.001;

/// The illuminance, lux, that a source of apparent magnitude `magnitude`
/// gives on a surface facing it.
///
/// The zero point is set by the Sun: magnitude −26.74 gives the
/// [`SOLAR_ILLUMINANCE`] used for sunlight, so moonlight and sunlight are
/// on one scale. Each magnitude fainter is 10^0.4 ≈ 2.512 times less light.
pub fn magnitude_to_lux(magnitude: f64) -> f64 {
    SOLAR_ILLUMINANCE * pow10(-0.4 * (magnitude - SUN_MAGNITUDE))
}

/// The Moon's visual magnitude outside the atmosphere at phase angle
/// `phase_angle` degrees and the reference distance (Krisciunas and
/// Schaefer 1991, eq. 9): −12.73 at full moon.
pub fn moon_magnitude(phase_angle: f64) -> f64 {
    let a = phase_angle.abs();
    -12.73 + 0.026 * a + 4e-9 * a * a * a * a
}

/// The Moon's magnitude outside the air at phase angle `phase_angle`
/// degrees and `distance_km` from the Earth: [`moon_magnitude`] plus
/// `5·log₁₀(d / d₀)`, because light falls off as the square of distance
/// and 5 magnitudes is a factor of 100. At perigee the full moon is about
/// 0.25 magnitudes (a quarter) brighter than at apogee.
pub fn magnitude_at_distance(phase_angle: f64, distance_km: f64) -> f64 {
    moon_magnitude(phase_angle)
        + 5.0 * ln(distance_km / MOONLIGHT_REFERENCE_DISTANCE_KM) / core::f64::consts::LN_10
}

/// Refuses moonlight inputs that have no meaning: a non-finite altitude or
/// phase angle, a distance that is not positive, or an extinction outside
/// 0..=2 magnitudes per air mass (2 is thick haze).
fn check_moonlight_inputs(
    altitude: f64,
    phase_angle: f64,
    distance_km: f64,
    extinction: f64,
) -> Result<(), SkyError> {
    if !(altitude.is_finite() && phase_angle.is_finite()) {
        return Err(SkyError::InvalidParameter(
            "altitude and phase angle must be finite",
        ));
    }
    if !(distance_km.is_finite() && distance_km > 0.0) {
        return Err(SkyError::InvalidParameter("distance must be positive"));
    }
    if !(extinction.is_finite() && (0.0..=2.0).contains(&extinction)) {
        return Err(SkyError::InvalidParameter("extinction must be 0..=2"));
    }
    Ok(())
}

/// Moonlight at the ground.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moonlight {
    /// The Moon's magnitude outside the air at its actual distance.
    pub magnitude: f64,
    /// Illuminance on a surface facing the Moon, lux. 0 when it is down.
    pub lux: f64,
    /// Illuminance on level ground, lux: [`Self::lux`] times the sine of
    /// the Moon's altitude.
    pub lux_horizontal: f64,
    /// The [`air_mass`] its light crossed.
    pub air_mass: f64,
    /// Colour temperature, kelvin (about 4900 K, from [`MOON_B_MINUS_V`]).
    pub color_temperature: f64,
}

/// Moonlight from a Moon at apparent altitude `altitude` degrees, phase
/// angle `phase_angle` degrees and `distance_km` from the Earth, through
/// air of extinction `extinction` magnitudes per air mass.
pub fn moonlight(
    altitude: f64,
    phase_angle: f64,
    distance_km: f64,
    extinction: f64,
) -> Result<Moonlight, SkyError> {
    check_moonlight_inputs(altitude, phase_angle, distance_km, extinction)?;
    let magnitude = magnitude_at_distance(phase_angle, distance_km);
    let m = air_mass(altitude);
    let (lux, lux_horizontal) = if altitude > 0.0 {
        let lux = magnitude_to_lux(magnitude + extinction * m);
        let (s, _) = sin_cos(altitude.to_radians());
        (lux, lux * s)
    } else {
        (0.0, 0.0)
    };
    Ok(Moonlight {
        magnitude,
        lux,
        lux_horizontal,
        air_mass: m,
        color_temperature: color_temperature(MOON_B_MINUS_V),
    })
}

/// Everything about the night sky at one place and moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NightSky {
    /// Where the Moon is and how it is lit.
    pub moon: MoonPosition,
    /// Its light on the ground.
    pub moonlight: Moonlight,
    /// The Sun's elevation, degrees: below −18° the sky is fully dark.
    pub sun_elevation: f64,
    /// The moonless clear-sky glow on level ground, lux.
    pub glow_lux: f64,
}

impl NightSky {
    /// All the night light on level ground: moonlight plus glow, lux.
    /// (Twilight is the sun's business; see
    /// [`crate::atmosphere::twilight_fade`].)
    pub fn horizontal_lux(&self) -> f64 {
        self.moonlight.lux_horizontal + self.glow_lux
    }
}

/// The night sky at Julian day `jd` over `place`, with clear air.
pub fn night_sky_jd(jd: f64, place: &Place) -> Result<NightSky, SkyError> {
    let moon = moon_position_jd(jd, place);
    let light = moonlight(
        moon.apparent_altitude,
        moon.phase.phase_angle,
        moon.ecliptic.distance_km,
        MOON_EXTINCTION,
    )?;
    Ok(NightSky {
        moon,
        moonlight: light,
        sun_elevation: solar_position_jd(jd, place).elevation,
        glow_lux: NIGHT_GLOW_LUX,
    })
}

/// The night sky at `when` over `place`, with clear air.
pub fn night_sky(when: &UtcDateTime, place: &Place) -> Result<NightSky, SkyError> {
    night_sky_jd(when.julian_day()?, place)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(got: f64, want: f64, tol: f64) {
        assert!((got - want).abs() <= tol, "got {got}, want {want} ± {tol}");
    }

    fn london() -> Place {
        Place::new(51.5, -0.13).unwrap()
    }

    /// A full moon 60° up in clear air gives about a fifth of a lux on a
    /// surface facing it (Krisciunas and Schaefer's model gives 0.26), and
    /// a little less on level ground: enough to walk by, not to read by.
    #[test]
    fn full_moon_high_in_the_sky_gives_about_a_fifth_of_a_lux() {
        let light = moonlight(60.0, 0.0, MOONLIGHT_REFERENCE_DISTANCE_KM, MOON_EXTINCTION).unwrap();
        close(light.lux, 0.2, 0.1);
        close(light.lux_horizontal, 0.2, 0.1);
        close(
            light.lux_horizontal,
            light.lux * sin_cos(60f64.to_radians()).0,
            1e-12,
        );
        close(light.magnitude, -12.73, 1e-9);
    }

    /// A Moon below the horizon sheds no light at all, however full.
    #[test]
    fn moon_below_horizon_gives_no_moonlight() {
        let light = moonlight(-5.0, 0.0, MOONLIGHT_REFERENCE_DISTANCE_KM, MOON_EXTINCTION).unwrap();
        assert_eq!(light.lux, 0.0);
        assert_eq!(light.lux_horizontal, 0.0);
    }

    /// On 19 December 2025, the night before the new moon, the Moon is
    /// down at 22:00 in London: the only light is the clear sky's own
    /// glow, about a thousandth of a lux.
    #[test]
    fn moonless_clear_night_glow() {
        let when = UtcDateTime::new(2025, 12, 19, 22.0).unwrap();
        let sky = night_sky(&when, &london()).unwrap();
        assert!(sky.moon.altitude < 0.0);
        assert!(sky.sun_elevation < -18.0);
        assert_eq!(sky.moonlight.lux, 0.0);
        close(sky.horizontal_lux(), 0.001, 0.0005);
    }

    /// The magnitude scale is pinned to the Sun: magnitude −26.74 gives the
    /// solar illuminance, and every 5 magnitudes fainter is 100 times less.
    #[test]
    fn magnitude_to_lux_is_pinned_to_the_sun() {
        close(magnitude_to_lux(SUN_MAGNITUDE), SOLAR_ILLUMINANCE, 1e-6);
        let ratio = magnitude_to_lux(SUN_MAGNITUDE) / magnitude_to_lux(SUN_MAGNITUDE + 5.0);
        close(ratio, 100.0, 1e-9);
    }

    /// Krisciunas and Schaefer's formula: −12.73 at full moon; at first
    /// quarter (90°) −12.73 + 2.34 + 0.26244 = −10.12756, about an
    /// eleventh of the light though half the disc is lit; and the same
    /// either side of full.
    #[test]
    fn moon_magnitude_from_the_phase_angle() {
        close(moon_magnitude(0.0), -12.73, 1e-12);
        close(moon_magnitude(90.0), -10.127_56, 1e-9);
        assert_eq!(moon_magnitude(-40.0), moon_magnitude(40.0));
        let ratio = magnitude_to_lux(moon_magnitude(0.0)) / magnitude_to_lux(moon_magnitude(90.0));
        assert!((10.0..=12.0).contains(&ratio), "{ratio}");
    }

    /// At the reference distance the magnitude is unchanged; twice as far
    /// the Moon is four times fainter, 5·log₁₀2 = 1.505 magnitudes; nearer
    /// it is brighter.
    #[test]
    fn magnitude_at_distance_follows_the_inverse_square_law() {
        let d0 = MOONLIGHT_REFERENCE_DISTANCE_KM;
        close(magnitude_at_distance(0.0, d0), -12.73, 1e-12);
        close(
            magnitude_at_distance(0.0, 2.0 * d0),
            -12.73 + 1.505_15,
            1e-5,
        );
        assert!(magnitude_at_distance(0.0, 356_500.0) < magnitude_at_distance(0.0, d0));
    }

    /// Meaningless inputs are refused with a reason rather than producing
    /// a NaN: a NaN altitude, a zero distance, an extinction of 3.
    #[test]
    fn moonlight_refuses_meaningless_inputs() {
        let d0 = MOONLIGHT_REFERENCE_DISTANCE_KM;
        assert!(moonlight(f64::NAN, 0.0, d0, 0.2).is_err());
        assert!(moonlight(30.0, f64::INFINITY, d0, 0.2).is_err());
        assert!(moonlight(30.0, 0.0, 0.0, 0.2).is_err());
        assert!(moonlight(30.0, 0.0, d0, 3.0).is_err());
        assert!(moonlight(30.0, 0.0, d0, -0.1).is_err());
        assert_eq!(check_moonlight_inputs(30.0, 0.0, d0, 0.0), Ok(()));
        assert_eq!(check_moonlight_inputs(30.0, 0.0, d0, 2.0), Ok(()));
    }

    /// Thicker air dims a low Moon more: more extinction, less light.
    #[test]
    fn haze_dims_the_moon() {
        let d0 = MOONLIGHT_REFERENCE_DISTANCE_KM;
        let clear = moonlight(20.0, 0.0, d0, 0.172).unwrap();
        let hazy = moonlight(20.0, 0.0, d0, 0.4).unwrap();
        assert!(hazy.lux < clear.lux);
        assert_eq!(hazy.air_mass, clear.air_mass);
    }

    /// Moonlight is sunlight off grey-brown rock, a little redder: its
    /// colour index 0.92 gives about 4940 K against the Sun's 5778 K.
    #[test]
    fn moonlight_is_warmer_than_sunlight() {
        let light = moonlight(30.0, 0.0, MOONLIGHT_REFERENCE_DISTANCE_KM, 0.172).unwrap();
        close(light.color_temperature, 4943.0, 10.0);
    }

    /// Under the December 2025 full moon at 22:00 London gets about a
    /// fifth of a lux on level ground, and the night's total is the
    /// moonlight plus the glow.
    #[test]
    fn the_full_moon_lights_london() {
        let when = UtcDateTime::new(2025, 12, 4, 22.0).unwrap();
        let sky = night_sky(&when, &london()).unwrap();
        assert!(
            sky.moonlight.lux_horizontal > 0.15,
            "{}",
            sky.moonlight.lux_horizontal
        );
        close(
            sky.horizontal_lux(),
            sky.moonlight.lux_horizontal + NIGHT_GLOW_LUX,
            1e-15,
        );
        for year in [1800, 2200] {
            let edge = UtcDateTime::new(year, 6, 15, 22.0).unwrap();
            let edge_sky = night_sky(&edge, &london()).unwrap();
            assert!(edge_sky.horizontal_lux().is_finite());
            assert!(edge_sky.horizontal_lux() >= NIGHT_GLOW_LUX);
        }
        for bad_year in [1799, 2201] {
            let bad = UtcDateTime {
                year: bad_year,
                month: 1,
                day: 1,
                hours: 0.0,
            };
            assert!(night_sky(&bad, &london()).is_err());
        }
    }

    /// The Julian-day form is the same sky as the calendar form, with the
    /// Sun's elevation taken from the sun's own model and the Moon's light
    /// from its position, phase and distance through clear air.
    #[test]
    fn night_sky_jd_gathers_the_moon_its_light_and_the_sun() {
        let when = UtcDateTime::new(2025, 12, 4, 22.0).unwrap();
        let jd = when.julian_day().unwrap();
        let sky = night_sky_jd(jd, &london()).unwrap();
        assert_eq!(sky, night_sky(&when, &london()).unwrap());
        assert_eq!(
            sky.sun_elevation,
            solar_position_jd(jd, &london()).elevation
        );
        assert_eq!(sky.moon, moon_position_jd(jd, &london()));
        let expected = moonlight(
            sky.moon.apparent_altitude,
            sky.moon.phase.phase_angle,
            sky.moon.ecliptic.distance_km,
            MOON_EXTINCTION,
        )
        .unwrap();
        assert_eq!(sky.moonlight, expected);
        assert_eq!(sky.glow_lux, NIGHT_GLOW_LUX);
    }
}
