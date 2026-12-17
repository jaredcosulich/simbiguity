//! Fast deterministic tileable 3D Perlin–Worley base noise (`128³`) and
//! high-frequency Worley + divergence-free 3D curl detail noise (`32³`) for
//! volumetric clouds ([`crate::clouds`]).

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float;

/// Packs an RGBA8 texel into one little-endian `u32` (`R | G<<8 | B<<16 | A<<24`).
#[inline]
pub(crate) fn pack_rgba8(r: u8, g: u8, b: u8, a: u8) -> u32 {
    u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16) | (u32::from(a) << 24)
}

#[inline]
fn clamp01_f32(x: f32) -> f32 {
    if x.is_nan() {
        0.0
    } else {
        x.clamp(0.0, 1.0)
    }
}

#[inline]
fn remap_clamped_f32(v: f32, in_lo: f32, in_hi: f32) -> f32 {
    let span = in_hi - in_lo;
    if span.abs() < 1e-6 {
        if v >= in_hi {
            1.0
        } else {
            0.0
        }
    } else {
        clamp01_f32((v - in_lo) / span)
    }
}

#[inline]
fn fade_f32(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn grad3_f32(hash: u8, x: f32, y: f32, z: f32) -> f32 {
    match hash & 15 {
        0 => x + y,
        1 => -x + y,
        2 => x - y,
        3 => -x - y,
        4 => x + z,
        5 => -x + z,
        6 => x - z,
        7 => -x - z,
        8 => y + z,
        9 => -y + z,
        10 => y - z,
        11 => -y - z,
        12 => y + x,
        13 => -y + z,
        14 => y - x,
        _ => -y - z,
    }
}

pub(crate) fn build_perm(rng: &mut Rng) -> [u8; 256] {
    let mut p = [0u8; 256];
    for (i, slot) in p.iter_mut().enumerate() {
        *slot = i as u8;
    }
    for i in (1..256).rev() {
        let j = (rng.next_u64() as usize) % (i + 1);
        p.swap(i, j);
    }
    p
}

fn worley_points(cells: usize, rng: &mut Rng) -> Vec<[f32; 3]> {
    let mut pts = vec![[0.0f32; 3]; cells * cells * cells];
    for p in &mut pts {
        p[0] = rng.next_f64() as f32;
        p[1] = rng.next_f64() as f32;
        p[2] = rng.next_f64() as f32;
    }
    pts
}

/// Evaluates one periodic tileable 3D Perlin octave across a full `s³` grid
/// using precomputed `(x, y, z)` coordinates, accumulating `weight * sample`.
fn accumulate_perlin_grid(s: usize, period: usize, perm: &[u8; 256], weight: f32, dst: &mut [f32]) {
    let pf = period as f32 / s as f32;
    let mut xs0 = vec![0usize; s];
    let mut xs1 = vec![0usize; s];
    let mut fxs = vec![0.0f32; s];
    let mut sxs = vec![0.0f32; s];
    for i in 0..s {
        let v = (i as f32 + 0.5) * pf;
        let iv = v as usize;
        let f = v - iv as f32;
        xs0[i] = iv % period;
        xs1[i] = (xs0[i] + 1) % period;
        fxs[i] = f;
        sxs[i] = fade_f32(f);
    }

    for z in 0..s {
        let z0 = xs0[z];
        let z1 = xs1[z];
        let fz = fxs[z];
        let sz = sxs[z];
        let fz1 = fz - 1.0;
        let z_base = z * s;
        for y in 0..s {
            let y0 = xs0[y];
            let y1 = xs1[y];
            let fy = fxs[y];
            let sy = sxs[y];
            let fy1 = fy - 1.0;
            let row_base = (y + z_base) * s;
            for x in 0..s {
                let x0 = xs0[x];
                let x1 = xs1[x];
                let fx = fxs[x];
                let sx = sxs[x];
                let fx1 = fx - 1.0;

                let a0 = perm[x0 & 255] as usize;
                let a1 = perm[x1 & 255] as usize;
                let b00 = perm[(a0 + y0) & 255] as usize;
                let b10 = perm[(a1 + y0) & 255] as usize;
                let b01 = perm[(a0 + y1) & 255] as usize;
                let b11 = perm[(a1 + y1) & 255] as usize;

                let n000 = grad3_f32(perm[(b00 + z0) & 255], fx, fy, fz);
                let n100 = grad3_f32(perm[(b10 + z0) & 255], fx1, fy, fz);
                let n010 = grad3_f32(perm[(b01 + z0) & 255], fx, fy1, fz);
                let n110 = grad3_f32(perm[(b11 + z0) & 255], fx1, fy1, fz);
                let n001 = grad3_f32(perm[(b00 + z1) & 255], fx, fy, fz1);
                let n101 = grad3_f32(perm[(b10 + z1) & 255], fx1, fy, fz1);
                let n011 = grad3_f32(perm[(b01 + z1) & 255], fx, fy1, fz1);
                let n111 = grad3_f32(perm[(b11 + z1) & 255], fx1, fy1, fz1);

                let nx00 = lerp_f32(n000, n100, sx);
                let nx10 = lerp_f32(n010, n110, sx);
                let nx01 = lerp_f32(n001, n101, sx);
                let nx11 = lerp_f32(n011, n111, sx);
                let val = lerp_f32(lerp_f32(nx00, nx10, sy), lerp_f32(nx01, nx11, sy), sz);
                dst[row_base + x] += weight * val;
            }
        }
    }
}

/// Evaluates one periodic tileable inverted Worley cellular octave (`1 - d`)
/// across a full `s³` grid, caching the 27 neighbour feature offsets per cell
/// along each row so `128³` builds in milliseconds.
fn accumulate_worley_grid(s: usize, cells: usize, pts: &[[f32; 3]], weight: f32, dst: &mut [f32]) {
    let cf = cells as f32 / s as f32;
    let mut cell_idx = vec![0usize; s];
    let mut frac = vec![0.0f32; s];
    for i in 0..s {
        let v = (i as f32 + 0.5) * cf;
        let iv = v as usize;
        cell_idx[i] = iv % cells;
        frac[i] = v - iv as f32;
    }

    for z in 0..s {
        let iz = cell_idx[z];
        let fz = frac[z];
        let zs = [(iz + cells - 1) % cells, iz, (iz + 1) % cells];
        let z_base = z * s;
        for y in 0..s {
            let iy = cell_idx[y];
            let fy = frac[y];
            let ys = [(iy + cells - 1) % cells, iy, (iy + 1) % cells];
            let row_base = (y + z_base) * s;

            let mut cached_ix = usize::MAX;
            let mut px = [0.0f32; 27];
            let mut dyz2 = [0.0f32; 27];

            for x in 0..s {
                let ix = cell_idx[x];
                let fx = frac[x];
                if ix != cached_ix {
                    cached_ix = ix;
                    let xs = [(ix + cells - 1) % cells, ix, (ix + 1) % cells];
                    let mut k = 0usize;
                    for (kz, &cz) in zs.iter().enumerate() {
                        let dz = (kz as i32 - 1) as f32 - fz;
                        let z_off = cz * cells;
                        for (ky, &cy) in ys.iter().enumerate() {
                            let dy = (ky as i32 - 1) as f32 - fy;
                            let yz_off = (cy + z_off) * cells;
                            for (kx, &cx) in xs.iter().enumerate() {
                                let p = pts[cx + yz_off];
                                let ry = dy + p[1];
                                let rz = dz + p[2];
                                px[k] = (kx as i32 - 1) as f32 + p[0];
                                dyz2[k] = ry * ry + rz * rz;
                                k += 1;
                            }
                        }
                    }
                }
                let mut min_d2 = 1e9f32;
                for k in 0..27 {
                    let rx = px[k] - fx;
                    let d2 = rx * rx + dyz2[k];
                    if d2 < min_d2 {
                        min_d2 = d2;
                    }
                }
                let d = (float::sqrt(f64::from(min_d2)) as f32).min(1.0);
                dst[row_base + x] += weight * (1.0 - d);
            }
        }
    }
}

/// Generates the deterministic, tileable, per-y-slice histogram-equalised
/// 3D Perlin–Worley base shape volume (`s³` R8 bytes, `x` fastest).
pub(crate) fn generate_base_shape_volume(seed: u64, size: u32) -> Vec<u8> {
    let s = size.max(4) as usize;
    let total = s * s * s;
    let mut rng = Rng::new(seed);

    let perm = build_perm(&mut rng);
    let w3 = worley_points(3, &mut rng);
    let w6 = worley_points(6, &mut rng);
    let w12 = worley_points(12, &mut rng);

    let mut perlin_buf = vec![0.0f32; total];
    accumulate_perlin_grid(s, 2, &perm, 0.48, &mut perlin_buf);
    accumulate_perlin_grid(s, 4, &perm, 0.27, &mut perlin_buf);
    accumulate_perlin_grid(s, 8, &perm, 0.16, &mut perlin_buf);
    if s >= 16 {
        accumulate_perlin_grid(s, 16, &perm, 0.09, &mut perlin_buf);
    }

    let mut worley_buf = vec![0.0f32; total];
    accumulate_worley_grid(s, 3, &w3, 0.58, &mut worley_buf);
    accumulate_worley_grid(s, 6, &w6, 0.27, &mut worley_buf);
    accumulate_worley_grid(s, 12, &w12, 0.15, &mut worley_buf);

    let mut raw = vec![0.0f32; total];
    for i in 0..total {
        let perlin = clamp01_f32(0.5 + 0.55 * perlin_buf[i]);
        let worley = clamp01_f32(worley_buf[i]);
        // Schneider & Vos (2015) Perlin–Worley cauliflower carve.
        let pw = remap_clamped_f32(perlin, 1.0 - worley, 1.0);
        raw[i] = clamp01_f32(0.52 * pw + 0.48 * worley);
    }

    // Per-y-slice monotonic histogram equalisation preserves the exact 3D
    // billowing topology while ensuring each horizontal slice is uniform on
    // [0, 1] so coverage threshold `1 - cover` matches `cover` accurately.
    let slice_len = s * s;
    let mut data = vec![0u8; total];
    let mut bins = vec![0u8; slice_len];
    for y in 0..s {
        let mut hist = [0u32; 256];
        let mut idx = 0usize;
        for z in 0..s {
            let row = (y + z * s) * s;
            for x in 0..s {
                let b = (raw[row + x] * 255.0).clamp(0.0, 255.0) as usize;
                hist[b] += 1;
                bins[idx] = b as u8;
                idx += 1;
            }
        }
        let mut lut = [0u8; 256];
        let mut acc = 0u32;
        let denom = (slice_len as f64).max(1.0);
        for (i, &count) in hist.iter().enumerate() {
            acc += count;
            let cdf = (f64::from(acc) - 0.5 * f64::from(count)) / denom;
            lut[i] = (cdf.clamp(0.0, 1.0) * 255.0 + 0.5).min(255.0) as u8;
        }
        let mut out_idx = 0usize;
        for z in 0..s {
            let row = (y + z * s) * s;
            for x in 0..s {
                data[row + x] = lut[bins[out_idx] as usize];
                out_idx += 1;
            }
        }
    }
    data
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

    // Contrast-stretch the high-frequency Worley fBm to span [0, 1] crisply.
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

    // Build periodic vector potential ψ = (ψ_x, ψ_y, ψ_z) on the s³ grid and
    // take periodic central differences so ∇ · (∇ × ψ) = 0 identically.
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

    // Scale central-difference derivatives (`0.5 * s`) so curl fills [-1, 1].
    let diff_scale = 0.5 * s as f32 * 0.12;
    let mut texels = vec![0u32; total];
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
