//! Reusable outdoor ground adapter (`GroundLayers`), bilinear simulation
//! field grid (`GroundField`), and scene-attachment helpers (`attach_layered_ground`,
//! `build_outdoor_sky_ibl`, `apply_outdoor_atmosphere`).

use alloc::vec::Vec;

use simbiguity_math::{float, Vec3};

use crate::clipmap::{ClipmapConfig, Heightfield};
use crate::ground_layers::{eval_ground_layers, GroundFieldSample, GroundLayerWeights};
use crate::ibl::{Sh9, SkyIbl, IBL_MIP_COUNT, IBL_TILE_INNER, IBL_TILE_SIZE};
use crate::media::Atmosphere;
use crate::scene::{Daylight, Maps, Material, Scene, TextureId};
use crate::terrain_atlas::bake_terrain_material_atlas;

/// Optional 2D regular-grid simulation field bilinearly sampled over a world
/// XZ footprint by [`GroundLayers`].
#[derive(Debug, Clone, Copy)]
pub struct GroundField<'a> {
    /// Grid samples along X.
    pub width: usize,
    /// Grid samples along Z.
    pub depth: usize,
    /// World X of sample `(0, 0)`.
    pub origin_x: f64,
    /// World Z of sample `(0, 0)`.
    pub origin_z: f64,
    /// Total X span covered by the grid (`> 0`).
    pub span_x: f64,
    /// Total Z span covered by the grid (`> 0`).
    pub span_z: f64,
    /// Row-major (`iz * width + ix`) field values.
    pub values: &'a [f32],
    /// Value returned outside the grid footprint (`None` clamps to border).
    pub outside: Option<f32>,
}

impl<'a> GroundField<'a> {
    /// Creates a field grid spanning `[origin_x, origin_x + span_x] × [origin_z, origin_z + span_z]`.
    pub const fn new(
        width: usize,
        depth: usize,
        origin_x: f64,
        origin_z: f64,
        span_x: f64,
        span_z: f64,
        values: &'a [f32],
    ) -> GroundField<'a> {
        GroundField {
            width,
            depth,
            origin_x,
            origin_z,
            span_x,
            span_z,
            values,
            outside: Some(0.0),
        }
    }

    /// Sets the fallback value outside the grid footprint (`None` clamps to edges).
    pub const fn with_outside(mut self, outside: Option<f32>) -> GroundField<'a> {
        self.outside = outside;
        self
    }

    /// Bilinearly samples the field at world `(x, z)`.
    pub fn sample(&self, x: f64, z: f64) -> f32 {
        if self.width == 0 || self.depth == 0 || self.span_x <= 0.0 || self.span_z <= 0.0 {
            return self.outside.unwrap_or(0.0);
        }
        let u = (x - self.origin_x) / self.span_x;
        let v = (z - self.origin_z) / self.span_z;
        if let Some(out) = self.outside {
            if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
                return out;
            }
        }
        let gx = (u.clamp(0.0, 1.0)) * (self.width - 1) as f64;
        let gz = (v.clamp(0.0, 1.0)) * (self.depth - 1) as f64;
        let x0 = (float::floor(gx) as usize).min(self.width - 1);
        let z0 = (float::floor(gz) as usize).min(self.depth - 1);
        let x1 = (x0 + 1).min(self.width - 1);
        let z1 = (z0 + 1).min(self.depth - 1);
        let fx = (gx - x0 as f64) as f32;
        let fz = (gz - z0 as f64) as f32;
        let get = |ix: usize, iz: usize| -> f32 {
            self.values
                .get(iz * self.width + ix)
                .copied()
                .unwrap_or(0.0)
        };
        let a = get(x0, z0);
        let b = get(x1, z0);
        let c = get(x0, z1);
        let d = get(x1, z1);
        let top = a + (b - a) * fx;
        let bot = c + (d - c) * fx;
        top + (bot - top) * fz
    }
}

/// Reusable outdoor ground adapter composing any [`Heightfield`] with optional
/// simulation field grids (`snow_depth`, `burned_fraction`, `wetness`,
/// `lava_temperature`, `lava_thickness`, `ice_thickness`, `firn_fraction`,
/// `sand_cover`, `flow`, `sediment`).
///
/// Implements [`Heightfield`] directly so any demo can drive
/// [`crate::Clipmap::update_layered`] with its own simulation fields and get
/// landscape's 8-layer materials, triplanar cliffs, parallax, and micro-detail.
pub struct GroundLayers<'a> {
    /// Underlying elevation source.
    pub heightfield: &'a dyn Heightfield,
    /// Optional snowpack depth grid, metres.
    pub snow_depth: Option<GroundField<'a>>,
    /// Optional wildfire burned fraction grid (`0..=1`).
    pub burned_fraction: Option<GroundField<'a>>,
    /// Optional surface wetness grid (`0..=1`).
    pub wetness: Option<GroundField<'a>>,
    /// Optional lava temperature grid, Kelvin.
    pub lava_temperature: Option<GroundField<'a>>,
    /// Optional lava flow thickness grid, metres.
    pub lava_thickness: Option<GroundField<'a>>,
    /// Optional glacier ice thickness grid, metres.
    pub ice_thickness: Option<GroundField<'a>>,
    /// Optional glacier firn fraction grid (`0..=1`).
    pub firn_fraction: Option<GroundField<'a>>,
    /// Optional sand cover grid (`0..=1`).
    pub sand_cover: Option<GroundField<'a>>,
    /// Optional flow accumulation grid (`0..=1`).
    pub flow: Option<GroundField<'a>>,
    /// Optional sediment cover grid (`0..=1`).
    pub sediment: Option<GroundField<'a>>,
    /// Baseline soil moisture when no moisture variation is supplied (`0.42`).
    pub base_moisture: f32,
    /// Uniform volcanic basalt cover floor (`0.0` for non-volcanic worlds).
    pub base_basalt: f32,
    /// Scale mapping render height to physical elevation metres (`1.0`).
    pub elevation_scale: f32,
    /// Elevation offset in physical metres (`0.0`).
    pub elevation_offset: f32,
}

impl<'a> GroundLayers<'a> {
    /// Wraps `heightfield` with default outdoor material rules and no optional
    /// simulation field overlays attached yet.
    pub fn new(heightfield: &'a dyn Heightfield) -> GroundLayers<'a> {
        GroundLayers {
            heightfield,
            snow_depth: None,
            burned_fraction: None,
            wetness: None,
            lava_temperature: None,
            lava_thickness: None,
            ice_thickness: None,
            firn_fraction: None,
            sand_cover: None,
            flow: None,
            sediment: None,
            base_moisture: 0.42,
            base_basalt: 0.0,
            elevation_scale: 1.0,
            elevation_offset: 0.0,
        }
    }

    /// Attaches a snow-depth field grid (metres) driving `TERRAIN_LAYER_SNOW`.
    pub fn with_snow_depth(mut self, field: GroundField<'a>) -> GroundLayers<'a> {
        self.snow_depth = Some(field);
        self
    }

    /// Attaches a burned-fraction field grid (`0..=1`) driving char and ash.
    pub fn with_burned_fraction(mut self, field: GroundField<'a>) -> GroundLayers<'a> {
        self.burned_fraction = Some(field);
        self
    }

    /// Attaches a surface wetness field grid (`0..=1`) driving darkened glossy soil.
    pub fn with_wetness(mut self, field: GroundField<'a>) -> GroundLayers<'a> {
        self.wetness = Some(field);
        self
    }

    /// Attaches a lava temperature field grid (Kelvin) for black-body emission.
    pub fn with_lava_temperature(mut self, field: GroundField<'a>) -> GroundLayers<'a> {
        self.lava_temperature = Some(field);
        self
    }

    /// Attaches a lava thickness field grid (metres) for cooled basalt crust.
    pub fn with_lava_thickness(mut self, field: GroundField<'a>) -> GroundLayers<'a> {
        self.lava_thickness = Some(field);
        self
    }

    /// Attaches glacier ice thickness (metres) and firn fraction (`0..=1`) grids.
    pub fn with_glacier_ice(
        mut self,
        thickness: GroundField<'a>,
        firn: GroundField<'a>,
    ) -> GroundLayers<'a> {
        self.ice_thickness = Some(thickness);
        self.firn_fraction = Some(firn);
        self
    }

    /// Attaches an aeolian/coastal sand cover grid (`0..=1`).
    pub fn with_sand_cover(mut self, field: GroundField<'a>) -> GroundLayers<'a> {
        self.sand_cover = Some(field);
        self
    }

    /// Sets baseline soil moisture (`0..=1`) and volcanic basalt floor (`0..=1`).
    pub fn with_baseline(mut self, moisture: f32, basalt: f32) -> GroundLayers<'a> {
        self.base_moisture = moisture.clamp(0.0, 1.0);
        self.base_basalt = basalt.clamp(0.0, 1.0);
        self
    }

    /// Sets physical elevation mapping (`phys_elev = h * scale + offset`).
    pub fn with_elevation_mapping(mut self, scale: f32, offset: f32) -> GroundLayers<'a> {
        self.elevation_scale = scale;
        self.elevation_offset = offset;
        self
    }

    /// Samples all attached simulation fields and surface slope at `(x, z)`.
    pub fn sample_fields_at(&self, x: f64, z: f64, spacing: f64) -> GroundFieldSample {
        let s = spacing.max(1e-3);
        let h = self.heightfield.height_at(x, z);
        let hx = (self.heightfield.height_at(x + s, z) - self.heightfield.height_at(x - s, z))
            / (2.0 * s);
        let hz = (self.heightfield.height_at(x, z + s) - self.heightfield.height_at(x, z - s))
            / (2.0 * s);
        let n = Vec3::new(-hx, 1.0, -hz).normalize().unwrap_or(Vec3::Y);
        let slope = float::sqrt((1.0 - n.y * n.y).max(0.0)) as f32;
        let (_, l_code) = self.heightfield.surface_at(x, z);
        GroundFieldSample {
            elevation: (h as f32) * self.elevation_scale + self.elevation_offset,
            slope,
            moisture: self.base_moisture,
            snow_depth_m: self.snow_depth.map_or(0.0, |f| f.sample(x, z)),
            burned_fraction: self.burned_fraction.map_or(0.0, |f| f.sample(x, z)),
            wetness: self.wetness.map_or(0.0, |f| f.sample(x, z)),
            lava_temperature_k: self.lava_temperature.map_or(295.0, |f| f.sample(x, z)),
            lava_thickness_m: self.lava_thickness.map_or(0.0, |f| f.sample(x, z)),
            basalt_cover: self.base_basalt,
            ice_thickness_m: self.ice_thickness.map_or(0.0, |f| f.sample(x, z)),
            firn_fraction: self.firn_fraction.map_or(0.0, |f| f.sample(x, z)),
            sand_cover: self.sand_cover.map_or(0.0, |f| f.sample(x, z)),
            flow: self.flow.map_or(0.0, |f| f.sample(x, z)),
            sediment: self.sediment.map_or(0.0, |f| f.sample(x, z)),
            strata: l_code,
            ..GroundFieldSample::default()
        }
    }

    /// Evaluates [`GroundLayerWeights`] at `(x, z)`.
    pub fn evaluate_at(&self, x: f64, z: f64, spacing: f64) -> GroundLayerWeights {
        let sample = self.sample_fields_at(x, z, spacing);
        eval_ground_layers(&sample)
    }
}

impl Heightfield for GroundLayers<'_> {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        self.heightfield.height_at(x, z)
    }

    fn surface_at(&self, x: f64, z: f64) -> (u8, u8) {
        self.evaluate_at(x, z, 1.0).overlay_surface
    }

    fn ground_layers_at(&self, x: f64, z: f64, spacing: f64) -> Option<GroundLayerWeights> {
        Some(self.evaluate_at(x, z, spacing))
    }
}

/// Attaches the deterministic `4 × 2` terrain material atlas, micro-detail
/// normal map, and layered clipmap [`crate::Terrain`] to `scene`.
///
/// Register this first on a fresh [`Scene`] so GPU texture IDs `(0, 1, 2)`
/// match `streamTerrainScannedAtlas` for optional CC0 scanned-material upgrades.
#[allow(clippy::too_many_arguments)]
pub fn attach_layered_ground(
    scene: &mut Scene,
    cfg: ClipmapConfig,
    world_size: f64,
    triplanar_scale: f32,
    atlas_tile: u32,
    detail_size: u32,
    seed: u64,
) -> (TextureId, TextureId, TextureId) {
    let (alb, nra, det) = bake_terrain_material_atlas(atlas_tile, detail_size, seed);
    let alb_id = scene.add_texture(alb);
    let nra_id = scene.add_texture(nra);
    let det_id = scene.add_texture(det);
    let maps = Maps {
        albedo: Some(alb_id),
        metal_rough: Some(nra_id),
        normal: Some(det_id),
        triplanar: true,
        triplanar_scale: triplanar_scale.max(0.02),
        normal_strength: 1.20,
        parallax_scale: 0.045,
        detail_scale: 3.2,
        detail_strength: 0.65,
        macro_variation: 0.16,
        terrain_splat: true,
        ..Maps::NONE
    };
    let mat = Material::textured(maps, 1.0, 0.0);
    let terrain = scene.add_terrain(cfg, mat);
    terrain.world_size = world_size;
    terrain.clipmap.set_layered_splat(true);
    (alb_id, nra_id, det_id)
}

/// Builds a lightweight analytical outdoor [`SkyIbl`] tinted by `sky_color`
/// and calibrated so upward terrain receives `ambient_lux`.
pub fn build_outdoor_sky_ibl(ambient_lux: f64, sky_color: [f32; 3], version: u64) -> SkyIbl {
    let nits = (ambient_lux.max(0.0) / core::f64::consts::PI).max(1.0);
    let lum = (0.2126 * f64::from(sky_color[0])
        + 0.7152 * f64::from(sky_color[1])
        + 0.0722 * f64::from(sky_color[2]))
    .max(0.05);
    let tint = [
        (0.55 + 0.45 * f64::from(sky_color[0]) / lum).clamp(0.45, 1.65),
        (0.55 + 0.45 * f64::from(sky_color[1]) / lum).clamp(0.45, 1.65),
        (0.55 + 0.45 * f64::from(sky_color[2]) / lum).clamp(0.45, 1.65),
    ];
    let mut coeffs = [[0.0f64; 3]; 9];
    for c in 0..3 {
        let nc = nits * tint[c];
        coeffs[0][c] = 2.099_052_549 * nc;
        coeffs[1][c] = 1.379_369_953 * nc;
        coeffs[6][c] = 0.131_394_999 * nc;
        coeffs[8][c] = 0.227_582_813 * nc;
    }
    let atlas_width = IBL_MIP_COUNT * IBL_TILE_SIZE;
    let atlas_height = IBL_TILE_SIZE;
    let count = (atlas_width * atlas_height) as usize;
    let tr = (nits * tint[0]) as f32;
    let tg = (nits * tint[1]) as f32;
    let tb = (nits * tint[2]) as f32;
    let mut texels = Vec::with_capacity(count * 4);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut chunk = [0.0f32; 256];
        for px in chunk.chunks_exact_mut(4) {
            px[0] = tr;
            px[1] = tg;
            px[2] = tb;
            px[3] = 1.0;
        }
        let full_chunks = count / 64;
        for _ in 0..full_chunks {
            texels.extend_from_slice(&chunk);
        }
        let rem = (count % 64) * 4;
        if rem > 0 {
            texels.extend_from_slice(&chunk[..rem]);
        }
    }
    #[cfg(target_arch = "wasm32")]
    for _ in 0..count {
        texels.extend_from_slice(&[tr, tg, tb, 1.0]);
    }
    SkyIbl {
        sh: Sh9 { coeffs },
        mip_count: IBL_MIP_COUNT,
        tile_inner: IBL_TILE_INNER,
        tile_size: IBL_TILE_SIZE,
        atlas_width,
        atlas_height,
        texels,
        outdoor: true,
        version,
    }
}

/// Applies physical outdoor daylight, Rayleigh + aerosol [`Atmosphere`] sky
/// dome / distance haze, and outdoor [`SkyIbl`] to `scene`.
#[allow(clippy::too_many_arguments)]
pub fn apply_outdoor_atmosphere(
    scene: &mut Scene,
    sun_dir: Vec3,
    sun_lux: f64,
    sun_color: [f32; 3],
    sky_lux: f64,
    sky_color: [f32; 3],
    tau_r: [f64; 3],
    tau_a: [f64; 3],
    turbidity: f64,
    ev100: f64,
    ibl_version: u64,
) {
    scene.clear = [0.02, 0.04, 0.08, 1.0];
    let daylight = Daylight {
        sun_toward: sun_dir,
        sun_lux,
        sun_color,
        ambient_lux: sky_lux,
    };
    scene.set_daylight(&daylight);
    scene.ev100 = ev100;
    let sky_nits = (sky_lux / core::f64::consts::PI).max(15.0);
    scene.atmosphere = Some(Atmosphere::from_optical_depths(
        tau_r, tau_a, turbidity, sun_dir, sun_color, sun_lux, sky_color, sky_nits,
    ));
    scene.sky_ibl = Some(build_outdoor_sky_ibl(sky_lux, sky_color, ibl_version));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipmap::FlatHeightfield;
    use crate::ground_layers::TERRAIN_OVERLAY_CHAR;

    /// Bilinear field sampling interpolates interior values cleanly, returns
    /// fallback values outside bounds, clamps when `outside` is `None`, and
    /// handles degenerate grids safely.
    #[test]
    fn ground_field_samples_bilinear_and_handles_bounds() {
        let vals = [0.0f32, 1.0, 2.0, 3.0];
        let f = GroundField::new(2, 2, 0.0, 0.0, 10.0, 10.0, &vals);
        assert!((f.sample(5.0, 5.0) - 1.5).abs() < 1e-5);
        assert_eq!(f.sample(-1.0, 5.0), 0.0);

        let clamped = f.with_outside(None);
        assert!((clamped.sample(15.0, 15.0) - 3.0).abs() < 1e-5);

        let empty = GroundField::new(0, 0, 0.0, 0.0, 10.0, 10.0, &[]);
        assert_eq!(empty.sample(1.0, 1.0), 0.0);
    }

    /// `GroundLayers` wraps any `Heightfield`, composes optional simulation
    /// grids, and implements `Heightfield::ground_layers_at` for clipmap updates.
    #[test]
    fn ground_layers_adapter_drives_heightfield_and_overlays() {
        let flat = FlatHeightfield { height: 2.0 };
        let snow = [2.0f32; 4];
        let burn = [0.85f32; 4];
        let wet = [0.5f32; 4];
        let lava_t = [1200.0f32; 4];
        let lava_h = [0.4f32; 4];
        let ice = [20.0f32; 4];
        let firn = [0.2f32; 4];
        let sand = [0.1f32; 4];
        fn grid(v: &[f32]) -> GroundField<'_> {
            GroundField::new(2, 2, -5.0, -5.0, 10.0, 10.0, v)
        }
        let layers = GroundLayers::new(&flat)
            .with_snow_depth(grid(&snow))
            .with_burned_fraction(grid(&burn))
            .with_wetness(grid(&wet))
            .with_lava_temperature(grid(&lava_t))
            .with_lava_thickness(grid(&lava_h))
            .with_glacier_ice(grid(&ice), grid(&firn))
            .with_sand_cover(grid(&sand))
            .with_baseline(0.5, 0.1)
            .with_elevation_mapping(20.0, 10.0);

        assert_eq!(layers.height_at(0.0, 0.0), 2.0);
        let sampled = layers.sample_fields_at(0.0, 0.0, 1.0);
        assert!((sampled.elevation - 50.0).abs() < 1e-5);
        assert!((sampled.snow_depth_m - 2.0).abs() < 1e-5);
        assert!((sampled.burned_fraction - 0.85).abs() < 1e-5);
        let evaluated = layers.evaluate_at(0.0, 0.0, 1.0);
        assert!(evaluated.snow_weight > 0.7);
        assert!((evaluated.char_weight - 0.85).abs() < 1e-5);
        let surf = layers.surface_at(0.0, 0.0);
        assert_eq!(surf.1, TERRAIN_OVERLAY_CHAR);
        let w = layers.ground_layers_at(0.0, 0.0, 1.0).expect("weights");
        assert_eq!(w, evaluated);
        assert!(w.lava_emission[0] > 0.05);
    }

    /// `attach_layered_ground`, `build_outdoor_sky_ibl`, and
    /// `apply_outdoor_atmosphere` populate scene texture slots `(0, 1, 2)`,
    /// layered clipmap terrain, physical atmosphere, and outdoor IBL.
    #[test]
    fn attach_layered_ground_and_outdoor_atmosphere_configure_scene() {
        let mut scene = Scene::new();
        let cfg = ClipmapConfig {
            grid_size: 16,
            levels: 2,
            base_spacing: 1.0,
            min_height: -5.0,
            max_height: 25.0,
        };
        let (a, b, c) = attach_layered_ground(&mut scene, cfg, 64.0, 0.5, 16, 32, 42);
        assert_eq!((a.0, b.0, c.0), (0, 1, 2));
        assert!(scene.terrain.is_some());
        assert!(
            scene
                .terrain
                .as_ref()
                .expect("terrain")
                .clipmap
                .layered_splat
        );

        let ibl = build_outdoor_sky_ibl(8_000.0, [0.3, 0.55, 0.95], 7);
        assert!(ibl.outdoor);
        assert_eq!(ibl.version, 7);
        assert!(!ibl.texels.is_empty());

        apply_outdoor_atmosphere(
            &mut scene,
            Vec3::new(0.4, 0.7, 0.5).normalize().unwrap_or(Vec3::Y),
            60_000.0,
            [1.0, 0.96, 0.90],
            8_000.0,
            [0.3, 0.55, 0.95],
            [0.05, 0.10, 0.25],
            [0.08, 0.10, 0.12],
            2.2,
            13.6,
            3,
        );
        assert!(scene.atmosphere.is_some());
        assert!(scene.sky_ibl.is_some());
        assert!((scene.ev100 - 13.6).abs() < 1e-6);
    }
}
