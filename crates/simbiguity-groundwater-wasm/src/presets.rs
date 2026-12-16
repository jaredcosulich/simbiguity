//! Preset builders, camera framing, and lighting for `simbiguity-groundwater-wasm`.

use std::vec;
use std::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_groundwater::{
    Aquifer, AquiferConfig, AquiferMode, DissolutionKinetics, GroundwaterError, KarstConfig,
    KarstNetwork, SpeleothemConfig, SpeleothemSite, Well, SECONDS_PER_YEAR,
};
use simbiguity_math::float::{cos, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::{LightSource, OrbitCamera, Scene};

/// Grid columns for the hillside / karst cross-section aquifer.
pub const HILL_NX: usize = 32;
/// Grid rows for the hillside / karst aquifer strip (depth into page).
pub const HILL_NY: usize = 10;
/// Grid dimension for the plan-view well Thiem aquifer (`WELL_N × WELL_N`).
pub const WELL_N: usize = 25;

/// Interactive caves & groundwater showcase presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetKind {
    /// Rain on the hill: unconfined water-table mound and hill-foot springs.
    Hillside = 0,
    /// Pump a well: plan-view Thiem cone of depression and spring drying.
    Well = 1,
    /// Ten thousand years: fracture dissolution racing to karst breakthrough.
    Karst = 2,
    /// Cave chamber: headlamp-lit dripping stalactites and stalagmites over millennia.
    Chamber = 3,
}

impl PresetKind {
    /// Parses a numeric preset code (`0..=3`) into a [`PresetKind`].
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Hillside),
            1 => Some(Self::Well),
            2 => Some(Self::Karst),
            3 => Some(Self::Chamber),
            _ => None,
        }
    }

    /// Stable string slug used in URLs and JSON readouts.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Hillside => "hillside",
            Self::Well => "well",
            Self::Karst => "karst",
            Self::Chamber => "chamber",
        }
    }

    /// Default annual rainfall recharge (mm/yr).
    pub const fn default_rain_mm_yr(self) -> f64 {
        match self {
            Self::Hillside => 650.0,
            Self::Well => 280.0,
            Self::Karst => 700.0,
            Self::Chamber => 500.0,
        }
    }

    /// Default well pumping rate (L/s).
    pub const fn default_well_l_s(self) -> f64 {
        match self {
            Self::Hillside => 0.0,
            Self::Well => 10.0,
            Self::Karst => 0.0,
            Self::Chamber => 0.0,
        }
    }

    /// Default soil $P_{\text{CO}_2}$ (atm).
    pub const fn default_soil_pco2(self) -> f64 {
        match self {
            Self::Hillside => 0.02,
            Self::Well => 0.015,
            Self::Karst => 0.02,
            Self::Chamber => 0.012,
        }
    }

    /// Default cave air $P_{\text{CO}_2}$ (atm).
    pub const fn default_cave_pco2(self) -> f64 {
        match self {
            Self::Hillside => 0.0005,
            Self::Well => 0.0005,
            Self::Karst => 0.0005,
            Self::Chamber => 0.0004,
        }
    }
}

/// Evaluates the limestone hillside ground elevation (m) at normalized
/// horizontal position `u` in `[0, 1]` and cross-section depth `v` in `[0, 1]`.
pub(crate) fn hillside_surface_m(u: f64, v: f64) -> f64 {
    // High limestone plateau/ridge on left-center sloping down to a valley floor at right.
    let ridge = 14.0
        + 34.0 * 0.5 * (1.0 + cos(core::f64::consts::PI * ((u - 0.14) / 0.82).clamp(0.0, 1.0)));
    let gentle_undulation = 1.6 * cos(v * core::f64::consts::TAU) * (1.0 - 0.5 * u);
    (ridge + gentle_undulation).max(12.0)
}

/// Builds the initial [`Aquifer`], [`KarstNetwork`], [`SpeleothemSite`]s, and
/// hillside surface elevation grid for `kind`.
pub(crate) fn build_preset_models(
    kind: PresetKind,
) -> Result<(Aquifer, KarstNetwork, Vec<SpeleothemSite>, Vec<f64>), GroundwaterError> {
    let mut rng = Rng::new(2026_0421);

    let (mut aquifer, surface_elev) = match kind {
        PresetKind::Hillside | PresetKind::Karst | PresetKind::Chamber => {
            build_hillside_aquifer(kind)?
        }
        PresetKind::Well => build_well_aquifer(kind)?,
    };

    let karst_cfg = KarstConfig {
        nx: 10,
        ny: 5,
        dx_m: 32.0,
        dy_m: 18.0,
        fracture_width_m: 1.0,
        initial_aperture_m: 1.05e-4,
        aperture_log_sigma: 0.36,
        max_aperture_m: 0.36,
        inlet_head_m: 34.0,
        outlet_head_m: 12.0,
        temp_c: 10.0,
        soil_pco2_atm: kind.default_soil_pco2(),
        inlet_saturation: 0.0,
        kinetics: DissolutionKinetics::default(),
        ..KarstConfig::default()
    };
    let mut karst = KarstNetwork::new(karst_cfg, &mut rng)?;
    if kind == PresetKind::Karst {
        karst.step_years(2500.0)?;
    }

    let speleothems = build_chamber_sites(kind)?;
    let _ = aquifer.solve_steady();
    Ok((aquifer, karst, speleothems, surface_elev))
}

fn build_hillside_aquifer(kind: PresetKind) -> Result<(Aquifer, Vec<f64>), GroundwaterError> {
    let mut cfg = AquiferConfig::new(HILL_NX, HILL_NY, 25.0, AquiferMode::Unconfined, 8.0e-6);
    cfg.initial_head_m = 18.0;
    cfg.base_elevation_m = 0.0;
    let mut aq = Aquifer::new(cfg)?;
    let mut surf = vec![0.0; HILL_NX * HILL_NY];
    for r in 0..HILL_NY {
        let v = r as f64 / (HILL_NY - 1) as f64;
        for c in 0..HILL_NX {
            let u = c as f64 / (HILL_NX - 1) as f64;
            let z = hillside_surface_m(u, v);
            surf[r * HILL_NX + c] = z;
            if c == HILL_NX - 1 {
                aq.set_fixed_head(c, r, Some(12.0))?;
            } else {
                aq.set_ground_surface(c, r, Some(z))?;
            }
        }
    }
    let rain_m_s = (kind.default_rain_mm_yr() / 1000.0) / SECONDS_PER_YEAR;
    aq.set_uniform_recharge(rain_m_s)?;
    aq.solve_steady()?;
    Ok((aq, surf))
}

fn build_well_aquifer(kind: PresetKind) -> Result<(Aquifer, Vec<f64>), GroundwaterError> {
    let mut cfg = AquiferConfig::new(
        WELL_N,
        WELL_N,
        16.0,
        AquiferMode::Confined { thickness_m: 20.0 },
        1.0e-4,
    );
    cfg.initial_head_m = 28.0;
    let mut aq = Aquifer::new(cfg)?;
    let mut surf = vec![34.0; WELL_N * WELL_N];
    for r in 0..WELL_N {
        for c in 0..WELL_N {
            if r == 0 || r == WELL_N - 1 || c == 0 {
                aq.set_fixed_head(c, r, Some(28.0))?;
            } else if c == WELL_N - 1 {
                surf[r * WELL_N + c] = 25.8;
                aq.set_ground_surface(c, r, Some(25.8))?;
            } else {
                let u = c as f64 / (WELL_N - 1) as f64;
                surf[r * WELL_N + c] = 35.0 - 8.5 * u;
            }
        }
    }
    let rain_m_s = (kind.default_rain_mm_yr() / 1000.0) / SECONDS_PER_YEAR;
    aq.set_uniform_recharge(rain_m_s)?;
    let center = WELL_N / 2;
    aq.add_well(Well::new(
        center,
        center,
        kind.default_well_l_s() * 1e-3,
        0.25,
    )?)?;
    aq.solve_steady()?;
    Ok((aq, surf))
}

fn build_chamber_sites(kind: PresetKind) -> Result<Vec<SpeleothemSite>, GroundwaterError> {
    let drip_intervals = [18.0, 28.0, 42.0, 24.0, 55.0];
    let chamber_heights = [3.99, 4.53, 4.64, 4.44, 3.92];
    let mut speleothems = Vec::with_capacity(drip_intervals.len());
    for i in 0..drip_intervals.len() {
        let mut site = SpeleothemSite::new(SpeleothemConfig {
            temp_c: 10.0,
            soil_pco2_atm: kind.default_soil_pco2(),
            cave_pco2_atm: kind.default_cave_pco2(),
            drip_interval_s: drip_intervals[i],
            film_thickness_m: 1.0e-4,
            chamber_height_m: chamber_heights[i],
            straw_radius_m: 0.006,
            ..SpeleothemConfig::default()
        })?;
        let warmup_yr = if kind == PresetKind::Chamber {
            2600.0 + (i as f64) * 380.0
        } else {
            1000.0
        };
        site.step_years(warmup_yr)?;
        speleothems.push(site);
    }
    Ok(speleothems)
}

/// Default orbit camera framing for each preset.
pub(crate) fn preset_camera(kind: PresetKind) -> OrbitCamera {
    let (target, yaw, pitch, distance) = match kind {
        PresetKind::Hillside => (Vec3::new(0.0, 1.8, 0.0), 0.36, 0.34, 17.5),
        PresetKind::Well => (Vec3::new(0.0, 1.3, 0.0), 0.62, 0.72, 18.0),
        PresetKind::Karst => (Vec3::new(0.0, 1.7, 0.0), 0.24, 0.28, 16.8),
        PresetKind::Chamber => (Vec3::new(0.0, 1.85, 0.0), 0.14, 0.08, 7.6),
    };
    OrbitCamera {
        target,
        distance,
        yaw,
        pitch,
        ..OrbitCamera::default()
    }
}

/// Configures daylight or subterranean headlamp lighting for `kind`.
pub(crate) fn apply_preset_lighting(scene: &mut Scene, kind: PresetKind) {
    scene.lights.clear();
    match kind {
        PresetKind::Hillside | PresetKind::Well | PresetKind::Karst => {
            scene.ev100 = 13.5;
            scene.ambient_lux = 5_500.0;
            scene.clear = [0.68, 0.82, 0.94, 1.0];

            let d1 = norm(Vec3::new(-0.45, 0.68, 0.58));
            scene.lights.push(LightSource::Sun {
                direction: d1,
                lux: 44_000.0,
                color: [1.0, 0.96, 0.88],
            });
            let d2 = norm(Vec3::new(0.55, 0.35, -0.75));
            scene.lights.push(LightSource::Sun {
                direction: d2,
                lux: 11_000.0,
                color: [0.72, 0.84, 1.0],
            });
        }
        PresetKind::Chamber => {
            // Subterranean cave darkness lit dramatically by an explorer's warm LED headlamp.
            scene.ev100 = 4.2;
            scene.ambient_lux = 2.8;
            scene.clear = [0.03, 0.04, 0.06, 1.0];

            // Primary explorer headlamp spotlight aimed across the speleothem gallery.
            let spot_pos = Vec3::new(1.1, 2.1, 6.4);
            let spot_dir = norm(Vec3::new(-0.14, -0.06, -1.0));
            scene.lights.push(LightSource::Spot {
                position: spot_pos,
                direction: spot_dir,
                lumens: 1_850.0,
                inner: 0.36,
                outer: 0.82,
                range: 18.0,
                color: [1.0, 0.91, 0.76],
            });

            // Warm cave-wall lantern bounce illuminating stalactite translucency.
            scene.lights.push(LightSource::Point {
                position: Vec3::new(-2.4, 1.6, 2.2),
                lumens: 380.0,
                range: 12.0,
                color: [0.96, 0.78, 0.56],
            });

            // Cool subtle blue reflection off the underground rimstone pool.
            scene.lights.push(LightSource::Point {
                position: Vec3::new(1.8, 0.35, 1.5),
                lumens: 140.0,
                range: 9.0,
                color: [0.46, 0.74, 0.96],
            });
        }
    }
}

#[inline]
fn norm(v: Vec3) -> Vec3 {
    let l = sqrt(v.x * v.x + v.y * v.y + v.z * v.z).max(1e-12);
    Vec3::new(v.x / l, v.y / l, v.z / l)
}
