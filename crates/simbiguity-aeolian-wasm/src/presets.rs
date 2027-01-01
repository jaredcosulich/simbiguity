//! Four interactive showcase presets and material selectors for the 3D dunes demo.

use std::vec;
use std::vec::Vec;

use simbiguity_aeolian::{AeolianError, DuneField, GrainMaterial};
use simbiguity_core::Rng;
use simbiguity_math::float::{cos, exp, sin, sin_cos};
use simbiguity_math::{Vec2, Vec3};
use simbiguity_render::OrbitCamera;

/// Grid resolution along each horizontal axis for the interactive 3D dune field.
pub const GRID_N: usize = 64;

/// Physical width/length of one grid cell (metres).
pub const CELL_SIZE_M: f64 = 1.0;

/// Total physical span of the dune field (metres).
pub const WORLD_SPAN_M: f64 = (GRID_N as f64) * CELL_SIZE_M;

/// Render-space scaling: metres per render unit.
pub const METRES_PER_UNIT: f64 = 3.5;

/// Vertical exaggeration in render space so gentle sand ripples and slip faces read clearly.
pub const VERTICAL_EXAGGERATION: f64 = 1.9;

/// The four showcase scenarios exposed by `site/demos/dunes/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneKind {
    /// A flat sand sheet self-organising into migrating barchan dunes.
    Barchans = 0,
    /// Wind held just below Bagnold's fluid threshold (`u* < u*t`): nothing moves.
    BelowThreshold = 1,
    /// Fresh snow blowing across a wooden snow fence, building a sculpted lee drift.
    SnowFence = 2,
    /// Reversing wind 180° over formed dunes so crests and slip faces flip.
    WindReversal = 3,
}

impl SceneKind {
    /// Converts a numeric ABI code (`0..=3`) to a [`SceneKind`].
    pub const fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Barchans),
            1 => Some(Self::BelowThreshold),
            2 => Some(Self::SnowFence),
            3 => Some(Self::WindReversal),
            _ => None,
        }
    }

    /// URL slug matching `site/demos/dunes/state.js`.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Barchans => "barchans",
            Self::BelowThreshold => "threshold",
            Self::SnowFence => "snowfence",
            Self::WindReversal => "reversal",
        }
    }

    /// Default material preset for this scenario.
    pub const fn default_material_kind(self) -> MaterialKind {
        match self {
            Self::SnowFence => MaterialKind::FreshSnow,
            _ => MaterialKind::Sand,
        }
    }

    /// Default friction velocity `u*` (m/s).
    pub const fn default_u_star(self) -> f64 {
        match self {
            Self::Barchans => 0.48,
            Self::BelowThreshold => 0.21,
            Self::SnowFence => 0.34,
            Self::WindReversal => 0.50,
        }
    }

    /// Default meteorological wind-from direction (degrees clockwise from North).
    /// `270°` = from West (blowing toward `+X`), `90°` = from East (blowing toward `-X`).
    pub const fn default_from_deg(self) -> f64 {
        match self {
            Self::WindReversal => 90.0,
            _ => 270.0,
        }
    }

    /// Deterministic RNG seed for this scenario.
    pub const fn seed(self) -> u64 {
        match self {
            Self::Barchans => 0x5A4D_0001,
            Self::BelowThreshold => 0x5A4D_0002,
            Self::SnowFence => 0x5A4D_0003,
            Self::WindReversal => 0x5A4D_0004,
        }
    }

    /// Whether this scene includes a physical snow fence obstacle.
    pub const fn has_fence(self) -> bool {
        matches!(self, Self::SnowFence)
    }
}

/// Selectable grain material presets exposed in the demo UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaterialKind {
    /// Standard 0.25 mm desert quartz sand.
    Sand = 0,
    /// Fine 0.15 mm quartz sand.
    FineSand = 1,
    /// Fresh loose dry snow.
    FreshSnow = 2,
    /// Aged 48 h sintered snow with elevated threshold.
    OldSnow = 3,
}

impl MaterialKind {
    /// Converts a numeric ABI code (`0..=3`) to a [`MaterialKind`].
    pub const fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Sand),
            1 => Some(Self::FineSand),
            2 => Some(Self::FreshSnow),
            3 => Some(Self::OldSnow),
            _ => None,
        }
    }

    /// Slug identifier for JSON readouts and JS controls.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Sand => "sand",
            Self::FineSand => "fine-sand",
            Self::FreshSnow => "fresh-snow",
            Self::OldSnow => "old-snow",
        }
    }

    /// Human-readable label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Sand => "Quartz sand (0.25 mm)",
            Self::FineSand => "Fine sand (0.15 mm)",
            Self::FreshSnow => "Fresh snow (0 h)",
            Self::OldSnow => "Old sintered snow (48 h)",
        }
    }

    /// Whether this material renders with the alpine snow colour palette.
    pub const fn is_snow(self) -> bool {
        matches!(self, Self::FreshSnow | Self::OldSnow)
    }

    /// Aerodynamic roughness length `z₀` (m) passed to `simbiguity-wind` when
    /// mapping `u*` to 10 m reference wind speed.
    pub const fn roughness_z0_m(self) -> f64 {
        match self {
            Self::Sand | Self::FineSand => 0.001,
            Self::FreshSnow | Self::OldSnow => 0.0005,
        }
    }

    /// Returns the matching [`GrainMaterial`].
    pub const fn to_grain_material(self) -> GrainMaterial {
        match self {
            Self::Sand => GrainMaterial::sand(),
            Self::FineSand => GrainMaterial::fine_sand(),
            Self::FreshSnow => GrainMaterial::fresh_snow(),
            Self::OldSnow => GrainMaterial::old_snow(),
        }
    }
}

/// Converts meteorological wind-from bearing (degrees clockwise from North,
/// where `270°` is from West blowing toward `+X` and `0°` is from North blowing
/// toward `+Z`) into a unit downwind horizontal vector `(wx, wz)`.
pub fn wind_dir_from_deg(from_deg: f64) -> Vec2 {
    let rad = from_deg.to_radians();
    let (s, c) = sin_cos(rad);
    // Meteorological from_deg: 0° = from N (-Z) -> blows toward +Z.
    // 270° = from W (-X) -> blows toward +X.
    // Hence downwind = (-sin(rad), cos(rad)).
    Vec2::new(-s, c)
}

/// Maps world coordinates `(x, y, z)` (metres) to centered render-space units.
pub fn world_to_render(p: Vec3) -> Vec3 {
    let half = WORLD_SPAN_M * 0.5;
    Vec3::new(
        (p.x - half) / METRES_PER_UNIT,
        (p.y * VERTICAL_EXAGGERATION) / METRES_PER_UNIT,
        (p.z - half) / METRES_PER_UNIT,
    )
}

#[inline]
fn row_mound_dz2<const M: usize>(z: f64, mounds: &[(f64, f64, f64, f64, f64); M]) -> [f64; M] {
    let mut out = [0.0; M];
    for (slot, &(_, cz, _, _, sz)) in out.iter_mut().zip(mounds.iter()) {
        let dz = (z - cz) / sz;
        *slot = dz * dz;
    }
    out
}

#[inline]
fn add_gaussian_mounds<const M: usize>(
    mut h: f64,
    x: f64,
    mounds: &[(f64, f64, f64, f64, f64); M],
    dz2: &[f64; M],
) -> f64 {
    for (m, &(cx, _, amp, sx, _)) in mounds.iter().enumerate() {
        let dx = (x - cx) / sx;
        let arg = dx * dx + dz2[m];
        if arg < 42.0 {
            h += amp * exp(-arg);
        }
    }
    h
}

/// Populates initial loose sand/snow heights and non-erodible obstacles for `kind`.
pub(crate) fn seed_preset_heights(kind: SceneKind) -> (Vec<f64>, Vec<f64>) {
    let n = GRID_N * GRID_N;
    let mut heights = vec![0.0; n];
    let mut obstacles = vec![0.0; n];
    let mut rng = Rng::new(kind.seed());

    match kind {
        SceneKind::Barchans => {
            const MOUNDS: [(f64, f64, f64, f64, f64); 4] = [
                (18.0_f64, 20.0_f64, 2.4_f64, 8.5_f64, 8.0_f64),
                (42.0, 42.0, 2.8, 9.5, 9.0),
                (16.0, 48.0, 1.9, 7.5, 7.0),
                (46.0, 16.0, 2.0, 8.0, 7.5),
            ];
            for iz in 0..GRID_N {
                let z = iz as f64;
                let z_phase = 0.25 * sin(z * 0.16);
                let dz2 = row_mound_dz2(z, &MOUNDS);
                let row = iz * GRID_N;
                for ix in 0..GRID_N {
                    let x = ix as f64;
                    let noise = 0.02 * (rng.next_f64() - 0.5);
                    let ripple = 0.04 * sin(x * 0.35 + z_phase);
                    let base = (0.20 + ripple + noise).max(0.06);
                    heights[row + ix] = add_gaussian_mounds(base, x, &MOUNDS, &dz2);
                }
            }
        }
        SceneKind::BelowThreshold => {
            const MOUNDS: [(f64, f64, f64, f64, f64); 3] = [
                (24.0_f64, 30.0_f64, 2.9_f64, 10.0_f64, 9.5_f64),
                (46.0, 22.0, 2.1, 8.5, 8.0),
                (44.0, 46.0, 2.0, 8.5, 7.5),
            ];
            for iz in 0..GRID_N {
                let z = iz as f64;
                let z_phase = 0.25 * cos(z * 0.2);
                let dz2 = row_mound_dz2(z, &MOUNDS);
                let row = iz * GRID_N;
                for ix in 0..GRID_N {
                    let x = ix as f64;
                    let base = 0.18 + 0.04 * sin(x * 0.40 + z_phase);
                    heights[row + ix] = add_gaussian_mounds(base, x, &MOUNDS, &dz2);
                }
            }
        }
        SceneKind::SnowFence => {
            for iz in 0..GRID_N {
                for ix in 0..GRID_N {
                    let jitter = 0.015 * (rng.next_f64() - 0.5);
                    heights[iz * GRID_N + ix] = 0.80 + jitter;
                    if ix == 22 && (12..=52).contains(&iz) {
                        obstacles[iz * GRID_N + ix] = 2.6;
                    }
                }
            }
        }
        SceneKind::WindReversal => {
            const MOUNDS: [(f64, f64, f64, f64, f64); 2] = [
                (22.0_f64, 32.0_f64, 3.1_f64, 9.5_f64, 14.5_f64),
                (45.0, 32.0, 2.7, 9.0, 13.5),
            ];
            for iz in 0..GRID_N {
                let z = iz as f64;
                let dz2 = row_mound_dz2(z, &MOUNDS);
                let row = iz * GRID_N;
                for ix in 0..GRID_N {
                    let x = ix as f64;
                    let base = 0.20 + 0.02 * (rng.next_f64() - 0.5);
                    heights[row + ix] = add_gaussian_mounds(base, x, &MOUNDS, &dz2);
                }
            }
        }
    }

    (heights, obstacles)
}

/// Warms a freshly constructed preset [`DuneField`] into a sculpted starting state.
fn warm_preset_field(
    mut field: DuneField,
    kind: SceneKind,
    mat_kind: MaterialKind,
    u_star: f64,
    from_deg: f64,
) -> Result<DuneField, AeolianError> {
    match kind {
        SceneKind::Barchans => {
            field.set_wind_direction(wind_dir_from_deg(270.0))?;
            field.set_uniform_friction_velocity(u_star)?;
            field.advance_steps(28, 43_200.0);
            if from_deg != 270.0 {
                field.set_wind_direction(wind_dir_from_deg(from_deg))?;
            }
        }
        SceneKind::BelowThreshold => {
            field.set_wind_direction(wind_dir_from_deg(270.0))?;
            field.set_uniform_friction_velocity(0.48)?;
            field.advance_steps(24, 43_200.0);
            let sculpted = field.sand_depths().to_vec();
            field = DuneField::new(
                GRID_N,
                GRID_N,
                &sculpted,
                CELL_SIZE_M,
                mat_kind.to_grain_material(),
            )?
            .with_seed(kind.seed());
            field.set_wind_direction(wind_dir_from_deg(from_deg))?;
            field.set_uniform_friction_velocity(u_star)?;
        }
        SceneKind::SnowFence => {
            field.set_wind_direction(wind_dir_from_deg(from_deg))?;
            field.set_uniform_friction_velocity(u_star)?;
            field.advance_steps(10, 7_200.0);
        }
        SceneKind::WindReversal => {
            field.set_wind_direction(wind_dir_from_deg(270.0))?;
            field.set_uniform_friction_velocity(0.50)?;
            field.advance_steps(24, 43_200.0);
            field.set_wind_direction(wind_dir_from_deg(from_deg))?;
            field.set_uniform_friction_velocity(u_star)?;
            field.advance_steps(6, 43_200.0);
        }
    }
    Ok(field)
}

/// Builds a preset [`DuneField`] and warms it to an immediately readable state.
pub fn build_preset_field(
    kind: SceneKind,
    mat_kind: MaterialKind,
    u_star: f64,
    from_deg: f64,
) -> Result<(DuneField, Vec<f64>), AeolianError> {
    let (heights, obstacles) = seed_preset_heights(kind);

    let mut field = DuneField::new(
        GRID_N,
        GRID_N,
        &heights,
        CELL_SIZE_M,
        mat_kind.to_grain_material(),
    )?
    .with_seed(kind.seed());
    if kind.has_fence() {
        field.set_obstacles(&obstacles)?;
    }

    let warmed = warm_preset_field(field, kind, mat_kind, u_star, from_deg)?;
    Ok((warmed, obstacles))
}

/// Returns the default framed [`OrbitCamera`] for each scenario.
pub fn preset_camera(kind: SceneKind) -> OrbitCamera {
    let (target, distance, yaw, pitch) = match kind {
        SceneKind::Barchans => (Vec3::new(0.0, 0.5, 0.0), 21.5, 0.58, 0.52),
        SceneKind::BelowThreshold => (Vec3::new(0.0, 0.5, 0.0), 21.0, 0.45, 0.48),
        SceneKind::SnowFence => (Vec3::new(0.4, 0.6, 0.0), 19.5, 0.72, 0.46),
        SceneKind::WindReversal => (Vec3::new(0.0, 0.6, 0.0), 20.5, 0.35, 0.50),
    };
    OrbitCamera {
        target,
        distance,
        yaw,
        pitch,
        ..OrbitCamera::default()
    }
}
