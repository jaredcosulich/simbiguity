//! Shared-exponent RGB9E5, binary16 distance pairs, deterministic RLE, and
//! little-endian byte stream primitives for `.sbbake` encoding/decoding.

use alloc::vec::Vec;

use simbiguity_math::{float, Vec3};

use super::format::BakeError;

/// Encodes non-negative linear HDR RGB into IEEE/OpenGL shared-exponent
/// `RGB9E5` (`5`-bit biased exponent in bits `27..32`, `9`-bit mantissas for
/// B in `18..27`, G in `9..18`, R in `0..9`).
pub fn encode_rgb9e5(rgb: [f32; 3]) -> u32 {
    const MAX_VAL: f32 = 65408.0; // (511 / 512) * 2^16
    let r = if rgb[0].is_finite() && rgb[0] > 0.0 {
        rgb[0].min(MAX_VAL)
    } else {
        0.0
    };
    let g = if rgb[1].is_finite() && rgb[1] > 0.0 {
        rgb[1].min(MAX_VAL)
    } else {
        0.0
    };
    let b = if rgb[2].is_finite() && rgb[2] > 0.0 {
        rgb[2].min(MAX_VAL)
    } else {
        0.0
    };
    let max_c = r.max(g).max(b);
    if max_c <= 1.0e-12 {
        return 0;
    }

    let bits = max_c.to_bits();
    let f_exp = ((bits >> 23) & 0xFF) as i32 - 127;
    let mut exp_shared = (f_exp + 16).clamp(0, 31);
    let mut denom = exp2_f64(exp_shared - 15 - 9);
    let max_m = float::floor(f64::from(max_c) / denom + 0.5) as i32;
    if max_m == 512 && exp_shared < 31 {
        exp_shared += 1;
        denom *= 2.0;
    }
    let rm = (float::floor(f64::from(r) / denom + 0.5) as i32).clamp(0, 511) as u32;
    let gm = (float::floor(f64::from(g) / denom + 0.5) as i32).clamp(0, 511) as u32;
    let bm = (float::floor(f64::from(b) / denom + 0.5) as i32).clamp(0, 511) as u32;
    rm | (gm << 9) | (bm << 18) | ((exp_shared as u32) << 27)
}

/// Decodes a shared-exponent `RGB9E5` word back into linear HDR RGB floats.
#[inline(never)]
pub fn decode_rgb9e5(word: u32) -> [f32; 3] {
    if word == 0 {
        return [0.0; 3];
    }
    let rm = (word & 0x1FF) as f64;
    let gm = ((word >> 9) & 0x1FF) as f64;
    let bm = ((word >> 18) & 0x1FF) as f64;
    let exp_shared = ((word >> 27) & 0x1F) as i32;
    let scale = exp2_f64(exp_shared - 15 - 9);
    [
        (rm * scale) as f32,
        (gm * scale) as f32,
        (bm * scale) as f32,
    ]
}

fn exp2_f64(e: i32) -> f64 {
    let biased = (e + 1023).clamp(1, 2046) as u64;
    f64::from_bits(biased << 52)
}

/// Packs two non-negative `f32` values (Chebyshev `(mean, mean²)` distance)
/// into a `u32` as two IEEE-754 binary16 half-floats.
pub(super) fn pack_f16_pair(a: f32, b: f32) -> u32 {
    u32::from(f32_to_f16(a)) | (u32::from(f32_to_f16(b)) << 16)
}

pub(super) fn unpack_f16_pair(w: u32) -> [f32; 2] {
    [
        f16_to_f32((w & 0xFFFF) as u16),
        f16_to_f32(((w >> 16) & 0xFFFF) as u16),
    ]
}

fn f32_to_f16(v: f32) -> u16 {
    if !v.is_finite() || v <= 0.0 {
        return 0;
    }
    let bits = v.to_bits();
    let exp = ((bits >> 23) & 0xFF) as i32 - 127;
    let mant = bits & 0x007F_FFFF;
    if exp > 15 {
        return 0x7BFF;
    }
    if exp < -14 {
        let shift = -14 - exp;
        if shift > 10 {
            return 0;
        }
        let sub = (0x0080_0000 | mant) >> (13 + shift);
        return sub as u16;
    }
    (((exp + 15) as u16) << 10) | ((mant >> 13) as u16)
}

fn f16_to_f32(h: u16) -> f32 {
    let exp = ((h >> 10) & 0x1F) as i32;
    let mant = u32::from(h & 0x03FF);
    if exp == 0 {
        if mant == 0 {
            0.0
        } else {
            (mant as f32) * (1.0 / 16_777_216.0)
        }
    } else if exp == 31 {
        65504.0
    } else {
        let f_exp = ((exp - 15 + 127) as u32) << 23;
        f32::from_bits(f_exp | (mant << 13))
    }
}

/// Deterministic RLE over a `u32` stream.
pub(super) fn write_rle_u32(out: &mut Vec<u8>, words: &[u32]) {
    let mut encoded: Vec<u32> = Vec::new();
    let n = words.len();
    let mut i = 0usize;
    while i < n {
        let w = words[i];
        let mut run = 1usize;
        while i + run < n && words[i + run] == w && run < 0x7FFF_FFFF {
            run += 1;
        }
        if run >= 3 {
            encoded.push(0x8000_0000 | (run as u32));
            encoded.push(w);
            i += run;
        } else {
            let lit_start = i;
            let mut lit_len = 0usize;
            while i < n && lit_len < 0x7FFF_FFFF {
                let cw = words[i];
                let mut r = 1usize;
                while i + r < n && words[i + r] == cw && r < 3 {
                    r += 1;
                }
                if r >= 3 {
                    break;
                }
                i += 1;
                lit_len += 1;
            }
            encoded.push(lit_len as u32);
            encoded.extend_from_slice(&words[lit_start..lit_start + lit_len]);
        }
    }
    push_u32(out, encoded.len() as u32);
    for w in encoded {
        push_u32(out, w);
    }
}

#[inline(never)]
pub(super) fn read_rle_u32(
    r: &mut Reader<'_>,
    expected_words: usize,
) -> Result<Vec<u32>, BakeError> {
    let encoded_len = r.read_u32()? as usize;
    let mut out = Vec::with_capacity(expected_words);
    let mut read_words = 0usize;
    while read_words < encoded_len {
        let header = r.read_u32()?;
        read_words += 1;
        if (header & 0x8000_0000) != 0 {
            let count = (header & 0x7FFF_FFFF) as usize;
            if read_words >= encoded_len || out.len().saturating_add(count) > expected_words {
                return Err(BakeError::Truncated);
            }
            let val = r.read_u32()?;
            read_words += 1;
            out.resize(out.len() + count, val);
        } else {
            let count = header as usize;
            if read_words.saturating_add(count) > encoded_len
                || out.len().saturating_add(count) > expected_words
            {
                return Err(BakeError::Truncated);
            }
            for _ in 0..count {
                out.push(r.read_u32()?);
            }
            read_words += count;
        }
    }
    if out.len() != expected_words {
        return Err(BakeError::Truncated);
    }
    Ok(out)
}

pub(super) fn push_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

pub(super) fn push_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}

pub(super) fn push_f32(out: &mut Vec<u8>, v: f32) {
    out.extend_from_slice(&v.to_bits().to_le_bytes());
}

pub(super) fn push_f64(out: &mut Vec<u8>, v: f64) {
    out.extend_from_slice(&v.to_bits().to_le_bytes());
}

pub(super) fn push_vec3(out: &mut Vec<u8>, v: Vec3) {
    push_f64(out, v.x);
    push_f64(out, v.y);
    push_f64(out, v.z);
}

pub(super) struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Reader<'a> {
        Reader { bytes, pos: 0 }
    }

    #[inline(never)]
    pub(super) fn take(&mut self, n: usize) -> Result<&'a [u8], BakeError> {
        let end = self.pos.checked_add(n).ok_or(BakeError::Truncated)?;
        if end > self.bytes.len() {
            return Err(BakeError::Truncated);
        }
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    pub(super) fn read_u8(&mut self) -> Result<u8, BakeError> {
        Ok(self.take(1)?[0])
    }

    #[inline(never)]
    pub(super) fn read_u32(&mut self) -> Result<u32, BakeError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    #[inline(never)]
    pub(super) fn read_u64(&mut self) -> Result<u64, BakeError> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    pub(super) fn read_f32(&mut self) -> Result<f32, BakeError> {
        Ok(f32::from_bits(self.read_u32()?))
    }

    pub(super) fn read_f64(&mut self) -> Result<f64, BakeError> {
        Ok(f64::from_bits(self.read_u64()?))
    }

    #[inline(never)]
    pub(super) fn read_vec3(&mut self) -> Result<Vec3, BakeError> {
        Ok(Vec3::new(
            self.read_f64()?,
            self.read_f64()?,
            self.read_f64()?,
        ))
    }
}
