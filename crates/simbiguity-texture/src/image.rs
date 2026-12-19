//! A plain RGBA8 image: four bytes per texel, rows bottom to top.
//!
//! Row `0` is `v = 0`, the bottom of the texture in OpenGL's convention, so
//! the bytes upload straight to WebGL without flipping.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float;

/// An RGBA image, 8 bits per channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// Texels across.
    pub width: u32,
    /// Texels down.
    pub height: u32,
    /// `width × height × 4` bytes, row by row from `v = 0`.
    pub pixels: Vec<u8>,
}

impl Image {
    /// A transparent black image.
    pub fn new(width: u32, height: u32) -> Image {
        Image {
            width,
            height,
            pixels: vec![0; width as usize * height as usize * 4],
        }
    }

    /// Byte offset of texel `(x, y)`.
    fn at(&self, x: u32, y: u32) -> usize {
        (y as usize * self.width as usize + x as usize) * 4
    }

    /// Texel `(x, y)`.
    pub fn get(&self, x: u32, y: u32) -> [u8; 4] {
        let i = self.at(x, y);
        [
            self.pixels[i],
            self.pixels[i + 1],
            self.pixels[i + 2],
            self.pixels[i + 3],
        ]
    }

    /// Sets texel `(x, y)`.
    pub fn set(&mut self, x: u32, y: u32, rgba: [u8; 4]) {
        let i = self.at(x, y);
        self.pixels[i..i + 4].copy_from_slice(&rgba);
    }

    /// The 64-bit FNV-1a hash of every byte: two images with the same hash
    /// are, for testing purposes, the same picture. FNV-1a is
    /// `h = (h ⊕ byte) · 1099511628211`, starting from `14695981039346656037`.
    pub fn hash(&self) -> u64 {
        fnv1a(&self.pixels)
    }
}

/// 64-bit FNV-1a of `bytes`.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// `next_down(0.5)` (`0.5 − 2⁻⁵⁴`): adding this to any `y ∈ [0.0, 255.0]` and
/// truncating to `i32` is bit-identical to round-to-nearest (halfway away from
/// zero) for every IEEE-754 `f64` in `[0.0, 255.0]`.
pub(crate) const HALF_DOWN: f64 = 0.499_999_999_999_999_94;

/// A `0..=1` value as a byte, rounded to nearest.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub fn unorm8(x: f64) -> u8 {
    let y = x.clamp(0.0, 1.0) * 255.0;
    (y + HALF_DOWN) as i32 as u8
}

/// Linear light → sRGB byte. Screens and image files store colour
/// *gamma-encoded* so the 256 levels are spread evenly to the eye; shading
/// maths needs *linear* light. The GPU decodes sRGB textures back to linear
/// for free when it samples them. The curve (IEC 61966-2-1) is
/// `12.92·c` below `0.0031308`, else `1.055·c^(1/2.4) − 0.055`.
pub fn srgb8(linear: f64) -> u8 {
    let c = linear.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * float::exp(float::ln(c) / 2.4) - 0.055
    };
    unorm8(s)
}

/// sRGB-encoded `0..=1` → linear light: the inverse of the curve in [`srgb8`].
pub fn srgb_to_linear(s: f64) -> f64 {
    if s <= 0.040_45 {
        s / 12.92
    } else {
        float::exp(2.4 * float::ln((s + 0.055) / 1.055))
    }
}

/// [`srgb8`] for a whole image at a time. The curve costs an `exp` and an
/// `ln` per channel; instead this finds, once, the linear value at which
/// each byte starts (byte `b` begins where the encoded value is
/// `(b − ½) / 255`) and indexes them through a 4 096-bucket table. Because
/// consecutive thresholds are at least `1 / (255 · 12.92) > 1 / 4096` apart,
/// each bucket holds at most one threshold, so encoding is one table lookup
/// and one comparison — bit-identical to binary search for every `f64`.
#[derive(Debug, Clone)]
pub struct SrgbEncoder {
    starts: [f64; 256],
    buckets: [u8; 4096],
}

impl Default for SrgbEncoder {
    fn default() -> SrgbEncoder {
        SrgbEncoder::new()
    }
}

impl SrgbEncoder {
    /// Builds the threshold table and 4 096-bucket index.
    pub fn new() -> SrgbEncoder {
        let mut starts = [f64::INFINITY; 256];
        for (i, s) in starts[..255].iter_mut().enumerate() {
            *s = srgb_to_linear((i as f64 + 0.5) / 255.0);
        }
        let mut buckets = [0u8; 4096];
        let mut b = 0usize;
        for (k, slot) in buckets.iter_mut().enumerate() {
            let x = (k as f64) * (1.0 / 4096.0);
            while b < 255 && starts[b] <= x {
                b += 1;
            }
            *slot = b as u8;
        }
        SrgbEncoder { starts, buckets }
    }

    /// Linear light → sRGB byte.
    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    pub fn encode(&self, linear: f64) -> u8 {
        if linear <= 0.0 || linear.is_nan() {
            return 0;
        }
        if linear >= 1.0 {
            return 255;
        }
        let k = ((linear * 4096.0) as usize) & 4095;
        let b = self.buckets[k];
        b + u8::from(self.starts[usize::from(b)] <= linear)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FNV-1a's published test vectors: the empty input hashes to the
    /// offset basis 0xcbf29ce484222325, and "a" to 0xaf63dc4c8601ec8c. If
    /// these match, every pixel hash in the project is the real FNV-1a.
    #[test]
    fn fnv1a_matches_published_vectors() {
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    }

    /// A new image is transparent black; setting a texel changes exactly
    /// that texel, which `get` reads back.
    #[test]
    fn set_then_get_round_trips() {
        let mut img = Image::new(3, 2);
        assert_eq!(img.pixels.len(), 24);
        img.set(2, 1, [1, 2, 3, 4]);
        assert_eq!(img.get(2, 1), [1, 2, 3, 4]);
        assert_eq!(img.get(1, 1), [0, 0, 0, 0]);
        assert_eq!(&img.pixels[20..24], &[1, 2, 3, 4]);
    }

    /// Changing one byte changes the hash, which is why a hash can stand in
    /// for a whole picture in a test.
    #[test]
    fn one_texel_changes_the_hash() {
        let a = Image::new(4, 4);
        let mut b = a.clone();
        b.set(3, 3, [0, 0, 0, 1]);
        assert_ne!(a.hash(), b.hash());
    }

    /// The sRGB curve by hand: black and white stay put, and linear 0.5
    /// encodes as 1.055·0.5^(1/2.4) − 0.055 = 0.7354, i.e. byte 188. Mid-grey
    /// light is stored much brighter than half, because eyes are more
    /// sensitive to dark tones.
    #[test]
    fn srgb_curve_worked_example() {
        assert_eq!(srgb8(0.0), 0);
        assert_eq!(srgb8(1.0), 255);
        assert_eq!(srgb8(0.5), 188);
        assert_eq!(srgb8(-1.0), 0);
        assert_eq!(srgb8(2.0), 255);
        assert!((srgb_to_linear(0.735_357) - 0.5).abs() < 1e-5);
    }

    /// The table-driven encoder must agree with the direct curve for every
    /// input: 20 001 evenly spaced linear values from 0 to 1, no mismatches.
    #[test]
    fn srgb_encoder_matches_the_curve() {
        let enc = SrgbEncoder::new();
        for i in 0..=20_000 {
            let x = f64::from(i) / 20_000.0;
            assert_eq!(enc.encode(x), srgb8(x), "at {x}");
        }
    }

    /// `unorm8` rounds to the nearest of 256 levels and clamps.
    #[test]
    fn unorm8_rounds_and_clamps() {
        assert_eq!(unorm8(0.5), 128);
        assert_eq!(unorm8(0.25), 64);
        assert_eq!(unorm8(-0.1), 0);
        assert_eq!(unorm8(1.5), 255);
    }
}
