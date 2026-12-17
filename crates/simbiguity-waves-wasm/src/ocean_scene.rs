//! 3D ocean scene builder, floating maritime buoy dynamics, sea-spray
//! particles, `WeatherSim` wind coupling, and `simbiguity-sky` daylight /
//! aerial-perspective atmosphere for the open sea and lakes demo.

use std::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation};
use simbiguity_math::Vec3;
use simbiguity_render::{
    encode_frame, CommandBuffer, FlatHeightfield, FrameBuf, Instances, Look, Material, Mesh,
    NodeId, OrbitCamera, Scene, TextureId,
};
use simbiguity_waves::{
    OceanCascades, OceanParams, SpectrumKind, WaveError, DEFAULT_CASCADE_SIZES,
};
use simbiguity_weather::{Climate, WeatherSim};

pub use crate::ocean_buoy::FloatingBuoy;
use crate::ocean_buoy::{add_buoy_meshes, sync_buoy_nodes};
use crate::ocean_lighting::compute_sea_lighting;
pub use crate::ocean_lighting::water_body_color;
use crate::ocean_pack::{
    attach_ocean_layer, pack_ocean_textures, step_spray, SprayParticle, SPRAY_COUNT,
};

/// Resolution of each FFT cascade patch used for real-time 3D rendering.
pub const LIVE_OCEAN_RES: usize = 64;

/// Complete live 3D ocean world: 3-cascade FFT sea, floating buoy, sea spray,
/// `WeatherSim` wind coupling, `simbiguity-sky` daylight/atmosphere, and
/// `simbiguity-render` frame encoder.
pub struct OceanWorld {
    ocean: OceanCascades,
    wind_speed: f64,
    base_wind_speed: f64,
    wind_dir: f64,
    depth: f64,
    fetch: f64,
    hour: f64,
    seed: u64,
    use_weather_wind: bool,
    weather: Option<WeatherSim>,
    buoy: FloatingBuoy,
    spray: Vec<SprayParticle>,
    spray_rng: Rng,
    time: f64,
    camera: OrbitCamera,
    cam_target_y: f64,
    scene: Scene,
    buoy_nodes: [NodeId; 5],
    spray_instance_idx: usize,
    atlas_tex_id: TextureId,
    normal_tex_id: TextureId,
    mr_tex_id: TextureId,
    atlas_pixels: Vec<u8>,
    normal_pixels: Vec<u8>,
    mr_pixels: Vec<u8>,
    buf: FrameBuf,
    cmds: CommandBuffer,
}

fn build_ocean_cascades(
    wind_speed: f64,
    wind_dir: f64,
    fetch: f64,
    depth: f64,
    seed: u64,
) -> Result<OceanCascades, WaveError> {
    let chop = (0.78 + 0.048 * wind_speed).clamp(0.78, 1.50);
    let foam_thresh = (0.48 + 0.020 * wind_speed).clamp(0.48, 0.84);
    let params = OceanParams {
        wind_speed,
        wind_dir,
        fetch,
        depth,
        patch_size: DEFAULT_CASCADE_SIZES[0],
        resolution: LIVE_OCEAN_RES,
        seed,
        choppiness: chop,
        foam_threshold: foam_thresh,
        swell: 0.14,
        spectrum: SpectrumKind::Jonswap,
        k_min: 0.0,
        k_max: f64::INFINITY,
    };
    OceanCascades::new(params, DEFAULT_CASCADE_SIZES)
}

impl OceanWorld {
    /// Builds a new 3D ocean world.
    pub fn new(
        wind_speed: f64,
        depth: f64,
        fetch: f64,
        hour: f64,
        seed: u64,
    ) -> Result<OceanWorld, WaveError> {
        let wind_dir = 0.32;
        let ocean = build_ocean_cascades(wind_speed, wind_dir, fetch, depth, seed)?;
        let h0 = ocean.height_at(0.0, 0.0);
        let buoy = FloatingBuoy::new(h0);

        let mut scene = Scene::new();
        let tex = attach_ocean_layer(&mut scene, LIVE_OCEAN_RES, depth);
        let buoy_nodes = add_buoy_meshes(&mut scene);

        // Sea-spray droplets rendered with Program::Instanced.
        let spray_mesh = scene.add_mesh(Mesh::sphere(0.14, 5, 6));
        let spray_instance_idx = scene.instances.len();
        scene.instances.push(Instances {
            mesh: spray_mesh,
            material: Material::unlit([0.92, 0.96, 1.0]),
            scale: 1.0,
            offsets: Vec::new(),
        });

        let (daylight, atmosphere, ev100, clear) = compute_sea_lighting(hour, wind_speed);
        scene.set_daylight(&daylight);
        scene.atmosphere = Some(atmosphere);
        scene.ev100 = ev100;
        scene.clear = clear;
        Look::realistic().apply_to_scene(&mut scene);

        let mut climate = Climate::TEMPERATE_SPRING;
        climate.windiness = wind_speed.clamp(1.0, 20.0);
        let weather = WeatherSim::new(
            seed ^ 0x517c_c1b7_2722_0a95,
            climate,
            hour.clamp(0.0, 23.99),
        )
        .ok();

        let mut world = OceanWorld {
            ocean,
            wind_speed,
            base_wind_speed: wind_speed,
            wind_dir,
            depth,
            fetch,
            hour,
            seed,
            use_weather_wind: false,
            weather,
            buoy,
            spray: Vec::with_capacity(SPRAY_COUNT),
            spray_rng: Rng::new(seed.wrapping_add(77)),
            time: 0.0,
            camera: OrbitCamera {
                target: Vec3::new(0.0, 0.9, 0.0),
                yaw: 0.35,
                pitch: 0.18,
                distance: 15.0,
                fov_y: 52f64.to_radians(),
                near: 0.25,
                far: 6000.0,
                ..OrbitCamera::default()
            },
            cam_target_y: 0.9,
            scene,
            buoy_nodes,
            spray_instance_idx,
            atlas_tex_id: tex.atlas_tex_id,
            normal_tex_id: tex.normal_tex_id,
            mr_tex_id: tex.mr_tex_id,
            atlas_pixels: tex.atlas_pixels,
            normal_pixels: tex.normal_pixels,
            mr_pixels: tex.mr_pixels,
            buf: FrameBuf::new(),
            cmds: CommandBuffer::new(),
        };
        world.update_camera();
        sync_buoy_nodes(&mut world.scene, &world.buoy, &world.buoy_nodes);
        world.pack_ocean_textures();
        Ok(world)
    }

    /// Updates wind, depth, fetch and time of day, rebuilding the ocean spectrum when changed.
    pub fn set_params(
        &mut self,
        wind_speed: f64,
        depth: f64,
        fetch: f64,
        hour: f64,
    ) -> Result<(), WaveError> {
        let rebuild = (wind_speed - self.base_wind_speed).abs() > 1e-4
            || (depth - self.depth).abs() > 1e-4
            || (fetch - self.fetch).abs() > 1e-3;
        self.base_wind_speed = wind_speed;
        self.wind_speed = wind_speed;
        self.depth = depth;
        self.fetch = fetch;
        self.hour = hour.clamp(0.0, 23.99);

        if rebuild {
            self.ocean = build_ocean_cascades(
                self.wind_speed,
                self.wind_dir,
                self.fetch,
                self.depth,
                self.seed,
            )?;
            self.ocean.step(self.time);
            self.pack_ocean_textures();
        }
        let (daylight, atmosphere, ev100, clear) = compute_sea_lighting(self.hour, self.wind_speed);
        self.scene.set_daylight(&daylight);
        self.scene.atmosphere = Some(atmosphere);
        self.scene.ev100 = ev100;
        self.scene.clear = clear;
        if let Some(ol) = self.scene.ocean.as_mut() {
            ol.water_color = water_body_color(self.depth);
            ol.depth = self.depth as f32;
        }
        Ok(())
    }

    /// Toggles live wind-speed coupling from `simbiguity-weather::WeatherSim`.
    pub fn set_weather_wind(&mut self, enabled: bool) {
        self.use_weather_wind = enabled;
    }

    /// Sets orbit camera spherical coordinates around the floating buoy.
    pub fn set_camera(&mut self, yaw: f64, pitch: f64, distance: f64, target_y: f64) {
        self.camera.yaw = yaw;
        self.camera.pitch = pitch.clamp(0.03, 1.35);
        self.camera.distance = distance.clamp(4.0, 120.0);
        self.cam_target_y = target_y.clamp(-2.0, 20.0);
        self.update_camera();
    }

    fn update_camera(&mut self) {
        self.camera.target = Vec3::new(self.buoy.pos.x, self.cam_target_y, self.buoy.pos.z);
        let eye = self.camera.eye();
        if let Some(ol) = self.scene.ocean.as_mut() {
            ol.clipmap.update(eye.x, eye.z, &FlatHeightfield::default());
        }
    }

    /// Advances the ocean waves, floating buoy, spray droplets and weather by `dt` seconds.
    pub fn step(&mut self, dt: f64) {
        let dt = dt.clamp(0.0, 0.25);
        self.time += dt;

        if self.use_weather_wind && dt > 0.0 {
            if let Some(weather) = self.weather.as_mut() {
                weather.step(Seconds(dt));
                let wx_speed = weather.state().gust_speed.clamp(1.0, 22.0);
                if (wx_speed - self.wind_speed).abs() > 0.6 {
                    self.wind_speed = wx_speed;
                    if let Ok(rebuilt) = build_ocean_cascades(
                        self.wind_speed,
                        self.wind_dir,
                        self.fetch,
                        self.depth,
                        self.seed,
                    ) {
                        self.ocean = rebuilt;
                    }
                }
            }
        }

        self.ocean.step(self.time);
        self.buoy.step(&self.ocean, dt);
        step_spray(
            &mut self.spray,
            &mut self.spray_rng,
            &self.ocean,
            self.buoy.pos,
            self.wind_dir,
            self.wind_speed,
            dt,
            &mut self.scene,
            self.spray_instance_idx,
        );
        self.update_camera();
        sync_buoy_nodes(&mut self.scene, &self.buoy, &self.buoy_nodes);
        self.pack_ocean_textures();
    }

    fn pack_ocean_textures(&mut self) {
        pack_ocean_textures(
            &self.ocean,
            LIVE_OCEAN_RES,
            self.wind_speed,
            &mut self.scene,
            &mut self.atlas_pixels,
            &mut self.normal_pixels,
            &mut self.mr_pixels,
        );
    }

    /// Encodes the draw-command buffer for `width × height` pixels.
    pub fn encode(&mut self, width: u32, height: u32) -> usize {
        encode_frame(
            &self.scene,
            &self.camera,
            width,
            height,
            &mut self.buf,
            &mut self.cmds,
        );
        self.cmds.words().len()
    }

    /// Pointer to the last encoded command buffer words.
    pub fn cmd_ptr(&self) -> *const u32 {
        self.cmds.words().as_ptr()
    }

    /// Number of meshes in the scene.
    pub fn mesh_count(&self) -> usize {
        self.scene.meshes.len()
    }

    /// Returns mesh `i` if present.
    pub fn mesh(&self, i: usize) -> Option<&Mesh> {
        self.scene.meshes.get(i)
    }

    /// Ocean cascade atlas RGBA bytes (`3N × 2N`).
    pub fn atlas_pixels(&self) -> &[u8] {
        &self.atlas_pixels
    }

    /// Atlas width (`3N`).
    pub fn atlas_width(&self) -> u32 {
        (LIVE_OCEAN_RES * 3) as u32
    }

    /// Atlas height (`2N`).
    pub fn atlas_height(&self) -> u32 {
        (LIVE_OCEAN_RES * 2) as u32
    }

    /// Atlas texture id in the scene.
    pub fn atlas_texture_id(&self) -> u32 {
        self.atlas_tex_id.0
    }

    /// Detail normal texture id in the scene.
    pub fn normal_texture_id(&self) -> u32 {
        self.normal_tex_id.0
    }

    /// Detail metal-roughness texture id in the scene.
    pub fn mr_texture_id(&self) -> u32 {
        self.mr_tex_id.0
    }

    /// Detail normal map RGBA bytes (`N × N`).
    pub fn normal_pixels(&self) -> &[u8] {
        &self.normal_pixels
    }

    /// Detail metal-roughness ORM map RGBA bytes (`N × N`).
    pub fn mr_pixels(&self) -> &[u8] {
        &self.mr_pixels
    }

    /// Detail map width/height (`N`).
    pub fn detail_size(&self) -> u32 {
        LIVE_OCEAN_RES as u32
    }

    /// Surface height at `(x, z)` (m).
    pub fn height_at(&self, x: f64, z: f64) -> f64 {
        self.ocean.height_at(x, z)
    }

    /// Vertical surface velocity at `(x, z)` (m/s).
    pub fn velocity_y_at(&self, x: f64, z: f64) -> f64 {
        self.ocean.velocity_at(x, z).y
    }

    /// Measured significant wave height `H_s` (m).
    pub fn significant_height(&self) -> f64 {
        self.ocean.significant_wave_height()
    }

    /// Dominant spectral peak wavelength (m).
    pub fn dominant_wavelength(&self) -> f64 {
        self.ocean.dominant_wavelength()
    }

    /// Dominant spectral peak phase speed (m/s).
    pub fn phase_speed(&self) -> f64 {
        self.ocean.dominant_phase_speed()
    }

    /// Current floating buoy elevation (m).
    pub fn buoy_height(&self) -> f64 {
        self.buoy.pos.y
    }

    /// Current floating buoy tilt from vertical (degrees).
    pub fn buoy_tilt_deg(&self) -> f64 {
        self.buoy.tilt_deg()
    }

    /// Fraction of ocean surface carrying whitecap foam (`0..1`).
    pub fn foam_coverage(&self) -> f64 {
        self.ocean.foam_coverage()
    }

    /// Active wind speed (m/s), reflecting `WeatherSim` when coupled.
    pub fn wind_speed(&self) -> f64 {
        self.wind_speed
    }

    /// Read-only access to the live 3D ocean [`Scene`] (for realism scoring).
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Current orbit camera overlooking the ocean and floating buoy.
    pub fn camera(&self) -> OrbitCamera {
        self.camera
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `OceanWorld` parameter updates, camera/weather toggles, texture
    /// buffer dimensions, command encoding, and buoy/wave readouts directly.
    #[test]
    fn ocean_world_methods_and_textures() {
        let mut world = OceanWorld::new(9.0, 80.0, 250_000.0, 18.85, 42).expect("valid world");
        world.set_camera(1.1, 0.2, 14.0, 0.9);
        world.set_weather_wind(true);
        world.step(0.25);
        world.set_weather_wind(false);
        world
            .set_params(14.0, 60.0, 200_000.0, 14.0)
            .expect("valid params");
        world.step(0.25);

        assert!(world.mesh_count() >= 7);
        assert!(world.mesh(0).is_some());
        assert_eq!(world.atlas_width(), (LIVE_OCEAN_RES * 3) as u32);
        assert_eq!(world.atlas_height(), (LIVE_OCEAN_RES * 2) as u32);
        assert_eq!(
            world.atlas_pixels().len(),
            (world.atlas_width() * world.atlas_height() * 4) as usize
        );
        assert_eq!(world.detail_size(), LIVE_OCEAN_RES as u32);
        assert_eq!(
            world.normal_pixels().len(),
            LIVE_OCEAN_RES * LIVE_OCEAN_RES * 4
        );
        assert_eq!(world.mr_pixels().len(), LIVE_OCEAN_RES * LIVE_OCEAN_RES * 4);
        assert_ne!(world.atlas_texture_id(), world.normal_texture_id());
        assert_ne!(world.normal_texture_id(), world.mr_texture_id());

        assert!(world.encode(320, 200) > 0);
        assert!(!world.cmd_ptr().is_null());
        assert!(world.height_at(1.0, -2.0).is_finite());
        assert!(world.velocity_y_at(1.0, -2.0).is_finite());
        assert!(world.significant_height() > 1.5);
        assert!(world.dominant_wavelength() > 30.0);
        assert!(world.phase_speed() > 5.0);
        assert!(world.buoy_height().is_finite());
        assert!(world.buoy_tilt_deg() >= 0.0);
        assert!(world.foam_coverage() >= 0.0);
        assert!((world.wind_speed() - 14.0).abs() < 1e-9);
        assert!(world.scene().ocean.is_some());
        assert!(world.camera().distance > 0.0);
    }
}
