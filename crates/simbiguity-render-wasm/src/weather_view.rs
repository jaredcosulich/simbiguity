//! Weather view state and scene-synchronisation logic for [`crate::weather`].

use simbiguity_math::float::sin_cos;
use simbiguity_math::Vec3;
use simbiguity_render::brdf::exposure;
use simbiguity_render::clouds::{lcl_height, CloudLayer, CloudNoiseVolume, CLOUD_VOLUME_SIZE};
use simbiguity_render::{encode_frame, CommandBuffer, Daylight, FrameBuf, OrbitCamera};
use simbiguity_weather::Gusts;

use crate::sun_scene::{rgb_f32, room_toward, FACINGS};
use crate::weather_scene::{
    daylight_through, drops, gustiness, gusts, outdoors, room_wind, Outdoors, WeatherRoom,
    WeatherSettings, CLOTH_DT,
};
use crate::weather_sky::{cloud_layer_from_weather, outdoor_ev100};
use crate::weather_sky_ibl::sky_ibl_cache_key;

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
    pub(crate) buf: FrameBuf,
    pub(crate) out: CommandBuffer,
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
            let sun_dir = room_toward(&self.outdoors.sky.position, facing);
            let sun_lux = if self.outdoors.sky.position.elevation > 0.0 {
                self.outdoors.sky.sunlight.lux
            } else {
                0.0
            };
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
