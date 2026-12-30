//! Geometry clipmaps for horizon-scale outdoor terrain (Losasso & Hoppe 2004;
//! GPU variant Asirvatham & Hoppe 2005).
//!
//! A clipmap surrounds the camera with nested square rings of a fixed vertex
//! grid (`grid_size × grid_size` quads per ring), each ring twice as coarse as
//! the one inside it:
//!
//! - Level 0 is a solid square around the camera at [`ClipmapConfig::base_spacing`].
//! - Level `L ≥ 1` has grid spacing `base_spacing · 2^L`, spanning the same
//!   grid vertex count with a square hole in the middle that holds level `L − 1`
//!   plus a 1-cell L-shaped trim strip whose orientation follows the fine ring's
//!   snapped offset (`dx, dz ∈ {0, 1}`).
//!
//! ## Zero cracks between rings
//!
//! Every ring's origin snaps to multiples of `2 · spacing` (the next coarser
//! ring's spacing), so every outer border of level `L` lands exactly on grid
//! lines of level `L + 1`. Near the outer edge of each ring, odd fine vertices
//! smoothly morph from their fine height toward the linear interpolation of
//! their neighbouring coarse vertices, reaching `alpha = 1` strictly on the
//! border. At the border itself every fine vertex lies on the coarser ring's
//! edge, giving a maximum height gap of zero for any camera offset.
//!
//! ## Toroidal height atlas
//!
//! Each level caches a `(grid_size + 4)²` window of quantized 16-bit heights
//! indexed modulo the tile size (`gx.rem_euclid(tile)`). As the camera walks,
//! only the newly entered rows and columns are sampled from the [`Heightfield`]
//! (`O(grid_size)` per step instead of `O(grid_size²)`). All levels pack side
//! by side into one RGBA8 texture atlas uploaded to the GPU only when a ring
//! moves.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::{float, Vec3};

use crate::mesh::Mesh;
use crate::scene::{Material, MeshId};
use crate::terrain_material::{GroundLayerWeights, TerrainCellSample};

/// Any source of terrain elevations: a procedural landscape, an imported DEM,
/// or a flat test pattern.
pub trait Heightfield {
    /// Terrain elevation in metres at world `(x, z)` metres.
    fn height_at(&self, x: f64, z: f64) -> f64;

    /// Optional per-texel surface mask `(water_code, layer_code)` packed into
    /// the toroidal clipmap atlas's `B` and `A` channels.
    ///
    /// - `water_code`: `0` = dry, `1..=127` = river/gully flow intensity,
    ///   `128..=255` = standing lake depth.
    /// - `layer_code`: `255` (default) selects natural altitude/slope shading;
    ///   `0..=5` selects exposed bedrock strata (granite, slate, sandstone,
    ///   limestone, soil, sediment); `251..=254` select `GroundLayers` surface
    ///   overlays (tint, basalt, blue ice, char/ash).
    fn surface_at(&self, _x: f64, _z: f64) -> (u8, u8) {
        (0, 255)
    }

    /// Optional per-texel physical simulation fields (slope, moisture, snow,
    /// flow accumulation, sediment and footpath mask) used when
    /// [`Clipmap::layered_splat`] is enabled. Returning `None` derives default
    /// weights from [`Heightfield::height_at`] and [`Heightfield::surface_at`].
    fn terrain_sample_at(&self, _x: f64, _z: f64, _spacing: f64) -> Option<TerrainCellSample> {
        None
    }

    /// Optional simulation-driven [`GroundLayerWeights`] evaluated directly
    /// from [`crate::terrain_material::GroundLayers`] (snow depth, burned
    /// fraction, wetness, lava basalt, glacial ice, or satellite biome tint).
    /// When `Some`, [`Clipmap::update_layered`] packs its splat weights,
    /// overlay surface mode, and far-ground colour/roughness directly.
    fn ground_layers_at(&self, _x: f64, _z: f64, _spacing: f64) -> Option<GroundLayerWeights> {
        None
    }
}

/// A perfectly flat heightfield at a constant elevation (useful for empty
/// worlds and tests).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlatHeightfield {
    /// Constant elevation, metres.
    pub height: f64,
}

impl Default for FlatHeightfield {
    fn default() -> FlatHeightfield {
        FlatHeightfield { height: 0.0 }
    }
}

impl Heightfield for FlatHeightfield {
    fn height_at(&self, _x: f64, _z: f64) -> f64 {
        self.height
    }
}

/// Adapts any closure `Fn(f64, f64) -> f64` into a [`Heightfield`].
#[derive(Debug, Clone, Copy)]
pub struct FnHeightfield<F>(pub F);

impl<F: Fn(f64, f64) -> f64> Heightfield for FnHeightfield<F> {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        (self.0)(x, z)
    }
}

/// A regular-grid digital elevation model (DEM) sampled with bilinear
/// interpolation and clamped outside its footprint.
#[derive(Debug, Clone, PartialEq)]
pub struct DemHeightfield {
    /// Samples across X (must be `≥ 2` for interpolation).
    pub width: usize,
    /// Samples across Z (must be `≥ 2` for interpolation).
    pub depth: usize,
    /// Metres between adjacent samples.
    pub cell_size: f64,
    /// World X of sample `(0, 0)`, metres.
    pub origin_x: f64,
    /// World Z of sample `(0, 0)`, metres.
    pub origin_z: f64,
    /// Row-major (`z * width + x`) elevations in metres.
    pub heights: Vec<f32>,
}

impl DemHeightfield {
    /// Reads sample `(ix, iz)` clamped to the grid bounds (0 if empty).
    fn sample(&self, ix: usize, iz: usize) -> f64 {
        if self.width == 0 || self.depth == 0 || self.heights.is_empty() {
            return 0.0;
        }
        let cx = ix.min(self.width - 1);
        let cz = iz.min(self.depth - 1);
        f64::from(
            self.heights
                .get(cz * self.width + cx)
                .copied()
                .unwrap_or(0.0),
        )
    }
}

impl Heightfield for DemHeightfield {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        if self.width == 0 || self.depth == 0 || self.cell_size <= 0.0 {
            return 0.0;
        }
        let gx = simbiguity_math::clamp_f64(
            (x - self.origin_x) / self.cell_size,
            0.0,
            (self.width - 1) as f64,
        );
        let gz = simbiguity_math::clamp_f64(
            (z - self.origin_z) / self.cell_size,
            0.0,
            (self.depth - 1) as f64,
        );
        let x0 = float::floor(gx) as usize;
        let z0 = float::floor(gz) as usize;
        let x1 = (x0 + 1).min(self.width - 1);
        let z1 = (z0 + 1).min(self.depth - 1);
        let fx = gx - x0 as f64;
        let fz = gz - z0 as f64;
        let h00 = self.sample(x0, z0);
        let h10 = self.sample(x1, z0);
        let h01 = self.sample(x0, z1);
        let h11 = self.sample(x1, z1);
        let h0 = h00 + (h10 - h00) * fx;
        let h1 = h01 + (h11 - h01) * fx;
        h0 + (h1 - h0) * fz
    }
}

/// A deterministic multi-octave procedural landscape heightfield (hills, a
/// broad valley and distant mountain ridges) for outdoor worlds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProceduralTerrain {
    /// Deterministic seed controlling ridge and hill layout.
    pub seed: u64,
    /// Vertical amplitude scale, metres (default `220.0`).
    pub amplitude: f64,
    /// Base horizontal wavelength of major ridges, metres (default `1400.0`).
    pub wavelength: f64,
}

impl Default for ProceduralTerrain {
    fn default() -> ProceduralTerrain {
        ProceduralTerrain {
            seed: 42,
            amplitude: 220.0,
            wavelength: 1400.0,
        }
    }
}

impl ProceduralTerrain {
    /// Creates a procedural mountain-and-valley heightfield from `seed`.
    pub const fn new(seed: u64) -> ProceduralTerrain {
        ProceduralTerrain {
            seed,
            amplitude: 220.0,
            wavelength: 1400.0,
        }
    }

    fn hash2(&self, ix: i64, iz: i64) -> f64 {
        let mut h = (ix as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ (iz as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)
            ^ self.seed.wrapping_mul(0x94D0_49BB_1331_11EB);
        h ^= h >> 30;
        h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h ^= h >> 27;
        h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
        h ^= h >> 31;
        ((h >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
    }

    fn value_noise(&self, x: f64, z: f64) -> f64 {
        let ix = float::floor(x) as i64;
        let iz = float::floor(z) as i64;
        let fx = x - ix as f64;
        let fz = z - iz as f64;
        let ux = fx * fx * (3.0 - 2.0 * fx);
        let uz = fz * fz * (3.0 - 2.0 * fz);
        let a = self.hash2(ix, iz);
        let b = self.hash2(ix + 1, iz);
        let c = self.hash2(ix, iz + 1);
        let d = self.hash2(ix + 1, iz + 1);
        (a + (b - a) * ux) + ((c + (d - c) * ux) - (a + (b - a) * ux)) * uz
    }

    fn fbm(&self, x: f64, z: f64, octaves: usize) -> f64 {
        let mut sum = 0.0;
        let mut amp = 0.5;
        let mut freq = 1.0;
        let mut norm = 0.0;
        for _ in 0..octaves {
            sum += amp * self.value_noise(x * freq, z * freq);
            norm += amp;
            freq *= 2.03;
            amp *= 0.48;
        }
        if norm > 0.0 {
            sum / norm
        } else {
            0.0
        }
    }

    fn ridged(&self, x: f64, z: f64, octaves: usize) -> f64 {
        let mut sum = 0.0;
        let mut amp = 0.55;
        let mut freq = 1.0;
        let mut norm = 0.0;
        for _ in 0..octaves {
            let n = self.value_noise(x * freq + 17.3, z * freq - 9.1);
            let r = 1.0 - float::abs(2.0 * n - 1.0);
            sum += amp * r * r;
            norm += amp;
            freq *= 2.11;
            amp *= 0.45;
        }
        if norm > 0.0 {
            sum / norm
        } else {
            0.0
        }
    }
}

impl Heightfield for ProceduralTerrain {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        let inv = 1.0 / self.wavelength.max(1.0);
        let nx = x * inv;
        let nz = z * inv;

        // Broad rolling hills + sharper ridged alpine crests further out.
        let rolling = self.fbm(nx * 1.4, nz * 1.4, 4);
        let ridges = self.ridged(nx * 0.95, nz * 0.95, 4);

        // Distance from the starting hilltop (0, 0): keep a gentle walkable
        // scenic overlook around the origin, a valley immediately ahead (-Z),
        // and tall distant mountain ridges 1.2–3.8 km away.
        let r2 = x * x + z * z;
        let r = float::sqrt(r2);

        // Scenic starting knoll at (0, 0) ~ 58 m high, sloping gently down into
        // the foreground valley toward -Z so you look out across rocks to far ridges.
        let overlook = 58.0 * float::exp(-r2 / (220.0 * 220.0));
        // Valley basin carved around (0, -450) so sightlines open toward distant ridges.
        let vx = x;
        let vz = z + 450.0;
        let valley = 1.0 - 0.65 * float::exp(-(vx * vx + vz * vz) / (420.0 * 420.0));

        // Distant mountain ring grows smoothly beyond 900 m so the horizon has
        // dramatic blue-grey (noon) / golden (sunset) ridges.
        let far_t = ((r - 650.0) / 1400.0).clamp(0.0, 1.0);
        let far_mask = far_t * far_t * (3.0 - 2.0 * far_t);

        let base_hills =
            self.amplitude * (0.28 * rolling + 0.72 * ridges * (0.35 + 0.95 * far_mask));
        let detail = 4.5 * (self.fbm(x * 0.015, z * 0.015, 2) - 0.5);
        (overlook + base_hills * valley + detail).max(0.0)
    }
}

/// Surface unit normal of `hf` at `(x, z)` via central differences at step
/// `spacing` metres.
pub fn heightfield_normal(hf: &impl Heightfield, x: f64, z: f64, spacing: f64) -> Vec3 {
    let s = spacing.max(1e-3);
    let hx = (hf.height_at(x + s, z) - hf.height_at(x - s, z)) / (2.0 * s);
    let hz = (hf.height_at(x, z + s) - hf.height_at(x, z - s)) / (2.0 * s);
    Vec3::new(-hx, 1.0, -hz).normalize().unwrap_or(Vec3::Y)
}

/// Configuration for a geometry clipmap.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipmapConfig {
    /// Quads along each side of one ring. Rounded up to a multiple of 4 (`≥ 8`).
    /// Default `64` (`65 × 65` vertices per ring).
    pub grid_size: usize,
    /// Number of nested rings (level 0 solid center + `levels - 1` outer rings).
    /// Default `7` (with `grid_size = 64` and `base_spacing = 2.0`, covers a
    /// `8192 m` diameter = `4 km` radius to the horizon).
    pub levels: usize,
    /// Grid cell spacing of the finest level (level 0), metres. Default `2.0`.
    pub base_spacing: f64,
    /// Minimum height representable in the 16-bit toroidal atlas, metres.
    pub min_height: f64,
    /// Maximum height representable in the 16-bit toroidal atlas, metres.
    pub max_height: f64,
}

impl Default for ClipmapConfig {
    fn default() -> ClipmapConfig {
        ClipmapConfig {
            grid_size: 64,
            levels: 7,
            base_spacing: 2.0,
            min_height: -20.0,
            max_height: 380.0,
        }
    }
}

impl ClipmapConfig {
    /// Validated quad count along one side (multiple of 4, at least 8).
    pub fn validated_grid_size(&self) -> usize {
        let g = self.grid_size.max(8);
        (g + 3) & !3
    }

    /// Validated ring count (at least 1).
    pub fn validated_levels(&self) -> usize {
        self.levels.max(1)
    }

    /// Toroidal height tile resolution per level (`grid_size + 4` to hold the
    /// `grid_size + 1` vertices plus 1-cell border margin for normals & morphing).
    pub fn tile_size(&self) -> usize {
        self.validated_grid_size() + 4
    }

    /// World spacing of ring `level`, metres (`base_spacing * 2^level`).
    pub fn level_spacing(&self, level: usize) -> f64 {
        self.base_spacing.max(1e-3) * f64::from(1u32 << (level.min(30) as u32))
    }

    /// Half-width of ring `level` in world metres.
    pub fn level_half_extent(&self, level: usize) -> f64 {
        (self.validated_grid_size() / 2) as f64 * self.level_spacing(level)
    }

    /// Quantizes elevation `h` into 16-bit `[0..=65535]`.
    pub fn encode_height_u16(&self, h: f64) -> u16 {
        let span = (self.max_height - self.min_height).max(1e-3);
        let t = ((h - self.min_height) / span).clamp(0.0, 1.0);
        float::floor(t * 65535.0 + 0.5) as u16
    }

    /// Decodes a 16-bit height back into metres.
    pub fn decode_height_u16(&self, q: u16) -> f64 {
        let span = (self.max_height - self.min_height).max(1e-3);
        self.min_height + (f64::from(q) / 65535.0) * span
    }
}

/// Index ranges packed inside the shared coarse ring mesh: the outer ring plus
/// the four 1-cell L-shaped trim strips for `(dx, dz) ∈ {0, 1}²`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RingIndexSlices {
    /// Index count of the outer ring (all quads outside the center hole).
    pub outer_count: u32,
    /// `(first_index, index_count)` for each trim `(dx | (dz << 1))`.
    pub trims: [(u32, u32); 4],
}

/// Builds the solid level-0 grid mesh (`grid_size × grid_size` quads).
///
/// Vertex positions store integer grid coordinates `(ix, 0, iz)` with
/// `ix, iz ∈ [-grid_size/2 ..= grid_size/2]`. Every quad splits along the
/// `(ix, iz) → (ix + 1, iz + 1)` diagonal so coarse-edge morphing matches
/// triangulation exactly.
pub fn build_center_mesh(grid_size: usize) -> Mesh {
    let n = (grid_size.max(8) + 3) & !3;
    let half = (n / 2) as i32;
    let side = n + 1;
    let mut vertices = Vec::with_capacity(side * side * 6);
    for iz in -half..=half {
        for ix in -half..=half {
            vertices.extend_from_slice(&[ix as f32, 0.0, iz as f32, 0.0, 1.0, 0.0]);
        }
    }
    let mut indices = Vec::with_capacity(n * n * 6);
    for qz in 0..n {
        for qx in 0..n {
            push_quad(&mut indices, side, qx, qz);
        }
    }
    Mesh {
        vertices,
        indices,
        surface: Vec::new(),
    }
}

/// Builds the shared coarse ring mesh (same `(grid_size + 1)²` vertices as the
/// center mesh) together with [`RingIndexSlices`] for the outer ring and the
/// four 1-cell L-shaped trim configurations.
pub fn build_ring_mesh(grid_size: usize) -> (Mesh, RingIndexSlices) {
    let n = (grid_size.max(8) + 3) & !3;
    let half = (n / 2) as i32;
    let quarter = (n / 4) as i32;
    let side = n + 1;
    let mut vertices = Vec::with_capacity(side * side * 6);
    for iz in -half..=half {
        for ix in -half..=half {
            vertices.extend_from_slice(&[ix as f32, 0.0, iz as f32, 0.0, 1.0, 0.0]);
        }
    }
    let mut indices = Vec::new();
    // Outer ring: every quad outside [-quarter .. quarter + 1)²
    for iz in -half..half {
        for ix in -half..half {
            let in_hole = ix >= -quarter && ix <= quarter && iz >= -quarter && iz <= quarter;
            if !in_hole {
                push_quad(
                    &mut indices,
                    side,
                    (ix + half) as usize,
                    (iz + half) as usize,
                );
            }
        }
    }
    let outer_count = indices.len() as u32;

    // Four L-trim configurations: inside [-quarter .. quarter + 1)² but
    // outside the fine level's footprint [dx - quarter .. dx + quarter) × [dz - quarter .. dz + quarter).
    let mut trims = [(0u32, 0u32); 4];
    for dz in 0..2i32 {
        for dx in 0..2i32 {
            let first = indices.len() as u32;
            for iz in -quarter..=quarter {
                for ix in -quarter..=quarter {
                    let in_fine = ix >= dx - quarter
                        && ix < dx + quarter
                        && iz >= dz - quarter
                        && iz < dz + quarter;
                    if !in_fine {
                        push_quad(
                            &mut indices,
                            side,
                            (ix + half) as usize,
                            (iz + half) as usize,
                        );
                    }
                }
            }
            let count = indices.len() as u32 - first;
            trims[(dx as usize) | ((dz as usize) << 1)] = (first, count);
        }
    }
    (
        Mesh {
            vertices,
            indices,
            surface: Vec::new(),
        },
        RingIndexSlices { outer_count, trims },
    )
}

fn push_quad(indices: &mut Vec<u32>, side: usize, qx: usize, qz: usize) {
    let i00 = (qz * side + qx) as u32;
    let i10 = (qz * side + qx + 1) as u32;
    let i01 = ((qz + 1) * side + qx) as u32;
    let i11 = ((qz + 1) * side + qx + 1) as u32;
    // CCW when seen from +Y, splitting along diagonal (i00, i11).
    indices.extend_from_slice(&[i00, i01, i11, i00, i11, i10]);
}

/// Morph factor `α ∈ [0, 1]` for a vertex at integer grid offset `(ix, iz)`
/// within a ring of half-width `half`. Zero in the interior, ramping linearly
/// across the outer 25 % of the ring and reaching `1.0` strictly at the border.
pub fn transition_alpha(ix: i32, iz: i32, half: i32) -> f64 {
    let d = ix.abs().max(iz.abs()) as f64;
    let h = half.max(1) as f64;
    let start = h * 0.75;
    if d <= start {
        0.0
    } else {
        ((d - start) / (h - start)).clamp(0.0, 1.0)
    }
}

/// State of one clipmap level, including its snapped integer origin and
/// toroidal 16-bit height cache.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipmapLevel {
    /// Ring index (`0` = finest).
    pub level: usize,
    /// World metres per grid cell (`base_spacing · 2^level`).
    pub spacing: f64,
    /// Snapped origin in integer grid coordinates (always even so borders align
    /// with `level + 1`).
    pub origin_gx: i64,
    /// Snapped origin in integer grid coordinates (always even).
    pub origin_gz: i64,
    /// Trim configuration `(dx, dz)` relative to level `level - 1` (`0..=1`).
    pub trim_dx: u8,
    /// Trim configuration `(dx, dz)` relative to level `level - 1` (`0..=1`).
    pub trim_dz: u8,
    /// Toroidal tile side length (`grid_size + 4`).
    pub tile_size: usize,
    /// Minimum cached grid coordinate along X (valid once `initialized`).
    pub(crate) cache_min_gx: i64,
    /// Minimum cached grid coordinate along Z (valid once `initialized`).
    pub(crate) cache_min_gz: i64,
    /// Whether the toroidal cache has been populated at least once.
    pub(crate) initialized: bool,
    /// Toroidal 16-bit quantized heights (`tile_size × tile_size`).
    pub(crate) heights_u16: Vec<u16>,
    /// Toroidal packed `(water_code | (layer_code << 8))` surface attributes.
    pub(crate) attrs_u16: Vec<u16>,
    /// Toroidal packed RGBA8 splat A, splat B, and far-colour/roughness bands
    /// (`3 * tile_size * tile_size`, populated when [`Clipmap::layered_splat`] is
    /// enabled).
    pub(crate) layered_rgba: Vec<u32>,
    /// Last update's number of texels freshly evaluated from the heightfield.
    pub last_updated_texels: usize,
}

impl ClipmapLevel {
    fn new(level: usize, config: &ClipmapConfig) -> ClipmapLevel {
        let tile = config.tile_size();
        ClipmapLevel {
            level,
            spacing: config.level_spacing(level),
            origin_gx: 0,
            origin_gz: 0,
            trim_dx: 0,
            trim_dz: 0,
            tile_size: tile,
            cache_min_gx: 0,
            cache_min_gz: 0,
            initialized: false,
            heights_u16: vec![0; tile * tile],
            attrs_u16: vec![0xFF00; tile * tile],
            layered_rgba: Vec::new(),
            last_updated_texels: 0,
        }
    }

    /// Constructs a mirror [`ClipmapLevel`] from scene-wire metadata (the
    /// renderer's frame pass reads only level geometry metadata and the packed
    /// [`Clipmap::atlas_rgba`] buffer, never the heightfield staging caches).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn from_wire(
        level: usize,
        spacing: f64,
        origin_gx: i64,
        origin_gz: i64,
        trim_dx: u8,
        trim_dz: u8,
        tile_size: usize,
    ) -> ClipmapLevel {
        ClipmapLevel {
            level,
            spacing,
            origin_gx,
            origin_gz,
            trim_dx,
            trim_dz,
            tile_size,
            cache_min_gx: 0,
            cache_min_gz: 0,
            initialized: false,
            heights_u16: Vec::new(),
            attrs_u16: Vec::new(),
            layered_rgba: Vec::new(),
            last_updated_texels: 0,
        }
    }

    /// World-space origin `(x, z)` of this level, metres.
    pub fn world_origin(&self) -> (f64, f64) {
        (
            self.origin_gx as f64 * self.spacing,
            self.origin_gz as f64 * self.spacing,
        )
    }

    /// Index of the trim slice (`0..4`) for this level's inner hole.
    pub fn trim_index(&self) -> usize {
        (self.trim_dx as usize & 1) | ((self.trim_dz as usize & 1) << 1)
    }

    /// Reads the cached 16-bit height at integer grid coordinate `(gx, gz)`.
    pub fn cached_u16(&self, gx: i64, gz: i64) -> u16 {
        let t = self.tile_size as i64;
        let tx = gx.rem_euclid(t) as usize;
        let tz = gz.rem_euclid(t) as usize;
        self.heights_u16[tz * self.tile_size + tx]
    }

    fn fill_slot_height(
        &mut self,
        slot: usize,
        wx: f64,
        wz: f64,
        config: &ClipmapConfig,
        hf: &dyn Heightfield,
    ) {
        let h = hf.height_at(wx, wz);
        self.heights_u16[slot] = config.encode_height_u16(h);
        let (w_code, l_code) = hf.surface_at(wx, wz);
        self.attrs_u16[slot] = u16::from(w_code) | (u16::from(l_code) << 8);
    }

    /// Updates this level's snapped origin and incrementally fills only the
    /// newly uncovered rows/columns using `fill`.
    pub(crate) fn update_with(
        &mut self,
        cam_x: f64,
        cam_z: f64,
        config: &ClipmapConfig,
        mut fill: impl FnMut(&mut Self, usize, f64, f64),
    ) -> bool {
        let step = 2.0 * self.spacing;
        let new_ox = (float::floor(cam_x / step) as i64) * 2;
        let new_oz = (float::floor(cam_z / step) as i64) * 2;
        let half = (config.validated_grid_size() / 2) as i64;
        let new_min_gx = new_ox - half - 1;
        let new_min_gz = new_oz - half - 1;
        let t = self.tile_size as i64;

        self.origin_gx = new_ox;
        self.origin_gz = new_oz;

        if !self.initialized
            || (new_min_gx - self.cache_min_gx).abs() >= t
            || (new_min_gz - self.cache_min_gz).abs() >= t
        {
            let mut count = 0;
            for gz in new_min_gz..new_min_gz + t {
                let tz = gz.rem_euclid(t) as usize;
                let wz = gz as f64 * self.spacing;
                for gx in new_min_gx..new_min_gx + t {
                    let tx = gx.rem_euclid(t) as usize;
                    let wx = gx as f64 * self.spacing;
                    let slot = tz * self.tile_size + tx;
                    fill(self, slot, wx, wz);
                    count += 1;
                }
            }
            self.cache_min_gx = new_min_gx;
            self.cache_min_gz = new_min_gz;
            self.initialized = true;
            self.last_updated_texels = count;
            return true;
        }

        let dx = new_min_gx - self.cache_min_gx;
        let dz = new_min_gz - self.cache_min_gz;
        if dx == 0 && dz == 0 {
            self.last_updated_texels = 0;
            return false;
        }

        let mut count = 0;
        let x_range = if dx > 0 {
            (self.cache_min_gx + t)..(new_min_gx + t)
        } else {
            new_min_gx..self.cache_min_gx
        };
        for gx in x_range {
            let tx = gx.rem_euclid(t) as usize;
            let wx = gx as f64 * self.spacing;
            for gz in new_min_gz..new_min_gz + t {
                let tz = gz.rem_euclid(t) as usize;
                let wz = gz as f64 * self.spacing;
                let slot = tz * self.tile_size + tx;
                fill(self, slot, wx, wz);
                count += 1;
            }
        }

        let z_range = if dz > 0 {
            (self.cache_min_gz + t)..(new_min_gz + t)
        } else {
            new_min_gz..self.cache_min_gz
        };
        let x_overlap_start = new_min_gx.max(self.cache_min_gx);
        let x_overlap_end = (new_min_gx + t).min(self.cache_min_gx + t);
        for gz in z_range {
            let tz = gz.rem_euclid(t) as usize;
            let wz = gz as f64 * self.spacing;
            for gx in x_overlap_start..x_overlap_end {
                let tx = gx.rem_euclid(t) as usize;
                let wx = gx as f64 * self.spacing;
                let slot = tz * self.tile_size + tx;
                fill(self, slot, wx, wz);
                count += 1;
            }
        }

        self.cache_min_gx = new_min_gx;
        self.cache_min_gz = new_min_gz;
        self.last_updated_texels = count;
        true
    }
}

/// Complete geometry clipmap state: all nested rings, their toroidal height
/// caches, and the packed RGBA8 height atlas sent to the GPU.
#[derive(Debug, Clone, PartialEq)]
pub struct Clipmap {
    /// Clipmap grid and height range configuration.
    pub config: ClipmapConfig,
    /// Nested rings from `0` (finest) to `levels - 1` (coarsest).
    pub levels: Vec<ClipmapLevel>,
    /// Index slice layout of the shared coarse ring mesh.
    pub ring_slices: RingIndexSlices,
    /// Packed RGBA8 atlas texels as `u32` (`R | (G << 8) | (B << 16) | (A << 24)`),
    /// dimensions `(levels * tile_size) × (tile_size * bands)` where `bands` is
    /// `4` when [`Self::layered_splat`] is `true` (height, splat A, splat B,
    /// far colour/roughness) and `1` otherwise.
    pub(crate) atlas_rgba: Vec<u32>,
    /// When `true`, streams per-level 8-layer splat weights and far-distance
    /// colour/roughness maps into Bands 1–3 of the toroidal GPU atlas.
    pub layered_splat: bool,
    /// Number of finest rings currently active (`1..=levels.len()`). Defaults
    /// to `levels.len()`; streaming loaders may start with inner rings and
    /// expand to the full count without reallocating the atlas.
    pub active_levels: usize,
    /// Incremented whenever the atlas changes, so the frame encoder only
    /// uploads when a ring has shifted.
    pub version: u64,
}

impl Clipmap {
    /// Creates a clipmap for `config` (uninitialized until the first
    /// [`Clipmap::update`]).
    pub fn new(config: ClipmapConfig) -> Clipmap {
        let n = config.validated_grid_size();
        let num_levels = config.validated_levels();
        let tile = config.tile_size();
        let (_, ring_slices) = build_ring_mesh(n);
        let levels = (0..num_levels)
            .map(|l| ClipmapLevel::new(l, &config))
            .collect();
        Clipmap {
            config,
            levels,
            ring_slices,
            atlas_rgba: vec![0; num_levels * tile * tile],
            layered_splat: false,
            active_levels: num_levels,
            version: 0,
        }
    }

    pub(crate) fn finish_update(&mut self, dirty: bool, bands: usize) -> bool {
        for l in 1..self.levels.len() {
            let fine_ox = self.levels[l - 1].origin_gx;
            let fine_oz = self.levels[l - 1].origin_gz;
            let coarse_ox = self.levels[l].origin_gx;
            let coarse_oz = self.levels[l].origin_gz;
            let dx = (fine_ox / 2 - coarse_ox).rem_euclid(2) as u8;
            let dz = (fine_oz / 2 - coarse_oz).rem_euclid(2) as u8;
            self.levels[l].trim_dx = dx;
            self.levels[l].trim_dz = dz;
        }
        if dirty {
            self.repack_atlas(bands);
            self.version = self.version.wrapping_add(1);
        }
        dirty
    }

    #[inline(never)]
    fn update_height_dyn(&mut self, cam_x: f64, cam_z: f64, hf: &dyn Heightfield) -> bool {
        let mut dirty = false;
        let cfg = self.config;
        for level in &mut self.levels {
            if level.update_with(cam_x, cam_z, &cfg, |lv, slot, wx, wz| {
                lv.fill_slot_height(slot, wx, wz, &cfg, hf);
            }) {
                dirty = true;
            }
        }
        self.finish_update(dirty, 1)
    }

    /// Re-centers all clipmap rings around `(cam_x, cam_z)`, incrementally
    /// updating toroidal height tiles and repacking the GPU atlas if any ring
    /// shifted. Returns `true` if the atlas changed.
    pub fn update(&mut self, cam_x: f64, cam_z: f64, hf: &impl Heightfield) -> bool {
        self.update_height_dyn(cam_x, cam_z, hf)
    }

    /// Forces a full rebuild of every level's toroidal cache (for instance when
    /// switching between a procedural mountain world and an empty flat world).
    pub fn invalidate(&mut self) {
        for level in &mut self.levels {
            level.initialized = false;
        }
    }

    /// Atlas dimensions `(width, height)` in texels.
    pub fn atlas_size(&self) -> (u32, u32) {
        let tile = self.config.tile_size() as u32;
        let bands = if self.layered_splat { 4 } else { 1 };
        (self.levels.len() as u32 * tile, tile * bands)
    }

    /// Packed RGBA8 atlas texels (`u32` per pixel) for [`crate::Command::UploadTerrain`].
    pub fn atlas_words(&self) -> &[u32] {
        &self.atlas_rgba
    }

    /// Total vertices drawn per frame across all active rings: depends ONLY on
    /// `grid_size` and active `levels`, never on world size.
    pub fn drawn_vertex_count(&self) -> usize {
        let side = self.config.validated_grid_size() + 1;
        self.active_levels.min(self.levels.len()) * side * side
    }

    /// Evaluates the exact morphed elevation of ring `level` at integer grid
    /// offset `(ix, iz)` (`ix, iz ∈ [-half ..= half]`) — the CPU twin of
    /// `site/js/shaders/terrain.vert`.
    pub fn morphed_height(&self, level: usize, ix: i32, iz: i32) -> f64 {
        let lv = &self.levels[level];
        let half = (self.config.validated_grid_size() / 2) as i32;
        let gx = lv.origin_gx + i64::from(ix);
        let gz = lv.origin_gz + i64::from(iz);
        let h_fine = self.config.decode_height_u16(lv.cached_u16(gx, gz));
        if level + 1 >= self.levels.len() {
            return h_fine;
        }
        let alpha = transition_alpha(ix, iz, half);
        if alpha <= 0.0 {
            return h_fine;
        }
        let odd_x = i64::from(ix.abs() & 1);
        let odd_z = i64::from(iz.abs() & 1);
        let h_a = self
            .config
            .decode_height_u16(lv.cached_u16(gx - odd_x, gz - odd_z));
        let h_b = self
            .config
            .decode_height_u16(lv.cached_u16(gx + odd_x, gz + odd_z));
        let h_coarse = 0.5 * (h_a + h_b);
        h_fine + (h_coarse - h_fine) * alpha
    }

    /// Measures the maximum vertical height gap (metres) along every border
    /// between adjacent rings `(L, L + 1)` across the whole clipmap.
    ///
    /// For every border vertex of ring `L` (`ix = ±half` or `iz = ±half`),
    /// compares `morphed_height(L, ix, iz)` against the height interpolated on
    /// ring `L + 1`'s coincident edge. Should always be `0.0` (≤ `1e-12`).
    pub fn max_ring_border_gap(&self) -> f64 {
        let half = (self.config.validated_grid_size() / 2) as i32;
        let mut max_gap = 0.0f64;
        for l in 0..self.levels.len().saturating_sub(1) {
            let fine = &self.levels[l];
            let coarse = &self.levels[l + 1];
            let check_vertex = |ix: i32, iz: i32, max_gap: &mut f64| {
                let h_fine = self.morphed_height(l, ix, iz);
                // Convert fine world integer grid (gx, gz) into coarse ring local (cx, cz).
                let gx = fine.origin_gx + i64::from(ix);
                let gz = fine.origin_gz + i64::from(iz);
                // Even coordinate → exact coarse vertex; odd → midpoint of two coarse vertices.
                let cx0 = (gx.div_euclid(2) - coarse.origin_gx) as i32;
                let cz0 = (gz.div_euclid(2) - coarse.origin_gz) as i32;
                let odd_x = gx.rem_euclid(2) != 0;
                let odd_z = gz.rem_euclid(2) != 0;
                let h_coarse_edge = match (odd_x, odd_z) {
                    (false, false) => self.morphed_height(l + 1, cx0, cz0),
                    (true, false) => {
                        0.5 * (self.morphed_height(l + 1, cx0, cz0)
                            + self.morphed_height(l + 1, cx0 + 1, cz0))
                    }
                    (false, true) => {
                        0.5 * (self.morphed_height(l + 1, cx0, cz0)
                            + self.morphed_height(l + 1, cx0, cz0 + 1))
                    }
                    (true, true) => {
                        0.5 * (self.morphed_height(l + 1, cx0, cz0)
                            + self.morphed_height(l + 1, cx0 + 1, cz0 + 1))
                    }
                };
                let gap = float::abs(h_fine - h_coarse_edge);
                if gap > *max_gap {
                    *max_gap = gap;
                }
            };
            for k in -half..=half {
                check_vertex(-half, k, &mut max_gap);
                check_vertex(half, k, &mut max_gap);
                check_vertex(k, -half, &mut max_gap);
                check_vertex(k, half, &mut max_gap);
            }
        }
        max_gap
    }

    fn repack_atlas(&mut self, bands: usize) {
        let tile = self.config.tile_size();
        let width = self.levels.len() * tile;
        self.atlas_rgba.resize(width * tile * bands, 0);
        for (l, lv) in self.levels.iter().enumerate() {
            let x_off = l * tile;
            for tz in 0..tile {
                let row0 = tz * width + x_off;
                let src = tz * tile;
                for tx in 0..tile {
                    let q = lv.heights_u16[src + tx];
                    let attr = lv.attrs_u16[src + tx];
                    let hi = (q >> 8) as u32;
                    let lo = (q & 0xFF) as u32;
                    let water = (attr & 0xFF) as u32;
                    let layer = (attr >> 8) as u32;
                    // Band 0: R = high byte, G = low byte, B = water mask, A = layer code.
                    self.atlas_rgba[row0 + tx] = hi | (lo << 8) | (water << 16) | (layer << 24);
                }
            }
        }
    }
}

/// A terrain node attached to a [`crate::Scene`]: clipmap rings, their shared
/// GPU meshes, material, and debug visualization switch.
#[derive(Debug, Clone, PartialEq)]
pub struct Terrain {
    /// Geometry clipmap state and toroidal height atlas.
    pub clipmap: Clipmap,
    /// Registered mesh id of the solid level-0 grid (`build_center_mesh`).
    pub center_mesh: MeshId,
    /// Registered mesh id of the coarse ring + 4 L-trims (`build_ring_mesh`).
    pub ring_mesh: MeshId,
    /// Base PBR material (roughness, metallic, optional tiled detail maps).
    pub material: Material,
    /// World extent metadata in metres (e.g. `4_000.0` or `100_000.0`); the
    /// clipmap vertex count is invariant to this value.
    pub world_size: f64,
    /// When `true`, shades each clipmap ring level in a distinct tint so ring
    /// borders and crack-free transitions are clearly visible.
    pub debug_rings: bool,
    /// Hidden terrains are not drawn.
    pub visible: bool,
}

impl Terrain {
    /// Total vertices drawn per frame across all clipmap rings (independent of
    /// [`Terrain::world_size`]).
    pub fn drawn_vertex_count(&self) -> usize {
        self.clipmap.drawn_vertex_count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Scene;

    /// Required acceptance test: maximum vertical height gap along every border
    /// between adjacent clipmap rings is 0 (± 1e-6) for any camera offset.
    #[test]
    fn clipmap_rings_have_no_cracks() {
        let cfg = ClipmapConfig {
            grid_size: 32,
            levels: 6,
            base_spacing: 2.0,
            min_height: -20.0,
            max_height: 360.0,
        };
        let mut clipmap = Clipmap::new(cfg);
        let hills = ProceduralTerrain::default();
        let offsets = [
            (0.0, 0.0),
            (1.37, -2.91),
            (17.5, 42.25),
            (-123.45, 567.89),
            (1_999.9, -2_345.6),
            (12_345.67, -9_876.54),
            (-0.001, 0.001),
            (64.0, 64.0),
            (66.1, 63.9),
        ];
        for (cx, cz) in offsets {
            clipmap.update(cx, cz, &hills);
            let gap = clipmap.max_ring_border_gap();
            assert!(
                gap <= 1e-6,
                "crack of {gap} m at camera ({cx}, {cz}) exceeds 1e-6"
            );
        }

        // Also check on a steep analytical wave heightfield.
        let wave =
            FnHeightfield(|x, z| 120.0 + 90.0 * float::sin(x * 0.03) * float::cos(z * 0.025));
        clipmap.invalidate();
        for (cx, cz) in [(0.0, 0.0), (13.3, -27.7), (511.2, 809.4)] {
            clipmap.update(cx, cz, &wave);
            let gap = clipmap.max_ring_border_gap();
            assert!(
                gap <= 1e-6,
                "wave crack of {gap} m at camera ({cx}, {cz}) exceeds 1e-6"
            );
        }
    }

    /// Required acceptance test: clipmap vertex count (and drawn GPU indices
    /// and height-atlas texels encoded into a real frame) is identical for a
    /// 1 km world and a 100 km world (0 difference).
    #[test]
    fn clipmap_vertex_count_independent_of_world_size() {
        use crate::camera::FirstPersonCamera;
        use crate::commands::{Command, CommandBuffer, Program};
        use crate::frame::{encode_frame, FrameBuf};
        use crate::mesh::VERTEX_STRIDE;

        let build_and_measure = |world_m: f64, cam_x: f64, cam_z: f64, amp: f64| {
            let side = 11usize;
            let cell = world_m / (side - 1) as f64;
            let mut heights = Vec::with_capacity(side * side);
            for gz in 0..side {
                for gx in 0..side {
                    let u = gx as f64 / (side - 1) as f64;
                    let v = gz as f64 / (side - 1) as f64;
                    let h =
                        amp * (u * core::f64::consts::PI).sin() * (v * core::f64::consts::PI).sin()
                            + 10.0 * u;
                    heights.push(h as f32);
                }
            }
            let dem = DemHeightfield {
                width: side,
                depth: side,
                cell_size: cell,
                origin_x: -0.5 * world_m,
                origin_z: -0.5 * world_m,
                heights,
            };
            let cfg = ClipmapConfig::default();
            let mat = Material::pbr([1.0; 3], 0.9, 0.0);
            let mut scene = Scene::new();
            let terrain = scene.add_terrain(cfg, mat);
            terrain.world_size = world_m;
            assert!(terrain.clipmap.update(cam_x, cam_z, &dem));
            let reported_verts = terrain.drawn_vertex_count();
            let ground = dem.height_at(cam_x, cam_z);

            let cam = FirstPersonCamera {
                position: Vec3::new(cam_x, ground + 25.0, cam_z),
                yaw: 0.3,
                pitch: -0.15,
                far: 4_000.0,
                ..FirstPersonCamera::default()
            };
            let mut buf = FrameBuf::new();
            let mut out = CommandBuffer::new();
            encode_frame(&scene, &cam, 800, 600, &mut buf, &mut out);
            let cmds = CommandBuffer::decode(out.words()).expect("valid terrain frame");

            let mut in_terrain = false;
            let mut bound_mesh: Option<u32> = None;
            let mut drawn_vertices: usize = 0;
            let mut drawn_indices: usize = 0;
            let mut atlas_texels: usize = 0;
            let mut atlas_words: Vec<u32> = Vec::new();
            for cmd in &cmds {
                match cmd {
                    Command::SetProgram(p) => in_terrain = *p == Program::Terrain,
                    Command::BindMesh(id) => bound_mesh = Some(*id),
                    Command::DrawIndexed { count, .. } if in_terrain => {
                        drawn_indices += *count as usize;
                        if let Some(id) = bound_mesh {
                            drawn_vertices +=
                                scene.meshes[id as usize].vertices.len() / VERTEX_STRIDE;
                        }
                    }
                    Command::UploadTerrain {
                        width,
                        height,
                        texels,
                    } => {
                        atlas_texels += (*width as usize) * (*height as usize);
                        atlas_words = texels.clone();
                    }
                    _ => {}
                }
            }
            (
                reported_verts,
                drawn_vertices,
                drawn_indices,
                atlas_texels,
                atlas_words,
            )
        };

        let (v_1km, gpu_v_1km, idx_1km, atlas_1km, words_1km) =
            build_and_measure(1_000.0, 120.0, -80.0, 40.0);
        let (v_100km, gpu_v_100km, idx_100km, atlas_100km, words_100km) =
            build_and_measure(100_000.0, 38_500.0, -27_250.0, 180.0);

        assert!(gpu_v_1km > 0 && idx_1km > 0 && atlas_1km > 0);
        assert_ne!(
            words_1km, words_100km,
            "1 km and 100 km heightfields must upload distinct elevation data"
        );
        assert_eq!(v_1km.abs_diff(v_100km), 0);
        assert_eq!(gpu_v_1km.abs_diff(gpu_v_100km), 0);
        assert_eq!(idx_1km.abs_diff(idx_100km), 0);
        assert_eq!(atlas_1km.abs_diff(atlas_100km), 0);
    }

    /// Stepping the camera by one grid step only samples the newly uncovered
    /// border rows/columns of the toroidal cache rather than the whole tile.
    #[test]
    fn toroidal_update_is_incremental_and_invalidate_rebuilds() {
        let cfg = ClipmapConfig {
            grid_size: 16,
            levels: 3,
            base_spacing: 2.0,
            min_height: -10.0,
            max_height: 100.0,
        };
        let tile = cfg.tile_size();
        let hills = ProceduralTerrain::default();
        let mut cm = Clipmap::new(cfg);

        assert!(cm.update(0.0, 0.0, &hills));
        assert_eq!(cm.levels[0].last_updated_texels, tile * tile);
        let v1 = cm.version;

        // Tiny move inside the same snapped cell does zero work.
        assert!(!cm.update(0.5, 0.5, &hills));
        assert_eq!(cm.version, v1);
        assert_eq!(cm.levels[0].last_updated_texels, 0);

        // Moving by 1 coarse step (2 * base_spacing = 4 m) updates only 2 columns.
        assert!(cm.update(4.5, 0.5, &hills));
        assert_eq!(cm.version, v1 + 1);
        assert_eq!(cm.levels[0].last_updated_texels, 2 * tile);

        // Invalidate forces a full cache refill.
        cm.invalidate();
        assert!(cm.update(4.5, 0.5, &hills));
        assert_eq!(cm.levels[0].last_updated_texels, tile * tile);
    }

    /// DEM heightfield performs bilinear interpolation inside its bounds and
    /// clamps cleanly outside (and returns 0 when empty).
    #[test]
    fn dem_heightfield_interpolates_and_clamps() {
        let dem = DemHeightfield {
            width: 2,
            depth: 2,
            cell_size: 10.0,
            origin_x: 0.0,
            origin_z: 0.0,
            heights: vec![0.0, 10.0, 20.0, 30.0],
        };
        assert!((dem.height_at(0.0, 0.0) - 0.0).abs() < 1e-9);
        assert!((dem.height_at(10.0, 0.0) - 10.0).abs() < 1e-9);
        assert!((dem.height_at(0.0, 10.0) - 20.0).abs() < 1e-9);
        assert!((dem.height_at(5.0, 5.0) - 15.0).abs() < 1e-9);
        // Outside footprint clamps to border.
        assert!((dem.height_at(-50.0, -50.0) - 0.0).abs() < 1e-9);
        assert!((dem.height_at(500.0, 500.0) - 30.0).abs() < 1e-9);

        let empty = DemHeightfield {
            width: 0,
            depth: 0,
            cell_size: 1.0,
            origin_x: 0.0,
            origin_z: 0.0,
            heights: Vec::new(),
        };
        assert_eq!(empty.height_at(3.0, 4.0), 0.0);
    }

    /// Surface normal of a tilted plane matches its analytic normal, and
    /// flat heightfield yields +Y.
    #[test]
    fn heightfield_normal_matches_analytic_slope() {
        let flat = FlatHeightfield { height: 5.0 };
        assert_eq!(flat.height_at(12.0, -4.0), 5.0);
        let nf = heightfield_normal(&flat, 0.0, 0.0, 1.0);
        assert!((nf - Vec3::Y).length() < 1e-9);

        let slope = FnHeightfield(|x, z| 0.5 * x - 0.25 * z + 10.0);
        let n = heightfield_normal(&slope, 4.0, -8.0, 2.0);
        let want = Vec3::new(-0.5, 1.0, 0.25).normalize().unwrap();
        assert!((n - want).length() < 1e-9);
    }

    /// Ring mesh builds all four non-empty L-trim slices and height quantization
    /// round-trips within half a 16-bit step.
    #[test]
    fn ring_mesh_trims_and_height_quantization() {
        let cfg = ClipmapConfig {
            grid_size: 13,
            levels: 4,
            base_spacing: 2.0,
            min_height: -20.0,
            max_height: 380.0,
        };
        assert_eq!(cfg.validated_grid_size(), 16);
        let (mesh, slices) = build_ring_mesh(16);
        assert!(slices.outer_count > 0);
        for (first, count) in slices.trims {
            assert!(count > 0);
            assert!((first + count) as usize <= mesh.indices.len());
        }
        let step = (cfg.max_height - cfg.min_height) / 65535.0;
        for h in [-20.0, 0.0, 58.3, 212.75, 380.0] {
            let decoded = cfg.decode_height_u16(cfg.encode_height_u16(h));
            assert!((decoded - h).abs() <= step * 0.55);
        }
    }

    /// Direct unit tests for clipmap sizing, center mesh, morph alpha,
    /// level origin/trim/cache queries, atlas words, and morphed elevation.
    #[test]
    fn clipmap_config_meshes_and_level_queries() {
        let zero_cfg = ClipmapConfig {
            grid_size: 4,
            levels: 0,
            base_spacing: 0.0,
            min_height: 0.0,
            max_height: 200.0,
        };
        assert_eq!(zero_cfg.validated_grid_size(), 8);
        assert_eq!(zero_cfg.validated_levels(), 1);
        assert!((zero_cfg.level_spacing(0) - 1e-3).abs() < 1e-12);
        assert!((zero_cfg.level_half_extent(0) - 4e-3).abs() < 1e-12);

        let cfg = ClipmapConfig {
            grid_size: 16,
            levels: 3,
            base_spacing: 2.0,
            min_height: -10.0,
            max_height: 190.0,
        };
        assert_eq!(cfg.validated_levels(), 3);
        assert!((cfg.level_spacing(0) - 2.0).abs() < 1e-12);
        assert!((cfg.level_spacing(2) - 8.0).abs() < 1e-12);
        assert!((cfg.level_half_extent(1) - 32.0).abs() < 1e-12);

        // Center mesh holds (n + 1)^2 vertices and n^2 * 6 indices.
        let center = build_center_mesh(16);
        assert_eq!(center.vertices.len(), 17 * 17 * 6);
        assert_eq!(center.indices.len(), 16 * 16 * 6);

        // Transition alpha is 0 in the inner 75 %, 0.5 halfway across the ramp,
        // and 1.0 strictly at the border.
        assert_eq!(transition_alpha(0, 0, 8), 0.0);
        assert_eq!(transition_alpha(6, 3, 8), 0.0);
        assert!((transition_alpha(7, 0, 8) - 0.5).abs() < 1e-12);
        assert_eq!(transition_alpha(-8, 2, 8), 1.0);

        let hills = ProceduralTerrain::default();
        let mut cm = Clipmap::new(cfg);
        assert!(cm.update(23.0, -17.0, &hills));

        let lv0 = &cm.levels[0];
        let (ox, oz) = lv0.world_origin();
        assert!((ox - lv0.origin_gx as f64 * lv0.spacing).abs() < 1e-12);
        assert!((oz - lv0.origin_gz as f64 * lv0.spacing).abs() < 1e-12);

        // Exercise trim_index across all 4 (dx, dz) combinations.
        let mut probe_lv = lv0.clone();
        for dz in 0..=1u8 {
            for dx in 0..=1u8 {
                probe_lv.trim_dx = dx;
                probe_lv.trim_dz = dz;
                assert_eq!(probe_lv.trim_index(), (dx as usize) | ((dz as usize) << 1));
            }
        }

        // cached_u16 matches the packed high/low bytes in atlas_words.
        let (aw, ah) = cm.atlas_size();
        let words = cm.atlas_words();
        assert_eq!(words.len(), (aw * ah) as usize);
        let tile = cfg.tile_size() as i64;
        let gx = lv0.origin_gx;
        let gz = lv0.origin_gz;
        let q = lv0.cached_u16(gx, gz);
        let tx = gx.rem_euclid(tile) as usize;
        let tz = gz.rem_euclid(tile) as usize;
        let word = words[tz * aw as usize + tx];
        assert_eq!(((word & 0xff) << 8) | ((word >> 8) & 0xff), u32::from(q));

        // morphed_height equals decoded cached_u16 in the interior and on the
        // outermost ring, and averages even neighbours on an odd border vertex.
        let h_center = cm.morphed_height(0, 0, 0);
        assert!((h_center - cfg.decode_height_u16(q)).abs() < 1e-12);
        let last = cfg.validated_levels() - 1;
        let h_outer = cm.morphed_height(last, 8, 1);
        let lv_last = &cm.levels[last];
        assert!(
            (h_outer
                - cfg.decode_height_u16(
                    lv_last.cached_u16(lv_last.origin_gx + 8, lv_last.origin_gz + 1)
                ))
            .abs()
                < 1e-12
        );
        let h_border = cm.morphed_height(0, 8, 1);
        let h_a = cfg.decode_height_u16(lv0.cached_u16(gx + 8, gz));
        let h_b = cfg.decode_height_u16(lv0.cached_u16(gx + 8, gz + 2));
        assert!((h_border - 0.5 * (h_a + h_b)).abs() < 1e-12);
    }

    /// Default `Heightfield::surface_at` packs `(0, 255)` into atlas B/A bytes
    /// (preserving legacy procedural hill colouring), while a custom override
    /// packs river/lake mask into B and rock layer code into A.
    #[test]
    fn surface_at_packs_water_and_layer_bytes() {
        struct FlatDefault;
        impl Heightfield for FlatDefault {
            fn height_at(&self, _x: f64, _z: f64) -> f64 {
                12.0
            }
        }

        struct LayeredRiver;
        impl Heightfield for LayeredRiver {
            fn height_at(&self, _x: f64, _z: f64) -> f64 {
                12.0
            }
            fn surface_at(&self, _x: f64, _z: f64) -> (u8, u8) {
                (177, 3)
            }
        }

        let cfg = ClipmapConfig {
            grid_size: 16,
            levels: 1,
            base_spacing: 2.0,
            min_height: 0.0,
            max_height: 100.0,
        };

        let mut cm_def = Clipmap::new(cfg);
        assert!(cm_def.update(0.0, 0.0, &FlatDefault));
        for &w in cm_def.atlas_words() {
            let b = (w >> 16) & 0xff;
            let a = (w >> 24) & 0xff;
            assert_eq!((b, a), (0, 255));
        }

        let mut cm_custom = Clipmap::new(cfg);
        assert!(cm_custom.update(0.0, 0.0, &LayeredRiver));
        for &w in cm_custom.atlas_words() {
            let b = (w >> 16) & 0xff;
            let a = (w >> 24) & 0xff;
            assert_eq!((b, a), (177, 3));
        }
    }
}
