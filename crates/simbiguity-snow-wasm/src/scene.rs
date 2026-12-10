//! 3D PBR winter garden scene controller composing `simbiguity-snow`,
//! `simbiguity-weather`, `simbiguity-sky` and `simbiguity-render`.

use std::string::String;

use simbiguity_core::Simulation;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::rain::wet_material;
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, LightSource, Look, Maps, Material, OrbitCamera, Scene,
};
use simbiguity_snow::{is_snow_temperature, SnowCover, SnowError, WeatherInputs};
use simbiguity_weather::WeatherSim;

use crate::bake::{bake_pond_textures, bake_snow_mask_texture, create_mask_textures, MaskTextures};
use crate::layout::{build_scene_geometry, BaseColors, SceneNodes};
use crate::presets::{
    build_garden_cover, build_weather_sim, preset_camera, sample_forcing, SceneKind,
    ELEM_EAVE_DRIFT, ELEM_FENCE_TOP, ELEM_GROUND, ELEM_POND_TOP, ELEM_ROOF_NORTH, ELEM_ROOF_SOUTH,
    ELEM_STEEP_NORTH, ELEM_STEEP_SOUTH,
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
    nodes: SceneNodes,
    masks: MaskTextures,
    base_colors: BaseColors,
    buf: FrameBuf,
    out: CommandBuffer,
    text: String,
    last_sun_color: [f32; 3],
    last_sun_lux: f64,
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

    /// Synchronizes lighting, sky backdrop, Rust snow-coverage mask textures,
    /// PBR materials, drift geometry, pond ice appearance, and precipitation
    /// particles with the current simulation state.
    fn sync_visuals(&mut self) {
        let w = self.last_inputs;
        let els = self.cover.elements();
        let is_rain = w.precip_mm_per_h > 0.1 && !is_snow_temperature(w.air_temp_c);
        let wetness = if is_rain {
            0.85
        } else if w.air_temp_c > 0.5 && self.cover.state().cumulative_runoff_mm > 0.2 {
            0.35
        } else {
            0.0
        };

        // 1. Sky colour and directional lighting (always readable daylight/winter sky).
        let sun_dir = if w.sun_direction.y > 0.18 {
            w.sun_direction
        } else {
            // Soft winter morning/moonlit fill so snow coverage is always crisp.
            Vec3::new(0.28, 0.42, 0.86).normalize().unwrap_or(Vec3::Y)
        };
        let sun_lux = match self.kind {
            SceneKind::Thaw => 44_000.0,
            SceneKind::Pond => 26_000.0,
            SceneKind::Warm => 11_000.0,
            _ => self.last_sun_lux.clamp(16_000.0, 38_000.0),
        };
        let sun_tint = match self.kind {
            SceneKind::Thaw => [1.0, 0.97, 0.90],
            SceneKind::Pond => [0.84, 0.92, 1.0],
            SceneKind::Warm => [0.78, 0.82, 0.88],
            SceneKind::Overnight | SceneKind::Steep => {
                // Blend sky tint with crisp cool winter daylight so snow never casts pink.
                [
                    0.75 * 0.95 + 0.25 * self.last_sun_color[0].clamp(0.7, 1.1),
                    0.75 * 0.98 + 0.25 * self.last_sun_color[1].clamp(0.7, 1.1),
                    0.75 * 1.03 + 0.25 * self.last_sun_color[2].clamp(0.7, 1.1),
                ]
            }
        };
        self.scene.clear = match self.kind {
            SceneKind::Thaw => [0.50, 0.72, 0.94, 1.0],
            SceneKind::Pond => [0.24, 0.34, 0.52, 1.0],
            SceneKind::Warm => [0.42, 0.47, 0.53, 1.0],
            SceneKind::Overnight | SceneKind::Steep => [0.62, 0.70, 0.80, 1.0],
        };
        self.scene.ambient_lux = match self.kind {
            SceneKind::Thaw => 6_500.0,
            SceneKind::Pond => 5_500.0,
            SceneKind::Warm => 5_200.0,
            _ => 7_200.0,
        };
        self.scene.lights.clear();
        self.scene.lights.push(LightSource::Sun {
            direction: sun_dir,
            lux: sun_lux,
            color: sun_tint,
        });
        // Cool north sky bounce light so shadowed snow slopes show crisp blue-white relief.
        self.scene.lights.push(LightSource::Sun {
            direction: Vec3::new(-0.35, 0.65, -0.68).normalize().unwrap_or(Vec3::Y),
            lux: 4_800.0,
            color: [0.68, 0.82, 1.0],
        });
        Look::realistic().apply_to_scene(&mut self.scene);

        // 2. Rebake per-texel snow coverage mask textures (metal_rough.r) from Rust snow state.
        let ground_cov = els[ELEM_GROUND].coverage() as f32;
        let south_cov = els[ELEM_ROOF_SOUTH].coverage() as f32;
        let north_cov = els[ELEM_ROOF_NORTH].coverage() as f32;
        let steep_s_cov = els[ELEM_STEEP_SOUTH].coverage() as f32;
        let steep_n_cov = els[ELEM_STEEP_NORTH].coverage() as f32;
        let fence_cov = els[ELEM_FENCE_TOP].coverage() as f32;

        bake_snow_mask_texture(
            &mut self.scene,
            self.masks.ground_mr,
            ground_cov,
            0.90,
            11,
            true,
        );
        bake_snow_mask_texture(
            &mut self.scene,
            self.masks.roof_south_mr,
            south_cov,
            0.62,
            23,
            false,
        );
        bake_snow_mask_texture(
            &mut self.scene,
            self.masks.roof_north_mr,
            north_cov,
            0.62,
            37,
            false,
        );
        bake_snow_mask_texture(
            &mut self.scene,
            self.masks.steep_south_mr,
            steep_s_cov,
            0.62,
            51,
            false,
        );
        bake_snow_mask_texture(
            &mut self.scene,
            self.masks.steep_north_mr,
            steep_n_cov,
            0.62,
            67,
            false,
        );

        let glint_for = |e: &simbiguity_snow::SnowElement| -> f32 {
            // Fresh dry snow sparkles most; wet/old snow sparkles softly.
            let dry = (1.0 - (e.liquid_water_kg_m2 * 2.5).clamp(0.0, 0.7)) as f32;
            let fresh = ((e.albedo() - 0.48) / 0.37).clamp(0.2, 1.0) as f32;
            (0.85 * dry * fresh).clamp(0.0, 1.0)
        };

        // Ground
        let soil_mat = wet_material(self.base_colors.soil, wetness)
            .with_maps(Maps {
                metal_rough: Some(self.masks.ground_mr),
                ..Maps::NONE
            })
            .with_snow(
                if ground_cov > 0.01 { 1.0 } else { 0.0 },
                els[ELEM_GROUND].albedo() as f32,
                glint_for(&els[ELEM_GROUND]),
                true,
            );
        self.scene.nodes[self.nodes.ground.0].material = soil_mat;

        // South & north cottage roofs (30° pitch)
        let slate_base = wet_material(self.base_colors.slate, wetness);
        self.scene.nodes[self.nodes.roof_south.0].material = slate_base
            .with_maps(Maps {
                metal_rough: Some(self.masks.roof_south_mr),
                ..Maps::NONE
            })
            .with_snow(
                if south_cov > 0.01 { 1.0 } else { 0.0 },
                els[ELEM_ROOF_SOUTH].albedo() as f32,
                glint_for(&els[ELEM_ROOF_SOUTH]),
                true,
            );
        self.scene.nodes[self.nodes.roof_north.0].material = slate_base
            .with_maps(Maps {
                metal_rough: Some(self.masks.roof_north_mr),
                ..Maps::NONE
            })
            .with_snow(
                if north_cov > 0.01 { 1.0 } else { 0.0 },
                els[ELEM_ROOF_NORTH].albedo() as f32,
                glint_for(&els[ELEM_ROOF_NORTH]),
                true,
            );

        // Vertical brick cottage walls & gable: always bare (n.y = 0 -> 0 snow!)
        let brick_mat = wet_material(self.base_colors.brick, wetness);
        self.scene.nodes[self.nodes.wall_cottage.0].material = brick_mat;
        self.scene.nodes[self.nodes.gable_cottage.0].material = brick_mat;

        // Wooden fence: vertical posts stay bare; horizontal top rail catches snow!
        let pine_mat = wet_material(self.base_colors.pine, wetness);
        for &p in &self.nodes.fence_posts {
            self.scene.nodes[p.0].material = pine_mat;
        }
        self.scene.nodes[self.nodes.fence_top.0].material = pine_mat.with_snow(
            fence_cov,
            els[ELEM_FENCE_TOP].albedo() as f32,
            glint_for(&els[ELEM_FENCE_TOP]),
            false,
        );

        // Steep 60° Alpine shed roofs (> 50° critical angle -> shed snow!)
        self.scene.nodes[self.nodes.steep_south.0].material = slate_base
            .with_maps(Maps {
                metal_rough: Some(self.masks.steep_south_mr),
                ..Maps::NONE
            })
            .with_snow(
                if steep_s_cov > 0.01 { 1.0 } else { 0.0 },
                els[ELEM_STEEP_SOUTH].albedo() as f32,
                glint_for(&els[ELEM_STEEP_SOUTH]),
                true,
            );
        self.scene.nodes[self.nodes.steep_north.0].material = slate_base
            .with_maps(Maps {
                metal_rough: Some(self.masks.steep_north_mr),
                ..Maps::NONE
            })
            .with_snow(
                if steep_n_cov > 0.01 { 1.0 } else { 0.0 },
                els[ELEM_STEEP_NORTH].albedo() as f32,
                glint_for(&els[ELEM_STEEP_NORTH]),
                true,
            );
        self.scene.nodes[self.nodes.shed_walls.0].material = pine_mat;

        // Shed eave snowdrift bank (grows visibly with shed + drifted snow; hidden when bare)
        let shed_bonus = (self.cover.state().cumulative_shed_mm * 0.008).min(0.45);
        let drift_h = (els[ELEM_EAVE_DRIFT].depth_m + shed_bonus).clamp(0.0, 0.65);
        if drift_h > 0.008 {
            self.scene.nodes[self.nodes.eave_drift.0].transform =
                Mat4::translation(Vec3::new(2.9, drift_h * 0.5, -0.22))
                    * Mat4::scale(Vec3::new(2.6, drift_h, 0.72));
            self.scene.nodes[self.nodes.eave_drift.0].material =
                simbiguity_render::catalog_material(
                    "fresh-snow",
                    simbiguity_render::Finish::Raw,
                    0.0,
                    0,
                )
                .with_roughness(0.82)
                .with_snow(1.0, 0.85, 0.7, false);
        } else {
            self.scene.nodes[self.nodes.eave_drift.0].transform =
                Mat4::translation(Vec3::new(2.9, -1.5, -0.22))
                    * Mat4::scale(Vec3::new(0.01, 0.01, 0.01));
        }

        // 3. Garden pond water / Stefan ice slab + depth gauge collar!
        let ice_cm = self.cover.ice().thickness_cm();
        let ice_frac = (ice_cm / 18.0).clamp(0.0, 1.0) as f32;
        let pond_snow_cov = if ice_cm > 1.0 {
            (els[ELEM_POND_TOP].coverage() * 0.65) as f32
        } else {
            0.0
        };
        bake_pond_textures(&mut self.scene, &self.masks, ice_frac, pond_snow_cov);
        let pond_mat = Material::textured(
            Maps {
                albedo: Some(self.masks.pond_albedo),
                metal_rough: Some(self.masks.pond_mr),
                ..Maps::NONE
            },
            1.0,
            0.0,
        )
        .with_ior(if ice_frac > 0.1 { 1.309 } else { 1.333 })
        .with_snow(
            if pond_snow_cov > 0.02 { 1.0 } else { 0.0 },
            els[ELEM_POND_TOP].albedo() as f32,
            0.65,
            true,
        );
        self.scene.nodes[self.nodes.pond_surface.0].material = pond_mat;
        // Rise ice indicator bar on the pond edge proportional to Stefan ice thickness (up to 30 cm).
        let bar_h = (ice_cm * 0.025).clamp(0.01, 0.75);
        self.scene.nodes[self.nodes.pond_ice_bar.0].transform =
            Mat4::translation(Vec3::new(0.45, 0.04 + bar_h * 0.5, 2.55))
                * Mat4::scale(Vec3::new(0.14, bar_h, 0.14));
    }
}
