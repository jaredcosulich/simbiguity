//! Scenario presets, historical Manchester peppered-moth reference markers
//! (Haldane 1924; Kettlewell 1955; Cook 2003), camera framing, and woodland
//! lighting for `simbiguity-evolution-wasm`.

use simbiguity_math::float::{clamp_f64, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::{LightSource, OrbitCamera, Scene};

/// Interactive showcase presets matching the five scenarios in the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PresetKind {
    /// 1848: clean pale lichen woods — *typica* camouflaged, rare *carbonaria* eaten.
    Clean1848 = 0,
    /// Industrial Manchester 1848 → 1895 — soot blackens bark, *carbonaria* sweeps past 98%.
    Industrial1895 = 1,
    /// Clean Air Act 1956 → 2000 recovery — lichen returns, *carbonaria* declines below 10%.
    Recovery2000 = 2,
    /// Drift lab: 200 neutral Wright-Fisher lines (N = 10 / 50 / 500), 1/2N fixation & 4N waiting time.
    DriftLab = 3,
    /// City-to-countryside stepping-stone cline from sooty city trunks to clean rural woods.
    Cline = 4,
}

impl PresetKind {
    /// Parses a numeric preset code (`0..=4`) into a [`PresetKind`].
    pub const fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Clean1848),
            1 => Some(Self::Industrial1895),
            2 => Some(Self::Recovery2000),
            3 => Some(Self::DriftLab),
            4 => Some(Self::Cline),
            _ => None,
        }
    }

    /// Stable lowercase slug used in URL hashes and JSON readouts.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Clean1848 => "clean-1848",
            Self::Industrial1895 => "industrial-1895",
            Self::Recovery2000 => "recovery-2000",
            Self::DriftLab => "drift-lab",
            Self::Cline => "cline",
        }
    }

    /// Starting historical year for this preset.
    pub const fn start_year(self) -> f64 {
        match self {
            Self::Clean1848 => 1848.0,
            Self::Industrial1895 => 1848.0,
            Self::Recovery2000 => 1956.0,
            Self::DriftLab => 1850.0,
            Self::Cline => 1950.0,
        }
    }

    /// Default diploid population size `N` for this preset.
    pub const fn default_n(self) -> u32 {
        match self {
            Self::Clean1848 => 500,
            Self::Industrial1895 => 500,
            Self::Recovery2000 => 500,
            Self::DriftLab => 50,
            Self::Cline => 400,
        }
    }

    /// Default maximum bird predation mortality `m_max`.
    pub const fn default_predation(self) -> f64 {
        match self {
            Self::DriftLab => 0.0,
            _ => 0.45,
        }
    }

    /// Default nearest-neighbour migration rate `m` for spatial cline mode.
    pub const fn default_migration(self) -> f64 {
        0.12
    }
}

/// Cited historical Manchester *carbonaria* phenotype observation (not fitted
/// data — plotted on the allele chart as reference markers).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HistoricalMarker {
    /// Calendar year.
    pub year: f64,
    /// Observed melanic (*carbonaria*) fraction (`0..=1`).
    pub melanic: f64,
    /// Short historical label.
    pub label: &'static str,
}

/// Published Manchester / Northwest England peppered moth milestones
/// (Haldane 1924; Kettlewell 1955; Cook 2003).
pub const MANCHESTER_MARKERS: [HistoricalMarker; 5] = [
    HistoricalMarker {
        year: 1848.0,
        melanic: 0.01,
        label: "1848 (~1%, first Manchester record)",
    },
    HistoricalMarker {
        year: 1895.0,
        melanic: 0.98,
        label: "1895 (~98%, peak industrial soot)",
    },
    HistoricalMarker {
        year: 1956.0,
        melanic: 0.95,
        label: "1956 (Clean Air Act)",
    },
    HistoricalMarker {
        year: 1978.0,
        melanic: 0.58,
        label: "1978 (Cook survey decline)",
    },
    HistoricalMarker {
        year: 2003.0,
        melanic: 0.06,
        label: "2003 (<10%, Cook 2003)",
    },
];

/// Framing orbit camera for each preset.
pub(crate) fn preset_camera(kind: PresetKind) -> OrbitCamera {
    let (target, yaw, pitch, distance) = match kind {
        PresetKind::Cline => (Vec3::new(0.0, 1.75, 0.0), 0.05, 0.24, 9.8),
        PresetKind::DriftLab => (Vec3::new(0.0, 1.80, 0.0), 0.16, 0.22, 7.6),
        PresetKind::Clean1848 | PresetKind::Industrial1895 | PresetKind::Recovery2000 => {
            (Vec3::new(0.0, 1.85, 0.0), 0.18, 0.19, 6.2)
        }
    };
    OrbitCamera {
        target,
        distance,
        yaw,
        pitch,
        ..OrbitCamera::default()
    }
}

/// Applies dappled woodland daylight whose sky clarity shifts cleanly with
/// atmospheric `soot ∈ [0, 1]` (crisp pale sky in 1848 → smoky industrial haze
/// in 1895 → clear sky after the Clean Air Act).
pub(crate) fn apply_woodland_lighting(scene: &mut Scene, soot: f64) {
    let s64 = clamp_f64(soot, 0.0, 1.0);
    let s = s64 as f32;
    scene.lights.clear();
    scene.ev100 = 13.4 - 0.35 * s64;
    scene.ambient_lux = 6_200.0 - 1_500.0 * s64;

    // Sky transitions from bright English woodland sky to smoky industrial ochre-grey.
    scene.clear = [0.69 - 0.34 * s, 0.81 - 0.44 * s, 0.88 - 0.50 * s, 1.0];

    let sun_dir = Vec3::new(-0.35, 0.68, 0.64);
    let len1 = sqrt(sun_dir.x * sun_dir.x + sun_dir.y * sun_dir.y + sun_dir.z * sun_dir.z);
    scene.lights.push(LightSource::Sun {
        direction: Vec3::new(sun_dir.x / len1, sun_dir.y / len1, sun_dir.z / len1),
        color: [1.0, 0.96 - 0.09 * s, 0.88 - 0.16 * s],
        lux: 44_000.0 - 12_000.0 * s64,
    });

    // Soft opposite woodland bounce so shaded trunk sides remain readable.
    let fill_dir = Vec3::new(0.55, 0.38, 0.74);
    let len2 = sqrt(fill_dir.x * fill_dir.x + fill_dir.y * fill_dir.y + fill_dir.z * fill_dir.z);
    scene.lights.push(LightSource::Sun {
        direction: Vec3::new(fill_dir.x / len2, fill_dir.y / len2, fill_dir.z / len2),
        color: [0.76 - 0.22 * s, 0.84 - 0.28 * s, 0.92 - 0.34 * s],
        lux: 14_000.0 - 3_500.0 * s64,
    });
}
