//! 3D PBR + volumetric cloud + spectral ocean hurricane scene composing
//! `simbiguity-hurricanes`, `simbiguity-weather`, and `simbiguity-render`.

use std::string::String;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_hurricanes::{HurricaneError, Storm, StormInput};
use simbiguity_math::float::sqrt;
use simbiguity_math::{Vec2, Vec3};
use simbiguity_render::camera::FirstPersonCamera;
use simbiguity_render::clouds::{CloudNoiseVolume, CLOUD_VOLUME_SIZE};
use simbiguity_render::{
    encode_frame, Atmosphere, CommandBuffer, FlatHeightfield, FrameBuf, Look, NodeId, OrbitCamera,
    Scene, TextureId,
};

use crate::coast_scene::{
    attach_coast_and_town, attach_lighting_and_clouds, make_eye_camera, make_orbit_camera,
    phys_to_scene_vec3,
};
use crate::coverage_texture::{bake_coverage_texture, CoverageResampleTable};
use crate::earth_coast::{attach_coast_ground, EarthCoastHeightfield};
use crate::ocean_textures::{attach_tropical_ocean, bake_ocean_textures, OceanWaveTables};
use crate::presets::{
    build_preset_params, enthalpy_disequilibrium, CameraMode, PresetKind, COAST_X_PHYS_M,
    TOWN_POS_PHYS_M,
};
use crate::readouts::format_readouts;
use crate::scene_sync::{sync_cloud_layer, sync_ocean_layer, sync_surge_node};

/// Deterministic seed for the 32³ Perlin–Worley volumetric cloud noise volume.
const HURRICANE_CLOUD_SEED: u64 = 0x4855_5252_4943_414E;

/// Render-space span of the `800 km` physical hurricane domain (`24 km`).
pub const SCENE_SPAN_M: f64 = 24_000.0;

/// Half of [`SCENE_SPAN_M`].
pub const SCENE_HALF_M: f64 = 0.5 * SCENE_SPAN_M;

/// Scale factor converting physical storm metres to render scene metres.
pub const SCENE_PER_PHYS: f64 = SCENE_SPAN_M / 800_000.0;

/// Resolution of the 2D hurricane cloud coverage texture (`128 × 128`).
pub const COVERAGE_TEX_SIZE: u32 = 128;

/// Running 3D hurricane showcase scene.
pub struct HurricaneView {
    /// Active preset scenario.
    pub preset: PresetKind,
    /// Active camera mode (`Orbit` or `Eye`).
    pub camera_mode: CameraMode,
    /// Underlying hurricane physics simulation.
    pub storm: Storm,
    /// Sea-surface temperature (`°C`).
    pub sst_c: f64,
    /// Tropopause outflow temperature (`°C`).
    pub outflow_c: f64,
    /// Whether the user has triggered "Steer ashore".
    pub landfall_steered: bool,
    /// 3D PBR + Ocean + Volumetric Clouds scene.
    pub scene: Scene,
    /// Orbital overview camera.
    pub orbit_camera: OrbitCamera,
    /// Inside-the-eye stadium camera.
    pub eye_camera: FirstPersonCamera,
    /// Deterministic 3D Perlin–Worley cloud noise volume.
    pub cloud_volume: CloudNoiseVolume,
    coverage_tex: TextureId,
    ocean_atlas_tex: TextureId,
    ocean_normal_tex: TextureId,
    ocean_mr_tex: TextureId,
    ocean_tables: OceanWaveTables,
    coverage_table: CoverageResampleTable,
    last_ocean_key: Option<(u64, u64)>,
    coverage_dirty: bool,
    surge_node: NodeId,
    orbit_atmosphere: Atmosphere,
    frame_index: u32,
    mesh_version: u32,
    texture_version: u32,
    time_s: f64,
    buf: FrameBuf,
    out: CommandBuffer,
    text: String,
}

impl HurricaneView {
    /// Constructs a new 3D hurricane scene for `preset`.
    pub fn new(preset: PresetKind) -> Result<Self, HurricaneError> {
        let (config, env, sst_c, outflow_c, seed) = build_preset_params(preset);
        let storm = Storm::new(config, env, seed)?;

        let mut scene = Scene::new();
        Look::realistic().apply_to_scene(&mut scene);
        scene.probes = None;
        scene.shadows.clear();
        scene.post.taa = true;
        scene.post.bloom = 0.24;
        scene.clear = [0.0, 0.0, 0.0, 0.0];

        // Register 4x2 terrain material atlas on texture IDs 0, 1, 2 first.
        attach_coast_ground(&mut scene, storm.state().lat_deg);
        let (ocean_atlas_tex, ocean_normal_tex, ocean_mr_tex) = attach_tropical_ocean(&mut scene);
        let surge_node = attach_coast_and_town(&mut scene);
        let (coverage_tex, orbit_atmosphere) = attach_lighting_and_clouds(&mut scene);

        let cloud_volume = CloudNoiseVolume::generate(HURRICANE_CLOUD_SEED, CLOUD_VOLUME_SIZE);
        let camera_mode = preset.default_camera_mode();
        scene.atmosphere = match camera_mode {
            CameraMode::Orbit => Some(orbit_atmosphere),
            CameraMode::Eye => None,
        };
        let center_scene = phys_to_scene_vec3(storm.state().center_m, 0.0);

        let (gw, gh) = storm.grid_dims();
        let mut view = Self {
            preset,
            camera_mode,
            storm,
            sst_c,
            outflow_c,
            landfall_steered: preset == PresetKind::Landfall,
            scene,
            orbit_camera: make_orbit_camera(preset, center_scene),
            eye_camera: make_eye_camera(center_scene),
            cloud_volume,
            coverage_tex,
            ocean_atlas_tex,
            ocean_normal_tex,
            ocean_mr_tex,
            ocean_tables: OceanWaveTables::new(),
            coverage_table: CoverageResampleTable::new(gw, gh),
            last_ocean_key: None,
            coverage_dirty: true,
            surge_node,
            orbit_atmosphere,
            frame_index: 0,
            mesh_version: 1,
            texture_version: 1,
            time_s: 0.0,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
            text: String::with_capacity(4096),
        };
        view.sync_visuals();
        Ok(view)
    }

    /// Resets the view to a different [`PresetKind`], keeping GPU resource ids
    /// intact so the JS executor only re-uploads updated textures.
    pub fn set_preset(&mut self, preset: PresetKind) -> Result<(), HurricaneError> {
        let (config, env, sst_c, outflow_c, seed) = build_preset_params(preset);
        self.storm = Storm::new(config, env, seed)?;
        self.preset = preset;
        self.sst_c = sst_c;
        self.outflow_c = outflow_c;
        self.landfall_steered = preset == PresetKind::Landfall;
        self.camera_mode = preset.default_camera_mode();
        self.scene.atmosphere = match self.camera_mode {
            CameraMode::Orbit => Some(self.orbit_atmosphere),
            CameraMode::Eye => None,
        };
        if let Some(t) = self.scene.terrain.as_mut() {
            let hf = EarthCoastHeightfield {
                lat_deg: self.storm.state().lat_deg,
            };
            let cx = COAST_X_PHYS_M * SCENE_PER_PHYS + 1_600.0;
            t.clipmap.invalidate();
            t.clipmap.update_layered(cx, 0.0, &hf);
        }
        self.buf.terrain_sent = None;
        self.time_s = 0.0;
        let center_scene = phys_to_scene_vec3(self.storm.state().center_m, 0.0);
        self.orbit_camera = make_orbit_camera(preset, center_scene);
        self.eye_camera = make_eye_camera(center_scene);
        self.buf.taa.reset();
        self.last_ocean_key = None;
        self.coverage_dirty = true;
        self.sync_visuals();
        Ok(())
    }

    /// Advances the storm simulation by `hours` simulated hours (sub-stepped in
    /// `<= 1 h` increments for smooth landfall and PI relaxation).
    pub fn step_hours(&mut self, hours: f64) -> Result<(), HurricaneError> {
        self.step_storm_only(hours)?;
        self.sync_cameras_to_eye();
        self.sync_visuals();
        Ok(())
    }

    pub(crate) fn step_storm_only(&mut self, hours: f64) -> Result<(), HurricaneError> {
        if !hours.is_finite() || hours <= 0.0 {
            return Err(HurricaneError::InvalidParameter {
                name: "hours",
                value: hours,
            });
        }
        let mut remaining = hours.min(168.0);
        while remaining > 1e-6 {
            let chunk = remaining.min(1.0);
            let over_land = self.storm.state().center_m.x >= COAST_X_PHYS_M;
            if over_land != self.storm.environment().over_land {
                self.storm.apply(StormInput::SetOverLand(over_land));
            }
            self.storm.try_step(Seconds(chunk * 3600.0))?;
            let c = self.storm.state().center_m;
            let clamped = Vec2::new(
                c.x.clamp(-300_000.0, 290_000.0),
                c.y.clamp(-240_000.0, 240_000.0),
            );
            if clamped != c {
                self.storm.apply(StormInput::SetCenter(clamped));
            }
            self.time_s += chunk * 12.0;
            remaining -= chunk;
        }
        self.coverage_dirty = true;
        Ok(())
    }

    /// Updates sea-surface temperature (`°C`) and recomputes air–sea enthalpy
    /// disequilibrium via `simbiguity-weather`.
    pub fn set_sst(&mut self, sst_c: f64) -> Result<(), HurricaneError> {
        if !sst_c.is_finite() || !(18.0..=36.0).contains(&sst_c) {
            return Err(HurricaneError::InvalidParameter {
                name: "sst_c",
                value: sst_c,
            });
        }
        self.sst_c = sst_c;
        self.apply_thermo_env();
        Ok(())
    }

    /// Updates tropopause outflow temperature (`°C`).
    pub fn set_outflow(&mut self, outflow_c: f64) -> Result<(), HurricaneError> {
        if !outflow_c.is_finite() || !(-95.0..=-20.0).contains(&outflow_c) {
            return Err(HurricaneError::InvalidParameter {
                name: "outflow_c",
                value: outflow_c,
            });
        }
        self.outflow_c = outflow_c;
        self.apply_thermo_env();
        Ok(())
    }

    /// Updates storm latitude (`-60..=60°`), flipping hemisphere spin across the
    /// equator and suppressing spin-up at `0°`.
    pub fn set_latitude(&mut self, lat_deg: f64) -> Result<(), HurricaneError> {
        if !lat_deg.is_finite() || !(-60.0..=60.0).contains(&lat_deg) {
            return Err(HurricaneError::InvalidParameter {
                name: "lat_deg",
                value: lat_deg,
            });
        }
        self.storm.apply(StormInput::SetLatitude(lat_deg));
        if let Some(t) = self.scene.terrain.as_mut() {
            let hf = EarthCoastHeightfield { lat_deg };
            let cx = COAST_X_PHYS_M * SCENE_PER_PHYS + 1_600.0;
            t.clipmap.invalidate();
            t.clipmap.update_layered(cx, 0.0, &hf);
        }
        self.buf.terrain_sent = None;
        self.coverage_dirty = true;
        self.sync_visuals();
        Ok(())
    }

    /// Sets storm steering translation velocity `(steer_x_m_s, steer_y_m_s)`.
    pub fn set_track(&mut self, steer_x_m_s: f64, steer_y_m_s: f64) -> Result<(), HurricaneError> {
        if !steer_x_m_s.is_finite() || !steer_y_m_s.is_finite() {
            return Err(HurricaneError::InvalidParameter {
                name: "steering_m_s",
                value: steer_x_m_s,
            });
        }
        self.storm
            .apply(StormInput::SetSteering(Vec2::new(steer_x_m_s, steer_y_m_s)));
        self.coverage_dirty = true;
        self.sync_visuals();
        Ok(())
    }

    /// Triggers or cancels "Steer ashore": aims the storm directly toward the
    /// eastern coastline so the right-front eyewall sweeps over the coastal town.
    pub fn set_landfall(&mut self, enable: bool) {
        self.landfall_steered = enable;
        if enable {
            let target_y = if self.storm.state().lat_deg >= 0.0 {
                TOWN_POS_PHYS_M.y - self.storm.state().rmax_m * 0.95
            } else {
                TOWN_POS_PHYS_M.y + self.storm.state().rmax_m * 0.95
            };
            let c = self.storm.state().center_m;
            let dx = (COAST_X_PHYS_M + 100_000.0 - c.x).max(40_000.0);
            let dy = target_y - c.y;
            let dist = sqrt(dx * dx + dy * dy).max(1.0);
            let speed = 7.5;
            self.storm.apply(StormInput::SetSteering(Vec2::new(
                speed * dx / dist,
                speed * dy / dist,
            )));
            if c.x < 40_000.0 {
                self.storm
                    .apply(StormInput::SetCenter(Vec2::new(50_000.0, target_y * 0.6)));
            }
        } else {
            self.storm.apply(StormInput::SetOverLand(false));
            self.storm
                .apply(StormInput::SetCenter(Vec2::new(-55_000.0, 0.0)));
            self.storm
                .apply(StormInput::SetSteering(Vec2::new(4.5, 0.5)));
        }
        self.coverage_dirty = true;
        self.sync_cameras_to_eye();
        self.sync_visuals();
    }

    /// Switches between [`CameraMode::Orbit`] and [`CameraMode::Eye`].
    pub fn set_camera_mode(&mut self, mode: CameraMode) {
        if self.camera_mode != mode {
            self.camera_mode = mode;
            self.scene.atmosphere = match mode {
                CameraMode::Orbit => Some(self.orbit_atmosphere),
                CameraMode::Eye => None,
            };
            self.sync_cameras_to_eye();
            self.buf.taa.reset();
            self.refresh_readouts();
        }
    }

    /// Orbits or pans the active camera by `(d_yaw, d_pitch)` radians.
    pub fn orbit(&mut self, d_yaw: f64, d_pitch: f64) {
        match self.camera_mode {
            CameraMode::Orbit => self.orbit_camera.orbit(d_yaw, d_pitch),
            CameraMode::Eye => {
                self.eye_camera.yaw += d_yaw;
                self.eye_camera.pitch = (self.eye_camera.pitch - d_pitch).clamp(-0.35, 1.35);
            }
        }
    }

    /// Zooms the orbital camera (or adjusts altitude slightly in eye mode).
    pub fn zoom(&mut self, factor: f64) {
        match self.camera_mode {
            CameraMode::Orbit => self.orbit_camera.zoom(factor),
            CameraMode::Eye => {
                let y = (self.eye_camera.position.y * factor).clamp(520.0, 1950.0);
                self.eye_camera.position.y = y;
            }
        }
    }

    /// Encodes one WebGL2 draw-command buffer frame for viewport `width × height`.
    pub fn encode(&mut self, width: u32, height: u32) -> usize {
        self.frame_index = self.frame_index.wrapping_add(1);
        if let Some(clouds) = self.scene.clouds.as_mut() {
            clouds.frame_index = self.frame_index;
            clouds.time_s = self.time_s;
        }
        let eye_pos = match self.camera_mode {
            CameraMode::Orbit => self.orbit_camera.eye(),
            CameraMode::Eye => self.eye_camera.eye(),
        };
        if let Some(ocean) = self.scene.ocean.as_mut() {
            ocean
                .clipmap
                .update(eye_pos.x, eye_pos.z, &FlatHeightfield::default());
        }
        match self.camera_mode {
            CameraMode::Orbit => encode_frame(
                &self.scene,
                &self.orbit_camera,
                width.max(1),
                height.max(1),
                &mut self.buf,
                &mut self.out,
            ),
            CameraMode::Eye => encode_frame(
                &self.scene,
                &self.eye_camera,
                width.max(1),
                height.max(1),
                &mut self.buf,
                &mut self.out,
            ),
        }
        self.out.words().len()
    }

    /// Pointer to encoded draw-command buffer words.
    pub fn commands_ptr(&self) -> *const u32 {
        self.out.words().as_ptr()
    }

    /// Pointer to UTF-8 JSON readout text.
    pub fn text_ptr(&self) -> *const u8 {
        self.text.as_ptr()
    }

    /// Byte length of UTF-8 JSON readout text.
    pub fn text_len(&self) -> usize {
        self.text.len()
    }

    /// Revision counter incremented when static meshes change.
    pub fn mesh_version(&self) -> u32 {
        self.mesh_version
    }

    /// Revision counter incremented whenever cloud coverage or ocean wave
    /// textures are rebaked.
    pub fn texture_version(&self) -> u32 {
        self.texture_version
    }

    /// Bit-exact 64-bit fingerprint of the underlying hurricane simulation.
    pub fn fingerprint(&self) -> u64 {
        self.storm.fingerprint()
    }

    fn apply_thermo_env(&mut self) {
        let mut env = *self.storm.environment();
        env.sst_k = self.sst_c + 273.15;
        env.outflow_k = self.outflow_c + 273.15;
        env.enthalpy_disequilibrium_j_kg = enthalpy_disequilibrium(self.sst_c, 1000.0);
        self.storm.apply(StormInput::SetEnvironment(env));
        self.coverage_dirty = true;
        self.sync_visuals();
    }

    pub(crate) fn sync_cameras_to_eye(&mut self) {
        let c = phys_to_scene_vec3(self.storm.state().center_m, 0.0);
        self.eye_camera.position = Vec3::new(c.x + 260.0, self.eye_camera.position.y, c.z - 200.0);
        let target_x = if self.landfall_steered {
            0.60 * c.x + 0.40 * (COAST_X_PHYS_M * SCENE_PER_PHYS)
        } else {
            c.x + 600.0
        };
        self.orbit_camera.target = Vec3::new(target_x, 500.0, c.z);
    }

    pub(crate) fn sync_textures_and_scene(&mut self) {
        let mut textures_changed = false;
        if self.coverage_dirty {
            bake_coverage_texture(
                &mut self.scene,
                self.coverage_tex,
                &self.storm,
                &mut self.coverage_table,
            );
            self.coverage_dirty = false;
            textures_changed = true;
        }
        let ocean_key = (self.storm.state().vmax_m_s.to_bits(), self.time_s.to_bits());
        if self.last_ocean_key != Some(ocean_key) {
            bake_ocean_textures(
                &mut self.scene,
                self.ocean_atlas_tex,
                self.ocean_normal_tex,
                self.ocean_mr_tex,
                self.storm.state().vmax_m_s,
                self.time_s,
                &self.ocean_tables,
            );
            self.last_ocean_key = Some(ocean_key);
            textures_changed = true;
        }

        let vmax = self.storm.state().vmax_m_s;
        sync_ocean_layer(&mut self.scene, vmax, self.sst_c);
        sync_surge_node(&mut self.scene, &self.storm, self.surge_node);
        sync_cloud_layer(&mut self.scene, vmax);

        if textures_changed {
            self.texture_version = self.texture_version.wrapping_add(1).max(1);
        }
    }

    pub(crate) fn sync_visuals(&mut self) {
        self.sync_textures_and_scene();
        self.refresh_readouts();
    }

    pub(crate) fn refresh_readouts(&mut self) {
        format_readouts(
            self.preset,
            self.camera_mode,
            &self.storm,
            self.sst_c,
            self.outflow_c,
            self.landfall_steered,
            &mut self.text,
        );
    }
}
