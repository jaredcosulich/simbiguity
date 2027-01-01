//! Coastal surf presets, bathymetry dimensions, world-to-render coordinate
//! transforms, and camera viewpoints.

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::Vec3;
use simbiguity_render::OrbitCamera;
use simbiguity_surf::{
    planar_beach, sandbar_rip_beach, SurfError, SurfParams, SurfZone, DEFAULT_BOTTOM_FRICTION,
    DEFAULT_SEED, MCCOWAN_GAMMA,
};

/// Cross-shore simulation grid resolution (`ix = 0` offshore → `GRID_W - 1` dry beach).
pub const GRID_W: usize = 72;

/// Alongshore simulation grid resolution (`iz = 0..GRID_H`, periodic).
pub const GRID_H: usize = 56;

/// Uniform horizontal grid spacing in metres (`79.2 m × 61.6 m` coastal patch).
pub const CELL_SIZE_M: f64 = 1.1;

/// Horizontal render scale (`1 render unit = 2.5 m` horizontally).
pub const HORIZ_SCALE: f64 = 0.4;

/// Vertical render exaggeration so breaking wave lips and beach slopes read
/// dramatically from a coastal overlook camera.
pub const VERT_SCALE: f64 = 0.96;

/// Total cross-shore domain width (`m`).
pub const DOMAIN_X_M: f64 = GRID_W as f64 * CELL_SIZE_M;

/// Total alongshore domain length (`m`).
pub const DOMAIN_Z_M: f64 = GRID_H as f64 * CELL_SIZE_M;

/// Preset coastal showcase configurations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetKind {
    /// Gentle low-slope beach (`ξ₀ < 0.5`) with wide spilling whitewater rollers.
    Spilling,
    /// Steep golden-hour plunging barrel break (`0.5 ≤ ξ₀ ≤ 3.3`) with backlit
    /// translucent turquoise curling wave faces and glistening wet swash sand.
    Plunging,
    /// Submerged offshore sandbar split by a deep calm-looking rip channel
    /// generating a strong offshore rip jet and mushroom-head dye plume.
    Rip,
    /// Oblique incoming swell refracting over the shelf to drive a vigorous
    /// parallel longshore drift current.
    Longshore,
}

impl PresetKind {
    /// Decodes a numeric preset code (`0 = spilling`, `1 = plunging`, `2 = rip`, `3 = longshore`).
    pub const fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Spilling),
            1 => Some(Self::Plunging),
            2 => Some(Self::Rip),
            3 => Some(Self::Longshore),
            _ => None,
        }
    }

    /// URL-hash slug name.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Spilling => "spilling",
            Self::Plunging => "plunging",
            Self::Rip => "rip",
            Self::Longshore => "longshore",
        }
    }

    /// Numeric preset code.
    pub const fn code(self) -> u32 {
        match self {
            Self::Spilling => 0,
            Self::Plunging => 1,
            Self::Rip => 2,
            Self::Longshore => 3,
        }
    }

    /// Whether this preset uses the submerged sandbar + rip channel bathymetry.
    pub const fn has_sandbar(self) -> bool {
        matches!(self, Self::Rip)
    }

    /// Default physical configuration `(H0, T, angle_deg, slope, hour)`.
    pub const fn defaults(self) -> (f64, f64, f64, f64, f64) {
        match self {
            // Spilling: xi0 ≈ 0.032 / sqrt(0.85 / 66.0) ≈ 0.28 (< 0.5), clear offshore swell
            Self::Spilling => (0.85, 6.5, 5.0, 0.032, 14.5),
            // Plunging: xi0 ≈ 0.105 / sqrt(1.75 / 112.8) ≈ 0.84 (0.5..3.3), 3-4 curling crests
            Self::Plunging => (1.75, 8.5, 8.0, 0.105, 17.55),
            // Rip current: 1.55 m swell over sandbar with central gap
            Self::Rip => (1.55, 9.0, 0.0, 0.060, 15.2),
            // Longshore drift: 28° oblique swell
            Self::Longshore => (1.45, 8.5, 28.0, 0.068, 16.0),
        }
    }
}

/// Converts coastal world coordinates `(x_m, y_m, z_m)` into centered render
/// space where `-X` is offshore, `+X` is the sandy beach, `+Y` is up, and
/// `Z` runs alongshore.
#[inline]
pub(crate) fn world_to_render(x_m: f64, y_m: f64, z_m: f64) -> Vec3 {
    Vec3::new(
        (x_m - 0.5 * DOMAIN_X_M) * HORIZ_SCALE,
        y_m * VERT_SCALE,
        (z_m - 0.5 * DOMAIN_Z_M) * HORIZ_SCALE,
    )
}

/// Converts centered render coordinates `(rx, rz)` back to world `(x_m, z_m)`.
#[inline]
pub(crate) fn render_to_world_xz(rx: f64, rz: f64) -> (f64, f64) {
    (
        rx / HORIZ_SCALE + 0.5 * DOMAIN_X_M,
        rz / HORIZ_SCALE + 0.5 * DOMAIN_Z_M,
    )
}

/// Builds the bathymetry for `kind` and `beach_slope`.
pub(crate) fn build_bathymetry(kind: PresetKind, beach_slope: f64) -> std::vec::Vec<f64> {
    if kind.has_sandbar() {
        sandbar_rip_beach(GRID_W, GRID_H, CELL_SIZE_M, beach_slope, 1.55, 6.2)
    } else {
        planar_beach(GRID_W, GRID_H, CELL_SIZE_M, beach_slope, 0.78)
    }
}

/// Constructs and warms up a [`SurfZone`] for `kind` so circulation, wave
/// setup, rip jets, foam trails, and wet swash sand are developed immediately.
#[inline(never)]
pub(crate) fn build_preset_surf(kind: PresetKind) -> Result<(SurfZone, f64), SurfError> {
    let (h0, period, angle_deg, slope, hour) = kind.defaults();
    let params = SurfParams {
        width: GRID_W,
        height: GRID_H,
        cell_size: CELL_SIZE_M,
        offshore_height: h0,
        wave_period: period,
        offshore_angle_rad: angle_deg.to_radians(),
        beach_slope: slope,
        gamma_b: MCCOWAN_GAMMA,
        bottom_friction: DEFAULT_BOTTOM_FRICTION,
        seed: DEFAULT_SEED ^ ((kind.code() as u64).wrapping_mul(0x9E37_79B9)),
    };
    let bed = build_bathymetry(kind, slope);
    let mut sim = SurfZone::new(params, bed)?;

    // Warm up wave-averaged circulation, setup, rip jet, foam, and wet sand.
    let warmup_steps = if kind.has_sandbar() { 135 } else { 75 };
    let dt = Seconds(0.2);
    for step_idx in 0..warmup_steps {
        if step_idx + 1 < warmup_steps {
            sim.step_warmup(dt);
        } else {
            sim.step(dt);
        }
        if kind == PresetKind::Rip && (step_idx == 55 || step_idx == 95) {
            // Seed Rhodamine WT dye in the rip feeder & throat so the seaward
            // jet and offshore mushroom-head plume are unmistakably visible.
            sim.inject_dye(DOMAIN_X_M * 0.58, DOMAIN_Z_M * 0.50, 3.8, 1.45);
            sim.inject_dye(DOMAIN_X_M * 0.62, DOMAIN_Z_M * 0.42, 3.0, 1.05);
            sim.inject_dye(DOMAIN_X_M * 0.62, DOMAIN_Z_M * 0.58, 3.0, 1.05);
        } else if kind == PresetKind::Longshore && (step_idx == 30 || step_idx == 52) {
            sim.inject_dye(DOMAIN_X_M * 0.58, DOMAIN_Z_M * 0.28, 3.6, 1.35);
        }
    }

    Ok((sim, hour))
}

/// Ideal showcase orbit camera framing each coastal preset.
pub(crate) fn preset_camera(kind: PresetKind) -> OrbitCamera {
    let (target, yaw, pitch, distance) = match kind {
        // Dramatic low coastal beach vantage looking across backlit turquoise
        // curling wave faces, frothy whitewater bores, and glossy wet swash sand.
        PresetKind::Plunging => (Vec3::new(3.2, 0.55, 0.0), 0.78, 0.24, 19.5),
        // Elevated coastal overlook framing both breaking sandbars, the dark
        // calm rip channel gap, and the seaward Rhodamine dye mushroom plume.
        PresetKind::Rip => (Vec3::new(-0.5, 0.2, 0.0), 0.54, 0.64, 26.5),
        // Sunny coastal overlook showing clear turquoise swell breaking into
        // gentle multi-line spilling foam rollers across a wide surf zone.
        PresetKind::Spilling => (Vec3::new(1.8, 0.3, 0.0), 0.72, 0.34, 21.5),
        // Angled view showcasing Snell-refracted oblique crests & longshore dye plume.
        PresetKind::Longshore => (Vec3::new(2.0, 0.3, 0.0), 0.88, 0.42, 23.0),
    };
    OrbitCamera {
        target,
        yaw,
        pitch,
        distance,
        fov_y: 44f64.to_radians(),
        near: 0.2,
        far: 450.0,
        min_pitch: 0.08,
        max_pitch: 1.42,
        min_distance: 8.0,
        max_distance: 70.0,
    }
}
