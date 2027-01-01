//! Stateful terrain simulation + clipmap 3D renderer view hosted behind
//! handles in `simbiguity-terrain-wasm`.

use std::vec;
use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_math::float::{self, ln};
use simbiguity_math::Vec3;
use simbiguity_render::{
    encode_frame, ClipmapConfig, CommandBuffer, FirstPersonCamera, FrameBuf,
    Heightfield as RenderHeightfield, Look, Material, Scene,
};
use simbiguity_terrain::{EvolutionMode, LandscapePreset, LandscapeSim, TerrainError};

use crate::clipmap_field::ErodedClipmapField;
use crate::sky::compute_terrain_sky;
use crate::steepness::{compute_channel_steepness, CHANNEL_MIN_AREA_CELLS};

/// Number of `f64` readouts written by [`TerrainView::update_readouts`].
pub const TERRAIN_READOUT_COUNT: usize = 18;

/// Camera viewpoint mode for eroded landscapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum TerrainViewMode {
    /// Low-altitude valley overlook close to the terrain.
    Walk = 0,
    /// High-altitude aerial overlook spanning the entire watershed.
    Fly = 1,
}

impl TerrainViewMode {
    /// Converts a bridge integer (`0` or `1`) to [`TerrainViewMode`].
    pub fn from_u32(v: u32) -> TerrainViewMode {
        match v {
            0 => TerrainViewMode::Walk,
            _ => TerrainViewMode::Fly,
        }
    }
}

/// Converts a bridge integer (`0..=3`) to [`LandscapePreset`].
pub fn preset_from_u32(v: u32) -> LandscapePreset {
    match v {
        1 => LandscapePreset::Mesa,
        2 => LandscapePreset::LakeBasin,
        3 => LandscapePreset::StormSlope,
        _ => LandscapePreset::Plateau,
    }
}

/// Complete terrain simulation + WebGL2 clipmap frame encoder instance.
pub struct TerrainView {
    /// Underlying deterministic landscape evolution simulation.
    pub sim: LandscapeSim,
    preset: LandscapePreset,
    seed: u64,
    size: usize,
    // Exported f32 / u8 mirror buffers for zero-copy JS typed-array reads.
    /// Surface elevation per cell, `f32` metres.
    pub heights_f32: Vec<f32>,
    /// Normalized log-flow river intensity `0..=1`, `f32`.
    pub flow_f32: Vec<f32>,
    /// Surface water depth per cell, `f32` metres.
    pub water_f32: Vec<f32>,
    /// Suspended sediment per cell, `f32` metres.
    pub sediment_f32: Vec<f32>,
    /// Exposed rock layer code per cell (`0..=4`).
    pub layers_u8: Vec<u8>,
    /// Lake depth mask (`0..=255`).
    pub lake_mask_u8: Vec<u8>,
    /// River flow mask (`0..=255`).
    pub river_mask_u8: Vec<u8>,
    // Clipmap 3D renderer state.
    /// Clipmap 3D scene.
    pub scene: Scene,
    camera: FirstPersonCamera,
    view_mode: TerrainViewMode,
    hour: f64,
    turbidity: f64,
    debug_rings: bool,
    sun_elevation_deg: f64,
    transmittance_4km: [f64; 3],
    transmittance_10km_g: f64,
    buf: FrameBuf,
    /// Encoded WebGL2 command buffer.
    pub cmds: CommandBuffer,
    /// Latest live readout values.
    pub readouts: [f64; TERRAIN_READOUT_COUNT],
}

impl TerrainView {
    /// Creates a new `TerrainView` for `preset`, `seed`, and `size × size` grid.
    pub fn new(
        preset: LandscapePreset,
        seed: u64,
        size: usize,
    ) -> Result<TerrainView, TerrainError> {
        let clamped = size.clamp(16, 512);
        let mut sim = LandscapeSim::preset(preset, clamped, seed)?;
        sim.refresh_masks();
        let n = sim.state().len();

        let is_storm = preset == LandscapePreset::StormSlope;
        let cfg = if is_storm {
            ClipmapConfig {
                grid_size: 64,
                levels: 4,
                base_spacing: 2.0,
                min_height: -20.0,
                max_height: 200.0,
            }
        } else {
            ClipmapConfig {
                grid_size: 64,
                levels: 6,
                base_spacing: 8.0,
                min_height: -20.0,
                max_height: 360.0,
            }
        };

        let mut scene = Scene::new();
        scene.clear = [0.02, 0.04, 0.08, 1.0];
        let terrain_mat = Material::textured(simbiguity_render::Maps::NONE, 0.90, 0.0);
        {
            let world_span = sim.state().cell_size * (clamped - 1) as f64;
            let terrain = scene.add_terrain(cfg, terrain_mat);
            terrain.world_size = world_span;
        }

        let camera = FirstPersonCamera {
            position: Vec3::new(0.0, 420.0, 1400.0),
            yaw: 0.0,
            pitch: -0.35,
            fov_y: 58f64.to_radians(),
            near: 0.5,
            far: 12_000.0,
            ..FirstPersonCamera::default()
        };

        let mut view = TerrainView {
            sim,
            preset,
            seed,
            size: clamped,
            heights_f32: vec![0.0; n],
            flow_f32: vec![0.0; n],
            water_f32: vec![0.0; n],
            sediment_f32: vec![0.0; n],
            layers_u8: vec![0; n],
            lake_mask_u8: vec![0; n],
            river_mask_u8: vec![0; n],
            scene,
            camera,
            view_mode: TerrainViewMode::Fly,
            hour: 14.5,
            turbidity: 2.0,
            debug_rings: false,
            sun_elevation_deg: 40.0,
            transmittance_4km: [0.9, 0.85, 0.78],
            transmittance_10km_g: 0.72,
            buf: FrameBuf::new(),
            cmds: CommandBuffer::new(),
            readouts: [0.0; TERRAIN_READOUT_COUNT],
        };

        view.set_sky(10.0, 2.0);
        Look::realistic().apply_to_scene(&mut view.scene);
        view.sync_exports();
        view.reset_camera();
        Ok(view)
    }

    /// Resets the simulation back to its initial preset state and camera.
    pub fn reset(&mut self) {
        if let Ok(mut sim) = LandscapeSim::preset(self.preset, self.size, self.seed) {
            sim.refresh_masks();
            self.sim = sim;
            self.sync_exports();
            self.reset_camera();
        }
    }

    /// Steps geological evolution by `years` using stable implicit Braun–Willett
    /// substeps (`<= 25 000 yr` each so branching river networks and lake outlets
    /// incise smoothly while keeping browser frames responsive).
    pub fn step_geological(&mut self, years: f64) {
        if !years.is_finite() || years <= 0.0 {
            return;
        }
        let max_dt = 25_000.0;
        let steps = (float::floor(years / max_dt) as usize + 1).clamp(1, 80);
        self.sim.erode_years(years, steps);
        self.sim.refresh_masks();
        self.sync_exports();
        self.invalidate_clipmap();
    }

    /// Steps shallow-water virtual-pipe storm erosion by `seconds`.
    pub fn step_storm(&mut self, seconds: f64) {
        if !seconds.is_finite() || seconds <= 0.0 {
            return;
        }
        self.sim.step_storm(seconds);
        self.sim.refresh_masks();
        self.sync_exports();
        self.invalidate_clipmap();
    }

    /// Sets uniform tectonic uplift rate (`m/yr`).
    pub fn set_uplift(&mut self, uplift: f64) {
        if uplift.is_finite() {
            self.sim.params_mut().stream_power.uplift_rate = uplift.clamp(0.0, 0.05);
        }
    }

    /// Sets solar time (`hour` in `0..24`) and atmospheric `turbidity` (`1.7..=10`).
    pub fn set_sky(&mut self, hour: f64, turbidity: f64) {
        self.hour = hour.clamp(0.0, 23.99);
        self.turbidity = turbidity.clamp(1.7, 10.0);
        let sky = compute_terrain_sky(self.hour, self.turbidity);
        self.sun_elevation_deg = sky.sun_elevation_deg;
        self.transmittance_4km = sky.transmittance_4km;
        self.transmittance_10km_g = sky.transmittance_10km_g;
        self.scene.set_daylight(&sky.daylight);
        self.scene.ev100 = sky.ev100;
        self.scene.atmosphere = Some(sky.atmosphere);
    }

    /// Switches camera mode (`Walk` valley overlook vs `Fly` high aerial overview).
    pub fn set_view_mode(&mut self, mode: TerrainViewMode) {
        self.view_mode = mode;
        self.reset_camera();
    }

    /// Toggles clipmap ring debug colour overlay.
    pub fn set_debug_rings(&mut self, on: bool) {
        self.debug_rings = on;
        if let Some(t) = self.scene.terrain.as_mut() {
            t.debug_rings = on;
        }
    }

    /// Turns camera by `(d_yaw, d_pitch)` radians.
    pub fn look(&mut self, d_yaw: f64, d_pitch: f64) {
        self.camera.look(d_yaw, d_pitch);
    }

    /// Moves camera freely over the eroded landscape.
    pub fn move_camera(&mut self, forward: f64, strafe: f64, dt: f64) {
        let dt = dt.clamp(0.0, 0.1);
        if dt <= 0.0 {
            return;
        }
        let is_storm = self.preset == LandscapePreset::StormSlope;
        let speed = match (is_storm, self.view_mode) {
            (true, TerrainViewMode::Walk) => 22.0,
            (true, TerrainViewMode::Fly) => 70.0,
            (false, TerrainViewMode::Walk) => 48.0,
            (false, TerrainViewMode::Fly) => 220.0,
        };
        let delta = (self.camera.heading() * forward + self.camera.right() * strafe) * (speed * dt);
        self.camera.position += delta;
        let ground = self.ground_at(self.camera.position.x, self.camera.position.z);
        if self.camera.position.y < ground + 2.0 {
            self.camera.position.y = ground + 2.0;
        }
        self.sync_terrain_and_origin();
    }

    /// Places camera at a dramatic preset-appropriate overlook.
    pub fn reset_camera(&mut self) {
        let is_storm = self.preset == LandscapePreset::StormSlope;
        if is_storm {
            match self.view_mode {
                TerrainViewMode::Fly => {
                    self.camera.position = Vec3::new(0.0, 128.0, 185.0);
                    self.camera.yaw = 0.0;
                    self.camera.pitch = -0.45;
                }
                TerrainViewMode::Walk => {
                    let g = self.ground_at(0.0, 145.0);
                    self.camera.position = Vec3::new(0.0, g + 16.0, 145.0);
                    self.camera.yaw = 0.0;
                    self.camera.pitch = -0.05;
                }
            }
        } else {
            match self.view_mode {
                TerrainViewMode::Fly => {
                    self.camera.position = Vec3::new(0.0, 560.0, 1180.0);
                    self.camera.yaw = 0.0;
                    self.camera.pitch = -0.42;
                }
                TerrainViewMode::Walk => {
                    let g = self.ground_at(0.0, 820.0);
                    self.camera.position = Vec3::new(0.0, g + 34.0, 820.0);
                    self.camera.yaw = 0.0;
                    self.camera.pitch = -0.06;
                }
            }
        }
        self.sync_terrain_and_origin();
    }

    fn field(&self) -> ErodedClipmapField<'_> {
        let st = self.sim.state();
        let half_w = 0.5 * st.cell_size * (st.width - 1) as f64;
        let half_h = 0.5 * st.cell_size * (st.height - 1) as f64;
        ErodedClipmapField {
            width: st.width,
            height: st.height,
            cell_size: st.cell_size,
            origin_x: -half_w,
            origin_z: -half_h,
            heights: &st.heights,
            lake_depth: &st.lake_depth,
            water_depth: &st.water_depth,
            sediment: &st.sediment,
            layers: &self.layers_u8,
            river_mask: &self.river_mask_u8,
            lake_mask: &self.lake_mask_u8,
            is_storm: self.sim.params().mode == EvolutionMode::Storm,
        }
    }

    fn ground_at(&self, x: f64, z: f64) -> f64 {
        self.field().height_at(x, z)
    }

    fn invalidate_clipmap(&mut self) {
        if let Some(t) = self.scene.terrain.as_mut() {
            t.clipmap.invalidate();
        }
        self.buf.terrain_sent = None;
        self.sync_terrain_and_origin();
    }

    fn sync_terrain_and_origin(&mut self) {
        let eye = self.camera.eye();
        self.scene.floating_origin = Vec3::new(float::floor(eye.x), 0.0, float::floor(eye.z));
        let st = self.sim.state();
        let half_w = 0.5 * st.cell_size * (st.width - 1) as f64;
        let half_h = 0.5 * st.cell_size * (st.height - 1) as f64;
        let field = ErodedClipmapField {
            width: st.width,
            height: st.height,
            cell_size: st.cell_size,
            origin_x: -half_w,
            origin_z: -half_h,
            heights: &st.heights,
            lake_depth: &st.lake_depth,
            water_depth: &st.water_depth,
            sediment: &st.sediment,
            layers: &self.layers_u8,
            river_mask: &self.river_mask_u8,
            lake_mask: &self.lake_mask_u8,
            is_storm: self.sim.params().mode == EvolutionMode::Storm,
        };
        if let Some(t) = self.scene.terrain.as_mut() {
            t.clipmap.update(eye.x, eye.z, &field);
        }
    }

    fn sync_exports(&mut self) {
        let st = self.sim.state();
        let n = st.len();
        let cell_area = st.cell_size * st.cell_size;
        let max_flow = st
            .flow_mfd
            .iter()
            .copied()
            .fold(cell_area, f64::max)
            .max(cell_area * 2.0);
        let log_min = ln(cell_area * 12.0);
        let log_max = ln(max_flow).max(log_min + 1.0);
        let inv_log_span = 1.0 / (log_max - log_min);

        for i in 0..n {
            self.heights_f32[i] = st.heights[i] as f32;
            self.water_f32[i] = st.water_depth[i] as f32;
            self.sediment_f32[i] = st.sediment[i] as f32;
            self.layers_u8[i] = st.layer_index[i];

            let f_val = st.flow_mfd[i].max(st.flow_d8[i]);
            let river_t = if f_val > cell_area * 12.0 {
                ((ln(f_val) - log_min) * inv_log_span).clamp(0.0, 1.0)
            } else {
                0.0
            };
            self.flow_f32[i] = river_t as f32;
            self.river_mask_u8[i] = float::floor(river_t * 255.0 + 0.5).clamp(0.0, 255.0) as u8;

            let lake_d = st.lake_depth[i];
            self.lake_mask_u8[i] = if lake_d > 0.08 {
                let lt = (lake_d / 35.0).clamp(0.0, 1.0);
                float::floor(32.0 + lt * 223.0).clamp(1.0, 255.0) as u8
            } else {
                0
            };
        }
    }

    /// Encodes one WebGL2 clipmap frame and returns the word count.
    pub fn encode(&mut self, width: u32, height: u32) -> usize {
        self.sync_terrain_and_origin();
        encode_frame(
            &self.scene,
            &self.camera,
            width,
            height,
            &mut self.buf,
            &mut self.cmds,
        );
        self.update_readouts();
        self.cmds.words().len()
    }

    /// Updates the 18 live readout slots.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn update_readouts(&mut self) {
        let eye = self.camera.eye();
        let ground = self.ground_at(eye.x, eye.z);
        let st = self.sim.state();
        let (min_h, max_h) = st.elevation_range();
        let (channel_steepness_ks, expected_steepness_u_over_k) =
            compute_channel_steepness(&self.sim, CHANNEL_MIN_AREA_CELLS);
        let (rings, verts) = self
            .scene
            .terrain
            .as_ref()
            .map_or((0, 0), |t| (t.clipmap.levels.len(), t.drawn_vertex_count()));

        self.readouts = [
            eye.x,
            eye.y,
            eye.z,
            ground,
            self.hour,
            self.sun_elevation_deg,
            self.turbidity,
            self.transmittance_10km_g,
            self.transmittance_4km[0],
            self.transmittance_4km[1],
            self.transmittance_4km[2],
            rings as f64,
            verts as f64,
            st.elapsed_years,
            st.elapsed_storm_seconds,
            max_h - min_h,
            channel_steepness_ks,
            expected_steepness_u_over_k,
        ];
    }
}
