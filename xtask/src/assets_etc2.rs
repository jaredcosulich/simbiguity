//! ETC2 RGBA8 + EAC Alpha GPU block encoder (Khronos OpenGL ES 3.0 / WebGL2
//! ETC2 specification, 16 bytes per 4×4 RGBA block).

use simbiguity_texture::Image;

use crate::assets_compress::read_block_4x4;

const EAC_TABLES: [[i32; 8]; 16] = [
    [-3, -6, -9, -15, 2, 5, 8, 14],
    [-3, -7, -10, -13, 2, 6, 9, 12],
    [-2, -5, -8, -13, 1, 4, 7, 12],
    [-2, -4, -6, -13, 1, 3, 5, 12],
    [-3, -6, -8, -12, 2, 5, 7, 11],
    [-3, -7, -9, -11, 2, 6, 8, 10],
    [-4, -7, -8, -11, 3, 6, 7, 10],
    [-3, -5, -8, -11, 2, 4, 7, 10],
    [-2, -6, -8, -10, 1, 5, 7, 9],
    [-2, -5, -8, -10, 1, 4, 7, 9],
    [-2, -4, -8, -10, 1, 3, 7, 9],
    [-2, -5, -7, -10, 1, 4, 6, 9],
    [-3, -4, -7, -10, 2, 3, 6, 9],
    [-1, -2, -3, -10, 0, 1, 2, 9],
    [-4, -6, -8, -9, 3, 5, 7, 8],
    [-3, -5, -7, -9, 2, 4, 6, 8],
];

const ETC_MODIFIERS: [[i32; 4]; 8] = [
    [2, 8, -2, -8],
    [5, 17, -5, -17],
    [9, 29, -9, -29],
    [13, 42, -13, -42],
    [18, 60, -18, -60],
    [24, 80, -24, -80],
    [33, 106, -33, -106],
    [47, 183, -47, -183],
];

fn encode_eac_alpha_block(block: &[[u8; 4]; 16]) -> [u8; 8] {
    // Column-major order `i = x * 4 + y`.
    let mut vals = [0i32; 16];
    let mut min_v = 255i32;
    let mut max_v = 0i32;
    let mut sum_v = 0i32;
    for x in 0..4 {
        for y in 0..4 {
            let v = i32::from(block[y * 4 + x][3]);
            vals[x * 4 + y] = v;
            min_v = min_v.min(v);
            max_v = max_v.max(v);
            sum_v += v;
        }
    }
    if min_v == max_v {
        // Table 13 has modifier 0 at index 4; mult=1 gives exact constant base.
        let mut idx_bits = 0u64;
        for i in 0..16 {
            idx_bits |= 4u64 << (45 - i * 3);
        }
        let mut out = [0u8; 8];
        out[0] = min_v as u8;
        out[1] = (1u8 << 4) | 13u8;
        let b = idx_bits.to_be_bytes();
        out[2..8].copy_from_slice(&b[2..8]);
        return out;
    }

    let base = ((sum_v + 8) / 16).clamp(0, 255);
    let span = (max_v - min_v).max(1);
    let mut best_err = i64::MAX;
    let mut best_mult = 1u8;
    let mut best_tbl = 0u8;
    let mut best_bits = 0u64;

    let approx_mult = ((span + 15) / 16).clamp(1, 15);
    let mult_lo = (approx_mult - 2).max(1);
    let mult_hi = (approx_mult + 2).min(15);

    for (tbl_idx, tbl) in EAC_TABLES.iter().enumerate() {
        for mult in mult_lo..=mult_hi {
            let mut err = 0i64;
            let mut bits = 0u64;
            for (i, &v) in vals.iter().enumerate() {
                let mut bi = 0u64;
                let mut be = i32::MAX;
                for (k, &m) in tbl.iter().enumerate() {
                    let cand = (base + m * mult).clamp(0, 255);
                    let d = (v - cand).abs();
                    if d < be {
                        be = d;
                        bi = k as u64;
                    }
                }
                err += i64::from(be) * i64::from(be);
                bits |= bi << (45 - i * 3);
            }
            if err < best_err {
                best_err = err;
                best_mult = mult as u8;
                best_tbl = tbl_idx as u8;
                best_bits = bits;
            }
        }
    }

    let mut out = [0u8; 8];
    out[0] = base as u8;
    out[1] = (best_mult << 4) | best_tbl;
    let b = best_bits.to_be_bytes();
    out[2..8].copy_from_slice(&b[2..8]);
    out
}

fn subblock_avg(block: &[[u8; 4]; 16], pixels: &[(usize, usize); 8]) -> [i32; 3] {
    let mut s = [0i32; 3];
    for &(x, y) in pixels {
        let p = block[y * 4 + x];
        s[0] += i32::from(p[0]);
        s[1] += i32::from(p[1]);
        s[2] += i32::from(p[2]);
    }
    [(s[0] + 4) / 8, (s[1] + 4) / 8, (s[2] + 4) / 8]
}

fn fit_etc_subblock(
    block: &[[u8; 4]; 16],
    pixels: &[(usize, usize); 8],
    base: [i32; 3],
) -> (u8, i64, [u8; 8]) {
    let mut best_cw = 0u8;
    let mut best_err = i64::MAX;
    let mut best_idx = [0u8; 8];
    for (cw, mods) in ETC_MODIFIERS.iter().enumerate() {
        let mut err = 0i64;
        let mut idxs = [0u8; 8];
        for (pi, &(x, y)) in pixels.iter().enumerate() {
            let p = block[y * 4 + x];
            let mut bi = 0u8;
            let mut be = i32::MAX;
            for (k, &m) in mods.iter().enumerate() {
                let dr = i32::from(p[0]) - (base[0] + m).clamp(0, 255);
                let dg = i32::from(p[1]) - (base[1] + m).clamp(0, 255);
                let db = i32::from(p[2]) - (base[2] + m).clamp(0, 255);
                let d = dr * dr + dg * dg + db * db;
                if d < be {
                    be = d;
                    bi = k as u8;
                }
            }
            err += i64::from(be);
            idxs[pi] = bi;
        }
        if err < best_err {
            best_err = err;
            best_cw = cw as u8;
            best_idx = idxs;
        }
    }
    (best_cw, best_err, best_idx)
}

fn pack_etc_indices(
    sub0: &[(usize, usize); 8],
    idx0: &[u8; 8],
    sub1: &[(usize, usize); 8],
    idx1: &[u8; 8],
) -> (u16, u16) {
    let mut msb = 0u16;
    let mut lsb = 0u16;
    for (pixels, idxs) in [(sub0, idx0), (sub1, idx1)] {
        for (&(x, y), &k) in pixels.iter().zip(idxs.iter()) {
            let bit = x * 4 + y;
            if (k & 2) != 0 {
                msb |= 1u16 << bit;
            }
            if (k & 1) != 0 {
                lsb |= 1u16 << bit;
            }
        }
    }
    (msb, lsb)
}

fn encode_etc2_rgb_block(block: &[[u8; 4]; 16]) -> [u8; 8] {
    const VERT_0: [(usize, usize); 8] = [
        (0, 0),
        (0, 1),
        (0, 2),
        (0, 3),
        (1, 0),
        (1, 1),
        (1, 2),
        (1, 3),
    ];
    const VERT_1: [(usize, usize); 8] = [
        (2, 0),
        (2, 1),
        (2, 2),
        (2, 3),
        (3, 0),
        (3, 1),
        (3, 2),
        (3, 3),
    ];
    const HORIZ_0: [(usize, usize); 8] = [
        (0, 0),
        (1, 0),
        (2, 0),
        (3, 0),
        (0, 1),
        (1, 1),
        (2, 1),
        (3, 1),
    ];
    const HORIZ_1: [(usize, usize); 8] = [
        (0, 2),
        (1, 2),
        (2, 2),
        (3, 2),
        (0, 3),
        (1, 3),
        (2, 3),
        (3, 3),
    ];

    let mut best_err = i64::MAX;
    let mut best_block = [0u8; 8];

    for (flip, sub0, sub1) in [(0u8, &VERT_0, &VERT_1), (1u8, &HORIZ_0, &HORIZ_1)] {
        let a0 = subblock_avg(block, sub0);
        let a1 = subblock_avg(block, sub1);

        // 1. Differential mode (RGB555 + signed 3-bit delta, guarded against ETC2 T/H/Planar overflow).
        let q0 = [
            ((a0[0] * 31 + 127) / 255).clamp(0, 31),
            ((a0[1] * 31 + 127) / 255).clamp(0, 31),
            ((a0[2] * 31 + 127) / 255).clamp(0, 31),
        ];
        let q1_raw = [
            ((a1[0] * 31 + 127) / 255).clamp(0, 31),
            ((a1[1] * 31 + 127) / 255).clamp(0, 31),
            ((a1[2] * 31 + 127) / 255).clamp(0, 31),
        ];
        let d = [
            (q1_raw[0] - q0[0]).clamp(-4, 3),
            (q1_raw[1] - q0[1]).clamp(-4, 3),
            (q1_raw[2] - q0[2]).clamp(-4, 3),
        ];
        let q1 = [q0[0] + d[0], q0[1] + d[1], q0[2] + d[2]];
        if q1.iter().all(|&v| (0..=31).contains(&v)) {
            let b0 = [
                (q0[0] << 3) | (q0[0] >> 2),
                (q0[1] << 3) | (q0[1] >> 2),
                (q0[2] << 3) | (q0[2] >> 2),
            ];
            let b1 = [
                (q1[0] << 3) | (q1[0] >> 2),
                (q1[1] << 3) | (q1[1] >> 2),
                (q1[2] << 3) | (q1[2] >> 2),
            ];
            let (cw0, e0, i0) = fit_etc_subblock(block, sub0, b0);
            let (cw1, e1, i1) = fit_etc_subblock(block, sub1, b1);
            if e0 + e1 < best_err {
                best_err = e0 + e1;
                let (msb, lsb) = pack_etc_indices(sub0, &i0, sub1, &i1);
                best_block = [
                    ((q0[0] as u8) << 3) | ((d[0] as u8) & 7),
                    ((q0[1] as u8) << 3) | ((d[1] as u8) & 7),
                    ((q0[2] as u8) << 3) | ((d[2] as u8) & 7),
                    (cw0 << 5) | (cw1 << 2) | 2 | flip,
                    (msb >> 8) as u8,
                    (msb & 0xff) as u8,
                    (lsb >> 8) as u8,
                    (lsb & 0xff) as u8,
                ];
            }
        }

        // 2. Individual mode (4-bit RGB444 per subblock, always valid).
        let r0 = ((a0[0] * 15 + 127) / 255).clamp(0, 15);
        let g0 = ((a0[1] * 15 + 127) / 255).clamp(0, 15);
        let b0q = ((a0[2] * 15 + 127) / 255).clamp(0, 15);
        let r1 = ((a1[0] * 15 + 127) / 255).clamp(0, 15);
        let g1 = ((a1[1] * 15 + 127) / 255).clamp(0, 15);
        let b1q = ((a1[2] * 15 + 127) / 255).clamp(0, 15);
        let b0 = [r0 * 17, g0 * 17, b0q * 17];
        let b1 = [r1 * 17, g1 * 17, b1q * 17];
        let (cw0, e0, i0) = fit_etc_subblock(block, sub0, b0);
        let (cw1, e1, i1) = fit_etc_subblock(block, sub1, b1);
        if e0 + e1 < best_err {
            best_err = e0 + e1;
            let (msb, lsb) = pack_etc_indices(sub0, &i0, sub1, &i1);
            best_block = [
                ((r0 as u8) << 4) | (r1 as u8),
                ((g0 as u8) << 4) | (g1 as u8),
                ((b0q as u8) << 4) | (b1q as u8),
                (cw0 << 5) | (cw1 << 2) | flip,
                (msb >> 8) as u8,
                (msb & 0xff) as u8,
                (lsb >> 8) as u8,
                (lsb & 0xff) as u8,
            ];
        }
    }

    best_block
}

/// Compresses an RGBA8 image into ETC2 RGBA8 + EAC alpha blocks (16 bytes per 4×4 block).
pub(crate) fn encode_etc2_rgba8(img: &Image) -> Vec<u8> {
    let bw = img.width.div_ceil(4);
    let bh = img.height.div_ceil(4);
    let mut out = Vec::with_capacity((bw * bh * 16) as usize);
    for by in 0..bh {
        for bx in 0..bw {
            let block = read_block_4x4(img, bx, by);
            out.extend_from_slice(&encode_eac_alpha_block(&block));
            out.extend_from_slice(&encode_etc2_rgb_block(&block));
        }
    }
    out
}
