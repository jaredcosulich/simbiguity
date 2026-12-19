//! The weather demo's room: the sun demo's window room, with weather
//! outside it.
//!
//! Three engines meet here, and none of them knows about the others. This
//! module is the code that passes the numbers between them:
//!
//! - `simbiguity-sky` says where the sun is and how bright a clear sky is;
//! - `simbiguity-weather` says how cloudy, wet, windy and warm it is, and
//!   is told how high the sun is so the air warms as it climbs;
//! - `simbiguity-physics` hangs a curtain in the window and blows it about
//!   with the weather's wind and gusts;
//! - `simbiguity-render` draws the room, dimmed under cloud, with the
//!   outdoor stone darkened by rain and drops running down the glass.
//!
//! It also keeps a very small model of the room's own temperature (see
//! [`RoomModel`]), so the room warms in the afternoon sun and the heating
//! comes on in a cold evening.

use std::string::String;
use std::vec::Vec;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::float::{ln, sin_cos};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_physics::{Cloth, ClothMaterial, Collider};
use simbiguity_render::rain::{Pane, RainOnGlass};
use simbiguity_render::{catalog_material, Finish, Mesh, MeshId, NodeId, Scene};
use simbiguity_sky::sun::solar_position_jd;
use simbiguity_sky::{sunlight, Place, UtcDateTime};
use simbiguity_weather::{
    cloud_transmission, median_drop_diameter, raindrop_fall_speed, split_daylight, Climate, Gusts,
    Keyframe, Weather, WeatherInput, WeatherSim,
};

pub use crate::room_heat::RoomModel;

use crate::sun_scene::{
    apply, sun_room, sun_sky, SunSettings, SunSky, DATES, DAYLIGHT_FACTOR, FACINGS, PLACES,
    SUNNY_EV100, TURBIDITIES, YEAR,
};

/// The skies the page offers: weather wandering from a seed, or one of
/// three scripts.
pub const SKIES: [&str; 4] = ["seeded", "clear", "overcast", "storm"];

/// The seed the page starts with. Chosen because its day (London, 21
/// June) shows the whole range: a bright morning, cloud building through
/// the afternoon, and rain in the evening.
pub const DEFAULT_SEED: u32 = 216;

/// How often the day is sampled when working out the weather at an hour,
/// seconds. Five minutes is far shorter than anything the weather does.
pub const DAY_STEP_S: f64 = 300.0;

/// The curtain's time step, seconds (60 Hz).
pub const CLOTH_DT: f64 = 1.0 / 60.0;

/// What the page picks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeatherSettings {
    /// Index into the sun demo's places.
    pub place: usize,
    /// Index into the sun demo's dates.
    pub date: usize,
    /// Local mean time, hours after midnight, `0..24`.
    pub hour: f64,
    /// Index into the sun demo's window facings.
    pub facing: usize,
    /// Index into [`SKIES`].
    pub sky: usize,
    /// The seed for the `seeded` sky.
    pub seed: u32,
}

impl Default for WeatherSettings {
    fn default() -> WeatherSettings {
        WeatherSettings {
            place: 0,
            date: 1,
            hour: 9.0,
            facing: 3,
            sky: 0,
            seed: DEFAULT_SEED,
        }
    }
}

impl WeatherSettings {
    /// Every index clamped into its table and the hour into `0..24`.
    pub fn clamped(self) -> WeatherSettings {
        WeatherSettings {
            place: self.place.min(PLACES.len() - 1),
            date: self.date.min(DATES.len() - 1),
            hour: if self.hour.is_finite() {
                self.hour.clamp(0.0, 23.999)
            } else {
                12.0
            },
            facing: self.facing.min(FACINGS.len() - 1),
            sky: self.sky.min(SKIES.len() - 1),
            seed: self.seed,
        }
    }

    fn sun(&self, hour: f64) -> SunSettings {
        SunSettings {
            place: self.place,
            date: self.date,
            hour,
            turbidity: 1,
            facing: self.facing,
        }
    }
}

fn key(hour: f64, cloud: f64, rain: f64, wind: f64, from: f64) -> Keyframe {
    Keyframe {
        hour,
        cloud_cover: cloud,
        rain_mm_per_h: rain,
        wind_speed: wind,
        wind_from_degrees: from,
    }
}

/// The weather for `settings`' sky, starting at midnight.
pub fn weather_sim(settings: WeatherSettings) -> Result<WeatherSim, String> {
    let c = Climate::TEMPERATE_SPRING;
    let seed = u64::from(settings.seed);
    let script = match settings.sky {
        1 => std::vec![key(0.0, 0.05, 0.0, 2.5, 240.0)],
        2 => std::vec![key(0.0, 1.0, 0.0, 4.0, 240.0)],
        3 => std::vec![
            key(0.0, 0.15, 0.0, 2.0, 230.0),
            key(14.0, 0.3, 0.0, 3.0, 240.0),
            key(19.0, 0.7, 0.0, 7.0, 250.0),
            key(21.0, 1.0, 12.0, 14.0, 270.0),
            key(24.0, 1.0, 5.0, 9.0, 280.0),
        ],
        _ => {
            return WeatherSim::new(seed, c, 0.0)
                .map_err(|_| String::from("invalid weather settings"))
        }
    };
    WeatherSim::scripted(seed, c, 0.0, script).map_err(|_| String::from("invalid weather settings"))
}

/// The weather and room at the page's hour, and the light to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct Outdoors {
    /// The weather.
    pub weather: Weather,
    /// The room.
    pub room: RoomModel,
    /// The sun and sky, with the cloud already applied.
    pub sky: SunSky,
    /// Daylight on level ground outdoors, under the cloud, lux.
    pub outdoor_lux: f64,
    /// The same with a clear sky, lux.
    pub clear_lux: f64,
}

/// Works out the weather and the room for `settings` by running the day
/// from midnight to the chosen hour, five minutes at a time. The sun's
/// height from the sky model drives the weather's temperature, and the
/// weather's cloud dims the sun on the room.
pub fn outdoors(settings: WeatherSettings) -> Result<Outdoors, String> {
    let s = settings.clamped();
    let err = |_: simbiguity_sky::SkyError| String::from("invalid sky settings");
    let (_, lat, lon) = PLACES[s.place];
    let (month, day) = DATES[s.date];
    let facing = FACINGS[s.facing];
    let place = Place::new(lat, lon).map_err(err)?;
    let offset = place.mean_time_offset_hours();
    let midnight = UtcDateTime::new(YEAR, month, day, 0.0)
        .and_then(|d| d.julian_day())
        .map_err(err)?;
    let mut sim = weather_sim(s)?;
    let mut room = RoomModel::new();
    let mut t = 0.0;
    loop {
        let pos = solar_position_jd(midnight + (t - offset) / 24.0, &place);
        let (sin_el, _) = sin_cos(pos.elevation.to_radians());
        sim.apply(WeatherInput::SunHeight(Some(sin_el)));
        let w = *sim.state();
        let beam = sunlight(pos.elevation, TURBIDITIES[1]).map_err(err)?;
        let toward = crate::sun_scene::room_toward(&pos, facing);
        let clear_h = beam.lux * sin_el.max(0.0);
        let (_, diffuse) = split_daylight(clear_h, 0.15 * clear_h, w.cloud_cover);
        let on_glass = beam.lux * (1.0 - w.cloud_cover) * toward.x.max(0.0) + 0.5 * diffuse;
        let left = (s.hour - t) * 3600.0;
        if left <= 1e-9 {
            break;
        }
        let dt = left.min(DAY_STEP_S);
        room.step(dt, w.temperature_c, on_glass);
        sim.step(Seconds(dt));
        t = sim.hours_since_start_of_day_zero();
    }
    let weather = *sim.state();
    let mut sky = sun_sky(s.sun(s.hour)).map_err(err)?;
    let (outdoor_lux, clear_lux) = cloud_over(&mut sky, weather.cloud_cover);
    Ok(Outdoors {
        weather,
        room,
        sky,
        outdoor_lux,
        clear_lux,
    })
}

/// Dims and greys `sky` under cloud cover `n`, returning the daylight on
/// level ground outdoors with and without the cloud, lux.
///
/// The direct beam only gets through gaps, so it scales with `1 − n`; the
/// total follows Kasten–Czeplak ([`split_daylight`]); the sky seen through
/// the window fades toward the grey of an overcast sky, whose brightness
/// near the horizon is about `0.58 · E / π` (the CIE overcast sky, three
/// times brighter at the zenith than the horizon). The camera's exposure
/// is metered again for the dimmer room.
pub fn cloud_over(sky: &mut SunSky, n: f64) -> (f64, f64) {
    let (sin_el, _) = sin_cos(sky.position.elevation.max(0.0).to_radians());
    let direct_h = sky.sunlight.lux * sin_el;
    let clear = direct_h + sky.sky_lux;
    let (d, f) = split_daylight(direct_h, sky.sky_lux, n);
    let total = d + f;
    let d_light = &mut sky.daylight;
    d_light.sun_lux *= 1.0 - n.clamp(0.0, 1.0);
    d_light.ambient_lux = DAYLIGHT_FACTOR * total;
    let grey = [0.93f32, 0.96, 1.0];
    let k = n.clamp(0.0, 1.0) as f32;
    for (c, g) in sky.window_color.iter_mut().zip(grey) {
        *c += (g - *c) * k;
    }
    let overcast_nits = 0.58 * total / core::f64::consts::PI;
    sky.window_nits += (overcast_nits - sky.window_nits) * n.clamp(0.0, 1.0);
    // The same meter as the sun demo, so a clear sky looks the same in
    // both. The eye only partly adapts to cloud: the exposure moves a
    // quarter of the way from the clear sky's toward the cloudy meter
    // reading, so an overcast afternoon still looks dimmer than a sunny one.
    let metered = d_light.ambient_lux + 0.15 * d_light.sun_lux * d_light.sun_toward.x.max(0.0);
    let ev_meter = ln((metered / 2.5).max(1.0)) / core::f64::consts::LN_2;
    let cloudy_ev = (0.75 * ev_meter + 0.25 * SUNNY_EV100).clamp(1.0, 15.0);
    sky.ev100 += 0.25 * (cloudy_ev - sky.ev100);
    (total, clear)
}

/// The curtain: a 0.8 m × 1.5 m, 0.9 kg sheet of linen hung from a rail on
/// the inside of the window, pinned along its top. A plane just inside the
/// wall stops it blowing out through the glass.
pub fn curtain() -> Result<Cloth, String> {
    let (cols, rows) = (16, 24);
    let err = |_: simbiguity_physics::PhysicsError| String::from("cannot build cloth curtain");
    let mut c = Cloth::grid(
        Vec3::new(1.84, 2.2, -1.0),
        Vec3::new(0.0, 0.0, 0.8),
        Vec3::new(0.0, -1.5, 0.0),
        cols,
        rows,
        0.9,
        ClothMaterial::default(),
    )
    .map_err(err)?;
    for i in 0..=cols {
        let p = c.index(i, 0);
        c.pin(p).map_err(err)?;
    }
    c.drag_coefficient = 1.28;
    c.damping = 0.3;
    c.colliders.push(Collider::Plane {
        normal: Vec3::new(-1.0, 0.0, 0.0),
        offset: -1.93,
    });
    c.colliders.push(Collider::Plane {
        normal: Vec3::Y,
        offset: 0.0,
    });
    Ok(c)
}

/// The wind in the room, m/s, for an outdoor wind `wind` (east, north)
/// through a window facing compass bearing `facing`.
///
/// Only wind blowing *at* the window comes in, slowed to 35% by the
/// opening (the room is closed, so little air can flow through it); wind
/// from behind the house pulls the curtain out a little.
pub fn room_wind(wind: simbiguity_math::Vec2, facing: f64) -> Vec3 {
    let (s, c) = sin_cos(facing.to_radians());
    // Out through the window is (sin f, cos f) in (east, north); the
    // room's +z, to the right looking out, is (cos f, −sin f).
    let out = wind.x * s + wind.y * c;
    let right = wind.x * c - wind.y * s;
    let x = if out < 0.0 { 0.35 * out } else { 0.1 * out };
    Vec3::new(x, 0.0, 0.2 * right)
}

/// Fabric, sill, stone and outdoor meadow colours.
const COTTON_TINT: [f32; 3] = [0.25, 0.45, 0.52];
const MEADOW_TINT: [f32; 3] = [0.20, 0.34, 0.14];
// Drops on a bright window read as darker lines: each one bends the sky
// behind it and shows a dimmer, distorted patch of the ground instead.

/// The room and what it adds to the sun demo's: the curtain, the
/// outdoor stone that rain darkens, the rain on the glass, and an outdoor
/// meadow/ridge backdrop shown when stepping outside to watch the clouds.
#[derive(Debug, Clone)]
pub struct WeatherRoom {
    /// The scene.
    pub scene: Scene,
    /// The sky slab outside the window.
    pub sky_node: Option<NodeId>,
    /// Outdoor terrain nodes (meadow and distant ridges) toggled on for open
    /// sky and cloud-flight views so indoor shadow maps stay room-sized.
    pub landscape_nodes: Vec<NodeId>,
    /// The curtain cloth.
    pub cloth: Cloth,
    /// The curtain's mesh (both sides).
    pub cloth_mesh: MeshId,
    /// The drops on the glass.
    pub rain: RainOnGlass,
    /// Their mesh.
    pub rain_mesh: MeshId,
    vertex_buf: Vec<f32>,
}

fn meadow_grid(cx: f64, y: f64, cz: f64, span: f64, cells: u32) -> Mesh {
    let verts_per_side = cells + 1;
    let step = span / f64::from(cells);
    let half = 0.5 * span;
    let mut mesh = Mesh::default();
    for iz in 0..verts_per_side {
        let z = (cz - half + f64::from(iz) * step) as f32;
        for ix in 0..verts_per_side {
            let x = (cx - half + f64::from(ix) * step) as f32;
            mesh.vertices
                .extend_from_slice(&[x, y as f32, z, 0.0, 1.0, 0.0]);
        }
    }
    for iz in 0..cells {
        for ix in 0..cells {
            let i00 = iz * verts_per_side + ix;
            let i10 = i00 + 1;
            let i01 = i00 + verts_per_side;
            let i11 = i01 + 1;
            mesh.indices
                .extend_from_slice(&[i00, i01, i11, i00, i11, i10]);
        }
    }
    mesh
}

impl WeatherRoom {
    /// The window room with a curtain, an outdoor sill, paving and a
    /// garden wall, and room for drops on the glass.
    pub fn new(seed: u32) -> Result<WeatherRoom, String> {
        let (mut scene, sky_node) = sun_room();
        let slab = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let stone = catalog_material("sandstone", Finish::Raw, 0.0, 1).with_roughness(0.85);
        // The sill outside the window, the paving below it and a low
        // garden wall, all out in the rain.
        const OUTDOOR: &[([f32; 3], [f32; 3])] = &[
            ([2.2, 0.77, 0.0], [0.3, 0.06, 1.6]),
            ([2.75, -0.03, 0.0], [1.4, 0.06, 4.0]),
            ([3.2, 0.45, 0.0], [0.25, 0.9, 4.0]),
        ];
        for &(c, sz) in OUTDOOR {
            let id = crate::surface_weather_scenes::add_block(
                &mut scene,
                slab,
                Vec3::new(f64::from(c[0]), f64::from(c[1]), f64::from(c[2])),
                Vec3::new(f64::from(sz[0]), f64::from(sz[1]), f64::from(sz[2])),
                stone,
            );
            scene.mark_outdoor(id);
        }

        let cloth = curtain()?;
        let n = cloth.positions.len() as u32;
        let mut mesh = Mesh::default();
        for t in &cloth.triangles {
            mesh.indices.extend_from_slice(t);
        }
        for t in &cloth.triangles {
            mesh.indices
                .extend_from_slice(&[t[0] + n, t[2] + n, t[1] + n]);
        }
        let cloth_mesh = scene.add_mesh(mesh);
        scene.dynamic_meshes.push(cloth_mesh);
        scene.add_node(
            cloth_mesh,
            Mat4::IDENTITY,
            catalog_material("cotton", Finish::Raw, 0.0, 2)
                .with_tint(COTTON_TINT)
                .with_roughness(0.95),
        );

        let rain = RainOnGlass::new(
            Pane {
                origin: Vec3::new(2.0, 0.8, -0.7),
                right: Vec3::Z,
                up: Vec3::Y,
                width: 1.4,
                height: 1.2,
                lift: 0.035,
            },
            120,
            seed,
        );
        let rain_mesh = scene.add_mesh(rain.mesh());
        scene.dynamic_meshes.push(rain_mesh);
        scene.add_node(
            rain_mesh,
            Mat4::IDENTITY,
            catalog_material("water", Finish::Raw, 0.0, 3)
                .with_transmission(0.0)
                .with_tint([0.3, 0.34, 0.38])
                .with_roughness(0.05)
                .with_alpha(0.7),
        );

        // Broad outdoor meadow shown in sky/cloud views so volumetric cloud
        // shadows sweep visibly across the land. Subdivided into a 32×32 grid
        // so individual triangles stay well inside GPU/software guard bands
        // instead of overflowing fixed-point interpolation across a single
        // 28 km slab. Hidden in room view to keep the room's shadow map tight.
        let meadow = catalog_material("linen", Finish::Raw, 0.0, 4)
            .with_tint(MEADOW_TINT)
            .with_roughness(0.96);
        let meadow_mesh = scene.add_mesh(meadow_grid(1500.0, -0.1, 0.0, 28_000.0, 32));
        let meadow_node = scene.add_node(meadow_mesh, Mat4::IDENTITY, meadow);
        scene.node_mut(meadow_node).visible = false;
        let landscape_nodes = std::vec![meadow_node];

        let mut room = WeatherRoom {
            scene,
            sky_node,
            landscape_nodes,
            cloth,
            cloth_mesh,
            rain,
            rain_mesh,
            vertex_buf: Vec::new(),
        };
        room.write_cloth();
        Ok(room)
    }

    /// Lights and wets the room for `out`.
    pub fn show(&mut self, out: &Outdoors) {
        apply(&mut self.scene, self.sky_node, &out.sky);
        self.scene.set_rain(out.weather.rain_mm_per_h);
    }

    /// Moves the curtain and the drops on by `dt` seconds of real time,
    /// `wind` blowing in the room and the rain at `rain_mm_per_h`. `time_s`
    /// is the total real time, which places the drops.
    pub fn tick(&mut self, dt: f64, wind: Vec3, rain_mm_per_h: f64, time_s: f64) {
        self.cloth.wind = wind;
        if dt > 0.0 {
            // A failed step (it cannot, for a positive dt) leaves the
            // curtain where it was.
            let _ = self.cloth.step(dt, Vec3::new(0.0, -9.81, 0.0));
        }
        self.write_cloth();
        let drift = (wind.z / 10.0).clamp(-1.0, 1.0);
        if let Some(m) = self.scene.meshes.get_mut(self.rain_mesh.0 as usize) {
            self.rain.update(m, rain_mm_per_h, time_s, drift);
        }
    }

    fn write_cloth(&mut self) {
        self.cloth.write_vertices(&mut self.vertex_buf);
        if let Some(m) = self.scene.meshes.get_mut(self.cloth_mesh.0 as usize) {
            m.vertices.clear();
            m.vertices.extend_from_slice(&self.vertex_buf);
            for v in self.vertex_buf.chunks_exact(6) {
                m.vertices
                    .extend_from_slice(&[v[0], v[1], v[2], -v[3], -v[4], -v[5]]);
            }
        }
    }
}

/// Real-time gusts for the curtain, from the page's seed.
pub fn gusts(seed: u32) -> Gusts {
    Gusts::new(u64::from(seed))
}

/// How gusty the wind is in rain at `rain_mm_per_h` (as the weather
/// engine reckons it): 0.3 in dry air, up to 0.6 in a downpour.
pub fn gustiness(rain_mm_per_h: f64) -> f64 {
    let max = Climate::TEMPERATE_SPRING.max_rain_mm_per_h;
    0.3 + 0.3 * (rain_mm_per_h / max).clamp(0.0, 1.0)
}

/// The numbers the page shows about the rain: the median drop size (mm)
/// and how fast such a drop falls (m/s).
pub fn drops(rain_mm_per_h: f64) -> (f64, f64) {
    let d = median_drop_diameter(rain_mm_per_h);
    if d > 0.0 {
        (d, raindrop_fall_speed(d))
    } else {
        (0.0, 0.0)
    }
}

/// The fraction of clear-sky daylight getting through the cloud.
pub fn daylight_through(cloud: f64) -> f64 {
    cloud_transmission(cloud)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::room_heat::THERMOSTAT_C;
    use simbiguity_math::Vec2;

    fn at(sky: usize, hour: f64) -> Outdoors {
        outdoors(WeatherSettings {
            sky,
            hour,
            ..WeatherSettings::default()
        })
        .unwrap()
    }

    /// The same moment under a clear and an overcast sky: the overcast
    /// room gets no direct sun, about a quarter of the daylight, and a
    /// darker exposure; the clear one is untouched by cloud.
    #[test]
    fn overcast_dims_the_same_moment() {
        let (clear, grey) = (at(1, 15.0), at(2, 15.0));
        assert_eq!(grey.sky.daylight.sun_lux, 0.0);
        assert!((grey.outdoor_lux / grey.clear_lux - 0.25).abs() < 1e-9);
        assert!(clear.outdoor_lux > 3.0 * grey.outdoor_lux);
        assert!(grey.sky.ev100 < clear.sky.ev100);
    }

    /// The scripted storm: dry at 6 pm, pouring at 9 pm, with the outdoor
    /// air cooler than in the afternoon.
    #[test]
    fn the_storm_arrives_in_the_evening() {
        assert_eq!(at(3, 18.0).weather.rain_mm_per_h, 0.0);
        let storm = at(3, 21.0).weather;
        assert!((storm.rain_mm_per_h - 12.0).abs() < 1e-9);
        assert!(storm.temperature_c < at(3, 15.0).weather.temperature_c);
    }

    /// The thermostat: on a cold night the heater runs to hold 18 °C; in a
    /// clear afternoon sun through a west window the room climbs above it
    /// with the heater off.
    #[test]
    fn the_room_warms_in_the_sun_and_is_heated_at_night() {
        let night = at(1, 4.0).room;
        assert!(night.heating_w > 0.0);
        assert!((night.temperature_c - THERMOSTAT_C).abs() < 0.5);
        let mut w = WeatherSettings {
            sky: 1,
            hour: 18.5,
            ..WeatherSettings::default()
        };
        w.facing = 3;
        let evening = outdoors(w).unwrap().room;
        assert!(evening.temperature_c > THERMOSTAT_C + 0.5, "{evening:?}");
        assert_eq!(evening.heating_w, 0.0);
    }

    /// A westerly (air moving east) blows in through a west window and
    /// pushes the curtain into the room (−x); the same wind barely touches
    /// an east window's curtain, which is on the sheltered side.
    #[test]
    fn wind_comes_in_only_through_a_windward_window() {
        let westerly = Vec2::new(10.0, 0.0);
        let west = room_wind(westerly, 270.0);
        assert!((west.x + 3.5).abs() < 1e-9);
        let east = room_wind(westerly, 90.0);
        assert!(east.x > 0.0 && east.x < 1.1);
    }

    /// The curtain hangs, then billows into the room in a strong wind,
    /// and never passes through the wall.
    #[test]
    fn the_curtain_billows_in_the_wind() {
        let mut room = WeatherRoom::new(1).unwrap();
        for i in 0..120 {
            room.tick(
                CLOTH_DT,
                Vec3::new(-6.0, 0.0, 0.0),
                0.0,
                f64::from(i) * CLOTH_DT,
            );
        }
        let xs: Vec<f64> = room.cloth.positions.iter().map(|p| p.x).collect();
        let min = xs.iter().cloned().fold(f64::MAX, f64::min);
        let max = xs.iter().cloned().fold(f64::MIN, f64::max);
        assert!(min < 1.6, "curtain only reached x = {min}");
        assert!(max <= 1.93 + 1e-6);
    }

    /// Rain wets the outdoor stone and leaves the room alone; drops show on
    /// the glass only while it rains.
    #[test]
    fn rain_wets_the_stone_and_streaks_the_glass() {
        let mut room = WeatherRoom::new(1).unwrap();
        let dry = room.scene.outdoor[0].1;
        let storm = at(3, 21.0);
        room.show(&storm);
        let (id, _) = room.scene.outdoor[0];
        assert!(room.scene.node(id).material.color[0] < dry.color[0]);
        assert!(room.rain.active_drops(storm.weather.rain_mm_per_h) > 10);
        assert_eq!(room.rain.active_drops(0.0), 0);
    }

    /// Each sky the page offers is its own weather: the clear script starts
    /// at 5% cloud, the overcast one at full cover, and the seeded sky
    /// replays exactly from its seed.
    #[test]
    fn each_sky_runs_its_own_weather() {
        let sky = |sky: usize| WeatherSettings {
            sky,
            ..WeatherSettings::default()
        };
        let clear = weather_sim(sky(1)).unwrap();
        assert!((clear.state().cloud_cover - 0.05).abs() < 1e-9);
        let overcast = weather_sim(sky(2)).unwrap();
        assert!((overcast.state().cloud_cover - 1.0).abs() < 1e-9);
        assert_eq!(weather_sim(sky(0)).unwrap(), weather_sim(sky(0)).unwrap());
    }

    /// No cloud leaves the light alone: what arrives is exactly the clear
    /// sky's sun plus skylight, and the direct beam is untouched.
    #[test]
    fn a_clear_sky_is_not_dimmed() {
        let mut sky = sun_sky(WeatherSettings::default().sun(15.0)).unwrap();
        let sun_before = sky.daylight.sun_lux;
        let (total, clear) = cloud_over(&mut sky, 0.0);
        assert!((total - clear).abs() < 1e-9 * clear);
        assert_eq!(sky.daylight.sun_lux, sun_before);
    }

    /// A full overcast passes a quarter of the clear-sky light
    /// (Kasten–Czeplak: 1 − 0.75 = 0.25), has no direct beam at all, and
    /// turns the sky in the window to the overcast grey.
    #[test]
    fn overcast_leaves_a_quarter_and_no_sun() {
        let mut sky = sun_sky(WeatherSettings::default().sun(15.0)).unwrap();
        let (total, clear) = cloud_over(&mut sky, 1.0);
        assert!((total / clear - 0.25).abs() < 1e-6);
        assert_eq!(sky.daylight.sun_lux, 0.0);
        assert_eq!(sky.window_color, [0.93, 0.96, 1.0]);
    }

    /// The readout's share of daylight is Kasten–Czeplak's: all of it
    /// under a clear sky, 92.9% under half cover, a quarter under overcast.
    #[test]
    fn daylight_through_cloud_follows_kasten_czeplak() {
        assert_eq!(daylight_through(0.0), 1.0);
        assert!((daylight_through(0.5) - 0.928_95).abs() < 1e-4);
        assert!((daylight_through(1.0) - 0.25).abs() < 1e-9);
    }
}
