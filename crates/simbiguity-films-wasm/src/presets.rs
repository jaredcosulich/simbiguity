//! Scene presets, physical constants, and default studio cameras for
//! `simbiguity-films-wasm`.

use core::f64::consts::PI;

use simbiguity_math::Vec3;
use simbiguity_render::OrbitCamera;

/// Maximum film thickness represented by the soap-bubble Airy LUT (`1500 nm`),
/// covering black film through 1st-, 2nd-, 3rd-, and high-order pastel bands.
pub const BUBBLE_MAX_THICKNESS_NM: f64 = 1500.0;

/// Physical bubble radius (m) in the draining-bubble preset (`3 cm`).
pub const BUBBLE_RADIUS_M: f64 = 0.03;

/// Visual bubble radius in 3D scene units (`0.38 m`).
pub const BUBBLE_VISUAL_RADIUS: f64 = 0.38;

/// Visual bubble centre height above the studio tabletop (`0.46 m`).
pub const BUBBLE_CENTER_Y: f64 = 0.46;

/// Visual wire-ring radius in the catenoid scene (`0.34 m`).
pub const CATENOID_RING_RADIUS: f64 = 0.34;

/// Default separation ratio `h / R` for the catenoid scene (`1.00`).
pub const CATENOID_DEFAULT_RATIO: f64 = 1.0;

/// Visual centre height of the catenoid assembly (`0.48 m`).
pub const CATENOID_CENTER_Y: f64 = 0.48;

/// Edge length of the regular tetrahedral wire frame (`0.78 m`).
pub const TETRA_EDGE_LEN: f64 = 0.78;

/// Visual centre height of the tetrahedral frame (`0.48 m`).
pub const TETRA_CENTER_Y: f64 = 0.48;

/// Number of initial Voronoi cells in the 2D Hele-Shaw foam scene.
pub const FOAM_INITIAL_CELLS: usize = 49;

/// The four interactive scenes exposed by `simbiguity-films-wasm`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneKind {
    /// Iridescent draining soap bubble in a dark studio, thinning to black
    /// film and popping.
    Bubble,
    /// Catenoid minimal surface stretched between two wire rings until pinch-off
    /// and Goldschmidt snap to two flat discs.
    Catenoid,
    /// Regular tetrahedral wire frame with six films meeting at 120° and four
    /// internal Plateau borders meeting at arccos(−1/3) ≈ 109.47°.
    Plateau,
    /// 2D periodic foam coarsening in a backlit Hele-Shaw cell under von
    /// Neumann's law.
    Foam,
}

impl SceneKind {
    /// Decodes a numeric C-ABI scene code (`0..=3`).
    pub const fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Bubble),
            1 => Some(Self::Catenoid),
            2 => Some(Self::Plateau),
            3 => Some(Self::Foam),
            _ => None,
        }
    }

    /// Canonical lowercase scene slug used in JSON readouts and URL hashes.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Bubble => "bubble",
            Self::Catenoid => "catenoid",
            Self::Plateau => "plateau",
            Self::Foam => "foam",
        }
    }
}

/// Default orbit camera framed tightly around each scene.
pub fn preset_camera(kind: SceneKind) -> OrbitCamera {
    let (target, distance, yaw, pitch) = match kind {
        SceneKind::Bubble => (Vec3::new(0.0, BUBBLE_CENTER_Y, 0.0), 1.38, 0.32, 0.24),
        SceneKind::Catenoid => (Vec3::new(0.0, CATENOID_CENTER_Y, 0.0), 1.48, 0.42, 0.28),
        SceneKind::Plateau => (Vec3::new(0.0, TETRA_CENTER_Y, 0.0), 1.56, 0.52, 0.30),
        SceneKind::Foam => (Vec3::new(0.0, 0.06, 0.0), 1.42, 0.0, 1.24),
    };
    OrbitCamera {
        target,
        yaw,
        pitch,
        distance,
        fov_y: 38.0 * PI / 180.0,
        min_distance: 0.65,
        max_distance: 4.0,
        ..OrbitCamera::default()
    }
}
