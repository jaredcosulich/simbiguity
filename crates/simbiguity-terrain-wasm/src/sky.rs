//! Pure Preetham sky, Rayleigh/aerosol atmosphere, and outdoor EV100 lighting
//! calculation for [`crate::view::TerrainView`].

use simbiguity_math::float::{ln, sin_cos};
use simbiguity_math::Vec3;
use simbiguity_render::{Atmosphere, Daylight};
use simbiguity_sky::atmosphere::{
    aerosol_depth, luminance, rayleigh_depth, sunlight, twilight_fade, WAVELENGTHS,
};
use simbiguity_sky::sun::solar_position;
use simbiguity_sky::{Place, PreethamSky, UtcDateTime};

/// Output of [`compute_terrain_sky`].
pub(crate) struct TerrainSkyLighting {
    pub daylight: Daylight,
    pub atmosphere: Atmosphere,
    pub ev100: f64,
    pub sun_elevation_deg: f64,
    pub transmittance_4km: [f64; 3],
    pub transmittance_10km_g: f64,
}

/// Computes outdoor daylight, Rayleigh/aerosol atmosphere, and EV100 exposure
/// for solar `hour` (`0..24`) and atmospheric `turbidity` (`1.7..=10`).
pub(crate) fn compute_terrain_sky(hour: f64, turbidity: f64) -> TerrainSkyLighting {
    let (elev, azim) = match (Place::new(45.0, 0.0), UtcDateTime::new(2025, 3, 20, hour)) {
        (Ok(place), Ok(dt)) => match solar_position(&dt, &place) {
            Ok(p) => (p.elevation, p.azimuth),
            Err(_) => (42.0, 210.0),
        },
        _ => (42.0, 210.0),
    };

    let world_azim = (azim - 235.0).to_radians();
    let elev_rad = elev.to_radians();
    let (se, ce) = sin_cos(elev_rad);
    let (sa, ca) = sin_cos(world_azim);
    let sun_dir = Vec3::new(ce * sa, se, -ce * ca)
        .normalize()
        .unwrap_or(Vec3::Y);

    let sun = sunlight(elev, turbidity).unwrap_or(simbiguity_sky::Sunlight {
        lux: 0.0,
        color: [1.0, 1.0, 1.0],
        transmittance: [0.0; 3],
        air_mass: 38.0,
    });
    let fade = twilight_fade(elev);
    let sky_lux = if elev > -18.0 {
        let preetham = PreethamSky::new(elev.max(1.0), azim, turbidity);
        let horiz_lux = preetham
            .ok()
            .and_then(|p| p.environment(6, 12).ok())
            .map(|env| luminance(env.horizontal_illuminance()))
            .unwrap_or(14_000.0);
        (horiz_lux * fade).max(12.0)
    } else {
        12.0
    };

    let sun_color = [
        sun.color[0] as f32,
        sun.color[1] as f32,
        sun.color[2] as f32,
    ];
    let daylight = Daylight {
        sun_toward: sun_dir,
        sun_lux: sun.lux,
        sun_color,
        ambient_lux: sky_lux,
    };
    let tau_r = [
        rayleigh_depth(WAVELENGTHS[0]),
        rayleigh_depth(WAVELENGTHS[1]),
        rayleigh_depth(WAVELENGTHS[2]),
    ];
    let tau_a = [
        aerosol_depth(WAVELENGTHS[0], turbidity),
        aerosol_depth(WAVELENGTHS[1], turbidity),
        aerosol_depth(WAVELENGTHS[2], turbidity),
    ];
    let low_sun = (1.0 - ((elev - 1.0) / 18.0).clamp(0.0, 1.0)) as f32;
    let noon_sky = [0.26f32, 0.54, 0.96];
    let sunset_sky = [0.96f32, 0.48, 0.22];
    let sky_color = [
        noon_sky[0] + (sunset_sky[0] - noon_sky[0]) * low_sun,
        noon_sky[1] + (sunset_sky[1] - noon_sky[1]) * low_sun,
        noon_sky[2] + (sunset_sky[2] - noon_sky[2]) * low_sun,
    ];
    let sky_nits = (sky_lux / core::f64::consts::PI).max(15.0);
    let atmosphere = Atmosphere::from_optical_depths(
        tau_r, tau_a, turbidity, sun_dir, sun_color, sun.lux, sky_color, sky_nits,
    );

    let outdoor_lux = (sun.lux * se.max(0.0) + sky_lux).max(15.0);
    let ev100 = (ln(outdoor_lux / 2.5) / core::f64::consts::LN_2 - 1.0).clamp(4.0, 16.0);
    let transmittance_4km = atmosphere.transmittance(4_000.0, 0.0, 0.0);
    let transmittance_10km_g = atmosphere.transmittance(10_000.0, 0.0, 0.0)[1];

    TerrainSkyLighting {
        daylight,
        atmosphere,
        ev100,
        sun_elevation_deg: elev,
        transmittance_4km,
        transmittance_10km_g,
    }
}
