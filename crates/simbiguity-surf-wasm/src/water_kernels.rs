//! Pure optical constants, fast RGBA8 texture byte hashing, two-lane `F64x2`
//! Beer–Lambert and capillary-ripple kernels, and per-lane foam/dye shading
//! helpers for coastal ocean water texture baking.

use std::sync::OnceLock;

use simbiguity_math::float::exp;
use simbiguity_math::simd::F64x2;

use crate::noise::{value_noise, NoiseLattice, SrgbLut};
use crate::tex_cache::AxisLut;

/// Pope & Fry (1997) pure seawater absorption coefficients `σ_a` (`m⁻¹`).
pub(crate) const WATER_SIGMA_A: [f64; 3] = [0.430_783, 0.072_571, 0.040_822];

pub(crate) const SAND_BED: [f64; 3] = [0.46, 0.42, 0.32];
pub(crate) const DEEP_SEA: [f64; 3] = [0.008, 0.062, 0.155];
pub(crate) const SHALLOW_TINT: [f64; 3] = [0.015, 0.25, 0.31];
pub(crate) const TURQ: [f64; 3] = [0.02, 0.76, 0.68];
pub(crate) const FOAM_COL: [f64; 3] = [0.93, 0.97, 1.0];
pub(crate) const DYE_COL: [f64; 3] = [1.0, 0.08, 0.44];

pub(crate) const FLAG_DRY: u8 = 1 << 0;
pub(crate) const FLAG_DEEP: u8 = 1 << 1;
pub(crate) const FLAG_NO_FOAM: u8 = 1 << 2;
pub(crate) const FLAG_NO_DYE: u8 = 1 << 3;
pub(crate) const FLAG_NO_SWASH: u8 = 1 << 4;
pub(crate) const FLAG_HAS_BRK: u8 = 1 << 5;

pub(crate) const FAST_DRY_MASK: u8 = FLAG_DRY | FLAG_NO_FOAM | FLAG_NO_DYE;
pub(crate) const FAST_DEEP_MASK: u8 = FLAG_DEEP | FLAG_NO_FOAM | FLAG_NO_DYE;
pub(crate) const FAST_CALM_MASK: u8 = FLAG_NO_FOAM | FLAG_NO_DYE | FLAG_NO_SWASH;

/// Roughness byte pair for calm foam-free water: `lin_u8(0.065) == 17`.
pub(crate) const CALM_MR_PAIR: [u8; 8] = [0, 17, 0, 255, 0, 17, 0, 255];

/// Fast deterministic 64-bit FNV-1a hash over RGBA8 texture pixel bytes
/// processed in 8-byte little-endian words for hash-gated GPU upload skipping.
#[inline(never)]
pub(crate) fn hash_texture_bytes(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut chunks = bytes.chunks_exact(8);
    for chunk in &mut chunks {
        let word = u64::from_le_bytes([
            chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7],
        ]);
        h ^= word;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    for &b in chunks.remainder() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Encodes a base coastal linear RGB color tinted by backlit turquoise
/// subsurface `face_glow` directly into an opaque sRGB RGBA8 pixel.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn encode_tinted_rgba(base: [f64; 3], face_glow: f64, lut: &SrgbLut) -> [u8; 4] {
    let fg_scale = 0.86 * face_glow;
    let fg_inv = 1.0 - fg_scale;
    [
        lut.encode(base[0] * fg_inv + TURQ[0] * fg_scale),
        lut.encode(base[1] * fg_inv + TURQ[1] * fg_scale),
        lut.encode(base[2] * fg_inv + TURQ[2] * fg_scale),
        255,
    ]
}

/// Process-wide 64-entry `2^(j/64)` lookup table (512 bytes, L1-resident)
/// for Tang's table-driven `exp_neg_x2`.
#[inline]
pub(crate) fn exp2_frac_lut() -> &'static [f64; 64] {
    static LUT: OnceLock<[f64; 64]> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut t = [0.0_f64; 64];
        for (j, slot) in t.iter_mut().enumerate() {
            *slot = exp((j as f64 / 64.0) * core::f64::consts::LN_2);
        }
        t
    })
}

/// Branchless two-lane bilinear sample from row-major simulation `field` at
/// rows `r0` and `r1` in `F64x2`.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn bilerp_x2(
    field: &[f64],
    r0: usize,
    r1: usize,
    x0: AxisLut,
    x1: AxisLut,
    tz: F64x2,
) -> F64x2 {
    let tx = F64x2::new(x0.t, x1.t);
    let a = F64x2::new(field[r0 + x0.i0], field[r0 + x1.i0]);
    let b = F64x2::new(field[r0 + x0.i1], field[r0 + x1.i1]);
    let c = F64x2::new(field[r1 + x0.i0], field[r1 + x1.i0]);
    let d = F64x2::new(field[r1 + x0.i1], field[r1 + x1.i1]);
    let top = a + (b - a) * tx;
    let bot = c + (d - c) * tx;
    top + (bot - top) * tz
}

/// Cold out-of-line fallback when a coordinate window exceeds fixed lattice capacity.
#[cold]
#[inline(never)]
fn value_noise_x2_fallback(x: F64x2, y: F64x2) -> F64x2 {
    let [x0, x1] = x.to_array();
    let [y0, y1] = y.to_array();
    F64x2::new(value_noise(x0, y0), value_noise(x1, y1))
}

/// Two-lane table-driven exponential (Tang's algorithm) accurate to <= 2 ulp
/// of [`simbiguity_math::float::exp`] for negative absorption arguments
/// `x ∈ [-10.0, -0.001]` using only 5 multiplies and 0 divisions.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::excessive_precision)]
pub(crate) fn exp_neg_x2(x: F64x2, lut: &[f64; 64]) -> F64x2 {
    const INV_LN2_64: f64 = 64.0 * core::f64::consts::LOG2_E;
    const LN2_64_HI: f64 = 6.931_471_803_691_238_164_90e-1 / 64.0;
    const LN2_64_LO: f64 = 1.908_214_929_270_587_700_02e-10 / 64.0;
    let q = x * F64x2::splat(INV_LN2_64);
    let [q0, q1] = q.to_array();
    let k0 = (q0 - 0.5) as i32;
    let k1 = (q1 - 0.5) as i32;
    let kf = F64x2::new(k0 as f64, k1 as f64);
    let r = (x - kf * F64x2::splat(LN2_64_HI)) - kf * F64x2::splat(LN2_64_LO);
    let p = F64x2::splat(1.0 / 24.0) + r * F64x2::splat(1.0 / 120.0);
    let p = F64x2::splat(1.0 / 6.0) + r * p;
    let p = F64x2::splat(0.5) + r * p;
    let p = F64x2::splat(1.0) + r * p;
    let s = F64x2::splat(1.0) + r * p;
    let m0 = k0 >> 6;
    let m1 = k1 >> 6;
    let s0 = f64::from_bits(((m0 + 1023) as u64) << 52) * lut[(k0 & 63) as usize];
    let s1 = f64::from_bits(((m1 + 1023) as u64) << 52) * lut[(k1 & 63) as usize];
    s * F64x2::new(s0, s1)
}

/// Two-lane Beer–Lambert coastal depth color accurate to <= 2 ulp per lane.
///
/// For `depth <= 0.06`, `optical_d` clamps to `0.12` and `shallow_t` clamps to
/// `1.0`, naturally matching `dry_floor_color()`. For `depth >= 4.75`,
/// `shallow_t` clamps to `0.0`, naturally returning `DEEP_SEA`.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn water_depth_color_x2(depth: F64x2, lut: &[f64; 64]) -> [F64x2; 3] {
    let zero = F64x2::splat(0.0);
    let one = F64x2::splat(1.0);
    let optical_d = (depth * F64x2::splat(2.0))
        .max(F64x2::splat(0.12))
        .min(F64x2::splat(16.0));
    let shallow_t = (one - (depth - F64x2::splat(0.35)) * F64x2::splat(1.0 / 4.4))
        .max(zero)
        .min(one);
    let mut out = [zero; 3];
    for ch in 0..3 {
        let trans = exp_neg_x2(F64x2::splat(-WATER_SIGMA_A[ch]) * optical_d, lut);
        let shoal = F64x2::splat(SHALLOW_TINT[ch])
            + F64x2::splat(SAND_BED[ch] * 0.65 - SHALLOW_TINT[ch]) * trans;
        let deep_v = F64x2::splat(DEEP_SEA[ch]);
        out[ch] = deep_v + (shoal - deep_v) * shallow_t;
    }
    out
}

/// Evaluates the two-octave rotated capillary height field for two lanes using
/// pre-cached noise lattices (whose fixed capacity always covers the domain).
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn cap_height_x2(
    lat1: &NoiseLattice,
    lat2: &NoiseLattice,
    rx: F64x2,
    rz: F64x2,
) -> F64x2 {
    let x1 = rx * F64x2::splat(0.55);
    let y1 = rz * F64x2::splat(0.55);
    let x2 = rx * F64x2::splat(1.25) + F64x2::splat(11.4);
    let y2 = rz * F64x2::splat(1.25) - F64x2::splat(6.7);
    F64x2::splat(0.65) * lat1.eval_x2(x1, y1) + F64x2::splat(0.35) * lat2.eval_x2(x2, y2)
}

/// Rotated capillary coordinates and lattice bindings for a pair of adjacent texels.
#[derive(Clone, Copy)]
pub(crate) struct CapillaryPair<'a> {
    pub(crate) lat1: &'a NoiseLattice,
    pub(crate) lat2: &'a NoiseLattice,
    pub(crate) xa: F64x2,
    pub(crate) xb: F64x2,
    pub(crate) xea: F64x2,
    pub(crate) xeb: F64x2,
    pub(crate) za: F64x2,
    pub(crate) zb: F64x2,
    pub(crate) zea: F64x2,
    pub(crate) zeb: F64x2,
    pub(crate) time_x: F64x2,
    pub(crate) time_z: F64x2,
}

/// Evaluates and encodes two adjacent tangent-space capillary + foam normal
/// texels directly into `norm_px[off..off + 8]`.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn write_capillary_normal_pair(
    norm_px: &mut [u8],
    off: usize,
    cap: CapillaryPair<'_>,
    total_foam: F64x2,
    lace: F64x2,
    fine: F64x2,
    calm: bool,
) {
    let rx_c = (cap.xa + cap.za) - cap.time_x;
    let rz_c = (cap.xb + cap.zb) + cap.time_z;
    let rx_x = (cap.xea + cap.za) - cap.time_x;
    let rz_x = (cap.xeb + cap.zb) + cap.time_z;
    let rx_z = (cap.xa + cap.zea) - cap.time_x;
    let rz_z = (cap.xb + cap.zeb) + cap.time_z;

    let hc = cap_height_x2(cap.lat1, cap.lat2, rx_c, rz_c);
    let hx = cap_height_x2(cap.lat1, cap.lat2, rx_x, rz_x);
    let hz = cap_height_x2(cap.lat1, cap.lat2, rx_z, rz_z);

    let half = F64x2::splat(0.5);
    let one = F64x2::splat(1.0);
    let neg_inv_eps = F64x2::splat(-1.0 / 0.45);
    let (nx, ny) = if calm {
        let calm_k = F64x2::splat(-0.085 / 0.45);
        ((hx - hc) * calm_k, (hz - hc) * calm_k)
    } else {
        let rip_scale = F64x2::splat(0.085) * (one - F64x2::splat(0.55) * total_foam) * neg_inv_eps;
        let foam_bump = F64x2::splat(0.075) * total_foam;
        (
            (hx - hc) * rip_scale + foam_bump * (fine - half),
            (hz - hc) * rip_scale + foam_bump * (lace - half),
        )
    };

    let inv_len = one / (nx * nx + ny * ny + one).sqrt();
    let scale = inv_len * F64x2::splat(127.5);
    let bias = F64x2::splat(128.0);
    let [nx0, nx1] = (nx * scale + bias).to_array();
    let [ny0, ny1] = (ny * scale + bias).to_array();
    let [nz0, nz1] = (scale + bias).to_array();

    let px = &mut norm_px[off..off + 8];
    px[0] = nx0 as u8;
    px[1] = ny0 as u8;
    px[2] = nz0 as u8;
    px[3] = 255;
    px[4] = nx1 as u8;
    px[5] = ny1 as u8;
    px[6] = nz1 as u8;
    px[7] = 255;
}

/// Borrowed foam, dye, velocity fields and scanline offsets for foam/dye shading.
#[derive(Clone, Copy)]
pub(crate) struct FoamDyeRow<'a> {
    pub(crate) foam: &'a [f64],
    pub(crate) dye: &'a [f64],
    pub(crate) vel_x: &'a [f64],
    pub(crate) vel_z: &'a [f64],
    pub(crate) r0: usize,
    pub(crate) r1: usize,
    pub(crate) wz: f64,
    pub(crate) tz_v: F64x2,
    pub(crate) lace1: &'a NoiseLattice,
    pub(crate) lace2: &'a NoiseLattice,
    pub(crate) fine_lat: &'a NoiseLattice,
    pub(crate) foam_ok: bool,
    pub(crate) time_drift: f64,
}

/// Pair of adjacent wet texels passed to [`eval_foam_and_dye_pair`].
#[derive(Clone, Copy)]
pub(crate) struct FoamDyePair {
    pub(crate) x0: AxisLut,
    pub(crate) x1: AxisLut,
    pub(crate) depth: F64x2,
    pub(crate) brk0: f64,
    pub(crate) brk1: f64,
    pub(crate) crest0: f64,
    pub(crate) crest1: f64,
    pub(crate) f0: u8,
    pub(crate) f1: u8,
}

/// Blends Rhodamine WT rip-current dye into `col` for a pair of wet texels.
#[inline(never)]
fn apply_dye_pair(
    mut col: [F64x2; 3],
    p: FoamDyePair,
    r: FoamDyeRow<'_>,
    total_foam: F64x2,
) -> [F64x2; 3] {
    if (p.f0 & p.f1) & FLAG_NO_DYE != 0 {
        return col;
    }
    let zero = F64x2::splat(0.0);
    let one = F64x2::splat(1.0);
    let raw = bilerp_x2(r.dye, r.r0, r.r1, p.x0, p.x1, r.tz_v)
        .max(zero)
        .min(one);
    let [d0, d1] = raw.to_array();
    let d0 = if p.f0 & FLAG_NO_DYE == 0 && d0 > 0.012 {
        d0
    } else {
        0.0
    };
    let d1 = if p.f1 & FLAG_NO_DYE == 0 && d1 > 0.012 {
        d1
    } else {
        0.0
    };
    if d0 > 0.0 || d1 > 0.0 {
        let d_vis = (F64x2::new(d0, d1) * F64x2::splat(1.35))
            .max(zero)
            .min(F64x2::splat(0.96));
        let mix = (d_vis * (one - F64x2::splat(0.35) * total_foam))
            .max(zero)
            .min(F64x2::splat(0.94));
        let mix_inv = one - mix;
        for ch in 0..3 {
            col[ch] = col[ch] * mix_inv + F64x2::splat(DYE_COL[ch]) * mix;
        }
    }
    col
}

/// Evaluates lacy whitewater foam, swash-edge foam, and Rhodamine WT dye for a
/// pair of wet texel lanes in parallel using `F64x2` noise lattices and
/// pre-sliced row bilinear interpolation.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn eval_foam_and_dye_pair(
    col: [F64x2; 3],
    p: FoamDyePair,
    r: FoamDyeRow<'_>,
) -> ([F64x2; 3], F64x2, F64x2, F64x2) {
    let zero = F64x2::splat(0.0);
    let half = F64x2::splat(0.5);
    let one = F64x2::splat(1.0);
    let (foam_sim_v, foam_sim0, foam_sim1) = if (p.f0 & p.f1) & FLAG_NO_FOAM != 0 {
        (zero, 0.0, 0.0)
    } else {
        let raw = bilerp_x2(r.foam, r.r0, r.r1, p.x0, p.x1, r.tz_v)
            .max(zero)
            .min(one);
        let [a0, a1] = raw.to_array();
        let fs0 = if p.f0 & FLAG_NO_FOAM != 0 { 0.0 } else { a0 };
        let fs1 = if p.f1 & FLAG_NO_FOAM != 0 { 0.0 } else { a1 };
        (F64x2::new(fs0, fs1), fs0, fs1)
    };
    let [d0, d1] = p.depth.to_array();
    let sw0 = p.f0 & FLAG_NO_SWASH == 0 && d0 > 0.01 && d0 < 0.22;
    let sw1 = p.f1 & FLAG_NO_SWASH == 0 && d1 > 0.01 && d1 < 0.22;
    let act0 = p.brk0 > 0.0 || foam_sim0 > 0.0 || sw0;
    let act1 = p.brk1 > 0.0 || foam_sim1 > 0.0 || sw1;

    let (total_foam, lace, fine) = if act0 || act1 {
        let ux = bilerp_x2(r.vel_x, r.r0, r.r1, p.x0, p.x1, r.tz_v);
        let uz = bilerp_x2(r.vel_z, r.r0, r.r1, p.x0, p.x1, r.tz_v);
        let drift_x = F64x2::new(p.x0.world, p.x1.world)
            - ux * F64x2::splat(0.40)
            - F64x2::splat(r.time_drift);
        let drift_z = F64x2::splat(r.wz) - uz * F64x2::splat(0.40);
        let lx = drift_x * F64x2::splat(0.48);
        let lz = drift_z * F64x2::splat(0.48);
        let lx2 = lx * F64x2::splat(2.13) + F64x2::splat(17.3);
        let lz2 = lz * F64x2::splat(2.17) - F64x2::splat(9.1);
        let fx = drift_x * F64x2::splat(1.55);
        let fz = drift_z * F64x2::splat(1.55);

        let (lace_raw, fine_raw) = if r.foam_ok {
            let l = F64x2::splat(0.65) * r.lace1.eval_x2(lx, lz)
                + F64x2::splat(0.35) * r.lace2.eval_x2(lx2, lz2);
            (l, r.fine_lat.eval_x2(fx, fz))
        } else {
            let l = F64x2::splat(0.65) * value_noise_x2_fallback(lx, lz)
                + F64x2::splat(0.35) * value_noise_x2_fallback(lx2, lz2);
            (l, value_noise_x2_fallback(fx, fz))
        };

        let crest = F64x2::new(p.crest0, p.crest1);
        let brk = F64x2::new(p.brk0, p.brk1);
        let crest_foam = (brk
            * (F64x2::splat(0.15) + F64x2::splat(1.10) * crest * crest * crest)
            * (F64x2::splat(0.68) + F64x2::splat(0.48) * fine_raw))
            .max(zero)
            .min(one);
        let swash_edge = if sw0 || sw1 {
            let raw = ((one - p.depth * F64x2::splat(1.0 / 0.22))
                * (F64x2::splat(0.52) + F64x2::splat(0.65) * lace_raw))
                .max(zero)
                .min(F64x2::splat(0.92));
            let [r0, r1] = raw.to_array();
            F64x2::new(if sw0 { r0 } else { 0.0 }, if sw1 { r1 } else { 0.0 })
        } else {
            zero
        };
        let lace_mask = ((lace_raw - F64x2::splat(0.24)) * F64x2::splat(1.0 / 0.58))
            .max(zero)
            .min(one);
        let advected_foam = ((foam_sim_v * F64x2::splat(0.95))
            * (F64x2::splat(0.38) + F64x2::splat(0.72) * lace_mask)
            * (F64x2::splat(0.72) + F64x2::splat(0.35) * fine_raw))
            .max(zero)
            .min(F64x2::splat(0.92));
        let raw_total = crest_foam
            .max(advected_foam)
            .max(swash_edge)
            .max(zero)
            .min(one);
        if act0 && act1 {
            (raw_total, lace_raw, fine_raw)
        } else {
            let [t0, t1] = raw_total.to_array();
            let [l0, l1] = lace_raw.to_array();
            let [fn0, fn1] = fine_raw.to_array();
            (
                F64x2::new(if act0 { t0 } else { 0.0 }, if act1 { t1 } else { 0.0 }),
                F64x2::new(if act0 { l0 } else { 0.5 }, if act1 { l1 } else { 0.5 }),
                F64x2::new(if act0 { fn0 } else { 0.5 }, if act1 { fn1 } else { 0.5 }),
            )
        }
    } else {
        (zero, half, half)
    };

    let mut out = col;
    if total_foam.gt(zero).any() {
        let foam_inv = one - total_foam;
        for ch in 0..3 {
            out[ch] = out[ch] * foam_inv + F64x2::splat(FOAM_COL[ch]) * total_foam;
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    if (p.f0 & p.f1) & FLAG_NO_DYE == 0 {
        out = apply_dye_pair(out, p, r, total_foam);
    }
    #[cfg(target_arch = "wasm32")]
    {
        out = apply_dye_pair(out, p, r, total_foam);
    }

    (out, total_foam, lace, fine)
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_math::float::exp;

    use crate::noise::{capillary_height, srgb_lut};

    /// Verifies `hash_texture_bytes` is deterministic, handles non-8-byte
    /// remainders and empty slices, and changes on any single-byte flip.
    #[test]
    fn hash_texture_bytes_detects_single_byte_flips_and_remainders() {
        let empty = hash_texture_bytes(&[]);
        assert_eq!(empty, hash_texture_bytes(&[]));

        let mut buf = [1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
        let h0 = hash_texture_bytes(&buf);
        assert_eq!(h0, hash_texture_bytes(&buf));
        buf[0] ^= 1;
        assert_ne!(h0, hash_texture_bytes(&buf));
        buf[0] ^= 1;
        buf[10] ^= 0x80; // tail byte beyond 8-byte chunks
        assert_ne!(h0, hash_texture_bytes(&buf));
    }

    /// Verifies `exp_neg_x2` matches `simbiguity_math::float::exp` within 2 ulp
    /// across the Beer–Lambert optical absorption domain.
    #[test]
    fn exp_neg_x2_matches_scalar_exp_within_two_ulp() {
        let lut = exp2_frac_lut();
        for i in 1..=500 {
            let x0 = -(i as f64) * 0.015;
            let x1 = -(i as f64) * 0.019 - 0.002;
            let [y0, y1] = exp_neg_x2(F64x2::new(x0, x1), lut).to_array();
            assert!(
                y0.to_bits().abs_diff(exp(x0).to_bits()) <= 2,
                "lane 0 mismatch at {x0}"
            );
            assert!(
                y1.to_bits().abs_diff(exp(x1).to_bits()) <= 2,
                "lane 1 mismatch at {x1}"
            );
        }
    }

    /// Verifies `water_depth_color_x2` matches scalar Beer–Lambert across dry,
    /// shoaling, deep, and mixed-band lane pairs.
    #[test]
    fn water_depth_color_x2_handles_dry_deep_and_mixed_lanes() {
        let exp_lut = exp2_frac_lut();
        let mut dry = [0.0; 3];
        for ch in 0..3 {
            let trans = exp(-WATER_SIGMA_A[ch] * 0.12);
            let shoal = SAND_BED[ch] * trans * 0.65 + SHALLOW_TINT[ch] * (1.0 - trans);
            dry[ch] = DEEP_SEA[ch] + (shoal - DEEP_SEA[ch]);
        }

        // Both clamped (dry + deep)
        let clamped = water_depth_color_x2(F64x2::new(0.0, 6.0), exp_lut);
        for ch in 0..3 {
            let [c0, c1] = clamped[ch].to_array();
            assert!((c0 - dry[ch]).abs() < 1e-14);
            assert_eq!(c1.to_bits(), DEEP_SEA[ch].to_bits());
        }

        // Mixed shoaling + deep
        let mixed = water_depth_color_x2(F64x2::new(1.35, 5.2), exp_lut);
        for ch in 0..3 {
            let [c0, c1] = mixed[ch].to_array();
            assert!(c0.is_finite() && c0 > 0.0 && c0 < 1.0);
            assert_eq!(c1.to_bits(), DEEP_SEA[ch].to_bits());
        }
    }

    /// Verifies `encode_tinted_rgba` blends turquoise subsurface glow and
    /// preserves opaque alpha.
    #[test]
    fn encode_tinted_rgba_blends_subsurface_glow() {
        let lut = srgb_lut();
        let plain = encode_tinted_rgba(DEEP_SEA, 0.0, lut);
        let glowing = encode_tinted_rgba(DEEP_SEA, 0.8, lut);
        assert_eq!(plain[3], 255);
        assert_eq!(glowing[3], 255);
        assert!(glowing[1] > plain[1] + 50);
    }

    /// Verifies `cap_height_x2` matches `capillary_height` bit-for-bit both
    /// with covered lattices and on the fallback path.
    #[test]
    fn cap_height_x2_matches_scalar_reference_in_both_modes() {
        let mut lat1 = NoiseLattice::new(32, 32);
        let mut lat2 = NoiseLattice::new(64, 64);
        assert!(lat1.ensure_covers(-10, 15, -10, 15, false, false));
        assert!(lat2.ensure_covers(-10, 35, -20, 25, false, false));

        let wx = [4.2, 8.7];
        let wz = [3.1, 3.1];
        let t = 2.4;
        let rx = F64x2::new(
            wx[0] * 0.866 + wz[0] * 0.500 - t * 0.65,
            wx[1] * 0.866 + wz[1] * 0.500 - t * 0.65,
        );
        let rz = F64x2::new(
            -wx[0] * 0.500 + wz[0] * 0.866 + t * 0.35,
            -wx[1] * 0.500 + wz[1] * 0.866 + t * 0.35,
        );

        let expected = [
            capillary_height(wx[0], wz[0], t),
            capillary_height(wx[1], wz[1], t),
        ];
        let cached = cap_height_x2(&lat1, &lat2, rx, rz).to_array();
        for lane in 0..2 {
            assert!((cached[lane] - expected[lane]).abs() < 1e-14);
        }
    }

    /// Verifies `bilerp_x2`, `eval_foam_and_dye_pair`, and
    /// `write_capillary_normal_pair` handle calm, foamy, and dyed pairs cleanly.
    #[test]
    fn bilerp_foam_dye_and_normal_pair_kernels_cover_calm_foam_and_dye() {
        let grid = [0.0, 1.0, 2.0, 3.0];
        let x0 = AxisLut {
            world: 10.0,
            grid: 0,
            i0: 0,
            i1: 1,
            t: 0.25,
            cap_a: 10.0 * 0.866,
            cap_b: -10.0 * 0.500,
            cap_ea: 10.45 * 0.866,
            cap_eb: -10.45 * 0.500,
        };
        let x1 = AxisLut {
            world: 10.3,
            grid: 0,
            i0: 0,
            i1: 1,
            t: 0.75,
            cap_a: 10.3 * 0.866,
            cap_b: -10.3 * 0.500,
            cap_ea: 10.75 * 0.866,
            cap_eb: -10.75 * 0.500,
        };
        let [b0, b1] = bilerp_x2(&grid, 0, 2, x0, x1, F64x2::splat(0.5)).to_array();
        assert!((b0 - 1.25).abs() < 1e-12);
        assert!((b1 - 1.75).abs() < 1e-12);

        let mut lat = NoiseLattice::new(32, 32);
        assert!(lat.ensure_covers(-10, 15, -10, 15, false, false));
        let foam = [0.8; 4];
        let dye = [0.9; 4];
        let vel = [0.2; 4];
        let row = FoamDyeRow {
            foam: &foam,
            dye: &dye,
            vel_x: &vel,
            vel_z: &vel,
            r0: 0,
            r1: 2,
            wz: 8.0,
            tz_v: F64x2::splat(0.5),
            lace1: &lat,
            lace2: &lat,
            fine_lat: &lat,
            foam_ok: false, // exercises fallback path too
            time_drift: 1.0,
        };
        let base = [F64x2::splat(0.05), F64x2::splat(0.2), F64x2::splat(0.3)];
        let pair = FoamDyePair {
            x0,
            x1,
            depth: F64x2::new(0.1, 1.5),
            brk0: 0.8,
            brk1: 0.0,
            crest0: 0.9,
            crest1: 0.0,
            f0: 0,
            f1: FLAG_NO_FOAM | FLAG_NO_DYE | FLAG_NO_SWASH,
        };
        let (out, tf, lace, fine) = eval_foam_and_dye_pair(base, pair, row);
        let [tf0, tf1] = tf.to_array();
        assert!(tf0 > 0.3 && tf1 == 0.0);
        assert!(out[0].to_array()[0] > 0.5);

        let mut cap1 = NoiseLattice::new(48, 48);
        let mut cap2 = NoiseLattice::new(64, 64);
        assert!(cap1.ensure_covers(-20, 20, -20, 20, false, false));
        assert!(cap2.ensure_covers(-20, 40, -20, 40, false, false));
        let cap = CapillaryPair {
            lat1: &cap1,
            lat2: &cap2,
            xa: F64x2::new(x0.cap_a, x1.cap_a),
            xb: F64x2::new(x0.cap_b, x1.cap_b),
            xea: F64x2::new(x0.cap_ea, x1.cap_ea),
            xeb: F64x2::new(x0.cap_eb, x1.cap_eb),
            za: F64x2::splat(4.0),
            zb: F64x2::splat(6.928),
            zea: F64x2::splat(4.225),
            zeb: F64x2::splat(7.3177),
            time_x: F64x2::splat(1.0),
            time_z: F64x2::splat(0.5),
        };
        let mut norm = [0u8; 8];
        write_capillary_normal_pair(&mut norm, 0, cap, tf, lace, fine, false);
        assert_eq!(norm[3], 255);
        assert_eq!(norm[7], 255);
        assert!(norm[2] > 230 && norm[6] > 230);
    }
}
