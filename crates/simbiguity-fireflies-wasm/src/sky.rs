//! Krisciunas–Schaefer moonlight exposure, astronomical horizontal coordinates,
//! and night-sky synchronization for the firefly meadow scene.

use std::vec::Vec;

use simbiguity_math::float::ln;
use simbiguity_math::Vec3;
use simbiguity_render::sky_dome::{
    bright_limb_tangent, MoonDisc, SkyDome, StarPoint, MAX_STAR_MAGNITUDE,
};
use simbiguity_render::{LightSource, Scene};
use simbiguity_sky::night::{NightSky, NIGHT_GLOW_LUX};
use simbiguity_sky::stars_compact::visible_star_positions;
use simbiguity_sky::sun::solar_position_jd;
use simbiguity_sky::Place;

pub use simbiguity_render::sky_dome::horizontal_to_dir;

use crate::terrain::clamp_f64;

/// Moonlight linear RGB tint (~4100 K reflected sunlight off lunar regolith).
pub const MOON_COLOR: [f32; 3] = [1.0, 0.93, 0.84];

/// Characteristic linear albedo of summer meadow grass used for physical auto-exposure.
pub const MEADOW_GRASS_ALBEDO: f64 = 0.40;

/// Radius of the star and moon sky dome, metres.
pub(crate) const SKY_DOME_RADIUS: f64 = 95.0;

/// Distance of the Moon disc on the meadow sky dome, metres.
pub(crate) const MEADOW_MOON_RADIUS: f64 = SKY_DOME_RADIUS - 3.0;

/// Apparent angular radius of the Moon disc in the meadow sky, radians.
const MEADOW_MOON_ANGULAR_RADIUS: f64 = 1.9 / MEADOW_MOON_RADIUS;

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

/// Refreshes moonlight, physical exposure, star dome, and phase-shaded moon disc
/// on `scene` via the shared [`SkyDome`] builder in `simbiguity-render`.
#[inline]
pub(crate) fn sync_night_sky_to_scene(
    scene: &mut Scene,
    night: &NightSky,
    night_jd: f64,
    place: &Place,
    sky_dome: &SkyDome,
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

    let visible_stars = visible_star_positions(night_jd, place, MAX_STAR_MAGNITUDE, 4.0);
    let mut star_points = Vec::with_capacity(visible_stars.len());
    for (horiz, magnitude) in visible_stars {
        star_points.push(StarPoint {
            direction: horizontal_to_dir(horiz.altitude, horiz.azimuth),
            magnitude,
            color: [0.92, 0.96, 1.0],
        });
    }

    let moon_disc = if moon_up {
        let sun = solar_position_jd(night_jd, place);
        let sun_dir = horizontal_to_dir(sun.elevation, sun.azimuth);
        let bright_limb_dir = bright_limb_tangent(moon_dir, sun_dir);
        let exp = simbiguity_render::brdf::exposure(scene.ev100).max(1e-6);
        let illum = clamp_f64(night.moon.phase.illuminated_fraction, 0.02, 1.0);
        Some(MoonDisc {
            direction: moon_dir,
            bright_limb_dir,
            illuminated_fraction: night.moon.phase.illuminated_fraction,
            angular_radius: MEADOW_MOON_ANGULAR_RADIUS,
            color: MOON_COLOR,
            emissive: ((1.2 + 7.5 * illum) / exp) as f32,
            dark_color: [0.02, 0.03, 0.05],
            dark_emissive: (0.005 / exp) as f32,
        })
    } else {
        None
    };

    sky_dome.update(scene, &star_points, MAX_STAR_MAGNITUDE, moon_disc.as_ref());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{smoky_mountains_place, PresetKind, FULL_MOON_JD};
    use crate::scene::MeadowScene;
    use simbiguity_sky::stars::{bright_stars, stars_above_horizon};

    /// Verifies that migrating the firefly meadow onto the shared
    /// `simbiguity-render::sky_dome::SkyDome` populates the exact same three
    /// star magnitude tiers as the legacy Yale catalogue path, places the Moon
    /// at the ephemeris direction on the dome, and keeps Moon nodes
    /// non-shadow-casting.
    #[test]
    fn shared_sky_dome_matches_legacy_fireflies_sky() {
        let meadow = MeadowScene::new(PresetKind::Dusk, 0).expect("dusk meadow");
        let place = smoky_mountains_place().expect("place");
        let full_stars = bright_stars().expect("bright stars");
        let legacy_visible: Vec<_> = stars_above_horizon(&full_stars, FULL_MOON_JD, &place)
            .into_iter()
            .filter(|vs| vs.horizontal.altitude >= 4.0)
            .collect();

        let mut legacy_bins = [0usize; 3];
        for vs in &legacy_visible {
            let tier = if vs.star.magnitude < 1.5 {
                0
            } else if vs.star.magnitude < 2.8 {
                1
            } else {
                2
            };
            legacy_bins[tier] += 1;
        }
        let actual_bins = meadow
            .sky_dome
            .star_bin_indices
            .map(|idx| meadow.scene.instances[idx].offsets.len());
        let actual_total: usize = actual_bins.iter().sum();
        assert_eq!(actual_total, legacy_visible.len());
        // Compact 0.025-mag encoding can shift a star sitting right on a tier cutoff (1.5 / 2.8)
        // to the adjacent tier by at most 1 star while keeping total visible stars identical.
        for (a, l) in actual_bins.into_iter().zip(legacy_bins) {
            assert!(
                a.abs_diff(l) <= 1,
                "tier count mismatch: actual={actual_bins:?} legacy={legacy_bins:?}"
            );
        }

        assert!(meadow.sky_dome.moon_visible(&meadow.scene));
        let moon_center = meadow
            .sky_dome
            .moon_world_center(&meadow.scene)
            .expect("moon visible");
        let expected_dir = horizontal_to_dir(
            meadow.night.moon.apparent_altitude,
            meadow.night.moon.azimuth,
        );
        let placed_dir = moon_center.normalize().expect("non-zero");
        let dot = placed_dir.dot(expected_dir).clamp(-1.0, 1.0);
        let err_deg = dot.acos().to_degrees();
        assert!(err_deg < 0.05, "moon direction error {err_deg}° >= 0.05°");

        // Moon nodes must stay emissive so they never cast shadows onto the meadow.
        assert!(
            meadow.scene.nodes[meadow.sky_dome.moon_dark_node.0]
                .material
                .emissive
                > 0.0
        );
        assert!(
            meadow.scene.nodes[meadow.sky_dome.moon_lit_node.0]
                .material
                .emissive
                > 0.0
        );
    }
}
