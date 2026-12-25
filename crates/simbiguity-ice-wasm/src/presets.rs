//! Showcase presets, camera framing, and winter/polar lighting for
//! `simbiguity-ice-wasm`.

use simbiguity_core::{Seconds, Simulation};
use simbiguity_ice::{
    ColumnConfig, ColumnForcing, ColumnInput, IceColumn, IceError, IcePack, PackForcing,
    PackParams, SECONDS_PER_DAY,
};
use simbiguity_math::float::sqrt;
use simbiguity_math::Vec3;
use simbiguity_render::{LightSource, OrbitCamera, Scene};
use simbiguity_snow::{fresh_snow_density, snow_conductivity};

/// Interactive pack grid resolution (`32x32` keeps 3D mesh rebuilds crisp and fast).
pub const PACK_N: usize = 32;

/// The five showcase presets for the frozen-lake and polar-sea demo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetKind {
    /// Autumn cooling & turnover through 4 °C into inverse stratification.
    Turnover = 0,
    /// Clear glassy black ice with trapped bubble strings and safety badges.
    BlackIce = 1,
    /// Heavy snow insulating the freeze, depressing freeboard, and flooding into snow-ice.
    SnowFlood = 2,
    /// Gold's safe-load rule (P = A h²) with walker, snowmobile, and car on the ice.
    SafeLoad = 3,
    /// Polar sea at 35 psu: −1.92 °C freezing, brine plumes, wind ridges, and steaming leads.
    PolarSea = 4,
}

impl PresetKind {
    /// Parses a numeric preset code (`0..=4`).
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Turnover),
            1 => Some(Self::BlackIce),
            2 => Some(Self::SnowFlood),
            3 => Some(Self::SafeLoad),
            4 => Some(Self::PolarSea),
            _ => None,
        }
    }

    /// Stable slug used in URL hashes and JSON readouts.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Turnover => "turnover",
            Self::BlackIce => "black-ice",
            Self::SnowFlood => "snow-flood",
            Self::SafeLoad => "safe-load",
            Self::PolarSea => "polar-sea",
        }
    }

    /// Whether this preset starts in 2D polar pack-ice mode.
    pub const fn is_polar_sea(self) -> bool {
        matches!(self, Self::PolarSea)
    }
}

/// Default weather/salinity parameters for a preset.
#[derive(Debug, Clone, Copy)]
pub struct PresetDefaults {
    /// Air temperature, °C.
    pub air_temp_c: f64,
    /// Signed wind speed (`+` onshore/converging, `−` offshore/diverging), m/s.
    pub wind_m_s: f64,
    /// Snowfall rate, m/day.
    pub snowfall_m_per_day: f64,
    /// Water salinity, psu.
    pub salinity_psu: f64,
    /// Active load highlight (`0 = all`, `1 = walker`, `2 = snowmobile`, `3 = car`, `4 = truck`).
    pub active_load: u32,
}

impl PresetKind {
    /// Default parameters for this preset.
    pub const fn defaults(self) -> PresetDefaults {
        match self {
            Self::Turnover => PresetDefaults {
                air_temp_c: -8.0,
                wind_m_s: 4.0,
                snowfall_m_per_day: 0.0,
                salinity_psu: 0.0,
                active_load: 1,
            },
            Self::BlackIce => PresetDefaults {
                air_temp_c: -12.0,
                wind_m_s: 2.0,
                snowfall_m_per_day: 0.0,
                salinity_psu: 0.0,
                active_load: 1,
            },
            Self::SnowFlood => PresetDefaults {
                air_temp_c: -10.0,
                wind_m_s: 5.0,
                snowfall_m_per_day: 0.04,
                salinity_psu: 0.0,
                active_load: 2,
            },
            Self::SafeLoad => PresetDefaults {
                air_temp_c: -12.0,
                wind_m_s: 2.5,
                snowfall_m_per_day: 0.0,
                salinity_psu: 0.0,
                active_load: 3,
            },
            Self::PolarSea => PresetDefaults {
                air_temp_c: -18.0,
                wind_m_s: 12.0,
                snowfall_m_per_day: 0.005,
                salinity_psu: 35.0,
                active_load: 0,
            },
        }
    }
}

/// Computes physical snow density and conductivity from `simbiguity-snow` for
/// the given air temperature (clamped to typical settled lake snowpack).
pub(crate) fn snow_props_for_temp(air_temp_c: f64) -> (f64, f64) {
    // Fresh snow compacts quickly on a windy lake; blend fresh density with settled 260 kg/m³.
    let rho_fresh = fresh_snow_density(air_temp_c.min(-0.5));
    let rho = (0.45 * rho_fresh + 0.55 * 300.0).clamp(120.0, 420.0);
    let k = snow_conductivity(rho).clamp(0.08, 0.45);
    (rho, k)
}

/// Builds and warms the initial [`IceColumn`] and [`IcePack`] for `kind`.
#[cold]
#[inline(never)]
pub(crate) fn build_preset_sim(kind: PresetKind) -> Result<(IceColumn, IcePack), IceError> {
    let d = kind.defaults();
    let (snow_rho, snow_k) = snow_props_for_temp(d.air_temp_c);

    let (init_temp, init_black, init_snow, warmup_days) = match kind {
        PresetKind::Turnover => (7.5, 0.0, 0.0, 14.0),
        PresetKind::BlackIce => (3.98, 0.05, 0.0, 1.0),
        PresetKind::SnowFlood => (3.98, 0.24, 0.16, 6.0),
        PresetKind::SafeLoad => (3.98, 0.15, 0.0, 0.0),
        PresetKind::PolarSea => (-1.5, 0.18, 0.04, 8.0),
    };

    let mut col = IceColumn::new(ColumnConfig {
        depth_m: 12.0,
        n_layers: 24,
        initial_temp_c: init_temp,
        initial_salinity_psu: d.salinity_psu,
        initial_black_ice_m: init_black,
        initial_snow_ice_m: 0.0,
        initial_snow_depth_m: init_snow,
        snow_density_kg_m3: snow_rho,
        snow_conductivity_w_m_k: snow_k,
        seed: 101 + (kind as u64),
        ..ColumnConfig::default()
    })?;

    col.apply(ColumnInput::Forcing(ColumnForcing {
        air_temp_c: d.air_temp_c,
        wind_speed_m_s: d.wind_m_s.abs(),
        snowfall_m_per_day: d.snowfall_m_per_day,
        snow_density_kg_m3: snow_rho,
        snow_conductivity_w_m_k: snow_k,
    }));

    let whole_days = warmup_days as usize;
    for _ in 0..whole_days {
        col.step(Seconds(SECONDS_PER_DAY));
    }

    // Build 2D sea-ice pack with an Arctic coastal ridge barrier along the back-right shore.
    let mut pack = IcePack::new(
        PACK_N,
        PACK_N,
        0.92,
        0.48,
        PackParams {
            cell_size_m: 400.0,
            salinity_psu: d.salinity_psu.max(30.0),
            seed: 707 + (kind as u64),
            ..PackParams::default()
        },
    )?;
    // Coastal rocky peninsula along the far-right (+x) edge so onshore wind piles ridges
    // and offshore wind opens coastal leads.
    for y in 0..PACK_N {
        let coast_depth = if !(6..=PACK_N - 7).contains(&y) { 3 } else { 2 };
        for dx in 0..coast_depth {
            pack.set_land(PACK_N - 1 - dx, y, true);
        }
    }
    pack.perturb_floes(0.18);

    if kind == PresetKind::PolarSea {
        // Warm up pack with moderate onshore + divergence wind so broken floes,
        // a parted steaming lead, and piled coastal pressure ridges all read clearly.
        let warm_forcing = PackForcing {
            wind_u: 7.5,
            wind_v: 1.5,
            wind_divergence_x: 3.0,
            air_temp_c: d.air_temp_c,
            refreeze_leads: true,
        };
        for _ in 0..6 {
            pack.step_with_forcing(3_600.0, warm_forcing);
        }
    }

    Ok((col, pack))
}

/// Default framing orbit camera for each preset.
pub(crate) fn preset_camera(kind: PresetKind) -> OrbitCamera {
    let (target, yaw, pitch, distance) = match kind {
        PresetKind::Turnover => (Vec3::new(0.0, -0.75, 0.4), 0.18, 0.34, 15.8),
        PresetKind::BlackIce => (Vec3::new(0.0, -0.45, 0.3), 0.38, 0.44, 14.6),
        PresetKind::SnowFlood => (Vec3::new(0.0, -0.50, 0.3), 0.46, 0.46, 15.0),
        PresetKind::SafeLoad => (Vec3::new(0.0, -0.35, 0.2), 0.32, 0.42, 14.2),
        PresetKind::PolarSea => (Vec3::new(0.0, -0.45, 0.1), 0.56, 0.50, 15.6),
    };
    OrbitCamera {
        target,
        distance,
        yaw,
        pitch,
        ..OrbitCamera::default()
    }
}

/// Applies crisp winter boreal / polar sunlight and sky fill to `scene`.
#[inline(never)]
pub(crate) fn apply_winter_lighting(scene: &mut Scene, is_polar: bool) {
    scene.lights.clear();
    if is_polar {
        // Low Arctic twilight-gold sun skimming across ridges and steaming leads.
        scene.ev100 = 13.2;
        scene.ambient_lux = 4_200.0;
        scene.clear = [0.46, 0.60, 0.78, 1.0];
        let d1 = Vec3::new(-0.72, 0.34, 0.60);
        let l1 = sqrt(d1.x * d1.x + d1.y * d1.y + d1.z * d1.z);
        scene.lights.push(LightSource::Sun {
            direction: Vec3::new(d1.x / l1, d1.y / l1, d1.z / l1),
            color: [1.0, 0.89, 0.76],
            lux: 38_000.0,
        });
        let d2 = Vec3::new(0.60, 0.55, -0.58);
        let l2 = sqrt(d2.x * d2.x + d2.y * d2.y + d2.z * d2.z);
        scene.lights.push(LightSource::Sun {
            direction: Vec3::new(d2.x / l2, d2.y / l2, d2.z / l2),
            color: [0.56, 0.76, 1.0],
            lux: 11_000.0,
        });
    } else {
        // Crisp winter alpine daylight over a dark frozen boreal lake.
        scene.ev100 = 13.6;
        scene.ambient_lux = 5_000.0;
        scene.clear = [0.60, 0.76, 0.93, 1.0];
        let d1 = Vec3::new(-0.52, 0.56, 0.65);
        let l1 = sqrt(d1.x * d1.x + d1.y * d1.y + d1.z * d1.z);
        scene.lights.push(LightSource::Sun {
            direction: Vec3::new(d1.x / l1, d1.y / l1, d1.z / l1),
            color: [1.0, 0.95, 0.86],
            lux: 44_000.0,
        });
        let d2 = Vec3::new(0.55, 0.45, -0.70);
        let l2 = sqrt(d2.x * d2.x + d2.y * d2.y + d2.z * d2.z);
        scene.lights.push(LightSource::Sun {
            direction: Vec3::new(d2.x / l2, d2.y / l2, d2.z / l2),
            color: [0.66, 0.82, 1.0],
            lux: 12_000.0,
        });
    }
}
