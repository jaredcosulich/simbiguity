//! Where the sun is: elevation and azimuth for a date, time and place, and
//! the day's sunrise, solar noon and sunset.
//!
//! This follows the NOAA Global Monitoring Laboratory's solar calculator,
//! itself a condensed form of Jean Meeus, *Astronomical Algorithms*
//! (2nd ed., 1998), chapters 7, 25 and 28:
//!
//! 1. Turn the date and time into a **Julian day**, a running count of days
//!    that makes date arithmetic plain subtraction.
//! 2. From Julian centuries since J2000, find the sun's mean longitude and
//!    mean anomaly, correct for the elliptical orbit (the *equation of
//!    centre*) and for nutation, and get its apparent ecliptic longitude.
//! 3. Tilt that by the obliquity of the ecliptic (about 23.44°) to get the
//!    **declination**: the latitude where the sun is overhead today.
//! 4. The **equation of time** says how far the real sun runs ahead of or
//!    behind clock time. Add it and 4 minutes per degree of longitude to
//!    UTC to get local *true solar time*; 15° per hour from solar noon is
//!    the **hour angle**.
//! 5. Spherical trigonometry turns latitude, declination and hour angle
//!    into elevation and azimuth.

use simbiguity_math::float::{acos, asin, atan2, floor, sin_cos, tan};
use simbiguity_math::Vec3;

use crate::error::{in_range, SkyError};

/// Sine and cosine of an angle given in degrees.
pub(crate) fn sin_cos_deg(deg: f64) -> (f64, f64) {
    sin_cos(deg.to_radians())
}

/// `deg` folded into `0..360`.
pub(crate) fn wrap_360(deg: f64) -> f64 {
    deg - 360.0 * floor(deg / 360.0)
}

/// The Julian day of J2000.0, 2000 January 1 at 12:00 TT.
pub const J2000: f64 = 2_451_545.0;

/// Days in a Julian century.
pub const DAYS_PER_CENTURY: f64 = 36_525.0;

/// A moment in Coordinated Universal Time (UTC), on the Gregorian calendar.
///
/// Solar position depends on the moment, not on the local clock, so every
/// time here is UTC. A place's *local mean time* runs ahead of UTC by
/// 4 minutes for every degree east ([`Place::mean_time_offset_hours`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UtcDateTime {
    /// Year, 1800..=2200 (Julian day, Meeus lunar theory and star precession
    /// hold across all four centuries; NOAA's solar formulas are rated to
    /// ~0.01° over 1901–2099).
    pub year: i32,
    /// Month, 1 (January) ..= 12.
    pub month: u32,
    /// Day of the month, from 1.
    pub day: u32,
    /// Hours since midnight UTC, `0.0..24.0`, fractions allowed
    /// (13.5 is 13:30).
    pub hours: f64,
}

impl UtcDateTime {
    /// The moment `hours` after midnight UTC on `year-month-day`.
    pub fn new(year: i32, month: u32, day: u32, hours: f64) -> Result<UtcDateTime, SkyError> {
        let t = UtcDateTime {
            year,
            month,
            day,
            hours,
        };
        t.validate()?;
        Ok(t)
    }

    fn validate(&self) -> Result<(), SkyError> {
        if !(1800..=2200).contains(&self.year) {
            return Err(SkyError::InvalidDate("year must be 1800..=2200"));
        }
        if !(1..=12).contains(&self.month) {
            return Err(SkyError::InvalidDate("month must be 1..=12"));
        }
        if self.day < 1 || self.day > days_in_month(self.year, self.month) {
            return Err(SkyError::InvalidDate("no such day in that month"));
        }
        if !(self.hours.is_finite() && (0.0..24.0).contains(&self.hours)) {
            return Err(SkyError::InvalidDate("hours must be 0..24"));
        }
        Ok(())
    }

    /// The Julian day of this moment (Meeus, chapter 7).
    ///
    /// Julian days count days continuously from noon on 1 January 4713 BC,
    /// so the gap between two moments is a plain subtraction. Each day
    /// starts at noon, which is why midnight ends in `.5`: 2000 January 1
    /// at 00:00 UTC is JD 2451544.5.
    pub fn julian_day(&self) -> Result<f64, SkyError> {
        self.validate()?;
        let (mut y, mut m) = (f64::from(self.year), f64::from(self.month));
        if self.month <= 2 {
            y -= 1.0;
            m += 12.0;
        }
        let a = floor(y / 100.0);
        let b = 2.0 - a + floor(a / 4.0);
        Ok(floor(365.25 * (y + 4716.0))
            + floor(30.6001 * (m + 1.0))
            + f64::from(self.day)
            + self.hours / 24.0
            + b
            - 1524.5)
    }
}

/// Is `year` a Gregorian leap year?
pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// How many days `month` (1..=12) of `year` has; 0 for a month that does
/// not exist.
pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// A place on the Earth.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    latitude: f64,
    longitude: f64,
}

impl Place {
    /// A place at `latitude` degrees (north positive) and `longitude`
    /// degrees (east positive). London is about (51.5, −0.13).
    pub fn new(latitude: f64, longitude: f64) -> Result<Place, SkyError> {
        Ok(Place {
            latitude: in_range(
                latitude,
                -90.0,
                90.0,
                SkyError::InvalidPlace("latitude must be -90..=90"),
            )?,
            longitude: in_range(
                longitude,
                -180.0,
                180.0,
                SkyError::InvalidPlace("longitude must be -180..=180"),
            )?,
        })
    }

    /// Latitude, degrees north.
    pub fn latitude(&self) -> f64 {
        self.latitude
    }

    /// Longitude, degrees east.
    pub fn longitude(&self) -> f64 {
        self.longitude
    }

    /// How far this place's *local mean time* runs ahead of UTC, in hours:
    /// the Earth turns 15° an hour, so it is longitude ÷ 15. Mean time
    /// ignores time zones and the equation of time; it is what a sundial
    /// would read if the Earth's orbit were a circle.
    pub fn mean_time_offset_hours(&self) -> f64 {
        self.longitude / 15.0
    }
}

/// Where the sun is, seen from one place at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SolarPosition {
    /// Height of the sun's centre above the horizon, degrees, ignoring the
    /// bending of light by the air (negative when it has set).
    pub elevation: f64,
    /// The elevation the sun *appears* at: [`Self::elevation`] plus
    /// [`refraction`]. The air bends light down around the Earth's curve,
    /// lifting a setting sun by about half a degree, its own width.
    pub apparent_elevation: f64,
    /// Compass bearing of the sun, degrees clockwise from north
    /// (90 east, 180 south, 270 west).
    pub azimuth: f64,
    /// Declination, degrees: the latitude where the sun is overhead today.
    pub declination: f64,
    /// Hour angle, degrees: 0 at solar noon, 15° per hour, negative in the
    /// morning.
    pub hour_angle: f64,
    /// Equation of time, minutes: how far true solar time runs ahead of
    /// mean solar time today.
    pub equation_of_time: f64,
}

impl SolarPosition {
    /// The unit direction *toward* the sun in a y-up world with x east and
    /// z south (so −z is north). This is what a renderer's sun light
    /// takes.
    pub fn toward(&self) -> Vec3 {
        crate::coords::toward(self.elevation, self.azimuth)
    }
}

/// The Sun's orbit (really the Earth's) `t` Julian centuries after J2000,
/// in Meeus's low-accuracy form (chapter 25): everything both the Sun's
/// own position and the Moon's phase need.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SunOrbit {
    /// Geometric mean longitude L₀, degrees (not folded into 0..360).
    pub(crate) mean_longitude: f64,
    /// Mean anomaly M, degrees: how far round its ellipse from perihelion.
    pub(crate) mean_anomaly: f64,
    /// Eccentricity e of the Earth's orbit (about 0.0167).
    pub(crate) eccentricity: f64,
    /// Equation of centre C, degrees: the ellipse's correction to the
    /// mean, up to about ±1.9°.
    pub(crate) centre: f64,
    /// Longitude of the Moon's ascending node Ω, degrees, which drives
    /// nutation.
    pub(crate) node: f64,
}

/// The [`SunOrbit`] `t` Julian centuries after J2000.
pub(crate) fn sun_orbit(t: f64) -> SunOrbit {
    let m = 357.52911 + t * (35999.05029 - 0.000_153_7 * t);
    let (s1, _) = sin_cos_deg(m);
    let (s2, _) = sin_cos_deg(2.0 * m);
    let (s3, _) = sin_cos_deg(3.0 * m);
    SunOrbit {
        mean_longitude: 280.46646 + t * (36000.76983 + t * 0.000_303_2),
        mean_anomaly: m,
        eccentricity: 0.016_708_634 - t * (0.000_042_037 + 0.000_000_126_7 * t),
        centre: s1 * (1.914_602 - t * (0.004_817 + 0.000_014 * t))
            + s2 * (0.019_993 - 0.000_101 * t)
            + s3 * 0.000_289,
        node: 125.04 - 1934.136 * t,
    }
}

impl SunOrbit {
    /// The apparent longitude λ, degrees (not folded): the true longitude
    /// L₀ + C less 20.5″ of aberration and the main nutation term.
    pub(crate) fn apparent_longitude(&self) -> f64 {
        let (s_om, _) = sin_cos_deg(self.node);
        self.mean_longitude + self.centre - 0.00569 - 0.00478 * s_om
    }

    /// The Earth–Sun distance in astronomical units (Meeus 25.5): from
    /// 0.983 at perihelion in early January to 1.017 in early July.
    pub(crate) fn distance_au(&self) -> f64 {
        let e = self.eccentricity;
        let (_, cos_nu) = sin_cos_deg(self.mean_anomaly + self.centre);
        1.000_001_018 * (1.0 - e * e) / (1.0 + e * cos_nu)
    }
}

/// The sun's declination (degrees) and the equation of time (minutes) at
/// Julian day `jd` (NOAA's spreadsheet, column by column).
fn declination_and_eot(jd: f64) -> (f64, f64) {
    let t = crate::coords::julian_centuries(jd);
    let orbit = sun_orbit(t);
    let l0 = wrap_360(orbit.mean_longitude);
    let m = orbit.mean_anomaly;
    let e = orbit.eccentricity;
    let (s1, _) = sin_cos_deg(m);
    let lambda = orbit.apparent_longitude();
    // The tilt of the Earth's axis, with its nutation wobble.
    let (_, c_om) = sin_cos_deg(orbit.node);
    let eps = crate::coords::mean_obliquity(t) + 0.00256 * c_om;
    let (s_eps, _) = sin_cos_deg(eps);
    let (s_lambda, _) = sin_cos_deg(lambda);
    let declination = asin((s_eps * s_lambda).clamp(-1.0, 1.0)).to_degrees();
    // Equation of time (Meeus 28.3, the series form).
    let y = {
        let h = tan((eps / 2.0).to_radians());
        h * h
    };
    let (s2l, c2l) = sin_cos_deg(2.0 * l0);
    let (s4l, _) = sin_cos_deg(4.0 * l0);
    let (s2m, _) = sin_cos_deg(2.0 * m);
    let eot_rad =
        y * s2l - 2.0 * e * s1 + 4.0 * e * y * s1 * c2l - 0.5 * y * y * s4l - 1.25 * e * e * s2m;
    (declination, 4.0 * eot_rad.to_degrees())
}

/// How much the atmosphere lifts the sun, degrees, at true elevation
/// `elevation` (Sæmundsson's formula for air at 10 °C and 1010 hPa).
///
/// Light entering the denser air near the ground bends downward, so we see
/// the sun higher than it is: about 0.48° at the horizon, falling to
/// nothing overhead. Below −1° the sun is gone and this returns 0.
pub fn refraction(elevation: f64) -> f64 {
    if elevation < -1.0 {
        return 0.0;
    }
    let arcmin = 1.02 / tan((elevation + 10.3 / (elevation + 5.11)).to_radians());
    arcmin / 60.0
}

/// Elevation and azimuth from latitude, declination and hour angle, all in
/// degrees.
pub(crate) fn horizon_coordinates(latitude: f64, declination: f64, hour_angle: f64) -> (f64, f64) {
    let (sp, cp) = sin_cos_deg(latitude);
    let (sd, cd) = sin_cos_deg(declination);
    let (sh, ch) = sin_cos_deg(hour_angle);
    let sin_el = (sp * sd + cp * cd * ch).clamp(-1.0, 1.0);
    let elevation = asin(sin_el).to_degrees();
    // Measured from south toward west, then turned to a bearing from north.
    let azimuth = wrap_360(atan2(sh * cd, ch * sp * cd - sd * cp).to_degrees() + 180.0);
    (elevation, azimuth)
}

/// Where the sun is at Julian day `jd` (UTC) seen from `place`.
pub fn solar_position_jd(jd: f64, place: &Place) -> SolarPosition {
    let (declination, eot) = declination_and_eot(jd);
    let minutes = (jd + 0.5 - floor(jd + 0.5)) * 1440.0;
    // True solar time: UTC, plus 4 minutes per degree east, plus the
    // equation of time.
    let true_solar = minutes + eot + 4.0 * place.longitude;
    let hour_angle = wrap_360(true_solar / 4.0) - 180.0;
    let (elevation, azimuth) = horizon_coordinates(place.latitude, declination, hour_angle);
    SolarPosition {
        elevation,
        apparent_elevation: elevation + refraction(elevation),
        azimuth,
        declination,
        hour_angle,
        equation_of_time: eot,
    }
}

/// Where the sun is at `when` seen from `place`.
pub fn solar_position(when: &UtcDateTime, place: &Place) -> Result<SolarPosition, SkyError> {
    Ok(solar_position_jd(when.julian_day()?, place))
}

/// The elevation the sun's centre is at when it rises or sets by the
/// usual almanac definition, degrees: its upper edge touching the horizon
/// (−0.27° for the radius) after refraction has lifted it (−0.57°).
pub const ALMANAC_HORIZON: f64 = -0.833;

/// The horizon for pure geometry: the sun's centre on the horizon, with no
/// air to bend its light.
pub const GEOMETRIC_HORIZON: f64 = 0.0;

/// Sunrise, solar noon and sunset for one day at one place, as hours after
/// midnight UTC at the start of that day (they can fall below 0 or past 24
/// far from Greenwich).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DayTimes {
    /// An ordinary day: the sun rises and sets.
    Normal {
        /// Sunrise, hours UTC.
        sunrise: f64,
        /// Solar noon, when the sun is highest, hours UTC.
        solar_noon: f64,
        /// Sunset, hours UTC.
        sunset: f64,
    },
    /// The midnight sun: it never sets (summer inside a polar circle).
    PolarDay {
        /// Solar noon, hours UTC.
        solar_noon: f64,
    },
    /// The polar night: it never rises.
    PolarNight {
        /// Solar noon, hours UTC (the sun is still highest then, below the
        /// horizon).
        solar_noon: f64,
    },
}

impl DayTimes {
    /// Solar noon, hours UTC.
    pub fn solar_noon(&self) -> f64 {
        match *self {
            DayTimes::Normal { solar_noon, .. }
            | DayTimes::PolarDay { solar_noon }
            | DayTimes::PolarNight { solar_noon } => solar_noon,
        }
    }

    /// Hours from sunrise to sunset: 24 in the midnight sun, 0 in the
    /// polar night.
    pub fn day_length(&self) -> f64 {
        match *self {
            DayTimes::Normal {
                sunrise, sunset, ..
            } => sunset - sunrise,
            DayTimes::PolarDay { .. } => 24.0,
            DayTimes::PolarNight { .. } => 0.0,
        }
    }
}

/// Sunrise, solar noon and sunset on `year-month-day` at `place`, with the
/// sun counted as up while its centre is above `horizon` degrees
/// ([`GEOMETRIC_HORIZON`] or [`ALMANAC_HORIZON`]).
///
/// Solar noon is when the hour angle is zero: 12:00 local mean time, less
/// the equation of time. Sunrise and sunset are the hour angle `H` either
/// side of it where the elevation equals the horizon:
/// `cos H = (sin h₀ − sin φ · sin δ) / (cos φ · cos δ)`, which for the
/// geometric horizon is the textbook `cos H = −tan φ · tan δ`. When the
/// right side is past ±1 the sun never sets or never rises.
pub fn day_times(
    year: i32,
    month: u32,
    day: u32,
    place: &Place,
    horizon: f64,
) -> Result<DayTimes, SkyError> {
    let horizon = in_range(
        horizon,
        -10.0,
        10.0,
        SkyError::InvalidParameter("horizon must be -10..=10 degrees"),
    )?;
    let midnight = UtcDateTime::new(year, month, day, 0.0)?.julian_day()?;
    // Estimate noon from longitude, then refine once with that moment's
    // equation of time and declination.
    let mut noon = 12.0 - place.mean_time_offset_hours();
    let mut declination = 0.0;
    for _ in 0..2 {
        let (d, eot) = declination_and_eot(midnight + noon / 24.0);
        declination = d;
        noon = 12.0 - place.mean_time_offset_hours() - eot / 60.0;
    }
    let (sp, cp) = sin_cos_deg(place.latitude);
    let (sd, cd) = sin_cos_deg(declination);
    let (sh0, _) = sin_cos_deg(horizon);
    let denom = cp * cd;
    let cos_h = if denom.abs() < 1e-12 {
        // At a pole the sun circles at one height all day.
        if sp * sd > sh0 {
            -2.0
        } else {
            2.0
        }
    } else {
        (sh0 - sp * sd) / denom
    };
    Ok(if cos_h <= -1.0 {
        DayTimes::PolarDay { solar_noon: noon }
    } else if cos_h >= 1.0 {
        DayTimes::PolarNight { solar_noon: noon }
    } else {
        let half = acos(cos_h).to_degrees() / 15.0;
        DayTimes::Normal {
            sunrise: noon - half,
            solar_noon: noon,
            sunset: noon + half,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn london() -> Place {
        Place::new(51.5, -0.13).unwrap()
    }

    /// The sun's elevation at solar noon on `month-day` 2025 at `place`.
    fn noon_elevation(month: u32, day: u32, place: &Place) -> f64 {
        let noon = day_times(2025, month, day, place, GEOMETRIC_HORIZON)
            .unwrap()
            .solar_noon();
        let when = UtcDateTime::new(2025, month, day, noon).unwrap();
        solar_position(&when, place).unwrap().elevation
    }

    /// J2000.0, the reference moment astronomers count from, is noon UTC on
    /// 1 January 2000 and has Julian day exactly 2451545.0; midnight that
    /// day is half a day earlier, 2451544.5, because Julian days start at
    /// noon.
    #[test]
    fn julian_day_of_j2000_is_2451545() {
        let noon = UtcDateTime::new(2000, 1, 1, 12.0).unwrap();
        assert_eq!(noon.julian_day().unwrap(), J2000);
        let midnight = UtcDateTime::new(2000, 1, 1, 0.0).unwrap();
        assert_eq!(midnight.julian_day().unwrap(), 2_451_544.5);
    }

    /// Meeus's worked Example 7.a: the launch of Sputnik 1, 1957 October 4
    /// at 19:26:24 UTC (October 4.81), is Julian day 2436116.31.
    #[test]
    fn julian_day_matches_meeus_example_7a() {
        let sputnik = UtcDateTime::new(1957, 10, 4, 0.81 * 24.0).unwrap();
        assert!((sputnik.julian_day().unwrap() - 2_436_116.31).abs() < 1e-6);
    }

    /// Dates that do not exist are refused: 29 February only exists in leap
    /// years (2024 yes, 2023 no, 1800/1900/2100/2200 no but 2000 yes by the
    /// 400-year rule), years must be within 1800..=2200, and there is no
    /// month 13 or hour 24.
    #[test]
    fn impossible_dates_are_refused() {
        assert!(UtcDateTime::new(2024, 2, 29, 0.0).is_ok());
        assert!(matches!(
            UtcDateTime::new(2023, 2, 29, 0.0),
            Err(SkyError::InvalidDate(_))
        ));
        assert!(is_leap_year(2000) && !is_leap_year(1900));
        assert!(!is_leap_year(1800) && !is_leap_year(2100) && !is_leap_year(2200));
        assert!(UtcDateTime::new(2000, 2, 29, 0.0).is_ok());
        assert!(UtcDateTime::new(1800, 2, 29, 0.0).is_err());
        assert!(UtcDateTime::new(2100, 2, 29, 0.0).is_err());
        assert!(UtcDateTime::new(2200, 2, 29, 0.0).is_err());
        assert_eq!(days_in_month(2025, 4), 30);
        assert!(UtcDateTime::new(2025, 13, 1, 0.0).is_err());
        assert!(UtcDateTime::new(2025, 4, 31, 0.0).is_err());
        assert!(UtcDateTime::new(2025, 1, 1, 24.0).is_err());
        assert!(UtcDateTime::new(2025, 1, 1, f64::NAN).is_err());
        assert!(UtcDateTime::new(1800, 1, 1, 0.0).is_ok());
        assert!(UtcDateTime::new(2100, 1, 1, 0.0).is_ok());
        assert!(UtcDateTime::new(2200, 12, 31, 23.5).is_ok());
        assert!(matches!(
            UtcDateTime::new(1799, 12, 31, 0.0),
            Err(SkyError::InvalidDate(_))
        ));
        assert!(matches!(
            UtcDateTime::new(2201, 1, 1, 0.0),
            Err(SkyError::InvalidDate(_))
        ));
    }

    /// A latitude past a pole or a longitude past the date line is not a
    /// place on the Earth, so it is refused.
    #[test]
    fn places_off_the_globe_are_refused() {
        assert!(matches!(
            Place::new(91.0, 0.0),
            Err(SkyError::InvalidPlace(_))
        ));
        assert!(Place::new(0.0, -181.0).is_err());
        assert!(Place::new(f64::NAN, 0.0).is_err());
        let p = Place::new(-33.87, 151.21).unwrap();
        assert_eq!((p.latitude(), p.longitude()), (-33.87, 151.21));
        // Sydney is 151.21° east: its mean time runs about 10 h 05 min
        // ahead of UTC.
        assert!((p.mean_time_offset_hours() - 10.080_666).abs() < 1e-5);
    }

    /// NREL's Solar Position Algorithm report (Reda & Andreas, 2008, Table
    /// A4.1) works one example by hand: Golden, Colorado (39.742476° N,
    /// 105.1786° W) on 17 October 2003 at 12:30:30 local time, which is
    /// 19:30:30 UTC. Its topocentric elevation before refraction is
    /// 39.888378° (zenith angle 50.111622°) and its azimuth 194.340241°.
    /// The NOAA method used here agrees to within 0.05°.
    #[test]
    fn noaa_reference_case_matches() {
        let golden = Place::new(39.742476, -105.1786).unwrap();
        let when = UtcDateTime::new(2003, 10, 17, 19.0 + 30.5 / 60.0).unwrap();
        let p = solar_position(&when, &golden).unwrap();
        assert!((p.elevation - 39.888378).abs() < 0.05, "{}", p.elevation);
        assert!((p.azimuth - 194.340241).abs() < 0.05, "{}", p.azimuth);
    }

    /// Asking by Julian day gives exactly the same answer as asking by
    /// calendar date, since the date is first turned into that Julian day;
    /// half a day later the hour angle has turned 180°.
    #[test]
    fn solar_position_by_julian_day_matches_by_date() {
        let place = london();
        let when = UtcDateTime::new(2025, 6, 21, 9.25).unwrap();
        let jd = when.julian_day().unwrap();
        assert_eq!(
            solar_position_jd(jd, &place),
            solar_position(&when, &place).unwrap()
        );
        let later = solar_position_jd(jd + 0.5, &place);
        let turned = wrap_360(later.hour_angle - solar_position_jd(jd, &place).hour_angle);
        assert!((turned - 180.0).abs() < 0.1, "{turned}");
    }

    /// At the March equinox the sun is overhead at the equator, so at solar
    /// noon on the equator it stands straight up: elevation 90°, within
    /// half a degree (the equinox fell at 09:01 UTC on 20 March 2025, a
    /// few hours before noon at Greenwich's longitude).
    #[test]
    fn equinox_noon_on_the_equator_is_overhead() {
        let equator = Place::new(0.0, 0.0).unwrap();
        let el = noon_elevation(3, 20, &equator);
        assert!((el - 90.0).abs() < 0.5, "{el}");
    }

    /// At London (51.5° N) on the June solstice the sun is 23.44° north of
    /// the equator, so its noon height is 90 − 51.5 + 23.44 = 61.94°.
    #[test]
    fn london_june_solstice_noon_elevation() {
        let el = noon_elevation(6, 21, &london());
        assert!((el - 61.94).abs() < 0.1, "{el}");
    }

    /// At the December solstice the sun is 23.44° south of the equator, so
    /// London's noon sun is only 90 − 51.5 − 23.44 = 15.06° high: the long
    /// shadows of winter.
    #[test]
    fn london_december_solstice_noon_elevation() {
        let el = noon_elevation(12, 21, &london());
        assert!((el - 15.06).abs() < 0.1, "{el}");
    }

    /// With no refraction, sunrise and sunset are where
    /// cos H = −tan φ · tan δ. For London in June that is
    /// cos H = −tan 51.5° · tan 23.44° = −0.545, so H = 123.0° and the day
    /// lasts 2 × 123.0 / 15 = 16.40 hours.
    #[test]
    fn london_june_solstice_day_length() {
        let times = day_times(2025, 6, 21, &london(), GEOMETRIC_HORIZON).unwrap();
        assert!(matches!(times, DayTimes::Normal { .. }));
        assert!((times.day_length() - 16.40).abs() < 0.05, "{times:?}");
    }

    /// Counting the sun as up while its top edge shows, lifted by
    /// refraction (the almanac horizon, −0.833°), adds about 8 minutes at
    /// each end of the day, so the almanac day is longer than the geometric
    /// one.
    #[test]
    fn almanac_day_is_longer_than_geometric_day() {
        let geometric = day_times(2025, 6, 21, &london(), GEOMETRIC_HORIZON).unwrap();
        let almanac = day_times(2025, 6, 21, &london(), ALMANAC_HORIZON).unwrap();
        let extra_minutes = (almanac.day_length() - geometric.day_length()) * 60.0;
        assert!((10.0..25.0).contains(&extra_minutes), "{extra_minutes}");
        assert!(day_times(2025, 6, 21, &london(), 11.0).is_err());
    }

    /// At the equinox the sun is over the equator, so it rises due east
    /// (azimuth 90°) everywhere. Here: at the equator's geometric sunrise.
    #[test]
    fn sun_rises_in_the_east_at_the_equinox() {
        let equator = Place::new(0.0, 0.0).unwrap();
        let DayTimes::Normal { sunrise, .. } =
            day_times(2025, 3, 20, &equator, GEOMETRIC_HORIZON).unwrap()
        else {
            panic!("the sun rises at the equator")
        };
        let when = UtcDateTime::new(2025, 3, 20, sunrise).unwrap();
        let p = solar_position(&when, &equator).unwrap();
        assert!((p.azimuth - 90.0).abs() < 1.0, "{}", p.azimuth);
        assert!(p.elevation.abs() < 0.1, "{}", p.elevation);
    }

    /// Tromsø is at 69.65° N, inside the Arctic Circle: in December
    /// cos H = −tan 69.65° · tan(−23.44°) = 1.17 > 1, so the sun never
    /// rises (polar night); in June the same sum is −1.17 and it never sets.
    #[test]
    fn tromso_has_polar_night_and_midnight_sun() {
        let tromso = Place::new(69.65, 18.96).unwrap();
        let winter = day_times(2025, 12, 21, &tromso, GEOMETRIC_HORIZON).unwrap();
        assert!(matches!(winter, DayTimes::PolarNight { .. }));
        assert_eq!(winter.day_length(), 0.0);
        let summer = day_times(2025, 6, 21, &tromso, GEOMETRIC_HORIZON).unwrap();
        assert!(matches!(summer, DayTimes::PolarDay { .. }));
        assert_eq!(summer.day_length(), 24.0);
        // Solar noon is about 12:00 − 18.96°/15 = 10:44 UTC either way.
        assert!((winter.solar_noon() - 10.74).abs() < 0.1);
    }

    /// Air lifts a sun on the horizon by about 29 arcminutes, roughly 0.48°
    /// (Sæmundsson: 1.02 / tan(10.3 / 5.11 degrees) arcminutes), a bit less
    /// than its own width; overhead there is almost none, and below −1°
    /// the formula is not used.
    #[test]
    fn refraction_lifts_a_horizon_sun_about_half_a_degree() {
        assert!(
            (refraction(0.0) - 0.483).abs() < 0.005,
            "{}",
            refraction(0.0)
        );
        assert!(refraction(90.0).abs() < 0.001);
        assert_eq!(refraction(-2.0), 0.0);
    }

    /// The direction toward the sun uses x east, y up, z south: a sun on
    /// the horizon due east is +x, one due north is −z, one overhead is +y.
    #[test]
    fn toward_points_at_the_sun() {
        let at = |elevation, azimuth| SolarPosition {
            elevation,
            apparent_elevation: elevation,
            azimuth,
            declination: 0.0,
            hour_angle: 0.0,
            equation_of_time: 0.0,
        };
        let east = at(0.0, 90.0).toward();
        assert!((east.x - 1.0).abs() < 1e-12 && east.y.abs() < 1e-12 && east.z.abs() < 1e-12);
        let north = at(0.0, 0.0).toward();
        assert!((north.z + 1.0).abs() < 1e-12);
        let up = at(90.0, 123.0).toward();
        assert!((up.y - 1.0).abs() < 1e-12);
    }

    /// The equation of time peaks near +16 minutes in early November (the
    /// sun is fast) and dips near −14 minutes in mid-February (slow).
    #[test]
    fn equation_of_time_has_its_textbook_extremes() {
        let greenwich = Place::new(51.48, 0.0).unwrap();
        let eot = |m, d| {
            let when = UtcDateTime::new(2025, m, d, 12.0).unwrap();
            solar_position(&when, &greenwich).unwrap().equation_of_time
        };
        assert!((eot(11, 3) - 16.4).abs() < 0.3, "{}", eot(11, 3));
        assert!((eot(2, 11) + 14.2).abs() < 0.3, "{}", eot(2, 11));
    }

    /// Meeus's example 25.a, 1992 October 13 at 0h: the Sun's mean
    /// longitude is 201.80720° (after folding), its mean anomaly
    /// 278.99397°, the orbit's eccentricity 0.016711668 and the equation of
    /// centre −1.89732°.
    #[test]
    fn sun_orbit_matches_meeus_example_25a() {
        let o = sun_orbit(crate::coords::julian_centuries(2_448_908.5));
        assert!((wrap_360(o.mean_longitude) - 201.807_20).abs() < 1e-5);
        assert!((wrap_360(o.mean_anomaly) - 278.993_97).abs() < 1e-5);
        assert!((o.eccentricity - 0.016_711_668).abs() < 1e-9);
        assert!((o.centre + 1.897_32).abs() < 1e-5);
    }

    /// Same example: the apparent longitude, after aberration and
    /// nutation, is 199.90895°, and the Sun is 0.99766 AU away, a little
    /// nearer than average as the Earth heads for its January perihelion.
    #[test]
    fn sun_apparent_longitude_and_distance_match_meeus_example_25a() {
        let o = sun_orbit(crate::coords::julian_centuries(2_448_908.5));
        assert!((wrap_360(o.apparent_longitude()) - 199.908_95).abs() < 1e-4);
        assert!((o.distance_au() - 0.997_66).abs() < 1e-5);
    }

    /// Over a year the Earth–Sun distance swings between about 0.983 AU at
    /// perihelion (early January) and 1.017 AU at aphelion (early July).
    #[test]
    fn sun_distance_swings_with_the_seasons() {
        let au = |month, day| {
            let jd = UtcDateTime::new(2025, month, day, 0.0)
                .unwrap()
                .julian_day()
                .unwrap();
            sun_orbit(crate::coords::julian_centuries(jd)).distance_au()
        };
        assert!((au(1, 4) - 0.9833).abs() < 0.001, "{}", au(1, 4));
        assert!((au(7, 3) - 1.0167).abs() < 0.001, "{}", au(7, 3));
    }
}
