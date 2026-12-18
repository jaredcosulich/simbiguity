//! Botanical alpha-cutout masks, RGB edge dilation, and alpha-coverage-preserving
//! mipmap chains for scanned CC0 leaf-card and conifer-bough foliage assets.

use simbiguity_texture::Image;

use crate::assets_compress::resize_image;

/// Botanical silhouette cutout applied to scanned CC0 leaf/foliage surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CutoutKind {
    /// Multi-leaf broadleaf twig sprig (9 serrated ovate leaves on a woody stem).
    Broadleaf,
    /// Feathered conifer pine needle-bough spray (radiating needle fascicles).
    Conifer,
}

/// Evaluates one botanical leaf-card sample at `u, v ∈ [0, 1]`.
/// Returns `(alpha ∈ [0, 1], shade_mul, vein_nx, vein_ny, is_stem)`.
pub(crate) fn eval_cutout_sample(kind: CutoutKind, u: f64, v: f64) -> (f64, f64, f64, f64, bool) {
    match kind {
        CutoutKind::Broadleaf => eval_broadleaf_sprig(u, v),
        CutoutKind::Conifer => eval_conifer_bough(u, v),
    }
}

fn eval_broadleaf_sprig(u: f64, v: f64) -> (f64, f64, f64, f64, bool) {
    // Gentle S-curve woody central twig + two forked side twigs.
    let stem_x = 0.50 + 0.022 * ((v - 0.1) * 5.2).sin();
    let mut best_alpha = 0.0_f64;
    let mut best_shade = 1.0_f64;
    let mut best_nx = 0.0_f64;
    let mut best_ny = 0.0_f64;
    let mut is_stem = false;

    if (0.02..=0.86).contains(&v) {
        let half_w = 0.0085 * (1.0 - 0.55 * v);
        let d = (u - stem_x).abs();
        if d < half_w * 1.4 {
            let a = ((half_w * 1.4 - d) / (half_w * 0.5)).clamp(0.0, 1.0);
            if a > best_alpha {
                best_alpha = a;
                best_shade = 0.52;
                best_nx = ((u - stem_x) / half_w.max(1e-4)).clamp(-1.0, 1.0) * 0.35;
                best_ny = 0.0;
                is_stem = true;
            }
        }
    }

    // 15 delicate botanical ovate leaves arranged in three natural twiglets:
    // (base_x, base_y, angle_rad from +Y, length, width, shade_jitter)
    const LEAVES: [(f64, f64, f64, f64, f64, f64); 15] = [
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

    for (li, &(bx, by, ang, len, width, shade_jit)) in LEAVES.iter().enumerate() {
        let dx = u - bx;
        let dy = v - by;
        let (sa, ca) = ang.sin_cos();
        // Local leaf coordinates: s along midrib [0..1], t across blade.
        let along = -dx * sa + dy * ca;
        let across = dx * ca + dy * sa;
        // Short petiole connecting leaf base to main twig.
        if (-0.02..=0.05).contains(&along) && across.abs() < 0.009 {
            let a = ((0.009 - across.abs()) / 0.004).clamp(0.0, 1.0);
            if a > best_alpha {
                best_alpha = a;
                best_shade = 0.58;
                is_stem = true;
            }
        }
        let s = (along - 0.02) / len;
        if !(-0.02..=1.02).contains(&s) {
            continue;
        }
        let sc = s.clamp(0.0, 1.0);
        // Natural ovate silhouette: broad near s = 0.38, tapered acuminate apex.
        let base_profile = (sc.powf(0.62) * (1.0 - sc).powf(0.82) * 3.15).clamp(0.0, 1.0);
        let teeth = 1.0 + 0.065 * (sc * 22.0 + li as f64).sin() * base_profile;
        let half_w = width * 0.5 * base_profile * teeth;
        // Gentle lateral bend along blade.
        let bend = 0.018 * (if li % 2 == 0 { 1.0 } else { -1.0 }) * sc * sc;
        let t_off = across - bend;
        let dist_in = half_w - t_off.abs();
        if dist_in > -0.008 {
            let a = ((dist_in + 0.008) / 0.014).clamp(0.0, 1.0);
            if a > best_alpha || (a >= 0.9 && best_alpha < 0.99) {
                let norm_t = if half_w > 1e-4 {
                    (t_off / half_w).clamp(-1.0, 1.0)
                } else {
                    0.0
                };
                // Midrib + chevron lateral veins.
                let midrib = (-norm_t.abs() * 14.0).exp();
                let vein_phase = (sc * 11.0 - norm_t.abs() * 2.6) * core::f64::consts::TAU;
                let lateral = (0.5 + 0.5 * vein_phase.cos()).powf(6.0) * (1.0 - norm_t.abs());
                let vein = (midrib * 0.7 + lateral * 0.45).clamp(0.0, 1.0);
                // Convex pillow across leaf width + slight tip droop + vein ridge.
                let lnx = norm_t * 0.36 + (vein_phase.sin() * 0.10 * norm_t.signum());
                let lny = (0.35 - sc) * 0.24 - midrib * 0.08;
                // Rotate normal back into card UV space.
                best_nx = lnx * ca - lny * sa;
                best_ny = lnx * sa + lny * ca;
                best_shade = shade_jit * (0.90 + 0.14 * sc + 0.09 * vein - 0.08 * norm_t * norm_t);
                best_alpha = a;
                is_stem = false;
            }
        }
    }

    (best_alpha, best_shade, best_nx, best_ny, is_stem)
}

fn eval_conifer_bough(u: f64, v: f64) -> (f64, f64, f64, f64, bool) {
    let mut best_alpha = 0.0_f64;
    let mut best_shade = 1.0_f64;
    let mut best_nx = 0.0_f64;
    let mut best_ny = 0.0_f64;
    let mut is_stem = false;

    // Main woody shoot + 4 lateral bough shoots:
    // (x0, y0, x1, y1, needle_len, needle_count)
    const SHOOTS: [(f64, f64, f64, f64, f64, usize); 5] = [
        (0.50, 0.04, 0.50, 0.90, 0.145, 22),
        (0.50, 0.22, 0.17, 0.46, 0.125, 14),
        (0.50, 0.26, 0.83, 0.50, 0.125, 14),
        (0.50, 0.50, 0.22, 0.75, 0.115, 12),
        (0.50, 0.54, 0.78, 0.78, 0.115, 12),
    ];

    for (si, &(x0, y0, x1, y1, nlen, ncount)) in SHOOTS.iter().enumerate() {
        let sx = x1 - x0;
        let sy = y1 - y0;
        let slen = (sx * sx + sy * sy).sqrt().max(1e-5);
        let dir_x = sx / slen;
        let dir_y = sy / slen;
        let perp_x = -dir_y;
        let perp_y = dir_x;

        let rx = u - x0;
        let ry = v - y0;
        let proj = rx * dir_x + ry * dir_y;
        let side = rx * perp_x + ry * perp_y;

        // Woody twig core.
        if proj >= -0.01 && proj <= slen + 0.01 {
            let t = (proj / slen).clamp(0.0, 1.0);
            let stem_r = 0.011 * (1.0 - 0.5 * t);
            if side.abs() < stem_r * 1.4 {
                let a = ((stem_r * 1.4 - side.abs()) / (stem_r * 0.5)).clamp(0.0, 1.0);
                if a > best_alpha {
                    best_alpha = a;
                    best_shade = 0.50;
                    best_nx = (side / stem_r.max(1e-4)).clamp(-1.0, 1.0) * 0.35;
                    best_ny = 0.0;
                    is_stem = true;
                }
            }
        }

        // Radiating pine needles fanned left & right along shoot.
        for ni in 0..ncount {
            let frac = (ni as f64 + 0.5) / ncount as f64;
            let px = x0 + sx * frac;
            let py = y0 + sy * frac;
            let taper = 1.0 - 0.38 * frac;
            let len = nlen * taper * (0.88 + 0.24 * (((ni * 7 + si * 13) % 5) as f64 / 4.0));
            for side_sign in [-1.0_f64, 1.0_f64] {
                let splay = side_sign * (0.62 + 0.28 * (((ni * 3 + si) % 3) as f64 / 2.0));
                let (ss, cs) = splay.sin_cos();
                let ndx = dir_x * cs - dir_y * ss;
                let ndy = dir_x * ss + dir_y * cs;
                let dux = u - px;
                let duy = v - py;
                let na = dux * ndx + duy * ndy;
                if na < -0.005 || na > len + 0.005 {
                    continue;
                }
                let nt = -dux * ndy + duy * ndx;
                let nf = (na / len).clamp(0.0, 1.0);
                let half_w = 0.0125 * (1.0 - 0.55 * nf);
                let dist_in = half_w - nt.abs();
                if dist_in > -0.005 {
                    let a = ((dist_in + 0.005) / 0.009).clamp(0.0, 1.0);
                    if a > best_alpha {
                        best_alpha = a;
                        best_shade =
                            0.86 + 0.22 * nf + 0.06 * side_sign * (((ni % 3) as f64) - 1.0);
                        best_nx = (nt / half_w.max(1e-4)).clamp(-1.0, 1.0) * 0.35;
                        best_ny = (0.5 - nf) * 0.22;
                        is_stem = false;
                    }
                }
            }
        }
    }

    (best_alpha, best_shade, best_nx, best_ny, is_stem)
}

/// Applies botanical leaf-card alpha cutout + leaf vein normal relief + RGB edge
/// dilation to packed `(albedo, surface)` scanned CC0 textures.
pub(crate) fn apply_foliage_cutout(albedo: &mut Image, surface: &mut Image, kind: CutoutKind) {
    let w = albedo.width;
    let h = albedo.height;
    let mut mask = vec![0u8; (w as usize) * (h as usize)];

    // Compute per-channel mean sRGB of the CC0 scan so foliage cards carry rich
    // photographic micro-variation around neutral-bright (~0.84 linear) without
    // darkening or muddying PROSPECT seasonal leaf pigments (green/gold/scarlet).
    let mut sum = [0.0_f64; 3];
    let n_px = f64::from(w * h).max(1.0);
    for y in 0..h {
        for x in 0..w {
            let ap = albedo.get(x, y);
            sum[0] += f64::from(ap[0]);
            sum[1] += f64::from(ap[1]);
            sum[2] += f64::from(ap[2]);
        }
    }
    let mean = [
        (sum[0] / n_px).max(16.0),
        (sum[1] / n_px).max(16.0),
        (sum[2] / n_px).max(16.0),
    ];
    let mean_lum = (0.3 * mean[0] + 0.59 * mean[1] + 0.11 * mean[2]).max(16.0);

    for y in 0..h {
        let v = (f64::from(y) + 0.5) / f64::from(h);
        for x in 0..w {
            let u = (f64::from(x) + 0.5) / f64::from(w);
            let (alpha, shade, vnx, vny, is_stem) = eval_cutout_sample(kind, u, v);
            let a_u8 = (alpha * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            mask[(y * w + x) as usize] = a_u8;

            let ap = albedo.get(x, y);
            let lum = 0.3 * f64::from(ap[0]) + 0.59 * f64::from(ap[1]) + 0.11 * f64::from(ap[2]);
            let lum_ratio = (lum / mean_lum).clamp(0.68, 1.32);
            let (r, g, b) = if is_stem {
                let s = (0.65 + 0.35 * lum_ratio) * shade;
                (
                    (168.0 * s).clamp(32.0, 215.0) as u8,
                    (138.0 * s).clamp(26.0, 185.0) as u8,
                    (104.0 * s).clamp(18.0, 150.0) as u8,
                )
            } else {
                let ch = |c: usize| -> u8 {
                    let c_ratio = (f64::from(ap[c]) / mean[c]).clamp(0.72, 1.28);
                    let detail = 0.60 * lum_ratio + 0.40 * c_ratio;
                    (236.0 * detail * shade).clamp(36.0, 255.0) as u8
                };
                (ch(0), ch(1), ch(2))
            };
            albedo.set(x, y, [r, g, b, a_u8]);

            // Blend leaf-blade pillow + vein normal into scanned surface normal.
            let sp = surface.get(x, y);
            let snx = (f64::from(sp[0]) - 128.0) / 127.0;
            let sny = (f64::from(sp[1]) - 128.0) / 127.0;
            let nx = (snx * 0.65 + vnx).clamp(-0.92, 0.92);
            let ny = (sny * 0.65 + vny).clamp(-0.92, 0.92);
            let rough = if is_stem {
                232u8
            } else {
                // Natural matte-waxy leaf cuticle roughness (~0.72..0.88) prevents
                // grazing SSR/sky mirror glare on leaf cards.
                ((0.72 + (f64::from(sp[2]) / 255.0) * 0.16) * 255.0).clamp(178.0, 232.0) as u8
            };
            surface.set(
                x,
                y,
                [
                    (nx * 127.0 + 128.5).clamp(0.0, 255.0) as u8,
                    (ny * 127.0 + 128.5).clamp(0.0, 255.0) as u8,
                    rough,
                    sp[3],
                ],
            );
        }
    }

    // Dilate opaque RGB into transparent pixels so bilinear filtering and BC3/ETC2/ASTC
    // block endpoints never bleed black fringes around leaf silhouettes.
    dilate_transparent_rgb(albedo, &mask, 10);
}

fn dilate_transparent_rgb(img: &mut Image, alpha_mask: &[u8], passes: usize) {
    let w = img.width as usize;
    let h = img.height as usize;
    let mut filled: Vec<bool> = alpha_mask.iter().map(|&a| a >= 64).collect();
    let mut next_pixels = img.pixels.clone();
    let mut next_filled = filled.clone();

    for _ in 0..passes {
        let mut any = false;
        for y in 0..h {
            for x in 0..w {
                let idx = y * w + x;
                if filled[idx] {
                    continue;
                }
                let mut r = 0u32;
                let mut g = 0u32;
                let mut b = 0u32;
                let mut cnt = 0u32;
                for (dx, dy) in [(-1isize, 0isize), (1, 0), (0, -1), (0, 1)] {
                    let nx = x as isize + dx;
                    let ny = y as isize + dy;
                    if nx >= 0 && nx < w as isize && ny >= 0 && ny < h as isize {
                        let nidx = (ny as usize) * w + (nx as usize);
                        if filled[nidx] {
                            let off = nidx * 4;
                            r += u32::from(img.pixels[off]);
                            g += u32::from(img.pixels[off + 1]);
                            b += u32::from(img.pixels[off + 2]);
                            cnt += 1;
                        }
                    }
                }
                if let Some(r_avg) = r.checked_div(cnt) {
                    let off = idx * 4;
                    next_pixels[off] = r_avg as u8;
                    next_pixels[off + 1] = g.checked_div(cnt).unwrap_or(0) as u8;
                    next_pixels[off + 2] = b.checked_div(cnt).unwrap_or(0) as u8;
                    next_filled[idx] = true;
                    any = true;
                }
            }
        }
        img.pixels.copy_from_slice(&next_pixels);
        filled.copy_from_slice(&next_filled);
        if !any {
            break;
        }
    }
}

/// Builds a power-of-two mip chain for an alpha-tested foliage texture while
/// preserving mip 0's alpha-test coverage (`alpha >= cutoff`) at every mip level
/// (Castano 2010), preventing distant canopies from thinning out.
pub(crate) fn build_cutout_mip_chain(base: &Image, cutoff: f64) -> Vec<Image> {
    let target_cov = alpha_coverage(base, cutoff, 1.0);
    let mut mips = vec![base.clone()];
    while let Some(prev) = mips.last() {
        if prev.width <= 4 && prev.height <= 4 {
            break;
        }
        let nw = (prev.width / 2).max(4);
        let nh = (prev.height / 2).max(4);
        if nw == prev.width && nh == prev.height {
            break;
        }
        let mut next = resize_image(prev, nw, nh, true, false);
        if target_cov > 0.02 && target_cov < 0.98 {
            let mut lo = 0.5_f64;
            let mut hi = 2.6_f64;
            for _ in 0..10 {
                let mid = 0.5 * (lo + hi);
                if alpha_coverage(&next, cutoff, mid) < target_cov {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let scale = 0.5 * (lo + hi);
            for px in next.pixels.chunks_exact_mut(4) {
                px[3] = (f64::from(px[3]) * scale + 0.5).clamp(0.0, 255.0) as u8;
            }
        }
        mips.push(next);
    }
    mips
}

fn alpha_coverage(img: &Image, cutoff: f64, scale: f64) -> f64 {
    let total = (img.width as usize) * (img.height as usize);
    if total == 0 {
        return 0.0;
    }
    let thresh = cutoff * 255.0;
    let passed = img
        .pixels
        .chunks_exact(4)
        .filter(|px| f64::from(px[3]) * scale >= thresh)
        .count();
    passed as f64 / total as f64
}
