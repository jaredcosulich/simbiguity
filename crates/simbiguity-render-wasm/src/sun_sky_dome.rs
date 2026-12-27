//! Night-sky dome wiring for the Sun demo: maps `simbiguity-sky` bright stars
//! and the Moon's ephemeris/phase into room coordinates behind the window and
//! drives the shared [`SkyDome`] in `simbiguity-render`.

use std::vec::Vec;

use simbiguity_math::Vec3;
use simbiguity_render::sky_dome::{
    bright_limb_tangent, limiting_magnitude_for_ev100, MoonDisc, SkyDome, StarPoint, StarTier,
    MAX_STAR_MAGNITUDE,
};
use simbiguity_render::Scene;
use simbiguity_sky::stars_compact::for_each_visible_star;

use crate::sun_scene::{glow_nits, room_toward, SunSky, MOON_COLOR};

/// Radius of the Sun demo's night-sky star dome, metres.
pub const SUN_SKY_DOME_RADIUS: f64 = 80.0;

/// Distance of the Moon disc from [`SUN_DOME_ORIGIN`], metres (slightly inside
/// [`SUN_SKY_DOME_RADIUS`] so the Moon occludes stars behind it).
pub const SUN_MOON_RADIUS: f64 = 78.0;

/// Apparent angular radius of the Moon disc in the Sun demo window, degrees.
/// Enlarged gently from the real 0.26° so thin crescents remain legible inside
/// a single window pane without clipping the frame.
pub const SUN_MOON_ANGULAR_RADIUS_DEG: f64 = 1.15;

/// Star magnitude tiers tuned for viewing through the Sun demo's small window
/// panes under night vision (`Post::vision`).
pub const SUN_STAR_TIERS: [StarTier; 3] = [
    StarTier {
        max_magnitude: 1.5,
        color: [0.95, 0.97, 1.0],
        emissive: 4.2,
        radius: 0.34,
    },
    StarTier {
        max_magnitude: 2.8,
        color: [0.85, 0.90, 1.0],
        emissive: 2.2,
        radius: 0.25,
    },
    StarTier {
        max_magnitude: MAX_STAR_MAGNITUDE,
        color: [0.76, 0.84, 0.98],
        emissive: 1.15,
        radius: 0.18,
    },
];

/// World-space centre of the Sun demo's sky dome (mid-height of the window).
pub const SUN_DOME_ORIGIN: Vec3 = Vec3::new(0.0, 1.4, 0.0);

/// Minimum outward (`+x`) component for a sky-dome body to sit inside the
/// window wall's forward view cone.
pub const WINDOW_CONE_MIN_X: f64 = 0.05;

/// The direction toward an object at `(altitude, azimuth)` degrees in room
/// coordinates: `+x` out through the window (which faces compass bearing
/// `facing`), `+y` up, and `+z` to the right of someone looking out.
pub fn room_toward_alt_az(altitude: f64, azimuth: f64, facing: f64) -> Vec3 {
    let rel = (azimuth - facing).to_radians();
    let el = altitude.to_radians();
    let (se, ce) = simbiguity_math::float::sin_cos(el);
    let (sr, cr) = simbiguity_math::float::sin_cos(rel);
    Vec3::new(ce * cr, se, ce * sr)
}

/// Emissive radiance (nits) for the sky backdrop slab outside the window.
///
/// By day and during twilight this matches `sky.window_nits`. On dark
/// dark-adapted nights (`ev100` down to −11.5), capping the pure night-glow
/// backdrop contribution keeps the window sky a deep dark night backdrop rather
/// than clipping to white, so the Moon's phase and stars read clearly against
/// it while the window portal light still uses the true physical `window_nits`.
pub fn sky_slab_emissive(sky: &SunSky) -> f32 {
    let night_nits = glow_nits(sky.night.glow_lux);
    let twilight_nits = (sky.window_nits - night_nits).max(0.0);
    let exp = simbiguity_render::brdf::exposure(sky.ev100).max(1e-6);
    let backdrop_night_nits = night_nits.min(0.018 / exp);
    (twilight_nits + backdrop_night_nits).max(1e-7) as f32
}

/// Collects the bright stars from the compact catalogue that sit above the
/// horizon, are brighter than `max_mag`, and fall inside the window's forward
/// view cone.
pub fn collect_window_stars(sky: &SunSky, max_mag: f64) -> Vec<StarPoint> {
    let mut star_points = Vec::new();
    for_each_visible_star(sky.jd, &sky.place, max_mag, 0.0, &mut |horiz, magnitude| {
        let dir = room_toward_alt_az(horiz.altitude, horiz.azimuth, sky.facing);
        if dir.x > WINDOW_CONE_MIN_X {
            star_points.push(StarPoint {
                direction: dir,
                magnitude,
                color: [0.92, 0.96, 1.0],
            });
        }
    });
    star_points
}

/// Builds the plain-number [`MoonDisc`] for the Sun demo window, returning
/// `None` when the Moon is below the horizon or behind the window wall.
pub fn build_window_moon_disc(sky: &SunSky) -> Option<MoonDisc> {
    if sky.night.moon.apparent_altitude <= 0.0 {
        return None;
    }
    let moon_dir = room_toward_alt_az(
        sky.night.moon.apparent_altitude,
        sky.night.moon.azimuth,
        sky.facing,
    );
    if moon_dir.x <= WINDOW_CONE_MIN_X {
        return None;
    }
    let sun_dir = room_toward(&sky.position, sky.facing);
    let bright_limb_dir = bright_limb_tangent(moon_dir, sun_dir);
    let exp = simbiguity_render::brdf::exposure(sky.ev100).max(1e-6);
    let illum = sky.night.moon.phase.illuminated_fraction.clamp(0.0, 1.0);
    let lit_post = 3.2 + 2.8 * illum;
    Some(MoonDisc {
        direction: moon_dir,
        bright_limb_dir,
        illuminated_fraction: illum,
        angular_radius: SUN_MOON_ANGULAR_RADIUS_DEG.to_radians(),
        color: MOON_COLOR,
        emissive: (lit_post / exp) as f32,
        dark_color: [0.05, 0.06, 0.09],
        dark_emissive: (0.008 / exp) as f32,
    })
}

/// Updates the Sun demo's [`SkyDome`] (visible bright stars and phase-shaded
/// Moon disc) for `sky`. Adds nothing in daylight (`sun.elevation > 0°`).
pub fn apply_sky_dome(scene: &mut Scene, dome: &SkyDome, sky: &SunSky) {
    if sky.position.elevation > 0.0 {
        dome.clear(scene);
        return;
    }
    let max_mag = limiting_magnitude_for_ev100(sky.ev100);
    dome.clear_stars(scene);
    for_each_visible_star(sky.jd, &sky.place, max_mag, 0.0, &mut |horiz, magnitude| {
        let dir = room_toward_alt_az(horiz.altitude, horiz.azimuth, sky.facing);
        if dir.x > WINDOW_CONE_MIN_X {
            dome.push_star(scene, dir, magnitude, max_mag);
        }
    });
    let moon_disc = build_window_moon_disc(sky);
    dome.update_moon(scene, moon_disc.as_ref());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sun::{SunView, SUN_READOUT_COUNT};
    use crate::sun_scene::{sun_sky, SunSettings};

    fn angle_deg(a: Vec3, b: Vec3) -> f64 {
        let dot = a
            .normalize()
            .unwrap()
            .dot(b.normalize().unwrap())
            .clamp(-1.0, 1.0);
        dot.acos().to_degrees()
    }

    /// Required acceptance test: on 4 December 2025 in London (full moon), the
    /// angular error between the drawn Moon disc centre on the sky dome and
    /// the Moon direction reported by the readouts is at most 0.5°.
    #[test]
    fn full_moon_disc_is_where_the_readout_says() {
        let view = SunView::new(SunSettings {
            place: 0, // London
            date: 4,  // 4 Dec full moon
            hour: 22.0,
            turbidity: 1,
            facing: 2, // South window (sees SE moon)
        })
        .unwrap();
        let r = view.readouts();
        let moon_alt = r[SUN_READOUT_COUNT];
        let moon_az = r[SUN_READOUT_COUNT + 1];
        assert!(moon_alt > 40.0, "expected high full moon, got {moon_alt}°");
        assert!(view.sky_dome.moon_visible(&view.scene));

        let center = view.sky_dome.moon_world_center(&view.scene).unwrap();
        let drawn_dir = (center - SUN_DOME_ORIGIN).normalize().unwrap();
        let readout_dir = room_toward_alt_az(moon_alt, moon_az, view.sky.facing);
        let err_deg = angle_deg(drawn_dir, readout_dir);
        assert!(
            err_deg <= 0.5,
            "full_moon_disc_is_where_the_readout_says: error {err_deg:.4}° > 0.5°"
        );
    }

    /// Required acceptance test: on 23 December 2025 evening in London (thin
    /// waxing crescent in the west), both the Moon disc's bright-limb basis
    /// axis and the actual centroid of its lit lune vertices point toward the
    /// set Sun within 5°.
    #[test]
    fn crescent_bright_limb_faces_the_set_sun() {
        let view = SunView::new(SunSettings {
            place: 0, // London
            date: 6,  // 23 Dec crescent
            hour: 17.5,
            turbidity: 1,
            facing: 3, // West window
        })
        .unwrap();
        assert!(
            view.sky.position.elevation < 0.0,
            "sun should be set at 17:30 Dec 23"
        );
        assert!(
            view.sky.night.moon.apparent_altitude > 0.0,
            "crescent should be above horizon"
        );
        let illum = view.sky.night.moon.phase.illuminated_fraction;
        assert!(
            (0.05..0.35).contains(&illum),
            "expected crescent fraction, got {illum}"
        );
        assert!(view.sky_dome.moon_visible(&view.scene));

        let moon_dir = room_toward_alt_az(
            view.sky.night.moon.apparent_altitude,
            view.sky.night.moon.azimuth,
            view.sky.facing,
        );
        let sun_dir = room_toward(&view.sky.position, view.sky.facing);
        let expected_limb = bright_limb_tangent(moon_dir, sun_dir);

        let basis_limb = view
            .sky_dome
            .moon_bright_limb_world_dir(&view.scene)
            .unwrap();
        let basis_err = angle_deg(basis_limb, expected_limb);
        assert!(
            basis_err <= 5.0,
            "crescent basis bright-limb error {basis_err:.3}° > 5°"
        );

        let lune_dir = view.sky_dome.lit_lune_offset_dir(&view.scene).unwrap();
        let lune_err = angle_deg(lune_dir, expected_limb);
        assert!(
            lune_err <= 5.0,
            "crescent lit lune vertex centroid error {lune_err:.3}° > 5°"
        );
    }

    /// Required acceptance test: at noon on any date (including after
    /// switching away from a moonlit night), zero sky-dome star instances are
    /// drawn and the Moon disc is hidden.
    #[test]
    fn no_moon_or_stars_in_daylight() {
        let mut view = SunView::new(SunSettings {
            place: 0,
            date: 1, // 21 Jun noon
            hour: 12.0,
            turbidity: 1,
            facing: 2,
        })
        .unwrap();
        assert_eq!(view.sky_dome.star_instance_count(&view.scene), 0);
        assert!(!view.sky_dome.moon_visible(&view.scene));

        // Populate a dark moonlit night, then return to noon — everything clears.
        view.set(SunSettings {
            place: 0,
            date: 4,
            hour: 22.0,
            turbidity: 1,
            facing: 2,
        })
        .unwrap();
        assert!(view.sky_dome.moon_visible(&view.scene));
        assert!(view.sky_dome.star_instance_count(&view.scene) > 0);

        view.set(SunSettings {
            place: 0,
            date: 3, // 21 Dec noon
            hour: 12.0,
            turbidity: 1,
            facing: 2,
        })
        .unwrap();
        assert_eq!(view.sky_dome.star_instance_count(&view.scene), 0);
        assert!(!view.sky_dome.moon_visible(&view.scene));
    }

    /// Verifies `sky_slab_emissive`, `collect_window_stars`, and
    /// `build_window_moon_disc` across moonless, full-moon, behind-window, and
    /// daytime states.
    #[test]
    fn sky_dome_helpers_cull_window_cone_and_cap_dark_backdrop() {
        let moonless = sun_sky(SunSettings {
            place: 0,
            date: 5,
            hour: 2.0,
            turbidity: 1,
            facing: 2,
        })
        .unwrap();
        let full = sun_sky(SunSettings {
            place: 0,
            date: 4,
            hour: 22.0,
            turbidity: 1,
            facing: 2,
        })
        .unwrap();
        let behind = sun_sky(SunSettings {
            place: 0,
            date: 4,
            hour: 22.0,
            turbidity: 1,
            facing: 0, // North window — SE moon is behind the house
        })
        .unwrap();

        let moonless_stars =
            collect_window_stars(&moonless, limiting_magnitude_for_ev100(moonless.ev100));
        let full_stars = collect_window_stars(&full, limiting_magnitude_for_ev100(full.ev100));
        assert!(
            moonless_stars.len() > full_stars.len(),
            "moonless ({}) should show more stars than full moon ({})",
            moonless_stars.len(),
            full_stars.len()
        );
        assert!(moonless_stars
            .iter()
            .all(|s| s.direction.x > WINDOW_CONE_MIN_X));

        assert!(build_window_moon_disc(&full).is_some());
        assert!(build_window_moon_disc(&behind).is_none());
        assert!(build_window_moon_disc(&moonless).is_none());

        let exp = simbiguity_render::brdf::exposure(moonless.ev100);
        let post = f64::from(sky_slab_emissive(&moonless)) * exp;
        assert!(
            post <= 0.02,
            "dark-adapted backdrop should stay dark, got post={post}"
        );

        let (mut scene, _, dome) = crate::sun_room::sun_room_with_dome();
        apply_sky_dome(&mut scene, &dome, &full);
        assert!(dome.moon_visible(&scene));
        assert!(dome.star_instance_count(&scene) > 0);
        let day = sun_sky(SunSettings {
            place: 0,
            date: 1,
            hour: 12.0,
            turbidity: 1,
            facing: 2,
        })
        .unwrap();
        apply_sky_dome(&mut scene, &dome, &day);
        assert!(!dome.moon_visible(&scene));
        assert_eq!(dome.star_instance_count(&scene), 0);
    }
}
