//! Scene builder and weather-stepping helpers for the 1080p volumetric clouds
//! performance budget integration test (`clouds_pass_cost_1080p`).

mod pass_order;
mod verify;

use simbiguity_math::{float, Mat4, Vec3};
use simbiguity_render::clouds::{
    lcl_height, pack_weather_map_texel, CloudLayer, CloudType, CLOUD_VOLUME_ID,
};
use simbiguity_render::{
    Daylight, Material, Mesh, OrbitCamera, Post, Scene, SkyIbl, Texture, TextureId,
};

pub use verify::{
    assert_clear_sky_skips_cloud_passes, assert_valid_1080p_clouds_frame, CloudPassExpectation,
};

pub const WIDTH: u32 = 1920;
pub const HEIGHT: u32 = 1080;
pub const HALF_WIDTH: u32 = WIDTH / 2;
pub const HALF_HEIGHT: u32 = HEIGHT / 2;

pub const CLOUD_DT: f64 = 1.0 / 60.0;
pub const CUMULUS_TEMP_C: f64 = 25.0;
pub const CUMULUS_DEW_POINT_C: f64 = 15.0;
pub const STORM_TEMP_C: f64 = 21.0;
pub const STORM_DEW_POINT_C: f64 = 17.0;

const WEATHER_MAP_SIZE: u32 = 32;
const COVERAGE_EXTENT_M: [f64; 4] = [-6000.0, -6000.0, 6000.0, 6000.0];
const CUMULUS_AMBIENT_LUX: f64 = 14_000.0;
const STORM_AMBIENT_LUX: f64 = 7_500.0;

/// Outdoor meadow, distant hills, sky IBL, typed weather map texture, and
/// active volumetric cloud layer for 1080p cloud-pass frame-cost testing.
pub struct CloudSkyScene {
    pub scene: Scene,
    pub coverage_tex: TextureId,
}

/// Builds a deterministic `32 × 32` Schneider–Vos RGBA8 weather coverage map
/// packing spatially varying coverage, continuous cloud type, and top-height
/// scale so `Program::Clouds` exercises the live coverage-map binding.
fn build_weather_coverage_texture() -> Texture {
    let n = WEATHER_MAP_SIZE as usize;
    let mut pixels = Vec::with_capacity(n * n * 4);
    for z in 0..n {
        let vz = (z as f64 + 0.5) / n as f64;
        for x in 0..n {
            let vx = (x as f64 + 0.5) / n as f64;
            let wave = 0.5 + 0.5 * float::sin((vx * 2.0 + vz) * core::f64::consts::PI);
            let coverage = 0.45 + 0.45 * wave;
            let cloud_type = 1.75 + 0.75 * vz;
            let height_scale = 0.75 + 0.25 * (1.0 - vx);
            pixels.extend_from_slice(&pack_weather_map_texel(coverage, cloud_type, height_scale));
        }
    }
    Texture {
        width: WEATHER_MAP_SIZE,
        height: WEATHER_MAP_SIZE,
        pixels,
        srgb: false,
    }
}

/// Builds a prefiltered spherical-harmonic sky IBL matching the outdoor weather
/// sun direction so `Program::Clouds` pushes live sky-IBL uniforms every frame.
fn build_outdoor_sky_ibl(sun_dir: Vec3, version: u64) -> SkyIbl {
    let sun = sun_dir.normalize().unwrap_or(Vec3::Y);
    SkyIbl::from_radiance(
        16,
        |dir| {
            if dir.y < 0.0 {
                let d = (-dir.y).clamp(0.0, 1.0);
                [1200.0 - 900.0 * d, 1550.0 - 1150.0 * d, 1850.0 - 1450.0 * d]
            } else {
                let t = dir.y.clamp(0.0, 1.0);
                let halo = dir.dot(sun).max(0.0).powi(8) * 1800.0;
                [
                    2400.0 * (1.0 - 0.65 * t) + halo,
                    3100.0 * (1.0 - 0.45 * t) + halo * 0.92,
                    3900.0 * (1.0 - 0.12 * t) + halo * 0.80,
                ]
            }
        },
        version,
    )
}

/// Builds the initial summer afternoon cumulus cloud layer with its base at the
/// lifting condensation level predicted by Espy's approximation (`1250 m`).
fn cumulus_layer(coverage_tex: TextureId) -> CloudLayer {
    let sun_dir = Vec3::new(0.72, 0.58, -0.38).normalize().unwrap_or(Vec3::Y);
    let base_m = lcl_height(CUMULUS_TEMP_C, CUMULUS_DEW_POINT_C);
    let kind = CloudType::Cumulus;
    CloudLayer {
        base_m,
        top_m: base_m + kind.thickness_m(),
        cover: 0.62,
        kind,
        wind: [8.5, -3.2],
        time_s: 0.0,
        extinction: kind.extinction(),
        sun_direction: sun_dir,
        sun_color: [1.0, 0.97, 0.92],
        sun_lux: 88_000.0,
        sky_color: [0.14, 0.38, 0.94],
        sky_nits: 4200.0,
        volume_id: CLOUD_VOLUME_ID,
        shadow_extent_m: 3500.0,
        frame_index: 0,
        coverage_map: Some((coverage_tex, COVERAGE_EXTENT_M)),
    }
}

/// Builds a towering humid cumulonimbus storm layer (`base_m = 500 m`) for the
/// mid-sequence weather transition, preserving elapsed wind drift and frame id.
fn storm_layer(coverage_tex: TextureId, time_s: f64, frame_index: u32) -> CloudLayer {
    let sun_dir = Vec3::new(0.84, 0.36, -0.40).normalize().unwrap_or(Vec3::Y);
    let base_m = lcl_height(STORM_TEMP_C, STORM_DEW_POINT_C);
    let kind = CloudType::Cumulonimbus;
    CloudLayer {
        base_m,
        top_m: base_m + kind.thickness_m(),
        cover: 0.88,
        kind,
        wind: [16.0, -6.5],
        time_s,
        extinction: kind.extinction(),
        sun_direction: sun_dir,
        sun_color: [0.95, 0.88, 0.80],
        sun_lux: 36_000.0,
        sky_color: [0.16, 0.24, 0.44],
        sky_nits: 2100.0,
        volume_id: CLOUD_VOLUME_ID,
        shadow_extent_m: 3500.0,
        frame_index,
        coverage_map: Some((coverage_tex, COVERAGE_EXTENT_M)),
    }
}

/// Populates the outdoor meadow floor, rolling hills, and landmark structures
/// that receive projected cloud shadows from `Program::CloudShadow`.
fn add_landscape_geometry(scene: &mut Scene) {
    let slab = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let hill = scene.add_mesh(Mesh::sphere(1.0, 12, 16));

    let meadow = Material::pbr([0.24, 0.38, 0.16], 0.92, 0.0);
    let ridge = Material::pbr([0.19, 0.31, 0.17], 0.95, 0.0);
    let barn = Material::pbr([0.56, 0.18, 0.14], 0.78, 0.0);
    let roof = Material::pbr([0.26, 0.25, 0.27], 0.65, 0.0);

    // Broad sunlit meadow receiving the 2D cloud-shadow transmittance map.
    scene.add_node(
        slab,
        Mat4::translation(Vec3::new(0.0, -0.5, 0.0)) * Mat4::scale(Vec3::new(4000.0, 1.0, 4000.0)),
        meadow,
    );

    // Distant hills framing the horizon below the cloud bases.
    for &(x, z, sx, sy, sz) in &[
        (420.0, -240.0, 260.0, 38.0, 210.0),
        (680.0, 180.0, 320.0, 52.0, 280.0),
        (950.0, -60.0, 420.0, 74.0, 360.0),
    ] {
        scene.add_node(
            hill,
            Mat4::translation(Vec3::new(x, -sy * 0.35, z)) * Mat4::scale(Vec3::new(sx, sy, sz)),
            ridge,
        );
    }

    // Foreground farmhouse silhouette for depth-aware cloud compositing.
    scene.add_node(
        slab,
        Mat4::translation(Vec3::new(65.0, 4.0, -14.0)) * Mat4::scale(Vec3::new(12.0, 8.0, 9.0)),
        barn,
    );
    scene.add_node(
        slab,
        Mat4::translation(Vec3::new(65.0, 8.6, -14.0)) * Mat4::scale(Vec3::new(13.2, 1.2, 10.0)),
        roof,
    );
}

impl CloudSkyScene {
    /// Builds the 1080p outdoor volumetric clouds scene with HDR filmic post,
    /// TAA, sky IBL, typed weather map, and summer afternoon cumulus clouds.
    pub fn new() -> Self {
        let mut scene = Scene::new();
        scene.ev100 = 14.2;
        scene.clear = [0.0, 0.0, 0.0, 0.0];
        scene.post = Post::filmic().with_taa(true);

        add_landscape_geometry(&mut scene);
        let coverage_tex = scene.add_texture(build_weather_coverage_texture());
        let layer = cumulus_layer(coverage_tex);
        scene.sky_ibl = Some(build_outdoor_sky_ibl(layer.sun_direction, 1));

        let mut sky = Self {
            scene,
            coverage_tex,
        };
        sky.apply_layer(layer, CUMULUS_AMBIENT_LUX);
        sky
    }

    /// Returns the elapsed wind-drift time and frame counter of the active layer.
    fn drift_state(&self) -> (f64, u32) {
        self.scene
            .clouds
            .as_ref()
            .map_or((0.0, 0), |c| (c.time_s, c.frame_index))
    }

    /// Applies `layer` together with matching directional daylight and ambient lux.
    fn apply_layer(&mut self, layer: CloudLayer, ambient_lux: f64) {
        self.scene.set_daylight(&Daylight {
            sun_toward: layer.sun_direction,
            sun_lux: layer.sun_lux,
            sun_color: layer.sun_color,
            ambient_lux,
        });
        self.scene.clouds = Some(layer);
    }

    /// Advances cloud wind drift by `dt` seconds and increments `frame_index`.
    pub fn step_cloud_drift(&mut self, dt: f64) {
        if let Some(cloud) = self.scene.clouds.as_mut() {
            cloud.time_s += dt * 12.0;
            cloud.frame_index = cloud.frame_index.wrapping_add(1);
        }
    }

    /// Transitions the active cloud layer from summer cumulus to towering
    /// cumulonimbus while keeping elapsed drift time and frame counter.
    pub fn switch_to_storm(&mut self) {
        let (time_s, frame_index) = self.drift_state();
        let layer = storm_layer(self.coverage_tex, time_s, frame_index);
        self.apply_layer(layer, STORM_AMBIENT_LUX);
    }

    /// Switches to a clear sky (`cover = 0.0`) so all cloud passes are skipped.
    pub fn set_clear_sky(&mut self) {
        if let Some(cloud) = self.scene.clouds.as_mut() {
            cloud.cover = 0.0;
        }
    }

    /// Restores active cumulus clouds after a clear-sky period.
    pub fn restore_cumulus(&mut self) {
        let (time_s, frame_index) = self.drift_state();
        let mut layer = cumulus_layer(self.coverage_tex);
        layer.time_s = time_s;
        layer.frame_index = frame_index;
        self.apply_layer(layer, CUMULUS_AMBIENT_LUX);
    }

    /// Returns a copy of the active [`CloudLayer`].
    pub fn cloud_layer(&self) -> CloudLayer {
        self.scene
            .clouds
            .expect("CloudSkyScene always carries a CloudLayer")
    }
}

/// Outdoor sky camera looking across the meadow and up into the volumetric
/// cloud bases, matching `WeatherViewMode::Sky`.
pub fn default_sky_camera() -> OrbitCamera {
    let pitch = -13f64.to_radians();
    let distance = 26.0;
    let (sp, cp) = float::sin_cos(pitch);
    let target = Vec3::new(18.0 + distance * cp, 4.5 - distance * sp, 0.0);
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
