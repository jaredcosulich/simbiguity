//! Ocean tides from the Moon and Sun: Newtonian equilibrium tides, spring and
//! neap modulation, and Schureman (1958) harmonic tide prediction.
//!
//! Two complementary levels of tidal physics live here:
//!
//! 1. **Equilibrium tide** ([`equilibrium_tide`], [`equilibrium_components_jd`]):
//!    from the second-degree Newtonian tidal potential of the Moon and Sun,
//!    `ζ(ψ) = (M_b / M_e) · (R_e / d)³ · R_e · (3 cos² ψ − 1) / 2`, where `ψ`
//!    is the geocentric zenith angle of the tide-generating body. This raises
//!    two equal bulges (sub-lunar and antipodal, ~0.357 m crest at mean lunar
//!    distance) plus a solar bulge ~0.46 times as large, immediately explaining
//!    why tides are largest at new and full moon (**spring**) and smallest at
//!    the quarters (**neap**), and why semidiurnal range shrinks toward high
//!    latitudes.
//! 2. **Harmonic prediction** ([`PortTides`], [`predict`], [`next_high_low`]):
//!    real coastlines distort and delay the equilibrium tide through basin
//!    resonances and shelf friction, but remain linear sums of cosines at the
//!    exact astronomical frequencies:
//!    `h(t) = Z₀ + Σ fᵢ Hᵢ cos(V₀ᵢ(t) + uᵢ(t) − gᵢ)`,
//!    where constituent speeds and equilibrium arguments `V₀ᵢ` reuse the
//!    astronomical angles from [`crate::moon::lunar_arguments`], and the
//!    18.6-year lunar nodal amplitude and phase corrections `(fᵢ, uᵢ)` follow
//!    Schureman (1958).
//!
//! Every function is pure, deterministic across native and WASM builds, and
//! cheap enough to call every frame to drive a sea-level boundary for
//! `simbiguity-waves` or a tidal estuary.

use alloc::vec::Vec;

use simbiguity_math::float::{acos, atan2, floor, sin_cos, sqrt};

use crate::coords::{
    apparent_sidereal_time, ecliptic_to_equatorial, hour_angle, julian_centuries, mean_obliquity,
    nutation, wrap_180,
};
use crate::error::SkyError;
use crate::moon::{
    lunar_arguments, moon_ecliptic, sun_ecliptic, AU_KM, EARTH_RADIUS_KM, MOON_MEAN_DISTANCE_KM,
};
use crate::sun::{sin_cos_deg, wrap_360, Place, UtcDateTime, DAYS_PER_CENTURY};

/// Ratio of the Moon's mass to the Earth's mass (IAU 2009 / JPL DE440).
pub const MOON_EARTH_MASS_RATIO: f64 = 1.0 / 81.300_568;

/// Ratio of the Sun's mass to the Earth's mass (IAU 2009).
pub const SUN_EARTH_MASS_RATIO: f64 = 332_946.048_7;

/// Hours in one Julian century (`36 525 × 24`).
const HOURS_PER_CENTURY: f64 = DAYS_PER_CENTURY * 24.0;

/// Mean obliquity of the ecliptic used in Schureman's nodal equations, degrees.
const SCHUREMAN_OBLIQUITY_DEG: f64 = 23.452;

/// Inclination of the Moon's orbit to the ecliptic, degrees (Schureman 1958).
const LUNAR_INCLINATION_DEG: f64 = 5.145;

/// Equilibrium tide height and lunar/solar geometry at a moment and place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EquilibriumTide {
    /// Lunar equilibrium sea-level displacement, metres.
    pub lunar_m: f64,
    /// Solar equilibrium sea-level displacement, metres.
    pub solar_m: f64,
    /// Combined lunar + solar equilibrium tide, metres.
    pub total_m: f64,
    /// Geocentric zenith angle of the Moon from `place`, degrees `0..=180`.
    pub lunar_zenith_deg: f64,
    /// Geocentric zenith angle of the Sun from `place`, degrees `0..=180`.
    pub solar_zenith_deg: f64,
    /// Ecliptic elongation of the Moon east of the Sun, degrees `0..360`
    /// (`0` new moon, `90` first quarter, `180` full moon, `270` last quarter).
    pub elongation_deg: f64,
    /// Earth–Moon centre-to-centre distance, km.
    pub moon_distance_km: f64,
}

/// Equilibrium tide height from one tide-generating body of mass ratio
/// `mass_ratio` (`M_body / M_earth`) at `distance_km` and zenith-angle cosine
/// `cos_zenith`, metres.
///
/// Evaluates `(M_b / M_e) · (R_e / d)³ · R_e · (3 cos² ψ − 1) / 2`.
pub fn equilibrium_tide_body(mass_ratio: f64, distance_km: f64, cos_zenith: f64) -> f64 {
    let ratio = EARTH_RADIUS_KM / distance_km;
    let amplitude_m = mass_ratio * ratio * ratio * ratio * (EARTH_RADIUS_KM * 1_000.0);
    amplitude_m * 0.5 * (3.0 * cos_zenith * cos_zenith - 1.0)
}

/// Mean-distance lunar equilibrium amplitude `(M_m / M_e) (R_e / d_m)³ R_e`,
/// metres (~0.357 m at the sub-lunar point).
pub fn mean_lunar_equilibrium_amplitude() -> f64 {
    equilibrium_tide_body(MOON_EARTH_MASS_RATIO, MOON_MEAN_DISTANCE_KM, 1.0)
}

/// Mean-distance solar equilibrium amplitude `(M_s / M_e) (R_e / d_s)³ R_e`,
/// metres (~0.165 m at the sub-solar point).
pub fn mean_solar_equilibrium_amplitude() -> f64 {
    equilibrium_tide_body(SUN_EARTH_MASS_RATIO, AU_KM, 1.0)
}

/// Cosine of the geocentric zenith angle for an equatorial body seen from
/// `place` at apparent Greenwich sidereal time `ast_deg`.
fn cos_zenith_angle(place: &Place, dec_deg: f64, ra_deg: f64, ast_deg: f64) -> f64 {
    let h_deg = hour_angle(ast_deg, place, ra_deg);
    let (s_lat, c_lat) = sin_cos_deg(place.latitude());
    let (s_dec, c_dec) = sin_cos_deg(dec_deg);
    let (_, c_h) = sin_cos_deg(h_deg);
    (s_lat * s_dec + c_lat * c_dec * c_h).clamp(-1.0, 1.0)
}

/// Lunar, solar and total equilibrium tide at Julian day `jd` and `place`.
pub fn equilibrium_components_jd(jd: f64, place: &Place) -> EquilibriumTide {
    let t = julian_centuries(jd);
    let (dpsi, deps) = nutation(t);
    let eps = mean_obliquity(t) + deps;
    let ast = apparent_sidereal_time(jd, dpsi, eps);

    let moon = moon_ecliptic(jd);
    let moon_lon_apparent = wrap_360(moon.longitude + dpsi);
    let moon_eq = ecliptic_to_equatorial(moon_lon_apparent, moon.latitude, eps);

    let (sun_lon, sun_dist_km) = sun_ecliptic(jd);
    let sun_eq = ecliptic_to_equatorial(sun_lon, 0.0, eps);

    let cos_z_moon = cos_zenith_angle(place, moon_eq.declination, moon_eq.right_ascension, ast);
    let cos_z_sun = cos_zenith_angle(place, sun_eq.declination, sun_eq.right_ascension, ast);

    let lunar_m = equilibrium_tide_body(MOON_EARTH_MASS_RATIO, moon.distance_km, cos_z_moon);
    let solar_m = equilibrium_tide_body(SUN_EARTH_MASS_RATIO, sun_dist_km, cos_z_sun);

    EquilibriumTide {
        lunar_m,
        solar_m,
        total_m: lunar_m + solar_m,
        lunar_zenith_deg: acos(cos_z_moon).to_degrees(),
        solar_zenith_deg: acos(cos_z_sun).to_degrees(),
        elongation_deg: wrap_360(moon_lon_apparent - sun_lon),
        moon_distance_km: moon.distance_km,
    }
}

/// Total Newtonian equilibrium tide height (lunar + solar) at Julian day `jd`
/// and `place`, metres.
pub fn equilibrium_tide_jd(jd: f64, place: &Place) -> f64 {
    equilibrium_components_jd(jd, place).total_m
}

/// Total Newtonian equilibrium tide height (lunar + solar) at `when` and
/// `place`, metres.
pub fn equilibrium_tide(when: &UtcDateTime, place: &Place) -> Result<f64, SkyError> {
    Ok(equilibrium_tide_jd(when.julian_day()?, place))
}

/// Standard harmonic tidal constituents (Doodson / Schureman / NOAA CO-OPS).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConstituentId {
    /// Principal lunar semidiurnal (12.4206 h).
    M2,
    /// Principal solar semidiurnal (12.0000 h).
    S2,
    /// Larger lunar elliptic semidiurnal (12.6583 h).
    N2,
    /// Luni-solar semidiurnal (11.9672 h).
    K2,
    /// Luni-solar diurnal (23.9345 h).
    K1,
    /// Principal lunar diurnal (25.8193 h).
    O1,
    /// Principal solar diurnal (24.0659 h).
    P1,
    /// Larger lunar elliptic diurnal (26.8684 h).
    Q1,
    /// Larger lunar evectional semidiurnal (12.6260 h).
    Nu2,
    /// Smaller lunar elliptic semidiurnal (12.1916 h).
    L2,
    /// Lunar elliptic semidiurnal second-order (12.9054 h).
    TwoN2,
    /// Variational semidiurnal (12.8718 h).
    Mu2,
    /// Larger solar elliptic semidiurnal (12.0164 h).
    T2,
    /// Smaller lunar elliptic diurnal (23.0985 h).
    J1,
    /// Lunar diurnal (22.3061 h).
    OO1,
    /// Solar diurnal (24.0000 h).
    S1,
    /// Shallow-water overtide of principal lunar (6.2103 h).
    M4,
    /// Shallow-water sixth-diurnal overtide of principal lunar (4.1402 h).
    M6,
    /// Shallow-water overtide of principal solar (6.0000 h).
    S4,
    /// Shallow-water quarter-diurnal compound tide of M2 and S2 (6.1033 h).
    MS4,
    /// Lunar fortnightly long-period constituent (327.86 h).
    Mf,
    /// Lunar monthly long-period constituent (661.31 h).
    Mm,
    /// Solar semiannual long-period constituent (4382.9 h).
    Ssa,
    /// Solar annual long-period constituent (8765.8 h).
    Sa,
}

/// Coefficients of `(T, s, h, p, p', phase_offset_deg)` defining a
/// constituent's Greenwich equilibrium argument `V₀` (Schureman 1958, Table 2)
/// where `T = 15° · UT_hours`, `s = L′`, `h = L′ − D`, `p = L′ − M′`,
/// `p′ = h − M`.
struct ConstituentSpec {
    c_t: f64,
    c_s: f64,
    c_h: f64,
    c_p: f64,
    c_pp: f64,
    offset_deg: f64,
}

impl ConstituentId {
    /// Short NOAA / IHO name (`"M2"`, `"S2"`, `"K1"`, …).
    pub fn code(self) -> &'static str {
        match self {
            ConstituentId::M2 => "M2",
            ConstituentId::S2 => "S2",
            ConstituentId::N2 => "N2",
            ConstituentId::K2 => "K2",
            ConstituentId::K1 => "K1",
            ConstituentId::O1 => "O1",
            ConstituentId::P1 => "P1",
            ConstituentId::Q1 => "Q1",
            ConstituentId::Nu2 => "Nu2",
            ConstituentId::L2 => "L2",
            ConstituentId::TwoN2 => "2N2",
            ConstituentId::Mu2 => "Mu2",
            ConstituentId::T2 => "T2",
            ConstituentId::J1 => "J1",
            ConstituentId::OO1 => "OO1",
            ConstituentId::S1 => "S1",
            ConstituentId::M4 => "M4",
            ConstituentId::M6 => "M6",
            ConstituentId::S4 => "S4",
            ConstituentId::MS4 => "MS4",
            ConstituentId::Mf => "Mf",
            ConstituentId::Mm => "Mm",
            ConstituentId::Ssa => "Ssa",
            ConstituentId::Sa => "Sa",
        }
    }

    fn spec(self) -> ConstituentSpec {
        use ConstituentId::*;
        match self {
            M2 => ConstituentSpec {
                c_t: 2.0,
                c_s: -2.0,
                c_h: 2.0,
                c_p: 0.0,
                c_pp: 0.0,
                offset_deg: 0.0,
            },
            S2 => ConstituentSpec {
                c_t: 2.0,
                c_s: 0.0,
                c_h: 0.0,
                c_p: 0.0,
                c_pp: 0.0,
                offset_deg: 0.0,
            },
            N2 => ConstituentSpec {
                c_t: 2.0,
                c_s: -3.0,
                c_h: 2.0,
                c_p: 1.0,
                c_pp: 0.0,
                offset_deg: 0.0,
            },
            K2 => ConstituentSpec {
                c_t: 2.0,
                c_s: 0.0,
                c_h: 2.0,
                c_p: 0.0,
                c_pp: 0.0,
                offset_deg: 0.0,
            },
            K1 => ConstituentSpec {
                c_t: 1.0,
                c_s: 0.0,
                c_h: 1.0,
                c_p: 0.0,
                c_pp: 0.0,
                offset_deg: 90.0,
            },
            O1 => ConstituentSpec {
                c_t: 1.0,
                c_s: -2.0,
                c_h: 1.0,
                c_p: 0.0,
                c_pp: 0.0,
                offset_deg: -90.0,
            },
            P1 => ConstituentSpec {
                c_t: 1.0,
                c_s: 0.0,
                c_h: -1.0,
                c_p: 0.0,
                c_pp: 0.0,
                offset_deg: -90.0,
            },
            Q1 => ConstituentSpec {
                c_t: 1.0,
                c_s: -3.0,
                c_h: 1.0,
                c_p: 1.0,
                c_pp: 0.0,
                offset_deg: -90.0,
            },
            Nu2 => ConstituentSpec {
                c_t: 2.0,
                c_s: -3.0,
                c_h: 4.0,
                c_p: -1.0,
                c_pp: 0.0,
                offset_deg: 0.0,
            },
            L2 => ConstituentSpec {
                c_t: 2.0,
                c_s: -1.0,
                c_h: 2.0,
                c_p: -1.0,
                c_pp: 0.0,
                offset_deg: 180.0,
            },
            TwoN2 => ConstituentSpec {
                c_t: 2.0,
                c_s: -4.0,
                c_h: 2.0,
                c_p: 2.0,
                c_pp: 0.0,
                offset_deg: 0.0,
            },
            Mu2 => ConstituentSpec {
                c_t: 2.0,
                c_s: -4.0,
                c_h: 4.0,
                c_p: 0.0,
                c_pp: 0.0,
                offset_deg: 0.0,
            },
            T2 => ConstituentSpec {
                c_t: 2.0,
                c_s: 0.0,
                c_h: -1.0,
                c_p: 0.0,
                c_pp: 1.0,
                offset_deg: 0.0,
            },
            J1 => ConstituentSpec {
                c_t: 1.0,
                c_s: 1.0,
                c_h: 1.0,
                c_p: -1.0,
                c_pp: 0.0,
                offset_deg: 90.0,
            },
            OO1 => ConstituentSpec {
                c_t: 1.0,
                c_s: 2.0,
                c_h: 1.0,
                c_p: 0.0,
                c_pp: 0.0,
                offset_deg: 90.0,
            },
            S1 => ConstituentSpec {
                c_t: 1.0,
                c_s: 0.0,
                c_h: 0.0,
                c_p: 0.0,
                c_pp: 0.0,
                offset_deg: 0.0,
            },
            M4 => ConstituentSpec {
                c_t: 4.0,
                c_s: -4.0,
                c_h: 4.0,
                c_p: 0.0,
                c_pp: 0.0,
                offset_deg: 0.0,
            },
            M6 => ConstituentSpec {
                c_t: 6.0,
                c_s: -6.0,
                c_h: 6.0,
                c_p: 0.0,
                c_pp: 0.0,
                offset_deg: 0.0,
            },
            S4 => ConstituentSpec {
                c_t: 4.0,
                c_s: 0.0,
                c_h: 0.0,
                c_p: 0.0,
                c_pp: 0.0,
                offset_deg: 0.0,
            },
            MS4 => ConstituentSpec {
                c_t: 4.0,
                c_s: -2.0,
                c_h: 2.0,
                c_p: 0.0,
                c_pp: 0.0,
                offset_deg: 0.0,
            },
            Mf => ConstituentSpec {
                c_t: 0.0,
                c_s: 2.0,
                c_h: 0.0,
                c_p: 0.0,
                c_pp: 0.0,
                offset_deg: 0.0,
            },
            Mm => ConstituentSpec {
                c_t: 0.0,
                c_s: 1.0,
                c_h: 0.0,
                c_p: -1.0,
                c_pp: 0.0,
                offset_deg: 0.0,
            },
            Ssa => ConstituentSpec {
                c_t: 0.0,
                c_s: 0.0,
                c_h: 2.0,
                c_p: 0.0,
                c_pp: 0.0,
                offset_deg: 0.0,
            },
            Sa => ConstituentSpec {
                c_t: 0.0,
                c_s: 0.0,
                c_h: 1.0,
                c_p: 0.0,
                c_pp: 0.0,
                offset_deg: 0.0,
            },
        }
    }
}

/// Fundamental astronomical angles `(s, h, p, n, pp)` in degrees derived from
/// [`lunar_arguments`] at Julian centuries `t` after J2000.
struct AstroAngles {
    s: f64,
    h: f64,
    p: f64,
    n: f64,
    pp: f64,
}

fn astro_angles(t: f64) -> AstroAngles {
    let args = lunar_arguments(t);
    let s = args.lp;
    let h = args.lp - args.d;
    let p = args.lp - args.mp;
    let n = args.lp - args.f;
    let pp = h - args.m;
    AstroAngles { s, h, p, n, pp }
}

/// Angular speed of constituent `id`, degrees per mean solar hour, computed
/// from the J2000 rates of [`lunar_arguments`] and Earth's mean solar rotation.
pub fn constituent_speed_deg_per_hour(id: ConstituentId) -> f64 {
    // Symmetric finite difference over ±1 day around J2000 extracts the exact
    // linear rates from `lunar_arguments` without duplicating its polynomials.
    let dt = 1.0 / DAYS_PER_CENTURY;
    let a0 = astro_angles(-dt);
    let a1 = astro_angles(dt);
    let ds = (a1.s - a0.s) / 48.0;
    let dh = (a1.h - a0.h) / 48.0;
    let dp = (a1.p - a0.p) / 48.0;
    let dpp = (a1.pp - a0.pp) / 48.0;
    let _ = HOURS_PER_CENTURY;
    let spec = id.spec();
    spec.c_t * 15.0 + spec.c_s * ds + spec.c_h * dh + spec.c_p * dp + spec.c_pp * dpp
}

/// Period of constituent `id`, hours (`360 / speed`).
pub fn constituent_period_hours(id: ConstituentId) -> f64 {
    360.0 / constituent_speed_deg_per_hour(id)
}

/// Greenwich equilibrium argument `V₀` of constituent `id` at Julian day `jd`,
/// degrees in `0..360` (Schureman 1958, Table 2).
pub fn equilibrium_argument_deg(id: ConstituentId, jd: f64) -> f64 {
    let t = julian_centuries(jd);
    let a = astro_angles(t);
    let ut_frac = (jd - 0.5) - floor(jd - 0.5);
    let t_deg = 360.0 * ut_frac;
    let spec = id.spec();
    wrap_360(
        spec.c_t * t_deg
            + spec.c_s * a.s
            + spec.c_h * a.h
            + spec.c_p * a.p
            + spec.c_pp * a.pp
            + spec.offset_deg,
    )
}

/// Schureman (1958) 18.6-year lunar nodal amplitude factor `f` and phase
/// correction `u` (degrees) for constituent `id` at Julian day `jd`.
pub fn nodal_correction(id: ConstituentId, jd: f64) -> (f64, f64) {
    let a = astro_angles(julian_centuries(jd));
    let n_deg = wrap_360(a.n);

    let (sw, cw) = sin_cos_deg(SCHUREMAN_OBLIQUITY_DEG);
    let (si, ci) = sin_cos_deg(LUNAR_INCLINATION_DEG);
    let (_, cn) = sin_cos_deg(n_deg);
    let cos_i = (cw * ci - sw * si * cn).clamp(-1.0, 1.0);
    let i_rad = acos(cos_i);
    let (sin_i, _) = sin_cos(i_rad);
    let (sin_half_i, cos_half_i) = sin_cos(0.5 * i_rad);
    let (sin_2i, _) = sin_cos(2.0 * i_rad);

    // Spherical triangle between vernal equinox, lunar node on ecliptic (N),
    // and lunar node on equator (Schureman eqs. 197, 202).
    let (s_half_n, c_half_n) = sin_cos_deg(0.5 * n_deg);
    let (s_diff, c_diff) = sin_cos_deg(0.5 * (SCHUREMAN_OBLIQUITY_DEG - LUNAR_INCLINATION_DEG));
    let (s_sum, c_sum) = sin_cos_deg(0.5 * (SCHUREMAN_OBLIQUITY_DEG + LUNAR_INCLINATION_DEG));
    let t1 = atan2(c_diff * s_half_n, c_sum * c_half_n);
    let t2 = atan2(s_diff * s_half_n, s_sum * c_half_n);
    let nu = (t1 - t2).to_degrees();
    let xi = wrap_180(n_deg - (t1 + t2).to_degrees());

    let cos_half_i2 = cos_half_i * cos_half_i;
    let f_m2 = (cos_half_i2 * cos_half_i2) / 0.915_44;
    let u_m2 = 2.0 * xi - 2.0 * nu;

    use ConstituentId::*;
    match id {
        M2 | N2 | Nu2 | Mu2 | TwoN2 | L2 => (f_m2, u_m2),
        M4 => (f_m2 * f_m2, 2.0 * u_m2),
        M6 => (f_m2 * f_m2 * f_m2, 3.0 * u_m2),
        MS4 => (f_m2, u_m2),
        O1 | Q1 => {
            let f = (sin_i * cos_half_i2) / 0.380_0;
            let u = 2.0 * xi - nu;
            (f, u)
        }
        K1 => {
            let (s_nu, c_nu) = sin_cos_deg(nu);
            let nu_p = atan2(sin_2i * s_nu, sin_2i * c_nu + 0.334_7).to_degrees();
            let f = sqrt(0.896_5 * sin_2i * sin_2i + 0.600_1 * sin_2i * c_nu + 0.100_6);
            (f, -nu_p)
        }
        K2 => {
            let (s_2nu, c_2nu) = sin_cos_deg(2.0 * nu);
            let s2 = sin_i * sin_i;
            let two_nu_pp = atan2(s2 * s_2nu, s2 * c_2nu + 0.072_7).to_degrees();
            let f = sqrt(19.044_4 * s2 * s2 + 2.770_2 * s2 * c_2nu + 0.098_1);
            (f, -two_nu_pp)
        }
        J1 => (sin_2i / 0.721_4, -nu),
        OO1 => ((sin_i * sin_half_i * sin_half_i) / 0.016_40, -2.0 * xi - nu),
        Mf => ((sin_i * sin_i) / 0.157_8, -2.0 * xi),
        Mm => (((2.0 / 3.0) - sin_i * sin_i) / 0.502_1, 0.0),
        S2 | P1 | S1 | T2 | S4 | Ssa | Sa => (1.0, 0.0),
    }
}

/// One harmonic constituent of a port's tide.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TidalConstituent {
    /// Astronomical constituent identity (speed, equilibrium argument, nodal rule).
    pub id: ConstituentId,
    /// Amplitude `H`, metres (non-negative).
    pub amplitude_m: f64,
    /// Greenwich phase lag `g` (UTC epoch), degrees `0..360`.
    pub phase_deg: f64,
}

impl TidalConstituent {
    /// Constructs and validates one tidal constituent.
    pub fn new(id: ConstituentId, amplitude_m: f64, phase_deg: f64) -> Result<Self, SkyError> {
        if !(amplitude_m.is_finite() && amplitude_m >= 0.0) {
            return Err(SkyError::InvalidParameter(
                "constituent amplitude must be finite and non-negative",
            ));
        }
        if !phase_deg.is_finite() {
            return Err(SkyError::InvalidParameter(
                "constituent phase must be finite",
            ));
        }
        Ok(Self {
            id,
            amplitude_m,
            phase_deg: wrap_360(phase_deg),
        })
    }
}

/// Harmonic tide model for a specific port or tide-gauge station.
#[derive(Debug, Clone, PartialEq)]
pub struct PortTides {
    /// Mean sea level `Z₀` above chart datum (e.g. MLLW), metres.
    pub datum_offset_m: f64,
    /// Geographic location of the station (used for astronomical context).
    pub place: Place,
    /// Harmonic constituents summed in [`predict`].
    pub constituents: Vec<TidalConstituent>,
}

impl PortTides {
    /// Builds a validated port tide model from chart-datum mean sea level
    /// `datum_offset_m`, `place`, and harmonic `constituents`.
    pub fn new(
        datum_offset_m: f64,
        place: Place,
        constituents: Vec<TidalConstituent>,
    ) -> Result<Self, SkyError> {
        if !datum_offset_m.is_finite() {
            return Err(SkyError::InvalidParameter("datum offset must be finite"));
        }
        if constituents.is_empty() {
            return Err(SkyError::InvalidParameter(
                "port tides need at least one constituent",
            ));
        }
        for c in &constituents {
            if !(c.amplitude_m.is_finite() && c.amplitude_m >= 0.0 && c.phase_deg.is_finite()) {
                return Err(SkyError::InvalidParameter(
                    "constituent amplitude and phase must be finite",
                ));
            }
        }
        Ok(Self {
            datum_offset_m,
            place,
            constituents,
        })
    }

    /// Amplitude of constituent `id` in metres, or `0.0` if absent.
    pub fn amplitude(&self, id: ConstituentId) -> f64 {
        self.constituents
            .iter()
            .find(|c| c.id == id)
            .map_or(0.0, |c| c.amplitude_m)
    }

    /// Courtier form number `F = (K1 + O1) / (M2 + S2)`:
    /// `< 0.25` semidiurnal, `0.25..1.5` mixed semidiurnal,
    /// `1.5..3.0` mixed diurnal, `> 3.0` diurnal.
    pub fn form_number(&self) -> f64 {
        let denom = self.amplitude(ConstituentId::M2) + self.amplitude(ConstituentId::S2);
        if denom <= 0.0 {
            return f64::INFINITY;
        }
        (self.amplitude(ConstituentId::K1) + self.amplitude(ConstituentId::O1)) / denom
    }
}

/// Predict sea level above chart datum at `port` and Julian day `jd`, metres:
/// `h(t) = Z₀ + Σ fᵢ Hᵢ cos(V₀ᵢ(t) + uᵢ(t) − gᵢ)`.
pub fn predict_jd(port: &PortTides, jd: f64) -> f64 {
    let mut height = port.datum_offset_m;
    for c in &port.constituents {
        let v0 = equilibrium_argument_deg(c.id, jd);
        let (f, u) = nodal_correction(c.id, jd);
        let (_, cos_arg) = sin_cos_deg(v0 + u - c.phase_deg);
        height += f * c.amplitude_m * cos_arg;
    }
    height
}

/// Predict sea level above chart datum at `port` and `when`, metres.
pub fn predict(port: &PortTides, when: &UtcDateTime) -> Result<f64, SkyError> {
    Ok(predict_jd(port, when.julian_day()?))
}

/// Whether a turning point of the tide curve is a high or low tide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TideExtremumKind {
    /// Local maximum of sea level.
    High,
    /// Local minimum of sea level.
    Low,
}

/// One predicted high or low tide turning point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TideExtremum {
    /// High or low water.
    pub kind: TideExtremumKind,
    /// UTC timestamp of the extremum.
    pub when: UtcDateTime,
    /// Julian day of the extremum.
    pub julian_day: f64,
    /// Sea level above chart datum at the extremum, metres.
    pub height_m: f64,
}

/// The next high tide and next low tide strictly after a starting moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NextTides {
    /// First high tide after the query time.
    pub next_high: TideExtremum,
    /// First low tide after the query time.
    pub next_low: TideExtremum,
}

/// Converts a Julian day back into a [`UtcDateTime`] (Meeus, chapter 7).
pub fn julian_day_to_utc(jd: f64) -> Result<UtcDateTime, SkyError> {
    if !jd.is_finite() {
        return Err(SkyError::InvalidDate("julian day must be finite"));
    }
    let shifted = jd + 0.5;
    let z = floor(shifted);
    let f = shifted - z;
    let a = if z < 2_299_161.0 {
        z
    } else {
        let alpha = floor((z - 1_867_216.25) / 36_524.25);
        z + 1.0 + alpha - floor(alpha / 4.0)
    };
    let b = a + 1524.0;
    let c = floor((b - 122.1) / 365.25);
    let d = floor(365.25 * c);
    let e = floor((b - d) / 30.6001);

    let day = (b - d - floor(30.6001 * e)) as u32;
    let month = if e < 14.0 {
        (e - 1.0) as u32
    } else {
        (e - 13.0) as u32
    };
    let year = if month > 2 {
        (c - 4716.0) as i32
    } else {
        (c - 4715.0) as i32
    };
    let hours = (f * 24.0).clamp(0.0, 23.999_999_999);
    UtcDateTime::new(year, month, day, hours)
}

/// Golden-section refinement of a local maximum (`is_high = true`) or local
/// minimum (`is_high = false`) of `predict_jd` inside `[a, b]`.
fn refine_extremum(port: &PortTides, mut a: f64, mut b: f64, is_high: bool) -> (f64, f64) {
    // 1 / phi ≈ 0.6180339887498949
    const INV_PHI: f64 = 0.618_033_988_749_894_9;
    let mut c = b - INV_PHI * (b - a);
    let mut d = a + INV_PHI * (b - a);
    let mut fc = predict_jd(port, c);
    let mut fd = predict_jd(port, d);
    // 40 iterations narrow a 30-minute bracket to < 1e-5 seconds.
    for _ in 0..40 {
        let pick_left = if is_high { fc > fd } else { fc < fd };
        if pick_left {
            b = d;
            d = c;
            fd = fc;
            c = b - INV_PHI * (b - a);
            fc = predict_jd(port, c);
        } else {
            a = c;
            c = d;
            fc = fd;
            d = a + INV_PHI * (b - a);
            fd = predict_jd(port, d);
        }
    }
    let mid = 0.5 * (a + b);
    (mid, predict_jd(port, mid))
}

/// Finds all high and low tide turning points at `port` within `span_hours`
/// starting from `start`, ordered chronologically.
pub fn high_low_in_range(
    port: &PortTides,
    start: &UtcDateTime,
    span_hours: f64,
) -> Result<Vec<TideExtremum>, SkyError> {
    if !(span_hours.is_finite() && span_hours > 0.0) {
        return Err(SkyError::InvalidParameter(
            "span_hours must be finite and positive",
        ));
    }
    let jd0 = start.julian_day()?;
    let jd_end = jd0 + span_hours / 24.0;
    // 15-minute coarse step resolves even M6 overtides (period 4.14 h).
    let step_days = 0.25 / 24.0;
    let steps = floor((jd_end - jd0) / step_days) as usize + 2;

    let mut out = Vec::new();
    let mut t_prev = jd0 - step_days;
    let mut t_curr = jd0;
    let mut h_prev = predict_jd(port, t_prev);
    let mut h_curr = predict_jd(port, t_curr);

    for i in 1..=steps {
        let t_next = jd0 + (i as f64) * step_days;
        let h_next = predict_jd(port, t_next);

        let is_max = h_curr >= h_prev && h_curr > h_next;
        let is_min = h_curr <= h_prev && h_curr < h_next;
        if is_max || is_min {
            let (t_ext, h_ext) = refine_extremum(port, t_prev, t_next, is_max);
            if t_ext > jd0 && t_ext <= jd_end {
                out.push(TideExtremum {
                    kind: if is_max {
                        TideExtremumKind::High
                    } else {
                        TideExtremumKind::Low
                    },
                    when: julian_day_to_utc(t_ext)?,
                    julian_day: t_ext,
                    height_m: h_ext,
                });
            }
        }
        t_prev = t_curr;
        h_prev = h_curr;
        t_curr = t_next;
        h_curr = h_next;
    }
    Ok(out)
}

/// Finds the next high tide and next low tide strictly after `when` at `port`.
///
/// Searches up to 48 hours ahead (enough for diurnal and mixed-diurnal coasts).
pub fn next_high_low(port: &PortTides, when: &UtcDateTime) -> Result<NextTides, SkyError> {
    let extrema = high_low_in_range(port, when, 48.0)?;
    let next_high = extrema
        .iter()
        .copied()
        .find(|e| e.kind == TideExtremumKind::High)
        .ok_or(SkyError::InvalidParameter(
            "no high tide found within 48 hours",
        ))?;
    let next_low = extrema
        .iter()
        .copied()
        .find(|e| e.kind == TideExtremumKind::Low)
        .ok_or(SkyError::InvalidParameter(
            "no low tide found within 48 hours",
        ))?;
    Ok(NextTides {
        next_high,
        next_low,
    })
}

/// Helper for building bundled station fixtures without panics.
fn station_fixture(
    datum_offset_m: f64,
    lat: f64,
    lon: f64,
    items: &[(ConstituentId, f64, f64)],
) -> PortTides {
    let place = Place::new(lat, lon)
        .ok()
        .unwrap_or_else(unreachable_safe_place);
    let constituents = items
        .iter()
        .map(|&(id, amplitude_m, phase_deg)| TidalConstituent {
            id,
            amplitude_m,
            phase_deg: wrap_360(phase_deg),
        })
        .collect();
    PortTides {
        datum_offset_m,
        place,
        constituents,
    }
}

/// Fallback valid place only used by static constructors if `Place::new` failed.
fn unreachable_safe_place() -> Place {
    // 0°N, 0°E is always valid; loop never runs more than once.
    match Place::new(0.0, 0.0) {
        Ok(p) => p,
        Err(_) => unreachable_safe_place(),
    }
}

/// Bundled NOAA CO-OPS harmonic constituents for **Boston, MA** (Station
/// `8443970`, 42.3539° N, 71.0503° W), referenced to MLLW (`Z₀ = 1.586 m`,
/// Greenwich phase lags in degrees UTC).
///
/// Classic **semidiurnal** Atlantic harbour (`F ≈ 0.16`): two nearly equal
/// high tides and two low tides every lunar day (~2.9 m mean range, > 3.4 m at
/// spring tides).
///
/// Source: NOAA CO-OPS Harmonic Constituents & Datums for Station 8443970
/// (Boston, MA, 2015–2019 vector average; MSL 2.660 m − MLLW 1.074 m = 1.586 m).
pub fn boston_station() -> PortTides {
    use ConstituentId::*;
    station_fixture(
        1.586,
        42.3539,
        -71.0503,
        &[
            (M2, 1.371, 109.2),
            (N2, 0.305, 76.7),
            (S2, 0.208, 146.2),
            (K1, 0.143, 205.6),
            (O1, 0.116, 187.1),
            (L2, 0.068, 160.4),
            (Nu2, 0.066, 84.0),
            (K2, 0.059, 146.1),
            (Sa, 0.049, 136.3),
            (P1, 0.047, 204.8),
            (TwoN2, 0.041, 53.7),
            (M6, 0.029, 281.3),
            (M4, 0.023, 29.0),
            (Ssa, 0.022, 97.5),
            (Q1, 0.019, 172.1),
            (T2, 0.018, 120.1),
            (Mu2, 0.010, 53.3),
            (J1, 0.010, 210.0),
        ],
    )
}

/// Bundled NOAA CO-OPS harmonic constituents for **Pensacola, FL** (Station
/// `8729840`, 30.4044° N, 87.2112° W), referenced to MLLW (`Z₀ = 0.228 m`,
/// Greenwich phase lags in degrees UTC).
///
/// Classic **diurnal** Gulf of Mexico coast (`F ≈ 8.9`): dominated by `K1` and
/// `O1`, producing one high tide and one low tide per lunar day.
///
/// Source: NOAA CO-OPS Harmonic Constituents for Station 8729840 (Pensacola, FL).
pub fn pensacola_station() -> PortTides {
    use ConstituentId::*;
    station_fixture(
        0.228,
        30.4044,
        -87.2112,
        &[
            (K1, 0.123, 35.1),
            (O1, 0.117, 24.4),
            (Sa, 0.092, 152.3),
            (Ssa, 0.042, 43.7),
            (P1, 0.039, 35.8),
            (Q1, 0.026, 16.0),
            (M2, 0.017, 120.7),
            (S2, 0.010, 131.6),
            (N2, 0.005, 114.2),
        ],
    )
}

/// Bundled NOAA CO-OPS harmonic constituents for **San Francisco, CA**
/// (Station `9414290`, 37.8063° N, 122.4659° W), referenced to MLLW
/// (`Z₀ = 0.967 m`, Greenwich phase lags in degrees UTC).
///
/// Classic **mixed semidiurnal** Pacific coast (`F ≈ 0.84`): two highs and two
/// lows each day with pronounced diurnal inequality between higher high water
/// and lower high water.
///
/// Source: NOAA CO-OPS Harmonic Constituents for Station 9414290 (San Francisco, CA).
pub fn san_francisco_station() -> PortTides {
    use ConstituentId::*;
    station_fixture(
        0.967,
        37.8063,
        -122.4659,
        &[
            (M2, 0.580, 330.4),
            (K1, 0.370, 220.4),
            (O1, 0.230, 203.8),
            (S2, 0.137, 336.1),
            (N2, 0.123, 303.7),
            (P1, 0.115, 217.6),
            (Sa, 0.047, 241.0),
            (Q1, 0.040, 196.7),
            (K2, 0.039, 329.8),
            (Ssa, 0.025, 272.2),
            (M4, 0.024, 108.8),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn close(got: f64, want: f64, tol: f64) {
        assert!(
            (got - want).abs() <= tol,
            "got {got:.6}, want {want:.6} ± {tol}"
        );
    }

    /// The Newtonian lunar equilibrium tide crest at the sub-lunar point at
    /// mean Earth–Moon distance equals `(M_m/M_e)(R_e/d)³ R_e ≈ 0.357 m`.
    #[test]
    fn lunar_equilibrium_tide_amplitude() {
        let amp = mean_lunar_equilibrium_amplitude();
        close(amp, 0.357, 0.005);

        // Antipodal point (cos ψ = -1) raises an identical bulge, while the
        // great circle 90° away (cos ψ = 0) drops to -half the crest.
        let antipodal = equilibrium_tide_body(MOON_EARTH_MASS_RATIO, MOON_MEAN_DISTANCE_KM, -1.0);
        let quadrature = equilibrium_tide_body(MOON_EARTH_MASS_RATIO, MOON_MEAN_DISTANCE_KM, 0.0);
        close(antipodal, amp, 1e-12);
        close(quadrature, -0.5 * amp, 1e-12);
    }

    /// At mean distances the Sun's tide-generating potential is about 0.459 of
    /// the Moon's, despite the Sun's vastly larger mass, because tidal force
    /// falls as distance cubed.
    #[test]
    fn solar_to_lunar_tide_ratio() {
        let ratio = mean_solar_equilibrium_amplitude() / mean_lunar_equilibrium_amplitude();
        close(ratio, 0.459, 0.01);
    }

    /// Spring tides (Moon and Sun aligned) have a tidal range about 2.70 times
    /// neap tides (Moon and Sun in quadrature): `(1 + 0.459) / (1 - 0.459)`.
    #[test]
    fn spring_neap_range_ratio() {
        let h_m = mean_lunar_equilibrium_amplitude();
        let h_s = mean_solar_equilibrium_amplitude();
        let spring_range = 1.5 * (h_m + h_s);
        let neap_range = 1.5 * (h_m - h_s);
        close(spring_range / neap_range, 2.70, 0.05);

        // Also check across an actual synodic month using equilibrium_tide_jd
        // at the equator: max daily range at spring vs min daily range at neap.
        let eq = Place::new(0.0, 0.0).unwrap();
        let start = UtcDateTime::new(2025, 3, 14, 0.0)
            .unwrap()
            .julian_day()
            .unwrap();
        let mut max_daily_range = 0.0_f64;
        let mut min_daily_range = f64::INFINITY;
        for day in 0..30 {
            let mut hi = f64::NEG_INFINITY;
            let mut lo = f64::INFINITY;
            for step in 0..48 {
                let jd = start + f64::from(day) + f64::from(step) / 48.0;
                let h = equilibrium_tide_jd(jd, &eq);
                if h > hi {
                    hi = h;
                }
                if h < lo {
                    lo = h;
                }
            }
            let r = hi - lo;
            if r > max_daily_range {
                max_daily_range = r;
            }
            if r < min_daily_range {
                min_daily_range = r;
            }
        }
        assert!(
            max_daily_range / min_daily_range > 2.1,
            "spring range {max_daily_range:.3} should greatly exceed neap range {min_daily_range:.3}"
        );
    }

    /// The beat period between M2 and S2 is half a synodic month, 14.765 days,
    /// pacing the spring-to-spring cycle.
    #[test]
    fn spring_neap_period() {
        let omega_s2 = constituent_speed_deg_per_hour(ConstituentId::S2);
        let omega_m2 = constituent_speed_deg_per_hour(ConstituentId::M2);
        let beat_days = (360.0 / (omega_s2 - omega_m2)) / 24.0;
        close(beat_days, 14.765, 0.01);
    }

    /// The principal lunar semidiurnal constituent M2 has a period of
    /// 12.4206 hours, derived directly from `lunar_arguments`.
    #[test]
    fn m2_period() {
        close(constituent_period_hours(ConstituentId::M2), 12.4206, 1e-4);
        close(constituent_period_hours(ConstituentId::S2), 12.0, 1e-6);
        close(constituent_period_hours(ConstituentId::K1), 23.9345, 5e-4);
        close(constituent_period_hours(ConstituentId::O1), 25.8193, 5e-4);
    }

    /// Harmonic prediction for the bundled Boston NOAA station (8443970) over
    /// a full 30-day month (July 2025) matches official published NOAA CO-OPS
    /// tide predictions (`datum=MLLW`, `time_zone=gmt`, 6-hourly) within 0.05 m RMS.
    #[test]
    fn station_prediction_matches_published() {
        // Official NOAA CO-OPS published tide predictions for Station 8443970
        // (Boston, MA), MLLW in metres, every 6 hours UTC from 2025-07-01 00:00
        // through 2025-07-30 18:00 (120 samples across a full synodic month).
        #[rustfmt::skip]
        const NOAA_BOSTON_JULY_2025_6H: [f64; 120] = [
            1.166, 2.121, 1.347, 1.640, 1.726, 1.502, 1.859, 1.207, 2.194, 1.015,
            2.221, 0.906, 2.543, 0.686, 2.432, 0.716, 2.761, 0.514, 2.484, 0.646,
            2.827, 0.536, 2.368, 0.746, 2.722, 0.776, 2.086, 1.017, 2.450, 1.173,
            1.683, 1.378, 2.071, 1.625, 1.252, 1.750, 1.669, 2.075, 0.865, 2.105,
            1.271, 2.502, 0.514, 2.427, 0.862, 2.874, 0.194, 2.688, 0.489, 3.136,
            -0.013, 2.842, 0.283, 3.212, 0.008, 2.836, 0.344, 3.039, 0.287, 2.632,
            0.667, 2.611, 0.761, 2.249, 1.187, 1.999, 1.346, 1.741, 1.826, 1.303,
            1.950, 1.166, 2.481, 0.633, 2.454, 0.627, 3.008, 0.158, 2.729, 0.305,
            3.267, 0.068, 2.681, 0.361, 3.162, 0.430, 2.295, 0.785, 2.699, 1.106,
            1.666, 1.407, 2.012, 1.871, 0.983, 2.035, 1.298, 2.540, 0.421, 2.543,
            0.706, 3.006, 0.061, 2.862, 0.316, 3.218, -0.063, 2.963, 0.192, 3.164,
            0.079, 2.851, 0.371, 2.864, 0.462, 2.552, 0.785, 2.377, 0.963, 2.134,
        ];

        let boston = boston_station();
        let start = UtcDateTime::new(2025, 7, 1, 0.0).unwrap();
        let jd_start = start.julian_day().unwrap();

        let mut sum_sq = 0.0;
        for (i, &published_m) in NOAA_BOSTON_JULY_2025_6H.iter().enumerate() {
            let jd = jd_start + (i as f64) * 6.0 / 24.0;
            let got = predict_jd(&boston, jd);
            let diff = got - published_m;
            sum_sq += diff * diff;
        }
        let rms = sqrt(sum_sq / (NOAA_BOSTON_JULY_2025_6H.len() as f64));
        assert!(
            rms <= 0.05,
            "Boston 30-day RMS vs published NOAA CO-OPS July 2025 = {rms:.5} m (> 0.05 m)"
        );

        // Verify Boston 8443970 semidiurnal count (~58 highs and ~58 lows over
        // 30 days) and mean range scaled by the 2025 nodal factor f(M2) ≈ 0.963.
        let extrema = high_low_in_range(&boston, &start, 30.0 * 24.0).unwrap();
        let highs: Vec<f64> = extrema
            .iter()
            .filter(|e| e.kind == TideExtremumKind::High)
            .map(|e| e.height_m)
            .collect();
        let lows: Vec<f64> = extrema
            .iter()
            .filter(|e| e.kind == TideExtremumKind::Low)
            .map(|e| e.height_m)
            .collect();
        assert!(highs.len() >= 56 && highs.len() <= 60);
        assert!(lows.len() >= 56 && lows.len() <= 60);
        let mean_high = highs.iter().sum::<f64>() / highs.len() as f64;
        let mean_low = lows.iter().sum::<f64>() / lows.len() as f64;
        let (f_m2_2025, _) = nodal_correction(ConstituentId::M2, jd_start + 15.0);
        close(mean_high - mean_low, 2.78 * f_m2_2025, 0.12);
    }

    /// Equilibrium tidal range is largest at the equator and shrinks sharply at
    /// high latitudes (`cos² φ` scaling) when the Moon is near the celestial equator.
    #[test]
    fn equilibrium_bulges_shrink_at_high_latitude() {
        let equator = Place::new(0.0, 0.0).unwrap();
        let high_lat = Place::new(65.0, 0.0).unwrap();
        // 2025-03-14: full moon near the celestial equator (δ_moon ≈ 0°).
        let jd0 = UtcDateTime::new(2025, 3, 14, 0.0)
            .unwrap()
            .julian_day()
            .unwrap();
        let range_at = |place: &Place| {
            let mut hi = f64::NEG_INFINITY;
            let mut lo = f64::INFINITY;
            for step in 0..48 {
                let h = equilibrium_tide_jd(jd0 + f64::from(step) / 48.0, place);
                if h > hi {
                    hi = h;
                }
                if h < lo {
                    lo = h;
                }
            }
            hi - lo
        };
        let eq_range = range_at(&equator);
        let hi_range = range_at(&high_lat);
        assert!(
            eq_range > 3.0 * hi_range,
            "equatorial range {eq_range:.3} m should exceed 3x high-lat range {hi_range:.3} m"
        );
    }

    /// Bundled stations span all three Courtier tidal regimes: semidiurnal
    /// (Boston), mixed semidiurnal (San Francisco) and diurnal (Pensacola).
    #[test]
    fn diurnal_vs_semidiurnal_coasts_differ_in_form_number_and_daily_count() {
        let boston = boston_station();
        let sf = san_francisco_station();
        let pensacola = pensacola_station();

        assert!(boston.form_number() < 0.25, "Boston is semidiurnal");
        assert!(
            sf.form_number() >= 0.25 && sf.form_number() <= 1.5,
            "San Francisco is mixed semidiurnal"
        );
        assert!(pensacola.form_number() > 3.0, "Pensacola is diurnal");

        let start = UtcDateTime::new(2025, 6, 15, 0.0).unwrap();
        let boston_highs = high_low_in_range(&boston, &start, 14.0 * 24.0)
            .unwrap()
            .into_iter()
            .filter(|e| e.kind == TideExtremumKind::High)
            .count();
        let pensacola_highs = high_low_in_range(&pensacola, &start, 14.0 * 24.0)
            .unwrap()
            .into_iter()
            .filter(|e| e.kind == TideExtremumKind::High)
            .count();
        assert!((26..=28).contains(&boston_highs));
        assert!((13..=15).contains(&pensacola_highs));
    }

    /// `next_high_low` returns strictly future turning points whose heights
    /// match `predict` and sit at genuine local maxima and minima.
    #[test]
    fn next_high_low_finds_refined_extrema() {
        let boston = boston_station();
        let start = UtcDateTime::new(2025, 7, 10, 6.0).unwrap();
        let jd_start = start.julian_day().unwrap();
        let next = next_high_low(&boston, &start).unwrap();

        assert!(next.next_high.julian_day > jd_start);
        assert!(next.next_low.julian_day > jd_start);
        assert!(next.next_high.height_m > next.next_low.height_m);

        // Derivative check: height 5 minutes either side must be lower for high
        // and higher for low.
        let eps_days = 5.0 / (24.0 * 60.0);
        let h_hi = predict_jd(&boston, next.next_high.julian_day);
        assert!(h_hi > predict_jd(&boston, next.next_high.julian_day - eps_days));
        assert!(h_hi > predict_jd(&boston, next.next_high.julian_day + eps_days));

        let h_lo = predict_jd(&boston, next.next_low.julian_day);
        assert!(h_lo < predict_jd(&boston, next.next_low.julian_day - eps_days));
        assert!(h_lo < predict_jd(&boston, next.next_low.julian_day + eps_days));

        // Round-trip `when` matches `julian_day` to within a second.
        close(
            next.next_high.when.julian_day().unwrap(),
            next.next_high.julian_day,
            1e-5,
        );
    }

    /// Schureman nodal factors stay within physical 18.6-year bounds and
    /// solar-only constituents remain unmodulated (`f = 1, u = 0`).
    #[test]
    fn nodal_corrections_match_schureman_bounds() {
        let jd_2025 = UtcDateTime::new(2025, 7, 1, 0.0)
            .unwrap()
            .julian_day()
            .unwrap();
        let (f_m2, u_m2) = nodal_correction(ConstituentId::M2, jd_2025);
        assert!(f_m2 > 0.96 && f_m2 < 1.045, "f(M2) = {f_m2}");
        assert!(u_m2.abs() < 3.0, "u(M2) = {u_m2}");

        let (f_k1, _) = nodal_correction(ConstituentId::K1, jd_2025);
        assert!(f_k1 > 0.87 && f_k1 < 1.13, "f(K1) = {f_k1}");

        assert_eq!(nodal_correction(ConstituentId::S2, jd_2025), (1.0, 0.0));
        assert_eq!(nodal_correction(ConstituentId::P1, jd_2025), (1.0, 0.0));

        // Direct check on equilibrium_argument_deg: S2 is 0 deg at 00:00 and
        // 12:00 UTC, and 180 deg at 06:00 UTC.
        let jd_midnight = UtcDateTime::new(2025, 7, 1, 0.0)
            .unwrap()
            .julian_day()
            .unwrap();
        let jd_six = UtcDateTime::new(2025, 7, 1, 6.0)
            .unwrap()
            .julian_day()
            .unwrap();
        close(
            equilibrium_argument_deg(ConstituentId::S2, jd_midnight),
            0.0,
            1e-6,
        );
        close(
            equilibrium_argument_deg(ConstituentId::S2, jd_six),
            180.0,
            1e-6,
        );
    }

    /// Invalid parameters (negative amplitude, NaN datum, empty constituents,
    /// non-positive span) return descriptive `SkyError` values.
    #[test]
    fn invalid_inputs_are_rejected() {
        let place = Place::new(42.0, -71.0).unwrap();
        assert!(TidalConstituent::new(ConstituentId::M2, -0.5, 0.0).is_err());
        assert!(TidalConstituent::new(ConstituentId::M2, 1.0, f64::NAN).is_err());
        assert!(PortTides::new(0.0, place, vec![]).is_err());
        assert!(PortTides::new(
            f64::NAN,
            place,
            vec![TidalConstituent::new(ConstituentId::M2, 1.0, 0.0).unwrap()]
        )
        .is_err());

        let boston = boston_station();
        let start = UtcDateTime::new(2025, 7, 1, 0.0).unwrap();
        assert!(high_low_in_range(&boston, &start, 0.0).is_err());
        assert!(high_low_in_range(&boston, &start, -5.0).is_err());
        assert!(julian_day_to_utc(f64::NAN).is_err());
    }

    /// `equilibrium_tide` and `equilibrium_components_jd` agree on the total
    /// sea-level displacement and expose consistent lunar/solar zenith geometry.
    #[test]
    fn equilibrium_tide_and_components_report_consistent_geometry() {
        let eq_place = Place::new(0.0, 0.0).unwrap();
        let when = UtcDateTime::new(2025, 3, 14, 12.0).unwrap();
        let jd = when.julian_day().unwrap();
        let total = equilibrium_tide(&when, &eq_place).unwrap();
        let comp = equilibrium_components_jd(jd, &eq_place);
        close(total, comp.total_m, 1e-12);
        close(comp.lunar_m + comp.solar_m, comp.total_m, 1e-12);
        assert!((0.0..=180.0).contains(&comp.lunar_zenith_deg));
        assert!((0.0..=180.0).contains(&comp.solar_zenith_deg));
        assert!((0.0..360.0).contains(&comp.elongation_deg));
    }

    /// `julian_day_to_utc` round-trips calendar dates across leap years and
    /// century boundaries to better than a millisecond.
    #[test]
    fn julian_day_round_trips_to_utc() {
        for &(y, m, d, h) in &[
            (2000, 1, 1, 12.0),
            (2024, 2, 29, 18.75),
            (2025, 7, 15, 0.5),
            (1999, 12, 31, 23.25),
        ] {
            let dt = UtcDateTime::new(y, m, d, h).unwrap();
            let jd = dt.julian_day().unwrap();
            let back = julian_day_to_utc(jd).unwrap();
            assert_eq!((back.year, back.month, back.day), (y, m, d));
            close(back.hours, h, 1e-7);
        }
    }
}
