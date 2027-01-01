//! Sunlit coastal atmosphere, directional sunlight (`simbiguity-sky`), and
//! outdoor [`SkyIbl`] driving Fresnel sky reflections and golden sun glitter
//! across breaking waves and wet sand.

use simbiguity_math::float::{sin_cos, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::{Atmosphere, Daylight, LightSource, Scene, SkyIbl};
use simbiguity_sky::atmosphere::{aerosol_depth, rayleigh_depth, sunlight, WAVELENGTHS};

/// Computes coastal sun direction, lighting, atmosphere, and outdoor `SkyIbl`
/// for solar time `hour` (`6.0..=19.0`, golden hour ~`17.5`).
///
/// Returns the normalized sun vector `sun_toward` for translucent wave
/// backlighting calculations in texture baking.
pub(crate) fn apply_coastal_lighting(scene: &mut Scene, hour: f64, ibl_version: u32) -> Vec3 {
    let h = hour.clamp(6.0, 19.0);
    // Map solar time to a coastal elevation & azimuth so golden hour sits low
    // over the offshore ocean (-X / -Z), backlighting the curling wave faces
    // and casting sparkling reflections onto the wet beach sand!
    let day_frac = ((h - 6.0) / 13.0).clamp(0.0, 1.0);
    let elev_deg = (10.5 + 50.0 * (day_frac * core::f64::consts::PI).sin()).clamp(9.0, 62.0);
    let azim_deg = -115.0 - 45.0 * day_frac; // offshore-quartering azimuth

    let (se, ce) = sin_cos(elev_deg.to_radians());
    let (sa, ca) = sin_cos(azim_deg.to_radians());
    let sun_dir = Vec3::new(ce * ca, se, ce * sa)
        .normalize()
        .unwrap_or(Vec3::new(-0.82, 0.28, -0.50));

    let golden = (1.0 - ((elev_deg - 9.0) / 26.0).clamp(0.0, 1.0)) as f32;
    let turb = 2.4 + 1.4 * f64::from(golden);

    let (sun_color, sun_lux) = match sunlight(elev_deg, turb) {
        Ok(s) => (
            [
                (s.color[0] as f32).clamp(0.6, 1.0),
                (s.color[1] as f32 * (1.0 - 0.14 * golden)).clamp(0.45, 1.0),
                (s.color[2] as f32 * (1.0 - 0.32 * golden)).clamp(0.25, 1.0),
            ],
            s.lux.clamp(24_000.0, 82_000.0),
        ),
        Err(_) => ([1.0, 0.86, 0.66], 46_000.0),
    };

    let sky_lux = 9_500.0 + 7_500.0 * (1.0 - f64::from(golden));
    let daylight = Daylight {
        sun_toward: sun_dir,
        sun_lux,
        sun_color,
        ambient_lux: sky_lux,
    };
    scene.set_daylight(&daylight);

    // Subtle sky bounce fill from the opposite shoreward sky dome so wave
    // troughs and curled faces retain rich translucent teal color in shadow.
    let fill_dir = Vec3::new(0.55, 0.58, 0.60).normalize().unwrap_or(Vec3::Y);
    scene.lights.push(LightSource::Sun {
        direction: fill_dir,
        color: [0.58, 0.82, 1.0],
        lux: 9_200.0,
    });

    // Sky horizon and zenith colors shift smoothly from crisp coastal cerulean
    // at midday to warm amber-apricot golden hour near sunset.
    let zenith = [
        0.14 + 0.16 * golden,
        0.48 - 0.10 * golden,
        0.94 - 0.24 * golden,
    ];
    let horizon = [
        0.52 + 0.44 * golden,
        0.78 - 0.10 * golden,
        0.98 - 0.36 * golden,
    ];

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
    let sky_nits = (sky_lux / core::f64::consts::PI).max(60.0);
    scene.atmosphere = Some(Atmosphere::from_optical_depths(
        tau_r, tau_a, turb, sun_dir, sun_color, sun_lux, horizon, sky_nits,
    ));

    // Outdoor SkyIbl for crisp Fresnel sky reflection & sparkling golden sun glitter.
    let h0 = f64::from(horizon[0]);
    let h1 = f64::from(horizon[1]);
    let h2 = f64::from(horizon[2]);
    let dz0 = f64::from(zenith[0]) - h0;
    let dz1 = f64::from(zenith[1]) - h1;
    let dz2 = f64::from(zenith[2]) - h2;
    let sc0 = f64::from(sun_color[0]);
    let sc1 = f64::from(sun_color[1]);
    let sc2 = f64::from(sun_color[2]);
    let g_f = f64::from(golden);
    let glint_hi = 4.5 + 3.0 * g_f;
    let glint_lo = 0.45 * g_f;
    let ibl = SkyIbl::from_radiance(
        8,
        |dir| {
            let up = dir.y.clamp(-1.0, 1.0);
            if up >= 0.0 {
                let t = sqrt(up);
                let dot_sun =
                    (dir.x * sun_dir.x + dir.y * sun_dir.y + dir.z * sun_dir.z).clamp(0.0, 1.0);
                let glint = if dot_sun > 0.0 {
                    let d2 = dot_sun * dot_sun;
                    let d4 = d2 * d2;
                    let d8 = d4 * d4;
                    let d16 = d8 * d8;
                    (d16 * d2) * glint_hi + d4 * glint_lo
                } else {
                    0.0
                };
                [
                    (h0 + dz0 * t) * 2.6 + glint * sc0,
                    (h1 + dz1 * t) * 2.6 + glint * sc1,
                    (h2 + dz2 * t) * 2.6 + glint * sc2,
                ]
            } else {
                // Warm sandy/ocean bounce below the horizon.
                [0.14, 0.22, 0.24]
            }
        },
        u64::from(ibl_version.max(1)),
    )
    .with_outdoor(true);
    scene.sky_ibl = Some(ibl);

    scene.ev100 = 13.7 - 0.85 * f64::from(golden);
    scene.clear = [horizon[0] * 0.72, horizon[1] * 0.76, horizon[2] * 0.84, 1.0];
    sun_dir
}
