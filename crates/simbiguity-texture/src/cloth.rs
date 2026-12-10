//! Woven cloth: plain-weave unbleached flax linen with natural yarn slubbing
//! and crisp inter-thread relief.

use simbiguity_math::float;

use crate::maps::{MaterialMaps, Sample};
use crate::noise::Noise;
use crate::{mix3, scale3, smoothstep, TextureError};

/// Tile side in metres (an 8 cm swatch of medium-weight linen).
const TILE_METRES: f64 = 0.08;
/// Warp and weft thread pairs across one tile (must be even so the plain-weave
/// over/under alternation tiles seamlessly at `u = 1` and `v = 1`).
const THREADS: u32 = 32;

/// A `size × size` tile of plain-weave natural flax linen covering 8 cm × 8 cm.
pub fn linen(seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
    let noise = Noise::new(seed);
    let tf = f64::from(THREADS);
    let pi = core::f64::consts::PI;
    MaterialMaps::bake(size, TILE_METRES, |u, v| {
        let su = u * tf;
        let sv = v * tf;
        let iu = float::floor(su) as i64;
        let iv = float::floor(sv) as i64;
        let fu = su - float::floor(su); // 0..1 across one warp thread
        let fv = sv - float::floor(sv); // 0..1 across one weft thread

        // Natural flax slubbing: each yarn thickens and thins irregularly along its run.
        let warp_slub = noise.fbm(u, v, 32, 3, 2, 0.5);
        let weft_slub = noise.fbm(u + 0.31, v + 0.57, 3, 32, 2, 0.5);

        let warp_half_w = (0.37 + 0.06 * warp_slub).clamp(0.26, 0.45);
        let weft_half_w = (0.37 + 0.06 * weft_slub).clamp(0.26, 0.45);

        // Cross-section profile of each cylindrical thread (1 at centre, 0 outside).
        let du = (fu - 0.5).abs() / warp_half_w;
        let dv = (fv - 0.5).abs() / weft_half_w;
        let warp_profile = if du < 1.0 {
            float::sqrt((1.0 - du * du).max(0.0))
        } else {
            0.0
        };
        let weft_profile = if dv < 1.0 {
            float::sqrt((1.0 - dv * dv).max(0.0))
        } else {
            0.0
        };

        // Plain weave: warp rides over weft on even (iu + iv), under on odd.
        let warp_on_top = ((iu + iv) & 1) == 0;
        let warp_arch = 0.5 + 0.5 * float::cos(pi * (fv - 0.5));
        let weft_arch = 0.5 + 0.5 * float::cos(pi * (fu - 0.5));
        let h_warp = warp_profile
            * if warp_on_top {
                0.55 + 0.45 * warp_arch
            } else {
                0.25 + 0.25 * warp_arch
            };
        let h_weft = weft_profile
            * if warp_on_top {
                0.25 + 0.25 * weft_arch
            } else {
                0.55 + 0.45 * weft_arch
            };

        let gap = 1.0 - smoothstep(0.05, 0.22, h_warp.max(h_weft));
        let is_warp = h_warp >= h_weft;
        let h_thread = h_warp.max(h_weft);

        // Fine fibre twist striations along each yarn.
        let twist = if is_warp {
            noise.value(u * 256.0, v * 64.0, 256, 64)
        } else {
            noise.value(u * 64.0, v * 256.0, 64, 256)
        };

        let warp_col = scale3([0.74, 0.69, 0.58], 1.0 + 0.09 * warp_slub);
        let weft_col = scale3([0.69, 0.64, 0.54], 1.0 + 0.09 * weft_slub);
        let gap_col = [0.22, 0.20, 0.16];

        let thread_col = if is_warp { warp_col } else { weft_col };
        let thread_col = scale3(thread_col, 0.90 + 0.18 * twist);
        let albedo = mix3(thread_col, gap_col, gap);

        Sample {
            albedo,
            roughness: (0.84 + 0.12 * gap + 0.04 * (1.0 - twist)).clamp(0.75, 0.98),
            metallic: 0.0,
            // Weave relief ~0.6 mm from inter-thread gap to yarn crown.
            height: 0.00062 * h_thread - 0.00018 * gap,
        }
    })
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
}
