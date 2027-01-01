//! Low-angle alpine sunlight (`PreethamSky` + `SkyIbl`), cascaded shadows, and
//! dynamic backlit volumetric powder-cloud fog (`Medium::fog` + `DensityVolume`)
//! under `Look::realistic()`.

use simbiguity_avalanche::AvalancheField;
use simbiguity_core::Simulation;
use simbiguity_math::float::{clamp_f64, sin_cos, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::{
    apply_outdoor_atmosphere, DensityVolume, LightSource, Medium, Scene, SkyIbl,
};
use simbiguity_sky::atmosphere::{aerosol_depth, rayleigh_depth, sunlight, WAVELENGTHS};
use simbiguity_sky::sun::solar_position;
use simbiguity_sky::{Place, PreethamSky, UtcDateTime};

use crate::presets::{world_to_render, CELL_SIZE_M, GRID_N, HORIZ_SCALE, VERT_SCALE};

/// Builds a physical outdoor [`SkyIbl`] from [`PreethamSky`] for crisp sunlit
/// alpine snow and cool azure sky-lit shadow faces.
#[allow(dead_code)]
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

/// Applies crisp raking alpine sunlight (`simbiguity-sky`), physical Rayleigh +
/// aerosol sky dome and mountain distance haze (`Atmosphere`), `PreethamSky` IBL,
/// and exposure calibration.
#[cold]
#[inline(never)]
pub(crate) fn apply_alpine_lighting(scene: &mut Scene) {
    let turb = 1.9;
    let (elev, azim) = match (Place::new(46.0, 0.0), UtcDateTime::new(2025, 2, 15, 10.4)) {
        (Ok(place), Ok(dt)) => match solar_position(&dt, &place) {
            Ok(p) => (p.elevation.max(24.0), p.azimuth),
            Err(_) => (28.0, 145.0),
        },
        _ => (28.0, 145.0),
    };
    let (se, ce) = sin_cos(elev.to_radians());
    let (sa, ca) = sin_cos((azim - 95.0).to_radians());
    let sun_dir = Vec3::new(ce * sa, se, ce * ca)
        .normalize()
        .unwrap_or(Vec3::Y);

    let sun = sunlight(elev, turb).ok();
    let sun_color = sun.map_or([1.0, 0.96, 0.89], |s| {
        [s.color[0] as f32, s.color[1] as f32, s.color[2] as f32]
    });
    let sun_lux = sun.map_or(78_000.0, |s| s.lux.clamp(55_000.0, 95_000.0));
    let sky_lux = 9_200.0;
    let sky_color = [0.28f32, 0.56, 0.96];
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
        scene, sun_dir, sun_lux, sun_color, sky_lux, sky_color, tau_r, tau_a, turb, 13.55, 1,
    );

    // Cool opposite alpine sky bounce so shadowed couloir walls glow ice-blue.
    let fill_dir = Vec3::new(-0.35, 0.62, -0.70).normalize().unwrap_or(Vec3::Y);
    scene.lights.push(LightSource::Sun {
        direction: fill_dir,
        color: [0.66, 0.82, 1.0],
        lux: 14_000.0,
    });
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
        let mut volumes = core::mem::take(&mut scene.medium.volumes);
        volumes.clear();
        scene.medium = Medium::default();
        scene.medium.volumes = volumes;
        return;
    }

    let pad_xz = 16.0 * HORIZ_SCALE;
    let pad_y = 6.0 * VERT_SCALE;
    let vol_density = clamp_f64(0.38 + 0.45 * sqrt(peak_rho), 0.30, 1.4);
    let volume = DensityVolume {
        min: Vec3::new(min_x - pad_xz, (min_y - pad_y).max(0.0), min_z - pad_xz),
        max: Vec3::new(max_x + pad_xz, max_y + pad_y, max_z + pad_xz),
        density: vol_density,
    };

    let mut volumes = core::mem::take(&mut scene.medium.volumes);
    volumes.clear();
    volumes.push(volume);
    let mut med = Medium::fog(0.018);
    med.density = 0.015;
    med.absorption = 0.0003;
    med.g = 0.68;
    med.far = 42.0;
    med.volumes = volumes;
    scene.medium = med;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `build_alpine_ibl` constructs a finite `SkyIbl` for both valid
    /// sunlit elevations and fallback twilight angles.
    #[test]
    fn build_alpine_ibl_produces_valid_environment() {
        let day = build_alpine_ibl(28.0, 145.0);
        let fallback = build_alpine_ibl(-10.0, 145.0);
        assert!(day.tile_inner >= 16);
        assert_eq!(day.tile_inner, fallback.tile_inner);
        assert!(!day.texels.is_empty());
        assert!(!fallback.texels.is_empty());
    }

    /// Verifies `update_powder_medium` populates a DensityVolume for active powder
    /// plumes and reuses the `volumes` Vec allocation when clearing and rebuilding.
    #[test]
    fn update_powder_medium_reuses_volumes_storage_across_active_and_empty() {
        use crate::presets::{build_preset_field, PresetKind};
        use simbiguity_avalanche::AvalancheInput;

        let (mut field, _) = build_preset_field(PresetKind::Dry, 2.6, 8.0).expect("dry");
        let mut scene = Scene::new();
        update_powder_medium(&mut scene, &field);
        assert_eq!(scene.medium.volumes.len(), 1);
        let cap = scene.medium.volumes.capacity();
        let ptr = scene.medium.volumes.as_ptr();

        field.apply(AvalancheInput::ClearFlow);
        update_powder_medium(&mut scene, &field);
        assert!(scene.medium.volumes.is_empty());
        assert_eq!(scene.medium.volumes.capacity(), cap);
        assert_eq!(scene.medium.volumes.as_ptr(), ptr);
    }
}
