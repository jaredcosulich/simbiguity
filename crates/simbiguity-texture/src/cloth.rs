//! Woven cloth: plain-weave unbleached flax linen with natural yarn slubbing
//! and crisp inter-thread relief.

use simbiguity_math::float;

use crate::maps::{MaterialMaps, Sample};
use crate::noise::Noise;
use crate::{apply_albedo_gain, mix3, scale3, smoothstep, TextureError};

/// Tile side in metres (an 8 cm swatch of medium-weight linen).
const TILE_METRES: f64 = 0.08;
/// Warp and weft thread pairs across one tile (must be even so the plain-weave
/// over/under alternation tiles seamlessly at `u = 1` and `v = 1`).
const THREADS: u32 = 32;

/// Calibrated parameters for woven fabrics (linen, wool, primed canvas),
/// exposing photograph-fitted yarn slubbing, fibre hairiness, weave contrast
/// and gap openness while anchoring mean linear albedo to `simbiguity-materials`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClothParams {
    /// Base fabric linear RGB anchored to `simbiguity-materials`.
    pub base_albedo: [f64; 3],
    /// Base perceptual roughness anchored to `simbiguity-materials`.
    pub base_roughness: f64,
    /// Physical tile span, metres.
    pub tile_metres: f64,
    /// Even thread count per tile along warp and weft.
    pub threads: u32,
    /// Yarn slubbing amplitude (thickness and tonal drift along each yarn).
    pub slub: f64,
    /// Fuzzy fibre hairiness / pile scatter amplitude (`0` = tight canvas,
    /// higher = woolly/fuzzy nap).
    pub hairiness: f64,
    /// Directional wale/rib bias (`0` = balanced plain weave, `1` = knitted
    /// ribbed wales running along one axis).
    pub warp_bias: f64,
    /// Warp/weft tonal contrast and weave shadow depth.
    pub weave_contrast: f64,
    /// Inter-thread gap openness (`0` = primed/filled canvas, `1` = open weave).
    pub gap_depth: f64,
    /// Low-frequency dye/weave undulation across the swatch.
    pub broad_mottle: f64,
    /// Fine fibre twist striation amplitude along each yarn.
    pub twist_amp: f64,
    /// Roughness variation amplitude across yarn crowns and gaps.
    pub roughness_spread: f64,
    /// Multiplier on physical weave relief height.
    pub height_scale: f64,
    /// Per-channel calibration gain locking mean linear albedo onto the
    /// `simbiguity-materials` measurement.
    pub albedo_gain: [f64; 3],
}

impl Default for ClothParams {
    fn default() -> ClothParams {
        ClothParams {
            base_albedo: [0.72, 0.68, 0.58],
            base_roughness: 0.90,
            tile_metres: TILE_METRES,
            threads: THREADS,
            slub: 0.09,
            hairiness: 0.04,
            warp_bias: 0.0,
            weave_contrast: 0.07,
            gap_depth: 0.68,
            broad_mottle: 0.04,
            twist_amp: 0.14,
            roughness_spread: 0.08,
            height_scale: 1.0,
            albedo_gain: [1.0, 1.0, 1.0],
        }
    }
}

/// Circular yarn cross-section height profile for offset `f ∈ [0, 1)` and
/// half-width `half_w`.
fn thread_profile(f: f64, half_w: f64) -> f64 {
    let d = (f - 0.5).abs() / half_w;
    if d < 1.0 {
        float::sqrt((1.0 - d * d).max(0.0))
    } else {
        0.0
    }
}

struct ClothPalette {
    warp_base: [f64; 3],
    weft_base: [f64; 3],
    gap_col: [f64; 3],
}

/// Evaluates one texel of woven cloth at `(u, v)`.
fn cloth_sample(
    noise: &Noise,
    params: &ClothParams,
    threads_even: u32,
    palette: &ClothPalette,
    u: f64,
    v: f64,
) -> Sample {
    let tf = f64::from(threads_even);
    let pi = core::f64::consts::PI;
    let su = u * tf;
    let sv = v * tf;
    let iu = float::floor(su) as i64;
    let iv = float::floor(sv) as i64;
    let fu = su - float::floor(su);
    let fv = sv - float::floor(sv);

    // Yarn slubbing along warp and weft.
    let warp_slub = noise.fbm(u, v, threads_even, 3, 2, 0.5);
    let weft_slub = noise.fbm(u + 0.31, v + 0.57, 3, threads_even, 2, 0.5);

    let slub_w = 0.06 * (params.slub / 0.09).clamp(0.0, 2.5);
    let base_half_w = (0.37 + 0.07 * (1.0 - params.gap_depth.clamp(0.0, 1.0))).clamp(0.30, 0.46);
    let warp_half_w = (base_half_w + slub_w * warp_slub).clamp(0.24, 0.48);
    let weft_half_w = (base_half_w + slub_w * weft_slub).clamp(0.24, 0.48);

    let warp_profile = thread_profile(fu, warp_half_w);
    let weft_profile = thread_profile(fv, weft_half_w);

    let warp_on_top = ((iu + iv) & 1) == 0;
    let warp_arch = 0.5 + 0.5 * float::cos(pi * (fv - 0.5));
    let weft_arch = 0.5 + 0.5 * float::cos(pi * (fu - 0.5));
    let wb = params.warp_bias.clamp(0.0, 1.0);
    let h_warp = warp_profile
        * if warp_on_top {
            0.55 + 0.45 * warp_arch
        } else {
            (0.25 + 0.25 * warp_arch) * (1.0 - wb) + (0.65 + 0.35 * warp_arch) * wb
        };
    let h_weft = weft_profile
        * (1.0 - 0.72 * wb)
        * if warp_on_top {
            0.25 + 0.25 * weft_arch
        } else {
            0.55 + 0.45 * weft_arch
        };

    let h_thread = h_warp.max(h_weft);
    let gap = (1.0 - smoothstep(0.05, 0.22, h_thread)) * params.gap_depth.clamp(0.0, 1.0);
    let is_warp = h_warp >= h_weft;

    let twist = if is_warp {
        noise.value(u * 256.0, v * 64.0, 256, 64)
    } else {
        noise.value(u * 64.0, v * 256.0, 64, 256)
    };
    // Hairiness: isotropic high-frequency stray fibre halo (prominent in wool).
    let fuzz = noise.fbm(u + 0.13, v + 0.41, 48, 48, 3, 0.55);
    let broad = noise.fbm(u + 0.61, v + 0.19, 3, 3, 3, 0.5);

    let warp_col = scale3(palette.warp_base, (1.0 + params.slub * warp_slub).max(0.2));
    let weft_col = scale3(palette.weft_base, (1.0 + params.slub * weft_slub).max(0.2));
    let thread_col = if is_warp { warp_col } else { weft_col };
    let thread_mod = (1.0
        + params.twist_amp * (twist - 0.5)
        + params.hairiness * fuzz
        + params.broad_mottle * broad)
        .max(0.15);
    let mixed = mix3(scale3(thread_col, thread_mod), palette.gap_col, gap);
    let roughness = (params.base_roughness
        + params.roughness_spread * (0.65 * gap + 0.35 * (0.5 - twist) + 0.4 * fuzz))
        .clamp(0.75, 0.99);
    let height = params.height_scale
        * (0.00062 * h_thread - 0.00018 * gap + 0.00014 * params.hairiness * fuzz);
    Sample {
        albedo: apply_albedo_gain(mixed, params.albedo_gain),
        roughness,
        metallic: 0.0,
        height,
    }
}

/// A `size × size` tile of woven cloth baked from `params`.
pub fn cloth_with(
    params: &ClothParams,
    seed: u64,
    size: u32,
) -> Result<MaterialMaps, TextureError> {
    let noise = Noise::new(seed);
    let threads_even = params.threads.max(4).div_ceil(2) * 2;
    let gap_scale = (1.0 - params.gap_depth.clamp(0.0, 0.95)).max(0.05);
    let palette = ClothPalette {
        warp_base: scale3(params.base_albedo, 1.0 + 0.5 * params.weave_contrast),
        weft_base: scale3(params.base_albedo, 1.0 - 0.5 * params.weave_contrast),
        gap_col: scale3(params.base_albedo, gap_scale),
    };

    MaterialMaps::bake(size, params.tile_metres.max(0.01), |u, v| {
        cloth_sample(&noise, params, threads_even, &palette, u, v)
    })
}

/// A `size × size` tile of photograph-calibrated plain-weave natural flax linen.
pub fn linen(seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
    cloth_with(&crate::calibrated::LINEN_PARAMS, seed, size)
}

/// A `size × size` tile of photograph-calibrated woven wool fabric/pile.
pub fn wool(seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
    cloth_with(&crate::calibrated::WOOL_PARAMS, seed, size)
}

/// A `size × size` tile of photograph-calibrated primed artist's canvas.
pub fn canvas(seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
    cloth_with(&crate::calibrated::CANVAS_PARAMS, seed, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plain-weave linen bakes matte dielectric fabric (`roughness >= 0.75`,
    /// `metallic == 0`) with inter-thread height relief and rejects zero size.
    #[test]
    fn linen_weave_has_matte_interthread_relief() {
        assert!(linen(1, 0).is_err());
        // 128×128 gives 4 texels per thread across THREADS = 32, sampling both
        // thread crowns and the inter-thread gaps between warp and weft yarns.
        let Ok(m) = linen(3, 128) else {
            panic!("linen bake failed")
        };
        assert!(m.height_range > 0.0003, "height_range={}", m.height_range);
        assert!(m.metal_rough.pixels.chunks(4).all(|p| p[2] == 0));
        assert!(m.metal_rough.pixels.chunks(4).all(|p| p[1] >= 185));
        assert!(m.ao.pixels.chunks(4).any(|p| p[0] < 245));
    }

    /// `hairiness` adds high-frequency stray-fibre modulation and `warp_bias`
    /// shifts structure-tensor anisotropy toward unidirectional wales.
    #[test]
    fn cloth_hairiness_and_warp_bias_shape_weave_structure() {
        let base = ClothParams {
            hairiness: 0.0,
            warp_bias: 0.0,
            ..ClothParams::default()
        };
        let fuzzy = ClothParams {
            hairiness: 0.45,
            ..base
        };
        let ribbed = ClothParams {
            warp_bias: 0.9,
            ..base
        };
        let (Ok(m_base), Ok(m_fuzzy), Ok(m_ribbed)) = (
            cloth_with(&base, 2, 64),
            cloth_with(&fuzzy, 2, 64),
            cloth_with(&ribbed, 2, 64),
        ) else {
            panic!("cloth_with failed")
        };
        assert_ne!(m_base.albedo.pixels, m_fuzzy.albedo.pixels);
        let s_base = crate::stats::MaterialStats::from_maps(&m_base);
        let s_ribbed = crate::stats::MaterialStats::from_maps(&m_ribbed);
        assert!(
            s_ribbed.orientation_coherence > s_base.orientation_coherence + 0.15,
            "base={} ribbed={}",
            s_base.orientation_coherence,
            s_ribbed.orientation_coherence
        );
    }

    /// Photograph-calibrated `wool` and `canvas` presets bake non-metallic matte
    /// cloth with distinct albedo and relief.
    #[test]
    fn wool_and_canvas_presets_bake_matte_fabrics() {
        let (Ok(w), Ok(c)) = (wool(1, 64), canvas(1, 64)) else {
            panic!("preset bake failed")
        };
        for m in [&w, &c] {
            assert!(m.metal_rough.pixels.chunks(4).all(|p| p[2] == 0));
            assert!(m.metal_rough.pixels.chunks(4).all(|p| p[1] >= 190));
            assert!(m.height_range > 0.0);
        }
        assert_ne!(w.hash(), c.hash());
    }
}
