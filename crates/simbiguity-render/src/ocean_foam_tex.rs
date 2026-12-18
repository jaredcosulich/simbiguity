//! Seamless deterministic procedural cellular sea-foam texture baking.

use alloc::vec;

use simbiguity_math::clamp_f64;
use simbiguity_math::float::{floor, sqrt};

use crate::scene::Texture;

/// Deterministic 2D hash returning `[0, 1)` for periodic cellular foam baking.
#[inline]
fn hash2(ix: i32, iy: i32, salt: u32) -> f64 {
    let mut h = (ix as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((iy as u32).wrapping_mul(668_265_263))
        ^ salt.wrapping_mul(2_246_822_519);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    f64::from(h & 0x00ff_ffff) / 16_777_216.0
}

/// Seamless periodic Worley cellular distance `(f1, f2 - f1)` on a `period × period`
/// torus, producing natural polygonal bubble webs and foam pockets.
#[cfg_attr(target_arch = "wasm32", inline(never))]
fn periodic_worley(u: f64, v: f64, period: i32, salt: u32) -> (f64, f64) {
    let px = u * f64::from(period);
    let py = v * f64::from(period);
    let gx = floor(px) as i32;
    let gy = floor(py) as i32;
    let mut f1 = 10.0_f64;
    let mut f2 = 10.0_f64;

    for dy in -1..=1 {
        let cy = (gy + dy).rem_euclid(period);
        for dx in -1..=1 {
            let cx = (gx + dx).rem_euclid(period);
            let ox = hash2(cx, cy, salt);
            let oy = hash2(cx, cy, salt.wrapping_add(17));
            let fx = f64::from(gx + dx) + ox - px;
            let fy = f64::from(gy + dy) + oy - py;
            let d = sqrt(fx * fx + fy * fy);
            if d < f1 {
                f2 = f1;
                f1 = d;
            } else if d < f2 {
                f2 = d;
            }
        }
    }
    (f1, (f2 - f1).max(0.0))
}

/// Seamless periodic value noise on a `period × period` torus in `[0, 1]`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
fn periodic_value_noise(u: f64, v: f64, period: i32, salt: u32) -> f64 {
    let px = u * f64::from(period);
    let py = v * f64::from(period);
    let ix = floor(px) as i32;
    let iy = floor(py) as i32;
    let tx = px - f64::from(ix);
    let ty = py - f64::from(iy);
    let sx = tx * tx * (3.0 - 2.0 * tx);
    let sy = ty * ty * (3.0 - 2.0 * ty);
    let x0 = ix.rem_euclid(period);
    let x1 = (x0 + 1) % period;
    let y0 = iy.rem_euclid(period);
    let y1 = (y0 + 1) % period;
    let a = hash2(x0, y0, salt);
    let b = hash2(x1, y0, salt);
    let c = hash2(x0, y1, salt);
    let d = hash2(x1, y1, salt);
    let top = a + (b - a) * sx;
    let bot = c + (d - c) * sx;
    top + (bot - top) * sy
}

#[inline]
fn smoothstep_unit(e0: f64, e1: f64, x: f64) -> f64 {
    let t = clamp_f64((x - e0) / (e1 - e0), 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Generates a deterministic, seamless tileable multi-channel sea-foam texture
/// (`size × size` linear RGBA8):
/// - **R**: lacy cellular bubble web (foam filaments framing open water pockets)
/// - **G**: fine high-frequency micro-bubble whitecap froth
/// - **B**: anisotropic wind-stretched foam streak filaments
/// - **A**: micro-foam thickness/relief for grazing sunlight highlights
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn generate_foam_texture(size: u32) -> Texture {
    let n = size.clamp(16, 512) as usize;
    let mut pixels = vec![0u8; n * n * 4];
    let inv_n = 1.0 / (n as f64);

    for y in 0..n {
        let v = (y as f64 + 0.5) * inv_n;
        for x in 0..n {
            let u = (x as f64 + 0.5) * inv_n;

            // Gentle periodic domain warp so foam webs look organically turbulent.
            let wx = (periodic_value_noise(u, v, 6, 101) - 0.5) * 0.065;
            let wy = (periodic_value_noise(u, v, 6, 211) - 0.5) * 0.065;
            let wu = (u + wx) - floor(u + wx);
            let wv = (v + wy) - floor(v + wy);

            // R: primary lacy bubble web (cell boundaries + organic cluster breakup).
            let (f1_c, edge_c) = periodic_worley(wu, wv, 8, 13);
            let (_, edge_m) = periodic_worley(wu, wv, 16, 37);
            let web_c = 1.0 - smoothstep_unit(0.02, 0.24, edge_c);
            let web_m = 1.0 - smoothstep_unit(0.03, 0.28, edge_m);
            let breakup = periodic_value_noise(wu, wv, 8, 307);
            let lacy = clamp_f64(
                web_c * 0.62 + web_m * 0.34 + (1.0 - f1_c) * 0.14 * breakup,
                0.0,
                1.0,
            );

            // G: fine dense micro-bubble froth for active breaking whitecaps.
            let (f1_f, edge_f) = periodic_worley(wu, wv, 28, 73);
            let micro = periodic_value_noise(u, v, 32, 419);
            let froth = clamp_f64(
                0.45 * (1.0 - smoothstep_unit(0.0, 0.35, edge_f))
                    + 0.35 * (1.0 - clamp_f64(f1_f * 1.15, 0.0, 1.0))
                    + 0.30 * micro,
                0.0,
                1.0,
            );

            // B: wind-stretched anisotropic foam streaks (compressed across v, elongated along u).
            let su = (u + wx * 0.6) - floor(u + wx * 0.6);
            let sv_raw = v * 2.0 + wy * 1.1;
            let sv = sv_raw - floor(sv_raw);
            let (_, edge_s) = periodic_worley(su, sv, 10, 97);
            let streak_band = periodic_value_noise(su, sv, 6, 521);
            let streak = clamp_f64(
                (1.0 - smoothstep_unit(0.03, 0.32, edge_s)) * (0.45 + 0.55 * streak_band),
                0.0,
                1.0,
            );

            // A: micro-thickness / foam edge relief.
            let relief = clamp_f64(lacy * 0.55 + froth * 0.45, 0.0, 1.0);

            let off = (y * n + x) * 4;
            pixels[off] = (lacy * 255.0 + 0.5) as u8;
            pixels[off + 1] = (froth * 255.0 + 0.5) as u8;
            pixels[off + 2] = (streak * 255.0 + 0.5) as u8;
            pixels[off + 3] = (relief * 255.0 + 0.5) as u8;
        }
    }

    Texture {
        width: n as u32,
        height: n as u32,
        pixels,
        srgb: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `generate_foam_texture` clamps sizes, produces deterministic linear
    /// RGBA8 channels with cellular contrast, and tiles seamlessly across edges.
    #[test]
    fn foam_texture_is_deterministic_linear_contrasted_and_seamless() {
        let small = generate_foam_texture(4);
        assert_eq!((small.width, small.height, small.srgb), (16, 16, false));

        let a = generate_foam_texture(64);
        let b = generate_foam_texture(64);
        assert_eq!(a.pixels, b.pixels);
        assert_eq!(a.pixels.len(), 64 * 64 * 4);

        // Every channel (R lacy web, G froth, B streaks, A relief) spans meaningful contrast.
        for ch in 0..4 {
            let mut lo = 255u8;
            let mut hi = 0u8;
            for px in a.pixels.chunks_exact(4) {
                lo = lo.min(px[ch]);
                hi = hi.max(px[ch]);
            }
            assert!(hi - lo > 60, "channel {ch} lacked contrast: [{lo}, {hi}]");
        }

        // Seamless wrapping: border-to-border jumps match interior adjacent-pixel deltas
        // (no seam discontinuity) and stay smooth at production 256x256 resolution.
        let n = 64usize;
        let mut h_seam = 0u64;
        let mut v_seam = 0u64;
        let mut h_int = 0u64;
        let mut v_int = 0u64;
        for i in 0..n {
            let left = (i * n) * 4;
            let right = (i * n + (n - 1)) * 4;
            let mid_l = (i * n + n / 2) * 4;
            let mid_r = (i * n + n / 2 + 1) * 4;
            let top = i * 4;
            let bot = ((n - 1) * n + i) * 4;
            let mid_t = ((n / 2) * n + i) * 4;
            let mid_b = ((n / 2 + 1) * n + i) * 4;
            h_seam += u64::from(a.pixels[left].abs_diff(a.pixels[right]));
            v_seam += u64::from(a.pixels[top].abs_diff(a.pixels[bot]));
            h_int += u64::from(a.pixels[mid_l].abs_diff(a.pixels[mid_r]));
            v_int += u64::from(a.pixels[mid_t].abs_diff(a.pixels[mid_b]));
        }
        assert!(
            (h_seam as f64) <= (h_int as f64) * 1.6 + 1.0,
            "horizontal seam {h_seam} exceeded interior delta {h_int}"
        );
        assert!(
            (v_seam as f64) <= (v_int as f64) * 1.6 + 1.0,
            "vertical seam {v_seam} exceeded interior delta {v_int}"
        );

        let prod = generate_foam_texture(256);
        let pn = 256usize;
        let mut prod_h = 0u64;
        let mut prod_v = 0u64;
        for i in 0..pn {
            prod_h +=
                u64::from(prod.pixels[(i * pn) * 4].abs_diff(prod.pixels[(i * pn + pn - 1) * 4]));
            prod_v += u64::from(prod.pixels[i * 4].abs_diff(prod.pixels[((pn - 1) * pn + i) * 4]));
        }
        assert!((prod_h as f64) / (pn as f64) < 25.0);
        assert!((prod_v as f64) / (pn as f64) < 25.0);
    }
}
