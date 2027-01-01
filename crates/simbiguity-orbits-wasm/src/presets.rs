//! Preset definitions, scale mapping, and camera defaults for the 3D Solar
//! System showcase.

use simbiguity_math::{
    float::{ln, sqrt},
    Vec3,
};
use simbiguity_orbits::{AU, DAY, JULIAN_YEAR};
use simbiguity_render::OrbitCamera;

/// Showcase preset selector matching the six demo tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetKind {
    /// Inner planets & Mercury's Kepler 2nd-law equal-area wedges.
    Inner = 0,
    /// Earth-to-Mars Hohmann transfer with live spacecraft arc.
    Hohmann = 1,
    /// Jupiter's Trojans at L4/L5 vs an unstable L1 swarm.
    Trojans = 2,
    /// Outer solar system & Neptune–Pluto 3:2 mean-motion resonance.
    Resonance = 3,
    /// Parallel RK4 vs Leapfrog vs Yoshida4 energy-drift showdown (+ true scale).
    Showdown = 4,
    /// Planet tilted to a distant companion star undergoing Kozai–Lidov cycles.
    Kozai = 5,
}

impl PresetKind {
    /// Parses a numeric preset code (`0..=5`).
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Inner),
            1 => Some(Self::Hohmann),
            2 => Some(Self::Trojans),
            3 => Some(Self::Resonance),
            4 => Some(Self::Showdown),
            5 => Some(Self::Kozai),
            _ => None,
        }
    }

    /// URL slug for this preset.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Inner => "inner",
            Self::Hohmann => "hohmann",
            Self::Trojans => "trojans",
            Self::Resonance => "resonance",
            Self::Showdown => "showdown",
            Self::Kozai => "kozai",
        }
    }

    /// Default simulation rate in simulated days per real second.
    pub const fn default_days_per_sec(self) -> f64 {
        match self {
            Self::Inner => 18.0,
            Self::Hohmann => 45.0,
            Self::Trojans => 360.0,
            Self::Resonance => 14_610.0, // ~40 yr/s
            Self::Showdown => 730.5,     // 2 yr/s
            Self::Kozai => 36_525.0,     // 100 yr/s
        }
    }

    /// Fixed integration substep in seconds.
    pub const fn step_dt_s(self) -> f64 {
        match self {
            Self::Inner => 0.5 * DAY,
            Self::Hohmann => 1.0 * DAY,
            Self::Trojans => 5.0 * DAY,
            Self::Resonance => 30.0 * DAY,
            Self::Showdown => 2.0 * DAY,
            Self::Kozai => JULIAN_YEAR / 200.0,
        }
    }
}

/// Spatial scale mode for the 3D viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaleMode {
    /// Log-compressed heliocentric distances with legible planet spheres.
    Orrery = 0,
    /// Linear physical distances (`1 AU = 4 scene units`) showing true emptiness.
    TrueScale = 1,
}

impl ScaleMode {
    /// Parses a numeric scale mode (`0 = orrery`, `1 = true scale`).
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Orrery),
            1 => Some(Self::TrueScale),
            _ => None,
        }
    }

    /// Human-readable label shown on screen.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Orrery => "Orrery (log distance, exaggerated radii)",
            Self::TrueScale => "True scale (linear AU distances)",
        }
    }
}

/// Maps an ecliptic heliocentric position in metres `(x, y, z)` to Y-up WebGL
/// scene units `(x, z, -y)` in `f64` under `scale_mode`.
///
/// Right-handed rotation `(x, y, z) -> (x, z, -y)` keeps `+Y` as North Ecliptic
/// Pole and counter-clockwise prograde orbits when viewed from above.
pub fn ecliptic_m_to_scene(pos_m: Vec3, scale_mode: ScaleMode) -> Vec3 {
    let r_m = pos_m.length();
    if r_m <= 1e-6 {
        return Vec3::ZERO;
    }
    let r_au = r_m / AU;
    let r_scene = match scale_mode {
        ScaleMode::Orrery => 1.95 * ln(1.0 + 3.4 * r_au),
        ScaleMode::TrueScale => 4.0 * r_au,
    };
    let s = r_scene / r_m;
    Vec3::new(pos_m.x * s, pos_m.z * s, -pos_m.y * s)
}

/// Visual sphere radius (scene units) for planet index `0..9` (Mercury..Pluto)
/// or Sun (`None`).
pub fn body_visual_radius(planet_idx: Option<usize>, scale_mode: ScaleMode) -> f64 {
    match scale_mode {
        ScaleMode::Orrery => match planet_idx {
            None => 0.42,     // Sun
            Some(0) => 0.08,  // Mercury
            Some(1) => 0.11,  // Venus
            Some(2) => 0.12,  // Earth
            Some(3) => 0.095, // Mars
            Some(4) => 0.25,  // Jupiter
            Some(5) => 0.21,  // Saturn
            Some(6) => 0.15,  // Uranus
            Some(7) => 0.15,  // Neptune
            Some(_) => 0.085, // Pluto
        },
        ScaleMode::TrueScale => {
            // True relative physical radii scaled to remain just detectable when zoomed,
            // paired with a glowing "You are here" Earth marker ring.
            let km = match planet_idx {
                None => 695_700.0,
                Some(0) => 2_440.0,
                Some(1) => 6_052.0,
                Some(2) => 6_371.0,
                Some(3) => 3_390.0,
                Some(4) => 69_911.0,
                Some(5) => 58_232.0,
                Some(6) => 25_362.0,
                Some(7) => 24_622.0,
                Some(_) => 1_188.0,
            };
            // Physical ratio in AU * 4.0, gently lifted so the Sun is a tiny pinprick (0.045)
            // and Earth is a faint speck inside its locator beacon.
            let raw = (km / 149_597_870.7) * 4.0;
            sqrt(raw).max(0.012) * 0.22
        }
    }
}

/// Default orbit camera tuned per preset so the signature visual fills the frame.
pub fn preset_camera(kind: PresetKind, scale_mode: ScaleMode) -> OrbitCamera {
    let (yaw, pitch, dist) = match (kind, scale_mode) {
        (PresetKind::Inner, ScaleMode::Orrery) => (0.55, 0.88, 8.2),
        (PresetKind::Hohmann, ScaleMode::Orrery) => (0.38, 1.02, 8.8),
        (PresetKind::Trojans, ScaleMode::Orrery) => (0.42, 0.95, 13.8),
        (PresetKind::Resonance, ScaleMode::Orrery) => (0.62, 0.62, 20.5),
        (PresetKind::Showdown, ScaleMode::Orrery) => (0.48, 0.76, 17.5),
        (PresetKind::Kozai, ScaleMode::Orrery) => (0.55, 0.42, 13.5),
        (_, ScaleMode::TrueScale) => (0.50, 0.68, 14.5),
    };
    OrbitCamera {
        target: Vec3::ZERO,
        yaw,
        pitch,
        distance: dist,
        fov_y: 44.0_f64.to_radians(),
        near: 0.05,
        far: 600.0,
        min_pitch: -1.48,
        max_pitch: 1.52,
        min_distance: 1.2,
        max_distance: 260.0,
    }
}
