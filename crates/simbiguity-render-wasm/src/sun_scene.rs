//! The sun demo's room: the shadows demo's window room, lit by the real sun
//! for a chosen place, date and time, through a window facing a chosen
//! compass direction.
//!
//! `simbiguity-sky` works out where the sun is, how bright and what colour
//! its beam is, and what colour the sky is. This module turns those plain
//! numbers into the renderer's [`Daylight`], recolours the sky seen through
//! the window, and meters the camera. The renderer never learns where the
//! numbers came from.

use simbiguity_math::float::ln;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{Daylight, Material, Mesh, NodeId, Post, Scene, Shadow};
use simbiguity_sky::atmosphere::{luminance, twilight_fade};
use simbiguity_sky::sun::{solar_position_jd, GEOMETRIC_HORIZON};
use simbiguity_sky::{day_times, sunlight, DayTimes, Place, PreethamSky, SkyError, SolarPosition};
use simbiguity_sky::{Sunlight, UtcDateTime};

use crate::camera_scene::{OAK, PLASTER};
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
/// solstice, the September equinox and the December solstice of [`YEAR`].
pub const DATES: [(u32, u32); 4] = [(3, 20), (6, 21), (9, 22), (12, 21)];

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
}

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

/// Works out the sun and sky for `settings`.
pub fn sun_sky(settings: SunSettings) -> Result<SunSky, SkyError> {
    let s = settings.clamped();
    let (_, lat, lon) = PLACES[s.place];
    let (month, day) = DATES[s.date];
    let turbidity = TURBIDITIES[s.turbidity];
    let facing = FACINGS[s.facing];
    let place = Place::new(lat, lon)?;
    let offset = place.mean_time_offset_hours();
    let midnight = UtcDateTime::new(YEAR, month, day, 0.0)?.julian_day()?;
    let position = solar_position_jd(midnight + (s.hour - offset) / 24.0, &place);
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
    let toward = room_toward(&position, facing);
    // The beam only gets in through the window: a sun behind the house, or
    // below the horizon, lights nothing directly.
    let through_window = if toward.x > 0.0 { beam.lux } else { 0.0 };
    let (sin_el, _) = simbiguity_math::float::sin_cos(position.elevation.max(0.0).to_radians());
    let ambient = DAYLIGHT_FACTOR * (sky_lux + beam.lux * sin_el);
    // Auto-exposure: meter the light the room's surfaces get. 2.5 lux per
    // stop at EV 0 puts the shadows demo's sunny room (ambient 1500 lux
    // plus a sunlit patch) at its EV 12. Like an eye, the camera only
    // partly adapts (three quarters of the way from a sunny day's EV 12),
    // so evenings still look like evenings.
    let metered = ambient + 0.15 * through_window * toward.x.max(0.0);
    let ev_meter = ln((metered / 2.5).max(1.0)) / core::f64::consts::LN_2;
    let ev100 = (0.75 * ev_meter + 0.25 * SUNNY_EV100).clamp(1.0, 15.0);
    Ok(SunSky {
        position,
        day: days,
        sunlight: beam,
        sky_lux,
        window_color,
        window_nits: window_lum * fade,
        daylight: Daylight {
            sun_toward: toward,
            sun_lux: through_window,
            sun_color: [
                beam.color[0] as f32,
                beam.color[1] as f32,
                beam.color[2] as f32,
            ],
            ambient_lux: ambient,
        },
        ev100,
        offset,
    })
}

/// The window room, closed on all four sides, with no light yet. Returns
/// it and the node of the sky slab outside the window.
pub fn sun_room() -> (Scene, Option<NodeId>) {
    let mut s = Scene::new();
    s.post = Post::filmic();
    s.clear = [0.0, 0.0, 0.0, 1.0];
    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let plaster = Material::pbr(PLASTER, 0.9, 0.0);
    let oak = Material::pbr(OAK, 0.55, 0.0);
    window_room(&mut s, slab, plaster, oak);
    // The fourth wall, behind the camera, so only the window lets sun in.
    s.add_node(
        slab,
        Mat4::translation(Vec3::new(0.0, 1.3, 2.0)) * Mat4::scale(Vec3::new(4.0, 2.6, 0.1)),
        plaster,
    );
    let sky = s
        .nodes
        .iter()
        .position(|n| n.material.emissive > 0.0)
        .map(NodeId);
    (s, sky)
}

/// Lights `scene` (from [`sun_room`]) with `sky`: the sun, the sky's
/// ambient light, the sky through the window and the exposure.
pub fn apply(scene: &mut Scene, sky_node: Option<NodeId>, sky: &SunSky) {
    let sun = scene.set_daylight(&sky.daylight);
    scene.shadows.clear();
    scene.shadows.push(Shadow {
        light: sun,
        size: simbiguity_render::shadow::SUN_ANGULAR_RADIUS,
    });
    scene.ev100 = sky.ev100;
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
                date: 3,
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

    /// At midnight in London the sun is down: no beam, a sky past
    /// astronomical twilight gives no light, and the camera opens up to its
    /// darkest exposure while a sunny noon stops it down.
    #[test]
    fn night_is_dark_and_the_camera_adapts() {
        let night = at(0, 3, 0.0, 2);
        assert!(night.position.elevation < -18.0);
        assert_eq!(night.sunlight.lux, 0.0);
        assert_eq!(night.sky_lux, 0.0);
        assert_eq!(night.window_nits, 0.0);
        let noon = at(0, 1, 12.0, 2);
        assert!(
            noon.ev100 > night.ev100 + 5.0,
            "{} {}",
            noon.ev100,
            night.ev100
        );
        assert!((1.0..=15.0).contains(&night.ev100));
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
    /// one glowing sky slab outside the window (the only emissive node),
    /// and a fourth wall behind the camera so the window is the only way in.
    #[test]
    fn the_unlit_room_has_a_sky_slab_and_no_lights() {
        let (scene, node) = sun_room();
        assert!(scene.lights.is_empty());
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
}
