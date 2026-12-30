//! Procedural `simbiguity-texture` baking for clear black ice (bubble strings,
//! thermal cracks, white snow-ice patches), crack normal maps, and rocky boreal
//! shoreline.

use std::vec;
use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_ice::{IceColumn, IcePack};
use simbiguity_math::float::{abs, clamp_f64, exp, powf, sqrt};
use simbiguity_render::{Scene, Texture, TextureId};
use simbiguity_texture::Noise;

use crate::presets::PACK_N;

/// Square texture size for the ice surface albedo and crack normal maps.
pub const ICE_TEX_SIZE: u32 = 256;

/// Cutaway profile wall texture dimensions.
pub const CUTAWAY_W: u32 = 256;
/// Cutaway profile wall texture height.
pub const CUTAWAY_H: u32 = 128;

/// Bundle of scene texture IDs owned by `IceView`.
#[derive(Debug, Clone, Copy)]
pub struct IceTextures {
    /// Ice surface albedo (clear black ice, trapped bubbles, cracks, white snow-ice, or polar pack).
    pub ice_albedo: TextureId,
    /// Tangent-space normal map encoding thermal cracks and crystalline facets.
    pub ice_normal: TextureId,
    /// Front cutaway water-column temperature + brine-plume wall.
    pub cutaway_albedo: TextureId,
    /// Boreal granite / snow-dusted shoreline albedo.
    pub shore_albedo: TextureId,
}

#[inline]
pub(crate) fn to_u8(v: f64) -> u8 {
    (clamp_f64(v, 0.0, 1.0) * 255.0 + 0.5) as u8
}

#[inline]
pub(crate) fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * clamp_f64(t, 0.0, 1.0)
}

#[inline]
pub(crate) fn lerp3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    let k = clamp_f64(t, 0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * k,
        a[1] + (b[1] - a[1]) * k,
        a[2] + (b[2] - a[2]) * k,
    ]
}

/// Allocates the four textures in `scene`.
#[cold]
#[inline(never)]
pub(crate) fn create_ice_textures(scene: &mut Scene) -> IceTextures {
    let ice_albedo = scene.add_texture(Texture {
        width: ICE_TEX_SIZE,
        height: ICE_TEX_SIZE,
        pixels: vec![0u8; (ICE_TEX_SIZE * ICE_TEX_SIZE * 4) as usize],
        srgb: true,
    });
    let ice_normal = scene.add_texture(Texture {
        width: ICE_TEX_SIZE,
        height: ICE_TEX_SIZE,
        pixels: vec![128u8; (ICE_TEX_SIZE * ICE_TEX_SIZE * 4) as usize],
        srgb: false,
    });
    let cutaway_albedo = scene.add_texture(Texture {
        width: CUTAWAY_W,
        height: CUTAWAY_H,
        pixels: vec![0u8; (CUTAWAY_W * CUTAWAY_H * 4) as usize],
        srgb: true,
    });
    let shore_albedo = scene.add_texture(Texture {
        width: 128,
        height: 128,
        pixels: vec![0u8; 128 * 128 * 4],
        srgb: true,
    });
    bake_shore_texture(scene, shore_albedo);
    IceTextures {
        ice_albedo,
        ice_normal,
        cutaway_albedo,
        shore_albedo,
    }
}

/// Evaluates a sharp crack ridge field (`0..=1`) using tileable Perlin gradient noise.
pub(crate) fn crack_field(noise: &Noise, u: f64, v: f64) -> f64 {
    let n1 = abs(noise.gradient(u * 5.0, v * 5.0, 5, 5));
    let n2 = abs(noise.gradient(u * 11.0 + 3.1, v * 11.0 - 1.7, 11, 11));
    let c1 = exp(-n1 * 28.0);
    let c2 = exp(-n2 * 36.0) * 0.65;
    (c1 + c2).clamp(0.0, 1.0)
}

/// Evaluates frozen trapped methane-bubble strings (`0..=1`).
pub(crate) fn bubble_field(noise: &Noise, u: f64, v: f64) -> f64 {
    let mut sum = 0.0_f64;
    for k in 0..18 {
        let fk = k as f64;
        let cx = 0.12 + 0.76 * ((fk * 0.618_033_988_7) % 1.0);
        let cy = 0.12 + 0.76 * (((fk * 0.381_966_011_3) + 0.17) % 1.0);
        for s in 0..3 {
            let fs = s as f64;
            let dx = u - (cx + (fs - 1.0) * 0.008);
            let dy = v - (cy + (fs - 1.0) * 0.010);
            let rad = 0.015 - fs * 0.0035;
            let d2 = dx * dx + dy * dy;
            if d2 < rad * rad {
                let r = sqrt(d2) / rad;
                let disc = (1.0 - r * r) * (0.95 - fs * 0.22);
                if disc > sum {
                    sum = disc;
                }
            }
        }
    }
    let micro = noise.value(u * 36.0, v * 36.0, 36, 36);
    if micro > 0.87 {
        sum = sum.max((micro - 0.87) * 5.2);
    }
    sum.clamp(0.0, 1.0)
}

/// Computes the crack intensity scalar (`0..=1`) from total ice thickness (`m`).
#[inline]
pub(crate) fn ice_crack_intensity(total_ice_m: f64) -> f64 {
    if total_ice_m > 0.02 {
        (0.35 + (total_ice_m / 0.35).min(1.0) * 0.65).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Precomputed invariant noise fields (`ICE_TEX_SIZE × ICE_TEX_SIZE`) for
/// [`bake_ice_albedo`] and [`bake_ice_normal`].
///
/// Each pixel occupies 4 contiguous `f64`s (`[crack_base, bubbles, patch_noise, fine]`),
/// which depend only on the immutable scene [`Noise`] seed and pixel coordinates.
pub(crate) struct IceSurfaceNoiseCache {
    fields: Vec<f64>,
    height: Vec<f64>,
}

impl IceSurfaceNoiseCache {
    /// Precomputes all four static 256×256 noise fields from `noise`.
    #[cold]
    #[inline(never)]
    pub(crate) fn new(noise: &Noise) -> Self {
        let n = ICE_TEX_SIZE as usize;
        let len = n * n;
        let mut fields = vec![0.0_f64; len * 4];
        for (idx, dst) in fields.chunks_exact_mut(4).enumerate() {
            let u = (idx % n) as f64 / (n - 1) as f64;
            let v = (idx / n) as f64 / (n - 1) as f64;
            dst[0] = crack_field(noise, u, v);
            dst[1] = bubble_field(noise, u, v);
            dst[2] = 0.5 + 0.5 * noise.gradient(u * 4.0 + 1.3, v * 4.0 + 0.7, 4, 4);
            dst[3] = noise.value(u * 16.0, v * 16.0, 16, 16);
        }
        Self {
            fields,
            height: vec![0.0_f64; len],
        }
    }
}

struct LakeAlbedoParams {
    base_black: [f64; 3],
    snow_ice_frac: f64,
    has_snow_ice: bool,
    snow_cover: f64,
}

#[inline]
fn shade_polar_albedo_pixel(
    idx: usize,
    n: usize,
    ps: &simbiguity_ice::PackState,
    crack: f64,
    patch_noise: f64,
    fine: f64,
) -> [f64; 3] {
    let py = idx / n;
    let px = idx % n;
    let u = px as f64 / (n - 1) as f64;
    let v = py as f64 / (n - 1) as f64;
    let gx = ((u * (PACK_N - 1) as f64) as usize).min(PACK_N - 1);
    let gy = ((v * (PACK_N - 1) as f64) as usize).min(PACK_N - 1);
    let pidx = gy * PACK_N + gx;
    let a = ps.concentration[pidx];
    let ridge = ps.ridge_thickness[pidx];
    if ps.land[pidx] {
        lerp3([0.24, 0.27, 0.31], [0.90, 0.94, 0.98], 0.65 + 0.25 * fine)
    } else if a < 0.45 {
        lerp3(
            [0.025, 0.075, 0.145],
            [0.16, 0.30, 0.44],
            (a / 0.45) * 0.55 + fine * 0.08,
        )
    } else {
        let floe = lerp3(
            [0.56, 0.72, 0.84],
            [0.85, 0.91, 0.96],
            0.45 + 0.35 * patch_noise,
        );
        let ridge_t = (ridge / 0.35).clamp(0.0, 1.0);
        let ridged = lerp3(floe, [0.76, 0.91, 1.0], ridge_t * 0.65);
        let ridged = lerp3(ridged, [0.96, 0.98, 1.0], powf(ridge_t, 1.5) * 0.7);
        lerp3(ridged, [0.92, 0.97, 1.0], crack * 0.55)
    }
}

#[inline]
fn shade_lake_albedo_pixel(
    params: &LakeAlbedoParams,
    crack: f64,
    bubbles: f64,
    patch_noise: f64,
    fine: f64,
) -> [f64; 3] {
    let clarity_var = lerp3(params.base_black, [0.11, 0.24, 0.35], 0.35 * patch_noise);
    let with_bubbles = lerp3(clarity_var, [0.84, 0.93, 0.98], bubbles * 0.88);
    let with_cracks = lerp3(with_bubbles, [0.86, 0.95, 1.0], crack * 0.85);
    let with_si = if params.has_snow_ice {
        let si_mask = clamp_f64(
            params.snow_ice_frac * 1.45 + (patch_noise - 0.45) * 0.65,
            0.0,
            1.0,
        );
        let snow_ice_col = lerp3([0.76, 0.83, 0.89], [0.91, 0.94, 0.97], fine);
        lerp3(with_cracks, snow_ice_col, si_mask)
    } else {
        with_cracks
    };
    let drift_mask = clamp_f64(
        params.snow_cover * 1.25 + (patch_noise - 0.5) * 0.7,
        0.0,
        1.0,
    ) * 0.9;
    lerp3(with_si, [0.93, 0.96, 0.99], drift_mask)
}

/// Bakes the ice surface albedo texture using cached static noise fields
/// (byte-identical to an uncached full bake).
#[inline(never)]
pub(crate) fn bake_ice_albedo(
    scene: &mut Scene,
    textures: IceTextures,
    col: &IceColumn,
    pack: &IcePack,
    is_polar: bool,
    cache: &IceSurfaceNoiseCache,
) {
    let s = col.state();
    let total_ice = s.total_ice_m();
    let snow_ice_frac = if total_ice > 1e-4 {
        (s.snow_ice_m / total_ice).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let crack_intensity = ice_crack_intensity(total_ice);

    let Some(tex) = scene.textures.get_mut(textures.ice_albedo.0 as usize) else {
        return;
    };
    let n = ICE_TEX_SIZE as usize;
    tex.pixels.resize(n * n * 4, 0);
    let ps = pack.state();
    let depth_tint = (total_ice / 0.40).clamp(0.0, 1.0);
    let open_water = !is_polar && total_ice < 0.004;
    let lake_params = LakeAlbedoParams {
        base_black: lerp3([0.035, 0.095, 0.16], [0.07, 0.18, 0.27], depth_tint),
        snow_ice_frac,
        has_snow_ice: snow_ice_frac > 0.02,
        snow_cover: (s.snow_depth_m / 0.18).clamp(0.0, 1.0),
    };

    for (idx, (f, px_out)) in cache
        .fields
        .chunks_exact(4)
        .zip(tex.pixels.chunks_exact_mut(4))
        .enumerate()
    {
        let crack = f[0] * crack_intensity;
        let bubbles = f[1];
        let patch_noise = f[2];
        let fine = f[3];
        let rgb = if is_polar {
            shade_polar_albedo_pixel(idx, n, ps, crack, patch_noise, fine)
        } else if open_water {
            lerp3(
                [0.03, 0.085, 0.155],
                [0.06, 0.14, 0.23],
                0.35 * fine + 0.25 * patch_noise,
            )
        } else {
            shade_lake_albedo_pixel(&lake_params, crack, bubbles, patch_noise, fine)
        };
        px_out[0] = to_u8(rgb[0]);
        px_out[1] = to_u8(rgb[1]);
        px_out[2] = to_u8(rgb[2]);
        px_out[3] = 255;
    }
}

/// Bakes the tangent-space ice crack normal map using cached static noise
/// fields (byte-identical to an uncached full bake).
#[cold]
#[inline(never)]
pub(crate) fn bake_ice_normal(
    scene: &mut Scene,
    textures: IceTextures,
    crack_intensity: f64,
    cache: &mut IceSurfaceNoiseCache,
) {
    let Some(tex) = scene.textures.get_mut(textures.ice_normal.0 as usize) else {
        return;
    };
    let n = ICE_TEX_SIZE as usize;
    tex.pixels.resize(n * n * 4, 0);
    for (h, f) in cache.height.iter_mut().zip(cache.fields.chunks_exact(4)) {
        let crack = f[0] * crack_intensity;
        *h = -crack * 0.8 + f[3] * 0.12 + f[1] * 0.15;
    }

    let strength = 2.6;
    let height = &cache.height;
    let normals = &mut tex.pixels;
    for (py, row) in normals.chunks_exact_mut(n * 4).enumerate() {
        let ym = py.saturating_sub(1);
        let yp = (py + 1).min(n - 1);
        for (px, out) in row.chunks_exact_mut(4).enumerate() {
            let xm = px.saturating_sub(1);
            let xp = (px + 1).min(n - 1);
            let dx = (height[py * n + xp] - height[py * n + xm]) * strength;
            let dy = (height[yp * n + px] - height[ym * n + px]) * strength;
            let nx = -dx;
            let ny = -dy;
            let nz = 1.0;
            let inv = 1.0 / (nx * nx + ny * ny + nz * nz).sqrt();
            out[0] = to_u8(0.5 + 0.5 * nx * inv);
            out[1] = to_u8(0.5 + 0.5 * ny * inv);
            out[2] = to_u8(0.5 + 0.5 * nz * inv);
            out[3] = 255;
        }
    }
}

#[cold]
#[inline(never)]
fn bake_shore_texture(scene: &mut Scene, tex_id: TextureId) {
    let noise = Noise::new(909);
    let n = 128usize;
    let mut pixels = vec![0u8; n * n * 4];
    for py in 0..n {
        let v = py as f64 / (n - 1) as f64;
        for px in 0..n {
            let u = px as f64 / (n - 1) as f64;
            let g = 0.5 + 0.5 * noise.gradient(u * 6.0, v * 6.0, 6, 6);
            let f = noise.value(u * 16.0, v * 16.0, 16, 16);
            let rock = lerp3([0.22, 0.24, 0.27], [0.40, 0.43, 0.47], g * 0.7 + f * 0.3);
            let snow = [0.91, 0.95, 0.99];
            let snow_t = (v * 0.8 + g * 0.5 - 0.35).clamp(0.0, 1.0);
            let rgb = lerp3(rock, snow, snow_t * 0.75);
            let off = (py * n + px) * 4;
            pixels[off] = to_u8(rgb[0]);
            pixels[off + 1] = to_u8(rgb[1]);
            pixels[off + 2] = to_u8(rgb[2]);
            pixels[off + 3] = 255;
        }
    }
    if let Some(tex) = scene.textures.get_mut(tex_id.0 as usize) {
        tex.pixels = pixels;
    }
}
