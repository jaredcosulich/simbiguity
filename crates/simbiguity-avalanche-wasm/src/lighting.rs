//! Low-angle alpine sunlight (`PreethamSky` + `SkyIbl`), cascaded shadows, and
//! dynamic backlit volumetric powder-cloud fog (`Medium::fog` + `DensityVolume`)
//! under `Look::realistic()`.

use std::vec;

use simbiguity_avalanche::AvalancheField;
use simbiguity_core::Simulation;
use simbiguity_math::float::{clamp_f64, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::{DensityVolume, LightSource, Medium, Scene, SkyIbl};
use simbiguity_sky::PreethamSky;

use crate::presets::{world_to_render, CELL_SIZE_M, GRID_N, HORIZ_SCALE, VERT_SCALE};

/// Builds a physical outdoor [`SkyIbl`] from [`PreethamSky`] for crisp sunlit
/// alpine snow and cool azure sky-lit shadow faces.
pub(crate) fn build_alpine_ibl(sun_elev_deg: f64, sun_azim_deg: f64) -> SkyIbl {
    let sky = PreethamSky::new(sun_elev_deg, sun_azim_deg, 2.0).ok();
    SkyIbl::from_radiance(
        16,
        |dir| {
            let up = dir.y;
            if up >= 0.0 {
                if let Some(ref p) = sky {
                    let rgb = p.radiance(dir);
                    [
                        (rgb[0] * 0.045).clamp(0.14, 3.2),
                        (rgb[1] * 0.045).clamp(0.20, 3.6),
                        (rgb[2] * 0.045).clamp(0.32, 4.4),
                    ]
                } else {
                    let h = 1.0 - up;
                    [0.36 + 0.35 * h, 0.56 + 0.30 * h, 0.90 + 0.10 * h]
                }
            } else {
                // Bright sunlit alpine snow albedo bounce from below.
                [0.58, 0.64, 0.74]
            }
        },
        1,
    )
}

/// Applies crisp raking alpine sunlight shining across the `+X` mountain face,
/// cool zenith sky fill, physical `PreethamSky` IBL, and exposure calibration.
pub(crate) fn apply_alpine_lighting(scene: &mut Scene) {
    scene.lights.clear();
    scene.ev100 = 13.45;
    scene.ambient_lux = 6_800.0;
    // Crisp winter alpine sky blue.
    scene.clear = [0.54, 0.74, 0.95, 1.0];

    // Raking sunlit alpine key light in (+X, +Y, +Z) so the 38° face glows bright
    // alpine snow white while casting crisp directional shadows into the recessed
    // fracture crown wall, couloir ribs, deflection berm, and chalets.
    let sun_dir = Vec3::new(0.54, 0.48, 0.69).normalize().unwrap_or(Vec3::Y);

    scene.lights.push(LightSource::Sun {
        direction: sun_dir,
        color: [1.0, 0.96, 0.89],
        lux: 78_000.0,
    });

    // Cool opposite alpine sky bounce so shadowed couloir walls glow ice-blue.
    let fill_dir = Vec3::new(-0.35, 0.62, -0.70).normalize().unwrap_or(Vec3::Y);
    scene.lights.push(LightSource::Sun {
        direction: fill_dir,
        color: [0.66, 0.82, 1.0],
        lux: 15_500.0,
    });

    scene.sky_ibl = Some(build_alpine_ibl(28.0, 52.0));
}

/// Updates `scene.medium` with a Henyey-Greenstein forward-scattering alpine
/// aerosol [`Medium::fog`] and a [`DensityVolume`] box hugging the active
/// suspended powder-snow cloud.
pub(crate) fn update_powder_medium(scene: &mut Scene, field: &AvalancheField) {
    let st = field.state();
    let mut sum_rho = 0.0_f64;
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut min_z = f64::INFINITY;
    let mut max_z = f64::NEG_INFINITY;
    let mut peak_rho = 0.0_f64;

    for iz in 0..GRID_N {
        let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
        for ix in 0..GRID_N {
            let idx = iz * GRID_N + ix;
            let rho = st.powder_density[idx];
            if rho > 0.10 {
                let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
                let base_y = st.bed[idx] + st.depth[idx];
                let top_y = base_y + st.powder_height[idx].max(6.0);
                let p0 = world_to_render(Vec3::new(wx, base_y, wz));
                let p1 = world_to_render(Vec3::new(wx, top_y, wz));
                min_x = min_x.min(p0.x);
                max_x = max_x.max(p0.x);
                min_y = min_y.min(p0.y);
                max_y = max_y.max(p1.y);
                min_z = min_z.min(p0.z);
                max_z = max_z.max(p0.z);
                sum_rho += rho;
                if rho > peak_rho {
                    peak_rho = rho;
                }
            }
        }
    }

    if sum_rho <= 0.15 || !min_x.is_finite() {
        scene.medium = Medium::default();
        return;
    }

    let pad_xz = 16.0 * HORIZ_SCALE;
    let pad_y = 6.0 * VERT_SCALE;
    let vol_density = clamp_f64(0.38 + 0.45 * sqrt(peak_rho), 0.30, 1.4);

    let mut med = Medium::fog(0.018);
    med.density = 0.015;
    med.absorption = 0.0003;
    med.g = 0.68;
    med.far = 42.0;
    med.volumes = vec![DensityVolume {
        min: Vec3::new(min_x - pad_xz, (min_y - pad_y).max(0.0), min_z - pad_xz),
        max: Vec3::new(max_x + pad_xz, max_y + pad_y, max_z + pad_xz),
        density: vol_density,
    }];
    scene.medium = med;
}
