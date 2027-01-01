//! Alpine mountain chute heightfield, snowpack presets, chalet placement,
//! and camera framing for `simbiguity-avalanche-wasm`.

use std::vec::Vec;

use simbiguity_avalanche::{
    AvalancheError, AvalancheField, AvalancheInput, Boundary, VoellmyParams,
};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::float::{clamp_f64, cos, exp, sin};
use simbiguity_math::Vec3;
use simbiguity_render::OrbitCamera;

/// Grid resolution along each horizontal axis (`64 × 64` cells).
pub const GRID_N: usize = 64;

/// Horizontal cell spacing in metres (`64 * 8 m = 512 m` alpine face).
pub const CELL_SIZE_M: f64 = 8.0;

/// Total world span per horizontal axis, metres.
pub const WORLD_SPAN_M: f64 = (GRID_N as f64) * CELL_SIZE_M;

/// Reference valley-floor elevation subtracted before render scaling, metres.
pub const BASE_ELEV_M: f64 = 2500.0;

/// World metres to render units (`512 m -> 16 units`).
pub const HORIZ_SCALE: f64 = 16.0 / WORLD_SPAN_M;

/// True 1:1 vertical scale so 38° alpine slopes read with authentic steepness.
pub const VERT_SCALE: f64 = HORIZ_SCALE * 1.05;

/// Alpine chalet world positions `(x_m, z_m)` clustered safely inside the
/// valley runout pocket protected by the deflection berm.
pub const CHALET_POSITIONS: &[(f64, f64)] = &[
    (384.0, 240.0),
    (398.0, 268.0),
    (418.0, 246.0),
    (430.0, 274.0),
    (448.0, 256.0),
];

/// Interactive avalanche showcase presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetKind {
    /// Dry-snow alpine slab fracture with turbulent dense core and backlit powder cloud.
    Dry = 0,
    /// Dense, slower wet-snow gully flow with lobate tongues and shorter runout.
    Wet = 1,
    /// Dry-snow avalanche deflected cleanly around valley chalets by a V-shaped earth berm.
    Berm = 2,
    /// Heavy rocky debris landslide with high internal friction and steep levees.
    Rock = 3,
}

impl PresetKind {
    /// Parses numeric preset code (`0..=3`) into a [`PresetKind`].
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Dry),
            1 => Some(Self::Wet),
            2 => Some(Self::Berm),
            3 => Some(Self::Rock),
            _ => None,
        }
    }

    /// Stable string slug for URLs and JSON readouts.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Dry => "dry",
            Self::Wet => "wet",
            Self::Berm => "berm",
            Self::Rock => "rock",
        }
    }

    /// Default Voellmy-Salm / Savage-Hutter parameters for this preset.
    pub const fn default_params(self) -> VoellmyParams {
        match self {
            Self::Dry => VoellmyParams::dry_snow(),
            Self::Wet => VoellmyParams::wet_snow(),
            Self::Berm => VoellmyParams {
                mu: 0.15,
                xi: 2050.0,
                density: 285.0,
                internal_friction_deg: 28.0,
                entrainment_rate: 0.015,
                entrainment_threshold_speed: 3.5,
                powder_entrainment: 0.0,
                weak_layer_cohesion_pa: 650.0,
                weak_layer_friction_deg: 26.0,
            },
            Self::Rock => VoellmyParams::rocky_debris(),
        }
    }

    /// Default initial released slab thickness, metres.
    pub const fn default_slab_depth(self) -> f64 {
        match self {
            Self::Dry => 2.6,
            Self::Wet => 2.8,
            Self::Berm => 2.9,
            Self::Rock => 3.4,
        }
    }

    /// Default warmup duration (seconds) so initial view shows mid-runout dynamics.
    pub const fn default_warmup_s(self) -> f64 {
        match self {
            Self::Dry => 11.5,
            Self::Wet => 16.5,
            Self::Berm => 15.5,
            Self::Rock => 14.0,
        }
    }
}

/// Converts world coordinates `(x_m, elev_m, z_m)` into renderer coordinates.
#[inline]
pub(crate) fn world_to_render(world: Vec3) -> Vec3 {
    let half = 0.5 * WORLD_SPAN_M;
    Vec3::new(
        (world.x - half) * HORIZ_SCALE,
        (world.y - BASE_ELEV_M) * VERT_SCALE,
        (world.z - half) * HORIZ_SCALE,
    )
}

/// Converts renderer `(rx, rz)` back to world `(x_m, z_m)`.
#[inline]
pub(crate) fn render_xz_to_world(rx: f64, rz: f64) -> (f64, f64) {
    let half = 0.5 * WORLD_SPAN_M;
    (rx / HORIZ_SCALE + half, rz / HORIZ_SCALE + half)
}

/// Evaluates the synthetic alpine mountain chute & valley runout fan heightfield.
///
/// The upper face (`x < 210 m`) slopes at ~38°, transitioning smoothly through a
/// carved couloir onto a gentle `4°–11°` alpine runout fan (`x > 310 m`), flanked
/// by jagged granite side ridges.
#[cold]
#[inline(never)]
pub(crate) fn build_alpine_terrain(kind: PresetKind) -> (Vec<f64>, Vec<f64>) {
    let mut bed = Vec::with_capacity(GRID_N * GRID_N);
    let mut snowpack = Vec::with_capacity(GRID_N * GRID_N);
    let half = 0.5 * WORLD_SPAN_M;

    for iz in 0..GRID_N {
        let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
        let dz = (wz - half) / half; // -1..+1 across valley
        for ix in 0..GRID_N {
            let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
            let u = wx / WORLD_SPAN_M; // 0 (peak) -> 1 (valley floor)

            // Longitudinal alpine profile: 38° release face -> concave chute -> gentle runout fan.
            let steep_drop = if wx < 200.0 {
                (200.0 - wx) * 0.78 + 64.0
            } else {
                64.0 * exp(-(wx - 200.0) / 108.0)
            };
            let gentle_fan = (WORLD_SPAN_M - wx) * 0.068;
            let mut elev = BASE_ELEV_M + 10.0 + steep_drop + gentle_fan;

            // Concave gully confinement on the upper mountain, opening into a broad runout fan.
            let chute_weight = exp(-((wx / 290.0) * (wx / 290.0)));
            let gully_walls = (22.0 + 36.0 * chute_weight) * (dz * dz);
            let outer_peaks = 42.0
                * clamp_f64((dz.abs() - 0.42) / 0.58, 0.0, 1.0).powi(2)
                * (0.45 + 0.55 * (1.0 - u));

            // Natural alpine ridge facets & couloir ribs (deterministic trigonometry).
            let ridge_detail = (6.5 * sin(wx * 0.038 + wz * 0.025)
                + 4.2 * cos(wx * 0.067 - wz * 0.052)
                + 2.4 * sin(wx * 0.11 + wz * 0.09))
                * (0.25 + 0.75 * dz.abs())
                * (1.0 - 0.65 * clamp_f64((wx - 290.0) / 180.0, 0.0, 1.0));

            // Slight natural couloir center trough on the upper slope.
            let trough = -8.5 * exp(-(dz * dz) / 0.09) * chute_weight;

            elev += gully_walls + outer_peaks + ridge_detail + trough;
            bed.push(elev);

            // Undisturbed winter snowpack: deep in upper bowl/chute, thinner on rocky ridges,
            // sparse on the rocky landslide preset.
            let base_snow = match kind {
                PresetKind::Rock => 0.35 * clamp_f64((elev - 2670.0) / 120.0, 0.0, 1.0),
                _ => {
                    let altitude_band = clamp_f64((elev - 2515.0) / 190.0, 0.35, 1.15);
                    let ridge_scour = 1.0 - 0.65 * clamp_f64((dz.abs() - 0.52) / 0.45, 0.0, 1.0);
                    1.65 * altitude_band * ridge_scour
                }
            };
            snowpack.push(base_snow.max(0.0));
        }
    }

    (bed, snowpack)
}

/// Builds a preset [`AvalancheField`], optionally warmed to `warmup_s` seconds,
/// and returns `(field, berm_count)`.
pub(crate) fn build_preset_field(
    kind: PresetKind,
    slab_depth_m: f64,
    warmup_s: f64,
) -> Result<(AvalancheField, usize), AvalancheError> {
    let seed = 0xA7A1_0001_u64 + (kind as u64) * 97;
    build_preset_field_seeded(kind, slab_depth_m, warmup_s, seed)
}

/// Builds a preset [`AvalancheField`] with an explicit RNG `seed`, optionally
/// warmed to `warmup_s` seconds, and returns `(field, berm_count)`.
#[cold]
#[inline(never)]
pub(crate) fn build_preset_field_seeded(
    kind: PresetKind,
    slab_depth_m: f64,
    warmup_s: f64,
    seed: u64,
) -> Result<(AvalancheField, usize), AvalancheError> {
    let (bed, snowpack) = build_alpine_terrain(kind);
    let params = kind.default_params();
    let mut field = AvalancheField::new(GRID_N, GRID_N, &bed, CELL_SIZE_M, params, seed)?;
    field.set_boundary(Boundary::Closed);
    field.set_snowpack(&snowpack)?;

    let mut berm_count = 0usize;
    if kind == PresetKind::Berm {
        field.apply(AvalancheInput::AddBerm {
            apex_x: 306.0,
            apex_z: 256.0,
            height_m: 38.0,
            arm_length_m: 128.0,
            half_angle_rad: 0.56,
            width_m: 10.5,
        });
        berm_count = 1;
    }

    // Release primary slab high in the 38° bowl, creating a crisp fracture crown scar.
    field.apply(AvalancheInput::ReleaseSlab {
        center_x: 92.0,
        center_z: 256.0,
        radius_x: 42.0,
        radius_z: 64.0,
        depth_m: slab_depth_m,
    });

    if warmup_s > 0.0 {
        let dt = 0.25_f64;
        let mut rem = warmup_s.min(45.0);
        while rem > 1.0e-6 {
            let step = rem.min(dt);
            field.step(Seconds(step));
            rem -= step;
        }
    }

    Ok((field, berm_count))
}

/// Applies clamped Voellmy friction `mu`, turbulent drag `xi`, and basal
/// entrainment parameters to `field` for `kind`.
#[cfg_attr(target_arch = "wasm32", cold)]
#[inline(never)]
pub(crate) fn apply_field_params(
    field: &mut AvalancheField,
    kind: PresetKind,
    mu: f64,
    xi: f64,
    entrainment_on: bool,
) -> Result<(), AvalancheError> {
    let mut p = field.state().params;
    p.mu = clamp_f64(mu, 0.05, 0.85);
    p.xi = clamp_f64(xi, 120.0, 4000.0);
    p.entrainment_rate = if entrainment_on {
        kind.default_params().entrainment_rate.max(0.014)
    } else {
        0.0
    };
    // Low-friction dry snow generates strong powder clouds; high-friction wet/rock/berm suppress them.
    p.powder_entrainment = match kind {
        PresetKind::Rock | PresetKind::Berm => 0.0,
        _ => clamp_f64((0.32 - p.mu) * 1.45, 0.0, 0.28),
    };
    field.set_params(p)
}

/// Default framing orbit camera for each preset.
pub(crate) fn preset_camera(kind: PresetKind) -> OrbitCamera {
    let (target, yaw, pitch, distance) = match kind {
        PresetKind::Dry => (Vec3::new(-0.2, 2.8, 0.0), 0.72, 0.22, 18.8),
        PresetKind::Wet => (Vec3::new(-0.4, 2.8, 0.0), 0.76, 0.26, 18.8),
        PresetKind::Berm => (Vec3::new(1.4, 2.0, 0.0), 0.66, 0.28, 17.8),
        PresetKind::Rock => (Vec3::new(-0.3, 2.8, 0.0), 0.74, 0.26, 18.8),
    };
    OrbitCamera {
        target,
        distance,
        yaw,
        pitch,
        ..OrbitCamera::default()
    }
}
