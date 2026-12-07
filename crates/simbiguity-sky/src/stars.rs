//! The bright stars: where they are in tonight's sky, how bright and what
//! colour.
//!
//! The catalogue (`data/bright-stars.txt`) is every star of visual
//! magnitude 4.0 or brighter in the Yale Bright Star Catalogue, 518 of
//! them: about what the eye sees from a lit town. Each has a position on
//! the sky for the year 2000, a brightness and a colour index.
//!
//! Three things move a star from its catalogue place:
//!
//! - **Proper motion**: stars really move. Arcturus crosses 2.3″ a year,
//!   the Moon's width in eight centuries.
//! - **Precession**: the Earth's axis swings round a cone once every
//!   26 000 years, dragging the coordinate grid with it by 50″ a year.
//!   [`precess_from_j2000`] turns J2000 coordinates into those of the
//!   scene's date (Meeus chapter 21).
//! - **The Earth's turning**: sidereal time and the observer's place give
//!   altitude and azimuth ([`crate::coords`]).
//!
//! Magnitudes run backwards and logarithmically: 5 magnitudes is a factor
//! of 100 in brightness, so each magnitude is 2.512 times dimmer. Sirius
//! is −1.46, Polaris 2.0, the faintest stars a dark sky shows about 6.
//!
//! The **B−V colour index** is how much fainter a star is through a blue
//! filter than a yellow-green one. Hot blue stars have B−V near −0.3, the
//! Sun +0.65, red giants +1.5 or more. [`color_temperature`] turns it into
//! a temperature.

use alloc::vec::Vec;

use simbiguity_math::float::{asin, atan2};

use crate::coords::{
    equatorial_to_horizontal, greenwich_sidereal_time, julian_centuries, Equatorial, Horizontal,
};
use crate::error::SkyError;
use crate::sun::{sin_cos_deg, wrap_360, Place, J2000};

/// The bright-star catalogue as text: one star per line, `#` comments.
/// See the file's header for the fields and the source.
pub const CATALOG: &str = include_str!("../data/bright-stars.txt");

/// One star from the catalogue.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Star {
    /// Harvard Revised number, the catalogue's index.
    pub hr: u32,
    /// Proper name (Sirius) or Bayer/Flamsteed designation (Eps Phe).
    pub name: &'static str,
    /// Right ascension and declination at J2000.0, degrees.
    pub j2000: Equatorial,
    /// Visual magnitude.
    pub magnitude: f64,
    /// B−V colour index, if the catalogue gives one.
    pub b_minus_v: Option<f64>,
    /// Proper motion in right ascension (times cos δ), arcseconds a year.
    pub pm_ra: f64,
    /// Proper motion in declination, arcseconds a year.
    pub pm_dec: f64,
}

/// Reads a plain decimal like `-16.71611` (an optional sign, digits, and
/// at most one point followed by up to nine digits).
///
/// The catalogue only ever holds numbers of this shape, so this small
/// reader replaces the general float parser, which handles exponents,
/// infinities and arbitrary precision and would add tens of kilobytes to
/// every WASM build. The digits are gathered into an integer and divided
/// once by an exact power of ten, so the result is correctly rounded.
pub fn parse_decimal(text: &str) -> Option<f64> {
    const POW10: [f64; 10] = [1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9];
    let (negative, digits) = match text.as_bytes().first()? {
        b'-' => (true, &text[1..]),
        b'+' => (false, &text[1..]),
        _ => (false, text),
    };
    let (whole, frac) = digits.split_once('.').unwrap_or((digits, ""));
    if (whole.is_empty() && frac.is_empty()) || frac.len() >= POW10.len() || whole.len() > 9 {
        return None;
    }
    let mut n: u64 = 0;
    for b in whole.bytes().chain(frac.bytes()) {
        if !b.is_ascii_digit() {
            return None;
        }
        n = n * 10 + u64::from(b - b'0');
    }
    let value = n as f64 / POW10[frac.len()];
    Some(if negative { -value } else { value })
}

/// Reads one catalogue line (`hr ra dec vmag bv pm_ra pm_dec name…`).
fn parse_line(line: &'static str) -> Option<Star> {
    let mut fields = line.splitn(8, ' ');
    let mut next = || fields.next();
    let hr = next()?.parse().ok()?;
    let ra = parse_decimal(next()?)?;
    let dec = parse_decimal(next()?)?;
    let magnitude = parse_decimal(next()?)?;
    let bv = next()?;
    let b_minus_v = if bv == "-" {
        None
    } else {
        Some(parse_decimal(bv)?)
    };
    let pm_ra = parse_decimal(next()?)?;
    let pm_dec = parse_decimal(next()?)?;
    let name = next()?.trim();
    if name.is_empty() {
        return None;
    }
    Some(Star {
        hr,
        name,
        j2000: Equatorial {
            right_ascension: ra,
            declination: dec,
        },
        magnitude,
        b_minus_v,
        pm_ra,
        pm_dec,
    })
}

/// Parses catalogue text in the format of [`CATALOG`]. Blank lines and
/// lines starting with `#` are skipped; a malformed line is refused with
/// its (1-based) line number.
pub fn parse_catalog(text: &'static str) -> Result<Vec<Star>, SkyError> {
    let mut stars = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        stars.push(parse_line(line).ok_or(SkyError::InvalidCatalog(i + 1))?);
    }
    Ok(stars)
}

/// The built-in bright-star catalogue, brightest first.
pub fn bright_stars() -> Result<Vec<Star>, SkyError> {
    let mut stars = parse_catalog(CATALOG)?;
    stars.sort_by(|a, b| a.magnitude.total_cmp(&b.magnitude));
    Ok(stars)
}

/// Moves J2000.0 equatorial coordinates `eq` to the mean equator and
/// equinox of Julian day `jd` (Meeus 21.2 and 21.4, the rigorous method).
///
/// Precession is a rotation of the coordinate grid by three small angles
/// ζ, z and θ that grow with time: about 0.64°, 0.64° and 0.56° a century.
pub fn precess_from_j2000(eq: &Equatorial, jd: f64) -> Equatorial {
    let t = julian_centuries(jd);
    let arcsec = |a: f64, b: f64, c: f64| t * (a + t * (b + t * c)) / 3600.0;
    let zeta = arcsec(2306.2181, 0.301_88, 0.017_998);
    let z = arcsec(2306.2181, 1.094_68, 0.018_203);
    let theta = arcsec(2004.3109, -0.426_65, -0.041_833);
    let (sd0, cd0) = sin_cos_deg(eq.declination);
    let (sa, ca) = sin_cos_deg(eq.right_ascension + zeta);
    let (st, ct) = sin_cos_deg(theta);
    let a = cd0 * sa;
    let b = ct * cd0 * ca - st * sd0;
    let c = st * cd0 * ca + ct * sd0;
    Equatorial {
        right_ascension: wrap_360(atan2(a, b).to_degrees() + z),
        declination: asin(c.clamp(-1.0, 1.0)).to_degrees(),
    }
}

impl Star {
    /// The star's mean place at Julian day `jd`: catalogue position moved
    /// by its proper motion, then precessed to that date.
    pub fn position_at(&self, jd: f64) -> Equatorial {
        precess_from_j2000(&self.proper_motion_place((jd - J2000) / 365.25), jd)
    }

    /// The star's J2000 coordinates moved by `years` of proper motion, in
    /// a straight line (good for centuries). The motion in right ascension
    /// is catalogued as a distance on the sky, μα·cos δ, so it is divided
    /// by cos δ to become an angle of right ascension; at a pole, where
    /// that angle means nothing, it is left out.
    pub fn proper_motion_place(&self, years: f64) -> Equatorial {
        let (_, cd) = sin_cos_deg(self.j2000.declination);
        let ra = if cd.abs() > 1e-9 {
            self.j2000.right_ascension + self.pm_ra * years / 3600.0 / cd
        } else {
            self.j2000.right_ascension
        };
        Equatorial {
            right_ascension: ra,
            declination: (self.j2000.declination + self.pm_dec * years / 3600.0).clamp(-90.0, 90.0),
        }
    }

    /// Where the star is in the sky over `place` at Julian day `jd` (UT),
    /// before refraction.
    pub fn horizontal(&self, jd: f64, place: &Place) -> Horizontal {
        equatorial_to_horizontal(&self.position_at(jd), place, greenwich_sidereal_time(jd))
    }

    /// The star's colour temperature, kelvin, from its B−V index.
    pub fn color_temperature(&self) -> Option<f64> {
        self.b_minus_v.map(color_temperature)
    }
}

/// The colour temperature (kelvin) of a star with colour index
/// `b_minus_v`, by Ballesteros's formula (2012):
/// `T = 4600 K · (1 / (0.92·(B−V) + 1.7) + 1 / (0.92·(B−V) + 0.62))`.
///
/// It treats the star as a black body, which is close for most stars:
/// the Sun's 0.65 gives 5778 K, Vega's 0.00 about 10 000 K, Betelgeuse's
/// 1.85 about 3300 K. The index is held to −0.4..=2.0, the range real
/// stars span, so the formula's pole at −0.67 is never reached.
pub fn color_temperature(b_minus_v: f64) -> f64 {
    let bv = if b_minus_v.is_nan() {
        0.65
    } else {
        b_minus_v.clamp(-0.4, 2.0)
    };
    4600.0 * (1.0 / (0.92 * bv + 1.7) + 1.0 / (0.92 * bv + 0.62))
}

/// A star as seen from one place at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VisibleStar {
    /// The catalogue entry.
    pub star: Star,
    /// Where it is.
    pub horizontal: Horizontal,
}

/// The stars of `catalog` above the horizon at `place` at Julian day `jd`,
/// in catalogue order. Sidereal time is worked out once for them all.
pub fn stars_above_horizon(catalog: &[Star], jd: f64, place: &Place) -> Vec<VisibleStar> {
    let gst = greenwich_sidereal_time(jd);
    catalog
        .iter()
        .filter_map(|star| {
            let horizontal = equatorial_to_horizontal(&star.position_at(jd), place, gst);
            (horizontal.altitude > 0.0).then_some(VisibleStar {
                star: *star,
                horizontal,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coords::wrap_180;
    use crate::sun::UtcDateTime;

    fn close(got: f64, want: f64, tol: f64) {
        assert!((got - want).abs() <= tol, "got {got}, want {want} ± {tol}");
    }

    fn london() -> Place {
        Place::new(51.5, -0.13).unwrap()
    }

    /// 2025 December 4 at 22:00 UTC, the moment of the almanac checks.
    fn almanac_night() -> f64 {
        UtcDateTime::new(2025, 12, 4, 22.0)
            .unwrap()
            .julian_day()
            .unwrap()
    }

    fn star(name: &str) -> Star {
        let stars = bright_stars().unwrap();
        *stars.iter().find(|s| s.name == name).unwrap()
    }

    /// The Sun's colour index, B−V = 0.65, gives 5778 K by Ballesteros's
    /// formula: the Sun's measured surface temperature.
    #[test]
    fn sun_colour_temperature_from_b_minus_v() {
        close(color_temperature(0.65), 5778.0, 50.0);
    }

    /// Bluer stars are hotter: Vega (0.00) is about 10 100 K, Betelgeuse
    /// (1.85) about 3300 K; an index past the range real stars span is held
    /// to its edge, and a missing (NaN) index reads as the Sun's.
    #[test]
    fn colour_temperature_across_the_range_of_stars() {
        close(color_temperature(0.0), 10_125.0, 10.0);
        close(color_temperature(1.85), 3_333.0, 10.0);
        assert_eq!(color_temperature(-1.0), color_temperature(-0.4));
        assert_eq!(color_temperature(5.0), color_temperature(2.0));
        assert_eq!(color_temperature(f64::NAN), color_temperature(0.65));
        assert!(color_temperature(-0.3) > color_temperature(0.3));
    }

    /// A catalogue star's colour temperature comes from its B−V; one with
    /// no B−V has none (HR 4826, the fainter twin of Porrima, whose
    /// colour was never measured apart from its companion's).
    #[test]
    fn star_colour_temperature_needs_a_colour_index() {
        let vega = star("Vega");
        close(vega.color_temperature().unwrap(), 10_125.0, 10.0);
        let stars = bright_stars().unwrap();
        let twin = stars.iter().find(|s| s.hr == 4826).unwrap();
        assert_eq!(twin.color_temperature(), None);
    }

    /// The small decimal reader handles every number shape in the
    /// catalogue exactly as the full float parser would.
    #[test]
    fn parse_decimal_reads_plain_decimals() {
        assert_eq!(parse_decimal("-16.71611"), Some(-16.71611));
        assert_eq!(parse_decimal("101.28708"), Some(101.28708));
        assert_eq!(parse_decimal("+3"), Some(3.0));
        assert_eq!(parse_decimal("12."), Some(12.0));
        assert_eq!(parse_decimal(".5"), Some(0.5));
        assert_eq!(parse_decimal("0.000000001"), Some(1e-9));
    }

    /// Anything outside that shape is refused rather than misread: an
    /// empty string, a lone sign or point, an exponent, a second point,
    /// ten decimal places.
    #[test]
    fn parse_decimal_refuses_anything_else() {
        assert_eq!(parse_decimal(""), None);
        assert_eq!(parse_decimal("-"), None);
        assert_eq!(parse_decimal("."), None);
        assert_eq!(parse_decimal("1e5"), None);
        assert_eq!(parse_decimal("1.2.3"), None);
        assert_eq!(parse_decimal("0.0000000001"), None);
        assert_eq!(parse_decimal("1234567890"), None);
    }

    /// One line becomes one star, its name running to the end of the line
    /// spaces and all; a "-" colour index means none was measured.
    #[test]
    fn parse_line_reads_every_field() {
        let s = parse_line("2890 113.65000 31.88861 2.88 0.04 -0.172 -0.099 Castor B").unwrap();
        assert_eq!(s.hr, 2890);
        assert_eq!(s.name, "Castor B");
        assert_eq!(s.j2000.right_ascension, 113.65);
        assert_eq!(s.j2000.declination, 31.88861);
        assert_eq!(s.magnitude, 2.88);
        assert_eq!(s.b_minus_v, Some(0.04));
        assert_eq!(s.pm_ra, -0.172);
        assert_eq!(s.pm_dec, -0.099);
        let p = parse_line("4826 190.41500 -1.44944 3.68 - -0.565 0.012 Porrima").unwrap();
        assert_eq!(p.b_minus_v, None);
        assert_eq!(
            parse_line("4826 190.41500 -1.44944 3.68 - -0.565 0.012 "),
            None
        );
        assert_eq!(
            parse_line("4826 190.41500 x 3.68 - -0.565 0.012 Porrima"),
            None
        );
        assert_eq!(parse_line("4826 190.41500"), None);
    }

    /// The parser skips comments and blank lines, and names the line
    /// number of the first line it cannot read.
    #[test]
    fn parse_catalog_skips_comments_and_reports_bad_lines() {
        let good = "# header\n\n7001 279.23458 38.78361 0.03 0.00 0.202 0.286 Vega\n";
        let stars = parse_catalog(good).unwrap();
        assert_eq!(stars.len(), 1);
        assert_eq!(stars[0].name, "Vega");
        let bad = "# header\n7001 279.23458 38.78361 0.03 0.00 0.202 0.286 Vega\nnonsense\n";
        assert_eq!(parse_catalog(bad), Err(SkyError::InvalidCatalog(3)));
        assert_eq!(parse_catalog("").unwrap().len(), 0);
    }

    /// The built-in catalogue holds all 518 stars of magnitude 4.0 or
    /// brighter, sorted brightest first: Sirius at −1.46 leads.
    #[test]
    fn the_bright_star_catalogue() {
        let stars = bright_stars().unwrap();
        assert_eq!(stars.len(), 518);
        assert_eq!(stars[0].name, "Sirius");
        assert!(stars.windows(2).all(|w| w[0].magnitude <= w[1].magnitude));
        assert!(stars.iter().all(|s| s.magnitude <= 4.0));
        assert_eq!(stars.iter().filter(|s| s.b_minus_v.is_none()).count(), 2);
    }

    /// Meeus's example 21.b: θ Persei, at right ascension 41.054063° and
    /// declination 49.227750° for J2000 (proper motion already applied),
    /// precesses to 41.547214° and 49.348483° by 2028 November 13.19.
    #[test]
    fn precession_matches_meeus_example_21b() {
        let at_2000 = Equatorial {
            right_ascension: 41.054_063,
            declination: 49.227_750,
        };
        let moved = precess_from_j2000(&at_2000, 2_462_088.69);
        close(moved.right_ascension, 41.547_214, 1e-5);
        close(moved.declination, 49.348_483, 1e-5);
        // At J2000 itself there is nothing to precess.
        let same = precess_from_j2000(&at_2000, J2000);
        close(same.right_ascension, 41.054_063, 1e-12);
        close(same.declination, 49.227_750, 1e-12);
    }

    /// Proper motion is a straight line: Sirius, moving 1.205″ a year
    /// south, is 120.5″ further south after a century; at J2000 nothing
    /// has moved. A star exactly at a pole keeps its right ascension.
    #[test]
    fn proper_motion_moves_stars_in_a_straight_line() {
        let sirius = star("Sirius");
        let later = sirius.proper_motion_place(100.0);
        close(
            later.declination,
            sirius.j2000.declination - 120.5 / 3600.0,
            1e-9,
        );
        assert_eq!(sirius.proper_motion_place(0.0), sirius.j2000);
        let pole = Star {
            j2000: Equatorial {
                right_ascension: 10.0,
                declination: 90.0,
            },
            ..sirius
        };
        let p = pole.proper_motion_place(100.0);
        assert_eq!(p.right_ascension, 10.0);
        assert!(p.declination <= 90.0);
        assert_eq!(sirius.position_at(J2000), sirius.j2000);
    }

    /// The US Naval Observatory's almanac for London at 22:00 UTC on
    /// 4 December 2025: Sirius 5.314° high at bearing 125.584°, Vega
    /// 12.503° at 318.802°, Betelgeuse 32.349° at 123.432° and Polaris
    /// 52.123° at 0.053°. Ours agree within a twentieth of a degree.
    #[test]
    fn star_altitudes_match_the_usno_almanac() {
        let jd = almanac_night();
        for (name, alt, az) in [
            ("Sirius", 5.314_174, 125.583_832),
            ("Vega", 12.503_392, 318.801_881),
            ("Betelgeuse", 32.349_082, 123.431_876),
            ("Polaris", 52.123_324, 0.052_714),
        ] {
            let h = star(name).horizontal(jd, &london());
            close(h.altitude, alt, 0.05);
            close(wrap_180(h.azimuth - az), 0.0, 0.1);
        }
    }

    /// Only stars above the horizon are listed: from London, Polaris is
    /// always up and Canopus (52.7° S) never rises.
    #[test]
    fn only_risen_stars_are_listed() {
        let stars = bright_stars().unwrap();
        let up = stars_above_horizon(&stars, almanac_night(), &london());
        assert!(!up.is_empty() && up.len() < stars.len());
        assert!(up.iter().all(|v| v.horizontal.altitude > 0.0));
        assert!(up.iter().any(|v| v.star.name == "Polaris"));
        assert!(!up.iter().any(|v| v.star.name == "Canopus"));
        assert!(stars_above_horizon(&[], almanac_night(), &london()).is_empty());
    }
}
