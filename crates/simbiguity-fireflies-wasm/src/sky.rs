//! Krisciunas–Schaefer moonlight exposure, astronomical horizontal coordinates,
//! and night-sky synchronization for the firefly meadow scene.

use simbiguity_math::float::{ln, sin_cos};
use simbiguity_math::Vec3;
use simbiguity_render::{LightSource, Material, Scene};
use simbiguity_sky::night::{NightSky, NIGHT_GLOW_LUX};
use simbiguity_sky::stars::{stars_above_horizon, Star};
use simbiguity_sky::Place;

use crate::terrain::clamp_f64;

/// Moonlight linear RGB tint (~4100 K reflected sunlight off lunar regolith).
pub const MOON_COLOR: [f32; 3] = [1.0, 0.93, 0.84];

/// Characteristic linear albedo of summer meadow grass used for physical auto-exposure.
pub const MEADOW_GRASS_ALBEDO: f64 = 0.40;

/// Radius of the star and moon sky dome, metres.
pub(crate) const SKY_DOME_RADIUS: f64 = 95.0;

/// Computes the physical exposure value `EV100` for a moonlit meadow with horizontal
/// illuminance `horizontal_lux` (lux) on grass of albedo [`MEADOW_GRASS_ALBEDO`].
///
/// Uses the standard photographic incident/reflected relation:
/// `L = E · ρ / π` cd/m², `EV100 = log₂(L · 100 / 12.5)`.
/// Under full moon (`E ≈ 0.2 lux`, `ρ = 0.4`), `L ≈ 0.0255 cd/m²` and `EV100 ≈ −2.29`.
pub fn meadow_ev100(horizontal_lux: f64) -> f64 {
    let e = if horizontal_lux.is_finite() && horizontal_lux > 0.0 {
        horizontal_lux
    } else {
        NIGHT_GLOW_LUX
    };
    let luminance = (e * MEADOW_GRASS_ALBEDO / core::f64::consts::PI).max(1e-5);
    ln(luminance * 100.0 / 12.5) / core::f64::consts::LN_2
}

/// Converts astronomical horizontal coordinates `(altitude_deg, azimuth_deg)`
/// (azimuth clockwise from North = −Z, East = +X) into a unit 3D world direction.
#[inline(never)]
pub fn horizontal_to_dir(altitude_deg: f64, azimuth_deg: f64) -> Vec3 {
    let (sa, ca) = sin_cos(altitude_deg.to_radians());
    let (saz, caz) = sin_cos(azimuth_deg.to_radians());
    Vec3::new(ca * saz, sa, -ca * caz)
        .normalize()
        .unwrap_or(Vec3::Y)
}

/// Refreshes moonlight, physical exposure, star dome, and moon disk on `scene`.
#[inline]
pub(crate) fn sync_night_sky_to_scene(
    scene: &mut Scene,
    night: &NightSky,
    stars: &[Star],
    night_jd: f64,
    place: &Place,
    star_bin_indices: [usize; 3],
    moon_instance_idx: usize,
) {
    let horiz_lux = night.horizontal_lux();
    // Physical exposure for a moonlit meadow; clamp bottom slightly so new-moon
    // scotopic darkness drops the grass into near-black while keeping flies crisp.
    scene.ev100 = clamp_f64(meadow_ev100(horiz_lux), -4.2, 2.0);
    scene.ambient_lux = horiz_lux * 0.14 + NIGHT_GLOW_LUX * 0.5;

    let moon_up = night.moon.apparent_altitude > 0.0;
    let moon_dir = if moon_up {
        horizontal_to_dir(night.moon.apparent_altitude, night.moon.azimuth)
    } else {
        Vec3::new(0.2, 0.95, -0.25).normalize().unwrap_or(Vec3::Y)
    };
    let moon_lux = if moon_up {
        night.moonlight.lux.max(NIGHT_GLOW_LUX)
    } else {
        NIGHT_GLOW_LUX
    };

    if let Some(slot0) = scene.lights.first_mut() {
        *slot0 = LightSource::Sun {
            direction: moon_dir,
            lux: moon_lux,
            color: MOON_COLOR,
        };
    }

    // Update sky clear tint softly from moonlight (deep velvety night sky).
    let moon_factor = clamp_f64(horiz_lux / 0.22, 0.0, 1.0) as f32;
    scene.clear = [
        0.0001 + 0.0005 * moon_factor,
        0.0002 + 0.0010 * moon_factor,
        0.0006 + 0.0026 * moon_factor,
        1.0,
    ];

    // Star dome from Yale Bright Star Catalogue above the horizon.
    for idx in star_bin_indices {
        scene.instances[idx].offsets.clear();
    }
    let visible_stars = stars_above_horizon(stars, night_jd, place);
    for vs in visible_stars {
        if vs.horizontal.altitude < 4.0 {
            continue;
        }
        let dir = horizontal_to_dir(vs.horizontal.altitude, vs.horizontal.azimuth);
        let pos = dir * SKY_DOME_RADIUS;
        let tier = if vs.star.magnitude < 1.5 {
            0
        } else if vs.star.magnitude < 2.8 {
            1
        } else {
            2
        };
        scene.instances[star_bin_indices[tier]].offsets.push(pos);
    }

    // Moon disk on the sky dome when above the horizon.
    let moon_inst = &mut scene.instances[moon_instance_idx];
    moon_inst.offsets.clear();
    if moon_up {
        let illum = clamp_f64(night.moon.phase.illuminated_fraction, 0.02, 1.0) as f32;
        moon_inst.material = Material::unlit(MOON_COLOR).with_emissive(1.2 + 7.5 * illum);
        moon_inst.offsets.push(moon_dir * (SKY_DOME_RADIUS - 3.0));
    }
}
