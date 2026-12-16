//! Solar system physical constants and vendored JPL J2000 orbital elements.
//!
//! All quantities are in SI units (metres, seconds, radians, m³/s²):
//! - Astronomical unit: IAU 2012 Resolution B2 exact definition
//!   (`149_597_870_700 m`).
//! - Gravitational parameters (`GM`): JPL DE440 (Park et al., 2021, *AJ*
//!   161:105) and IAU 2015 nominal solar mass parameter.
//! - Planetary orbital elements at J2000.0 (Table 1, valid 1800–2050 AD):
//!   E. M. Standish & J. G. Williams, *"Keplerian Elements for Approximate
//!   Positions of the Major Planets"*, JPL Solar System Dynamics.

use core::f64::consts::PI;

use crate::kepler::{wrap_two_pi, Elements};

/// Astronomical unit, metres (IAU 2012 exact definition).
pub const AU: f64 = 1.495_978_707e11;

/// One SI day in seconds (`86 400 s`).
pub const DAY: f64 = 86_400.0;

/// One Julian year in seconds (`365.25 d`).
pub const JULIAN_YEAR: f64 = 365.25 * DAY;

/// One Julian century in seconds (`36 525 d`).
pub const JULIAN_CENTURY: f64 = 36_525.0 * DAY;

/// Julian date of the J2000.0 epoch (2000 Jan 1 12:00 TT).
pub const J2000_JD: f64 = 2_451_545.0;

/// CODATA 2018 Newtonian constant of gravitation `G` (`m³ / (kg·s²)`),
/// used only when converting `GM`-weighted invariants to SI Joules / kg·m²/s.
pub const G_NEWTON: f64 = 6.674_30e-11;

/// Solar gravitational parameter `GM☉` (`m³/s²`, JPL DE440 / IAU 2015).
pub const GM_SUN: f64 = 1.327_124_400_18e20;
/// Mercury gravitational parameter (`m³/s²`, JPL DE440).
pub const GM_MERCURY: f64 = 2.203_186_855_1e13;
/// Venus gravitational parameter (`m³/s²`, JPL DE440).
pub const GM_VENUS: f64 = 3.248_585_920_0e14;
/// Earth gravitational parameter (`m³/s²`, JPL DE440).
pub const GM_EARTH: f64 = 3.986_004_355_07e14;
/// Moon gravitational parameter (`m³/s²`, JPL DE440).
pub const GM_MOON: f64 = 4.902_800_118e12;
/// Earth–Moon barycentre gravitational parameter `GM⊕+☾` (`m³/s²`, JPL DE440).
pub const GM_EARTH_MOON: f64 = 4.035_032_356_25e14;
/// Mars system gravitational parameter (`m³/s²`, JPL DE440).
pub const GM_MARS: f64 = 4.282_837_581_6e13;
/// Jupiter system gravitational parameter (`m³/s²`, JPL DE440).
pub const GM_JUPITER: f64 = 1.267_127_641_0e17;
/// Saturn system gravitational parameter (`m³/s²`, JPL DE440).
pub const GM_SATURN: f64 = 3.794_058_484_18e16;
/// Uranus system gravitational parameter (`m³/s²`, JPL DE440).
pub const GM_URANUS: f64 = 5.794_556_400_0e15;
/// Neptune system gravitational parameter (`m³/s²`, JPL DE440).
pub const GM_NEPTUNE: f64 = 6.836_527_100_58e15;
/// Pluto–Charon system gravitational parameter (`m³/s²`, JPL DE440).
pub const GM_PLUTO: f64 = 9.755_000_000e11;

/// Solar photospheric radius, metres (IAU 2015 nominal).
pub const RADIUS_SUN: f64 = 6.957e8;
/// Mercury mean radius, metres.
pub const RADIUS_MERCURY: f64 = 2.439_7e6;
/// Venus mean radius, metres.
pub const RADIUS_VENUS: f64 = 6.051_8e6;
/// Earth mean radius, metres.
pub const RADIUS_EARTH: f64 = 6.371_0e6;
/// Mars mean radius, metres.
pub const RADIUS_MARS: f64 = 3.389_5e6;
/// Jupiter mean radius, metres.
pub const RADIUS_JUPITER: f64 = 6.991_1e7;
/// Saturn mean radius, metres.
pub const RADIUS_SATURN: f64 = 5.823_2e7;
/// Uranus mean radius, metres.
pub const RADIUS_URANUS: f64 = 2.536_2e7;
/// Neptune mean radius, metres.
pub const RADIUS_NEPTUNE: f64 = 2.462_2e7;
/// Pluto mean radius, metres.
pub const RADIUS_PLUTO: f64 = 1.188_3e6;

/// Named major planets (plus Pluto) in the vendored JPL J2000 table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Planet {
    /// Mercury.
    Mercury = 0,
    /// Venus.
    Venus = 1,
    /// Earth–Moon barycentre.
    Earth = 2,
    /// Mars.
    Mars = 3,
    /// Jupiter.
    Jupiter = 4,
    /// Saturn.
    Saturn = 5,
    /// Uranus.
    Uranus = 6,
    /// Neptune.
    Neptune = 7,
    /// Pluto.
    Pluto = 8,
}

impl Planet {
    /// Returns the JPL Table 1 J2000 record for this planet.
    pub const fn record(self) -> &'static PlanetElementsJ2000 {
        &JPL_J2000_PLANETS[self as usize]
    }
}

/// One row of the JPL Table 1 J2000 Keplerian element table (Standish & Williams,
/// valid 1800–2050 AD) together with DE440 `GM` and mean physical radius.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlanetElementsJ2000 {
    /// Common name.
    pub name: &'static str,
    /// Gravitational parameter `GM`, `m³/s²`.
    pub gm: f64,
    /// Mean physical radius, `m`.
    pub radius_m: f64,
    /// Semi-major axis at J2000, `AU`.
    pub a_au: f64,
    /// Semi-major axis rate, `AU / century`.
    pub a_dot: f64,
    /// Eccentricity at J2000 (dimensionless).
    pub e: f64,
    /// Eccentricity rate, `1 / century`.
    pub e_dot: f64,
    /// Inclination to J2000 ecliptic, `deg`.
    pub i_deg: f64,
    /// Inclination rate, `deg / century`.
    pub i_dot: f64,
    /// Mean longitude `L` at J2000, `deg`.
    pub l_deg: f64,
    /// Mean longitude rate, `deg / century`.
    pub l_dot: f64,
    /// Longitude of perihelion `ϖ` at J2000, `deg`.
    pub varpi_deg: f64,
    /// Longitude of perihelion rate, `deg / century`.
    pub varpi_dot: f64,
    /// Longitude of the ascending node `Ω` at J2000, `deg`.
    pub omega_deg: f64,
    /// Longitude of ascending node rate, `deg / century`.
    pub omega_dot: f64,
}

impl PlanetElementsJ2000 {
    /// Evaluates the Keplerian elements in SI units (metres, radians) at
    /// `centuries_past_j2000` Julian centuries from J2000.0.
    pub fn elements_at_centuries(&self, centuries_past_j2000: f64) -> Elements {
        let t = centuries_past_j2000;
        let deg = PI / 180.0;
        let a = (self.a_au + self.a_dot * t) * AU;
        let e = self.e + self.e_dot * t;
        let i = (self.i_deg + self.i_dot * t) * deg;
        let l = (self.l_deg + self.l_dot * t) * deg;
        let varpi = (self.varpi_deg + self.varpi_dot * t) * deg;
        let omega_asc = wrap_two_pi((self.omega_deg + self.omega_dot * t) * deg);
        let omega_peri = wrap_two_pi(varpi - omega_asc);
        let mean_anomaly = wrap_two_pi(l - varpi);
        Elements {
            a,
            e,
            i,
            omega_asc,
            omega_peri,
            mean_anomaly,
        }
    }

    /// Evaluates the Keplerian elements in SI units at J2000.0 (`t = 0`).
    pub fn elements_j2000(&self) -> Elements {
        self.elements_at_centuries(0.0)
    }
}

/// Vendored JPL Table 1 J2000 Keplerian elements and centennial rates
/// (E. M. Standish & J. G. Williams, valid 1800–2050 AD) for Mercury through Pluto.
pub const JPL_J2000_PLANETS: [PlanetElementsJ2000; 9] = [
    PlanetElementsJ2000 {
        name: "Mercury",
        gm: GM_MERCURY,
        radius_m: RADIUS_MERCURY,
        a_au: 0.387_099_27,
        a_dot: 0.000_000_37,
        e: 0.205_635_93,
        e_dot: 0.000_019_06,
        i_deg: 7.004_979_02,
        i_dot: -0.005_947_49,
        l_deg: 252.250_323_50,
        l_dot: 149_472.674_111_75,
        varpi_deg: 77.457_796_28,
        varpi_dot: 0.160_476_89,
        omega_deg: 48.330_765_93,
        omega_dot: -0.125_340_81,
    },
    PlanetElementsJ2000 {
        name: "Venus",
        gm: GM_VENUS,
        radius_m: RADIUS_VENUS,
        a_au: 0.723_335_66,
        a_dot: 0.000_003_90,
        e: 0.006_776_72,
        e_dot: -0.000_041_07,
        i_deg: 3.394_676_05,
        i_dot: -0.000_788_90,
        l_deg: 181.979_099_50,
        l_dot: 58_517.815_387_29,
        varpi_deg: 131.602_467_18,
        varpi_dot: 0.002_683_29,
        omega_deg: 76.679_842_55,
        omega_dot: -0.277_694_18,
    },
    PlanetElementsJ2000 {
        name: "Earth",
        gm: GM_EARTH_MOON,
        radius_m: RADIUS_EARTH,
        a_au: 1.000_002_61,
        a_dot: 0.000_005_62,
        e: 0.016_711_23,
        e_dot: -0.000_043_92,
        i_deg: -0.000_015_31,
        i_dot: -0.012_946_68,
        l_deg: 100.464_571_66,
        l_dot: 35_999.372_449_81,
        varpi_deg: 102.937_681_93,
        varpi_dot: 0.323_273_64,
        omega_deg: 0.0,
        omega_dot: 0.0,
    },
    PlanetElementsJ2000 {
        name: "Mars",
        gm: GM_MARS,
        radius_m: RADIUS_MARS,
        a_au: 1.523_710_34,
        a_dot: 0.000_018_47,
        e: 0.093_394_10,
        e_dot: 0.000_078_82,
        i_deg: 1.849_691_42,
        i_dot: -0.008_131_31,
        l_deg: -4.553_432_05,
        l_dot: 19_140.302_684_99,
        varpi_deg: -23.943_629_59,
        varpi_dot: 0.444_410_88,
        omega_deg: 49.559_538_91,
        omega_dot: -0.292_573_43,
    },
    PlanetElementsJ2000 {
        name: "Jupiter",
        gm: GM_JUPITER,
        radius_m: RADIUS_JUPITER,
        a_au: 5.202_887_00,
        a_dot: -0.000_116_07,
        e: 0.048_386_24,
        e_dot: -0.000_132_53,
        i_deg: 1.304_396_95,
        i_dot: -0.001_837_14,
        l_deg: 34.396_440_51,
        l_dot: 3_034.746_127_75,
        varpi_deg: 14.728_479_83,
        varpi_dot: 0.212_526_68,
        omega_deg: 100.473_909_09,
        omega_dot: 0.204_691_06,
    },
    PlanetElementsJ2000 {
        name: "Saturn",
        gm: GM_SATURN,
        radius_m: RADIUS_SATURN,
        a_au: 9.536_675_94,
        a_dot: -0.001_250_60,
        e: 0.053_861_79,
        e_dot: -0.000_509_91,
        i_deg: 2.485_991_87,
        i_dot: 0.001_936_09,
        l_deg: 49.954_244_23,
        l_dot: 1_222.493_622_01,
        varpi_deg: 92.598_878_31,
        varpi_dot: -0.418_972_16,
        omega_deg: 113.662_424_48,
        omega_dot: -0.288_677_94,
    },
    PlanetElementsJ2000 {
        name: "Uranus",
        gm: GM_URANUS,
        radius_m: RADIUS_URANUS,
        a_au: 19.189_164_64,
        a_dot: -0.001_961_76,
        e: 0.047_257_44,
        e_dot: -0.000_043_97,
        i_deg: 0.772_637_83,
        i_dot: -0.002_429_39,
        l_deg: 313.238_104_51,
        l_dot: 428.482_027_85,
        varpi_deg: 170.954_276_30,
        varpi_dot: 0.408_052_81,
        omega_deg: 74.016_925_03,
        omega_dot: 0.042_405_89,
    },
    PlanetElementsJ2000 {
        name: "Neptune",
        gm: GM_NEPTUNE,
        radius_m: RADIUS_NEPTUNE,
        a_au: 30.069_922_76,
        a_dot: 0.000_262_91,
        e: 0.008_590_48,
        e_dot: 0.000_051_05,
        i_deg: 1.770_043_47,
        i_dot: 0.000_353_72,
        l_deg: -55.120_029_69,
        l_dot: 218.459_453_25,
        varpi_deg: 44.964_762_27,
        varpi_dot: -0.322_414_64,
        omega_deg: 131.784_225_74,
        omega_dot: -0.005_086_64,
    },
    PlanetElementsJ2000 {
        name: "Pluto",
        gm: GM_PLUTO,
        radius_m: RADIUS_PLUTO,
        a_au: 39.482_116_75,
        a_dot: -0.000_315_96,
        e: 0.248_827_30,
        e_dot: 0.000_051_70,
        i_deg: 17.140_012_06,
        i_dot: 0.000_048_18,
        l_deg: 238.929_038_33,
        l_dot: 145.207_805_15,
        varpi_deg: 224.068_916_29,
        varpi_dot: -0.040_629_42,
        omega_deg: 110.303_936_84,
        omega_dot: -0.011_834_82,
    },
];
