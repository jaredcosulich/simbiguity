//! Presets, default physics parameters, framing cameras, and nocturnal
//! arctic lighting configuration for `simbiguity-aurora-wasm`.

use std::vec;
use std::vec::Vec;

use simbiguity_math::{float, Vec3};
use simbiguity_render::{LightSource, OrbitCamera, Scene};

use crate::curtain_mesh::CurtainPlacement;

/// Interactive scenario preset for the Aurora showcase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetKind {
    /// Quiet Green Arc (Kp 2, E0 = 2.4 keV) over a mirror-calm arctic fjord.
    Quiet = 0,
    /// Intense Geomagnetic Substorm Corona (Kp 7, E0 = 10.5 keV) with rapid
    /// Kelvin-Helmholtz folds and 427.8 nm violet lower fringes.
    Substorm = 1,
    /// High-Altitude Red SAR Arc (Kp 4.5, E0 = 0.45 keV) glowing crimson at
    /// 220–290 km where collisional quenching is negligible.
    Sar = 2,
    /// 3D Earth Dipole Magnetic Bottle showing field lines, trapped bouncing
    /// electrons, and loss-cone precipitating electrons.
    Dipole = 3,
}

impl PresetKind {
    /// Converts numeric bridge code (`0..=3`) into a [`PresetKind`].
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Quiet),
            1 => Some(Self::Substorm),
            2 => Some(Self::Sar),
            3 => Some(Self::Dipole),
            _ => None,
        }
    }

    /// URL slug for this preset.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Quiet => "quiet",
            Self::Substorm => "substorm",
            Self::Sar => "sar",
            Self::Dipole => "dipole",
        }
    }

    /// Default `(kp_index, electron_energy_kev, shear_rate)` for this preset.
    pub const fn default_params(self) -> (f64, f64, f64) {
        match self {
            Self::Quiet => (2.0, 2.4, 0.35),
            Self::Substorm => (7.0, 10.5, 1.05),
            Self::Sar => (4.5, 0.45, 0.25),
            Self::Dipole => (4.0, 5.0, 0.50),
        }
    }

    /// `true` when this preset shows the 3D nocturnal arctic fjord landscape.
    pub const fn is_fjord(self) -> bool {
        !matches!(self, Self::Dipole)
    }
}

/// Framing orbit camera for each preset.
pub(crate) fn preset_camera(kind: PresetKind) -> OrbitCamera {
    match kind {
        PresetKind::Quiet => OrbitCamera {
            target: Vec3::new(0.0, 10.5, -18.0),
            distance: 52.0,
            yaw: 0.08,
            pitch: 0.06,
            fov_y: 0.86,
            near: 0.3,
            far: 420.0,
            min_pitch: -0.25,
            max_pitch: 1.35,
            min_distance: 14.0,
            max_distance: 130.0,
        },
        PresetKind::Substorm => OrbitCamera {
            target: Vec3::new(0.0, 12.0, -16.0),
            distance: 48.0,
            yaw: -0.10,
            pitch: 0.04,
            fov_y: 0.92,
            near: 0.3,
            far: 420.0,
            min_pitch: -0.25,
            max_pitch: 1.35,
            min_distance: 14.0,
            max_distance: 130.0,
        },
        PresetKind::Sar => OrbitCamera {
            target: Vec3::new(0.0, 13.0, -18.0),
            distance: 54.0,
            yaw: 0.14,
            pitch: 0.07,
            fov_y: 0.88,
            near: 0.3,
            far: 420.0,
            min_pitch: -0.25,
            max_pitch: 1.35,
            min_distance: 14.0,
            max_distance: 130.0,
        },
        PresetKind::Dipole => OrbitCamera {
            target: Vec3::new(0.0, 0.0, 0.0),
            distance: 15.5,
            yaw: 0.52,
            pitch: 0.34,
            fov_y: 0.72,
            near: 0.2,
            far: 200.0,
            min_pitch: -1.45,
            max_pitch: 1.45,
            min_distance: 4.5,
            max_distance: 40.0,
        },
    }
}

/// Applies nocturnal arctic moonlight + dynamic spectral aurora sky lighting
/// onto the snowy fjord mountains and icy water.
pub(crate) fn apply_fjord_lighting(
    scene: &mut Scene,
    aurora_tint: [f32; 3],
    kp_index: f64,
    substorm_pulse: f64,
) {
    scene.lights.clear();
    // Mesopic night camera exposure: reveals snowy mountains under moon & aurora
    // while keeping the starry sky deep indigo-black and letting HDR curtains bloom.
    scene.ev100 = 1.6;
    scene.ambient_lux = 0.28 + 0.08 * kp_index;
    scene.clear = [0.008, 0.015, 0.036, 1.0];

    let norm_dir = |x: f64, y: f64, z: f64| -> Vec3 {
        let l = float::sqrt(x * x + y * y + z * z).max(1e-9);
        Vec3::new(x / l, y / l, z / l)
    };

    // Crisp cold polar moonlight raking across the snow-capped fjord ridges.
    scene.lights.push(LightSource::Sun {
        direction: norm_dir(0.52, 0.44, 0.73),
        lux: 1.85,
        color: [0.58, 0.76, 1.0],
    });

    // Overhead diffuse auroral sky illumination tinted subtly by the live spectral
    // emission mix, keeping arctic snow crisp and cool rather than yellow-washed.
    let cool_tint = [
        aurora_tint[0] * 0.65,
        aurora_tint[1] * 0.85,
        (aurora_tint[2] * 0.85 + 0.35).min(1.0),
    ];
    let aurora_lux = (0.55 + 0.24 * kp_index + 0.75 * substorm_pulse).min(3.4);
    scene.lights.push(LightSource::Sun {
        direction: norm_dir(-0.18, 0.92, -0.34),
        lux: aurora_lux,
        color: cool_tint,
    });

    // Overhead auroral curtain point lights casting delicate tinted reflections
    // across the snowfields and icy fjord shoreline.
    let lumens = 6_500.0 * (0.65 + 0.28 * kp_index + 0.5 * substorm_pulse);
    scene.lights.push(LightSource::Point {
        position: Vec3::new(-16.0, 26.0, -24.0),
        lumens,
        range: 140.0,
        color: cool_tint,
    });
    scene.lights.push(LightSource::Point {
        position: Vec3::new(14.0, 28.0, -28.0),
        lumens: lumens * 0.9,
        range: 140.0,
        color: cool_tint,
    });
}

/// Applies clean orbital space lighting for the 3D Dipole Magnetic Bottle preset.
pub(crate) fn apply_dipole_lighting(scene: &mut Scene) {
    scene.lights.clear();
    scene.ev100 = 2.0;
    scene.ambient_lux = 0.65;
    scene.clear = [0.004, 0.008, 0.020, 1.0];

    let sun = Vec3::new(0.76, 0.38, 0.52).normalize().unwrap_or(Vec3::X);
    scene.lights.push(LightSource::Sun {
        direction: sun,
        lux: 9.5,
        color: [0.96, 0.98, 1.0],
    });
    let fill = Vec3::new(-0.55, -0.30, -0.78)
        .normalize()
        .unwrap_or(Vec3::Z);
    scene.lights.push(LightSource::Sun {
        direction: fill,
        lux: 1.4,
        color: [0.35, 0.55, 0.95],
    });
}

/// Curtain ribbon placement geometry for each fjord preset.
pub(crate) fn preset_curtain_placements(kind: PresetKind) -> Vec<CurtainPlacement> {
    match kind {
        PresetKind::Quiet => vec![
            CurtainPlacement {
                xz_scale: 0.68,
                z_offset: -36.0,
                x_offset: 0.0,
                y_bottom: 16.5,
                y_top: 46.0,
                dip_tilt_z: 0.14,
                mirror_arc: false,
            },
            CurtainPlacement {
                xz_scale: 0.78,
                z_offset: -54.0,
                x_offset: 5.0,
                y_bottom: 18.5,
                y_top: 52.0,
                dip_tilt_z: 0.14,
                mirror_arc: true,
            },
        ],
        PresetKind::Substorm => vec![
            CurtainPlacement {
                xz_scale: 0.66,
                z_offset: -28.0,
                x_offset: -2.0,
                y_bottom: 15.5,
                y_top: 46.0,
                dip_tilt_z: 0.18,
                mirror_arc: false,
            },
            CurtainPlacement {
                xz_scale: 0.74,
                z_offset: -44.0,
                x_offset: 4.0,
                y_bottom: 17.0,
                y_top: 50.0,
                dip_tilt_z: 0.16,
                mirror_arc: true,
            },
            CurtainPlacement {
                xz_scale: 0.84,
                z_offset: -60.0,
                x_offset: -4.0,
                y_bottom: 19.0,
                y_top: 54.0,
                dip_tilt_z: 0.15,
                mirror_arc: false,
            },
        ],
        PresetKind::Sar => vec![
            CurtainPlacement {
                xz_scale: 0.72,
                z_offset: -36.0,
                x_offset: 0.0,
                y_bottom: 17.5,
                y_top: 48.0,
                dip_tilt_z: 0.12,
                mirror_arc: false,
            },
            CurtainPlacement {
                xz_scale: 0.80,
                z_offset: -54.0,
                x_offset: 2.0,
                y_bottom: 19.5,
                y_top: 52.0,
                dip_tilt_z: 0.12,
                mirror_arc: true,
            },
        ],
        PresetKind::Dipole => vec![],
    }
}
