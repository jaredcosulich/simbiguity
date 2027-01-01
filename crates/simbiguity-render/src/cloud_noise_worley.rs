//! Tileable 3D Worley cellular noise (`accumulate_worley_grid`) and
//! high-frequency Worley erosion + divergence-free 3D curl detail volume
//! generation (`32³`) for volumetric clouds ([`crate::clouds`]).

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Rng;
#[cfg(all(target_arch = "wasm32", not(target_feature = "simd128")))]
use simbiguity_math::float;
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
use simbiguity_math::F32x4;

use crate::cloud_noise::{accumulate_perlin_grid, build_perm, clamp01_f32};
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
use crate::cloud_noise::{add_x4_tail, load_x4_tail};

/// Packs an RGBA8 texel into one little-endian `u32` (`R | G<<8 | B<<16 | A<<24`).
#[inline]
pub(crate) fn pack_rgba8(r: u8, g: u8, b: u8, a: u8) -> u32 {
    u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16) | (u32::from(a) << 24)
}

/// Generates deterministic jittered Worley feature points for a periodic
/// `cells³` grid.
pub(crate) fn worley_points(cells: usize, rng: &mut Rng) -> Vec<[f32; 3]> {
    let mut pts = vec![[0.0f32; 3]; cells * cells * cells];
    for p in &mut pts {
        p[0] = rng.next_f64() as f32;
        p[1] = rng.next_f64() as f32;
        p[2] = rng.next_f64() as f32;
    }
    pts
}

/// Evaluates one periodic tileable inverted Worley cellular octave (`1 - d`)
/// across a full `s³` grid, pruning neighbours with `d² ≥ 1`, sorting surviving
/// candidates by `dyz²` for early exit, and evaluating 4 `x` lanes at a time
/// via [`F32x4`] SIMD on SIMD targets.
#[inline(never)]
pub(crate) fn accumulate_worley_grid(
    s: usize,
    cells: usize,
    pts: &[[f32; 3]],
    weight: f32,
    dst: &mut [f32],
) {
    let cf = cells as f32 / s as f32;
    let mut cell_idx = vec![0usize; s];
    let mut frac = vec![0.0f32; s];
    for i in 0..s {
        let v = (i as f32 + 0.5) * cf;
        let iv = v as usize;
        cell_idx[i] = iv % cells;
        frac[i] = v - iv as f32;
    }

    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    let (one, w_v) = (F32x4::splat(1.0), F32x4::splat(weight));

    for z in 0..s {
        let (iz, fz) = (cell_idx[z], frac[z]);
        let zs = [(iz + cells - 1) % cells, iz, (iz + 1) % cells];
        let z_base = z * s;
        for y in 0..s {
            let (iy, fy) = (cell_idx[y], frac[y]);
            let ys = [(iy + cells - 1) % cells, iy, (iy + 1) % cells];
            let row_base = (y + z_base) * s;
            let mut px = [0.0f32; 27];
            let mut dyz2 = [0.0f32; 27];

            let mut x_start = 0usize;
            while x_start < s {
                let ix = cell_idx[x_start];
                let fx_min = frac[x_start];
                let mut x_end = x_start + 1;
                while x_end < s && cell_idx[x_end] == ix {
                    x_end += 1;
                }
                let fx_max = frac[x_end - 1];

                let xs = [(ix + cells - 1) % cells, ix, (ix + 1) % cells];
                let mut count = 0usize;
                for (kz, &cz) in zs.iter().enumerate() {
                    let dz = (kz as i32 - 1) as f32 - fz;
                    let z_off = cz * cells;
                    for (ky, &cy) in ys.iter().enumerate() {
                        let dy = (ky as i32 - 1) as f32 - fy;
                        let yz_off = (cy + z_off) * cells;
                        for (kx, &cx) in xs.iter().enumerate() {
                            let p = pts[cx + yz_off];
                            let (ry, rz) = (dy + p[1], dz + p[2]);
                            let yz2 = ry * ry + rz * rz;
                            if yz2 >= 1.0 {
                                continue;
                            }
                            let p_x = (kx as i32 - 1) as f32 + p[0];
                            let dx_min = if p_x < fx_min {
                                fx_min - p_x
                            } else if p_x > fx_max {
                                p_x - fx_max
                            } else {
                                0.0
                            };
                            if dx_min * dx_min + yz2 >= 1.0 {
                                continue;
                            }
                            let mut pos = count;
                            while pos > 0 && dyz2[pos - 1] > yz2 {
                                dyz2[pos] = dyz2[pos - 1];
                                px[pos] = px[pos - 1];
                                pos -= 1;
                            }
                            dyz2[pos] = yz2;
                            px[pos] = p_x;
                            count += 1;
                        }
                    }
                }

                #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
                {
                    let mut xi = x_start;
                    while xi < x_end {
                        let rem = (x_end - xi).min(4);
                        let fx_v = load_x4_tail(&frac, xi, rem, frac[xi]);
                        let mut min_d2 = one;
                        for k in 0..count {
                            let yz2_v = F32x4::splat(dyz2[k]);
                            if k > 0 && min_d2.le(yz2_v).all() {
                                break;
                            }
                            let rx = F32x4::splat(px[k]) - fx_v;
                            min_d2 = min_d2.min(rx * rx + yz2_v);
                        }
                        add_x4_tail(
                            dst,
                            row_base + xi,
                            rem,
                            w_v * (one - min_d2.sqrt().min(one)),
                        );
                        xi += rem;
                    }
                }

                #[cfg(all(target_arch = "wasm32", not(target_feature = "simd128")))]
                for xi in x_start..x_end {
                    let fx = frac[xi];
                    let mut min_d2 = 1.0f32;
                    for k in 0..count {
                        let yz2 = dyz2[k];
                        if yz2 >= min_d2 {
                            break;
                        }
                        let rx = px[k] - fx;
                        let d2 = rx * rx + yz2;
                        if d2 < min_d2 {
                            min_d2 = d2;
                        }
                    }
                    let d = (float::sqrt(f64::from(min_d2)) as f32).min(1.0);
                    dst[row_base + xi] += weight * (1.0 - d);
                }

                x_start = x_end;
            }
        }
    }
}

/// Packs contrast-stretched Worley erosion (`R`) and periodic central-difference
/// divergence-free 3D curl `∇ × ψ` (`G, B, A`) into `s³` RGBA8 `u32` texels.
#[inline]
pub(crate) fn pack_detail_curl_texels(
    s: usize,
    worley_buf: &[f32],
    lo: f32,
    inv_span: f32,
    psi_x: &[f32],
    psi_y: &[f32],
    psi_z: &[f32],
) -> Vec<u32> {
    let diff_scale = 0.5 * s as f32 * 0.12;
    let mut texels = vec![0u32; s * s * s];
    for z in 0..s {
        let zp = (z + 1) % s;
        let zm = (z + s - 1) % s;
        let z_base = z * s;
        for y in 0..s {
            let yp = (y + 1) % s;
            let ym = (y + s - 1) % s;
            let row_base = (y + z_base) * s;
            let row_yp = (yp + z_base) * s;
            let row_ym = (ym + z_base) * s;
            let row_zp = (y + zp * s) * s;
            let row_zm = (y + zm * s) * s;
            for x in 0..s {
                let xp = (x + 1) % s;
                let xm = (x + s - 1) % s;
                let idx = row_base + x;
                let erode = clamp01_f32((worley_buf[idx] - lo) * inv_span);

                let dpsi_z_dy = psi_z[row_yp + x] - psi_z[row_ym + x];
                let dpsi_y_dz = psi_y[row_zp + x] - psi_y[row_zm + x];
                let dpsi_x_dz = psi_x[row_zp + x] - psi_x[row_zm + x];
                let dpsi_z_dx = psi_z[row_base + xp] - psi_z[row_base + xm];
                let dpsi_y_dx = psi_y[row_base + xp] - psi_y[row_base + xm];
                let dpsi_x_dy = psi_x[row_yp + x] - psi_x[row_ym + x];

                let cx = ((dpsi_z_dy - dpsi_y_dz) * diff_scale).clamp(-1.0, 1.0);
                let cy = ((dpsi_x_dz - dpsi_z_dx) * diff_scale).clamp(-1.0, 1.0);
                let cz = ((dpsi_y_dx - dpsi_x_dy) * diff_scale).clamp(-1.0, 1.0);

                let r = (erode * 255.0 + 0.5).min(255.0) as u8;
                let g = ((cx * 0.5 + 0.5) * 255.0 + 0.5).min(255.0) as u8;
                let b = ((cy * 0.5 + 0.5) * 255.0 + 0.5).min(255.0) as u8;
                let a = ((cz * 0.5 + 0.5) * 255.0 + 0.5).min(255.0) as u8;
                texels[idx] = pack_rgba8(r, g, b, a);
            }
        }
    }
    texels
}

/// Generates the deterministic, tileable `size³` RGBA8 high-frequency cloud
/// detail volume (`R` = 3-octave inverted Worley fBm erosion, `G, B, A` =
/// divergence-free 3D curl noise `∇ × ψ` encoded to `0..=255`).
pub(crate) fn generate_detail_curl_volume(seed: u64, size: u32) -> Vec<u32> {
    let s = size.max(4) as usize;
    let total = s * s * s;
    let mut rng = Rng::new(seed);

    let w4 = worley_points(4, &mut rng);
    let w8 = worley_points(8, &mut rng);
    let w16 = worley_points(16, &mut rng);
    let perm_x = build_perm(&mut rng);
    let perm_y = build_perm(&mut rng);
    let perm_z = build_perm(&mut rng);

    let mut worley_buf = vec![0.0f32; total];
    accumulate_worley_grid(s, 4, &w4, 0.625, &mut worley_buf);
    accumulate_worley_grid(s, 8, &w8, 0.25, &mut worley_buf);
    accumulate_worley_grid(s, 16, &w16, 0.125, &mut worley_buf);

    let (mut lo, mut hi) = (1.0f32, 0.0f32);
    for &v in &worley_buf {
        if v < lo {
            lo = v;
        }
        if v > hi {
            hi = v;
        }
    }
    let inv_span = 1.0 / (hi - lo).max(1e-4);

    let mut psi_x = vec![0.0f32; total];
    let mut psi_y = vec![0.0f32; total];
    let mut psi_z = vec![0.0f32; total];
    for (buf, perm) in [
        (&mut psi_x, &perm_x),
        (&mut psi_y, &perm_y),
        (&mut psi_z, &perm_z),
    ] {
        accumulate_perlin_grid(s, 4, perm, 0.72, buf);
        accumulate_perlin_grid(s, 8, perm, 0.28, buf);
    }

    pack_detail_curl_texels(s, &worley_buf, lo, inv_span, &psi_x, &psi_y, &psi_z)
}
