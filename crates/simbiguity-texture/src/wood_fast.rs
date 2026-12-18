//! Row-accelerated `F64x2` wood texture baker, bit-identical to
//! [`crate::wood::wood_scalar`].
//!
//! Precomputes the 1D column coordinates (`rx`, `tx`, and contiguous lattice
//! cell runs) for the ten row-aligned noise octaves once per tile, hoists
//! per-cell gradient/value lookups out of the inner pixel loop, and evaluates
//! the three small warped-octave gradient grids (`1×3`, `2×6`, `4×12`) in
//! dedicated non-spilling row passes before shading each row.

use alloc::vec;

use simbiguity_core::Rng;
use simbiguity_math::F64x2;

use crate::image::{unorm8, Image, SrgbEncoder};
use crate::maps::{finish_maps_with_minmax, MaterialMaps};
use crate::noise::Noise;
use crate::wood::{Figure, Species};
use crate::{check_size, TextureError};

pub(crate) mod noise_rows;
pub(crate) mod warped_rows;

use noise_rows::{eval_fbm3_row, eval_value_row, fbm3_plans, XPlan};
use warped_rows::{eval_warped_row, floor_bounded_x2, WarpedTables};

/// Two-lane Hermite smoothstep using a pre-subtracted `span = e1 - e0`.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn smoothstep_span_x2(e0: F64x2, span: F64x2, x: F64x2) -> F64x2 {
    let t = ((x - e0) / span).clamp(F64x2::splat(0.0), F64x2::splat(1.0));
    t * t * (F64x2::splat(3.0) - F64x2::splat(2.0) * t)
}

/// Pre-evaluated per-row noise channels fed into [`shade_wood_row`].
struct RowInputs<'a> {
    u: &'a [f64],
    bend: &'a [f64],
    streak: &'a [f64],
    pore: &'a [f64],
}

/// Output scanlines written by [`shade_wood_row`].
struct RowOutputs<'a> {
    albedo: &'a mut [u8],
    mr: &'a mut [u8],
    height: &'a mut [f64],
}

/// Shades `out.height.len() / 2` pairs of wood texels into `out`.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn shade_wood_pairs(
    species: &Species,
    figure: Figure,
    srgb: &SrgbEncoder,
    v: f64,
    years: f64,
    inp: &RowInputs<'_>,
    out: &mut RowOutputs<'_>,
    min_h: &mut f64,
    max_h: &mut f64,
) {
    let pairs = out.height.len() / 2;
    let p2 = pairs * 2;
    let p8 = pairs * 8;
    let u_p = &inp.u[..p2];
    let b_p = &inp.bend[..p2];
    let st_p = &inp.streak[..p2];
    let pr_p = &inp.pore[..p2];
    let ab_p = &mut out.albedo[..p8];
    let mr_p = &mut out.mr[..p8];
    let ht_p = &mut out.height[..p2];

    let v_rings = F64x2::splat(v * f64::from(species.rings));
    let slant_v = F64x2::splat(f64::from(figure.slant));
    let wander_v = F64x2::splat(species.wander);
    let years_term = F64x2::splat(1.2 * years);
    let phase_v = F64x2::splat(figure.phase);
    let one = F64x2::splat(1.0);
    let e0_a = F64x2::splat(0.55);
    let span_a = F64x2::splat(0.88) - e0_a;
    let e0_b = F64x2::splat(0.95);
    let span_b = one - e0_b;
    let pore_lo = F64x2::splat(1.0 - 0.12 * species.pores);
    let span_p = one - pore_lo;
    let early = species.earlywood.map(F64x2::splat);
    let delta = [0, 1, 2].map(|c| F64x2::splat(species.latewood[c]) - early[c]);
    let base_rough = F64x2::splat(species.roughness);

    let mut lo = *min_h;
    let mut hi = *max_h;
    for i in 0..pairs {
        let k = i * 2;
        let uv = F64x2::new(u_p[k], u_p[k + 1]);
        let bv = F64x2::new(b_p[k], b_p[k + 1]);
        let st = F64x2::new(st_p[k], st_p[k + 1]);
        let p = F64x2::new(pr_p[k], pr_p[k + 1]);
        let r = v_rings + slant_v * uv + wander_v * bv + years_term + phase_v;
        let s = r - floor_bounded_x2(r);
        let late =
            smoothstep_span_x2(e0_a, span_a, s) * (one - smoothstep_span_x2(e0_b, span_b, s));
        let pore = smoothstep_span_x2(pore_lo, span_p, p) * (one - late);
        let factor = (one + F64x2::splat(0.12) * st) * (one - F64x2::splat(0.55) * pore);
        let r_ch = ((early[0] + delta[0] * late) * factor).to_array();
        let g_ch = ((early[1] + delta[1] * late) * factor).to_array();
        let b_ch = ((early[2] + delta[2] * late) * factor).to_array();
        let rough = (base_rough + F64x2::splat(0.12) * late - F64x2::splat(0.05) * st).to_array();
        let h_val = (F64x2::splat(0.0003) * late - F64x2::splat(0.0005) * pore
            + F64x2::splat(0.00005) * st)
            .to_array();
        let base = i * 8;
        for lane in 0..2 {
            let o = base + lane * 4;
            ab_p[o + 3] = 255;
            ab_p[o] = srgb.encode(r_ch[lane]);
            ab_p[o + 1] = srgb.encode(g_ch[lane]);
            ab_p[o + 2] = srgb.encode(b_ch[lane]);
            mr_p[o + 3] = 255;
            mr_p[o] = 255;
            mr_p[o + 1] = unorm8(rough[lane]);
            mr_p[o + 2] = 0;
            let h = h_val[lane];
            ht_p[k + lane] = h;
            if h < lo {
                lo = h;
            }
            if h > hi {
                hi = h;
            }
        }
    }
    *min_h = lo;
    *max_h = hi;
}

/// Shades and packs one complete row of wood texels from pre-evaluated
/// `bend`, `streak` and `pore` row buffers.
#[allow(clippy::too_many_arguments)]
fn shade_wood_row(
    species: &Species,
    figure: Figure,
    srgb: &SrgbEncoder,
    v: f64,
    years: f64,
    inp: &RowInputs<'_>,
    out: &mut RowOutputs<'_>,
    min_h: &mut f64,
    max_h: &mut f64,
) {
    let n = out.height.len();
    shade_wood_pairs(species, figure, srgb, v, years, inp, out, min_h, max_h);
    if n % 2 == 1 {
        let x = n - 1;
        let tail_in = RowInputs {
            u: &inp.u[x..x + 2],
            bend: &inp.bend[x..x + 2],
            streak: &inp.streak[x..x + 2],
            pore: &inp.pore[x..x + 2],
        };
        let mut a_pad = [0u8; 8];
        let mut m_pad = [0u8; 8];
        let mut h_pad = [0.0; 2];
        let mut tail_out = RowOutputs {
            albedo: &mut a_pad,
            mr: &mut m_pad,
            height: &mut h_pad,
        };
        let (mut dlo, mut dhi) = (0.0, 0.0);
        shade_wood_pairs(
            species,
            figure,
            srgb,
            v,
            years,
            &tail_in,
            &mut tail_out,
            &mut dlo,
            &mut dhi,
        );
        out.albedo[x * 4..x * 4 + 4].copy_from_slice(&a_pad[..4]);
        out.mr[x * 4..x * 4 + 4].copy_from_slice(&m_pad[..4]);
        let h = h_pad[0];
        out.height[x] = h;
        if h < *min_h {
            *min_h = h;
        }
        if h > *max_h {
            *max_h = h;
        }
    }
}

/// Bakes a `size × size` wood tile using row-precomputed `F64x2` noise plans,
/// bit-identical to [`crate::wood::wood_scalar`].
pub(crate) fn bake_wood(
    species: &Species,
    seed: u64,
    size: u32,
) -> Result<MaterialMaps, TextureError> {
    #[cfg(all(target_arch = "x86_64", not(target_feature = "sse4.1")))]
    if !species.wander.is_finite() || species.wander.abs() >= 1e12 {
        return crate::wood::wood_scalar(species, seed, size);
    }
    check_size(size, size)?;
    let n = size as usize;
    let n_even = (n + 1) & !1;
    let inv = 1.0 / f64::from(size);
    let noise = Noise::new(seed);
    let figure = Figure::random(&mut Rng::with_stream(seed, 3));
    let warped = WarpedTables::new(&noise);
    let srgb = SrgbEncoder::new();

    let mut u_row = vec![0.0; n_even];
    for (x, slot) in u_row[..n].iter_mut().enumerate() {
        *slot = (x as f64 + 0.5) * inv;
    }
    let wu_plans = fbm3_plans(n, 0.37, 1);
    let wv_plans = fbm3_plans(n, 0.73, 1);
    let streak_plans = fbm3_plans(n, 0.0, 2);
    let pore_plan = XPlan::new(n, 0.0, 12);

    let mut wu = vec![0.0; n_even];
    let mut wv = vec![0.0; n_even];
    let mut bend = vec![0.0; n_even];
    let mut streak = vec![0.0; n_even];
    let mut pore_val = vec![0.0; n_even];

    let mut albedo = Image::new(size, size);
    let mut metal_rough = Image::new(size, size);
    let mut heights = vec![0.0; n * n];
    let mut min_h = f64::INFINITY;
    let mut max_h = f64::NEG_INFINITY;

    for y in 0..n {
        let v = (y as f64 + 0.5) * inv;
        let years = noise.fbm(0.31, v, 1, 2, 2, 0.5);
        eval_fbm3_row(&noise, &wu_plans, 1, 3, v + 0.11, &mut wu);
        eval_fbm3_row(&noise, &wv_plans, 1, 3, v + 0.59, &mut wv);
        eval_warped_row(&warped, &u_row, v, &mut wu, &mut wv, &mut bend);
        eval_fbm3_row(&noise, &streak_plans, 2, 96, v, &mut streak);
        eval_value_row(&noise, &pore_plan, 12, v * 220.0, 220, &mut pore_val);

        let px_off = y * n * 4;
        let px_end = px_off + n * 4;
        let inp = RowInputs {
            u: &u_row,
            bend: &bend,
            streak: &streak,
            pore: &pore_val,
        };
        let mut out = RowOutputs {
            albedo: &mut albedo.pixels[px_off..px_end],
            mr: &mut metal_rough.pixels[px_off..px_end],
            height: &mut heights[y * n..(y + 1) * n],
        };
        shade_wood_row(
            species, figure, &srgb, v, years, &inp, &mut out, &mut min_h, &mut max_h,
        );
    }

    Ok(finish_maps_with_minmax(
        albedo,
        metal_rough,
        &heights,
        min_h,
        max_h,
        size,
        0.5,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wood::wood_scalar;
    use crate::MAX_SIZE;

    /// `bake_wood` must match scalar `wood_scalar` bit-for-bit across OAK,
    /// WALNUT, and PINE for odd and even tile dimensions.
    #[test]
    fn bake_wood_matches_scalar_across_species_and_odd_even_sizes() {
        for species in [&Species::OAK, &Species::WALNUT, &Species::PINE] {
            for size in [1u32, 5, 15, 32] {
                let Ok(fast) = bake_wood(species, 7, size) else {
                    panic!("bake_wood failed for size={size}")
                };
                let Ok(scalar) = wood_scalar(species, 7, size) else {
                    panic!("wood_scalar failed for size={size}")
                };
                assert_eq!(fast, scalar, "size={size}");
            }
        }
    }

    /// `bake_wood` must reject invalid sizes (`0` and `> MAX_SIZE`) and fall
    /// back cleanly to `wood_scalar` when `wander` is extreme or non-finite.
    #[test]
    fn bake_wood_handles_bad_size_and_extreme_wander_fallback() {
        assert_eq!(
            bake_wood(&Species::OAK, 1, 0),
            Err(TextureError::BadSize {
                width: 0,
                height: 0
            })
        );
        assert!(bake_wood(&Species::OAK, 1, MAX_SIZE + 1).is_err());

        for extreme in [1e13, -1e13, f64::NAN] {
            let spec = Species {
                wander: extreme,
                ..Species::OAK
            };
            let Ok(fast) = bake_wood(&spec, 3, 8) else {
                panic!("bake_wood fallback failed for wander={extreme}")
            };
            let Ok(scalar) = wood_scalar(&spec, 3, 8) else {
                panic!("wood_scalar failed for wander={extreme}")
            };
            assert_eq!(fast, scalar, "wander={extreme}");
        }
    }
}
