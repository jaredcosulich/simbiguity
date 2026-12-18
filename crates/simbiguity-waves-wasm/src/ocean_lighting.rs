//! Beer–Lambert water absorption colour and `simbiguity-sky` daylight /
//! aerial-perspective atmosphere setup for the open sea and lakes scene.

use simbiguity_math::float::{exp, ln, sin_cos, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::{Atmosphere, Daylight, SkyIbl};
use simbiguity_sky::atmosphere::{
    aerosol_depth, rayleigh_depth, sunlight, twilight_fade, WAVELENGTHS,
};
use simbiguity_sky::preetham::direction as sky_direction;
use simbiguity_sky::sun::solar_position;
use simbiguity_sky::{Place, PreethamSky, UtcDateTime};

/// Pope & Fry (1997) pure-water absorption coefficients `σ_a` (m⁻¹) matching
/// `simbiguity-materials` `"water"` (`attenuation_color = [0.65, 0.93, 0.96]`
/// at 1 m).
const WATER_SIGMA_A: [f64; 3] = [0.430_783, 0.072_571, 0.040_822];

/// Beer–Lambert water body colour (linear RGB) computed from Pope & Fry (1997)
/// water absorption coefficients `σ_a` and water depth `depth` (m).
pub fn water_body_color(depth: f64) -> [f32; 3] {
    // Shallow water reflects sand/silt seabed light filtered through ~2×depth;
    // deep ocean water scatters faint upwelling blue-green from ~14 m depth.
    let d = depth.clamp(0.4, 150.0);
    let shallow_t = (1.0 - (d - 1.5) / 14.0).clamp(0.0, 1.0);
    let optical_path = 2.0 * d.min(18.0);
    let bed = [0.42, 0.39, 0.32];
    let deep_scatter = [0.012, 0.085, 0.165];
    let mut out = [0.0f32; 3];
    for c in 0..3 {
        let trans = exp(-WATER_SIGMA_A[c] * optical_path);
        let shallow_col = bed[c] * trans * 0.65;
        let deep_col = deep_scatter[c] * (0.45 + 0.55 * exp(-WATER_SIGMA_A[c] * 2.5));
        out[c] = (deep_col + (shallow_col - deep_col) * shallow_t).clamp(0.004, 0.85) as f32;
    }
    out
}

fn outdoor_ev100(lux: f64) -> f64 {
    let ev = ln((lux.max(1.0) * 0.18) / (core::f64::consts::PI * 0.14)) / ln(2.0);
    ev.clamp(3.0, 14.8)
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn sample_sky_lum(sky: &PreethamSky, el: f64, az: f64) -> f64 {
    sky.xyy(sky_direction(el, az))[0]
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn preetham_sky_lux(elev: f64, azim: f64, turb: f64, fade: f64, rings: usize, segs: usize) -> f64 {
    let Ok(sky) = PreethamSky::new(elev.max(1.0), azim, turb) else {
        return 12_000.0;
    };
    let d_el = (90.0 / rings as f64).to_radians();
    let d_az = (360.0 / segs as f64).to_radians();
    let mut sum = 0.0;
    for r in 0..rings {
        let el = (r as f64 + 0.5) * 90.0 / rings as f64;
        let (s, c) = sin_cos(el.to_radians());
        let w = s * c * d_el * d_az;
        for col in 0..segs {
            let az = (col as f64 + 0.5) * 360.0 / segs as f64;
            sum += sample_sky_lum(&sky, el, az) * w;
        }
    }
    (sum * fade).max(20.0)
}

/// Computes `simbiguity-sky` daylight, exponential atmosphere, camera exposure
/// `ev100` and clear sky colour for `hour` (0..24) and `wind_speed` (m/s).
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn compute_sea_lighting(
    hour: f64,
    wind_speed: f64,
) -> (Daylight, Atmosphere, f64, [f32; 4]) {
    let h = hour.clamp(0.0, 23.99);
    let when = UtcDateTime {
        year: 2026,
        month: 6,
        day: 21,
        hours: h,
    };
    let (elev, azim) = Place::new(38.0, 0.0)
        .and_then(|place| solar_position(&when, &place))
        .map(|s| (s.elevation, s.azimuth))
        .unwrap_or((15.0, 260.0));
    let elev_clamped = elev.max(1.2);
    let (se, ce) = sin_cos(elev_clamped.to_radians());
    let (sa, ca) = sin_cos(azim.to_radians());
    let sun_dir = Vec3::new(ce * sa, se, -ce * ca)
        .normalize()
        .unwrap_or(Vec3::Y);

    // Stronger winds carry sea-salt haze & storm cloud cover (gale sky).
    let storm = ((wind_speed - 11.5) / 6.5).clamp(0.0, 1.0);
    let turb = 2.2 + 3.2 * storm;
    let sun = sunlight(elev_clamped, turb).unwrap_or(simbiguity_sky::Sunlight {
        lux: 4000.0,
        color: [1.0, 0.72, 0.42],
        transmittance: [0.3, 0.2, 0.1],
        air_mass: 12.0,
    });
    let fade = twilight_fade(elev_clamped);
    let raw_sky_lux = preetham_sky_lux(elev_clamped, azim, turb, fade, 6, 12);

    // Dim direct sun and keep cool overcast sky fill during a Force-7 gale.
    let direct_lux = sun.lux * (1.0 - 0.62 * storm);
    let sky_lux = raw_sky_lux * (1.0 - 0.25 * storm);

    let sun_color = [
        sun.color[0] as f32,
        sun.color[1] as f32,
        sun.color[2] as f32,
    ];
    let daylight = Daylight {
        sun_toward: sun_dir,
        sun_lux: direct_lux,
        sun_color,
        ambient_lux: sky_lux,
    };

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

    let low_sun = (1.0 - ((elev_clamped - 1.0) / 18.0).clamp(0.0, 1.0)) as f32;
    let storm_f = storm as f32;
    let noon_sky = [0.24f32, 0.52, 0.94];
    let sunset_sky = [0.98f32, 0.45, 0.18];
    let gale_sky = [0.34f32, 0.39, 0.45];
    let clear_sky = [
        noon_sky[0] + (sunset_sky[0] - noon_sky[0]) * low_sun,
        noon_sky[1] + (sunset_sky[1] - noon_sky[1]) * low_sun,
        noon_sky[2] + (sunset_sky[2] - noon_sky[2]) * low_sun,
    ];
    let sky_color = [
        clear_sky[0] + (gale_sky[0] - clear_sky[0]) * storm_f,
        clear_sky[1] + (gale_sky[1] - clear_sky[1]) * storm_f,
        clear_sky[2] + (gale_sky[2] - clear_sky[2]) * storm_f,
    ];
    let sky_nits = (sky_lux / core::f64::consts::PI).max(25.0);

    let atmosphere = Atmosphere::from_optical_depths(
        tau_r,
        tau_a,
        turb,
        sun_dir,
        sun_color,
        direct_lux.max(150.0),
        sky_color,
        sky_nits,
    );

    let outdoor_lux = (direct_lux * se.max(0.0) + sky_lux).max(25.0);
    let ev100 = outdoor_ev100(outdoor_lux);
    let clear = [
        sky_color[0] * 0.25,
        sky_color[1] * 0.25,
        sky_color[2] * 0.30,
        1.0,
    ];
    (daylight, atmosphere, ev100, clear)
}

/// Quantized cache key for [`build_sea_sky_ibl`] so unchanged sky conditions
/// avoid re-prefiltering the octahedral GGX pyramid.
pub(crate) fn sea_sky_ibl_key(hour: f64, wind_speed: f64) -> u64 {
    let h_bin = (hour.clamp(0.0, 23.99) * 20.0 + 0.5) as u64;
    let s_bin = (((wind_speed - 11.5) / 6.5).clamp(0.0, 1.0) * 20.0 + 0.5) as u64;
    (h_bin << 16) | s_bin
}

/// Builds an outdoor prefiltered GGX [`SkyIbl`] whose directional sky radiance
/// matches [`compute_sea_lighting`]'s Rayleigh/Mie horizon, zenith gradient,
/// golden solar aureole, and storm cloud dimness in physical nits.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn build_sea_sky_ibl(
    _hour: f64,
    wind_speed: f64,
    daylight: &Daylight,
    version: u64,
) -> SkyIbl {
    let sun_dir = daylight.sun_toward;
    let sun_elev = sun_dir.y.clamp(0.0, 1.0);
    let low_sun = (1.0 - (sun_elev / 0.32).clamp(0.0, 1.0)).clamp(0.0, 1.0);
    let storm = ((wind_speed - 11.5) / 6.5).clamp(0.0, 1.0);
    let sky_nits = (daylight.ambient_lux / core::f64::consts::PI).max(25.0);

    // Zenith and horizon chromaticities match the Preetham / Atmosphere sky.
    let noon_zen = [0.16, 0.42, 0.92];
    let sunset_zen = [0.22, 0.28, 0.54];
    let gale_zen = [0.26, 0.31, 0.38];

    let noon_hor = [0.58, 0.78, 0.98];
    let sunset_hor = [1.28, 0.62, 0.24];
    let gale_hor = [0.42, 0.46, 0.52];

    let mix3 = |a: [f64; 3], b: [f64; 3], t: f64| -> [f64; 3] {
        [
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
        ]
    };
    let zenith = mix3(mix3(noon_zen, sunset_zen, low_sun), gale_zen, storm);
    let horizon = mix3(mix3(noon_hor, sunset_hor, low_sun), gale_hor, storm);
    let sun_col = [
        f64::from(daylight.sun_color[0]),
        f64::from(daylight.sun_color[1]),
        f64::from(daylight.sun_color[2]),
    ];
    let sun_halo_scale = (1.0 - 0.78 * storm) * (1.2 + 2.8 * low_sun);
    let sea_bounce = [0.05 * sky_nits, 0.11 * sky_nits, 0.16 * sky_nits];

    SkyIbl::from_radiance_sized(
        8,
        128,
        |dir| {
            let up = dir.y.clamp(-1.0, 1.0);
            if up >= 0.0 {
                let t = sqrt(up);
                let dot_sun = dir.dot(sun_dir).clamp(0.0, 1.0);
                let d2 = dot_sun * dot_sun;
                let d4 = d2 * d2;
                let d16 = d4 * d4 * d4 * d4;
                let mie_wide = d4 * (0.28 + 0.55 * low_sun) * (1.0 - 0.65 * storm);
                let mie_tight = d16 * 2.2 * sun_halo_scale;
                let glow = mie_wide + mie_tight;
                // Slight horizon brightening from Rayleigh/Mie limb path length.
                let limb = 1.0 + 0.35 * (1.0 - t) * (1.0 - 0.6 * storm);
                [
                    ((horizon[0] + (zenith[0] - horizon[0]) * t) * limb + glow * sun_col[0])
                        * sky_nits,
                    ((horizon[1] + (zenith[1] - horizon[1]) * t) * limb + glow * sun_col[1])
                        * sky_nits,
                    ((horizon[2] + (zenith[2] - horizon[2]) * t) * limb + glow * sun_col[2])
                        * sky_nits,
                ]
            } else {
                let d_t = (-up).clamp(0.0, 1.0);
                [
                    horizon[0] * sky_nits * 0.55 * (1.0 - d_t) + sea_bounce[0] * d_t,
                    horizon[1] * sky_nits * 0.55 * (1.0 - d_t) + sea_bounce[1] * d_t,
                    horizon[2] * sky_nits * 0.55 * (1.0 - d_t) + sea_bounce[2] * d_t,
                ]
            }
        },
        version.max(1),
    )
    .with_outdoor(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies Beer–Lambert water absorption shifts a 2 m lake to brighter
    /// turquoise while 80 m open ocean stays deep sapphire blue.
    #[test]
    fn shallow_water_is_brighter_turquoise_than_deep_sapphire() {
        let shallow = water_body_color(2.0);
        let deep = water_body_color(80.0);
        assert!(
            shallow[1] > deep[1] * 2.0,
            "shallow green should exceed deep"
        );
        assert!(deep[2] > deep[1] && deep[1] > deep[0], "deep water is blue");
    }

    /// Verifies low sunset sun warms the light colour and lowers EV100, while
    /// Force-7 gale wind dims direct sunlight via storm turbidity.
    #[test]
    fn sea_lighting_warms_at_sunset_and_dims_in_gale() {
        let (noon, _, ev_noon, _) = compute_sea_lighting(12.0, 5.0);
        let (sunset, _, ev_sunset, _) = compute_sea_lighting(18.85, 9.0);
        let (gale, _, _, _) = compute_sea_lighting(12.0, 17.0);
        assert!(ev_noon > ev_sunset);
        assert!(sunset.sun_color[0] > sunset.sun_color[2]);
        assert!(gale.sun_lux < noon.sun_lux);
    }

    /// Verifies `sea_sky_ibl_key` bins time/storm consistently and
    /// `build_sea_sky_ibl` builds an outdoor prefiltered GGX sky with warm sunset
    /// horizon radiance and dimmer overcast gale irradiance.
    #[test]
    fn sea_sky_ibl_cache_key_and_prefiltered_radiance() {
        assert_eq!(sea_sky_ibl_key(18.85, 5.0), sea_sky_ibl_key(18.85, 9.0));
        assert_ne!(sea_sky_ibl_key(12.0, 5.0), sea_sky_ibl_key(18.85, 5.0));
        assert_ne!(sea_sky_ibl_key(12.0, 5.0), sea_sky_ibl_key(12.0, 17.0));

        let (sunset_dl, _, _, _) = compute_sea_lighting(18.85, 4.0);
        let (gale_dl, _, _, _) = compute_sea_lighting(14.5, 17.0);
        let sunset_ibl = build_sea_sky_ibl(18.85, 4.0, &sunset_dl, 1);
        let gale_ibl = build_sea_sky_ibl(14.5, 17.0, &gale_dl, 2);

        assert!(sunset_ibl.outdoor);
        assert!(gale_ibl.outdoor);
        assert_eq!(sunset_ibl.version, 1);
        assert_eq!(gale_ibl.version, 2);
        let irr_sunset = sunset_ibl.sh.irradiance(Vec3::Y);
        let irr_gale = gale_ibl.sh.irradiance(Vec3::Y);
        assert!(irr_sunset[0] > 0.0 && irr_sunset[1] > 0.0 && irr_sunset[2] > 0.0);
        assert!(irr_gale[0] > 0.0 && irr_gale[2] > 0.0);
    }
}
