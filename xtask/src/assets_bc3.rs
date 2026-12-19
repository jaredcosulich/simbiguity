//! BC3 / DXT5 GPU block compression encoder (16 bytes per 4×4 RGBA block:
//! 8-byte BC4 alpha ramp + 8-byte BC1 RGB565 least-squares refined block).

use simbiguity_texture::Image;

use crate::assets_compress::read_block_4x4;

fn rgb888_to_565(r: u8, g: u8, b: u8) -> u16 {
    let r5 = ((u16::from(r) * 31 + 127) / 255).min(31);
    let g6 = ((u16::from(g) * 63 + 127) / 255).min(63);
    let b5 = ((u16::from(b) * 31 + 127) / 255).min(31);
    (r5 << 11) | (g6 << 5) | b5
}

fn rgb565_to_888(c: u16) -> [i32; 3] {
    let r5 = ((c >> 11) & 31) as i32;
    let g6 = ((c >> 5) & 63) as i32;
    let b5 = (c & 31) as i32;
    [
        (r5 << 3) | (r5 >> 2),
        (g6 << 2) | (g6 >> 4),
        (b5 << 3) | (b5 >> 2),
    ]
}

fn bc1_palette(c0: u16, c1: u16) -> [[i32; 3]; 4] {
    let p0 = rgb565_to_888(c0);
    let p1 = rgb565_to_888(c1);
    [
        p0,
        p1,
        [
            (2 * p0[0] + p1[0] + 1) / 3,
            (2 * p0[1] + p1[1] + 1) / 3,
            (2 * p0[2] + p1[2] + 1) / 3,
        ],
        [
            (p0[0] + 2 * p1[0] + 1) / 3,
            (p0[1] + 2 * p1[1] + 1) / 3,
            (p0[2] + 2 * p1[2] + 1) / 3,
        ],
    ]
}

fn encode_bc4_alpha_block(alphas: &[u8; 16]) -> [u8; 8] {
    let mut min_a = 255u8;
    let mut max_a = 0u8;
    for &a in alphas {
        min_a = min_a.min(a);
        max_a = max_a.max(a);
    }
    let mut out = [0u8; 8];
    if min_a == max_a {
        out[0] = max_a;
        out[1] = min_a;
        return out;
    }
    // 8-value ramp: a0 > a1.
    let a0 = max_a;
    let a1 = min_a;
    out[0] = a0;
    out[1] = a1;
    let mut palette = [0i32; 8];
    palette[0] = i32::from(a0);
    palette[1] = i32::from(a1);
    for k in 1..=6 {
        palette[k + 1] = ((7 - k as i32) * i32::from(a0) + (k as i32) * i32::from(a1) + 3) / 7;
    }
    let mut bits = 0u64;
    for (i, &a) in alphas.iter().enumerate() {
        let ai = i32::from(a);
        let mut best_idx = 0u64;
        let mut best_err = i32::MAX;
        for (idx, &p) in palette.iter().enumerate() {
            let err = (ai - p).abs();
            if err < best_err {
                best_err = err;
                best_idx = idx as u64;
            }
        }
        bits |= best_idx << (i * 3);
    }
    let b = bits.to_le_bytes();
    out[2..8].copy_from_slice(&b[0..6]);
    out
}

fn bc1_initial_endpoints(block: &[[u8; 4]; 16]) -> (u16, u16) {
    let mut min_c = [255u8; 3];
    let mut max_c = [0u8; 3];
    let mut mean = [0.0f64; 3];
    for p in block {
        for c in 0..3 {
            min_c[c] = min_c[c].min(p[c]);
            max_c[c] = max_c[c].max(p[c]);
            mean[c] += f64::from(p[c]) / 16.0;
        }
    }
    let inset = [
        (max_c[0] - min_c[0]) >> 4,
        (max_c[1] - min_c[1]) >> 4,
        (max_c[2] - min_c[2]) >> 4,
    ];
    let mut e0 = [
        max_c[0].saturating_sub(inset[0]),
        max_c[1].saturating_sub(inset[1]),
        max_c[2].saturating_sub(inset[2]),
    ];
    let mut e1 = [
        min_c[0].saturating_add(inset[0]),
        min_c[1].saturating_add(inset[1]),
        min_c[2].saturating_add(inset[2]),
    ];
    let mut cov_rg = 0.0;
    let mut cov_rb = 0.0;
    let mut cov_gb = 0.0;
    for p in block {
        let dr = f64::from(p[0]) - mean[0];
        let dg = f64::from(p[1]) - mean[1];
        let db = f64::from(p[2]) - mean[2];
        cov_rg += dr * dg;
        cov_rb += dr * db;
        cov_gb += dg * db;
    }
    if cov_rg < 0.0 && cov_gb < 0.0 {
        std::mem::swap(&mut e0[1], &mut e1[1]);
    } else if cov_rb < 0.0 && cov_gb < 0.0 {
        std::mem::swap(&mut e0[2], &mut e1[2]);
    } else if cov_rg < 0.0 && cov_rb < 0.0 {
        std::mem::swap(&mut e0[0], &mut e1[0]);
    }
    let mut c0 = rgb888_to_565(e0[0], e0[1], e0[2]);
    let mut c1 = rgb888_to_565(e1[0], e1[1], e1[2]);
    if c0 < c1 {
        std::mem::swap(&mut c0, &mut c1);
    }
    (c0, c1)
}

fn refine_bc1_endpoints(block: &[[u8; 4]; 16], mut c0: u16, mut c1: u16) -> (u16, u16) {
    const WEIGHTS: [(f64, f64); 4] = [
        (1.0, 0.0),
        (0.0, 1.0),
        (2.0 / 3.0, 1.0 / 3.0),
        (1.0 / 3.0, 2.0 / 3.0),
    ];
    for _ in 0..2 {
        let pal = bc1_palette(c0, c1);
        let (mut w_a, mut w_b, mut w_ab) = (0.0f64, 0.0f64, 0.0f64);
        let (mut sum_a, mut sum_b) = ([0.0f64; 3], [0.0f64; 3]);
        for px in block {
            let mut best = 0usize;
            let mut best_d = i32::MAX;
            for (idx, q) in pal.iter().enumerate() {
                let dr = i32::from(px[0]) - q[0];
                let dg = i32::from(px[1]) - q[1];
                let db = i32::from(px[2]) - q[2];
                let d = dr * dr + dg * dg + db * db;
                if d < best_d {
                    best_d = d;
                    best = idx;
                }
            }
            let (wa, wb) = WEIGHTS[best];
            w_a += wa * wa;
            w_b += wb * wb;
            w_ab += wa * wb;
            for c in 0..3 {
                sum_a[c] += wa * f64::from(px[c]);
                sum_b[c] += wb * f64::from(px[c]);
            }
        }
        let det = w_a * w_b - w_ab * w_ab;
        if det > 1e-4 {
            let inv = 1.0 / det;
            let n0 = [
                ((w_b * sum_a[0] - w_ab * sum_b[0]) * inv + 0.5).clamp(0.0, 255.0) as u8,
                ((w_b * sum_a[1] - w_ab * sum_b[1]) * inv + 0.5).clamp(0.0, 255.0) as u8,
                ((w_b * sum_a[2] - w_ab * sum_b[2]) * inv + 0.5).clamp(0.0, 255.0) as u8,
            ];
            let n1 = [
                ((w_a * sum_b[0] - w_ab * sum_a[0]) * inv + 0.5).clamp(0.0, 255.0) as u8,
                ((w_a * sum_b[1] - w_ab * sum_a[1]) * inv + 0.5).clamp(0.0, 255.0) as u8,
                ((w_a * sum_b[2] - w_ab * sum_a[2]) * inv + 0.5).clamp(0.0, 255.0) as u8,
            ];
            let mut nc0 = rgb888_to_565(n0[0], n0[1], n0[2]);
            let mut nc1 = rgb888_to_565(n1[0], n1[1], n1[2]);
            if nc0 < nc1 {
                std::mem::swap(&mut nc0, &mut nc1);
            }
            if nc0 != nc1 {
                c0 = nc0;
                c1 = nc1;
            }
        }
    }
    (c0, c1)
}

fn encode_bc1_color_block(block: &[[u8; 4]; 16]) -> [u8; 8] {
    let (c0_init, c1_init) = bc1_initial_endpoints(block);
    if c0_init == c1_init {
        let mut out = [0u8; 8];
        out[0..2].copy_from_slice(&c0_init.to_le_bytes());
        out[2..4].copy_from_slice(&c1_init.to_le_bytes());
        return out;
    }
    let (c0, c1) = refine_bc1_endpoints(block, c0_init, c1_init);
    let pal = bc1_palette(c0, c1);
    let mut idx_bits = 0u32;
    for (i, px) in block.iter().enumerate() {
        let mut best = 0u32;
        let mut best_d = i32::MAX;
        for (idx, q) in pal.iter().enumerate() {
            let dr = i32::from(px[0]) - q[0];
            let dg = i32::from(px[1]) - q[1];
            let db = i32::from(px[2]) - q[2];
            let d = dr * dr + dg * dg + db * db;
            if d < best_d {
                best_d = d;
                best = idx as u32;
            }
        }
        idx_bits |= best << (i * 2);
    }
    let mut out = [0u8; 8];
    out[0..2].copy_from_slice(&c0.to_le_bytes());
    out[2..4].copy_from_slice(&c1.to_le_bytes());
    out[4..8].copy_from_slice(&idx_bits.to_le_bytes());
    out
}

/// Compresses an RGBA8 image into BC3 / DXT5 blocks (16 bytes per 4×4 block).
pub(crate) fn encode_bc3(img: &Image) -> Vec<u8> {
    let bw = img.width.div_ceil(4);
    let bh = img.height.div_ceil(4);
    let mut out = Vec::with_capacity((bw * bh * 16) as usize);
    for by in 0..bh {
        for bx in 0..bw {
            let block = read_block_4x4(img, bx, by);
            let mut alphas = [0u8; 16];
            for (i, px) in block.iter().enumerate() {
                alphas[i] = px[3];
            }
            out.extend_from_slice(&encode_bc4_alpha_block(&alphas));
            out.extend_from_slice(&encode_bc1_color_block(&block));
        }
    }
    out
}
