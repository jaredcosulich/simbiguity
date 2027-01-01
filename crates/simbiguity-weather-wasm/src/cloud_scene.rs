//! 3D atmospheric valley scene coupling `simbiguity-weather` moist
//! thermodynamics directly to `simbiguity-render`'s volumetric cloud
//! ray-marcher (`CloudLayer`, `CloudNoiseVolume`) and froxel ground fog
//! (`Medium::fog` with a valley-hugging `DensityVolume`).

use std::vec;
use std::vec::Vec;

use simbiguity_math::float::{cos, ln, sin, sin_cos, sqrt};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::brdf::exposure;
use simbiguity_render::clouds::{
    CloudLayer, CloudNoiseVolume, CloudType, CLOUD_VOLUME_ID, CLOUD_VOLUME_SIZE,
};
use simbiguity_render::media::{Atmosphere, DensityVolume, Medium};
use simbiguity_render::{
    encode_frame, CommandBuffer, Daylight, FrameBuf, Look, Maps, Material, Mesh, OrbitCamera,
    Scene, SkyIbl, Texture,
};
use simbiguity_sky::atmosphere::sunlight;
use simbiguity_weather::{ParcelResult, WeatherError};

use crate::eval::compute_parcel_lift;

/// Grid resolution along each horizontal axis of the valley heightfield mesh.
pub const VALLEY_GRID_N: usize = 72;

/// Half-width of the 3D valley landscape mesh in metres (`±1800 m`).
pub const VALLEY_HALF_EXTENT_M: f64 = 1800.0;

/// Procedural sRGB albedo texture resolution for the valley landscape.
pub const VALLEY_TEX_SIZE: u32 = 256;

/// Upper altitude (metres) of the valley-floor radiation fog inversion layer.
pub const VALLEY_FOG_TOP_M: f64 = 74.0;

/// Deterministic seed for the 3D Perlin–Worley volumetric cloud noise field.
const CLOUD_NOISE_SEED: u64 = 0x51A8_C10D_0042;

/// Evaluates the rolling alpine valley heightfield at world `(x, z)` metres.
///
/// Forms a wide sunlit basin near `y ≈ 4..28 m` along the centre (`x ≈ 0`)
/// where nocturnal radiation fog pools, flanked by rolling green hills and
/// forested mountain ridges rising to `y ≈ 180..225 m` that poke cleanly above
/// the valley fog inversion layer.
pub fn valley_height_m(x: f64, z: f64) -> f64 {
    let meander = 160.0 * sin(z * 0.0014) + 65.0 * cos(z * 0.0031);
    let dx = (x - meander) / 680.0;
    let basin = 155.0 * (1.0 - (-dx * dx).exp());

    // Gently rising back mountain wall toward -z (in front of the camera).
    let back_t = ((-z - 250.0) / 1450.0).clamp(0.0, 1.0);
    let back_ridge = 95.0 * back_t * back_t;

    // Multi-frequency rolling hills and spurs.
    let h1 = 26.0 * sin(x * 0.0029 + 0.4) * cos(z * 0.0025 - 0.3);
    let h2 = 14.0 * sin((x + z) * 0.0053) + 11.0 * cos((x - 1.3 * z) * 0.0061);
    let h3 = 5.5 * sin(x * 0.013 + z * 0.009) * cos(z * 0.011 - 0.7);

    // Keep the valley floor smooth and low near the meander centreline.
    let floor_weight = (dx.abs() * 1.15).clamp(0.0, 1.0);
    let undulations = (h1 + h2 + h3) * (0.28 + 0.72 * floor_weight);
    (6.0 + basin + back_ridge + undulations).max(2.0)
}

/// Builds the 3D rolling valley heightfield mesh with outward normals and UVs.
pub fn build_valley_mesh() -> Mesh {
    let n = VALLEY_GRID_N;
    let span = 2.0 * VALLEY_HALF_EXTENT_M;
    let mut vertices = Vec::with_capacity(n * n * 6);
    let mut surface = Vec::with_capacity(n * n * 6);
    let mut indices = Vec::with_capacity((n - 1) * (n - 1) * 6);

    let sample_pos = |ix: usize, iz: usize| -> Vec3 {
        let u = ix as f64 / (n - 1) as f64;
        let v = iz as f64 / (n - 1) as f64;
        let x = -VALLEY_HALF_EXTENT_M + u * span;
        let z = -VALLEY_HALF_EXTENT_M + v * span;
        Vec3::new(x, valley_height_m(x, z), z)
    };

    for iz in 0..n {
        for ix in 0..n {
            let p = sample_pos(ix, iz);
            let pl = sample_pos(ix.saturating_sub(1), iz);
            let pr = sample_pos((ix + 1).min(n - 1), iz);
            let pb = sample_pos(ix, iz.saturating_sub(1));
            let pf = sample_pos(ix, (iz + 1).min(n - 1));
            let tx = pr - pl;
            let tz = pf - pb;
            let norm = tz.cross(tx).normalize().unwrap_or(Vec3::Y);
            let tang = tx.normalize().unwrap_or(Vec3::X);

            vertices.extend_from_slice(&[
                p.x as f32,
                p.y as f32,
                p.z as f32,
                norm.x as f32,
                norm.y as f32,
                norm.z as f32,
            ]);
            let u = ix as f32 / (n - 1) as f32;
            let v = iz as f32 / (n - 1) as f32;
            surface.extend_from_slice(&[u, v, tang.x as f32, tang.y as f32, tang.z as f32, 1.0]);
        }
    }

    for iz in 0..(n - 1) {
        for ix in 0..(n - 1) {
            let a = (iz * n + ix) as u32;
            let b = a + 1;
            let c = a + n as u32;
            let d = c + 1;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }

    Mesh {
        vertices,
        surface,
        indices,
    }
}

#[inline]
fn hash_noise(tx: u32, tz: u32) -> f64 {
    let mut h = u64::from(tx).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ u64::from(tz).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    ((h & 0xffff) as f64 / 32767.5) - 1.0
}

#[inline]
fn lerp_rgb(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    let u = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * u,
        a[1] + (b[1] - a[1]) * u,
        a[2] + (b[2] - a[2]) * u,
    ]
}

#[inline]
fn to_u8(c: f64) -> u8 {
    (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Bakes a procedural sRGB albedo texture for the rolling valley landscape:
/// sunlit green meadow basin, conifer woodland slopes, and alpine granite
/// ridge crests (with a cool rime-frost tint when `frost_fraction > 0`).
pub fn build_valley_texture(frost_fraction: f64) -> Texture {
    let size = VALLEY_TEX_SIZE;
    let span = 2.0 * VALLEY_HALF_EXTENT_M;
    let eps = 24.0;
    let frost = frost_fraction.clamp(0.0, 1.0);
    let mut pixels = vec![0u8; (size * size * 4) as usize];

    let river_blue = [0.16, 0.28, 0.34];
    let meadow_lush = [0.24, 0.38, 0.16];
    let pasture_warm = [0.34, 0.43, 0.21];
    let forest_pine = [0.14, 0.24, 0.13];
    let alpine_rock = [0.44, 0.43, 0.40];
    let frost_tint = [0.76, 0.83, 0.90];

    for tz in 0..size {
        let v = tz as f64 / (size - 1) as f64;
        let z = -VALLEY_HALF_EXTENT_M + v * span;
        let meander = 160.0 * sin(z * 0.0014) + 65.0 * cos(z * 0.0031);

        for tx in 0..size {
            let u = tx as f64 / (size - 1) as f64;
            let x = -VALLEY_HALF_EXTENT_M + u * span;
            let h = valley_height_m(x, z);
            let dhx = (valley_height_m(x + eps, z) - valley_height_m(x - eps, z)) / (2.0 * eps);
            let dhz = (valley_height_m(x, z + eps) - valley_height_m(x, z - eps)) / (2.0 * eps);
            let slope = sqrt(dhx * dhx + dhz * dhz);
            let grain = 0.035 * hash_noise(tx, tz);

            let dist_river = (x - meander).abs();
            let field_patch = 0.5 + 0.5 * sin(x * 0.008 + 0.6) * cos(z * 0.007 - 0.5);
            let mut rgb = lerp_rgb(meadow_lush, pasture_warm, field_patch);

            // Forested mid-slopes between 55 m and 155 m.
            let forest_band =
                ((h - 45.0) / 55.0).clamp(0.0, 1.0) * (1.0 - ((h - 145.0) / 55.0).clamp(0.0, 1.0));
            rgb = lerp_rgb(rgb, forest_pine, forest_band * 0.82);

            // Exposed granite rock on steep slopes and high ridges.
            let rock_mix = (((h - 145.0) / 60.0)
                .clamp(0.0, 1.0)
                .max(((slope - 0.24) / 0.22).clamp(0.0, 1.0)))
            .clamp(0.0, 1.0);
            rgb = lerp_rgb(rgb, alpine_rock, rock_mix * 0.85);

            // Winding stream along the valley floor.
            if dist_river < 24.0 && h < 18.0 {
                let river_mix = (1.0 - dist_river / 24.0).clamp(0.0, 1.0);
                rgb = lerp_rgb(rgb, river_blue, river_mix * 0.85);
            }

            // Optional nocturnal hoar frost along the cold valley floor.
            if frost > 0.01 {
                let low_mask = (1.0 - (h / 95.0).clamp(0.0, 1.0)) * frost;
                rgb = lerp_rgb(rgb, frost_tint, low_mask * 0.65);
            }

            let off = ((tz * size + tx) * 4) as usize;
            pixels[off] = to_u8(rgb[0] + grain);
            pixels[off + 1] = to_u8(rgb[1] + grain);
            pixels[off + 2] = to_u8(rgb[2] + grain);
            pixels[off + 3] = 255;
        }
    }

    Texture {
        width: size,
        height: size,
        pixels,
        srgb: true,
    }
}

/// Maps `simbiguity-weather` lifted-parcel thermodynamics directly into a
/// `simbiguity-render` volumetric [`CloudLayer`].
///
/// - `base_m` matches `parcel.lcl_m` (exact lifting condensation level).
/// - Vertical cloud thickness `top_m - base_m` scales directly from `EL - LCL`
///   and CAPE, switching from shallow [`CloudType::Cumulus`] to towering
///   [`CloudType::Cumulonimbus`] when convective instability is high.
/// - Extinction scales with convective vigour / condensed liquid water content.
pub fn cloud_layer_from_parcel(
    parcel: &ParcelResult,
    sun_direction: Vec3,
    sun_color: [f32; 3],
    sun_lux: f64,
    sky_color: [f32; 3],
    sky_nits: f64,
    time_s: f64,
) -> CloudLayer {
    let base_m = parcel.lcl_m.max(0.0);
    let cape = parcel.cape_j_per_kg.max(0.0);

    let (kind, thickness_m, cover, extinction) = match parcel.equilibrium_level_m {
        Some(el_m) if el_m > base_m + 50.0 && cape > 1.0 => {
            let depth = el_m - base_m;
            if cape >= 1200.0 || depth >= 5000.0 {
                // Deep unstable convection: towering cumulonimbus anvil with
                // dark self-shadowed base and luminous sunlit towers.
                let thick = depth.clamp(4200.0, 5600.0);
                let cov = (0.54 + (cape / 25_000.0).min(0.10)).clamp(0.54, 0.64);
                let ext = (0.020 + (cape / 500_000.0).min(0.006)).clamp(0.020, 0.026);
                (CloudType::Cumulonimbus, thick, cov, ext)
            } else if cape >= 350.0 || depth >= 2600.0 {
                // Moderate instability: cumulus congestus.
                let thick = depth.clamp(2200.0, 4200.0);
                let cov = (0.44 + (cape / 12_000.0).min(0.08)).clamp(0.44, 0.52);
                let ext = 0.018;
                (CloudType::Cumulus, thick, cov, ext)
            } else {
                // Shallow capped fair-weather cumulus puffs over a sunny valley.
                let thick = depth.clamp(850.0, 1700.0);
                let cov = (0.34 + (depth / 12_000.0).min(0.08)).clamp(0.34, 0.42);
                let ext = 0.015;
                (CloudType::Cumulus, thick, cov, ext)
            }
        }
        _ => {
            // Stable sounding (zero CAPE / no equilibrium level): clear sky.
            (
                CloudType::Cumulus,
                600.0,
                0.0,
                CloudType::Cumulus.extinction(),
            )
        }
    };

    CloudLayer {
        base_m,
        top_m: base_m + thickness_m,
        cover,
        kind,
        wind: [18.0, -7.0],
        time_s,
        extinction,
        sun_direction,
        sun_color,
        sun_lux,
        sky_color,
        sky_nits,
        volume_id: CLOUD_VOLUME_ID,
        shadow_extent_m: 2600.0,
        frame_index: 0,
        coverage_map: None,
    }
}

/// Maps nocturnal air temperature, dew point, and radiation-fog liquid water
/// content into a valley-hugging [`Medium::fog`] with a [`DensityVolume`].
///
/// When surface air cools to or below the dew point (`air_temp_c <= dew_point_c`)
/// or condensed fog LWC is present, luminous ground fog fills the valley basin
/// up to [`VALLEY_FOG_TOP_M`] while mountain ridges above the inversion stay
/// in clear air. Warm unsaturated air returns clear [`Medium::default`].
pub fn valley_fog_medium(air_temp_c: f64, dew_point_c: f64, fog_lwc_g_per_m3: f64) -> Medium {
    let lwc = if fog_lwc_g_per_m3.is_finite() {
        fog_lwc_g_per_m3.max(0.0)
    } else {
        0.0
    };
    let saturated = air_temp_c <= dew_point_c + 0.05;
    if !saturated && lwc <= 1e-4 {
        return Medium::default();
    }

    // Physical scattering coefficient (1/m): Koschmieder visibility scaling
    // from liquid water content, ensuring dense luminous fog at saturation.
    let sigma_s = if saturated {
        (0.012 + 0.085 * lwc).clamp(0.008, 0.065)
    } else {
        (0.075 * lwc).clamp(0.006, 0.065)
    };

    let mut medium = Medium::fog(sigma_s);
    medium.density = 0.05;
    medium.g = 0.45;
    medium.far = 2200.0;
    medium.volumes.push(DensityVolume {
        min: Vec3::new(-VALLEY_HALF_EXTENT_M, -20.0, -VALLEY_HALF_EXTENT_M),
        max: Vec3::new(VALLEY_HALF_EXTENT_M, VALLEY_FOG_TOP_M, VALLEY_HALF_EXTENT_M),
        density: 1.0,
    });
    medium
}

/// Sunny-16 outdoor EV100 metering keeping bright clouds, sunlit meadows, and
/// golden dawn fog naturally inside the AgX filmic tone curve.
fn outdoor_ev100(outdoor_lux: f64) -> f64 {
    let metered = (outdoor_lux.max(0.0) * 0.55).max(1e-4);
    let ev_meter = ln((metered / 2.5).max(1e-6)) / core::f64::consts::LN_2;
    (0.72 * ev_meter + 0.28 * 14.2)
        .min(ev_meter + 1.5)
        .clamp(1.0, 15.0)
}

fn sun_direction_from_angles(elevation_deg: f64, azimuth_deg: f64) -> Vec3 {
    let (se, ce) = sin_cos(elevation_deg.to_radians());
    let (sa, ca) = sin_cos(azimuth_deg.to_radians());
    Vec3::new(ce * sa, se, -ce * ca)
        .normalize()
        .unwrap_or(Vec3::Y)
}

fn parcel_camera() -> OrbitCamera {
    OrbitCamera {
        target: Vec3::new(0.0, 260.0, -340.0),
        yaw: 12f64.to_radians(),
        pitch: -11f64.to_radians(),
        distance: 900.0,
        fov_y: 58f64.to_radians(),
        near: 1.0,
        far: 60_000.0,
        min_pitch: -65f64.to_radians(),
        max_pitch: 65f64.to_radians(),
        min_distance: 140.0,
        max_distance: 2800.0,
    }
}

fn night_fog_camera() -> OrbitCamera {
    OrbitCamera {
        target: Vec3::new(0.0, 58.0, -180.0),
        yaw: 18f64.to_radians(),
        pitch: 10f64.to_radians(),
        distance: 760.0,
        fov_y: 52f64.to_radians(),
        near: 1.0,
        far: 60_000.0,
        min_pitch: -65f64.to_radians(),
        max_pitch: 65f64.to_radians(),
        min_distance: 140.0,
        max_distance: 2800.0,
    }
}

fn build_sky_ibl(
    sun_dir: Vec3,
    sun_color: [f32; 3],
    sky_color: [f32; 3],
    sky_nits: f64,
    version: u64,
) -> SkyIbl {
    let zenith = [
        f64::from(sky_color[0]) * sky_nits,
        f64::from(sky_color[1]) * sky_nits,
        f64::from(sky_color[2]) * sky_nits,
    ];
    let horizon = [
        (zenith[0] * 0.65 + f64::from(sun_color[0]) * sky_nits * 0.55).max(1.0),
        (zenith[1] * 0.72 + f64::from(sun_color[1]) * sky_nits * 0.45).max(1.0),
        (zenith[2] * 0.85 + f64::from(sun_color[2]) * sky_nits * 0.25).max(1.0),
    ];
    let ground = [zenith[0] * 0.14, zenith[1] * 0.20, zenith[2] * 0.10];

    SkyIbl::from_radiance(
        16,
        |dir| {
            let y = dir.y;
            if y < 0.0 {
                let t = (-y).clamp(0.0, 1.0);
                [
                    horizon[0] * (1.0 - t) + ground[0] * t,
                    horizon[1] * (1.0 - t) + ground[1] * t,
                    horizon[2] * (1.0 - t) + ground[2] * t,
                ]
            } else {
                let t = y.powf(0.55);
                let sun_glow = dir.dot(sun_dir).max(0.0).powi(8) * sky_nits * 0.85;
                [
                    horizon[0] * (1.0 - t) + zenith[0] * t + f64::from(sun_color[0]) * sun_glow,
                    horizon[1] * (1.0 - t) + zenith[1] * t + f64::from(sun_color[1]) * sun_glow,
                    horizon[2] * (1.0 - t) + zenith[2] * t + f64::from(sun_color[2]) * sun_glow,
                ]
            }
        },
        version,
    )
}

/// Interactive 3D photorealistic clouds & valley fog scene backed by
/// `simbiguity-render`.
pub struct CloudSceneView {
    /// 3D PBR + volumetric cloud + froxel fog scene.
    pub scene: Scene,
    /// Orbitable camera overlooking the valley and cloud deck.
    pub camera: OrbitCamera,
    /// Deterministic 3D Perlin–Worley volumetric cloud noise volume.
    pub cloud_volume: CloudNoiseVolume,
    /// Active volumetric cloud layer coupled to thermodynamics.
    pub cloud_layer: CloudLayer,
    time_s: f64,
    frame_index: u32,
    ibl_version: u64,
    mode_is_night: bool,
    buf: FrameBuf,
    out: CommandBuffer,
}

impl CloudSceneView {
    /// Constructs a new 3D atmospheric valley scene initialized with the
    /// fair-weather afternoon cumulus preset.
    pub fn new() -> Result<Self, WeatherError> {
        let mut scene = Scene::new();
        Look::realistic().apply_to_scene(&mut scene);
        // Outdoor 3.6 km valley uses the 2D volumetric cloud shadow map and
        // deterministic outdoor EV100 metering rather than indoor probes.
        scene.probes = None;
        scene.shadows.clear();

        let tex = scene.add_texture(build_valley_texture(0.0));
        let mesh = scene.add_mesh(build_valley_mesh());
        let maps = Maps {
            albedo: Some(tex),
            ..Maps::NONE
        };
        let mat = Material::textured(maps, 0.90, 0.0);
        scene.add_node(mesh, Mat4::IDENTITY, mat);

        let cloud_volume = CloudNoiseVolume::generate(CLOUD_NOISE_SEED, CLOUD_VOLUME_SIZE);

        let mut view = Self {
            scene,
            camera: parcel_camera(),
            cloud_volume,
            cloud_layer: CloudLayer::clear(),
            time_s: 0.0,
            frame_index: 0,
            ibl_version: 1,
            mode_is_night: false,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
        };
        view.set_parcel(25.0, 15.0, 6.8, 2600.0, 3.5, 11_500.0)?;
        Ok(view)
    }

    /// Updates the 3D atmospheric scene from the lifted-parcel sounding inputs
    /// (Panel 1: afternoon fair-weather cumulus, deep unstable thunderhead,
    /// dry afternoon, or clear stable sky).
    pub fn set_parcel(
        &mut self,
        surface_temp_c: f64,
        surface_dew_point_c: f64,
        env_lapse_k_per_km: f64,
        cap_altitude_m: f64,
        cap_strength_c: f64,
        tropopause_m: f64,
    ) -> Result<(), WeatherError> {
        let (_sounding, parcel) = compute_parcel_lift(
            surface_temp_c,
            surface_dew_point_c,
            env_lapse_k_per_km,
            cap_altitude_m,
            cap_strength_c,
            tropopause_m,
        )?;

        if self.mode_is_night {
            self.camera = parcel_camera();
            self.mode_is_night = false;
            self.buf.taa.reset();
        }

        // Afternoon sun at a 3/4 side-front angle (elevation 42 deg, azimuth 132 deg)
        // so cumulus domes catch bright direct sunlight with crisp silver-lined rims
        // and drifting cloud shadows across the sunlit valley below.
        let sun_el_deg = 42.0;
        let sun_dir = sun_direction_from_angles(sun_el_deg, 132.0);
        let beam = sunlight(sun_el_deg, 2.2).ok();
        let sun_color = beam
            .map(|b| [b.color[0] as f32, b.color[1] as f32, b.color[2] as f32])
            .unwrap_or([1.0, 0.97, 0.92]);
        let sun_lux = beam.map(|b| b.lux).unwrap_or(88_000.0);
        let sky_color = [0.16f32, 0.46, 0.96];
        let sky_nits = 6200.0;

        let mut layer = cloud_layer_from_parcel(
            &parcel,
            sun_dir,
            sun_color,
            sun_lux,
            sky_color,
            sky_nits,
            self.time_s,
        );
        layer.frame_index = self.frame_index;
        self.cloud_layer = layer;

        // Clear afternoon air unless surface air is already saturated at dew point.
        self.scene.medium = valley_fog_medium(surface_temp_c, surface_dew_point_c, 0.0);
        // When volumetric clouds are active, `cloud_apply.frag` draws the physical
        // sky dome + sun aureole behind the ray-marched clouds; enabling `scene.atmosphere`
        // at the same time makes `air.frag` overwrite empty-depth sky pixels with a
        // clear Rayleigh dome (`T_media = 0`), hiding the clouds.
        self.scene.atmosphere = if layer.is_active() {
            None
        } else {
            Some(Atmosphere::rayleigh_only(sun_dir, sun_color, sun_lux))
        };

        let outdoor_lux = sun_lux * 0.65 + sky_nits * core::f64::consts::PI;
        let ev = outdoor_ev100(outdoor_lux);
        self.scene.ev100 = ev;
        self.scene.set_daylight(&Daylight {
            sun_toward: sun_dir,
            sun_lux,
            sun_color,
            ambient_lux: (outdoor_lux * 0.30).max(800.0),
        });
        self.ibl_version = self.ibl_version.wrapping_add(1).max(1);
        self.scene.sky_ibl = Some(build_sky_ibl(
            sun_dir,
            sun_color,
            sky_color,
            sky_nits,
            self.ibl_version,
        ));
        self.apply_cloud_clear_state(ev);
        self.buf.cloud_history.reset();
        Ok(())
    }

    /// Updates the 3D atmospheric scene for nocturnal radiative cooling and
    /// dawn valley radiation fog (Panel 2).
    pub fn set_night(
        &mut self,
        air_temp_c: f64,
        _surface_temp_c: f64,
        dew_point_c: f64,
        fog_lwc_g_per_m3: f64,
        cloud_cover: f64,
        inspect_hour: f64,
    ) {
        if !self.mode_is_night {
            self.camera = night_fog_camera();
            self.mode_is_night = true;
            self.buf.taa.reset();
        }

        let h = if inspect_hour.is_finite() {
            inspect_hour.clamp(0.0, 10.0)
        } else {
            10.0
        };
        // Dawn glow rises cleanly in the final 2.5 hours toward 06:00 (h = 10),
        // giving low golden sunrise rays skimming over the valley fog bank.
        let dawn = ((h - 7.0) / 3.0).clamp(0.0, 1.0);
        let sun_el_deg = 2.5 + 8.5 * dawn;
        let sun_dir = sun_direction_from_angles(sun_el_deg, -52.0);
        let sun_color = [
            (0.45 + 0.55 * dawn) as f32,
            (0.48 + 0.24 * dawn) as f32,
            (0.68 - 0.26 * dawn) as f32,
        ];
        let sun_lux = 1200.0 + 26_000.0 * dawn * dawn;
        let sky_color = [
            (0.08 + 0.22 * dawn) as f32,
            (0.14 + 0.24 * dawn) as f32,
            (0.32 + 0.28 * dawn) as f32,
        ];
        let sky_nits = 180.0 + 1400.0 * dawn;

        let cover = if cloud_cover.is_finite() {
            cloud_cover.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let layer = if cover >= 0.08 {
            CloudLayer {
                base_m: 950.0,
                top_m: 1900.0,
                cover,
                kind: CloudType::Stratus,
                wind: [12.0, -5.0],
                time_s: self.time_s,
                extinction: CloudType::Stratus.extinction(),
                sun_direction: sun_dir,
                sun_color,
                sun_lux,
                sky_color,
                sky_nits,
                volume_id: CLOUD_VOLUME_ID,
                shadow_extent_m: 2600.0,
                frame_index: self.frame_index,
                coverage_map: None,
            }
        } else {
            CloudLayer {
                cover: 0.0,
                sun_direction: sun_dir,
                sun_color,
                sun_lux,
                sky_color,
                sky_nits,
                ..CloudLayer::clear()
            }
        };
        self.cloud_layer = layer;

        // Populate luminous valley radiation fog when air reaches dew point.
        self.scene.medium = valley_fog_medium(air_temp_c, dew_point_c, fog_lwc_g_per_m3);
        self.scene.atmosphere = if layer.is_active() {
            None
        } else {
            Some(Atmosphere::rayleigh_only(sun_dir, sun_color, sun_lux))
        };

        let outdoor_lux = sun_lux * 0.45 + sky_nits * core::f64::consts::PI;
        let ev = outdoor_ev100(outdoor_lux).clamp(4.0, 12.8);
        self.scene.ev100 = ev;
        self.scene.set_daylight(&Daylight {
            sun_toward: sun_dir,
            sun_lux: sun_lux * (1.0 - 0.65 * cover),
            sun_color,
            ambient_lux: (outdoor_lux * 0.24).max(90.0),
        });
        self.ibl_version = self.ibl_version.wrapping_add(1).max(1);
        self.scene.sky_ibl = Some(build_sky_ibl(
            sun_dir,
            sun_color,
            sky_color,
            sky_nits,
            self.ibl_version,
        ));
        self.apply_cloud_clear_state(ev);
        self.buf.cloud_history.reset();
    }

    fn apply_cloud_clear_state(&mut self, ev: f64) {
        if self.cloud_layer.is_active() {
            self.scene.clouds = Some(self.cloud_layer);
            self.scene.post.taa = true;
            self.scene.clear = [0.0, 0.0, 0.0, 0.0];
        } else {
            self.scene.clouds = None;
            self.scene.post.taa = false;
            let exp = exposure(ev) as f32;
            let nits = self.cloud_layer.sky_nits as f32 * exp;
            self.scene.clear = [
                self.cloud_layer.sky_color[0] * nits,
                self.cloud_layer.sky_color[1] * nits,
                self.cloud_layer.sky_color[2] * nits,
                1.0,
            ];
        }
    }

    /// Advances cloud wind drift by `dt_s` seconds.
    pub fn tick(&mut self, dt_s: f64) {
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return;
        }
        self.time_s += dt_s.min(0.25);
        self.cloud_layer.time_s = self.time_s;
        if let Some(c) = self.scene.clouds.as_mut() {
            c.time_s = self.time_s;
        }
    }

    /// Encodes one WebGL2 draw-command buffer frame for viewport `width × height`.
    pub fn render_frame(&mut self, width: u32, height: u32) -> usize {
        self.frame_index = self.frame_index.wrapping_add(1);
        self.cloud_layer.frame_index = self.frame_index;
        if let Some(c) = self.scene.clouds.as_mut() {
            c.frame_index = self.frame_index;
        }
        encode_frame(
            &self.scene,
            &self.camera,
            width.max(1),
            height.max(1),
            &mut self.buf,
            &mut self.out,
        );
        self.out.words().len()
    }

    /// Pointer to the encoded command buffer words.
    pub fn commands_ptr(&self) -> *const u32 {
        self.out.words().as_ptr()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that CloudLayer base_m matches simbiguity-weather's computed LCL within 1 m across multiple soundings.
    #[test]
    fn cloud_layer_base_matches_computed_lcl() {
        let cases = [
            (25.0, 15.0, 6.8, 2600.0, 3.5),
            (32.0, 23.0, 6.8, 0.0, 0.0),
            (36.0, 8.0, 7.0, 0.0, 0.0),
        ];
        let mut view = CloudSceneView::new().expect("cloud scene");
        for (t, td, lapse, cap_z, cap_s) in cases {
            let (_s, parcel) =
                compute_parcel_lift(t, td, lapse, cap_z, cap_s, 11_500.0).expect("parcel lift");
            view.set_parcel(t, td, lapse, cap_z, cap_s, 11_500.0)
                .expect("set_parcel");
            let diff = (view.cloud_layer.base_m - parcel.lcl_m).abs();
            assert!(
                diff <= 1.0,
                "CloudLayer base_m ({}) must match LCL ({}) within 1 m, diff = {diff}",
                view.cloud_layer.base_m,
                parcel.lcl_m
            );
        }
    }

    /// Verifies that an unstable high-CAPE thunderhead sounding produces at least 2x thicker cumulus towers than stable shallow fair-weather cumulus.
    #[test]
    fn high_cape_increases_cloud_thickness() {
        let mut view = CloudSceneView::new().expect("cloud scene");
        view.set_parcel(25.0, 15.0, 6.8, 2600.0, 3.5, 11_500.0)
            .expect("fair cumulus");
        let shallow_thick = view.cloud_layer.thickness_m();
        assert_eq!(view.cloud_layer.kind, CloudType::Cumulus);
        assert!(view.cloud_layer.is_active());

        view.set_parcel(32.0, 23.0, 6.8, 0.0, 0.0, 11_500.0)
            .expect("thunderhead");
        let deep_thick = view.cloud_layer.thickness_m();
        assert_eq!(view.cloud_layer.kind, CloudType::Cumulonimbus);
        assert!(
            deep_thick >= 2.0 * shallow_thick,
            "high-CAPE cloud thickness ({deep_thick} m) must be >= 2x shallow cumulus ({shallow_thick} m)"
        );
    }

    /// Verifies that Medium::fog extinction activates (>= 0.005 /m) in the valley floor when T <= T_dew and clears above dew point or above the valley inversion.
    #[test]
    fn valley_fog_activates_at_dew_point() {
        let mut view = CloudSceneView::new().expect("cloud scene");
        // Warm afternoon air well above dew point -> clear air.
        let clear_ext = view.scene.medium.extinction_at(Vec3::new(0.0, 20.0, 0.0));
        assert_eq!(clear_ext, 0.0, "warm unsaturated air should have zero fog");
        assert!(!view.scene.medium.is_active());

        // Dawn radiation fog: surface air cooled to dew point (10.1 C <= 10.1 C) with fog LWC.
        view.set_night(10.1, 7.2, 10.1, 0.22, 0.0, 10.0);
        assert!(view.scene.medium.is_active());
        let valley_ext = view.scene.medium.extinction_at(Vec3::new(0.0, 20.0, 0.0));
        assert!(
            valley_ext >= 0.005,
            "valley floor fog extinction ({valley_ext}) must be >= 0.005 /m when T <= T_dew"
        );
        // Mountain ridge above the valley inversion stays much clearer than the valley floor.
        let ridge_ext = view
            .scene
            .medium
            .extinction_at(Vec3::new(900.0, 160.0, 0.0));
        assert!(
            ridge_ext < valley_ext * 0.25,
            "ridge ({ridge_ext}) should rise into clearer air above valley fog ({valley_ext})"
        );
    }

    /// Verifies that stable isothermal soundings deactivate the cloud layer while encoding valid WebGL2 command buffers and valley geometry.
    #[test]
    fn stable_sounding_clears_clouds_and_encodes_frame() {
        let mut view = CloudSceneView::new().expect("cloud scene");
        assert_eq!(view.scene.meshes.len(), 1);
        assert_eq!(view.scene.textures.len(), 1);
        assert_eq!(
            view.cloud_volume.data.len(),
            (view.cloud_volume.size as usize).pow(3)
        );

        let words_cumulus = view.render_frame(640, 360);
        assert!(words_cumulus > 32, "cumulus frame must emit GPU commands");

        view.tick(0.5);
        assert!(view.cloud_layer.time_s >= 0.25);

        view.set_parcel(20.0, 10.0, 0.0, 0.0, 0.0, 11_500.0)
            .expect("stable isothermal");
        assert!(!view.cloud_layer.is_active());
        assert!(view.scene.clouds.is_none());

        let words_clear = view.render_frame(640, 360);
        assert!(words_clear > 16, "clear frame must emit GPU commands");
    }

    /// Verifies valley heightfield forms a low central basin flanked by elevated ridges above VALLEY_FOG_TOP_M.
    #[test]
    fn valley_heightfield_has_low_floor_and_high_ridges() {
        let floor = valley_height_m(0.0, 0.0);
        let ridge_left = valley_height_m(-1300.0, -400.0);
        let ridge_right = valley_height_m(1300.0, -400.0);
        assert!(
            floor < VALLEY_FOG_TOP_M,
            "valley floor {floor} should lie inside fog"
        );
        assert!(
            ridge_left > VALLEY_FOG_TOP_M + 40.0,
            "left ridge {ridge_left} should rise above fog"
        );
        assert!(
            ridge_right > VALLEY_FOG_TOP_M + 40.0,
            "right ridge {ridge_right} should rise above fog"
        );
    }

    /// Verifies build_valley_mesh produces the full heightfield grid with upward unit normals and valid triangle indices.
    #[test]
    fn build_valley_mesh_generates_valid_grid_geometry() {
        let mesh = build_valley_mesh();
        assert_eq!(mesh.vertices.len(), VALLEY_GRID_N * VALLEY_GRID_N * 6);
        assert_eq!(mesh.surface.len(), VALLEY_GRID_N * VALLEY_GRID_N * 6);
        assert_eq!(
            mesh.indices.len(),
            (VALLEY_GRID_N - 1) * (VALLEY_GRID_N - 1) * 6
        );
        for chunk in mesh.vertices.chunks_exact(6) {
            let nx = chunk[3];
            let ny = chunk[4];
            let nz = chunk[5];
            let len = (nx * nx + ny * ny + nz * nz).sqrt();
            assert!((len - 1.0).abs() < 1e-3, "non-unit normal length {len}");
            assert!(ny > 0.2, "expected upward terrain normal, got ny={ny}");
        }
    }

    /// Verifies build_valley_texture produces sRGB RGBA8 terrain albedo and brightens the valley floor under hoar frost.
    #[test]
    fn build_valley_texture_bakes_srgb_and_frost_tint() {
        let warm = build_valley_texture(0.0);
        let frosty = build_valley_texture(1.0);
        assert_eq!(warm.width, VALLEY_TEX_SIZE);
        assert_eq!(warm.height, VALLEY_TEX_SIZE);
        assert!(warm.srgb);
        assert_eq!(
            warm.pixels.len(),
            (VALLEY_TEX_SIZE * VALLEY_TEX_SIZE * 4) as usize
        );
        let mid = ((VALLEY_TEX_SIZE / 2) * VALLEY_TEX_SIZE + (VALLEY_TEX_SIZE / 2)) as usize * 4;
        assert!(
            frosty.pixels[mid + 2] > warm.pixels[mid + 2],
            "frosty valley blue {} should exceed warm valley blue {}",
            frosty.pixels[mid + 2],
            warm.pixels[mid + 2]
        );
    }

    /// Verifies cloud_layer_from_parcel maps LCL, CAPE, and EL directly into CloudLayer base, thickness, and cloud type.
    #[test]
    fn cloud_layer_from_parcel_maps_thermodynamics_directly() {
        let (_s1, shallow) =
            compute_parcel_lift(25.0, 15.0, 6.8, 2600.0, 3.5, 11_500.0).expect("shallow");
        let (_s2, deep) = compute_parcel_lift(32.0, 23.0, 6.8, 0.0, 0.0, 11_500.0).expect("deep");
        let layer_shallow = cloud_layer_from_parcel(
            &shallow,
            Vec3::Y,
            [1.0, 0.96, 0.9],
            80_000.0,
            [0.15, 0.42, 0.95],
            3600.0,
            1.5,
        );
        let layer_deep = cloud_layer_from_parcel(
            &deep,
            Vec3::Y,
            [1.0, 0.96, 0.9],
            80_000.0,
            [0.15, 0.42, 0.95],
            3600.0,
            1.5,
        );
        assert!((layer_shallow.base_m - shallow.lcl_m).abs() < 1e-6);
        assert!((layer_deep.base_m - deep.lcl_m).abs() < 1e-6);
        assert_eq!(layer_shallow.kind, CloudType::Cumulus);
        assert_eq!(layer_deep.kind, CloudType::Cumulonimbus);
        assert!(layer_deep.thickness_m() > 2.0 * layer_shallow.thickness_m());
    }

    /// Verifies valley_fog_medium activates dense ground fog below VALLEY_FOG_TOP_M at dew point and clears in dry air.
    #[test]
    fn valley_fog_medium_toggles_by_dew_point_saturation() {
        let dry = valley_fog_medium(24.0, 12.0, 0.0);
        assert!(!dry.is_active());
        assert_eq!(dry.extinction_at(Vec3::new(0.0, 15.0, 0.0)), 0.0);

        let foggy = valley_fog_medium(9.5, 9.5, 0.25);
        assert!(foggy.is_active());
        let floor_ext = foggy.extinction_at(Vec3::new(0.0, 15.0, 0.0));
        let ridge_ext = foggy.extinction_at(Vec3::new(0.0, VALLEY_FOG_TOP_M + 40.0, 0.0));
        assert!(floor_ext >= 0.005);
        assert!(ridge_ext < floor_ext * 0.25);
    }

    fn fnv1a_u32_words(words: &[u32]) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &w in words {
            for b in w.to_le_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        h
    }

    /// Required acceptance test (`cloud_scene_first_frame_unchanged_from_golden`):
    /// verifies the first encoded command buffer from `CloudSceneView::new()` matches
    /// the pre-change golden digest at both 640×360 and 1140×400 with 0 differing words.
    #[test]
    fn cloud_scene_first_frame_unchanged_from_golden() {
        const GOLDEN_WORDS: usize = 434_718;
        #[cfg(target_pointer_width = "64")]
        const GOLDEN_640_360: u64 = 0x3dc5_d371_fbc0_258f;
        #[cfg(target_pointer_width = "32")]
        const GOLDEN_640_360: u64 = 0x9784_971d_0b4b_7209;
        #[cfg(target_pointer_width = "64")]
        const GOLDEN_1140_400: u64 = 0xe560_cb19_3092_fda0;
        #[cfg(target_pointer_width = "32")]
        const GOLDEN_1140_400: u64 = 0x1630_11b8_531e_2626;

        let mut view_a = CloudSceneView::new().expect("cloud scene 640x360");
        let len_a = view_a.render_frame(640, 360);
        assert_eq!(len_a, GOLDEN_WORDS);
        let hash_a = fnv1a_u32_words(view_a.out.words());
        assert_eq!(
            hash_a, GOLDEN_640_360,
            "first 640x360 frame command buffer diverged from golden {GOLDEN_640_360:#018x}, got {hash_a:#018x}"
        );

        let mut view_b = CloudSceneView::new().expect("cloud scene 1140x400");
        let len_b = view_b.render_frame(1140, 400);
        assert_eq!(len_b, GOLDEN_WORDS);
        let hash_b = fnv1a_u32_words(view_b.out.words());
        assert_eq!(
            hash_b, GOLDEN_1140_400,
            "first 1140x400 frame command buffer diverged from golden {GOLDEN_1140_400:#018x}, got {hash_b:#018x}"
        );
    }

    /// Target acceptance test (`cloud_scene_view_new_cost`): verifies native
    /// `CloudSceneView::new()` stays <= 50% of its pre-change baseline cost
    /// relative to `reference_work_loop` (~2.08× median vs ~7.5× pre-change;
    /// 3.20× ceiling gives ~1.5× headroom while enforcing <= 50% of baseline).
    #[test]
    #[ignore = "same_run_ratio"]
    fn cloud_scene_view_new_cost() {
        const REF_ITERS: u32 = 60_000_000;
        const PRE_CHANGE_BASELINE_RATIO: f64 = 7.5;
        const MAX_PERCENT_OF_BASELINE: f64 = 50.0;
        const MAX_RATIO: f64 = 3.20;
        let mut last_size = 0u32;
        let measurement = simbiguity_core::timing::measure_interleaved_ratio(
            5,
            || {
                let view = CloudSceneView::new().expect("cloud scene");
                last_size = core::hint::black_box(view.cloud_volume.size);
            },
            || {
                let _ = simbiguity_core::timing::reference_work_loop(REF_ITERS);
            },
        );
        let percent_of_baseline = (measurement.median_ratio / PRE_CHANGE_BASELINE_RATIO) * 100.0;
        std::println!(
            "cloud_scene_view_new_cost: {:.1}% of baseline (median={:.3}x, {:.2} ms / {:.2} ms), ratios={:?}",
            percent_of_baseline,
            measurement.median_ratio,
            measurement.median_subject_ms,
            measurement.median_reference_ms,
            measurement.ratios,
        );
        assert_eq!(last_size, CLOUD_VOLUME_SIZE);
        if cfg!(not(coverage)) {
            assert!(
                percent_of_baseline <= MAX_PERCENT_OF_BASELINE,
                "cloud_scene_view_new_cost: {percent_of_baseline:.1}% > {MAX_PERCENT_OF_BASELINE:.1}% of baseline"
            );
        }
        if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
            &measurement,
            MAX_RATIO,
            cfg!(not(coverage)),
            "cloud_scene_view_new_cost",
        ) {
            panic!("{msg}");
        }
    }
}
