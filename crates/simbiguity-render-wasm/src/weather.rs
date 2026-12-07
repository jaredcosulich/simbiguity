//! The weather demo's browser bridge: the window room with a day of
//! weather outside ([`crate::weather_scene`]).
//!
//! Exports (`render_weather_*`) follow the same rules as the other views: plain
//! numbers in, status codes out, bulk data through linear memory.
//! `render_weather_set` moves the clock or changes the sky (the day is re-run from
//! midnight, so the same settings always give the same weather), and
//! `render_weather_tick` moves the curtain and the drops on the glass in real time.

use std::cell::RefCell;
use std::vec::Vec;

use simbiguity_math::Vec3;
use simbiguity_render::{encode_frame, CommandBuffer, FrameBuf, Mesh, OrbitCamera};
use simbiguity_weather::Gusts;

use crate::status::{fail, ERR_HANDLE, ERR_INDEX, OK};
use crate::sun_scene::FACINGS;
use crate::weather_scene::{
    daylight_through, drops, gustiness, gusts, outdoors, room_wind, Outdoors, WeatherRoom,
    WeatherSettings, CLOTH_DT,
};

/// Values `render_weather_readouts` reports, in order (see [`WeatherView::readouts`]).
pub const WX_READOUT_COUNT: usize = 17;

/// Most curtain steps one tick may take, so a page that was in the
/// background does not stall catching up.
const MAX_STEPS_PER_TICK: u32 = 6;

/// One weather-demo room and its frame buffers.
#[derive(Debug, Clone)]
pub struct WeatherView {
    /// The room, curtain and rain.
    pub room: WeatherRoom,
    /// Where the camera stands.
    pub camera: OrbitCamera,
    /// What the page picked.
    pub settings: WeatherSettings,
    /// The weather and room for those settings.
    pub outdoors: Outdoors,
    gusts: Gusts,
    time_s: f64,
    pending: f64,
    buf: FrameBuf,
    out: CommandBuffer,
}

impl WeatherView {
    /// The room for `settings`; an error message if an engine refuses them.
    pub fn new(settings: WeatherSettings) -> Result<WeatherView, std::string::String> {
        let settings = settings.clamped();
        let mut room = WeatherRoom::new(settings.seed)?;
        let out = outdoors(settings)?;
        room.show(&out);
        let mut v = WeatherView {
            room,
            camera: OrbitCamera {
                // From the back corner of the room, looking at the window:
                // the curtain on the left of it, the glass, and the
                // garden wall outside.
                target: Vec3::new(1.7, 1.3, -0.1),
                yaw: -68f64.to_radians(),
                pitch: 6f64.to_radians(),
                distance: 2.3,
                fov_y: 62f64.to_radians(),
                min_distance: 0.8,
                max_distance: 3.0,
                ..OrbitCamera::default()
            },
            settings,
            outdoors: out,
            gusts: gusts(settings.seed),
            time_s: 0.0,
            pending: 0.0,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
        };
        // Let the curtain settle into the wind before the first frame.
        v.tick(1.5);
        Ok(v)
    }

    /// Re-runs the day for `settings`, keeping the camera, curtain and
    /// meshes.
    pub fn set(&mut self, settings: WeatherSettings) -> Result<(), std::string::String> {
        let settings = settings.clamped();
        let out = outdoors(settings)?;
        self.room.show(&out);
        if settings.seed != self.settings.seed {
            self.gusts = gusts(settings.seed);
        }
        self.settings = settings;
        self.outdoors = out;
        Ok(())
    }

    /// The wind in the room right now, gusts included, m/s.
    pub fn room_wind_now(&self) -> Vec3 {
        let w = &self.outdoors.weather;
        let k = self.gusts.factor(gustiness(w.rain_mm_per_h));
        let facing = FACINGS[self.settings.facing.min(FACINGS.len() - 1)];
        room_wind(w.wind, facing) * k
    }

    /// Moves the curtain, gusts and drops on by `dt` seconds of real time,
    /// in fixed 1/60 s steps (at most six per call).
    pub fn tick(&mut self, dt: f64) {
        if dt.is_nan() || dt <= 0.0 {
            return;
        }
        self.pending = (self.pending + dt).min(f64::from(MAX_STEPS_PER_TICK) * CLOTH_DT);
        let rain = self.outdoors.weather.rain_mm_per_h;
        while self.pending >= CLOTH_DT {
            self.pending -= CLOTH_DT;
            self.time_s += CLOTH_DT;
            self.gusts.advance(CLOTH_DT);
            let wind = self.room_wind_now();
            self.room.tick(CLOTH_DT, wind, rain, self.time_s);
        }
    }

    /// Encodes one frame; returns its words.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        encode_frame(
            &self.room.scene,
            &self.camera,
            width,
            height,
            &mut self.buf,
            &mut self.out,
        );
        self.out.words()
    }

    /// The numbers the page shows: `[cloud cover 0..1, rain mm/h, mean
    /// wind m/s, wind from °, wind now (gusts) m/s, outdoor °C, dew point
    /// °C, relative humidity 0..1, feels like °C, room °C, heating W, sun
    /// through the window W, daylight through the cloud 0..1, daylight
    /// outdoors lux, sun elevation °, median drop mm, drop speed m/s]`.
    pub fn readouts(&self) -> [f64; WX_READOUT_COUNT] {
        let o = &self.outdoors;
        let w = &o.weather;
        let k = self.gusts.factor(gustiness(w.rain_mm_per_h));
        let (d, v) = drops(w.rain_mm_per_h);
        [
            w.cloud_cover,
            w.rain_mm_per_h,
            w.wind_speed(),
            w.wind_from_degrees(),
            w.wind_speed() * k,
            w.temperature_c,
            w.dew_point_c,
            w.relative_humidity,
            w.feels_like_c(),
            o.room.temperature_c,
            o.room.heating_w,
            o.room.solar_w,
            daylight_through(w.cloud_cover),
            o.outdoor_lux,
            o.sky.position.elevation,
            d,
            v,
        ]
    }
}

type Slot = (WeatherView, [f64; WX_READOUT_COUNT]);

thread_local! {
    static VIEWS: RefCell<Vec<Option<Slot>>> = const { RefCell::new(Vec::new()) };
}

fn with(h: u32, f: impl FnOnce(&mut WeatherView, &mut [f64; WX_READOUT_COUNT]) -> i32) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize)
            .checked_sub(1)
            .and_then(|i| t.get_mut(i))
            .and_then(Option::as_mut)
        {
            Some((v, r)) => f(v, r),
            None => fail(ERR_HANDLE, std::format!("no weather view with handle {h}")),
        }
    })
}

fn settings(place: u32, date: u32, hour: f64, facing: u32, sky: u32, seed: u32) -> WeatherSettings {
    WeatherSettings {
        place: place as usize,
        date: date as usize,
        hour,
        facing: facing as usize,
        sky: sky as usize,
        seed,
    }
}

/// A new weather view: place, date, local mean time in hours, window
/// facing, sky (an index into [`crate::weather_scene::SKIES`]) and seed.
/// Out-of-range indices are clamped. Returns its handle (never `0`).
#[no_mangle]
pub extern "C" fn render_weather_new(
    place: u32,
    date: u32,
    hour: f64,
    facing: u32,
    sky: u32,
    seed: u32,
) -> i32 {
    match WeatherView::new(settings(place, date, hour, facing, sky, seed)) {
        Ok(v) => VIEWS.with(|t| {
            let mut t = t.borrow_mut();
            t.push(Some((v, [0.0; WX_READOUT_COUNT])));
            t.len() as i32
        }),
        Err(e) => fail(ERR_INDEX, e),
    }
}

/// Re-runs view `h`'s day for new settings (as [`render_weather_new`]).
#[no_mangle]
pub extern "C" fn render_weather_set(
    h: u32,
    place: u32,
    date: u32,
    hour: f64,
    facing: u32,
    sky: u32,
    seed: u32,
) -> i32 {
    with(h, |v, _| {
        match v.set(settings(place, date, hour, facing, sky, seed)) {
            Ok(()) => OK,
            Err(e) => fail(ERR_INDEX, e),
        }
    })
}

/// Moves the curtain and drops on by `dt` seconds of real time.
#[no_mangle]
pub extern "C" fn render_weather_tick(h: u32, dt: f64) -> i32 {
    with(h, |v, _| {
        v.tick(dt);
        OK
    })
}

/// Frees view `h`.
#[no_mangle]
pub extern "C" fn render_weather_free(h: u32) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize).checked_sub(1).and_then(|i| t.get_mut(i)) {
            Some(slot @ Some(_)) => {
                *slot = None;
                OK
            }
            _ => fail(ERR_HANDLE, std::format!("no weather view with handle {h}")),
        }
    })
}

/// Encodes a frame; returns its word count (words at `render_weather_commands_ptr`).
#[no_mangle]
pub extern "C" fn render_weather_encode(h: u32, width: u32, height: u32) -> i32 {
    with(h, |v, _| v.encode(width, height).len() as i32)
}

/// Where the last encoded frame's words start.
#[no_mangle]
pub extern "C" fn render_weather_commands_ptr(h: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with(h, |v, _| {
        ptr = v.out.words().as_ptr();
        OK
    });
    ptr
}

/// Orbits the camera by degrees.
#[no_mangle]
pub extern "C" fn render_weather_orbit(h: u32, d_yaw_deg: f64, d_pitch_deg: f64) -> i32 {
    with(h, |v, _| {
        v.camera
            .orbit(d_yaw_deg.to_radians(), d_pitch_deg.to_radians());
        OK
    })
}

/// Zooms the camera by `factor` (below 1 moves closer).
#[no_mangle]
pub extern "C" fn render_weather_zoom(h: u32, factor: f64) -> i32 {
    with(h, |v, _| {
        v.camera.zoom(factor);
        OK
    })
}

/// Fills the readouts buffer; returns its length.
#[no_mangle]
pub extern "C" fn render_weather_readouts(h: u32) -> i32 {
    with(h, |v, r| {
        *r = v.readouts();
        WX_READOUT_COUNT as i32
    })
}

/// Where the readouts buffer starts.
#[no_mangle]
pub extern "C" fn render_weather_readouts_ptr(h: u32) -> *const f64 {
    let mut ptr = core::ptr::null();
    with(h, |_, r| {
        ptr = r.as_ptr();
        OK
    });
    ptr
}

fn with_mesh(h: u32, i: u32, f: impl FnOnce(&Mesh) -> i32) -> i32 {
    with(h, |v, _| match v.room.scene.meshes.get(i as usize) {
        Some(m) => f(m),
        None => fail(ERR_INDEX, std::format!("no mesh {i}")),
    })
}

/// How many meshes the scene has.
#[no_mangle]
pub extern "C" fn render_weather_mesh_count(h: u32) -> i32 {
    with(h, |v, _| v.room.scene.meshes.len() as i32)
}

/// Where mesh `i`'s vertex floats start.
#[no_mangle]
pub extern "C" fn render_weather_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    let mut ptr = core::ptr::null();
    with_mesh(h, i, |m| {
        ptr = m.vertices.as_ptr();
        OK
    });
    ptr
}

/// How many vertex floats mesh `i` has.
#[no_mangle]
pub extern "C" fn render_weather_mesh_vertices_len(h: u32, i: u32) -> i32 {
    with_mesh(h, i, |m| m.vertices.len() as i32)
}

/// Where mesh `i`'s indices start.
#[no_mangle]
pub extern "C" fn render_weather_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with_mesh(h, i, |m| {
        ptr = m.indices.as_ptr();
        OK
    });
    ptr
}

/// How many indices mesh `i` has.
#[no_mangle]
pub extern "C" fn render_weather_mesh_indices_len(h: u32, i: u32) -> i32 {
    with_mesh(h, i, |m| m.indices.len() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn readouts(h: u32) -> [f64; WX_READOUT_COUNT] {
        assert_eq!(render_weather_readouts(h), WX_READOUT_COUNT as i32);
        let mut r = [0.0; WX_READOUT_COUNT];
        // SAFETY: the readouts buffer of a live view is WX_READOUT_COUNT long.
        r.copy_from_slice(unsafe {
            core::slice::from_raw_parts(render_weather_readouts_ptr(h), WX_READOUT_COUNT)
        });
        r
    }

    /// In the 9 pm storm's westerly the wind pours in through a west window
    /// and pushes the curtain into the room (−x); the same moment with the
    /// window facing east is far calmer inside, because it is on the
    /// sheltered side.
    #[test]
    fn the_storm_blows_in_through_a_west_window() {
        let storm = |facing: usize| {
            WeatherView::new(WeatherSettings {
                sky: 3,
                hour: 21.0,
                facing,
                ..WeatherSettings::default()
            })
            .unwrap()
            .room_wind_now()
        };
        let west = storm(3);
        let east = storm(1);
        assert!(west.x < -1.0, "west window wind {west:?}");
        assert!(west.x.abs() > east.x.abs());
    }

    /// The page's whole life through the exports: make the room, tick the
    /// curtain, draw, move the clock, orbit and zoom, free it, and find
    /// the handle gone after.
    #[test]
    fn a_view_ticks_draws_and_frees() {
        let h = render_weather_new(0, 1, 9.0, 3, 0, 7);
        assert!(h > 0);
        let h = h as u32;
        assert_eq!(render_weather_tick(h, 0.05), OK);
        assert!(render_weather_encode(h, 320, 200) > 0);
        assert!(!render_weather_commands_ptr(h).is_null());
        assert_eq!(render_weather_set(h, 0, 1, 21.0, 3, 3, 7), OK);
        assert_eq!(render_weather_orbit(h, 10.0, 5.0), OK);
        assert_eq!(render_weather_zoom(h, 0.9), OK);
        assert!(render_weather_mesh_count(h) > 0);
        assert_eq!(render_weather_mesh_indices_len(h, 9999), ERR_INDEX);
        assert_eq!(render_weather_free(h), OK);
        assert_eq!(render_weather_free(h), ERR_HANDLE);
        assert_eq!(render_weather_tick(h, 0.05), ERR_HANDLE);
    }

    /// The storm script read through the exports at 9 pm: overcast, 12
    /// mm/h of rain, a westerly, the daylight a quarter of clear, and
    /// drops of about 1.5 mm falling at about 5.5 m/s.
    #[test]
    fn readouts_report_the_storm() {
        let h = render_weather_new(0, 1, 21.0, 3, 3, 7) as u32;
        let r = readouts(h);
        assert!((r[0] - 1.0).abs() < 1e-9, "{r:?}");
        assert!((r[1] - 12.0).abs() < 1e-9);
        assert!((r[3] - 270.0).abs() < 1e-6);
        assert!((r[12] - 0.25).abs() < 1e-9);
        assert!(r[15] > 1.3 && r[15] < 1.8);
        assert!(r[16] > 5.0 && r[16] < 6.5);
        assert_eq!(render_weather_free(h), OK);
    }

    /// The same settings give the same weather however the page got there:
    /// jumping straight to 4 pm matches going via 9 am.
    #[test]
    fn the_day_is_the_same_however_you_reach_the_hour() {
        let a = render_weather_new(0, 1, 16.0, 3, 0, 7) as u32;
        let b = render_weather_new(0, 1, 9.0, 3, 0, 7) as u32;
        assert_eq!(render_weather_set(b, 0, 1, 16.0, 3, 0, 7), OK);
        let (ra, rb) = (readouts(a), readouts(b));
        // Every reading but the live gust (which runs in real time).
        for i in (0..WX_READOUT_COUNT).filter(|i| *i != 4) {
            assert_eq!(ra[i].to_bits(), rb[i].to_bits(), "reading {i}");
        }
        assert_eq!(render_weather_free(a), OK);
        assert_eq!(render_weather_free(b), OK);
    }

    /// The page uploads the room's meshes (walls, curtain, rain on the
    /// glass) by reading them straight out of WASM linear memory. After a
    /// tick has moved the curtain and drops, each mesh read through the
    /// pointer and length exports must be exactly the mesh the view holds
    /// now, its floats must come in whole vertices (six: position and
    /// normal), and every index must name a vertex that exists. A mesh or
    /// view that is not there gives `ERR_INDEX`/`ERR_HANDLE` and a null
    /// pointer instead of an address.
    #[test]
    fn mesh_buffers_read_through_linear_memory_match_the_scene() {
        let h = render_weather_new(0, 1, 21.0, 3, 3, 7) as u32;
        assert_eq!(render_weather_tick(h, 0.05), OK);
        let count = render_weather_mesh_count(h);
        assert!(count > 0);
        for i in 0..count as u32 {
            let nv = render_weather_mesh_vertices_len(h, i) as usize;
            let ni = render_weather_mesh_indices_len(h, i) as usize;
            // SAFETY: the view is alive and mesh `i` holds `nv` floats and
            // `ni` indices, as the length exports just reported.
            let (verts, idx) = unsafe {
                (
                    core::slice::from_raw_parts(render_weather_mesh_vertices_ptr(h, i), nv),
                    core::slice::from_raw_parts(render_weather_mesh_indices_ptr(h, i), ni),
                )
            };
            let stride = simbiguity_render::mesh::VERTEX_STRIDE;
            assert_eq!(nv % stride, 0, "mesh {i}");
            assert_eq!(ni % 3, 0, "mesh {i}");
            assert!(idx.iter().all(|&k| (k as usize) < nv / stride), "mesh {i}");
            with(h, |v, _| {
                let m = &v.room.scene.meshes[i as usize];
                assert_eq!(verts, m.vertices.as_slice(), "mesh {i}");
                assert_eq!(idx, m.indices.as_slice(), "mesh {i}");
                OK
            });
        }
        assert_eq!(render_weather_mesh_vertices_len(h, 9999), ERR_INDEX);
        assert!(render_weather_mesh_vertices_ptr(h, 9999).is_null());
        assert!(render_weather_mesh_indices_ptr(h, 9999).is_null());
        assert_eq!(render_weather_free(h), OK);
        assert_eq!(render_weather_mesh_vertices_len(h, 0), ERR_HANDLE);
        assert!(render_weather_mesh_vertices_ptr(h, 0).is_null());
        assert!(render_weather_mesh_indices_ptr(h, 0).is_null());
    }
}
