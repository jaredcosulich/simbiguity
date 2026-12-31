//! Procedural PBR terrain, wet-bank darkening/roughness (`wet_material`),
//! Beer-Lambert water depth absorption, and Froude-driven whitewater foam
//! texture baking for `simbiguity-rivers-wasm`.

use alloc::vec;

use simbiguity_core::Simulation;
use simbiguity_math::float::{clamp_f64, exp, sin};
use simbiguity_render::rain::wet_material;
use simbiguity_render::{Maps, Material, Scene, Texture, TextureId};

use crate::scenes::RiverScene;
use crate::texture_bake::{bake_river_textures_into, RiverTextureCache};

/// Water depth threshold (metres) below which a cell is treated as dry.
pub const WATER_DRY_THRESHOLD: f64 = 0.015;

/// Dry riverbank soil baseline roughness (matte earth/gravel `>= 0.75`).
pub const DRY_BANK_ROUGHNESS: f32 = 0.86;

/// Handle bundle for the four dynamic PBR textures owned by a river scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RiverTextures {
    /// Terrain bed sRGB albedo map (rock/gravel/grass darkened where wet).
    pub bed_albedo: TextureId,
    /// Terrain bed linear ORM map (R=AO, G=roughness dropped by `wet_material`, B=metal).
    pub bed_orm: TextureId,
    /// Water surface sRGB albedo map (Beer-Lambert depth tint + whitewater foam).
    pub water_albedo: TextureId,
    /// Water surface linear ORM map (glossy water `~0.08` to rougher aerated foam `~0.65`).
    pub water_orm: TextureId,
    /// Texture width in texels.
    pub width: u32,
    /// Texture height in texels.
    pub height: u32,
}

#[inline]
pub(crate) fn to_u8(c: f64) -> u8 {
    (clamp_f64(c, 0.0, 1.0) * 255.0 + 0.5) as u8
}

#[inline]
fn lerp_rgb(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    let u = clamp_f64(t, 0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * u,
        a[1] + (b[1] - a[1]) * u,
        a[2] + (b[2] - a[2]) * u,
    ]
}

#[inline]
pub(crate) fn hash_noise(tx: usize, tz: usize) -> f64 {
    let mut h = (tx as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (tz as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    ((h & 0xffff) as f64 / 32767.5) - 1.0
}

pub(crate) struct BilinearTap {
    i00: usize,
    i01: usize,
    i10: usize,
    i11: usize,
    tx: f64,
    tz: f64,
}

impl BilinearTap {
    #[inline(never)]
    pub(crate) fn new(w: usize, h: usize, u: f64, v: f64) -> Self {
        let gx = clamp_f64(u * (w - 1) as f64, 0.0, (w - 1) as f64);
        let gz = clamp_f64(v * (h - 1) as f64, 0.0, (h - 1) as f64);
        let x0 = (gx as usize).min(w - 1);
        let z0 = (gz as usize).min(h - 1);
        let x1 = (x0 + 1).min(w - 1);
        let z1 = (z0 + 1).min(h - 1);
        Self {
            i00: z0 * w + x0,
            i01: z0 * w + x1,
            i10: z1 * w + x0,
            i11: z1 * w + x1,
            tx: gx - x0 as f64,
            tz: gz - z0 as f64,
        }
    }

    #[inline]
    pub(crate) fn sample(&self, field: &[f64]) -> f64 {
        let a = field[self.i00];
        let b = field[self.i01];
        let c = field[self.i10];
        let d = field[self.i11];
        let top = a + (b - a) * self.tx;
        let bot = c + (d - c) * self.tx;
        top + (bot - top) * self.tz
    }
}

#[inline(never)]
pub(crate) fn sample_bilinear(field: &[f64], w: usize, h: usize, u: f64, v: f64) -> f64 {
    BilinearTap::new(w, h, u, v).sample(field)
}

/// Updates the per-cell submerged wetness history (`0..=1`) from current water `depth`.
///
/// Cells currently submerged (`depth > WATER_DRY_THRESHOLD`) saturate to `1.0`;
/// exposed banks decay multiplicatively by `decay` so receding floodplains
/// visibly glisten before slowly drying.
pub fn update_submerged_history(history: &mut [f64], depth: &[f64], decay: f64) {
    let d_factor = clamp_f64(decay, 0.0, 1.0);
    for (wet, &h) in history.iter_mut().zip(depth.iter()) {
        if h > WATER_DRY_THRESHOLD {
            *wet = 1.0;
        } else {
            *wet = (*wet * d_factor).max(0.0);
        }
    }
}

/// Evaluates the wetted riverbank [`Material`] using `simbiguity_render::rain::wet_material`.
///
/// Wetting darkens porous soil/rock and lowers roughness from dry matte soil
/// (`>= 0.75`) down toward a glossy water film (`<= 0.35` when wet).
#[inline(never)]
pub fn wet_bank_material(dry_color: [f32; 3], dry_roughness: f32, wetness: f64) -> Material {
    let mut dry = Material::textured(Maps::NONE, dry_roughness, 0.0);
    dry.color = dry_color;
    wet_material(dry, wetness)
}

/// Computes aerated whitewater foam intensity in `[0, 1]` from water depth,
/// local Froude number `Fr`, hydraulic-jump surface slope `grad_h`, and flow speed.
///
/// Calm subcritical pools (`Fr < 0.7`, flat surface) produce near-zero foam,
/// while supercritical chutes (`Fr >= 1`), standing hydraulic jumps, and steep
/// dam-break bores foam brightly (`>= 0.5`).
#[inline(never)]
pub fn compute_foam_factor(depth: f64, froude: f64, grad_h: f64, speed: f64) -> f64 {
    if !depth.is_finite() || depth <= WATER_DRY_THRESHOLD {
        return 0.0;
    }
    let fr = if froude.is_finite() {
        froude.max(0.0)
    } else {
        0.0
    };
    let g = if grad_h.is_finite() {
        grad_h.abs()
    } else {
        0.0
    };
    let v = if speed.is_finite() {
        speed.max(0.0)
    } else {
        0.0
    };

    // Supercritical air entrainment ramps sharply near Fr = 1.0.
    let froude_foam = clamp_f64((fr - 0.72) / 0.75, 0.0, 1.0);
    // Hydraulic jump roller / bore front turbulence from steep depth gradient.
    let jump_foam = clamp_f64((g - 0.04) / 0.22, 0.0, 1.0);
    // High-speed shear aeration in rapids and shallow spillways.
    let shear_foam = clamp_f64((v - 1.6) / 3.5, 0.0, 1.0) * 0.45;

    let combined = 0.68 * froude_foam + 0.52 * jump_foam + shear_foam;
    clamp_f64(combined, 0.0, 1.0)
}

/// Computes Beer-Lambert depth-tinted water RGB blended with aerated whitewater `foam`.
///
/// Shallow water transmits warm river-pebble turquoise, absorbing red first and
/// transitioning to deep glacial teal-blue in pools; foam brightens toward crisp
/// sunlit whitewater.
#[inline(never)]
pub fn beer_lambert_water_rgb(depth: f64, foam: f64) -> [f64; 3] {
    let d = clamp_f64(depth, 0.0, 6.0);
    // Physical wavelength-dependent absorption (red absorbs fastest, blue slowest).
    let tr = exp(-d * 1.45);
    let tg = exp(-d * 0.52);
    let tb = exp(-d * 0.28);

    let shallow_bed = [0.42, 0.66, 0.62];
    let deep_water = [0.06, 0.28, 0.44];
    let water = [
        deep_water[0] + (shallow_bed[0] - deep_water[0]) * tr,
        deep_water[1] + (shallow_bed[1] - deep_water[1]) * tg,
        deep_water[2] + (shallow_bed[2] - deep_water[2]) * tb,
    ];
    let whitewater = [0.94, 0.96, 0.98];
    lerp_rgb(water, whitewater, foam)
}

/// Computes the Froude diagnostic overlay RGB (`Fr < 1` cool blue -> `Fr ≈ 1`
/// gold -> `Fr > 1.5` crimson) with whitewater highlights at jump rollers.
#[inline(never)]
pub fn froude_overlay_rgb(froude: f64, foam: f64) -> [f64; 3] {
    let fr = clamp_f64(froude, 0.0, 3.0);
    let base = if fr < 1.0 {
        lerp_rgb([0.11, 0.36, 0.72], [0.24, 0.76, 0.84], fr)
    } else {
        lerp_rgb([0.96, 0.77, 0.16], [0.84, 0.22, 0.16], (fr - 1.0) / 1.5)
    };
    lerp_rgb(base, [0.97, 0.98, 1.0], foam * 0.35)
}

/// Allocates the four dynamic river PBR textures inside `scene`.
#[cold]
#[inline(never)]
pub fn create_river_textures(scene: &mut Scene, grid_w: u32, grid_h: u32) -> RiverTextures {
    let width = (grid_w * 2).clamp(64, 160);
    let height = (grid_h * 2).clamp(48, 128);
    let nbytes = (width * height * 4) as usize;

    let bed_albedo = scene.add_texture(Texture {
        width,
        height,
        pixels: vec![128u8; nbytes],
        srgb: true,
    });
    let bed_orm = scene.add_texture(Texture {
        width,
        height,
        pixels: vec![220u8; nbytes],
        srgb: false,
    });
    let water_albedo = scene.add_texture(Texture {
        width,
        height,
        pixels: vec![128u8; nbytes],
        srgb: true,
    });
    let water_orm = scene.add_texture(Texture {
        width,
        height,
        pixels: vec![40u8; nbytes],
        srgb: false,
    });

    RiverTextures {
        bed_albedo,
        bed_orm,
        water_albedo,
        water_orm,
        width,
        height,
    }
}

#[cold]
#[inline(never)]
pub(crate) fn dry_terrain_rgb(elev_t: f64, slope: f64, noise: f64, elev: f64) -> [f32; 3] {
    let gravel = [0.46, 0.42, 0.35];
    let grass = [0.34, 0.42, 0.27];
    let canyon_rock = [0.52, 0.47, 0.40];
    let highland = [0.64, 0.60, 0.53];

    let mut rgb = if elev_t < 0.35 {
        lerp_rgb(gravel, grass, elev_t / 0.35)
    } else if elev_t < 0.72 {
        lerp_rgb(grass, canyon_rock, (elev_t - 0.35) / 0.37)
    } else {
        lerp_rgb(canyon_rock, highland, (elev_t - 0.72) / 0.28)
    };
    // Steep canyon cliffs expose bare stratified rock rather than meadow grass.
    let cliff = clamp_f64((slope - 0.18) / 0.45, 0.0, 1.0);
    rgb = lerp_rgb(rgb, canyon_rock, cliff * 0.8);

    let strata = 0.035 * sin(elev * 3.2) + 0.045 * noise;
    [
        clamp_f64(rgb[0] + strata, 0.05, 0.95) as f32,
        clamp_f64(rgb[1] + strata, 0.05, 0.95) as f32,
        clamp_f64(rgb[2] + strata, 0.05, 0.95) as f32,
    ]
}

/// Bakes terrain bed (albedo + wet-bank roughness) and water surface (Beer-Lambert
/// depth colour + whitewater foam + roughness) textures into `scene`.
pub fn bake_river_textures(
    scene: &mut Scene,
    tex: RiverTextures,
    sim: &RiverScene,
    submerged: &[f64],
    froude_overlay: bool,
) {
    let st = sim.field.state();
    let mut cache = RiverTextureCache::new(tex, st.width(), st.height());
    let _ = bake_river_textures_into(
        scene,
        tex,
        sim,
        submerged,
        froude_overlay,
        true,
        false,
        &mut cache,
    );
}
