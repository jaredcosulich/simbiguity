//! The coordinate systems astronomers use, and how to turn one into the
//! next, ending at "how high and which way" for someone standing on the
//! ground.
//!
//! - **Ecliptic** coordinates (longitude λ, latitude β) are measured along
//!   and away from the plane of the Earth's orbit. The Sun always has
//!   β = 0; the Moon strays up to about 5° either side. Orbital theories
//!   like the Moon's in [`crate::moon`] give their answers here.
//! - **Equatorial** coordinates (right ascension α, declination δ) are
//!   longitude and latitude projected onto the sky from the Earth's
//!   equator. Star catalogues use them, because a star's α and δ barely
//!   change from year to year. Tilting ecliptic coordinates by the
//!   *obliquity* ε (about 23.44°, the tilt of the Earth's axis) gives them.
//! - **Horizontal** coordinates (altitude, azimuth) are what an observer
//!   sees. The Earth turns under the sky once a *sidereal day*
//!   (23 h 56 min), so the *hour angle* H = sidereal time − α says how far
//!   past the meridian an object has turned, and spherical trigonometry
//!   gives its height and bearing.
//!
//! All angles here are degrees. Formulas follow Jean Meeus, *Astronomical
//! Algorithms* (2nd ed., 1998), chapters 12, 13 and 22.

use simbiguity_math::float::{asin, atan2, floor, sin_cos};

use crate::sun::{horizon_coordinates, sin_cos_deg, wrap_360, Place, DAYS_PER_CENTURY, J2000};

/// Julian centuries since J2000.0 at Julian day `jd`: the time variable of
/// every slowly-changing quantity below.
pub fn julian_centuries(jd: f64) -> f64 {
    (jd - J2000) / DAYS_PER_CENTURY
}

/// The mean obliquity of the ecliptic, degrees, `t` Julian centuries after
/// J2000 (Meeus 22.2): the tilt of the Earth's axis, 23°26′21.448″ in 2000
/// and shrinking by about 47″ a century.
pub fn mean_obliquity(t: f64) -> f64 {
    let arcsec = 21.448 - t * (46.8150 + t * (0.00059 - t * 0.001_813));
    23.0 + (26.0 + arcsec / 60.0) / 60.0
}

/// Nutation in longitude Δψ and in obliquity Δε, degrees, `t` Julian
/// centuries after J2000.
///
/// The Moon's pull on the Earth's equatorial bulge makes the axis nod with
/// an 18.6-year period, by up to 17″ in longitude and 9″ in tilt. This is
/// Meeus's short form (chapter 22), good to about 0.5″, using the longitude
/// of the Moon's ascending node Ω and the mean longitudes of the Sun (L)
/// and Moon (L′).
pub fn nutation(t: f64) -> (f64, f64) {
    let omega = 125.04452 - 1934.136261 * t;
    let l_sun = 280.4665 + 36000.7698 * t;
    let l_moon = 218.3165 + 481267.8813 * t;
    let (so, co) = sin_cos_deg(omega);
    let (s2l, c2l) = sin_cos_deg(2.0 * l_sun);
    let (s2m, c2m) = sin_cos_deg(2.0 * l_moon);
    let (s2o, c2o) = sin_cos_deg(2.0 * omega);
    let dpsi = -17.20 * so - 1.32 * s2l - 0.23 * s2m + 0.21 * s2o;
    let deps = 9.20 * co + 0.57 * c2l + 0.10 * c2m - 0.09 * c2o;
    (dpsi / 3600.0, deps / 3600.0)
}

/// Greenwich mean sidereal time, degrees, at Julian day `jd` (UT), Meeus
/// 12.4.
///
/// Sidereal time is the right ascension now crossing the Greenwich
/// meridian. It gains 3 min 56 s a day on the clock, because the Earth must
/// turn a little more than once to bring the Sun back round while it
/// moves along its orbit, but exactly once to bring a star back.
pub fn greenwich_sidereal_time(jd: f64) -> f64 {
    let t = julian_centuries(jd);
    wrap_360(
        280.460_618_37
            + 360.985_647_366_29 * (jd - J2000)
            + t * t * (0.000_387_933 - t / 38_710_000.0),
    )
}

/// A direction on the sky in equatorial coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Equatorial {
    /// Right ascension α, degrees, `0..360` (astronomers usually give it in
    /// hours: divide by 15).
    pub right_ascension: f64,
    /// Declination δ, degrees north of the celestial equator.
    pub declination: f64,
}

/// Ecliptic longitude `lambda` and latitude `beta` to equatorial
/// coordinates, with the axis tilted by `obliquity` (Meeus 13.3 and 13.4).
pub fn ecliptic_to_equatorial(lambda: f64, beta: f64, obliquity: f64) -> Equatorial {
    let (sl, cl) = sin_cos_deg(lambda);
    let (sb, cb) = sin_cos_deg(beta);
    let (se, ce) = sin_cos_deg(obliquity);
    let tb = sb / cb;
    let right_ascension = wrap_360(atan2(sl * ce - tb * se, cl).to_degrees());
    let declination = asin((sb * ce + cb * se * sl).clamp(-1.0, 1.0)).to_degrees();
    Equatorial {
        right_ascension,
        declination,
    }
}

/// A direction as seen from the ground.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Horizontal {
    /// Height above the horizon, degrees (negative below it), before
    /// refraction.
    pub altitude: f64,
    /// Compass bearing, degrees clockwise from north.
    pub azimuth: f64,
}

/// The local hour angle, degrees in `-180..180`, of right ascension `ra` at
/// `place` when Greenwich sidereal time is `gst`: how far west of the
/// meridian it has turned.
pub fn hour_angle(gst: f64, place: &Place, ra: f64) -> f64 {
    wrap_180(gst + place.longitude() - ra)
}

/// Greenwich *apparent* sidereal time, degrees, at Julian day `jd`: the
/// mean sidereal time plus the equation of the equinoxes Δψ·cos ε (Meeus
/// 12, end), with `dpsi` the nutation in longitude and `obliquity` the true
/// obliquity, both degrees. The nodding axis drags the equinox back and
/// forth along the equator by up to about a second of time.
pub fn apparent_sidereal_time(jd: f64, dpsi: f64, obliquity: f64) -> f64 {
    let (_, ce) = sin_cos_deg(obliquity);
    greenwich_sidereal_time(jd) + dpsi * ce
}

/// Where the equatorial direction `eq` is in the sky over `place` when
/// Greenwich sidereal time is `gst` degrees.
pub fn equatorial_to_horizontal(eq: &Equatorial, place: &Place, gst: f64) -> Horizontal {
    let h = hour_angle(gst, place, eq.right_ascension);
    let (altitude, azimuth) = horizon_coordinates(place.latitude(), eq.declination, h);
    Horizontal { altitude, azimuth }
}

/// The angle between two directions on the sky, degrees (the haversine
/// form, which stays accurate for small angles).
pub fn angular_separation(a: &Equatorial, b: &Equatorial) -> f64 {
    let (sd, _) = sin_cos_deg((b.declination - a.declination) / 2.0);
    let (sa, _) = sin_cos_deg((b.right_ascension - a.right_ascension) / 2.0);
    let (_, c1) = sin_cos_deg(a.declination);
    let (_, c2) = sin_cos_deg(b.declination);
    let h = (sd * sd + c1 * c2 * sa * sa).clamp(0.0, 1.0);
    2.0 * asin(simbiguity_math::float::sqrt(h)).to_degrees()
}

/// `deg` folded into `-180..180`.
pub fn wrap_180(deg: f64) -> f64 {
    let w = deg - 360.0 * floor((deg + 180.0) / 360.0);
    // floor can land exactly on the upper edge for tiny negative inputs.
    if w >= 180.0 {
        w - 360.0
    } else {
        w
    }
}

/// The unit direction toward altitude `altitude` and compass bearing
/// `azimuth` in the same y-up world as [`crate::SolarPosition::toward`]:
/// x east, z south.
pub fn toward(altitude: f64, azimuth: f64) -> simbiguity_math::Vec3 {
    let (se, ce) = sin_cos((altitude).to_radians());
    let (sa, ca) = sin_cos((azimuth).to_radians());
    simbiguity_math::Vec3::new(ce * sa, se, -ce * ca)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1987 April 10, 0h: the date of Meeus's examples 12.a and 22.a.
    const JD_1987_APRIL_10: f64 = 2_446_895.5;

    fn close(got: f64, want: f64, tol: f64) {
        assert!((got - want).abs() <= tol, "got {got}, want {want} ± {tol}");
    }

    /// J2000.0 itself is zero centuries, and 36 525 days later is exactly
    /// one: the slow clock every precession and orbit formula runs on.
    #[test]
    fn julian_centuries_count_from_j2000() {
        assert_eq!(julian_centuries(J2000), 0.0);
        assert_eq!(julian_centuries(J2000 + DAYS_PER_CENTURY), 1.0);
        assert_eq!(julian_centuries(J2000 - DAYS_PER_CENTURY / 2.0), -0.5);
    }

    /// The Earth's tilt was 23°26′21.448″ at J2000 and shrinks by about
    /// 47″ a century: Meeus's example 22.a gives 23°26′27.407″ for
    /// 1987 April 10.
    #[test]
    fn mean_obliquity_matches_meeus_example_22a() {
        close(
            mean_obliquity(0.0),
            23.0 + 26.0 / 60.0 + 21.448 / 3600.0,
            1e-12,
        );
        let t = julian_centuries(JD_1987_APRIL_10);
        close(
            mean_obliquity(t),
            23.0 + 26.0 / 60.0 + 27.407 / 3600.0,
            1e-6,
        );
        assert!(mean_obliquity(1.0) < mean_obliquity(0.0));
    }

    /// Meeus's example 22.a: on 1987 April 10 the axis's nod puts the
    /// equinox −3.788″ along the ecliptic and the tilt +9.443″ up. The
    /// short series used here is good to half an arcsecond.
    #[test]
    fn nutation_matches_meeus_example_22a() {
        let (dpsi, deps) = nutation(julian_centuries(JD_1987_APRIL_10));
        close(dpsi * 3600.0, -3.788, 0.5);
        close(deps * 3600.0, 9.443, 0.5);
    }

    /// Meeus's example 12.a: at 0h UT on 1987 April 10 the mean sidereal
    /// time at Greenwich is 13h10m46.3668s, that is 197.693195°.
    #[test]
    fn sidereal_time_matches_meeus_example_12a() {
        close(greenwich_sidereal_time(JD_1987_APRIL_10), 197.693_195, 1e-5);
    }

    /// The apparent sidereal time adds the equation of the equinoxes: in
    /// Meeus's example 12.a it is 13h10m46.1351s (197.692230°), 0.23 s
    /// behind the mean, because nutation drags the equinox west.
    #[test]
    fn apparent_sidereal_time_matches_meeus_example_12a() {
        let t = julian_centuries(JD_1987_APRIL_10);
        let (dpsi, deps) = nutation(t);
        let ast = apparent_sidereal_time(JD_1987_APRIL_10, dpsi, mean_obliquity(t) + deps);
        close(ast, 197.692_230, 2e-4);
        assert!(ast < greenwich_sidereal_time(JD_1987_APRIL_10));
        // With no nutation the two agree exactly.
        assert_eq!(
            apparent_sidereal_time(JD_1987_APRIL_10, 0.0, 23.44),
            greenwich_sidereal_time(JD_1987_APRIL_10)
        );
    }

    /// Meeus's example 13.a run backwards: Pollux at ecliptic longitude
    /// 113.215630° and latitude 6.684170°, with the axis tilted
    /// 23.4392911°, sits at right ascension 116.328942° and declination
    /// 28.026183°.
    #[test]
    fn ecliptic_to_equatorial_matches_meeus_example_13a() {
        let eq = ecliptic_to_equatorial(113.215_630, 6.684_170, 23.439_291_1);
        close(eq.right_ascension, 116.328_942, 1e-5);
        close(eq.declination, 28.026_183, 1e-5);
    }

    /// With no tilt the two systems are the same; and the June solstice
    /// point (longitude 90° on the ecliptic) is as far north as the tilt
    /// allows, at right ascension 6h.
    #[test]
    fn ecliptic_to_equatorial_simple_cases() {
        let flat = ecliptic_to_equatorial(40.0, 5.0, 0.0);
        close(flat.right_ascension, 40.0, 1e-12);
        close(flat.declination, 5.0, 1e-12);
        let solstice = ecliptic_to_equatorial(90.0, 0.0, 23.44);
        close(solstice.right_ascension, 90.0, 1e-9);
        close(solstice.declination, 23.44, 1e-9);
    }

    /// Meeus's example 13.b: Venus (α 347.3193°, δ −6.7199°) seen from the
    /// US Naval Observatory in Washington when the apparent sidereal time
    /// at Greenwich is 128.7378734° stands 15.1249° high, at compass
    /// bearing 248.0337° (Meeus's 68.0337° from south, plus 180°).
    #[test]
    fn equatorial_to_horizontal_matches_meeus_example_13b() {
        let washington = Place::new(38.921_389, -77.065_556).unwrap();
        let venus = Equatorial {
            right_ascension: 347.319_337_5,
            declination: -6.719_892,
        };
        let h = equatorial_to_horizontal(&venus, &washington, 128.737_873_4);
        close(h.altitude, 15.1249, 1e-3);
        close(h.azimuth, 248.0337, 1e-3);
    }

    /// The hour angle says how far past the meridian something has
    /// turned, folded to −180..180: a star whose right ascension equals
    /// the local sidereal time is due south (0); one 6h earlier has
    /// turned 90° west; one 6h later is still 90° east (−90).
    #[test]
    fn hour_angle_folds_to_plus_minus_180() {
        let greenwich = Place::new(51.48, 0.0).unwrap();
        assert_eq!(hour_angle(100.0, &greenwich, 100.0), 0.0);
        close(hour_angle(100.0, &greenwich, 10.0), 90.0, 1e-12);
        close(hour_angle(100.0, &greenwich, 190.0), -90.0, 1e-12);
        close(hour_angle(350.0, &greenwich, 10.0), -20.0, 1e-12);
        let east = Place::new(0.0, 30.0).unwrap();
        close(hour_angle(100.0, &east, 100.0), 30.0, 1e-12);
    }

    /// Meeus's example 17.a: Arcturus and Spica are 32.7930° apart. The
    /// separation is symmetric and zero from a star to itself.
    #[test]
    fn angular_separation_matches_meeus_example_17a() {
        let arcturus = Equatorial {
            right_ascension: 213.9154,
            declination: 19.1825,
        };
        let spica = Equatorial {
            right_ascension: 201.2983,
            declination: -11.1614,
        };
        close(angular_separation(&arcturus, &spica), 32.7930, 1e-3);
        close(angular_separation(&spica, &arcturus), 32.7930, 1e-3);
        assert_eq!(angular_separation(&spica, &spica), 0.0);
    }

    /// Angles fold into −180..180: 190° is −170°, −190° is 170°, 180°
    /// itself becomes −180°, and anything already in range is unchanged.
    #[test]
    fn wrap_180_folds_any_angle() {
        close(wrap_180(190.0), -170.0, 1e-12);
        close(wrap_180(-190.0), 170.0, 1e-12);
        assert_eq!(wrap_180(180.0), -180.0);
        assert_eq!(wrap_180(-180.0), -180.0);
        assert_eq!(wrap_180(45.0), 45.0);
        close(wrap_180(725.0), 5.0, 1e-12);
        assert!(wrap_180(-1e-17) < 180.0);
    }

    /// The direction vector uses the same y-up world as the sun: straight
    /// up is +y, due east on the horizon +x, due south +z, due north −z.
    #[test]
    fn toward_points_east_up_and_south() {
        let up = toward(90.0, 0.0);
        close(up.y, 1.0, 1e-12);
        let east = toward(0.0, 90.0);
        close(east.x, 1.0, 1e-12);
        close(east.y, 0.0, 1e-12);
        let south = toward(0.0, 180.0);
        close(south.z, 1.0, 1e-12);
        let north = toward(0.0, 0.0);
        close(north.z, -1.0, 1e-12);
    }
}
