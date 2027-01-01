//! Procedural textures, noise, and color utilities for the 3D sunlit pool and
//! pebble creek scene in `simbiguity-optics-wasm`.

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::{float, Vec3};
use simbiguity_render::Texture;

/// Warm-to-neutral solar RGB tint factor for solar altitude `alt_deg` (degrees).
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn sun_rgb_for_altitude(alt_deg: f64) -> [f64; 3] {
    let golden = 1.0 - float::clamp_f64((alt_deg - 18.0) / 34.0, 0.0, 1.0);
    [1.0, 1.0 - 0.18 * golden, 0.96 - 0.42 * golden]
}

/// Converts a linear light component `[0, 1]` to an 8-bit sRGB channel byte.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn linear_to_srgb_u8(lin: f64) -> u8 {
    let c = float::clamp_f64(lin, 0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * float::powf(c, 1.0 / 2.4) - 0.055
    };
    float::clamp_f64(s * 255.0 + 0.5, 0.0, 255.0) as u8
}

/// Bit-identical lookup accelerator for [`linear_to_srgb_u8`].
///
/// Precomputes the exact IEEE-754 `f64` threshold for each of the 255 sRGB
/// step transitions `k -> k + 1` plus a 4096-bucket power-of-two hint table so
/// every texture bake avoids `f64::powf` while returning the exact same byte.
pub(crate) struct SrgbLut {
    thresh: [f64; 255],
    hint: [u8; 4097],
}

impl SrgbLut {
    #[inline(never)]
    pub(crate) fn new() -> alloc::boxed::Box<Self> {
        let mut lut = alloc::boxed::Box::new(Self {
            thresh: [0.0_f64; 255],
            hint: [0_u8; 4097],
        });
        let one_bits = 1.0_f64.to_bits();
        for (k, slot) in lut.thresh.iter_mut().enumerate() {
            let target = (k + 1) as u8;
            let s_mid = (k as f64 + 0.5) / 255.0;
            let approx = if s_mid <= 12.92 * 0.003_130_8 {
                s_mid / 12.92
            } else {
                float::powf((s_mid + 0.055) / 1.055, 2.4)
            };
            let mut bits = approx.to_bits();
            while bits > 0 && linear_to_srgb_u8(f64::from_bits(bits - 1)) >= target {
                bits -= 1;
            }
            while bits < one_bits && linear_to_srgb_u8(f64::from_bits(bits)) < target {
                bits += 1;
            }
            *slot = f64::from_bits(bits);
        }

        for (b, slot) in lut.hint.iter_mut().enumerate() {
            *slot = linear_to_srgb_u8(b as f64 * (1.0 / 4096.0));
        }

        lut
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    pub(crate) fn lookup(&self, lin: f64) -> u8 {
        if lin <= 0.0 || lin.is_nan() {
            return 0;
        }
        if lin >= 1.0 {
            return 255;
        }
        let idx = ((lin * 4096.0) as usize).min(4095);
        let mut lo = self.hint[idx];
        let hi = self.hint[idx + 1];
        while lo < hi && lin >= self.thresh[lo as usize] {
            lo += 1;
        }
        lo
    }
}

/// Deterministic 2D integer hash mapped to `[0, 1]`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn hash_2d(x: u32, y: u32) -> f64 {
    let mut h = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    f64::from(h & 0xFFFF) / 65535.0
}

/// Smooth bilinear value noise over `(x, y)`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn smooth_noise(x: f64, y: f64) -> f64 {
    let ix = float::floor(x) as i32;
    let iy = float::floor(y) as i32;
    let fx = x - f64::from(ix);
    let fy = y - f64::from(iy);
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash_2d(ix as u32, iy as u32);
    let b = hash_2d((ix + 1) as u32, iy as u32);
    let c = hash_2d(ix as u32, (iy + 1) as u32);
    let d = hash_2d((ix + 1) as u32, (iy + 1) as u32);
    (a + (b - a) * ux) + ((c + (d - c) * ux) - (a + (b - a) * ux)) * uy
}

/// Precomputes linear RGB ceramic pool-tile albedo (`nx × ny`).
pub(crate) fn build_pool_floor_albedo(nx: usize, ny: usize) -> Vec<[f64; 3]> {
    let mut out = vec![[0.0; 3]; nx * ny];
    let tile_step = (nx / 8).max(4);
    for j in 0..ny {
        let tj = j / tile_step;
        let lj = j % tile_step;
        let grout_z = lj == 0;
        let bevel_z = lj == 1 || lj + 1 == tile_step;
        for i in 0..nx {
            let ti = i / tile_step;
            let li = i % tile_step;
            let grout_x = li == 0;
            let bevel_x = li == 1 || li + 1 == tile_step;
            let idx = j * nx + i;
            if grout_x || grout_z {
                out[idx] = [0.22, 0.36, 0.44];
            } else {
                let var = (hash_2d(ti as u32, tj as u32) - 0.5) * 0.07;
                let checker = ((ti + tj) & 1) == 0;
                let base = if checker {
                    [0.28 + var, 0.62 + var * 0.8, 0.78 + var * 0.5]
                } else {
                    [0.24 + var, 0.57 + var * 0.8, 0.73 + var * 0.5]
                };
                let bevel = if bevel_x || bevel_z { 0.94 } else { 1.0 };
                out[idx] = [
                    float::clamp_f64(base[0] * bevel, 0.05, 0.95),
                    float::clamp_f64(base[1] * bevel, 0.05, 0.95),
                    float::clamp_f64(base[2] * bevel, 0.05, 0.95),
                ];
            }
        }
    }
    out
}

/// Precomputes linear RGB riverbed gravel & smooth pebble albedo (`nx × ny`).
pub(crate) fn build_creek_floor_albedo(nx: usize, ny: usize) -> Vec<[f64; 3]> {
    let mut out = vec![[0.0; 3]; nx * ny];
    let palette: [[f64; 3]; 6] = [
        [0.44, 0.36, 0.25], // warm sandy ochre
        [0.30, 0.31, 0.32], // river slate
        [0.50, 0.41, 0.28], // sunlit limestone
        [0.34, 0.34, 0.26], // olive river rock
        [0.46, 0.33, 0.24], // warm terracotta cobble
        [0.38, 0.39, 0.35], // pale quartz pebble
    ];
    let cells = 12.0;
    for j in 0..ny {
        let v = j as f64 / ny as f64 * cells;
        let cj = float::floor(v) as i32;
        for i in 0..nx {
            let u = i as f64 / nx as f64 * cells;
            let ci = float::floor(u) as i32;
            let mut best_d2 = 9.0;
            let mut second_d2 = 9.0;
            let mut best_id = 0u32;
            for dj in -1..=1 {
                for di in -1..=1 {
                    let gx = ci + di;
                    let gy = cj + dj;
                    let ox = hash_2d(gx as u32, gy as u32) * 0.72 + 0.14;
                    let oy = hash_2d((gx + 31) as u32, (gy + 17) as u32) * 0.72 + 0.14;
                    let dx = (f64::from(gx) + ox) - u;
                    let dy = (f64::from(gy) + oy) - v;
                    let d2 = dx * dx + dy * dy;
                    if d2 < best_d2 {
                        second_d2 = best_d2;
                        best_d2 = d2;
                        best_id = (gx as u32).wrapping_mul(73) ^ (gy as u32).wrapping_mul(151);
                    } else if d2 < second_d2 {
                        second_d2 = d2;
                    }
                }
            }
            let edge = float::sqrt(second_d2) - float::sqrt(best_d2);
            let sand_mix = float::clamp_f64(1.0 - edge * 7.5, 0.0, 1.0);
            let grain = (smooth_noise(u * 3.5, v * 3.5) - 0.5) * 0.08;
            let stone = palette[(best_id as usize) % palette.len()];
            let sand = [0.34 + grain, 0.30 + grain * 0.9, 0.22 + grain * 0.7];
            let shade = 0.84 + 0.24 * float::clamp_f64(1.0 - best_d2 * 1.4, 0.0, 1.0);
            out[j * nx + i] = [
                float::clamp_f64(
                    (stone[0] * shade + grain) * (1.0 - sand_mix) + sand[0] * sand_mix,
                    0.04,
                    0.95,
                ),
                float::clamp_f64(
                    (stone[1] * shade + grain) * (1.0 - sand_mix) + sand[1] * sand_mix,
                    0.04,
                    0.95,
                ),
                float::clamp_f64(
                    (stone[2] * shade + grain) * (1.0 - sand_mix) + sand[2] * sand_mix,
                    0.04,
                    0.95,
                ),
            ];
        }
    }
    out
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn write_srgb_rgba(pixels: &mut [u8], p: usize, r: f64, g: f64, b: f64) {
    pixels[p] = linear_to_srgb_u8(r);
    pixels[p + 1] = linear_to_srgb_u8(g);
    pixels[p + 2] = linear_to_srgb_u8(b);
    pixels[p + 3] = 255;
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn write_normal_rgba(pixels: &mut [u8], p: usize, nx: f64, ny: f64) {
    let n = Vec3::new(nx, ny, 1.0).normalize().unwrap_or(Vec3::Z);
    pixels[p] = (n.x * 127.0 + 128.0) as u8;
    pixels[p + 1] = (n.y * 127.0 + 128.0) as u8;
    pixels[p + 2] = (n.z * 127.0 + 128.0) as u8;
    pixels[p + 3] = 255;
}

/// Builds a warm travertine / limestone coping texture.
pub(crate) fn build_travertine_texture(size: usize) -> Texture {
    let mut pixels = vec![255u8; size * size * 4];
    for j in 0..size {
        let v = j as f64 / size as f64;
        for i in 0..size {
            let u = i as f64 / size as f64;
            let vein =
                smooth_noise(u * 5.0, v * 14.0) * 0.65 + smooth_noise(u * 14.0, v * 28.0) * 0.35;
            let pore = if smooth_noise(u * 26.0, v * 48.0) < 0.14 {
                0.86
            } else {
                1.0
            };
            let tone = (0.74 + 0.14 * (vein - 0.5)) * pore;
            write_srgb_rgba(
                &mut pixels,
                (j * size + i) * 4,
                tone * 1.02,
                tone * 0.94,
                tone * 0.80,
            );
        }
    }
    Texture {
        width: size as u32,
        height: size as u32,
        pixels,
        srgb: true,
    }
}

/// Builds a mossy rocky creek-bank texture.
pub(crate) fn build_riverbank_texture(size: usize) -> Texture {
    let mut pixels = vec![255u8; size * size * 4];
    for j in 0..size {
        let v = j as f64 / size as f64;
        for i in 0..size {
            let u = i as f64 / size as f64;
            let n1 = smooth_noise(u * 7.0, v * 7.0);
            let n2 = smooth_noise(u * 20.0, v * 20.0);
            let moss = float::clamp_f64((n1 - 0.45) * 2.2, 0.0, 1.0);
            let earth = [0.22 + 0.08 * n2, 0.19 + 0.06 * n2, 0.13 + 0.04 * n2];
            let green = [0.16 + 0.05 * n2, 0.28 + 0.09 * n2, 0.12 + 0.04 * n2];
            write_srgb_rgba(
                &mut pixels,
                (j * size + i) * 4,
                earth[0] * (1.0 - moss) + green[0] * moss,
                earth[1] * (1.0 - moss) + green[1] * moss,
                earth[2] * (1.0 - moss) + green[2] * moss,
            );
        }
    }
    Texture {
        width: size as u32,
        height: size as u32,
        pixels,
        srgb: true,
    }
}

/// Builds a tangent-space normal map for ceramic tiles with recessed grout seams.
pub(crate) fn build_tile_normal_texture(size: usize) -> Texture {
    let mut pixels = vec![255u8; size * size * 4];
    let step = (size / 8).max(4);
    for j in 0..size {
        let lj = j % step;
        let ny = if lj == 1 {
            0.35
        } else if lj + 1 == step {
            -0.35
        } else {
            0.0
        };
        for i in 0..size {
            let li = i % step;
            let nx = if li == 1 {
                0.35
            } else if li + 1 == step {
                -0.35
            } else {
                0.0
            };
            write_normal_rgba(&mut pixels, (j * size + i) * 4, nx, ny);
        }
    }
    Texture {
        width: size as u32,
        height: size as u32,
        pixels,
        srgb: false,
    }
}

/// Builds a tangent-space normal map for organic river pebbles.
pub(crate) fn build_pebble_normal_texture(size: usize) -> Texture {
    let mut pixels = vec![255u8; size * size * 4];
    let eps = 1.0 / size as f64;
    for j in 0..size {
        let v = j as f64 / size as f64;
        for i in 0..size {
            let u = i as f64 / size as f64;
            let hx =
                smooth_noise((u + eps) * 14.0, v * 14.0) - smooth_noise((u - eps) * 14.0, v * 14.0);
            let hy =
                smooth_noise(u * 14.0, (v + eps) * 14.0) - smooth_noise(u * 14.0, (v - eps) * 14.0);
            write_normal_rgba(&mut pixels, (j * size + i) * 4, -hx * 2.2, -hy * 2.2);
        }
    }
    Texture {
        width: size as u32,
        height: size as u32,
        pixels,
        srgb: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Procedural pool and creek textures have expected dimensions, color-space flags, and bounded channels.
    #[test]
    fn procedural_textures_and_color_helpers_stay_in_bounds() {
        assert_eq!(linear_to_srgb_u8(0.0), 0);
        assert_eq!(linear_to_srgb_u8(1.0), 255);
        assert!(linear_to_srgb_u8(0.5) > 180);

        let noon = sun_rgb_for_altitude(80.0);
        let golden = sun_rgb_for_altitude(20.0);
        assert!(
            golden[2] < noon[2],
            "golden hour sun must be warmer than noon"
        );

        let pool_alb = build_pool_floor_albedo(32, 32);
        let creek_alb = build_creek_floor_albedo(32, 32);
        assert_eq!(pool_alb.len(), 32 * 32);
        assert_eq!(creek_alb.len(), 32 * 32);

        let trav = build_travertine_texture(16);
        let bank = build_riverbank_texture(16);
        let tile_n = build_tile_normal_texture(16);
        let peb_n = build_pebble_normal_texture(16);
        assert!(trav.srgb && bank.srgb);
        assert!(!tile_n.srgb && !peb_n.srgb);
        assert_eq!(trav.pixels.len(), 16 * 16 * 4);
        assert_eq!(tile_n.pixels.len(), 16 * 16 * 4);
        assert_eq!(peb_n.pixels.len(), 16 * 16 * 4);
    }

    /// `SrgbLut::lookup` returns the exact same `u8` as `linear_to_srgb_u8`
    /// across edge values, every IEEE-754 step transition threshold and its
    /// adjacent ULPs, and a dense linear sweep over `[0, 1]`.
    #[test]
    fn srgb_lut_matches_linear_to_srgb_u8_bit_identically() {
        let lut = SrgbLut::new();
        for edge in [
            f64::NAN,
            f64::NEG_INFINITY,
            -1.0,
            -0.0,
            0.0,
            f64::MIN_POSITIVE,
            0.003_130_8,
            1.0,
            1.5,
            f64::INFINITY,
        ] {
            assert_eq!(
                lut.lookup(edge),
                linear_to_srgb_u8(edge),
                "mismatch at edge value {edge:?}"
            );
        }
        for (k, &t) in lut.thresh.iter().enumerate() {
            let bits = t.to_bits();
            for probe_bits in [bits.saturating_sub(1), bits, bits + 1] {
                let x = f64::from_bits(probe_bits);
                assert_eq!(
                    lut.lookup(x),
                    linear_to_srgb_u8(x),
                    "mismatch near threshold {k} ({x:e})"
                );
            }
        }
        for i in 0..=4096 {
            let x = i as f64 / 4096.0;
            assert_eq!(
                lut.lookup(x),
                linear_to_srgb_u8(x),
                "mismatch at dense sample {i} ({x})"
            );
        }
    }
}
