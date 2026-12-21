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

use simbiguity_math::float::sin_cos;
use simbiguity_math::Vec3;
use simbiguity_render::brdf::exposure;
use simbiguity_render::clouds::{lcl_height, CloudLayer, CloudNoiseVolume, CLOUD_VOLUME_SIZE};
use simbiguity_render::{encode_frame, CommandBuffer, Daylight, FrameBuf, OrbitCamera};
use simbiguity_weather::Gusts;

#[cfg(test)]
use crate::status::ERR_HANDLE;
use crate::status::{fail, ERR_INDEX, OK};
use crate::sun_scene::{rgb_f32, room_toward, FACINGS};
use crate::weather_scene::{
    daylight_through, drops, gustiness, gusts, outdoors, room_wind, Outdoors, WeatherRoom,
    WeatherSettings, CLOTH_DT,
};
pub use crate::weather_sky::{
    build_weather_sky_ibl, cloud_layer_from_weather, cloud_type_for_weather, outdoor_ev100,
    CLEAR_SKY_THRESHOLD,
};
use crate::weather_sky_ibl::sky_ibl_cache_key;
#[cfg(test)]
use simbiguity_render::clouds::CloudType;

/// Values `render_weather_readouts` reports, in order (see [`WeatherView::readouts`]).
pub const WX_READOUT_COUNT: usize = 17;

/// Values `render_weather_cloud_info` reports: `[base_m, top_m, cover, kind, exact_lcl_m]`.
pub const WX_CLOUD_INFO_COUNT: usize = 5;

/// Most curtain steps one tick may take, so a page that was in the
/// background does not stall catching up.
const MAX_STEPS_PER_TICK: u32 = 6;

/// Camera viewpoints the weather demo offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum WeatherViewMode {
    /// Inside the window room looking out at the weather (the classic view).
    Room = 0,
    /// Outdoors on the meadow looking across the landscape and up at the clouds.
    Sky = 1,
    /// Airborne inside the cloud layer, looking through the volumetric puffs.
    Cloud = 2,
}

impl WeatherViewMode {
    /// Converts a bridge integer (`0`, `1`, `2`) into a view mode.
    pub fn from_u32(v: u32) -> WeatherViewMode {
        match v {
            1 => WeatherViewMode::Sky,
            2 => WeatherViewMode::Cloud,
            _ => WeatherViewMode::Room,
        }
    }
}

fn room_camera() -> OrbitCamera {
    OrbitCamera {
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
    }
}

fn sky_camera(altitude_m: f64, in_cloud: bool) -> OrbitCamera {
    let alt = altitude_m.clamp(4.0, 9000.0);
    let pitch = if in_cloud {
        -6f64.to_radians()
    } else {
        -13f64.to_radians()
    };
    let distance = if in_cloud { 180.0 } else { 26.0 };
    let (_, cp) = sin_cos(pitch);
    let (sp, _) = sin_cos(pitch);
    // Place the eye at x = 18 m, y = alt looking toward +x (window facing).
    let target = Vec3::new(18.0 + distance * cp, alt - distance * sp, 0.0);
    OrbitCamera {
        target,
        yaw: -90f64.to_radians(),
        pitch,
        distance,
        fov_y: 64f64.to_radians(),
        near: 0.5,
        far: 60_000.0,
        min_pitch: -78f64.to_radians(),
        max_pitch: 78f64.to_radians(),
        min_distance: 5.0,
        max_distance: 1500.0,
    }
}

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
    /// Active camera mode (Room, Sky, or In cloud).
    pub view_mode: WeatherViewMode,
    /// Current outdoor camera altitude, metres.
    pub altitude_m: f64,
    /// Deterministic 3D Perlin–Worley cloud noise volume uploaded to GPU.
    pub cloud_volume: CloudNoiseVolume,
    /// Current volumetric cloud layer derived from the weather.
    pub cloud_layer: CloudLayer,
    gusts: Gusts,
    time_s: f64,
    cloud_frame: u32,
    ibl_version: u64,
    pending: f64,
    sky_ibl_key: u64,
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
        let facing = FACINGS[settings.facing.min(FACINGS.len() - 1)];
        let cloud_layer = cloud_layer_from_weather(&out.weather, &out.sky, facing, 0.0);
        let cloud_volume =
            CloudNoiseVolume::generate(u64::from(settings.seed) ^ 0xC10D_5EED, CLOUD_VOLUME_SIZE);
        let mut v = WeatherView {
            room,
            camera: room_camera(),
            settings,
            outdoors: out,
            view_mode: WeatherViewMode::Room,
            altitude_m: 4.5,
            cloud_volume,
            cloud_layer,
            gusts: gusts(settings.seed),
            time_s: 0.0,
            cloud_frame: 0,
            ibl_version: 0,
            pending: 0.0,
            sky_ibl_key: 0,
            buf: FrameBuf::with_shadow_cache(),
            out: CommandBuffer::new(),
        };
        v.sync_scene();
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
        self.buf.cloud_history.reset();
        self.sync_scene();
        Ok(())
    }

    /// Switches between Room (`0`), Sky (`1`), and In cloud (`2`) viewpoints.
    pub fn set_view(&mut self, mode: WeatherViewMode) {
        self.view_mode = mode;
        match mode {
            WeatherViewMode::Room => {
                self.altitude_m = 4.5;
                self.camera = room_camera();
            }
            WeatherViewMode::Sky => {
                self.altitude_m = 4.5;
                self.camera = sky_camera(self.altitude_m, false);
            }
            WeatherViewMode::Cloud => {
                let alt = self.cloud_layer.base_m + 0.35 * self.cloud_layer.thickness_m();
                self.altitude_m = alt;
                self.camera = sky_camera(alt, true);
            }
        }
        self.buf.taa.reset();
        self.buf.cloud_history.reset();
        self.sync_scene();
    }

    /// Moves the outdoor camera to `altitude_m` metres (so the user can fly
    /// up through the cloud base into a cloud and out the top).
    pub fn set_altitude(&mut self, altitude_m: f64) {
        if !altitude_m.is_finite() {
            return;
        }
        let alt = altitude_m.clamp(4.0, 9000.0);
        self.altitude_m = alt;
        if self.view_mode != WeatherViewMode::Room {
            let eye_before = self.camera.eye();
            let dy = alt - eye_before.y;
            self.camera.target.y += dy;
        }
    }

    /// Updates the scene's cloud layer, outdoor landscape visibility, and
    /// lighting for the current `settings` and `view_mode`.
    fn sync_scene(&mut self) {
        let facing = FACINGS[self.settings.facing.min(FACINGS.len() - 1)];
        let drift_time = self.settings.hour * 180.0 + self.time_s * 12.0;
        let mut layer = cloud_layer_from_weather(
            &self.outdoors.weather,
            &self.outdoors.sky,
            facing,
            drift_time,
        );
        layer.frame_index = self.cloud_frame;
        self.cloud_layer = layer;

        let outdoor = self.view_mode != WeatherViewMode::Room;
        self.refresh_sky_ibl(&layer, outdoor);
        for &id in &self.room.landscape_nodes {
            self.room.scene.node_mut(id).visible = outdoor;
        }
        self.room.scene.post.taa = outdoor && layer.is_active();

        if outdoor {
            if let Some(id) = self.room.sky_node {
                self.room.scene.node_mut(id).visible = false;
            }
            // Outdoor view: full un-dimmed direct sun (the 2D volumetric cloud
            // shadow map casts moving cloud shadows across the meadow) and
            // outdoor diffuse sky ambient.
            let sun_dir = room_toward(&self.outdoors.sky.position, facing);
            let sun_lux = if self.outdoors.sky.position.elevation > 0.0 {
                self.outdoors.sky.sunlight.lux
            } else {
                0.0
            };
            // Keep diffuse ambient lower than direct sun so sunlit meadow and
            // moving volumetric cloud shadows have crisp natural contrast.
            let amb_lux = (self.outdoors.outdoor_lux * 0.18).max(12.0);
            self.room.scene.set_daylight(&Daylight {
                sun_toward: sun_dir,
                sun_lux,
                sun_color: rgb_f32(self.outdoors.sky.sunlight.color),
                ambient_lux: amb_lux,
            });
            self.room.scene.shadows.clear();
            let outdoor_ev = outdoor_ev100(self.outdoors.outdoor_lux);
            self.room.scene.ev100 = outdoor_ev;
            self.refresh_sky_ibl(&layer, true);
            if layer.is_active() {
                self.room.scene.clouds = Some(layer);
                self.room.scene.clear = [0.0, 0.0, 0.0, 0.0];
            } else {
                // Clear sky: cloud passes skipped; set physical clear sky clear colour.
                self.room.scene.clouds = None;
                let exp = exposure(outdoor_ev) as f32;
                let nits = layer.sky_nits as f32 * exp;
                self.room.scene.clear = [
                    layer.sky_color[0] * nits,
                    layer.sky_color[1] * nits,
                    layer.sky_color[2] * nits,
                    1.0,
                ];
            }
        } else {
            self.room.show(&self.outdoors);
            self.refresh_sky_ibl(&layer, false);
            if layer.is_active() {
                if let Some(id) = self.room.sky_node {
                    self.room.scene.node_mut(id).visible = false;
                }
                self.room.scene.clouds = Some(layer);
            } else {
                if let Some(id) = self.room.sky_node {
                    self.room.scene.node_mut(id).visible = true;
                }
                self.room.scene.clouds = None;
            }
        }
    }

    /// Rebuilds the 256×256 prefiltered sky IBL (including sun and active
    /// clouds) whenever the sun or weather state changes.
    fn refresh_sky_ibl(&mut self, layer: &CloudLayer, outdoor: bool) {
        let key = sky_ibl_cache_key(&self.settings, layer);
        if self.sky_ibl_key != key || self.room.scene.sky_ibl.is_none() {
            self.sky_ibl_key = key;
            self.ibl_version = self.ibl_version.wrapping_add(1).max(1);
            self.room.scene.sky_ibl = Some(crate::weather_sky_ibl::build_weather_sky_ibl(
                layer,
                &self.cloud_volume,
                outdoor,
                self.ibl_version,
            ));
            self.buf.sky_ibl_sent = None;
        } else if let Some(ibl) = self.room.scene.sky_ibl.as_mut() {
            ibl.outdoor = outdoor;
        }
    }

    /// Cloud parameters for UI readouts:
    /// `[base_m, top_m, cover, kind_index, exact_lcl_m]`.
    pub fn cloud_info(&self) -> [f64; WX_CLOUD_INFO_COUNT] {
        let w = &self.outdoors.weather;
        [
            self.cloud_layer.base_m,
            self.cloud_layer.top_m,
            self.cloud_layer.cover,
            self.cloud_layer.kind as u32 as f64,
            lcl_height(w.temperature_c, w.dew_point_c),
        ]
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
        if let Some(cloud) = self.room.scene.clouds.as_mut() {
            cloud.time_s = self.settings.hour * 180.0 + self.time_s * 12.0;
        }
    }

    /// Encodes one frame; returns its words.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        if let Some(cloud) = self.room.scene.clouds.as_mut() {
            cloud.frame_index = self.cloud_frame;
        }
        self.cloud_frame = self.cloud_frame.wrapping_add(1);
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

type Slot = (
    WeatherView,
    [f64; WX_READOUT_COUNT],
    [f64; WX_CLOUD_INFO_COUNT],
);

thread_local! {
    static VIEWS: RefCell<Vec<Option<Slot>>> = const { RefCell::new(Vec::new()) };
}

fn with(h: u32, mut f: impl FnMut(&mut WeatherView, &mut [f64; WX_READOUT_COUNT]) -> i32) -> i32 {
    with_dyn(h, &mut f)
}

#[inline(never)]
fn with_dyn(
    h: u32,
    f: &mut dyn FnMut(&mut WeatherView, &mut [f64; WX_READOUT_COUNT]) -> i32,
) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize)
            .checked_sub(1)
            .and_then(|i| t.get_mut(i))
            .and_then(Option::as_mut)
        {
            Some((v, r, _)) => f(v, r),
            None => crate::status::fail_handle("weather", h),
        }
    })
}

#[inline(never)]
fn with_fn(h: u32, f: fn(&mut WeatherView, &mut [f64; WX_READOUT_COUNT]) -> i32) -> i32 {
    with_dyn(h, &mut |v, r| f(v, r))
}

#[inline(never)]
fn with_u32_fn(h: u32, a: u32, f: fn(&mut WeatherView, u32) -> i32) -> i32 {
    with_dyn(h, &mut |v, _| f(v, a))
}

#[inline(never)]
fn with_f64_fn(h: u32, a: f64, f: fn(&mut WeatherView, f64) -> i32) -> i32 {
    with_dyn(h, &mut |v, _| f(v, a))
}

#[inline(never)]
fn with_ptr_fn(
    h: u32,
    f: fn(&mut WeatherView, &mut [f64; WX_READOUT_COUNT]) -> *const (),
) -> *const () {
    let mut ptr = core::ptr::null();
    with_dyn(h, &mut |v, r| {
        ptr = f(v, r);
        OK
    });
    ptr
}

#[inline(never)]
fn weather_mesh_len(h: u32, i: u32, kind: u32) -> i32 {
    with_dyn(h, &mut |v, _| match v.room.scene.meshes.get(i as usize) {
        Some(m) => match kind {
            0 => m.vertices.len() as i32,
            _ => m.indices.len() as i32,
        },
        None => crate::status::fail_index("mesh", i),
    })
}

#[inline(never)]
fn weather_mesh_ptr(h: u32, i: u32, kind: u32) -> *const () {
    let mut ptr = core::ptr::null();
    with_dyn(h, &mut |v, _| match v.room.scene.meshes.get(i as usize) {
        Some(m) => {
            ptr = match kind {
                0 => m.vertices.as_ptr().cast(),
                _ => m.indices.as_ptr().cast(),
            };
            OK
        }
        None => crate::status::fail_index("mesh", i),
    });
    ptr
}

fn with_cloud_info(
    h: u32,
    mut f: impl FnMut(&mut WeatherView, &mut [f64; WX_CLOUD_INFO_COUNT]) -> i32,
) -> i32 {
    with_cloud_info_dyn(h, &mut f)
}

#[inline(never)]
fn with_cloud_info_dyn(
    h: u32,
    f: &mut dyn FnMut(&mut WeatherView, &mut [f64; WX_CLOUD_INFO_COUNT]) -> i32,
) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize)
            .checked_sub(1)
            .and_then(|i| t.get_mut(i))
            .and_then(Option::as_mut)
        {
            Some((v, _, c)) => f(v, c),
            None => crate::status::fail_handle("weather", h),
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
            t.push(Some((
                v,
                [0.0; WX_READOUT_COUNT],
                [0.0; WX_CLOUD_INFO_COUNT],
            )));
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
    with_f64_fn(h, dt, |v, d| {
        v.tick(d);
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
            _ => crate::status::fail_handle("weather", h),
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
    with_ptr_fn(h, |v, _| v.out.words().as_ptr().cast()).cast()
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
    with_f64_fn(h, factor, |v, f| {
        v.camera.zoom(f);
        OK
    })
}

/// Fills the readouts buffer; returns its length.
#[no_mangle]
pub extern "C" fn render_weather_readouts(h: u32) -> i32 {
    with_fn(h, |v, r| {
        *r = v.readouts();
        WX_READOUT_COUNT as i32
    })
}

/// Where the readouts buffer starts.
#[no_mangle]
pub extern "C" fn render_weather_readouts_ptr(h: u32) -> *const f64 {
    with_ptr_fn(h, |_, r| r.as_ptr().cast()).cast()
}

/// How many meshes the scene has.
#[no_mangle]
pub extern "C" fn render_weather_mesh_count(h: u32) -> i32 {
    with_fn(h, |v, _| v.room.scene.meshes.len() as i32)
}

/// Where mesh `i`'s vertex floats start.
#[no_mangle]
pub extern "C" fn render_weather_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    weather_mesh_ptr(h, i, 0).cast()
}

/// How many vertex floats mesh `i` has.
#[no_mangle]
pub extern "C" fn render_weather_mesh_vertices_len(h: u32, i: u32) -> i32 {
    weather_mesh_len(h, i, 0)
}

/// Where mesh `i`'s indices start.
#[no_mangle]
pub extern "C" fn render_weather_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    weather_mesh_ptr(h, i, 1).cast()
}

/// How many indices mesh `i` has.
#[no_mangle]
pub extern "C" fn render_weather_mesh_indices_len(h: u32, i: u32) -> i32 {
    weather_mesh_len(h, i, 1)
}

/// Switches view `h` between Room (`0`), Sky (`1`), and In cloud (`2`).
#[no_mangle]
pub extern "C" fn render_weather_set_view(h: u32, view: u32) -> i32 {
    with_u32_fn(h, view, |v, vw| {
        v.set_view(WeatherViewMode::from_u32(vw));
        OK
    })
}

/// Moves the outdoor camera of view `h` to `altitude_m` metres (for flying
/// up through the LCL cloud base into a cloud).
#[no_mangle]
pub extern "C" fn render_weather_set_altitude(h: u32, altitude_m: f64) -> i32 {
    with_f64_fn(h, altitude_m, |v, alt| {
        v.set_altitude(alt);
        OK
    })
}

/// Side length (voxels per axis) of view `h`'s 3D cloud noise volume.
#[no_mangle]
pub extern "C" fn render_weather_cloud_volume_size(h: u32) -> i32 {
    with_fn(h, |v, _| v.cloud_volume.size as i32)
}

/// Pointer to view `h`'s 3D R8 cloud noise volume bytes (`size³` bytes).
#[no_mangle]
pub extern "C" fn render_weather_cloud_volume_ptr(h: u32) -> *const u8 {
    with_ptr_fn(h, |v, _| v.cloud_volume.data.as_ptr().cast()).cast()
}

/// Byte length of view `h`'s 3D cloud noise volume (`size³`).
#[no_mangle]
pub extern "C" fn render_weather_cloud_volume_len(h: u32) -> i32 {
    with_fn(h, |v, _| v.cloud_volume.data.len() as i32)
}

/// Fills view `h`'s cloud-info buffer (`[base_m, top_m, cover, kind, exact_lcl_m]`);
/// returns its length.
#[no_mangle]
pub extern "C" fn render_weather_cloud_info(h: u32) -> i32 {
    with_cloud_info(h, |v, c| {
        *c = v.cloud_info();
        WX_CLOUD_INFO_COUNT as i32
    })
}

/// Pointer to view `h`'s cloud-info buffer.
#[no_mangle]
pub extern "C" fn render_weather_cloud_info_ptr(h: u32) -> *const f64 {
    let mut ptr = core::ptr::null();
    with_cloud_info(h, |_, c| {
        ptr = c.as_ptr();
        OK
    });
    ptr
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

    /// Weather state picks the expected Schneider–Vos cloud type: clear/scattered
    /// afternoons produce cumulus, humid full overcast produces stratus, broken
    /// decks produce stratocumulus, and windy/rainy storms produce cumulonimbus.
    #[test]
    fn cloud_type_and_layer_map_from_weather() {
        let out_clear = outdoors(WeatherSettings {
            sky: 1,
            hour: 15.0,
            ..WeatherSettings::default()
        })
        .unwrap();
        let clear_layer = cloud_layer_from_weather(&out_clear.weather, &out_clear.sky, 270.0, 0.0);
        assert_eq!(clear_layer.cover, 0.0);
        assert!(!clear_layer.is_active());

        let out_overcast = outdoors(WeatherSettings {
            sky: 2,
            hour: 15.0,
            ..WeatherSettings::default()
        })
        .unwrap();
        let ov_layer =
            cloud_layer_from_weather(&out_overcast.weather, &out_overcast.sky, 270.0, 0.0);
        assert!(ov_layer.is_active());
        assert!(matches!(
            ov_layer.kind,
            CloudType::Stratus | CloudType::Stratocumulus
        ));

        let out_storm = outdoors(WeatherSettings {
            sky: 3,
            hour: 21.0,
            ..WeatherSettings::default()
        })
        .unwrap();
        assert_eq!(
            cloud_type_for_weather(&out_storm.weather),
            CloudType::Cumulonimbus
        );

        let mut dry_afternoon = out_clear.weather;
        dry_afternoon.cloud_cover = 0.45;
        dry_afternoon.temperature_c = 25.0;
        dry_afternoon.dew_point_c = 15.0;
        dry_afternoon.rain_mm_per_h = 0.0;
        let cu_layer = cloud_layer_from_weather(&dry_afternoon, &out_clear.sky, 270.0, 0.0);
        assert_eq!(cu_layer.kind, CloudType::Cumulus);
        assert!((cu_layer.base_m - 1250.0).abs() < 1e-6);
        assert!(cu_layer.top_m > cu_layer.base_m);
    }

    /// Outdoor metering stays bounded across night and bright noon sunlight.
    #[test]
    fn outdoor_ev100_meters_night_and_noon() {
        let night = outdoor_ev100(0.0);
        let noon = outdoor_ev100(90_000.0);
        assert!((-2.0..=15.0).contains(&night));
        assert!(noon > 13.0 && noon <= 15.0);
    }

    /// View switching, altitude flight, 3D cloud volume exports, and cloud-info
    /// readouts work end-to-end through the WASM bridge exports.
    #[test]
    fn cloud_view_altitude_volume_and_info_exports_work() {
        assert_eq!(WeatherViewMode::from_u32(0), WeatherViewMode::Room);
        assert_eq!(WeatherViewMode::from_u32(1), WeatherViewMode::Sky);
        assert_eq!(WeatherViewMode::from_u32(2), WeatherViewMode::Cloud);
        assert_eq!(WeatherViewMode::from_u32(99), WeatherViewMode::Room);

        let h = render_weather_new(0, 1, 13.5, 3, 0, 216) as u32;
        assert_eq!(render_weather_set_view(h, 1), OK);
        assert_eq!(render_weather_set_altitude(h, 1500.0), OK);
        assert_eq!(render_weather_set_view(h, 2), OK);
        assert_eq!(render_weather_set_view(h, 0), OK);

        let size = render_weather_cloud_volume_size(h) as usize;
        let len = render_weather_cloud_volume_len(h) as usize;
        assert_eq!(size, CLOUD_VOLUME_SIZE as usize);
        assert_eq!(len, size * size * size);
        assert!(!render_weather_cloud_volume_ptr(h).is_null());

        assert_eq!(render_weather_cloud_info(h), WX_CLOUD_INFO_COUNT as i32);
        let info = unsafe {
            core::slice::from_raw_parts(render_weather_cloud_info_ptr(h), WX_CLOUD_INFO_COUNT)
        };
        assert!(info[0] >= 150.0 && info[1] > info[0]);
        assert!((0.0..=1.0).contains(&info[2]));
        assert!(info[4] >= 0.0);

        assert_eq!(render_weather_free(h), OK);
        assert_eq!(render_weather_set_view(h, 1), ERR_HANDLE);
        assert_eq!(render_weather_cloud_info(h), ERR_HANDLE);
    }

    /// Direct Rust API check on `WeatherView::set_view`, `set_altitude`, and
    /// `cloud_info`: switching into Sky/Cloud reveals the outdoor meadow,
    /// places the camera inside the LCL layer, and moves vertically on demand.
    #[test]
    fn weather_view_switches_view_altitude_and_reports_cloud_info() {
        let mut view = WeatherView::new(WeatherSettings {
            sky: 0,
            hour: 13.5,
            ..WeatherSettings::default()
        })
        .unwrap();
        let info = view.cloud_info();
        assert!(info[0] >= 150.0 && info[1] > info[0]);
        assert!(info[2] > 0.0);

        view.set_view(WeatherViewMode::Sky);
        assert_eq!(view.view_mode, WeatherViewMode::Sky);
        assert!(view.room.scene.node(view.room.landscape_nodes[0]).visible);

        view.set_altitude(1600.0);
        assert!((view.altitude_m - 1600.0).abs() < 1e-6);
        assert!((view.camera.eye().y - 1600.0).abs() < 1e-4);

        view.set_view(WeatherViewMode::Cloud);
        assert_eq!(view.view_mode, WeatherViewMode::Cloud);
        assert!(view.altitude_m > info[0] && view.altitude_m < info[1]);

        view.set_view(WeatherViewMode::Room);
        assert!(!view.room.scene.node(view.room.landscape_nodes[0]).visible);
    }

    /// Prefiltered sky IBL tracks midday vs sunset vs overcast lighting and
    /// `WeatherView::set_view` / `set` reset temporal cloud history cleanly.
    #[test]
    fn weather_sky_ibl_and_cloud_history_reset_on_mode_change() {
        let mut noon = CloudLayer::cumulus(1250.0, 0.45);
        noon.sun_direction = Vec3::new(0.2, 0.85, 0.48).normalize().unwrap();
        noon.sky_color = [0.14, 0.38, 0.94];
        noon.sky_nits = 4200.0;
        let ibl_noon = crate::weather_sky::build_weather_sky_ibl(&noon, 7);
        assert_eq!(ibl_noon.version, 7);
        let up_noon = ibl_noon.sh.irradiance(Vec3::Y);
        let down_noon = ibl_noon.sh.irradiance(-Vec3::Y);
        assert!(
            up_noon[2] > up_noon[0],
            "noon zenith sky should be bluer than red"
        );
        assert!(
            up_noon[1] > down_noon[1],
            "sky dome should outshine ground bounce"
        );

        let mut sunset = noon;
        sunset.sun_direction = Vec3::new(0.99, 0.04, 0.0).normalize().unwrap();
        sunset.sun_color = [1.0, 0.42, 0.14];
        let ibl_sunset = crate::weather_sky::build_weather_sky_ibl(&sunset, 8);
        let horiz_sunset = ibl_sunset.sh.irradiance(Vec3::X);
        assert!(
            horiz_sunset[0] > horiz_sunset[2],
            "sunset horizon IBL should warm toward orange-red: {horiz_sunset:?}"
        );

        let mut overcast = noon;
        overcast.cover = 1.0;
        let ibl_ov = crate::weather_sky::build_weather_sky_ibl(&overcast, 9);
        let up_ov = ibl_ov.sh.irradiance(Vec3::Y);
        let ov_ratio = up_ov[0] / up_ov[2].max(1e-6);
        let noon_ratio = up_noon[0] / up_noon[2].max(1e-6);
        assert!(
            ov_ratio > noon_ratio,
            "overcast sky IBL should desaturate toward neutral grey: ov={ov_ratio}, noon={noon_ratio}"
        );

        let mut view = WeatherView::new(WeatherSettings {
            sky: 0,
            hour: 13.5,
            ..WeatherSettings::default()
        })
        .unwrap();
        view.set_view(WeatherViewMode::Sky);
        assert!(view.room.scene.sky_ibl.is_some());
        let _ = view.encode(320, 200);
        assert_eq!(view.buf.cloud_history.frame(), 1);
        view.set_view(WeatherViewMode::Cloud);
        assert_eq!(view.buf.cloud_history.frame(), 0);
    }
}
