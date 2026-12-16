//! 3D PBR winter garden scene controller composing `simbiguity-snow`,
//! `simbiguity-weather`, `simbiguity-sky` and `simbiguity-render`.

use std::string::String;

use simbiguity_render::{encode_frame, CommandBuffer, FrameBuf, Look, OrbitCamera, Scene};
use simbiguity_snow::{SnowCover, SnowError, WeatherInputs};
use simbiguity_weather::WeatherSim;

use crate::bake::{create_mask_textures, MaskTextures};
use crate::layout::{build_scene_geometry, BaseColors, SceneNodes};
use crate::presets::{
    build_garden_cover, build_weather_sim, preset_camera, sample_forcing, SceneKind,
};
use crate::readouts::format_readouts;

/// Simulation sub-step (seconds) used when advancing multi-hour intervals so
/// weather, sun angle and energy balance evolve smoothly.
pub const SUBSTEP_S: f64 = 1800.0;

/// Running winter garden scene: composes `simbiguity-snow`, `simbiguity-weather`,
/// `simbiguity-sky` and `simbiguity-render`.
pub struct WinterView {
    /// Active preset.
    pub kind: SceneKind,
    /// Snowpack & pond ice simulation.
    pub cover: SnowCover,
    /// Weather simulation driving temperature, precipitation, cloud and wind.
    pub weather_sim: WeatherSim,
    /// Most recent weather & sky forcing passed to [`SnowCover`].
    pub last_inputs: WeatherInputs,
    /// Optional user air-temperature override (°C).
    pub temp_override_c: Option<f64>,
    /// Optional user precipitation-rate override (mm/h).
    pub precip_override_mm_h: Option<f64>,
    /// The 3D PBR scene.
    pub scene: Scene,
    /// Orbitable camera.
    pub camera: OrbitCamera,
    pub(crate) nodes: SceneNodes,
    pub(crate) masks: MaskTextures,
    pub(crate) base_colors: BaseColors,
    buf: FrameBuf,
    out: CommandBuffer,
    text: String,
    pub(crate) last_sun_color: [f32; 3],
    pub(crate) last_sun_lux: f64,
}

impl WinterView {
    /// Creates one of the five winter-garden presets and warms it up to its
    /// signature physical state.
    pub fn new(kind: SceneKind) -> Result<Self, SnowError> {
        let cover = build_garden_cover(kind)?;
        let mut weather_sim = build_weather_sim(kind);
        let (last_inputs, last_sun_color, last_sun_lux) =
            sample_forcing(&mut weather_sim, 0.0, None, None, kind);

        let base_colors = BaseColors::from_catalog();

        let mut scene = Scene::new();
        scene.ev100 = 12.2;
        scene.ambient_lux = 4_500.0;
        scene.clear = [0.64, 0.74, 0.86, 1.0];
        Look::realistic().apply_to_scene(&mut scene);

        let masks = create_mask_textures(&mut scene);
        let nodes = build_scene_geometry(&mut scene, &masks, &base_colors);

        let camera = preset_camera(kind);
        let mut view = WinterView {
            kind,
            cover,
            weather_sim,
            last_inputs,
            temp_override_c: None,
            precip_override_mm_h: None,
            scene,
            camera,
            nodes,
            masks,
            base_colors,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            text: String::new(),
            last_sun_color,
            last_sun_lux,
        };

        let warm_h = kind.default_warmup_hours();
        if warm_h > 0.0 {
            view.advance(warm_h * 3600.0);
        } else {
            view.sync_visuals();
        }
        Ok(view)
    }

    /// Advances weather, solar position, snowpack and pond ice by `seconds`.
    pub fn advance(&mut self, seconds: f64) {
        if !seconds.is_finite() || seconds <= 0.0 {
            return;
        }
        let mut rem = seconds;
        while rem > 1e-6 {
            let step_dt = rem.min(SUBSTEP_S);
            let (inputs, sun_col, sun_lux) = sample_forcing(
                &mut self.weather_sim,
                step_dt,
                self.temp_override_c,
                self.precip_override_mm_h,
                self.kind,
            );
            self.cover.step_with_weather(step_dt, inputs);
            self.last_inputs = inputs;
            self.last_sun_color = sun_col;
            self.last_sun_lux = sun_lux;
            rem -= step_dt;
        }
        self.sync_visuals();
    }

    /// Overrides the air temperature (°C); pass NaN to return to scripted weather.
    pub fn set_temp(&mut self, temp_c: f64) {
        self.temp_override_c = if temp_c.is_finite() {
            Some(temp_c.clamp(-30.0, 20.0))
        } else {
            None
        };
        let (inputs, sun_col, sun_lux) = sample_forcing(
            &mut self.weather_sim,
            0.0,
            self.temp_override_c,
            self.precip_override_mm_h,
            self.kind,
        );
        self.last_inputs = inputs;
        self.last_sun_color = sun_col;
        self.last_sun_lux = sun_lux;
        self.sync_visuals();
    }

    /// Overrides the precipitation rate (mm/h); pass NaN to return to scripted weather.
    pub fn set_precip(&mut self, mm_per_h: f64) {
        self.precip_override_mm_h = if mm_per_h.is_finite() {
            Some(mm_per_h.clamp(0.0, 15.0))
        } else {
            None
        };
        let (inputs, sun_col, sun_lux) = sample_forcing(
            &mut self.weather_sim,
            0.0,
            self.temp_override_c,
            self.precip_override_mm_h,
            self.kind,
        );
        self.last_inputs = inputs;
        self.last_sun_color = sun_col;
        self.last_sun_lux = sun_lux;
        self.sync_visuals();
    }

    /// Encodes one WebGL2 draw-command buffer for `width × height` pixels.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        encode_frame(
            &self.scene,
            &self.camera,
            width.max(1),
            height.max(1),
            &mut self.buf,
            &mut self.out,
        );
        self.out.words()
    }

    pub(crate) fn out_ptr(&self) -> *const u32 {
        self.out.words().as_ptr()
    }

    pub(crate) fn readout_ptr(&self) -> *const u8 {
        self.text.as_ptr()
    }

    /// Writes current physical readouts as JSON into `self.text` and returns it.
    pub fn write_readouts(&mut self) -> &str {
        format_readouts(&mut self.text, self.kind, &self.cover, self.last_inputs);
        &self.text
    }
}
