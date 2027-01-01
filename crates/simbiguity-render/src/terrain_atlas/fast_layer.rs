//! Native-only compile-time-specialised per-row terrain atlas layer evaluator.
//! Gated out on `wasm32` so outdoor WASM bridges stay compact.

use simbiguity_math::float;

use super::fast_noise::quantize_u8_fast;
use super::layer_specs::{SrgbThresholds, LAYER_SPECS};
use crate::terrain_material::{
    smoothstep, TERRAIN_LAYER_COUNT, TERRAIN_LAYER_GRASS, TERRAIN_LAYER_LINEAR_COLOR,
    TERRAIN_LAYER_ROUGHNESS, TERRAIN_LAYER_SCREE, TERRAIN_LAYER_WET_SOIL,
};

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn eval_layer_row_spec<const HAS_WORLEY: bool, const HAS_WAVE: bool, const EXTRA: u8>(
    idx: usize,
    ts: usize,
    inv: f32,
    v: f32,
    n_lo_row: &[f32],
    n_hi_row: &[f32],
    worley_row: &[(f32, f32, f32)],
    srgb_lut: &SrgbThresholds,
    heights_row: &mut [f32],
    roughs_row: &mut [f32],
    aos_row: &mut [f32],
    albedo_row: &mut [u8],
) {
    let base = TERRAIN_LAYER_LINEAR_COLOR[idx];
    let base_r = TERRAIN_LAYER_ROUGHNESS[idx];
    let sp = LAYER_SPECS[idx];
    let wave_mul = sp.wave_freq * core::f32::consts::TAU;

    for lx in 0..ts {
        let n_lo = n_lo_row[lx];
        let n_hi = n_hi_row[lx];
        let (feat, cid) = if HAS_WORLEY {
            let (w_d1, w_edge, w_cid) = worley_row[lx];
            let mask = smoothstep(0.04, 0.22, w_edge);
            let f = if EXTRA == 3 {
                (1.0 - w_d1 * 0.75).clamp(0.0, 1.0) * mask
            } else {
                mask * (1.0 - w_d1 * 0.35)
            };
            (f, w_cid)
        } else {
            (0.0, 0.5 * (n_lo + n_hi))
        };

        let wave = if HAS_WAVE {
            let coord = if sp.wave_axis_v {
                v + 0.10 * (n_lo - 0.5)
            } else {
                (lx as f32 + 0.5) * inv + 0.045 * n_lo
            };
            0.5 + 0.5 * float::sin(f64::from(coord * wave_mul)) as f32
        } else {
            0.0
        };

        let combined_feat = if HAS_WORLEY && HAS_WAVE {
            0.60 * feat + 0.40 * wave
        } else if HAS_WORLEY {
            feat
        } else {
            wave
        };

        let h = (sp.h_base + sp.h_lo * n_lo + sp.h_hi * n_hi + sp.h_feat * combined_feat)
            .max(sp.h_min)
            .min(sp.h_max);
        let tone_t = if HAS_WORLEY {
            0.55 * cid + 0.45 * combined_feat
        } else if HAS_WAVE {
            wave
        } else {
            0.60 * n_lo + 0.40 * n_hi
        };
        let mut shade = sp.shade_lo + sp.shade_span * tone_t;
        let mut add = [0.0f32; 3];
        let mut rough = base_r + sp.rough_var * (n_hi - 0.5);
        if EXTRA == 1 {
            let dry = smoothstep(0.58, 0.85, n_lo);
            add = [0.045 * dry, 0.020 * dry, 0.0];
            rough += 0.06 * dry;
        } else if EXTRA == 2 {
            let puddle = 1.0 - smoothstep(0.32, 0.56, n_lo);
            let moss = smoothstep(0.62, 0.84, n_lo) * n_hi;
            shade *= 1.0 - 0.28 * puddle;
            add[1] = 0.032 * moss;
            rough = base_r * (1.0 - 0.55 * puddle) + 0.18 * moss;
        }
        let r0 = (base[0] * shade + add[0]).min(0.95);
        let r1 = (base[1] * shade + add[1]).min(0.96);
        let r2 = (base[2] * shade + add[2]).min(0.98);
        let ao_t = if HAS_WORLEY { feat } else { h };
        heights_row[lx] = h;
        roughs_row[lx] = rough.max(sp.rough_min).min(sp.rough_max);
        aos_row[lx] = (sp.ao_base + (1.0 - sp.ao_base) * ao_t).clamp(0.35, 1.0);
        let dst = lx * 4;
        albedo_row[dst] = srgb_lut.encode(r0);
        albedo_row[dst + 1] = srgb_lut.encode(r1);
        albedo_row[dst + 2] = srgb_lut.encode(r2);
        albedo_row[dst + 3] = quantize_u8_fast(h);
    }
}

/// Evaluates one row of a terrain material atlas layer on native targets with
/// layer-constant branches specialised at compile time.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(super) fn eval_layer_row_native(
    layer: usize,
    ts: usize,
    inv: f32,
    v: f32,
    n_lo_row: &[f32],
    n_hi_row: &[f32],
    worley_row: &[(f32, f32, f32)],
    srgb_lut: &SrgbThresholds,
    heights_row: &mut [f32],
    roughs_row: &mut [f32],
    aos_row: &mut [f32],
    albedo_row: &mut [u8],
) {
    let idx = layer.min(TERRAIN_LAYER_COUNT - 1);
    macro_rules! go {
        ($w:expr, $wv:expr, $ex:expr) => {
            eval_layer_row_spec::<$w, $wv, $ex>(
                idx,
                ts,
                inv,
                v,
                n_lo_row,
                n_hi_row,
                worley_row,
                srgb_lut,
                heights_row,
                roughs_row,
                aos_row,
                albedo_row,
            )
        };
    }
    match idx {
        TERRAIN_LAYER_GRASS => go!(false, false, 1),
        TERRAIN_LAYER_WET_SOIL => go!(false, false, 2),
        TERRAIN_LAYER_SCREE => go!(true, false, 3),
        2 => go!(true, true, 0),
        4 => go!(false, true, 0),
        1 | 7 => go!(true, false, 0),
        _ => go!(false, false, 0),
    }
}
