//! Scene presets, competition layouts, camera framing, and `simbiguity-sky`
//! solar direction helpers for the botanical garden WASM bridge.

use std::vec::Vec;

use simbiguity_math::{float, Vec3};
use simbiguity_plants::{NeighbourCanopy, SpeciesKind};
use simbiguity_render::OrbitCamera;
use simbiguity_sky::{solar_position, Place, UtcDateTime};

/// Preset showcase scenes in the garden demo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneKind {
    /// An oak grown from a seedling over 50 years, alone in an open field.
    FieldOak = 0,
    /// The same oak seed grown over 50 years inside a crowded forest stand.
    CrowdedStand = 1,
    /// A silver birch scrubbed through the seasons (bud, green, yellow, bare).
    BirchSeasons = 2,
    /// A crimson autumn maple viewed against a low golden sun, leaves glowing.
    AutumnMaple = 3,
    /// A silver birch swaying gently in a summer breeze with twigs fluttering.
    BirchBreeze = 4,
    /// A storm comparing a flexible young sapling bent far over beside an old oak.
    StormSapling = 5,
    /// A grassy meadow with travelling wind gusts rolling across as waves.
    MeadowGusts = 6,
    /// An autumn maple shedding fluttering and tumbling leaves plus spinning samaras.
    AutumnFall = 7,
    /// A maple dropping autorotating samaras that spin far downwind across a field.
    SamaraDispersal = 8,
    /// A seedling's taproot growing straight down in uniform moist loam.
    RootTaproot = 9,
    /// Watering one side of the soil profile: roots curve toward the wet pocket.
    RootHydrotropism = 10,
    /// Drought below −1.5 MPa: uptake stops and leaves visibly wilt above ground.
    RootDrought = 11,
    /// Two neighbouring plants competing for moisture in the same soil field.
    RootCompetition = 12,
}

impl SceneKind {
    /// Decodes a numeric WASM scene code (`0..=12`).
    pub const fn from_code(code: u32) -> Option<SceneKind> {
        match code {
            0 => Some(SceneKind::FieldOak),
            1 => Some(SceneKind::CrowdedStand),
            2 => Some(SceneKind::BirchSeasons),
            3 => Some(SceneKind::AutumnMaple),
            4 => Some(SceneKind::BirchBreeze),
            5 => Some(SceneKind::StormSapling),
            6 => Some(SceneKind::MeadowGusts),
            7 => Some(SceneKind::AutumnFall),
            8 => Some(SceneKind::SamaraDispersal),
            9 => Some(SceneKind::RootTaproot),
            10 => Some(SceneKind::RootHydrotropism),
            11 => Some(SceneKind::RootDrought),
            12 => Some(SceneKind::RootCompetition),
            _ => None,
        }
    }

    /// Stable slug for URL hashes and readouts.
    pub const fn slug(self) -> &'static str {
        match self {
            SceneKind::FieldOak => "field-oak",
            SceneKind::CrowdedStand => "crowded-stand",
            SceneKind::BirchSeasons => "birch-seasons",
            SceneKind::AutumnMaple => "autumn-maple",
            SceneKind::BirchBreeze => "birch-breeze",
            SceneKind::StormSapling => "storm-sapling",
            SceneKind::MeadowGusts => "meadow-gusts",
            SceneKind::AutumnFall => "autumn-fall",
            SceneKind::SamaraDispersal => "samara-dispersal",
            SceneKind::RootTaproot => "root-taproot",
            SceneKind::RootHydrotropism => "root-hydrotropism",
            SceneKind::RootDrought => "root-drought",
            SceneKind::RootCompetition => "root-competition",
        }
    }

    pub(crate) const fn default_species(self) -> SpeciesKind {
        match self {
            SceneKind::FieldOak
            | SceneKind::CrowdedStand
            | SceneKind::StormSapling
            | SceneKind::RootTaproot
            | SceneKind::RootHydrotropism
            | SceneKind::RootDrought
            | SceneKind::RootCompetition => SpeciesKind::Oak,
            SceneKind::BirchSeasons | SceneKind::BirchBreeze | SceneKind::MeadowGusts => {
                SpeciesKind::Birch
            }
            SceneKind::AutumnMaple | SceneKind::AutumnFall | SceneKind::SamaraDispersal => {
                SpeciesKind::Maple
            }
        }
    }

    pub(crate) const fn default_age(self) -> u32 {
        match self {
            SceneKind::FieldOak | SceneKind::CrowdedStand | SceneKind::StormSapling => 50,
            SceneKind::BirchSeasons => 36,
            SceneKind::BirchBreeze => 34,
            SceneKind::AutumnMaple => 42,
            SceneKind::MeadowGusts => 32,
            SceneKind::AutumnFall => 30,
            SceneKind::SamaraDispersal => 28,
            SceneKind::RootTaproot => 3,
            SceneKind::RootHydrotropism => 10,
            SceneKind::RootDrought => 14,
            SceneKind::RootCompetition => 12,
        }
    }

    pub(crate) const fn default_competition(self) -> CompetitionMode {
        match self {
            SceneKind::CrowdedStand => CompetitionMode::Stand,
            SceneKind::RootCompetition => CompetitionMode::Pair,
            _ => CompetitionMode::Alone,
        }
    }

    pub(crate) const fn default_season(self) -> (f64, f64, f64) {
        // (day_of_year, temperature_c, sun_hour_utc)
        match self {
            SceneKind::FieldOak => (185.0, 22.0, 14.2),
            SceneKind::CrowdedStand => (185.0, 21.0, 13.8),
            SceneKind::BirchSeasons => (286.0, 10.0, 14.5),
            SceneKind::AutumnMaple => (288.0, 6.5, 16.0),
            SceneKind::BirchBreeze => (178.0, 21.0, 14.8),
            SceneKind::StormSapling => (195.0, 16.0, 15.2),
            SceneKind::MeadowGusts => (175.0, 22.0, 15.8),
            SceneKind::AutumnFall => (292.0, 7.5, 15.4),
            SceneKind::SamaraDispersal => (294.0, 8.5, 15.2),
            SceneKind::RootTaproot => (160.0, 20.0, 13.5),
            SceneKind::RootHydrotropism => (175.0, 22.0, 14.0),
            SceneKind::RootDrought => (210.0, 31.0, 14.5),
            SceneKind::RootCompetition => (185.0, 23.0, 14.0),
        }
    }

    /// Default underground root-and-soil preset for this scene.
    pub(crate) const fn default_root_mode(self) -> crate::roots_sim::RootMode {
        use crate::roots_sim::RootMode;
        match self {
            SceneKind::RootHydrotropism => RootMode::Hydrotropism,
            SceneKind::RootDrought => RootMode::Drought,
            SceneKind::RootCompetition => RootMode::Competition,
            _ => RootMode::Taproot,
        }
    }

    /// Default mean wind speed (m/s) for this preset scene.
    pub(crate) const fn default_wind_speed(self) -> f64 {
        match self {
            SceneKind::BirchBreeze => 5.5,
            SceneKind::StormSapling => 24.0,
            SceneKind::MeadowGusts => 7.5,
            SceneKind::SamaraDispersal => 4.5,
            _ => 0.0,
        }
    }

    /// Whether this scene places a 5-year sapling beside the focal tree for
    /// storm deflection comparison.
    pub(crate) const fn has_storm_sapling(self) -> bool {
        matches!(self, SceneKind::StormSapling)
    }

    /// Whether this scene simulates falling leaves and autorotating samaras.
    pub(crate) const fn has_falling_objects(self) -> bool {
        matches!(self, SceneKind::AutumnFall | SceneKind::SamaraDispersal)
    }
}

/// Competition layout around the focal tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompetitionMode {
    /// Open meadow: no neighbouring trees.
    Alone = 0,
    /// One competing tree planted closely beside the focal tree.
    Pair = 1,
    /// Full crowded stand: four surrounding neighbours competing for light.
    Stand = 2,
}

impl CompetitionMode {
    /// Decodes a numeric WASM competition mode (`0..=2`).
    pub const fn from_code(code: u32) -> Option<CompetitionMode> {
        match code {
            0 => Some(CompetitionMode::Alone),
            1 => Some(CompetitionMode::Pair),
            2 => Some(CompetitionMode::Stand),
            _ => None,
        }
    }

    /// Stable slug for URL hashes and readouts.
    pub const fn slug(self) -> &'static str {
        match self {
            CompetitionMode::Alone => "alone",
            CompetitionMode::Pair => "pair",
            CompetitionMode::Stand => "stand",
        }
    }
}

/// Species preset lookup from WASM numeric code (`0..=6`).
pub fn species_from_code(code: u32) -> Option<SpeciesKind> {
    match code {
        0 => Some(SpeciesKind::Oak),
        1 => Some(SpeciesKind::Birch),
        2 => Some(SpeciesKind::Maple),
        3 => Some(SpeciesKind::Pine),
        4 => Some(SpeciesKind::Apple),
        5 => Some(SpeciesKind::Hedge),
        6 => Some(SpeciesKind::Beech),
        _ => None,
    }
}

/// Converts a 1-based day of year (`1..=366`) to `(month, day)` in a non-leap year.
pub(crate) fn doy_to_month_day(doy: f64) -> (u32, u32) {
    const LENGTHS: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut rem = (float::round(doy) as i32).clamp(1, 365) as u32;
    for (i, &days) in LENGTHS.iter().enumerate() {
        if rem <= days {
            return (i as u32 + 1, rem);
        }
        rem -= days;
    }
    (12, 31)
}

/// Computes the physical solar direction and elevation/azimuth via
/// `simbiguity-sky::solar_position` at a temperate garden latitude (48° N, 0° E).
pub(crate) fn compute_sun(day_of_year: f64, hour_utc: f64) -> (Vec3, f64, f64) {
    let (month, day) = doy_to_month_day(day_of_year);
    let h = hour_utc.clamp(5.0, 20.0);
    let place = Place::new(48.0, 0.0).ok();
    let when = UtcDateTime::new(2025, month, day, h).ok();
    if let (Some(p), Some(w)) = (place, when) {
        if let Ok(pos) = solar_position(&w, &p) {
            let elev = pos.elevation.max(8.0);
            let el_rad = elev.to_radians();
            let az_rad = pos.azimuth.to_radians();
            let (se, ce) = float::sin_cos(el_rad);
            let (sa, ca) = float::sin_cos(az_rad);
            // x east, y up, z south (-z north), matching simbiguity-sky::coords::toward.
            let dir = Vec3::new(ce * sa, se, -ce * ca)
                .normalize()
                .unwrap_or(Vec3::new(0.4, 0.85, 0.34));
            return (dir, elev, pos.azimuth);
        }
    }
    (
        Vec3::new(0.4, 0.85, 0.34).normalize().unwrap_or(Vec3::Y),
        55.0,
        150.0,
    )
}

/// Default orbit camera framing for `kind` and `species`.
pub(crate) fn default_camera(kind: SceneKind, species: SpeciesKind) -> OrbitCamera {
    let (target_y, dist, yaw, pitch) = match kind {
        SceneKind::AutumnMaple => {
            // Position camera opposite the low WSW autumn sun (244 deg az)
            // so the sun shines directly behind the crimson canopy, triggering
            // vivid backlit diffuse_transmission glow through the leaves.
            (5.2, 13.8, 2.05, 0.12)
        }
        SceneKind::CrowdedStand => (6.5, 22.0, 0.58, 0.24),
        SceneKind::BirchSeasons => (5.2, 15.5, 0.45, 0.20),
        SceneKind::BirchBreeze => (4.6, 14.0, 0.18, 0.16),
        SceneKind::StormSapling => (4.2, 16.8, 0.10, 0.16),
        SceneKind::MeadowGusts => (1.3, 12.6, 0.28, 0.24),
        SceneKind::AutumnFall => (4.3, 14.8, 0.22, 0.16),
        SceneKind::SamaraDispersal => (3.8, 19.5, 0.08, 0.16),
        SceneKind::RootTaproot => (1.4, 6.4, 0.35, 0.24),
        SceneKind::RootHydrotropism => (2.8, 9.6, 0.32, 0.22),
        SceneKind::RootDrought => (3.4, 11.0, 0.36, 0.22),
        SceneKind::RootCompetition => (3.2, 11.8, 0.28, 0.24),
        SceneKind::FieldOak => match species {
            SpeciesKind::Hedge => (1.3, 5.8, 0.42, 0.28),
            SpeciesKind::Apple => (3.0, 10.5, 0.45, 0.24),
            _ => (5.5, 17.5, 0.48, 0.22),
        },
    };
    OrbitCamera {
        target: Vec3::new(0.0, target_y, 0.0),
        yaw,
        pitch,
        distance: dist,
        fov_y: 46f64.to_radians(),
        near: 0.2,
        far: 260.0,
        min_pitch: -0.18,
        max_pitch: 1.35,
        min_distance: 2.5,
        max_distance: 120.0,
    }
}

/// Builds competing neighbour canopy envelopes for `competition` around a tree of `species_kind`.
pub(crate) fn neighbour_canopies(
    species_kind: SpeciesKind,
    age_years: u32,
    competition: CompetitionMode,
) -> Vec<NeighbourCanopy> {
    let sp = species_kind.species();
    let h = sp.crown.mature_height_m * (1.0 - float::exp(-0.068 * f64::from(age_years)));
    let r = (h * sp.crown.spread_ratio * 0.42).max(1.4);
    match competition {
        CompetitionMode::Alone => Vec::new(),
        CompetitionMode::Pair => {
            let d = (sp.crown.mature_height_m * 0.32).clamp(1.6, 3.8);
            std::vec![NeighbourCanopy::new(Vec3::new(d, 0.0, 0.4), h.max(2.0), r)]
        }
        CompetitionMode::Stand => {
            let d = (sp.crown.mature_height_m * 0.33).clamp(1.7, 3.9);
            std::vec![
                NeighbourCanopy::new(Vec3::new(d, 0.0, 0.3), h.max(2.0), r * 1.05),
                NeighbourCanopy::new(Vec3::new(-d, 0.0, -0.4), h.max(2.0), r * 1.05),
                NeighbourCanopy::new(Vec3::new(0.3, 0.0, d), h.max(2.0), r * 1.05),
                NeighbourCanopy::new(Vec3::new(-0.3, 0.0, -d), h.max(2.0), r * 1.05),
            ]
        }
    }
}

/// Growing-season sun direction computed from `simbiguity-sky::solar_position`
/// at mid-summer solar afternoon (day 172, 13:30 UTC).
pub(crate) fn growing_light_dir() -> Vec3 {
    let (dir, _, _) = compute_sun(172.0, 13.5);
    (dir * 0.45 + Vec3::Y * 0.55).normalize().unwrap_or(Vec3::Y)
}
