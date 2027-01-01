//! 3D ocean scene builder, floating maritime buoy dynamics, sea-spray
//! particles, `WeatherSim` wind coupling, and `simbiguity-sky` daylight /
//! aerial-perspective atmosphere for the open sea and lakes demo.

use std::boxed::Box;
use std::sync::Arc;
use std::vec::Vec;

use simbiguity_core::parallel::Executor;
use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_math::Vec3;
use simbiguity_render::{
    CommandBuffer, FlatHeightfield, FrameBuf, Instances, Look, NodeId, OceanFoamField,
    OceanSprayField, OrbitCamera, Scene, TextureId,
};
use simbiguity_waves::{OceanCascades4F32, WaveError};
use simbiguity_weather::{Climate, WeatherSim};

pub use crate::ocean_buoy::FloatingBuoy;
use crate::ocean_buoy::{add_buoy_meshes, make_catalog_mat, make_sphere, sync_buoy_nodes};
use crate::ocean_layer::{attach_ocean_layer, build_ocean_cascades, SPRAY_COUNT};
pub use crate::ocean_lighting::water_body_color;
use crate::ocean_lighting::{build_sea_sky_ibl, compute_sea_lighting, sea_sky_ibl_key};
use crate::ocean_pack::pack_ocean_textures;
use crate::ocean_shore::{add_shore_beach_node, sync_shore_beach_node};

/// Resolution of each FFT cascade patch used for real-time 3D rendering (`>= 128`).
pub const LIVE_OCEAN_RES: usize = 128;

/// Number of spectral FFT cascades spanning ~50 cm ripples to 500 m swell.
pub const LIVE_OCEAN_CASCADES: usize = 4;

/// Complete live 3D ocean world: 4-cascade half-float FFT sea, persistent foam
/// and wind-driven spray, floating buoy, optional coastal beach shoaling,
/// `WeatherSim` wind coupling, prefiltered `SkyIbl` + `simbiguity-sky` daylight,
/// and `simbiguity-render` frame encoder.
pub struct OceanWorld {
    pub(crate) ocean: Box<OceanCascades4F32>,
    pub(crate) foam_fields: Vec<OceanFoamField>,
    pub(crate) wind_speed: f64,
    base_wind_speed: f64,
    wind_dir: f64,
    depth: f64,
    fetch: f64,
    hour: f64,
    seed: u64,
    shore_slope: f64,
    shore_z: f64,
    use_weather_wind: bool,
    weather: Option<WeatherSim>,
    pub(crate) buoy: FloatingBuoy,
    pub(crate) spray: OceanSprayField,
    time: f64,
    pub(crate) camera: OrbitCamera,
    cam_target_y: f64,
    pub(crate) scene: Scene,
    buoy_nodes: [NodeId; 5],
    beach_node: NodeId,
    spray_instance_idx: usize,
    pub(crate) atlas_tex_id: TextureId,
    pub(crate) normal_tex_id: TextureId,
    pub(crate) mr_tex_id: TextureId,
    pub(crate) foam_tex_id: TextureId,
    pub(crate) atlas_f16: Vec<u16>,
    pub(crate) normal_pixels: Vec<u8>,
    pub(crate) mr_pixels: Vec<u8>,
    sky_ibl_key: u64,
    sky_ibl_version: u64,
    pub(crate) buf: FrameBuf,
    pub(crate) cmds: CommandBuffer,
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn sample_total_foam_4f32(ocean: &OceanCascades4F32, x: f64, z: f64) -> f64 {
    let mut sum = 0.0;
    for c in ocean.cascades().as_slice() {
        sum += c.foam_at(x, z);
    }
    sum
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn replace_ocean_cascades(dst: &mut Box<OceanCascades4F32>, mut next: OceanCascades4F32) {
    if let Some(exec) = dst.executor() {
        next.set_executor(exec);
    }
    **dst = next;
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn init_sea_weather(seed: u64, wind_speed: f64, hour: f64) -> Option<WeatherSim> {
    let mut climate = Climate::TEMPERATE_SPRING;
    climate.windiness = wind_speed.clamp(1.0, 20.0);
    WeatherSim::new(
        seed ^ 0x517c_c1b7_2722_0a95,
        climate,
        hour.clamp(0.0, 23.99),
    )
    .ok()
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn apply_sea_look(scene: &mut Scene) {
    Look::realistic().apply_to_scene(scene);
}

impl OceanWorld {
    /// Builds a new 3D ocean world.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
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
        let tex = attach_ocean_layer(&mut scene, LIVE_OCEAN_RES, depth, wind_speed, wind_dir);
        let buoy_nodes = add_buoy_meshes(&mut scene);
        let beach_node = add_shore_beach_node(&mut scene);

        // Fine spindrift sea-spray droplets rendered with Program::Instanced.
        let spray_mesh = scene.add_mesh(make_sphere(0.048, 4, 5));
        let spray_instance_idx = scene.instances.len();
        scene.instances.push(Instances {
            mesh: spray_mesh,
            material: make_catalog_mat("porcelain", Some([0.88, 0.93, 0.97]), 0.95, 6),
            scale: 1.0,
            offsets: Vec::new(),
        });

        let weather = init_sea_weather(seed, wind_speed, hour);

        let mut foam_fields = Vec::with_capacity(LIVE_OCEAN_CASCADES);
        for _ in 0..LIVE_OCEAN_CASCADES {
            foam_fields.push(OceanFoamField::new(LIVE_OCEAN_RES));
        }

        let mut world = OceanWorld {
            ocean: Box::new(ocean),
            foam_fields,
            wind_speed,
            base_wind_speed: wind_speed,
            wind_dir,
            depth,
            fetch,
            hour,
            seed,
            shore_slope: 0.0,
            shore_z: 0.0,
            use_weather_wind: false,
            weather,
            buoy,
            spray: OceanSprayField::new(SPRAY_COUNT, seed.wrapping_add(77)),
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
            beach_node,
            spray_instance_idx,
            atlas_tex_id: tex.atlas_tex_id,
            normal_tex_id: tex.normal_tex_id,
            mr_tex_id: tex.mr_tex_id,
            foam_tex_id: tex.foam_tex_id,
            atlas_f16: tex.atlas_f16,
            normal_pixels: tex.normal_pixels,
            mr_pixels: tex.mr_pixels,
            sky_ibl_key: u64::MAX,
            sky_ibl_version: 0,
            buf: FrameBuf::new(),
            cmds: CommandBuffer::new(),
        };
        world.apply_sea_lighting();
        apply_sea_look(&mut world.scene);
        world.update_camera();
        sync_buoy_nodes(&mut world.scene, &world.buoy, &world.buoy_nodes);
        world.pack_ocean_textures(0.0);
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
            let rebuilt = build_ocean_cascades(
                self.wind_speed,
                self.wind_dir,
                self.fetch,
                self.depth,
                self.seed,
            )?;
            replace_ocean_cascades(&mut self.ocean, rebuilt);
            for f in &mut self.foam_fields {
                f.reset();
            }
            self.ocean.step(self.time);
            self.pack_ocean_textures(0.0);
        }
        self.apply_sea_lighting();
        if let Some(ol) = self.scene.ocean.as_mut() {
            ol.water_color = water_body_color(self.depth);
            ol.depth = self.depth as f32;
        }
        Ok(())
    }

    /// Enables (`slope > 0`) or disables (`slope <= 0`) a gently sloping
    /// coastal sandy beach and spatially varying Beer–Lambert turquoise shoaling.
    pub fn set_shore(&mut self, slope: f64, shore_z: f64) {
        self.shore_slope = if slope.is_finite() && slope > 0.0 {
            slope.clamp(0.01, 0.35)
        } else {
            0.0
        };
        self.shore_z = if shore_z.is_finite() { shore_z } else { 0.0 };
        sync_shore_beach_node(
            &mut self.scene,
            self.beach_node,
            self.shore_slope,
            self.shore_z,
        );
        if let Some(ol) = self.scene.ocean.as_mut() {
            ol.detail.shore_slope = self.shore_slope as f32;
            ol.detail.shore_z = self.shore_z as f32;
        }
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn apply_sea_lighting(&mut self) {
        let (daylight, atmosphere, ev100, clear) = compute_sea_lighting(self.hour, self.wind_speed);
        self.scene.set_daylight(&daylight);
        self.scene.atmosphere = Some(atmosphere);
        self.scene.ev100 = ev100;
        self.scene.clear = clear;

        let key = sea_sky_ibl_key(self.hour, self.wind_speed);
        if key != self.sky_ibl_key || self.scene.sky_ibl.is_none() {
            self.sky_ibl_key = key;
            self.sky_ibl_version = self.sky_ibl_version.wrapping_add(1).max(1);
            self.scene.sky_ibl = Some(build_sea_sky_ibl(
                self.hour,
                self.wind_speed,
                &daylight,
                self.sky_ibl_version,
            ));
        }
    }

    /// Attaches a parallel [`Executor`] to the four ocean wave cascades.
    pub fn set_executor(&mut self, executor: Arc<dyn Executor>) {
        self.ocean.set_executor(executor);
    }

    /// Reverts the four ocean wave cascades back to single-threaded execution.
    pub fn clear_executor(&mut self) {
        self.ocean.clear_executor();
    }

    /// Active thread count configured on the ocean cascades (`1` when serial).
    pub fn threads(&self) -> usize {
        self.ocean.threads()
    }

    /// Deterministic 64-bit FNV-1a fingerprint of the ocean surface cascades
    /// (displacement, normals, foam) and floating buoy state.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn fingerprint(&self) -> u64 {
        let mut fp = Fingerprint::new();
        fp.f64(self.time);
        for c in self.ocean.cascades().as_slice() {
            fp.f32s(c.dx())
                .f32s(c.height())
                .f32s(c.dz())
                .f32s(c.norm_x())
                .f32s(c.norm_y())
                .f32s(c.norm_z())
                .f32s(c.foam());
        }
        fp.f64(self.buoy.pos.x)
            .f64(self.buoy.pos.y)
            .f64(self.buoy.pos.z)
            .f64(self.buoy.tilt_deg());
        fp.finish()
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
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn step(&mut self, dt: f64) {
        let dt = dt.clamp(0.0, 0.25);
        self.time += dt;

        if self.use_weather_wind && dt > 0.0 {
            self.step_weather_wind(dt);
        }

        self.ocean.step(self.time);
        self.buoy.step_4f32(&self.ocean, dt);
        if let Some(inst) = self.scene.instances.get_mut(self.spray_instance_idx) {
            let ocean = &self.ocean;
            self.spray.step(
                [self.buoy.pos.x, self.buoy.pos.z],
                self.wind_dir,
                self.wind_speed,
                dt,
                |x, z| sample_total_foam_4f32(ocean, x, z),
                |x, z| ocean.height_at(x, z),
                &mut inst.offsets,
            );
        }
        self.update_camera();
        sync_buoy_nodes(&mut self.scene, &self.buoy, &self.buoy_nodes);
        self.pack_ocean_textures(dt);
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn step_weather_wind(&mut self, dt: f64) {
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
                    replace_ocean_cascades(&mut self.ocean, rebuilt);
                }
                self.apply_sea_lighting();
            }
        }
    }

    fn pack_ocean_textures(&mut self, dt: f64) {
        pack_ocean_textures(
            &self.ocean,
            &mut self.foam_fields,
            LIVE_OCEAN_RES,
            self.wind_speed,
            self.wind_dir,
            self.time,
            dt,
            &mut self.scene,
            &mut self.atlas_f16,
            &mut self.normal_pixels,
            &mut self.mr_pixels,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocean_layer::FOAM_TEX_SIZE;
    use simbiguity_core::parallel::ThreadPool;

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
        assert_eq!(
            world.atlas_width(),
            (LIVE_OCEAN_RES * LIVE_OCEAN_CASCADES) as u32
        );
        assert_eq!(world.atlas_height(), (LIVE_OCEAN_RES * 2) as u32);
        assert_eq!(
            world.atlas_f16().len(),
            (world.atlas_width() * world.atlas_height() * 4) as usize
        );
        assert_eq!(world.detail_size(), LIVE_OCEAN_RES as u32);
        assert!(world.detail_size() >= 128);
        assert_eq!(world.cascade_count(), 4);
        assert_eq!(world.foam_size(), FOAM_TEX_SIZE);
        assert_eq!(
            world.foam_pixels().len(),
            (FOAM_TEX_SIZE * FOAM_TEX_SIZE * 4) as usize
        );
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

    /// Plan acceptance test (`ocean_cascade_resolution >= 128`): verifies the
    /// live ocean uses 4 half-float cascades at >= 128² resolution, enables
    /// coastal beach shoaling via `set_shore`, and emits spray in gale winds.
    #[test]
    fn ocean_cascade_resolution() {
        const {
            assert!(LIVE_OCEAN_RES >= 128);
        }
        let mut calm = OceanWorld::new(2.8, 100.0, 300_000.0, 19.05, 42).expect("calm sea");
        assert!(calm.detail_size() >= 128);
        assert_eq!(calm.cascade_count(), 4);
        assert_eq!(calm.atlas_width(), calm.detail_size() * 4);
        assert_eq!(calm.atlas_height(), calm.detail_size() * 2);
        assert_eq!(
            calm.atlas_f16().len(),
            (calm.atlas_width() * calm.atlas_height() * 4) as usize
        );
        assert_ne!(calm.foam_texture_id(), calm.atlas_texture_id());
        assert_eq!(calm.foam_size(), 256);
        assert_eq!(calm.foam_pixels().len(), 256 * 256 * 4);
        let ol = calm.scene().ocean.as_ref().expect("ocean layer");
        assert!(ol.detail.float_atlas);
        assert!(ol.detail.has_foam_texture);
        assert!(ol.detail.cascade4_size > 0.0);
        calm.step(0.25);
        assert_eq!(
            calm.spray_count(),
            0,
            "calm sea should emit zero gale spray"
        );

        calm.set_shore(0.068, -9.5);
        let ol_shore = calm.scene().ocean.as_ref().expect("ocean layer");
        assert!((ol_shore.detail.shore_slope - 0.068).abs() < 1e-5);
        assert!((ol_shore.detail.shore_z - (-9.5)).abs() < 1e-5);

        let mut gale = OceanWorld::new(16.0, 100.0, 300_000.0, 14.5, 42).expect("gale sea");
        for _ in 0..8 {
            gale.step(0.25);
        }
        assert!(
            gale.spray_count() > 0,
            "Force-7 gale must emit wind-driven spray"
        );
    }

    /// Verifies `OceanWorld` produces bit-identical `fingerprint()`, half-float
    /// atlas, and detail maps on a 4-thread `ThreadPool` vs serial, and preserves
    /// its executor across `set_params` cascade rebuilds.
    #[test]
    fn ocean_world_parallel_matches_serial_and_preserves_executor_on_rebuild() {
        let mut serial = OceanWorld::new(9.0, 80.0, 250_000.0, 18.85, 42).expect("serial world");
        let mut pooled = OceanWorld::new(9.0, 80.0, 250_000.0, 18.85, 42).expect("pooled world");
        pooled.set_executor(Arc::new(ThreadPool::with_min_work(4, 0)) as Arc<dyn Executor>);
        assert_eq!(pooled.threads(), 4);

        for _ in 0..6 {
            serial.step(1.0 / 60.0);
            pooled.step(1.0 / 60.0);
        }
        assert_eq!(serial.fingerprint(), pooled.fingerprint());
        assert_eq!(serial.atlas_f16(), pooled.atlas_f16());
        assert_eq!(serial.normal_pixels(), pooled.normal_pixels());
        assert_eq!(serial.mr_pixels(), pooled.mr_pixels());

        // Rebuilding cascades via set_params must preserve the attached executor.
        serial
            .set_params(14.5, 60.0, 200_000.0, 14.0)
            .expect("serial rebuild");
        pooled
            .set_params(14.5, 60.0, 200_000.0, 14.0)
            .expect("pooled rebuild");
        assert_eq!(pooled.threads(), 4);
        serial.step(1.0 / 60.0);
        pooled.step(1.0 / 60.0);
        assert_eq!(serial.fingerprint(), pooled.fingerprint());

        pooled.clear_executor();
        assert_eq!(pooled.threads(), 1);
    }
}
