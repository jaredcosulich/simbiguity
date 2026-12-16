//! Presets and deterministic swarm construction matching the 2D Fireflies demo.

use std::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::Vec3;
use simbiguity_rhythms::{FireflyParams, LineOccluder, RhythmsError, Swarm};
use simbiguity_sky::Place;

/// Side length of the square Smoky Mountains meadow, metres.
pub const FIELD_SIZE: f64 = 60.0;

/// Fixed physics substep (1/120 s) used by `fireflies_advance`.
pub const SUBSTEP_S: f64 = 1.0 / 120.0;

/// Smoky Mountains (Elkmont, Great Smoky Mountains National Park) latitude, degrees.
pub const SMOKY_MOUNTAINS_LAT: f64 = 35.65;

/// Smoky Mountains (Elkmont, Great Smoky Mountains National Park) longitude, degrees.
pub const SMOKY_MOUNTAINS_LON: f64 = -83.53;

/// Default full-moon Julian day: Feb 12, 2025, 04:00 UTC over Smoky Mountains
/// (moon 99.8% lit at 62.6° altitude, horizontal illuminance 0.200 lux, EV100 = -2.30).
pub const FULL_MOON_JD: f64 = 2_460_718.666_666_666_5;

/// First-quarter moon Julian day: June 3, 2025, 03:30 UTC over Elkmont.
pub const QUARTER_MOON_JD: f64 = 2_460_829.645_833_333_5;

/// New-moon (moonless) Julian day: June 25, 2025, 03:30 UTC over Elkmont.
pub const NEW_MOON_JD: f64 = 2_460_851.645_833_333_5;

/// Preset scenario selector matching the interactive browser tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum PresetKind {
    /// 180 fireflies drifting from random dusk flicker into global unison.
    Dusk = 0,
    /// 240 fireflies with 9 m visibility producing travelling waves of light.
    Waves = 1,
    /// 160 fireflies with Ermentrout frequency adaptation entrained by an amber torch.
    Torch = 2,
    /// 240 fireflies split into two out-of-step halves by the dry-stone wall.
    Wall = 3,
}

impl PresetKind {
    /// Decodes a C-ABI numeric preset code (`0 = dusk`, `1 = waves`, `2 = torch`, `3 = wall`).
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Dusk),
            1 => Some(Self::Waves),
            2 => Some(Self::Torch),
            3 => Some(Self::Wall),
            _ => None,
        }
    }

    /// Canonical slug string for this preset.
    pub fn slug(self) -> &'static str {
        match self {
            Self::Dusk => "dusk",
            Self::Waves => "waves",
            Self::Torch => "torch",
            Self::Wall => "wall",
        }
    }

    /// Default configuration for this preset, matching `site/demos/fireflies/state.js`.
    pub fn default_config(self) -> PresetConfig {
        match self {
            Self::Dusk => PresetConfig {
                count: 180,
                epsilon: 0.0015,
                visibility_radius: 90.0,
                adaptation_rate: 0.04,
                torch_enabled: false,
                torch_period: 1.2,
                occluder_enabled: false,
                seed: 42,
                eye_level: true,
            },
            Self::Waves => PresetConfig {
                count: 240,
                epsilon: 0.015,
                visibility_radius: 9.0,
                adaptation_rate: 0.02,
                torch_enabled: false,
                torch_period: 1.2,
                occluder_enabled: false,
                seed: 19,
                eye_level: false,
            },
            Self::Torch => PresetConfig {
                count: 160,
                epsilon: 0.006,
                visibility_radius: 90.0,
                adaptation_rate: 0.14,
                torch_enabled: true,
                torch_period: 1.22,
                occluder_enabled: false,
                seed: 7,
                eye_level: false,
            },
            Self::Wall => PresetConfig {
                count: 240,
                epsilon: 0.015,
                visibility_radius: 9.0,
                adaptation_rate: 0.02,
                torch_enabled: false,
                torch_period: 1.2,
                occluder_enabled: true,
                seed: 19,
                eye_level: false,
            },
        }
    }
}

/// Complete swarm configuration for a firefly meadow preset.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PresetConfig {
    /// Number of fireflies in the meadow.
    pub count: usize,
    /// Mirollo–Strogatz pulse coupling increment `ε`.
    pub epsilon: f64,
    /// Visibility sight range in metres (`<= 0` or `>= field_size * 1.45` means all-to-all).
    pub visibility_radius: f64,
    /// Ermentrout frequency adaptation rate.
    pub adaptation_rate: f64,
    /// Whether the periodic amber torch beacon is active.
    pub torch_enabled: bool,
    /// Periodic torch flash interval, seconds.
    pub torch_period: f64,
    /// Whether the central dry-stone wall line-of-sight occluder is present.
    pub occluder_enabled: bool,
    /// Deterministic RNG seed for initial positions and phases.
    pub seed: u64,
    /// Whether the preset opens at eye level in the grass or hillside orbit.
    pub eye_level: bool,
}

/// Returns the Smoky Mountains observer [`Place`].
pub fn smoky_mountains_place() -> Result<Place, RhythmsError> {
    Place::new(SMOKY_MOUNTAINS_LAT, SMOKY_MOUNTAINS_LON).map_err(|_| {
        RhythmsError::InvalidParameter {
            name: "latitude",
            value: SMOKY_MOUNTAINS_LAT,
        }
    })
}

/// Returns the default full-moon Julian day (June 12, 2025, 03:30 UTC over Elkmont).
pub fn default_night_jd() -> f64 {
    FULL_MOON_JD
}

/// Generates deterministic 3D firefly positions across the square meadow,
/// bit-identical to `crates/simbiguity-rhythms-wasm/src/fireflies.rs`.
pub fn build_meadow_positions(n: usize, field_size: f64, seed: u64) -> Vec<Vec3> {
    let mut rng = Rng::with_stream(seed, 0x51a7_f1ef_1e50_0001);
    let half = 0.5 * field_size;
    let mut positions = Vec::with_capacity(n);
    for _ in 0..n {
        let x = rng.range(-half, half);
        let y = rng.range(0.4, 2.2);
        let z = rng.range(-half, half);
        positions.push(Vec3::new(x, y, z));
    }
    positions
}

/// Returns the dry-stone wall [`LineOccluder`] splitting the meadow at `x = 0`.
///
/// Covers `x ∈ [-0.4, 0.4]`, `y ∈ [0.0, 2.5]`, `z ∈ [-half, half]`, which
/// encloses the full height (`0.4..2.2 m`) and span (`-half..half`) of all
/// fireflies in the meadow so line-of-sight blocking matches the 2D demo while
/// giving the 3D wall realistic proportions.
pub fn meadow_wall(field_size: f64) -> LineOccluder {
    let half = 0.5 * field_size;
    LineOccluder {
        min: Vec3::new(-0.4, 0.0, -half),
        max: Vec3::new(0.4, 2.5, half),
    }
}

/// Maps a finite slider visibility radius into the engine radius (`∞` when all-to-all).
pub fn resolve_visibility_radius(visibility_radius: f64, field_size: f64) -> f64 {
    if !visibility_radius.is_finite()
        || visibility_radius <= 0.0
        || visibility_radius >= field_size * 1.45
    {
        f64::INFINITY
    } else {
        visibility_radius
    }
}

/// Builds a [`Swarm`] from a [`PresetConfig`] and `field_size` with parameters
/// bit-identical to `simbiguity-rhythms-wasm`.
pub fn build_swarm(config: &PresetConfig, field_size: f64) -> Result<Swarm, RhythmsError> {
    if !field_size.is_finite() || field_size <= 0.0 {
        return Err(RhythmsError::InvalidParameter {
            name: "field_size",
            value: field_size,
        });
    }
    let capped_n = config.count.min(2000);
    let radius = resolve_visibility_radius(config.visibility_radius, field_size);
    let params = FireflyParams {
        natural_period_s: 1.0,
        period_spread: 0.04,
        epsilon: config.epsilon,
        concavity: 3.0,
        visibility_radius: radius,
        adaptation_rate: config.adaptation_rate,
        min_frequency_ratio: 0.65,
        max_frequency_ratio: 1.50,
        flash_decay_s: 0.14,
        refractory_s: 0.04,
    };
    let positions = build_meadow_positions(capped_n, field_size, config.seed);
    let mut swarm = Swarm::new(positions, params, config.seed)?;
    if config.torch_enabled {
        swarm.add_led(config.torch_period)?;
    }
    if config.occluder_enabled {
        swarm.add_occluder(meadow_wall(field_size));
    }
    Ok(swarm)
}
