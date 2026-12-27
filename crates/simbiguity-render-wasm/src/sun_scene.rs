//! The sun demo's room: the shadows demo's window room, lit by the real sun
//! for a chosen place, date and time, through a window facing a chosen
//! compass direction.
//!
//! `simbiguity-sky` works out where the sun is, how bright and what colour
//! its beam is, and what colour the sky is. This module turns those plain
//! numbers into the renderer's [`Daylight`], recolours the sky seen through
//! the window, and meters the camera. The renderer never learns where the
//! numbers came from.

use simbiguity_math::float::{asin, atan2, ln};
use simbiguity_math::Vec3;
use simbiguity_render::{Daylight, LightSource, NodeId, Scene, SkyIbl};
use simbiguity_sky::atmosphere::{luminance, twilight_fade};
use simbiguity_sky::moon::moon_times_jd;
use simbiguity_sky::night::night_sky_jd;
use simbiguity_sky::sun::{solar_position_jd, GEOMETRIC_HORIZON};
use simbiguity_sky::{day_times, sunlight, DayTimes, Place, PreethamSky, SkyError, SolarPosition};
use simbiguity_sky::{MoonTimes, NightSky, Sunlight, UtcDateTime};

use crate::shadows_scene::window_room;

/// The places the page offers: name, latitude °N, longitude °E.
pub const PLACES: [(&str, f64, f64); 4] = [
    ("London", 51.5, -0.13),
    ("Quito", -0.18, -78.47),
    ("Sydney", -33.87, 151.21),
    ("Tromsø", 69.65, 18.96),
];

/// The year every date is in.
pub const YEAR: i32 = 2025;

/// The dates the page offers, `(month, day)`: the March equinox, the June
/// solstice, the September equinox and the December solstice of [`YEAR`],
/// then three nights chosen for the Moon: the full moon of 4 December
/// (full at 23:14 UTC), 19 December (the night before the new moon, so
/// moonless) and 23 December (a three-day-old crescent in the evening west).
pub const DATES: [(u32, u32); 7] = [
    (3, 20),
    (6, 21),
    (9, 22),
    (12, 21),
    (12, 4),
    (12, 19),
    (12, 23),
];

/// The haze settings the page offers: very clear, clear, hazy.
pub const TURBIDITIES: [f64; 3] = [2.0, 3.0, 6.0];

/// The compass bearings the window can face: north, east, south, west.
pub const FACINGS: [f64; 4] = [0.0, 90.0, 180.0, 270.0];

/// The share of the outdoor daylight on level ground that reaches the
/// room's surfaces indirectly, bounced off the sky, the floor and the
/// walls. Architects call this the *daylight factor*; 2–5% is a well-lit
/// room near a window.
pub const DAYLIGHT_FACTOR: f64 = 0.03;

/// The exposure, EV₁₀₀, for a sunny room; auto-exposure leans toward it.
pub const SUNNY_EV100: f64 = 12.0;

/// How high (degrees) the sky seen through the window is sampled.
pub const WINDOW_VIEW_ELEVATION: f64 = 10.0;

/// What the page picks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SunSettings {
    /// Index into [`PLACES`].
    pub place: usize,
    /// Index into [`DATES`].
    pub date: usize,
    /// Local mean time, hours after midnight, `0..24`.
    pub hour: f64,
    /// Index into [`TURBIDITIES`].
    pub turbidity: usize,
    /// Index into [`FACINGS`].
    pub facing: usize,
}

impl Default for SunSettings {
    fn default() -> SunSettings {
        SunSettings {
            place: 0,
            date: 1,
            hour: 17.0,
            turbidity: 1,
            facing: 3,
        }
    }
}

impl SunSettings {
    /// The settings with every index clamped into its table and the hour
    /// into `0..24`, so the page can never index past a table's end.
    pub fn clamped(self) -> SunSettings {
        SunSettings {
            place: self.place.min(PLACES.len() - 1),
            date: self.date.min(DATES.len() - 1),
            hour: if self.hour.is_finite() {
                self.hour.clamp(0.0, 23.999)
            } else {
                12.0
            },
            turbidity: self.turbidity.min(TURBIDITIES.len() - 1),
            facing: self.facing.min(FACINGS.len() - 1),
        }
    }
}

/// Everything the sky crate says about one moment, plus what the room
/// does with it.
#[derive(Debug, Clone, PartialEq)]
pub struct SunSky {
    /// Where the sun is.
    pub position: SolarPosition,
    /// The day's sunrise, noon and sunset, hours UTC.
    pub day: DayTimes,
    /// The direct beam outdoors.
    pub sunlight: Sunlight,
    /// Light from the sky alone on level ground outdoors, lux.
    pub sky_lux: f64,
    /// The sky seen through the window: linear RGB, unit luminance.
    pub window_color: [f32; 3],
    /// The sky's luminance through the window, cd/m².
    pub window_nits: f64,
    /// What the renderer is given.
    pub daylight: Daylight,
    /// Camera exposure, EV₁₀₀.
    pub ev100: f64,
    /// The place's offset from UTC in local mean time, hours.
    pub offset: f64,
    /// The Moon, its light and the moonless sky's glow.
    pub night: NightSky,
    /// Moonrise and moonset that local day, local mean time hours.
    pub moon_times: MoonTimes,
    /// Is the Moon, rather than the Sun, the light shining in?
    pub moonlit: bool,
    /// Pre-integrated sky IBL (2nd-order SH + prefiltered GGX roughness strip)
    /// rotated into room coordinates and scaled for indoor sky fill.
    pub sky_ibl: SkyIbl,
}

/// The Moon's light colour: sunlight off grey rock, a little warmer than
/// daylight. (The eye, on its rods, sees it colourless; the camera does not.)
pub const MOON_COLOR: [f32; 3] = crate::night_scene::MOON;

/// The exposure below which the renderer's night-vision stage turns on:
/// around a moonlit room, where the eye shifts from cones to rods (mesopic
/// into scotopic vision).
pub const NIGHT_VISION_EV100: f64 = -4.0;

/// The furthest the camera opens up, EV₁₀₀: about six stops past a full-moon
/// room, matching a dark-adapted eye so crescent and moonless nights read as
/// dim, grey and soft rather than near-black or falsely bright as dusk.
pub const DARKEST_EV100: f64 = -11.5;

/// The direction toward a sun at `position`, in room coordinates: +x out
/// through the window (which faces compass bearing `facing`), y up, and +z
/// to the right of someone looking out.
pub fn room_toward(position: &SolarPosition, facing: f64) -> Vec3 {
    let rel = (position.azimuth - facing).to_radians();
    let el = position.elevation.to_radians();
    let (se, ce) = simbiguity_math::float::sin_cos(el);
    let (sr, cr) = simbiguity_math::float::sin_cos(rel);
    Vec3::new(ce * cr, se, ce * sr)
}

/// Builds a 6-face cube-map `SkyIbl` from `sky` in room coordinates (`+x` =
/// compass bearing `facing`), scaled by `scale` for indoor bounce fill.
fn room_sky_ibl(
    sky: &PreethamSky,
    facing: f64,
    fade: f64,
    night_glow_nits: f64,
    scale: f64,
    version: u64,
    with_ibl: bool,
) -> SkyIbl {
    let eval = |dir: Vec3| -> [f64; 3] {
        let rel = atan2(dir.z, dir.x).to_degrees();
        let az = (facing + rel).rem_euclid(360.0);
        let el = if dir.y >= 0.0 {
            asin(dir.y.clamp(0.0, 1.0)).to_degrees().max(0.5)
        } else {
            8.0
        };
        let r = sky.radiance_at(el, az);
        if dir.y >= 0.0 {
            [
                (r[0] * fade + night_glow_nits) * scale,
                (r[1] * fade + night_glow_nits) * scale,
                (r[2] * fade + night_glow_nits) * scale,
            ]
        } else {
            // Warm oak/plaster floor bounce below the horizon.
            let avg = (r[0] + r[1] + r[2]) * (1.0 / 3.0) * fade + night_glow_nits;
            [avg * 0.42 * scale, avg * 0.34 * scale, avg * 0.24 * scale]
        }
    };
    let (res, top) = if with_ibl {
        (12, simbiguity_render::ibl::IBL_TILE_INNER)
    } else {
        (1, 4)
    };
    SkyIbl::from_radiance_sized(res, top, eval, version).with_outdoor(false)
}

/// Works out the sun and sky for `settings`, optionally skipping the expensive
/// `SkyIbl` cubemap bake when only scalar colours are needed.
#[inline(never)]
pub(crate) fn sun_sky_with_ibl(settings: SunSettings, with_ibl: bool) -> Result<SunSky, SkyError> {
    let s = settings.clamped();
    let (_, lat, lon) = PLACES[s.place];
    let (month, day) = DATES[s.date];
    let turbidity = TURBIDITIES[s.turbidity];
    let facing = FACINGS[s.facing];
    let place = Place::new(lat, lon)?;
    let offset = place.mean_time_offset_hours();
    let midnight = UtcDateTime::new(YEAR, month, day, 0.0)?.julian_day()?;
    let jd = midnight + (s.hour - offset) / 24.0;
    let position = solar_position_jd(jd, &place);
    let days = day_times(YEAR, month, day, &place, GEOMETRIC_HORIZON)?;
    let beam = sunlight(position.elevation, turbidity)?;
    let fade = twilight_fade(position.elevation);
    let sky = PreethamSky::new(position.elevation, position.azimuth, turbidity)?;
    let sky_lux = luminance(sky.environment(8, 16)?.horizontal_illuminance()) * fade;
    let window = sky.radiance_at(WINDOW_VIEW_ELEVATION, facing);
    let window_lum = luminance(window);
    let window_color = if window_lum > 0.0 {
        [
            (window[0] / window_lum) as f32,
            (window[1] / window_lum) as f32,
            (window[2] / window_lum) as f32,
        ]
    } else {
        [1.0; 3]
    };
    let night = night_sky_jd(jd, &place)?;
    let moon_times = moon_times_jd(midnight - offset / 24.0, &place);
    let (shine, moonlit) = room_beam(&position, &beam, &night, facing);
    // The beam only gets in through the window: a sun behind the house, or
    // below the horizon, lights nothing directly.
    let through_window = if shine.toward.x > 0.0 { shine.lux } else { 0.0 };
    let (sin_el, _) = simbiguity_math::float::sin_cos(position.elevation.max(0.0).to_radians());
    let ambient = DAYLIGHT_FACTOR * (sky_lux + beam.lux * sin_el + night.horizontal_lux());
    let metered = ambient + 0.15 * through_window * shine.toward.x.max(0.0);
    // Deterministic version tag from settings so FrameBuf re-uploads the sky
    // IBL whenever place, date, time, haze or window facing changes.
    let version = ((s.place as u64) << 48)
        ^ ((s.date as u64) << 40)
        ^ ((s.turbidity as u64) << 32)
        ^ ((s.facing as u64) << 24)
        ^ ((s.hour * 1000.0) as u64)
        ^ 1;
    let night_nits = glow_nits(night.glow_lux);
    let ibl_night_nits = glow_nits(night.horizontal_lux());
    let ibl_scale = if sky_lux > 1e-3 {
        (ambient / sky_lux).clamp(DAYLIGHT_FACTOR, 0.25)
    } else {
        DAYLIGHT_FACTOR
    };
    let sky_ibl = room_sky_ibl(
        &sky,
        facing,
        fade,
        ibl_night_nits,
        ibl_scale,
        version,
        with_ibl,
    );
    Ok(SunSky {
        position,
        day: days,
        sunlight: beam,
        sky_lux,
        window_color,
        window_nits: window_lum * fade + night_nits,
        daylight: Daylight {
            sun_toward: shine.toward,
            sun_lux: through_window,
            sun_color: shine.color,
            ambient_lux: ambient,
        },
        ev100: auto_exposure(metered),
        offset,
        night,
        moon_times,
        moonlit,
        sky_ibl,
    })
}

/// Works out the sun and sky for `settings`.
pub fn sun_sky(settings: SunSettings) -> Result<SunSky, SkyError> {
    sun_sky_with_ibl(settings, true)
}

/// The direct light that can shine in at the window: its direction in
/// room coordinates, its illuminance facing it, lux, and its colour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Beam {
    /// Unit direction toward the light, as [`room_toward`].
    pub toward: Vec3,
    /// Illuminance on a surface facing it, lux.
    pub lux: f64,
    /// Linear RGB colour.
    pub color: [f32; 3],
}

/// Is the Moon, not the Sun, the light shining in? Only once the sun is
/// down (elevation `sun_elevation` ≤ 0°) and the moon is up and giving
/// light (`moon_lux` > 0).
pub fn is_moonlit(sun_elevation: f64, moon_lux: f64) -> bool {
    sun_elevation <= 0.0 && moon_lux > 0.0
}

/// Whichever of the sun and moon is up and brighter, as a [`Beam`] for a
/// window facing compass bearing `facing`, and whether it is the moon.
/// By day the sun's `sunlight`; after sunset the moon's light from
/// `night`, in [`MOON_COLOR`].
pub fn room_beam(
    sun: &SolarPosition,
    sunlight: &Sunlight,
    night: &NightSky,
    facing: f64,
) -> (Beam, bool) {
    if is_moonlit(sun.elevation, night.moonlight.lux) {
        let moon = SolarPosition {
            elevation: night.moon.altitude,
            azimuth: night.moon.azimuth,
            ..*sun
        };
        let beam = Beam {
            toward: room_toward(&moon, facing),
            lux: night.moonlight.lux,
            color: MOON_COLOR,
        };
        (beam, true)
    } else {
        let beam = Beam {
            toward: room_toward(sun, facing),
            lux: sunlight.lux,
            color: rgb_f32(sunlight.color),
        };
        (beam, false)
    }
}

/// A double-precision colour narrowed to the renderer's single precision.
pub fn rgb_f32(c: [f64; 3]) -> [f32; 3] {
    [c[0] as f32, c[1] as f32, c[2] as f32]
}

/// Auto-exposure, EV₁₀₀, for a room whose surfaces get `metered` lux.
///
/// 2.5 lux per stop at EV 0 puts the shadows demo's sunny room (ambient
/// 1500 lux plus a sunlit patch) at its EV 12. Like an eye, the camera
/// only partly adapts (three quarters of the way from a sunny day's
/// EV 12), so evenings still look like evenings; but it never leaves the
/// room more than a stop and a half darker than metered, so a moonlit
/// night still shows, dim, as the dark-adapted eye sees it. The result is
/// held to [`DARKEST_EV100`]..=15.
pub fn auto_exposure(metered: f64) -> f64 {
    let ev_meter = ln((metered / 2.5).max(1e-9)) / core::f64::consts::LN_2;
    (0.75 * ev_meter + 0.25 * SUNNY_EV100)
        .min(ev_meter + 1.5)
        .clamp(DARKEST_EV100, 15.0)
}

/// The luminance, nits, of an evenly glowing sky that puts `glow_lux` on
/// level ground: lux ÷ π, because a uniform hemisphere of luminance L
/// gives illuminance πL.
pub fn glow_nits(glow_lux: f64) -> f64 {
    glow_lux / core::f64::consts::PI
}

/// The window room, closed on all four sides, with no light yet. Returns
/// it and the node of the sky slab outside the window.
pub fn sun_room() -> (Scene, Option<NodeId>) {
    let mut s = crate::surface_weather_scenes::scene_black();
    let slab = crate::surface_weather_scenes::add_unit_cube(&mut s);
    let plaster = crate::surface_weather_scenes::cat_raw("lime-plaster", 0.9);
    let oak = crate::surface_weather_scenes::cat_raw("oak", 0.55);
    window_room(&mut s, slab, plaster, oak);
    // The fourth wall, behind the camera, so only the window lets sun in.
    crate::surface_weather_scenes::add_block(
        &mut s,
        slab,
        Vec3::new(0.0, 1.3, 2.0),
        Vec3::new(4.0, 2.6, 0.1),
        plaster,
    );
    let sky = s
        .nodes
        .iter()
        .position(|n| n.material.emissive > 0.0)
        .map(NodeId);
    // The room's lighting changes dynamically on every `apply` call (from sunny
    // noon down to moonless night), so skip baking static daytime probes from
    // the un-relit sky slab and rely on the per-moment `sky_ibl` instead.
    let mut look = simbiguity_render::Look::realistic().with_render_scale(0.60);
    look.flags = look.flags.without_probes();
    look.apply_to_scene(&mut s);
    (s, sky)
}

/// Lights `scene` (from [`sun_room`]) with `sky`: the sun, the rectangular
/// window portal light, the sky IBL fill, the sky slab outside the window and
/// the camera exposure.
pub fn apply(scene: &mut Scene, sky_node: Option<NodeId>, sky: &SunSky) {
    // Keep only the sun and the single window rectangle area light.
    scene
        .lights
        .retain(|l| !matches!(l, LightSource::Area { .. }));
    let sun = scene.set_daylight(&sky.daylight);
    // Window opening in `window_room`: x = 2.0, y ∈ [0.8, 2.0], z ∈ [-0.7, 0.7].
    // Placing the rectangular emitter just inside the glass (x = 1.94) with
    // right = +Z, up = +Y makes its emitting normal right × up = −X (into room).
    let window_area = 1.4 * 1.2;
    let window_lumens = core::f64::consts::PI * sky.window_nits * window_area * 0.45;
    if window_lumens > 1e-6 {
        scene.lights.push(LightSource::rect(
            Vec3::new(1.94, 1.4, 0.0),
            Vec3::Z,
            Vec3::Y,
            1.4,
            1.2,
            window_lumens,
            8.0,
            sky.window_color,
        ));
    }
    scene.sky_ibl = Some(sky.sky_ibl.clone());
    scene.shadows.clear();
    crate::surface_weather_scenes::add_shadow(
        scene,
        sun,
        simbiguity_render::shadow::SUN_ANGULAR_RADIUS,
    );
    scene.ev100 = sky.ev100;
    scene.post.vision = sky.ev100 < NIGHT_VISION_EV100;
    if let Some(id) = sky_node {
        let m = &mut scene.node_mut(id).material;
        m.color = sky.window_color;
        m.emissive = sky.window_nits as f32;
    }
}

/// The room lit for `settings`.
pub fn sun_scene(settings: SunSettings) -> Result<(Scene, Option<NodeId>, SunSky), SkyError> {
    let (mut scene, node) = sun_room();
    let sky = sun_sky(settings)?;
    apply(&mut scene, node, &sky);
    Ok((scene, node, sky))
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_render::LightSource;

    fn at(place: usize, date: usize, hour: f64, facing: usize) -> SunSky {
        sun_sky(SunSettings {
            place,
            date,
            hour,
            turbidity: 1,
            facing,
        })
        .unwrap()
    }

    /// Indices past the end of each table are pulled back to the last
    /// entry, and an hour outside 0..24 (or not a number) is pulled into
    /// range, so nothing the page sends can index past a table.
    #[test]
    fn settings_are_clamped_into_their_tables() {
        let wild = SunSettings {
            place: 9,
            date: 9,
            hour: 30.0,
            turbidity: 9,
            facing: 9,
        }
        .clamped();
        assert_eq!(
            wild,
            SunSettings {
                place: 3,
                date: 6,
                hour: 23.999,
                turbidity: 2,
                facing: 3,
            }
        );
        let nan = SunSettings {
            hour: f64::NAN,
            ..SunSettings::default()
        };
        assert_eq!(nan.clamped().hour, 12.0);
    }

    /// In room coordinates +x is out through the window. A sun straight in
    /// front of a west-facing window (bearing 270°) on the horizon is +x; a
    /// sun due north is then to the right of someone looking out (+z); one
    /// behind the house is −x.
    #[test]
    fn room_toward_turns_bearings_into_room_directions() {
        let sun = |azimuth| SolarPosition {
            elevation: 0.0,
            apparent_elevation: 0.0,
            azimuth,
            declination: 0.0,
            hour_angle: 0.0,
            equation_of_time: 0.0,
        };
        let ahead = room_toward(&sun(270.0), 270.0);
        assert!((ahead.x - 1.0).abs() < 1e-12 && ahead.z.abs() < 1e-12);
        let right = room_toward(&sun(0.0), 270.0);
        assert!((right.z - 1.0).abs() < 1e-12, "{right:?}");
        let behind = room_toward(&sun(90.0), 270.0);
        assert!((behind.x + 1.0).abs() < 1e-12);
    }

    /// Local mean time 12:00 is solar noon give or take the equation of
    /// time (under 2 minutes at the June solstice), so London's sun is near
    /// its 61.9° peak and due south, and the page's sunrise and noon come
    /// out in local hours.
    #[test]
    fn london_june_noon_is_high_and_south() {
        let k = at(0, 1, 12.0, 2);
        assert!((k.position.elevation - 61.9).abs() < 0.2, "{k:?}");
        assert!((k.position.azimuth - 180.0).abs() < 2.0);
        assert!((k.day.solar_noon() + k.offset - 12.0).abs() < 0.05);
    }

    /// A sun shining in through a south window lights the room directly;
    /// the same sun with the window facing north is behind the house, so
    /// only the sky's indirect light gets in.
    #[test]
    fn the_beam_only_enters_through_the_window() {
        let south = at(0, 1, 12.0, 2);
        assert!(south.daylight.sun_lux > 50_000.0);
        let north = at(0, 1, 12.0, 0);
        assert_eq!(north.daylight.sun_lux, 0.0);
        assert!(north.daylight.ambient_lux > 0.0);
        assert_eq!(north.daylight.ambient_lux, south.daylight.ambient_lux);
    }

    /// At midnight in London on 21 December 2025 the sun is down and the
    /// day-old moon has set with it: no beam, a sky past astronomical
    /// twilight sends only the faint night glow through the window, and
    /// the camera opens right up while a sunny noon stops it down.
    #[test]
    fn night_is_dark_and_the_camera_adapts() {
        let night = at(0, 3, 0.0, 2);
        assert!(night.position.elevation < -18.0);
        assert_eq!(night.sunlight.lux, 0.0);
        assert_eq!(night.sky_lux, 0.0);
        assert!(!night.moonlit);
        assert_eq!(night.daylight.sun_lux, 0.0);
        let glow = simbiguity_sky::night::NIGHT_GLOW_LUX / core::f64::consts::PI;
        assert!((night.window_nits - glow).abs() < 1e-12);
        let noon = at(0, 1, 12.0, 2);
        assert!(
            noon.ev100 > night.ev100 + 5.0,
            "{} {}",
            noon.ev100,
            night.ev100
        );
        assert!((DARKEST_EV100..=15.0).contains(&night.ev100));
    }

    /// The room is closed on four sides with one glowing sky slab outside
    /// the window, and lighting it gives it exactly one sun with a shadow,
    /// the chosen exposure and the sky's colour in the window.
    #[test]
    fn the_lit_room_has_one_shadowed_sun_and_a_sky_window() {
        let (scene, node, sky) = sun_scene(SunSettings::default()).unwrap();
        let suns = scene
            .lights
            .iter()
            .filter(|l| matches!(l, LightSource::Sun { .. }))
            .count();
        assert_eq!(suns, 1);
        assert_eq!(scene.shadows.len(), 1);
        assert_eq!(scene.ev100, sky.ev100);
        let window = &scene.nodes[node.unwrap().0].material;
        assert_eq!(window.color, sky.window_color);
    }

    /// Before any light is applied the room is dark and unlit: no lights,
    /// no pre-baked daytime probes, one glowing sky slab outside the window
    /// (the only emissive node), and a fourth wall behind the camera so the
    /// window is the only way in.
    #[test]
    fn the_unlit_room_has_a_sky_slab_and_no_lights() {
        let (scene, node) = sun_room();
        assert!(scene.lights.is_empty());
        assert!(scene.probes.is_none());
        let glowing: Vec<usize> = (0..scene.nodes.len())
            .filter(|&i| scene.nodes[i].material.emissive > 0.0)
            .collect();
        assert_eq!(glowing, std::vec![node.unwrap().0]);
        // The fourth wall stands at z = 2, the far side from the back wall.
        let walls_at_z2 = scene
            .nodes
            .iter()
            .filter(|n| (n.transform.m[14] - 2.0).abs() < 1e-9)
            .count();
        assert_eq!(walls_at_z2, 1);
    }

    /// The moon takes over only when the sun is down and the moon is up:
    /// a daytime moon, however bright, never replaces the sun, and a moon
    /// below the horizon (no light) lights nothing.
    #[test]
    fn moonlit_only_after_sunset_with_the_moon_up() {
        assert!(is_moonlit(-10.0, 0.2));
        assert!(is_moonlit(0.0, 0.01));
        assert!(!is_moonlit(5.0, 0.2));
        assert!(!is_moonlit(-10.0, 0.0));
    }

    /// On the night of the December 2025 full moon, at 22:00 in London,
    /// the moon (high in the south-east) shines in through a south window
    /// with all its light and in moonlight's colour; a north window gets
    /// none of it directly.
    #[test]
    fn the_full_moon_shines_through_a_south_window() {
        let south = at(0, 4, 22.0, 2);
        assert!(south.moonlit);
        assert_eq!(south.daylight.sun_color, MOON_COLOR);
        assert!(south.daylight.sun_lux > 0.15, "{}", south.daylight.sun_lux);
        assert_eq!(south.daylight.sun_lux, south.night.moonlight.lux);
        let north = at(0, 4, 22.0, 0);
        assert!(north.moonlit);
        assert_eq!(north.daylight.sun_lux, 0.0);
    }

    /// By day the beam is the sun's, in the sun's own colour; on the
    /// moonless night of 19 December there is no beam at all.
    #[test]
    fn the_sun_is_the_beam_by_day_and_nothing_on_a_moonless_night() {
        let noon = at(0, 1, 12.0, 2);
        assert!(!noon.moonlit);
        assert_eq!(noon.daylight.sun_color, rgb_f32(noon.sunlight.color));
        let (beam, moonlit) = room_beam(&noon.position, &noon.sunlight, &noon.night, 180.0);
        assert!(!moonlit);
        assert_eq!(beam.lux, noon.sunlight.lux);
        let moonless = at(0, 5, 22.0, 2);
        assert!(!moonless.moonlit);
        assert_eq!(moonless.daylight.sun_lux, 0.0);
    }

    /// Narrowing a colour to single precision keeps each channel.
    #[test]
    fn rgb_f32_keeps_each_channel() {
        assert_eq!(rgb_f32([1.0, 0.5, 0.25]), [1.0f32, 0.5, 0.25]);
        assert_eq!(rgb_f32([0.0; 3]), [0.0f32; 3]);
    }

    /// The sunny room's meter reading (2.5 · 2¹² lux) gives EV 12; dimmer
    /// rooms open up, but never more than 1.5 stops past the meter; any
    /// darkness past the dark-adapted limit stops at [`DARKEST_EV100`], and
    /// glare at EV 15.
    #[test]
    fn auto_exposure_partly_adapts_and_is_held_in_range() {
        assert!((auto_exposure(2.5 * 4096.0) - 12.0).abs() < 1e-12);
        // 2.5 · 2⁴ lux meters EV 4; three-quarter adaptation gives 6, but
        // the 1.5-stop limit holds it at 5.5.
        assert!((auto_exposure(2.5 * 16.0) - 5.5).abs() < 1e-12);
        // 2.5 · 2⁻⁵ lux meters EV −5: 1.5 stops past it is −3.5.
        assert!((auto_exposure(2.5 / 32.0) + 3.5).abs() < 1e-12);
        // 2.5 · 2⁻⁸ lux meters EV −8: 1.5 stops past it is −6.5 (no longer
        // stopped at the old −4 full-moon floor).
        assert!((auto_exposure(2.5 / 256.0) + 6.5).abs() < 1e-12);
        assert_eq!(auto_exposure(0.0), DARKEST_EV100);
        assert_eq!(auto_exposure(1e9), 15.0);
    }

    /// On the moonless night of 19 December at 03:00 in London, auto-exposure
    /// opens well past the old −4 EV full-moon floor (to at least −6 EV) so
    /// the room renders dimly visible rather than black.
    #[test]
    fn moonless_night_exposes_past_the_full_moon_floor() {
        let moonless = at(0, 5, 3.0, 2);
        assert!(!moonless.moonlit);
        assert!(
            moonless.ev100 <= -6.0,
            "expected moonless ev100 <= -6.0, got {}",
            moonless.ev100
        );
        assert!((DARKEST_EV100..NIGHT_VISION_EV100).contains(&moonless.ev100));
    }

    /// Moonless and evening-crescent nights both open past the old −4 EV floor
    /// while staying at least two stops darker than a full-moon night, keeping
    /// the visual ordering from full moon down to moonless night.
    #[test]
    fn moon_nights_keep_their_order() {
        let full = at(0, 4, 22.0, 2);
        let crescent = at(0, 6, 18.0, 3);
        let moonless = at(0, 5, 3.0, 2);
        assert!(
            crescent.ev100 < NIGHT_VISION_EV100,
            "crescent ev100 {} should expose past {}",
            crescent.ev100,
            NIGHT_VISION_EV100
        );
        assert!(
            full.ev100 - moonless.ev100 >= 2.0,
            "expected >= 2 stops between full ({}) and moonless ({})",
            full.ev100,
            moonless.ev100
        );
        assert!(
            full.ev100 - crescent.ev100 >= 2.0,
            "expected >= 2 stops between full ({}) and crescent ({})",
            full.ev100,
            crescent.ev100
        );
        assert!(
            crescent.ev100 >= moonless.ev100,
            "crescent ({}) should not expose darker than moonless ({})",
            crescent.ev100,
            moonless.ev100
        );
    }

    /// The renderer's night-vision post stage turns on when the room exposes
    /// below [`NIGHT_VISION_EV100`] (moonless, crescent, and full-moon nights)
    /// and switches back off when relit to daytime.
    #[test]
    fn night_vision_turns_on_for_dark_nights_and_off_by_day() {
        let (mut scene, sky_node) = sun_room();
        let noon = at(0, 1, 12.0, 2);
        apply(&mut scene, sky_node, &noon);
        assert!(!scene.post.vision, "daytime noon should not enable vision");

        for (label, sky) in [
            ("newmoon", at(0, 5, 2.0, 2)),
            ("crescent", at(0, 6, 18.0, 3)),
            ("fullmoon", at(0, 4, 22.0, 2)),
        ] {
            apply(&mut scene, sky_node, &sky);
            assert!(
                scene.post.vision,
                "{label} (ev100={}) should enable night vision",
                sky.ev100
            );
        }

        // Relighting back to daytime turns night vision off again.
        apply(&mut scene, sky_node, &noon);
        assert!(!scene.post.vision, "relighting to noon should clear vision");
    }

    /// An even sky of luminance L puts πL lux on the ground, so a glow of
    /// π lux is 1 nit, and no glow is black.
    #[test]
    fn glow_nits_divides_by_pi() {
        assert!((glow_nits(core::f64::consts::PI) - 1.0).abs() < 1e-15);
        assert_eq!(glow_nits(0.0), 0.0);
    }

    /// Applying daytime `SunSky` to `sun_room` installs a rectangular window
    /// area light aimed inward along `-X` and attaches the indoor sky IBL.
    #[test]
    fn sun_room_apply_adds_window_rect_light_and_sky_ibl() {
        let (mut scene, sky_node) = sun_room();
        let noon = at(0, 1, 12.0, 2);
        apply(&mut scene, sky_node, &noon);
        let rect_count = scene
            .lights
            .iter()
            .filter(|l| {
                matches!(
                    l,
                    LightSource::Area {
                        shape: simbiguity_render::LightShape::Rect { .. },
                        ..
                    }
                )
            })
            .count();
        assert_eq!(rect_count, 1, "window installs exactly one rect light");
        assert!(scene.sky_ibl.is_some());
        // Re-applying replaces the previous window rect light rather than stacking.
        apply(&mut scene, sky_node, &noon);
        let rect_count_after = scene
            .lights
            .iter()
            .filter(|l| matches!(l, LightSource::Area { .. }))
            .count();
        assert_eq!(rect_count_after, 1);
    }
}
