//! Procedural botanical broadleaf-sprig and conifer needle-bough texture
//! bakers and RGB edge dilation for [`crate::forest_assets`].

use std::vec::Vec;

use simbiguity_math::float;
use simbiguity_render::Texture;

use crate::forest_textures::{linear_to_srgb_u8, tile_value_noise};

/// Evaluates one broadleaf 15-leaf twig sprig sample at `u, v ∈ [0, 1]`.
/// Returns `(alpha, shade, nx, ny, is_stem)`.
#[inline(never)]
fn eval_broadleaf_sprig(u: f64, v: f64) -> (f64, f64, f64, f64, bool) {
    let (mut best_a, mut best_s, mut best_nx, mut best_ny, mut is_stem) =
        (0.0_f64, 1.0_f64, 0.0_f64, 0.0_f64, false);
    let stem_x = 0.50 + 0.025 * float::sin((v - 0.1) * 5.2);
    if (0.02..=0.88).contains(&v) {
        let hw = 0.012 * (1.0 - 0.55 * v);
        let d = float::abs(u - stem_x);
        if d < hw * 1.4 {
            best_a = ((hw * 1.4 - d) / (hw * 0.5)).min(1.0);
            best_s = 0.52;
            best_nx = ((u - stem_x) / hw.max(1e-4)).clamp(-1.0, 1.0) * 0.35;
            is_stem = true;
        }
    }

    const LEAVES: [(f32, f32, f32, f32, f32, f32); 15] = [
        (0.49, 0.12, 1.14, 0.24, 0.115, 0.94),
        (0.51, 0.14, -1.10, 0.25, 0.118, 1.04),
        (0.42, 0.24, 1.28, 0.23, 0.110, 0.96),
        (0.58, 0.26, -1.24, 0.23, 0.112, 1.02),
        (0.48, 0.30, 0.88, 0.25, 0.120, 1.05),
        (0.52, 0.34, -0.84, 0.25, 0.118, 0.95),
        (0.32, 0.42, 1.18, 0.22, 0.105, 1.03),
        (0.68, 0.44, -1.14, 0.22, 0.106, 0.93),
        (0.46, 0.48, 0.72, 0.24, 0.115, 1.06),
        (0.54, 0.52, -0.70, 0.24, 0.114, 0.97),
        (0.35, 0.60, 0.92, 0.21, 0.102, 0.95),
        (0.65, 0.62, -0.88, 0.21, 0.100, 1.04),
        (0.47, 0.68, 0.52, 0.21, 0.102, 1.02),
        (0.53, 0.70, -0.48, 0.20, 0.098, 0.96),
        (0.50, 0.74, 0.04, 0.20, 0.096, 1.08),
    ];

    for (li, &(bx, by, ang, len, width, sj)) in LEAVES.iter().enumerate() {
        let dx = u - f64::from(bx);
        let dy = v - f64::from(by);
        let (sa, ca) = float::sin_cos(f64::from(ang));
        let s = (-dx * sa + dy * ca - 0.02) / f64::from(len);
        if !(-0.02..=1.02).contains(&s) {
            continue;
        }
        let sc = s.clamp(0.0, 1.0);
        let prof = (float::sqrt(sc) * (1.0 - sc) * (1.0 + 0.5 * sc) * 2.55).min(1.0);
        let hw = f64::from(width) * 0.5 * prof;
        let t_off = dx * ca + dy * sa - 0.018 * (if li % 2 == 0 { 1.0 } else { -1.0 }) * sc * sc;
        let dist_in = hw - float::abs(t_off);
        if dist_in > -0.010 {
            let a = ((dist_in + 0.010) / 0.018).min(1.0);
            if a > best_a {
                let nt = (t_off / hw.max(1e-4)).clamp(-1.0, 1.0);
                let lnx = nt * 0.36;
                let lny = (0.35 - sc) * 0.24;
                best_nx = lnx * ca - lny * sa;
                best_ny = lnx * sa + lny * ca;
                best_s = f64::from(sj) * (0.92 + 0.14 * sc - 0.08 * nt * nt);
                best_a = a;
                is_stem = false;
            }
        }
    }
    (best_a, best_s, best_nx, best_ny, is_stem)
}

/// Evaluates one feathered conifer needle-bough sample at `u, v ∈ [0, 1]`.
#[inline(never)]
fn eval_conifer_bough(u: f64, v: f64) -> (f64, f64, f64, f64, bool) {
    let mut best_a = 0.0_f64;
    let mut best_s = 1.0_f64;
    let mut best_nx = 0.0_f64;
    let mut best_ny = 0.0_f64;
    let mut is_stem = false;

    const SHOOTS: [(f32, f32, f32, f32, f32, u8); 5] = [
        (0.50, 0.04, 0.50, 0.90, 0.145, 20),
        (0.50, 0.22, 0.17, 0.46, 0.125, 12),
        (0.50, 0.26, 0.83, 0.50, 0.125, 12),
        (0.50, 0.50, 0.22, 0.75, 0.115, 10),
        (0.50, 0.54, 0.78, 0.78, 0.115, 10),
    ];

    for (si, &(x0, y0, x1, y1, nlen, ncount)) in SHOOTS.iter().enumerate() {
        let (x0, y0, x1, y1, nlen, ncount) = (
            f64::from(x0),
            f64::from(y0),
            f64::from(x1),
            f64::from(y1),
            f64::from(nlen),
            usize::from(ncount),
        );
        let sx = x1 - x0;
        let sy = y1 - y0;
        let slen = float::sqrt(sx * sx + sy * sy).max(1e-5);
        let dx = sx / slen;
        let dy = sy / slen;
        let px = -dy;
        let py = dx;
        let rx = u - x0;
        let ry = v - y0;
        let proj = rx * dx + ry * dy;
        let side = rx * px + ry * py;

        if proj >= -0.01 && proj <= slen + 0.01 {
            let t = (proj / slen).clamp(0.0, 1.0);
            let sr = 0.012 * (1.0 - 0.5 * t);
            if float::abs(side) < sr * 1.4 {
                let a = ((sr * 1.4 - float::abs(side)) / (sr * 0.5)).clamp(0.0, 1.0);
                if a > best_a {
                    best_a = a;
                    best_s = 0.50;
                    best_nx = (side / sr.max(1e-4)).clamp(-1.0, 1.0) * 0.35;
                    is_stem = true;
                }
            }
        }

        for ni in 0..ncount {
            let frac = (ni as f64 + 0.5) / ncount as f64;
            let bx = x0 + sx * frac;
            let by = y0 + sy * frac;
            let len = nlen * (1.0 - 0.38 * frac);
            for sgn in [-1.0_f64, 1.0_f64] {
                let splay = sgn * (0.64 + 0.24 * (((ni * 3 + si) % 3) as f64 * 0.5));
                let (ss, cs) = float::sin_cos(splay);
                let ndx = dx * cs - dy * ss;
                let ndy = dx * ss + dy * cs;
                let dux = u - bx;
                let duy = v - by;
                let na = dux * ndx + duy * ndy;
                if na < -0.005 || na > len + 0.005 {
                    continue;
                }
                let nt = -dux * ndy + duy * ndx;
                let nf = (na / len).clamp(0.0, 1.0);
                let hw = 0.015 * (1.0 - 0.52 * nf);
                let dist_in = hw - float::abs(nt);
                if dist_in > -0.007 {
                    let a = ((dist_in + 0.007) / 0.012).clamp(0.0, 1.0);
                    if a > best_a {
                        best_a = a;
                        best_s = 0.86 + 0.22 * nf;
                        best_nx = (nt / hw.max(1e-4)).clamp(-1.0, 1.0) * 0.35;
                        best_ny = (0.5 - nf) * 0.22;
                        is_stem = false;
                    }
                }
            }
        }
    }
    (best_a, best_s, best_nx, best_ny, is_stem)
}

/// Dilates opaque RGB into transparent pixels so bilinear filtering never bleeds dark fringes.
#[inline(never)]
fn dilate_rgba_rgb(pixels: &mut [u8], size: usize, passes: usize) {
    let mut filled: Vec<u8> = (0..size * size)
        .map(|i| u8::from(pixels[i * 4 + 3] >= 64))
        .collect();
    let mut next_px = pixels.to_vec();
    let mut next_fill = filled.clone();
    for _ in 0..passes {
        let mut any = false;
        for y in 0..size {
            for x in 0..size {
                let idx = y * size + x;
                if filled[idx] != 0 {
                    continue;
                }
                let mut sum = [0u32; 3];
                let mut c = 0u32;
                for (dx, dy) in [(-1isize, 0), (1, 0), (0, -1), (0, 1)] {
                    let nx = x as isize + dx;
                    let ny = y as isize + dy;
                    if nx >= 0 && nx < size as isize && ny >= 0 && ny < size as isize {
                        let ni = (ny as usize) * size + (nx as usize);
                        if filled[ni] != 0 {
                            let o = ni * 4;
                            for k in 0..3 {
                                sum[k] += u32::from(pixels[o + k]);
                            }
                            c += 1;
                        }
                    }
                }
                if c > 0 {
                    let o = idx * 4;
                    for k in 0..3 {
                        next_px[o + k] = sum[k].checked_div(c).unwrap_or(0) as u8;
                    }
                    next_fill[idx] = 1;
                    any = true;
                }
            }
        }
        pixels.copy_from_slice(&next_px);
        filled.copy_from_slice(&next_fill);
        if !any {
            break;
        }
    }
}

/// Neutral 16×16 fine detail tile (`dNx=0, dNy=0, dRough=0, dAO=1`) replaced
/// when high-res CC0 `.sbtex` assets finish streaming.
#[inline(never)]
pub(crate) fn build_neutral_detail_texture(seed: u32) -> Texture {
    let n = 16usize;
    let mut px = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        let v = y as f64 / n as f64;
        for x in 0..n {
            let u = x as f64 / n as f64;
            let d = (tile_value_noise(u, v, 8, seed) - 0.5) * 18.0;
            let dnx = (128.0 + d).clamp(96.0, 160.0) as u8;
            let dny = (128.0 - d * 0.7).clamp(96.0, 160.0) as u8;
            px.extend_from_slice(&[dnx, dny, 128, 255]);
        }
    }
    Texture {
        width: n as u32,
        height: n as u32,
        pixels: px,
        srgb: false,
    }
}

/// Bakes a packed 3-texture botanical leaf-card set (`albedo+alpha`,
/// `packed_surface NxyRAO`, `detail`) for broadleaf sprigs (`conifer == false`)
/// or Scots pine needle boughs (`conifer == true`).
#[inline(never)]
pub(crate) fn build_foliage_packed_textures(
    size: u32,
    conifer: bool,
) -> (Texture, Texture, Texture) {
    let n = size.max(32) as usize;
    let mut albedo = Vec::with_capacity(n * n * 4);
    let mut surface = Vec::with_capacity(n * n * 4);
    let seed = if conifer { 0xC041_FE20 } else { 0xB20A_D1EF };

    for y in 0..n {
        let v = (y as f64 + 0.5) / n as f64;
        for x in 0..n {
            let u = (x as f64 + 0.5) / n as f64;
            let (alpha, shade, vnx, vny, is_stem) = if conifer {
                eval_conifer_bough(u, v)
            } else {
                eval_broadleaf_sprig(u, v)
            };
            let grain = (tile_value_noise(u, v, 14, seed) - 0.5) * 0.12;
            let a_u8 = (alpha * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            if is_stem {
                let s = shade * (1.0 + grain);
                albedo.extend_from_slice(&[
                    linear_to_srgb_u8(0.32 * s),
                    linear_to_srgb_u8(0.22 * s),
                    linear_to_srgb_u8(0.13 * s),
                    a_u8,
                ]);
            } else {
                let lum = (0.86 * shade + grain).clamp(0.38, 1.0);
                let c = linear_to_srgb_u8(lum);
                albedo.extend_from_slice(&[c, c, c, a_u8]);
            }
            let nx = ((vnx * 127.0 + 128.5).clamp(0.0, 255.0)) as u8;
            let ny = ((vny * 127.0 + 128.5).clamp(0.0, 255.0)) as u8;
            let rough = if is_stem {
                232u8
            } else {
                ((0.78 - grain * 0.4) * 255.0).clamp(180.0, 232.0) as u8
            };
            let ao = if is_stem { 196u8 } else { 238u8 };
            surface.extend_from_slice(&[nx, ny, rough, ao]);
        }
    }
    dilate_rgba_rgb(&mut albedo, n, 6);

    (
        Texture {
            width: n as u32,
            height: n as u32,
            pixels: albedo,
            srgb: true,
        },
        Texture {
            width: n as u32,
            height: n as u32,
            pixels: surface,
            srgb: false,
        },
        build_neutral_detail_texture(seed ^ 0x55AA),
    )
}
