//! Alpine valley presets (`simbiguity_terrain::Heightfield`), camera framing,
//! and alpine daylight lighting for `simbiguity-glaciers-wasm`.

use std::vec;
use std::vec::Vec;

use simbiguity_glaciers::{
    Boundary, Glacier, GlacierError, GlacierParams, MassBalanceParams, SlidingParams,
};
use simbiguity_math::float::{clamp_f64, sin_cos, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::{apply_outdoor_atmosphere, LightSource, OrbitCamera, Scene};
use simbiguity_sky::atmosphere::{aerosol_depth, rayleigh_depth, sunlight, WAVELENGTHS};
use simbiguity_sky::sun::solar_position;
use simbiguity_sky::{Place, UtcDateTime};
use simbiguity_terrain::Heightfield;

use crate::valley::{apply_carving_step, build_valley_heightfield};

/// Grid resolution per axis for the interactive 3D glacier showcase.
pub const GRID_N: usize = 48;

/// Horizontal cell spacing in metres (`48 * 166.67 m ≈ 8.0 km` alpine massif).
pub const CELL_SIZE_M: f64 = 166.666_666_666_666_66;

/// Total world span per horizontal axis in metres.
pub const WORLD_SPAN_M: f64 = (GRID_N as f64) * CELL_SIZE_M;

/// Base elevation offset subtracted before scaling into render units, metres.
pub const BASE_ELEV_M: f64 = 1400.0;

/// Scale from world horizontal metres to render units (`8 km -> 16 units`).
pub const HORIZ_SCALE: f64 = 16.0 / WORLD_SPAN_M;

/// Vertical exaggeration factor so valley glaciers and carved troughs read
/// clearly in 3D perspective.
pub const VERT_SCALE: f64 = 0.0024;

/// Historical terminus snapshot recorded during a warming century.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TerminusRecord {
    /// Year within the warming century (or simulation year).
    pub year: f64,
    /// Down-valley `x` coordinate of the glacier snout, metres.
    pub x_m: f64,
    /// Cross-valley `z` coordinate of the glacier snout, metres.
    pub z_m: f64,
    /// Bed elevation at the glacier snout, metres.
    pub bed_elevation_m: f64,
    /// Effective ELA at the time of recording, metres.
    pub ela_m: f64,
}

/// Interactive glacier showcase scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneKind {
    /// A glacier growing from high alpine snowfields into a winding valley tongue.
    Grow = 0,
    /// A warming century: steady valley glacier retreating with historical terminus markers.
    Retreat = 1,
    /// Millennial carving: a sharp V-shaped river valley widened into a U-shaped glacial trough.
    Carve = 2,
}

impl SceneKind {
    /// Parses a numeric scene code (`0`, `1`, `2`) into a [`SceneKind`].
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Grow),
            1 => Some(Self::Retreat),
            2 => Some(Self::Carve),
            _ => None,
        }
    }

    /// Stable string slug used in URLs and JSON readouts.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Grow => "grow",
            Self::Retreat => "retreat",
            Self::Carve => "carve",
        }
    }

    /// Default baseline ELA in metres for this scenario.
    pub const fn default_ela(self) -> f64 {
        match self {
            Self::Grow => 2820.0,
            Self::Retreat => 2680.0,
            Self::Carve => 2780.0,
        }
    }

    /// Default linear mass-balance gradient (`yr⁻¹`).
    pub const fn default_gradient(self) -> f64 {
        match self {
            Self::Grow => 0.0065,
            Self::Retreat => 0.0065,
            Self::Carve => 0.0070,
        }
    }

    /// Default climate temperature anomaly (`°C`) after warmup.
    pub const fn default_warming(self) -> f64 {
        match self {
            Self::Grow => 0.0,
            Self::Retreat => 2.6,
            Self::Carve => 0.0,
        }
    }
}

/// Maps world coordinates `(x_m, elev_m, z_m)` into renderer coordinates.
#[inline]
pub(crate) fn world_to_render(world: Vec3) -> Vec3 {
    let half = 0.5 * WORLD_SPAN_M;
    Vec3::new(
        (world.x - half) * HORIZ_SCALE,
        (world.y - BASE_ELEV_M) * VERT_SCALE,
        (world.z - half) * HORIZ_SCALE,
    )
}

/// Builds the initial warmed-up [`Glacier`], [`Heightfield`], original uncarved
/// bed snapshot, and terminus history for `kind`.
pub(crate) fn build_preset_glacier(
    kind: SceneKind,
) -> Result<(Glacier, Heightfield, Vec<f64>, Vec<TerminusRecord>), GlacierError> {
    let mut hf = build_valley_heightfield(kind);
    let initial_bed = hf.heights.clone();

    let params = GlacierParams {
        balance: MassBalanceParams {
            ela_m: kind.default_ela(),
            gradient_per_year: kind.default_gradient(),
            max_accumulation_m_per_yr: 2.6,
            min_ablation_m_per_yr: -10.0,
            temp_offset_c: 0.0,
            ..MassBalanceParams::default()
        },
        sliding: SlidingParams {
            sliding_coeff: match kind {
                SceneKind::Carve => 2.4e-17,
                _ => 1.6e-17,
            },
            weertman_m: 2.0,
            abrasion_coeff: 2.0e-4,
        },
        terminus_min_thickness: 5.0,
        ..GlacierParams::default()
    };

    let mut glacier = Glacier::with_params(GRID_N, GRID_N, &hf.heights, CELL_SIZE_M, params)?;
    glacier.set_boundary(Boundary::OpenEnds);

    let mut history: Vec<TerminusRecord> = vec![];

    match kind {
        SceneKind::Grow => {
            // Seed thin high-altitude snowfields above ELA and flow for 130 years into a
            // dramatic valley tongue reaching mid-valley.
            let ela = glacier.effective_ela();
            let seed_h: Vec<f64> = hf
                .heights
                .iter()
                .map(|&b| clamp_f64((b - ela) * 0.14, 0.0, 55.0))
                .collect();
            glacier.set_thickness(&seed_h)?;
            for _ in 0..26 {
                glacier.step_years(5.0);
            }
            if let Some(term) = glacier.terminus() {
                history.push(TerminusRecord {
                    year: glacier.elapsed_years(),
                    x_m: term.x,
                    z_m: term.z,
                    bed_elevation_m: term.bed_elevation,
                    ela_m: glacier.effective_ela(),
                });
            }
        }
        SceneKind::Retreat => {
            // Phase 1: grow a mature cool-climate valley glacier (ELA 2680 m) over 140 years.
            let ela = glacier.effective_ela();
            let seed_h: Vec<f64> = hf
                .heights
                .iter()
                .map(|&b| clamp_f64((b - ela) * 0.16, 0.0, 65.0))
                .collect();
            glacier.set_thickness(&seed_h)?;
            for _ in 0..28 {
                glacier.step_years(5.0);
            }
            if let Some(term) = glacier.terminus() {
                history.push(TerminusRecord {
                    year: 0.0,
                    x_m: term.x,
                    z_m: term.z,
                    bed_elevation_m: term.bed_elevation,
                    ela_m: glacier.effective_ela(),
                });
            }
            // Phase 2: warm by +2.6 °C across a 100-year warming century, recording terminus every 20 yr.
            let warming_target = kind.default_warming();
            for step in 1..=5 {
                let yr = (step as f64) * 20.0;
                let dt_c = warming_target * (yr / 100.0);
                glacier.set_climate(dt_c, 1.0)?;
                glacier.step_years(10.0);
                glacier.step_years(10.0);
                if let Some(term) = glacier.terminus() {
                    history.push(TerminusRecord {
                        year: yr,
                        x_m: term.x,
                        z_m: term.z,
                        bed_elevation_m: term.bed_elevation,
                        ela_m: glacier.effective_ela(),
                    });
                }
            }
        }
        SceneKind::Carve => {
            // Grow a valley glacier inside the V-gorge and run accelerated glacial abrasion
            // so the V-apex widens and deepens into a textbook flat-bottomed U-shaped trough.
            let ela = glacier.effective_ela();
            let seed_h: Vec<f64> = hf
                .heights
                .iter()
                .map(|&b| clamp_f64((b - ela) * 0.16, 0.0, 60.0))
                .collect();
            glacier.set_thickness(&seed_h)?;
            for _ in 0..16 {
                glacier.step_years(5.0);
            }
            for _ in 0..32 {
                glacier.step_years(5.0);
                apply_carving_step(&mut glacier, &mut hf, 5.0, 720.0);
            }
            if let Some(term) = glacier.terminus() {
                history.push(TerminusRecord {
                    year: glacier.elapsed_years(),
                    x_m: term.x,
                    z_m: term.z,
                    bed_elevation_m: term.bed_elevation,
                    ela_m: glacier.effective_ela(),
                });
            }
        }
    }

    Ok((glacier, hf, initial_bed, history))
}

/// Framing orbit camera for each scenario preset (pulls back cleanly so the
/// full 8 km alpine massif, cirque peaks, glacier tongue, and valley mouth fit
/// inside the 4:3 viewport with breathing room).
pub(crate) fn preset_camera(kind: SceneKind) -> OrbitCamera {
    let (target, yaw, pitch, distance) = match kind {
        SceneKind::Grow => (Vec3::new(0.0, 2.5, 0.0), 0.72, 0.36, 22.0),
        SceneKind::Retreat => (Vec3::new(0.3, 2.4, 0.0), 0.66, 0.38, 22.4),
        SceneKind::Carve => (Vec3::new(-0.2, 2.4, 0.0), 0.14, 0.32, 21.2),
    };
    OrbitCamera {
        target,
        distance,
        yaw,
        pitch,
        ..OrbitCamera::default()
    }
}

/// Applies crisp `simbiguity-sky` alpine daylight, physical Rayleigh/aerosol
/// sky dome and mountain haze (`Atmosphere`), and outdoor `SkyIbl` to `scene`.
pub(crate) fn apply_alpine_lighting(scene: &mut Scene) {
    let turb = 1.85;
    let (elev, azim) = match (Place::new(46.5, 0.0), UtcDateTime::new(2025, 7, 15, 10.8)) {
        (Ok(place), Ok(dt)) => match solar_position(&dt, &place) {
            Ok(p) => (p.elevation.clamp(28.0, 58.0), p.azimuth),
            Err(_) => (42.0, 145.0),
        },
        _ => (42.0, 145.0),
    };
    let (se, ce) = sin_cos(elev.to_radians());
    let (sa, ca) = sin_cos((azim - 185.0).to_radians());
    let sun_dir = Vec3::new(ce * sa, se, ce * ca)
        .normalize()
        .unwrap_or(Vec3::Y);
    let sun = sunlight(elev, turb).ok();
    let sun_color = sun.map_or([1.0, 0.96, 0.89], |s| {
        [s.color[0] as f32, s.color[1] as f32, s.color[2] as f32]
    });
    let sun_lux = sun.map_or(72_000.0, |s| s.lux.clamp(54_000.0, 92_000.0));
    let sky_lux = 8_600.0;
    let sky_color = [0.24f32, 0.52, 0.96];
    let tau_r = [
        rayleigh_depth(WAVELENGTHS[0]),
        rayleigh_depth(WAVELENGTHS[1]),
        rayleigh_depth(WAVELENGTHS[2]),
    ];
    let tau_a = [
        aerosol_depth(WAVELENGTHS[0], turb),
        aerosol_depth(WAVELENGTHS[1], turb),
        aerosol_depth(WAVELENGTHS[2], turb),
    ];

    apply_outdoor_atmosphere(
        scene, sun_dir, sun_lux, sun_color, sky_lux, sky_color, tau_r, tau_a, turb, 13.7, 1,
    );

    // Subtle cool sky bounce so shadowed glacier walls & granite faces stay legible.
    let dir2 = Vec3::new(0.55, 0.45, -0.70);
    let len2 = sqrt(dir2.x * dir2.x + dir2.y * dir2.y + dir2.z * dir2.z);
    scene.lights.push(LightSource::Sun {
        direction: Vec3::new(dir2.x / len2, dir2.y / len2, dir2.z / len2),
        color: [0.68, 0.82, 1.0],
        lux: 11_000.0,
    });
}
