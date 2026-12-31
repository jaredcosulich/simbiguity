//! Where the Moon is, and how much of it is lit, for any date, time and
//! place.
//!
//! The Moon's orbit is a hard problem: the Sun pulls on it almost as much
//! as the Earth does, so its ellipse is constantly twisted and stretched.
//! Ernest Brown's lunar theory (1919) wrote the result as a long sum of
//! sine waves in four angles that each grow steadily with time:
//!
//! - **D**, the Moon's *elongation*: how far ahead of the Sun it is. One
//!   turn is one lunar month, new moon to new moon (29.53 days).
//! - **M**, the Sun's *mean anomaly*: where the Earth is in its orbit.
//! - **M′**, the Moon's mean anomaly: where the Moon is in its ellipse.
//! - **F**, the Moon's *argument of latitude*: how far it is from the point
//!   where its tilted orbit crosses the ecliptic.
//!
//! [`moon_ecliptic`] adds up the 60 largest terms for longitude and
//! distance and 60 for latitude, Jean Meeus's truncation in *Astronomical
//! Algorithms* (2nd ed., 1998), chapter 47. It is good to about 10″ in
//! longitude: the Moon is 1800″ wide.
//!
//! How much of the Moon we see lit depends only on the angle Sun–Moon–
//! Earth, the *phase angle* i (Meeus chapter 48): `k = (1 + cos i) / 2`.
//! At full moon i = 0 and k = 1; at new moon i = 180° and k = 0.
//!
//! The Moon is close enough (about 60 Earth radii) that where you stand on
//! the Earth matters: seen from the surface rather than the Earth's centre
//! it sits up to a degree lower in the sky. That is *parallax*, and
//! [`moon_position_jd`] corrects for it.

use alloc::vec::Vec;

use simbiguity_math::float::{asin, atan, atan2, sin_cos, tan};
use simbiguity_math::Vec3;

use crate::coords::{
    apparent_sidereal_time, ecliptic_to_equatorial, hour_angle, julian_centuries, mean_obliquity,
    nutation, toward, wrap_180, Equatorial,
};
use crate::error::SkyError;
use crate::sun::{
    horizon_coordinates, refraction, sin_cos_deg, sun_orbit, wrap_360, Place, UtcDateTime,
};

/// The Earth's equatorial radius, km (the value Meeus's parallax formula
/// uses).
pub const EARTH_RADIUS_KM: f64 = 6378.14;

/// One astronomical unit, km: the mean Earth–Sun distance.
pub const AU_KM: f64 = 149_597_870.7;

/// The Moon's mean distance from the Earth's centre, km.
pub const MOON_MEAN_DISTANCE_KM: f64 = 385_000.56;

/// The Moon's radius as a fraction of the Earth's equatorial radius, so
/// that its apparent radius is `asin(MOON_RADIUS_RATIO · sin π)` for
/// horizontal parallax π.
pub const MOON_RADIUS_RATIO: f64 = 0.272_481;

/// One term of the Moon's longitude and distance series (Meeus table
/// 47.A): multiples of D, M, M′ and F, then the sine coefficient for
/// longitude (millionths of a degree) and the cosine coefficient for
/// distance (metres).
type LrTerm = (i8, i8, i8, i8, i32, i32);

/// One term of the latitude series (Meeus table 47.B): multiples of D, M,
/// M′ and F, then the sine coefficient (millionths of a degree).
type BTerm = (i8, i8, i8, i8, i32);

#[rustfmt::skip]
const TERMS_LR: [LrTerm; 60] = [
    (0, 0, 1, 0, 6_288_774, -20_905_355), (2, 0, -1, 0, 1_274_027, -3_699_111),
    (2, 0, 0, 0, 658_314, -2_955_968), (0, 0, 2, 0, 213_618, -569_925),
    (0, 1, 0, 0, -185_116, 48_888), (0, 0, 0, 2, -114_332, -3_149),
    (2, 0, -2, 0, 58_793, 246_158), (2, -1, -1, 0, 57_066, -152_138),
    (2, 0, 1, 0, 53_322, -170_733), (2, -1, 0, 0, 45_758, -204_586),
    (0, 1, -1, 0, -40_923, -129_620), (1, 0, 0, 0, -34_720, 108_743),
    (0, 1, 1, 0, -30_383, 104_755), (2, 0, 0, -2, 15_327, 10_321),
    (0, 0, 1, 2, -12_528, 0), (0, 0, 1, -2, 10_980, 79_661),
    (4, 0, -1, 0, 10_675, -34_782), (0, 0, 3, 0, 10_034, -23_210),
    (4, 0, -2, 0, 8_548, -21_636), (2, 1, -1, 0, -7_888, 24_208),
    (2, 1, 0, 0, -6_766, 30_824), (1, 0, -1, 0, -5_163, -8_379),
    (1, 1, 0, 0, 4_987, -16_675), (2, -1, 1, 0, 4_036, -12_831),
    (2, 0, 2, 0, 3_994, -10_445), (4, 0, 0, 0, 3_861, -11_650),
    (2, 0, -3, 0, 3_665, 14_403), (0, 1, -2, 0, -2_689, -7_003),
    (2, 0, -1, 2, -2_602, 0), (2, -1, -2, 0, 2_390, 10_056),
    (1, 0, 1, 0, -2_348, 6_322), (2, -2, 0, 0, 2_236, -9_884),
    (0, 1, 2, 0, -2_120, 5_751), (0, 2, 0, 0, -2_069, 0),
    (2, -2, -1, 0, 2_048, -4_950), (2, 0, 1, -2, -1_773, 4_130),
    (2, 0, 0, 2, -1_595, 0), (4, -1, -1, 0, 1_215, -3_958),
    (0, 0, 2, 2, -1_110, 0), (3, 0, -1, 0, -892, 3_258),
    (2, 1, 1, 0, -810, 2_616), (4, -1, -2, 0, 759, -1_897),
    (0, 2, -1, 0, -713, -2_117), (2, 2, -1, 0, -700, 2_354),
    (2, 1, -2, 0, 691, 0), (2, -1, 0, -2, 596, 0),
    (4, 0, 1, 0, 549, -1_423), (0, 0, 4, 0, 537, -1_117),
    (4, -1, 0, 0, 520, -1_571), (1, 0, -2, 0, -487, -1_739),
    (2, 1, 0, -2, -399, 0), (0, 0, 2, -2, -381, -4_421),
    (1, 1, 1, 0, 351, 0), (3, 0, -2, 0, -340, 0),
    (4, 0, -3, 0, 330, 0), (2, -1, 2, 0, 327, 0),
    (0, 2, 1, 0, -323, 1_165), (1, 1, -1, 0, 299, 0),
    (2, 0, 3, 0, 294, 0), (2, 0, -1, -2, 0, 8_752),
];

#[rustfmt::skip]
const TERMS_B: [BTerm; 60] = [
    (0, 0, 0, 1, 5_128_122), (0, 0, 1, 1, 280_602), (0, 0, 1, -1, 277_693),
    (2, 0, 0, -1, 173_237), (2, 0, -1, 1, 55_413), (2, 0, -1, -1, 46_271),
    (2, 0, 0, 1, 32_573), (0, 0, 2, 1, 17_198), (2, 0, 1, -1, 9_266),
    (0, 0, 2, -1, 8_822), (2, -1, 0, -1, 8_216), (2, 0, -2, -1, 4_324),
    (2, 0, 1, 1, 4_200), (2, 1, 0, -1, -3_359), (2, -1, -1, 1, 2_463),
    (2, -1, 0, 1, 2_211), (2, -1, -1, -1, 2_065), (0, 1, -1, -1, -1_870),
    (4, 0, -1, -1, 1_828), (0, 1, 0, 1, -1_794), (0, 0, 0, 3, -1_749),
    (0, 1, -1, 1, -1_565), (1, 0, 0, 1, -1_491), (0, 1, 1, 1, -1_475),
    (0, 1, 1, -1, -1_410), (0, 1, 0, -1, -1_344), (1, 0, 0, -1, -1_335),
    (0, 0, 3, 1, 1_107), (4, 0, 0, -1, 1_021), (4, 0, -1, 1, 833),
    (0, 0, 1, -3, 777), (4, 0, -2, 1, 671), (2, 0, 0, -3, 607),
    (2, 0, 2, -1, 596), (2, -1, 1, -1, 491), (2, 0, -2, 1, -451),
    (0, 0, 3, -1, 439), (2, 0, 2, 1, 422), (2, 0, -3, -1, 421),
    (2, 1, -1, 1, -366), (2, 1, 0, 1, -351), (4, 0, 0, 1, 331),
    (2, -1, 1, 1, 315), (2, -2, 0, -1, 302), (0, 0, 1, 3, -283),
    (2, 1, 1, -1, -229), (1, 1, 0, -1, 223), (1, 1, 0, 1, 223),
    (0, 1, -2, -1, -220), (2, 1, -1, -1, -220), (1, 0, 1, 1, -185),
    (2, -1, -2, -1, 181), (0, 1, 2, 1, -177), (4, 0, -2, -1, 176),
    (4, -1, -1, -1, 166), (1, 0, 1, -1, -164), (4, 0, 1, -1, 132),
    (1, 0, -1, -1, -119), (4, -1, 0, -1, 115), (2, -2, 0, 1, 107),
];

/// `c0 + c1·t + c2·t² + …`, evaluated inside out (Horner's rule) so it
/// takes one multiply and one add per coefficient.
fn poly(t: f64, c: &[f64]) -> f64 {
    c.iter().rev().fold(0.0, |acc, &k| acc * t + k)
}

/// The Moon's geocentric position in ecliptic coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MoonEcliptic {
    /// Ecliptic longitude λ, degrees `0..360`, referred to the mean
    /// equinox of date (no nutation).
    pub longitude: f64,
    /// Ecliptic latitude β, degrees: within about ±5.3° of the ecliptic.
    pub latitude: f64,
    /// Distance between the centres of the Earth and Moon, km: about
    /// 356 500 at perigee to 406 700 at apogee.
    pub distance_km: f64,
}

/// Where the Moon is at Julian Ephemeris Day `jde`, seen from the Earth's
/// centre (Meeus chapter 47).
///
/// Terms involving M (the Earth's orbit) are scaled by `E`, or `E²` for
/// 2M, because the Earth's orbit is slowly getting rounder. Three extra
/// terms, A₁ (Venus), A₂ (Jupiter) and A₃, carry the planets' small pull
/// and the Earth's flattening.
pub fn moon_ecliptic(jde: f64) -> MoonEcliptic {
    let t = julian_centuries(jde);
    let args = lunar_arguments(t);
    let LunarArguments { lp, mp, f, .. } = args;
    let a1 = 119.75 + 131.849 * t;
    let a2 = 53.09 + 479_264.29 * t;
    let a3 = 313.45 + 481_266.484 * t;
    let e = poly(t, &[1.0, -0.002_516, -0.000_007_4]);
    let sin = |deg: f64| sin_cos_deg(deg).0;
    let mut sum_l = 3958.0 * sin(a1) + 1962.0 * sin(lp - f) + 318.0 * sin(a2);
    let mut sum_r = 0.0;
    for &(cd, cm, cmp, cf, l, r) in TERMS_LR.iter() {
        let (s, c) = sin_cos_deg(args.term(cd, cm, cmp, cf));
        let k = eccentricity_factor(e, cm);
        sum_l += f64::from(l) * s * k;
        sum_r += f64::from(r) * c * k;
    }
    let mut sum_b = -2235.0 * sin(lp)
        + 382.0 * sin(a3)
        + 175.0 * sin(a1 - f)
        + 175.0 * sin(a1 + f)
        + 127.0 * sin(lp - mp)
        - 115.0 * sin(lp + mp);
    for &(cd, cm, cmp, cf, b) in TERMS_B.iter() {
        sum_b += f64::from(b) * sin(args.term(cd, cm, cmp, cf)) * eccentricity_factor(e, cm);
    }
    MoonEcliptic {
        longitude: wrap_360(lp + sum_l * 1e-6),
        latitude: sum_b * 1e-6,
        distance_km: MOON_MEAN_DISTANCE_KM + sum_r * 1e-3,
    }
}

/// The five steadily-growing angles of the lunar theory, degrees (not
/// folded), `t` Julian centuries after J2000 (Meeus 47.1–47.5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LunarArguments {
    /// L′, the Moon's mean longitude.
    pub lp: f64,
    /// D, the mean elongation: how far the Moon is ahead of the Sun.
    pub d: f64,
    /// M, the Sun's mean anomaly.
    pub m: f64,
    /// M′, the Moon's mean anomaly.
    pub mp: f64,
    /// F, the Moon's argument of latitude.
    pub f: f64,
}

impl LunarArguments {
    /// The argument `cd·D + cm·M + cmp·M′ + cf·F` of one periodic term.
    pub fn term(&self, cd: i8, cm: i8, cmp: i8, cf: i8) -> f64 {
        f64::from(cd) * self.d
            + f64::from(cm) * self.m
            + f64::from(cmp) * self.mp
            + f64::from(cf) * self.f
    }
}

/// The Earth's orbit is slowly getting rounder, so a term containing the
/// Sun's anomaly M once is scaled by `e`, and one containing 2M by `e²`
/// (Meeus 47.6). `multiple` is the term's multiple of M.
fn eccentricity_factor(e: f64, multiple: i8) -> f64 {
    match multiple.unsigned_abs() {
        0 => 1.0,
        1 => e,
        _ => e * e,
    }
}

/// The [`LunarArguments`] `t` Julian centuries after J2000.
pub fn lunar_arguments(t: f64) -> LunarArguments {
    let lp = poly(
        t,
        &[
            218.316_447_7,
            481_267.881_234_21,
            -0.001_578_6,
            1.0 / 538_841.0,
            -1.0 / 65_194_000.0,
        ],
    );
    let d = poly(
        t,
        &[
            297.850_192_1,
            445_267.111_403_4,
            -0.001_881_9,
            1.0 / 545_868.0,
            -1.0 / 113_065_000.0,
        ],
    );
    let m = poly(
        t,
        &[
            357.529_109_2,
            35_999.050_290_9,
            -0.000_153_5,
            1.0 / 24_490_000.0,
        ],
    );
    let mp = poly(
        t,
        &[
            134.963_396_4,
            477_198.867_505_5,
            0.008_741_4,
            1.0 / 69_699.0,
            -1.0 / 14_712_000.0,
        ],
    );
    let f = poly(
        t,
        &[
            93.272_095,
            483_202.017_523_3,
            -0.003_653_9,
            -1.0 / 3_526_000.0,
            1.0 / 863_310_000.0,
        ],
    );
    LunarArguments { lp, d, m, mp, f }
}

/// The Sun's apparent ecliptic longitude (degrees) and distance (km) at
/// Julian day `jd`, to about 0.01° (Meeus chapter 25, low accuracy). The
/// Moon's phase needs both.
pub fn sun_ecliptic(jd: f64) -> (f64, f64) {
    let orbit = sun_orbit(julian_centuries(jd));
    (
        wrap_360(orbit.apparent_longitude()),
        orbit.distance_au() * AU_KM,
    )
}

/// The eight names for the Moon's phase, by how far it is ahead of the Sun.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhaseName {
    /// In line with the Sun: dark, and up only in daytime.
    New,
    /// A thin lit edge, seen in the west after sunset.
    WaxingCrescent,
    /// 90° ahead of the Sun: the right half lit (from the north).
    FirstQuarter,
    /// More than half lit and growing.
    WaxingGibbous,
    /// Opposite the Sun: fully lit, rising at sunset.
    Full,
    /// More than half lit and shrinking.
    WaningGibbous,
    /// 90° behind the Sun: the left half lit, high at dawn.
    LastQuarter,
    /// A thin edge in the east before sunrise.
    WaningCrescent,
}

/// How the Moon is lit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MoonPhase {
    /// Fraction of the disc that is lit, `0..=1`.
    pub illuminated_fraction: f64,
    /// The angle Sun–Moon–Earth, degrees: 0 at full moon, 180 at new.
    pub phase_angle: f64,
    /// How far east of the Sun the Moon is along the ecliptic, degrees
    /// `0..360`: 0 new, 90 first quarter, 180 full, 270 last quarter.
    pub elongation_east: f64,
    /// Position angle of the bright limb's midpoint, degrees, measured
    /// from celestial north through east (Meeus 48.5). It points at the
    /// Sun, so a renderer can draw the crescent the right way round.
    pub bright_limb_angle: f64,
}

impl MoonPhase {
    /// Is the lit part growing (new moon to full)?
    pub fn waxing(&self) -> bool {
        self.elongation_east < 180.0
    }

    /// The phase's everyday name. The four principal phases are the
    /// moments the elongation is 0°, 90°, 180° and 270°; within 7.5° (about
    /// 14 hours) of one, the Moon is called by that name.
    pub fn name(&self) -> PhaseName {
        let e = self.elongation_east;
        let near = |target: f64| wrap_180(e - target).abs() < 7.5;
        if near(0.0) {
            PhaseName::New
        } else if near(90.0) {
            PhaseName::FirstQuarter
        } else if near(180.0) {
            PhaseName::Full
        } else if near(270.0) {
            PhaseName::LastQuarter
        } else if e < 90.0 {
            PhaseName::WaxingCrescent
        } else if e < 180.0 {
            PhaseName::WaxingGibbous
        } else if e < 270.0 {
            PhaseName::WaningGibbous
        } else {
            PhaseName::WaningCrescent
        }
    }
}

/// The Moon's phase from its ecliptic position `moon` and the Sun's
/// apparent longitude `sun_lon` and distance `sun_km`, with `obliquity`
/// the true obliquity and `dpsi` the nutation in longitude, both degrees.
fn phase_from(
    moon: &MoonEcliptic,
    sun_lon: f64,
    sun_km: f64,
    obliquity: f64,
    dpsi: f64,
) -> MoonPhase {
    let lambda = moon.longitude + dpsi;
    let i = phase_angle(lambda - sun_lon, moon.latitude, moon.distance_km, sun_km);
    let (_, ci) = sin_cos_deg(i);
    let m = ecliptic_to_equatorial(lambda, moon.latitude, obliquity);
    let s = ecliptic_to_equatorial(sun_lon, 0.0, obliquity);
    MoonPhase {
        illuminated_fraction: (1.0 + ci) / 2.0,
        phase_angle: i,
        elongation_east: wrap_360(lambda - sun_lon),
        bright_limb_angle: bright_limb_angle(&m, &s),
    }
}

/// The phase angle Sun–Moon–Earth, degrees, for a Moon `delta_lon` degrees
/// east of the Sun in longitude and `latitude` degrees off the ecliptic,
/// `moon_km` from the Earth with the Sun `sun_km` away.
///
/// First the geocentric elongation ψ, the Sun–Earth–Moon angle (Meeus
/// 48.2); then the triangle Sun–Earth–Moon gives the angle at the Moon
/// (48.3). Because the Sun is 400 times further than the Moon, i is
/// nearly 180° − ψ.
pub fn phase_angle(delta_lon: f64, latitude: f64, moon_km: f64, sun_km: f64) -> f64 {
    let (_, cb) = sin_cos_deg(latitude);
    let (_, cdl) = sin_cos_deg(delta_lon);
    let cos_psi = (cb * cdl).clamp(-1.0, 1.0);
    let sin_psi = simbiguity_math::float::sqrt(1.0 - cos_psi * cos_psi);
    atan2(sun_km * sin_psi, moon_km - sun_km * cos_psi).to_degrees()
}

/// The position angle of the Moon's bright limb, degrees `0..360` from
/// celestial north through east (Meeus 48.5), for the Moon at `moon` and
/// the Sun at `sun`: the lit edge always faces the Sun, so this is the
/// direction from the Moon toward the Sun on the sky.
pub fn bright_limb_angle(moon: &Equatorial, sun: &Equatorial) -> f64 {
    let (sd0, cd0) = sin_cos_deg(sun.declination);
    let (sd, cd) = sin_cos_deg(moon.declination);
    let (sda, cda) = sin_cos_deg(sun.right_ascension - moon.right_ascension);
    wrap_360(atan2(cd0 * sda, sd0 * cd - cd0 * sd * cda).to_degrees())
}

/// How the Moon is lit at Julian day `jd`.
pub fn moon_phase_jd(jd: f64) -> MoonPhase {
    let t = julian_centuries(jd);
    let (dpsi, deps) = nutation(t);
    let (sun_lon, sun_km) = sun_ecliptic(jd);
    phase_from(
        &moon_ecliptic(jd),
        sun_lon,
        sun_km,
        mean_obliquity(t) + deps,
        dpsi,
    )
}

/// Where the Moon is, seen from one place at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MoonPosition {
    /// Height of the Moon's centre above the horizon as seen from the
    /// ground (topocentric), degrees, before refraction.
    pub altitude: f64,
    /// [`Self::altitude`] lifted by the air's [`refraction`]: where it
    /// appears.
    pub apparent_altitude: f64,
    /// Compass bearing, degrees clockwise from north.
    pub azimuth: f64,
    /// The altitude seen from the Earth's centre: what a nautical
    /// almanac's tables give, before their parallax correction.
    pub geocentric_altitude: f64,
    /// Geocentric apparent right ascension and declination.
    pub equatorial: Equatorial,
    /// Geocentric ecliptic position.
    pub ecliptic: MoonEcliptic,
    /// Equatorial horizontal parallax, degrees: how much lower the Moon
    /// sits on the horizon seen from the surface than from the centre
    /// (from 0.90° at apogee to 1.03° at perigee).
    pub parallax: f64,
    /// The Moon's apparent radius, degrees (about a quarter of a degree).
    pub semidiameter: f64,
    /// How it is lit.
    pub phase: MoonPhase,
}

impl MoonPosition {
    /// The unit direction toward the Moon in a y-up world with x east and
    /// z south, as [`crate::SolarPosition::toward`].
    pub fn toward(&self) -> Vec3 {
        toward(self.altitude, self.azimuth)
    }
}

/// `ρ sin φ′` and `ρ cos φ′` for an observer at sea level at geographic
/// latitude `latitude` (Meeus chapter 11): where they are relative to the
/// Earth's centre, allowing for its flattening, in equatorial radii.
fn geocentric_place(latitude: f64) -> (f64, f64) {
    const B_OVER_A: f64 = 0.996_647_19;
    let u = atan(B_OVER_A * tan(latitude.to_radians()));
    let (su, cu) = sin_cos(u);
    (B_OVER_A * su, cu)
}

/// Moves a body seen from the Earth's centre at declination `declination`
/// and hour angle `hour_angle` (degrees) to where it appears from the
/// ground at geographic `latitude`, given the sine of its horizontal
/// parallax `sin_parallax` (Earth radius ÷ distance). Returns the
/// topocentric declination and hour angle, degrees (Meeus 40.2 and 40.3).
///
/// Standing on the surface puts you up to one Earth radius nearer the
/// body, off to one side of the centre; for the Moon, 60 radii away, that
/// lowers it by up to a degree. For a star it changes nothing.
pub fn topocentric_shift(
    declination: f64,
    hour_angle: f64,
    latitude: f64,
    sin_parallax: f64,
) -> (f64, f64) {
    let (rho_s, rho_c) = geocentric_place(latitude);
    let (sh, ch) = sin_cos_deg(hour_angle);
    let (sd, cd) = sin_cos_deg(declination);
    let dalpha = atan2(-rho_c * sin_parallax * sh, cd - rho_c * sin_parallax * ch);
    let (_, cda) = sin_cos(dalpha);
    let dec = atan2(
        (sd - rho_s * sin_parallax) * cda,
        cd - rho_c * sin_parallax * ch,
    )
    .to_degrees();
    (dec, hour_angle - dalpha.to_degrees())
}

/// Finds, to `2⁻³⁰` of the interval, where a quantity crosses zero between
/// `lo` and `hi`, by halving the interval thirty times. `is_up(x)` says
/// whether it is at or above zero at `x`; `rising` says it is below zero
/// at `lo` and above at `hi` (otherwise the reverse).
///
/// Bisection is the slowest root-finder but the surest: it needs nothing
/// but the sign change, so it cannot jump out of the bracket.
pub fn bisect_crossing(lo: f64, hi: f64, rising: bool, is_up: impl Fn(f64) -> bool) -> f64 {
    let (mut lo, mut hi) = (lo, hi);
    for _ in 0..30 {
        let mid = 0.5 * (lo + hi);
        if is_up(mid) == rising {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    0.5 * (lo + hi)
}

/// Where the Moon is at Julian day `jd` seen from `place`.
///
/// The difference between Universal Time and the uniform Terrestrial Time
/// the lunar theory runs on (about 69 s in the 2020s) is ignored: the Moon
/// moves about 0.01° in that time.
pub fn moon_position_jd(jd: f64, place: &Place) -> MoonPosition {
    let t = julian_centuries(jd);
    let (dpsi, deps) = nutation(t);
    let obliquity = mean_obliquity(t) + deps;
    let ecl = moon_ecliptic(jd);
    let (sun_lon, sun_km) = sun_ecliptic(jd);
    let phase = phase_from(&ecl, sun_lon, sun_km, obliquity, dpsi);
    let eq = ecliptic_to_equatorial(ecl.longitude + dpsi, ecl.latitude, obliquity);
    let gst = apparent_sidereal_time(jd, dpsi, obliquity);
    let h = hour_angle(gst, place, eq.right_ascension);
    let (geocentric_altitude, _) = horizon_coordinates(place.latitude(), eq.declination, h);
    let sin_par = EARTH_RADIUS_KM / ecl.distance_km;
    let (dec_topo, h_topo) = topocentric_shift(eq.declination, h, place.latitude(), sin_par);
    let (altitude, azimuth) = horizon_coordinates(place.latitude(), dec_topo, h_topo);
    MoonPosition {
        altitude,
        apparent_altitude: altitude + refraction(altitude),
        azimuth,
        geocentric_altitude,
        equatorial: eq,
        ecliptic: ecl,
        parallax: asin(sin_par).to_degrees(),
        semidiameter: asin(MOON_RADIUS_RATIO * sin_par).to_degrees(),
        phase,
    }
}

/// Where the Moon is at `when` seen from `place`.
pub fn moon_position(when: &UtcDateTime, place: &Place) -> Result<MoonPosition, SkyError> {
    Ok(moon_position_jd(when.julian_day()?, place))
}

/// Moonrise and moonset in one 24-hour window, as hours after its start.
/// The Moon rises about 50 minutes later each day, so roughly one day a
/// month has no moonrise and one has no moonset.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MoonTimes {
    /// When the Moon's upper edge appears, if it does in the window.
    pub rise: Option<f64>,
    /// When its upper edge disappears, if it does in the window.
    pub set: Option<f64>,
}

/// How far the Moon's upper edge is above the almanac horizon at `jd`:
/// zero when its top touches the horizon, after refraction (34′) has lifted
/// it.
fn rise_height(jd: f64, place: &Place) -> f64 {
    let p = moon_position_jd(jd, place);
    p.altitude + 0.5667 + p.semidiameter
}

/// Moonrise and moonset in the 24 hours from Julian day `start_jd` at
/// `place`.
///
/// The Moon's height is sampled every 15 minutes; where the upper edge
/// crosses the horizon between two samples, the crossing is found to under
/// a second by halving the interval.
pub fn moon_times_jd(start_jd: f64, place: &Place) -> MoonTimes {
    const STEPS: usize = 96;
    let hours = |i: usize| 24.0 * i as f64 / STEPS as f64;
    let mut out = MoonTimes::default();
    let samples: Vec<f64> = (0..=STEPS)
        .map(|i| rise_height(start_jd + hours(i) / 24.0, place))
        .collect();
    for i in 0..STEPS {
        let (a, b) = (samples[i], samples[i + 1]);
        let rising = a < 0.0 && b >= 0.0;
        let setting = a >= 0.0 && b < 0.0;
        if !(rising || setting) {
            continue;
        }
        let at = bisect_crossing(hours(i), hours(i + 1), rising, |h| {
            rise_height(start_jd + h / 24.0, place) >= 0.0
        });
        if rising && out.rise.is_none() {
            out.rise = Some(at);
        }
        if setting && out.set.is_none() {
            out.set = Some(at);
        }
    }
    out
}

/// Moonrise and moonset on `year-month-day` at `place`, in hours UTC.
pub fn moon_times(year: i32, month: u32, day: u32, place: &Place) -> Result<MoonTimes, SkyError> {
    let start = UtcDateTime::new(year, month, day, 0.0)?.julian_day()?;
    Ok(moon_times_jd(start, place))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1992 April 12 at 0h TD, the date of Meeus's examples 47.a and 48.a.
    const JDE_1992_APRIL_12: f64 = 2_448_724.5;

    fn close(got: f64, want: f64, tol: f64) {
        assert!((got - want).abs() <= tol, "got {got}, want {want} ± {tol}");
    }

    fn london() -> Place {
        Place::new(51.5, -0.13).unwrap()
    }

    /// 2025 December 4 at 22:00 UTC, about an hour before full moon.
    fn full_moon_evening() -> f64 {
        UtcDateTime::new(2025, 12, 4, 22.0)
            .unwrap()
            .julian_day()
            .unwrap()
    }

    /// Meeus's example 47.a: on 1992 April 12 the Moon's geocentric
    /// ecliptic longitude is 133.162655°. Sixty sine waves in four angles
    /// reproduce the book's answer to a thousandth of a degree.
    #[test]
    fn moon_longitude_matches_meeus_example_47a() {
        close(
            moon_ecliptic(JDE_1992_APRIL_12).longitude,
            133.162_655,
            0.001,
        );
    }

    /// Same example: the Moon is 368 409.7 km from the Earth's centre,
    /// well inside its mean distance of 385 000 km.
    #[test]
    fn moon_distance_matches_meeus_example_47a() {
        close(moon_ecliptic(JDE_1992_APRIL_12).distance_km, 368_409.7, 1.0);
    }

    /// Same example: the Moon is 3.229126° south of the ecliptic, inside
    /// the ±5.3° its tilted orbit allows.
    #[test]
    fn moon_latitude_matches_meeus_example_47a() {
        close(moon_ecliptic(JDE_1992_APRIL_12).latitude, -3.229_126, 0.001);
    }

    /// Meeus's example 48.a: on the same date 67.86% of the Moon's disc is
    /// lit, at phase angle 69.075°, a waxing gibbous moon.
    #[test]
    fn moon_illuminated_fraction_matches_meeus_example_48a() {
        let phase = moon_phase_jd(JDE_1992_APRIL_12);
        close(phase.illuminated_fraction, 0.6786, 0.001);
        close(phase.phase_angle, 69.075, 0.05);
        assert!(phase.waxing());
        assert_eq!(phase.name(), PhaseName::WaxingGibbous);
    }

    /// Meeus's example 48.a also gives the bright limb's position angle,
    /// 285.0°: the lit edge faces west-north-west, toward the evening Sun.
    #[test]
    fn bright_limb_angle_matches_meeus_example_48a() {
        close(
            moon_phase_jd(JDE_1992_APRIL_12).bright_limb_angle,
            285.04,
            0.1,
        );
    }

    /// Meeus's example 47.a lists the five angles of the theory on that
    /// date: L′ 134.290182°, D 113.842304°, M 97.643514°, M′ 5.150833°,
    /// F 219.889721° (each folded into 0..360).
    #[test]
    fn lunar_arguments_match_meeus_example_47a() {
        let a = lunar_arguments(julian_centuries(JDE_1992_APRIL_12));
        close(wrap_360(a.lp), 134.290_182, 1e-5);
        close(wrap_360(a.d), 113.842_304, 1e-5);
        close(wrap_360(a.m), 97.643_514, 1e-5);
        close(wrap_360(a.mp), 5.150_833, 1e-5);
        close(wrap_360(a.f), 219.889_721, 1e-5);
    }

    /// A periodic term's argument is the weighted sum of the angles:
    /// with D=1, M=2, M′=3, F=4, the term (2, −1, 1, 0) is 2 − 2 + 3 = 3.
    #[test]
    fn term_argument_weights_each_angle() {
        let a = LunarArguments {
            lp: 0.0,
            d: 1.0,
            m: 2.0,
            mp: 3.0,
            f: 4.0,
        };
        assert_eq!(a.term(2, -1, 1, 0), 3.0);
        assert_eq!(a.term(0, 0, 0, 1), 4.0);
        assert_eq!(a.term(0, 0, 0, 0), 0.0);
    }

    /// Terms without the Sun's anomaly are not scaled; those with M or −M
    /// are scaled by e, and with 2M or −2M by e².
    #[test]
    fn eccentricity_factor_scales_terms_with_the_suns_anomaly() {
        assert_eq!(eccentricity_factor(0.99, 0), 1.0);
        assert_eq!(eccentricity_factor(0.99, 1), 0.99);
        assert_eq!(eccentricity_factor(0.99, -1), 0.99);
        assert_eq!(eccentricity_factor(0.99, 2), 0.99 * 0.99);
        assert_eq!(eccentricity_factor(0.99, -2), 0.99 * 0.99);
    }

    /// Horner's rule: 1 + 2t + 3t² at t = 2 is 17, an empty polynomial is
    /// zero, and a constant is itself.
    #[test]
    fn poly_evaluates_by_horners_rule() {
        assert_eq!(poly(2.0, &[1.0, 2.0, 3.0]), 17.0);
        assert_eq!(poly(5.0, &[]), 0.0);
        assert_eq!(poly(5.0, &[7.0]), 7.0);
    }

    /// The Sun as the Moon's phase sees it, Meeus's example 25.a (1992
    /// October 13): apparent longitude 199.90895°, 0.99766 AU away.
    #[test]
    fn sun_ecliptic_matches_meeus_example_25a() {
        let (lon, km) = sun_ecliptic(2_448_908.5);
        close(lon, 199.908_95, 1e-4);
        close(km / AU_KM, 0.997_66, 1e-5);
    }

    /// A Moon opposite the Sun (180° east of it, on the ecliptic) has
    /// phase angle 0: full. One in line with it has 180°: new. At first
    /// quarter (90° east) the angle is just under 90°, because the Sun is
    /// 400 times further away than the Moon, not infinitely far.
    #[test]
    fn phase_angle_from_the_sun_moon_earth_triangle() {
        let moon_km = 384_400.0;
        let sun_km = AU_KM;
        close(phase_angle(180.0, 0.0, moon_km, sun_km), 0.0, 1e-9);
        close(phase_angle(0.0, 0.0, moon_km, sun_km), 180.0, 1e-9);
        let quarter = phase_angle(90.0, 0.0, moon_km, sun_km);
        assert!(quarter < 90.0 && quarter > 89.8, "{quarter}");
        // Off the ecliptic a "new" moon is not quite in line: a thin edge.
        assert!(phase_angle(0.0, 5.0, moon_km, sun_km) < 180.0);
    }

    /// The lit limb points at the Sun: with both on the celestial equator
    /// and the Sun 10° east, its position angle is 90° (east); with the
    /// Sun due north, 0°; with the Sun 10° west, 270°.
    #[test]
    fn bright_limb_points_toward_the_sun() {
        let at = |ra, dec| Equatorial {
            right_ascension: ra,
            declination: dec,
        };
        let moon = at(100.0, 0.0);
        close(bright_limb_angle(&moon, &at(110.0, 0.0)), 90.0, 1e-9);
        close(bright_limb_angle(&moon, &at(100.0, 10.0)), 0.0, 1e-9);
        close(bright_limb_angle(&moon, &at(90.0, 0.0)), 270.0, 1e-9);
    }

    /// The phase names follow the Moon's lead on the Sun, with the four
    /// principal phases taking a 15° window each.
    #[test]
    fn phase_names_follow_the_elongation() {
        let named = |e| {
            MoonPhase {
                illuminated_fraction: 0.5,
                phase_angle: 90.0,
                elongation_east: e,
                bright_limb_angle: 0.0,
            }
            .name()
        };
        assert_eq!(named(2.0), PhaseName::New);
        assert_eq!(named(357.0), PhaseName::New);
        assert_eq!(named(40.0), PhaseName::WaxingCrescent);
        assert_eq!(named(92.0), PhaseName::FirstQuarter);
        assert_eq!(named(130.0), PhaseName::WaxingGibbous);
        assert_eq!(named(185.0), PhaseName::Full);
        assert_eq!(named(220.0), PhaseName::WaningGibbous);
        assert_eq!(named(266.0), PhaseName::LastQuarter);
        assert_eq!(named(320.0), PhaseName::WaningCrescent);
    }

    /// Waxing means the lit part is growing: from new moon (0°) up to
    /// full (180°).
    #[test]
    fn waxing_until_full() {
        let phase = |e| MoonPhase {
            illuminated_fraction: 0.5,
            phase_angle: 90.0,
            elongation_east: e,
            bright_limb_angle: 0.0,
        };
        assert!(phase(10.0).waxing());
        assert!(phase(179.0).waxing());
        assert!(!phase(181.0).waxing());
    }

    /// On the equator the observer is a full Earth radius out along the
    /// equator; at the pole the flattened Earth puts them 0.9966 radii up
    /// the axis. In between they are a little inside the unit circle.
    #[test]
    fn geocentric_place_allows_for_the_flattened_earth() {
        let (s, c) = geocentric_place(0.0);
        close(s, 0.0, 1e-12);
        close(c, 1.0, 1e-12);
        let (s, c) = geocentric_place(90.0);
        close(s, 0.996_647_19, 1e-9);
        close(c, 0.0, 1e-6);
        let (s, c) = geocentric_place(45.0);
        let rho = simbiguity_math::float::sqrt(s * s + c * c);
        assert!(rho < 1.0 && rho > 0.9966, "{rho}");
    }

    /// With no parallax (a star at infinity) nothing moves; for a Moon on
    /// the meridian at the observer's own latitude (overhead) nothing
    /// moves either; for a Moon low in the sky, it drops by about its
    /// whole parallax, close to a degree.
    #[test]
    fn topocentric_shift_lowers_the_moon() {
        let (d, h) = topocentric_shift(20.0, 30.0, 51.5, 0.0);
        close(d, 20.0, 1e-12);
        close(h, 30.0, 1e-12);
        let (d, h) = topocentric_shift(0.0, 0.0, 0.0, 1.0 / 60.0);
        close(d, 0.0, 1e-12);
        close(h, 0.0, 1e-12);
        let sin_par = 1.0 / 60.0;
        let parallax = asin(sin_par).to_degrees();
        // A Moon on the celestial equator, rising due east at the equator.
        let (geo_alt, _) = horizon_coordinates(0.0, 0.0, -89.0);
        let (d, h) = topocentric_shift(0.0, -89.0, 0.0, sin_par);
        let (topo_alt, _) = horizon_coordinates(0.0, d, h);
        close(geo_alt - topo_alt, parallax, 0.02);
    }

    /// Bisection finds where a straight line crosses zero, rising or
    /// falling, to far better than a millionth of the interval.
    #[test]
    fn bisect_crossing_finds_the_zero() {
        close(
            bisect_crossing(0.0, 1.0, true, |x| x - 0.3 >= 0.0),
            0.3,
            1e-8,
        );
        close(
            bisect_crossing(0.0, 1.0, false, |x| 0.7 - x >= 0.0),
            0.7,
            1e-8,
        );
        close(
            bisect_crossing(2.0, 4.0, true, |x| x * x - 10.0 >= 0.0),
            3.162_277_66,
            1e-8,
        );
    }

    /// The US Naval Observatory's almanac, for London (51.5° N, 0.13° W)
    /// at 22:00 UTC on 4 December 2025, puts the Moon's centre, seen from
    /// the Earth's centre, 58.7078° high at bearing 130.8405°. Seen from
    /// the ground, parallax lowers it by about half a degree. This full
    /// moon is near perigee (a "supermoon"), so its parallax is near the
    /// top of its range, about 1.02°.
    #[test]
    fn moon_altitude_matches_the_usno_almanac() {
        let p = moon_position_jd(full_moon_evening(), &london());
        close(p.geocentric_altitude, 58.707_782, 0.05);
        close(p.azimuth, 130.840_495, 0.1);
        close(p.geocentric_altitude - p.altitude, 0.5366, 0.01);
        assert!(p.apparent_altitude > p.altitude);
        assert!((1.0..=1.03).contains(&p.parallax), "{}", p.parallax);
        assert!(
            (0.24..=0.28).contains(&p.semidiameter),
            "{}",
            p.semidiameter
        );
    }

    /// The Moon is full at 23:14 UTC that night, so at 22:00 it is 99%
    /// lit, still waxing, and named full; its unit direction agrees with
    /// its altitude.
    #[test]
    fn the_december_2025_full_moon() {
        let p = moon_position_jd(full_moon_evening(), &london());
        assert!(p.phase.illuminated_fraction > 0.98);
        assert!(p.phase.waxing());
        assert_eq!(p.phase.name(), PhaseName::Full);
        let dir = p.toward();
        close(dir.y, sin_cos_deg(p.altitude).0, 1e-12);
    }

    /// The calendar-date form gives the same answer as the Julian-day form,
    /// accepts the full 1800–2200 range, and refuses dates outside it.
    #[test]
    fn moon_position_from_a_calendar_date() {
        let when = UtcDateTime::new(2025, 12, 4, 22.0).unwrap();
        assert_eq!(
            moon_position(&when, &london()).unwrap(),
            moon_position_jd(full_moon_evening(), &london())
        );
        for year in [1800, 2200] {
            let edge = UtcDateTime::new(year, 6, 15, 22.0).unwrap();
            let pos = moon_position(&edge, &london()).unwrap();
            assert!(pos.altitude.is_finite() && pos.azimuth.is_finite());
            assert!((0.0..=1.0).contains(&pos.phase.illuminated_fraction));
            assert!(moon_times(year, 6, 15, &london()).is_ok());
        }
        for bad_year in [1799, 2201] {
            let bad = UtcDateTime {
                year: bad_year,
                month: 1,
                day: 1,
                hours: 0.0,
            };
            assert!(moon_position(&bad, &london()).is_err());
            assert!(moon_times(bad_year, 1, 1, &london()).is_err());
        }
    }

    /// The USNO's rise-and-set table for London on 4 December 2025 has the
    /// Moon setting at 07:33 and rising at 14:52 UTC; ours agree to within
    /// two minutes.
    #[test]
    fn moonrise_and_moonset_match_the_usno_table() {
        let times = moon_times(2025, 12, 4, &london()).unwrap();
        close(times.set.unwrap(), 7.0 + 33.0 / 60.0, 2.0 / 60.0);
        close(times.rise.unwrap(), 14.0 + 52.0 / 60.0, 2.0 / 60.0);
        assert!(moon_times(2025, 13, 1, &london()).is_err());
    }

    /// Far into the Arctic winter the full moon never sets (it rides high
    /// opposite the absent Sun), so there is no moonset to report.
    #[test]
    fn a_polar_full_moon_never_sets() {
        let svalbard = Place::new(78.2, 15.6).unwrap();
        let times = moon_times(2025, 12, 4, &svalbard).unwrap();
        assert_eq!(times.set, None);
        assert_eq!(times.rise, None);
    }

    /// The Julian-day form counts hours from wherever its 24-hour window
    /// starts: from midnight UTC it gives the calendar form's answer; a
    /// window starting at 06:00 sees the same 07:33 moonset 1.55 hours in
    /// and the 14:52 moonrise 8.87 hours in.
    #[test]
    fn moon_times_jd_counts_from_the_start_of_its_window() {
        let midnight = UtcDateTime::new(2025, 12, 4, 0.0)
            .unwrap()
            .julian_day()
            .unwrap();
        let from_midnight = moon_times_jd(midnight, &london());
        assert_eq!(from_midnight, moon_times(2025, 12, 4, &london()).unwrap());
        let from_six = moon_times_jd(midnight + 0.25, &london());
        close(
            from_six.set.unwrap(),
            from_midnight.set.unwrap() - 6.0,
            1e-6,
        );
        close(
            from_six.rise.unwrap(),
            from_midnight.rise.unwrap() - 6.0,
            1e-6,
        );
    }
}
