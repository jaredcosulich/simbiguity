//! ASTC 4×4 LDR RGBA GPU block encoder (Khronos ASTC 1.0 spec: W=4, H=4,
//! R=4 2-bit weights, 1 partition, CEM 12 direct 8-bit RGBA endpoints).

use simbiguity_texture::Image;

use crate::assets_compress::read_block_4x4;

fn encode_astc_4x4_block(block: &[[u8; 4]; 16]) -> [u8; 16] {
    let mut min_p = [255u8; 4];
    let mut max_p = [0u8; 4];
    let mut mean = [0.0f64; 4];
    for p in block {
        for c in 0..4 {
            min_p[c] = min_p[c].min(p[c]);
            max_p[c] = max_p[c].max(p[c]);
            mean[c] += f64::from(p[c]) / 16.0;
        }
    }
    let mut lead = 0usize;
    let mut max_span = 0u8;
    for c in 0..4 {
        let sp = max_p[c] - min_p[c];
        if sp > max_span {
            max_span = sp;
            lead = c;
        }
    }
    let mut e0 = min_p;
    let mut e1 = max_p;
    for c in 0..4 {
        if c == lead {
            continue;
        }
        let mut cov = 0.0;
        for p in block {
            cov += (f64::from(p[lead]) - mean[lead]) * (f64::from(p[c]) - mean[c]);
        }
        if cov < 0.0 {
            std::mem::swap(&mut e0[c], &mut e1[c]);
        }
    }

    // ASTC unquantized weights for R=4 (2-bit, values 0..=3): {0, 21, 43, 64}.
    const ASTC_W: [i32; 4] = [0, 21, 43, 64];
    let mut weights = [0u8; 16];
    for (i, p) in block.iter().enumerate() {
        let mut best_w = 0u8;
        let mut best_err = i32::MAX;
        for (wi, &w) in ASTC_W.iter().enumerate() {
            let mut err = 0i32;
            for c in 0..4 {
                let interp = (i32::from(e0[c]) * (64 - w) + i32::from(e1[c]) * w + 32) >> 6;
                let d = i32::from(p[c]) - interp;
                err += d * d;
            }
            if err < best_err {
                best_err = err;
                best_w = wi as u8;
            }
        }
        weights[i] = best_w;
    }

    // Assemble 128-bit little-endian ASTC block:
    //   bits 0..10   = block_mode = 0x042 (W=4, H=4, D=0, H=0, R=4 -> 2-bit weights)
    //   bits 11..12  = 0b00 (1 partition)
    //   bits 13..16  = 0b1100 (CEM 12 = LDR RGBA direct)
    //   bits 17..80  = 8 raw 8-bit endpoint integers: r0, r1, g0, g1, b0, b1, a0, a1
    //   bits 127..96 = 32-bit weight stream stored bit-reversed from bit 127 downward
    let mut word: u128 = 0x042u128 | (12u128 << 13);
    let endpoints = [e0[0], e1[0], e0[1], e1[1], e0[2], e1[2], e0[3], e1[3]];
    for (i, &val) in endpoints.iter().enumerate() {
        word |= u128::from(val) << (17 + i * 8);
    }
    for (i, &w) in weights.iter().enumerate() {
        let s0 = i * 2;
        let s1 = i * 2 + 1;
        if (w & 1) != 0 {
            word |= 1u128 << (127 - s0);
        }
        if (w & 2) != 0 {
            word |= 1u128 << (127 - s1);
        }
    }
    word.to_le_bytes()
}

/// Compresses an RGBA8 image into ASTC 4×4 blocks (16 bytes per 4×4 block).
pub(crate) fn encode_astc_4x4(img: &Image) -> Vec<u8> {
    let bw = img.width.div_ceil(4);
    let bh = img.height.div_ceil(4);
    let mut out = Vec::with_capacity((bw * bh * 16) as usize);
    for by in 0..bh {
        for bx in 0..bw {
            let block = read_block_4x4(img, bx, by);
            out.extend_from_slice(&encode_astc_4x4_block(&block));
        }
    }
    out
}
