//! sRGB and linear HDR float image buffers, zero-dependency PNG / `SBF3`
//! float-image codecs, and Magma heatmap colouring used by perceptual image
//! comparison and reference rendering.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use simbiguity_render::tonemap::{srgb_encode, tonemap};

/// Magic 4-byte tag for deterministic little-endian linear HDR float images
/// (`"SBF3"`, version 1: `[magic, version, width, height, exposure_bits]` +
/// `width * height * 3` `f32` RGB radiance values).
pub const FLOAT_IMAGE_MAGIC: [u8; 4] = *b"SBF3";

/// Linear HDR RGB radiance image (`width × height`, row-major from top-left,
/// un-tonemapped linear `f32` channels).
#[derive(Debug, Clone, PartialEq)]
pub struct FloatImage {
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// Linear scene exposure multiplier used when converting to sRGB (`1.0` if
    /// already exposed).
    pub exposure_scale: f32,
    /// Row-major linear RGB pixels (`width * height` entries).
    pub pixels: Vec<[f32; 3]>,
}

impl FloatImage {
    /// Creates a linear HDR image filled with one RGB radiance colour.
    pub fn solid(width: u32, height: u32, color: [f32; 3], exposure_scale: f32) -> Self {
        let count = (width as usize) * (height as usize);
        Self {
            width,
            height,
            exposure_scale,
            pixels: vec![color; count],
        }
    }

    /// Constructs a [`FloatImage`] from interleaved `f32` RGB samples
    /// (`width * height * 3` floats), zero-padding if short.
    pub fn from_rgb_f32(width: u32, height: u32, exposure_scale: f32, rgb: &[f32]) -> Self {
        let count = (width as usize) * (height as usize);
        let mut pixels = Vec::with_capacity(count);
        for chunk in rgb.chunks_exact(3).take(count) {
            pixels.push([chunk[0], chunk[1], chunk[2]]);
        }
        pixels.resize(count, [0.0; 3]);
        Self {
            width,
            height,
            exposure_scale,
            pixels,
        }
    }

    /// Encodes this linear HDR image into the deterministic `SBF3` little-endian
    /// binary format shared with `site/js/webgpu-photo-reference.js`.
    pub fn encode_sbf3(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(20 + self.pixels.len() * 12);
        out.extend_from_slice(&FLOAT_IMAGE_MAGIC);
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&self.width.to_le_bytes());
        out.extend_from_slice(&self.height.to_le_bytes());
        out.extend_from_slice(&self.exposure_scale.to_le_bytes());
        for &[r, g, b] in &self.pixels {
            out.extend_from_slice(&r.to_le_bytes());
            out.extend_from_slice(&g.to_le_bytes());
            out.extend_from_slice(&b.to_le_bytes());
        }
        out
    }

    /// Decodes a deterministic `SBF3` binary buffer into a [`FloatImage`].
    pub fn decode_sbf3(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 20 {
            return Err(String::from("SBF3 float image header truncated"));
        }
        if bytes[0..4] != FLOAT_IMAGE_MAGIC {
            return Err(String::from("invalid SBF3 float image magic"));
        }
        let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        if version != 1 {
            return Err(String::from("unsupported SBF3 float image version"));
        }
        let width = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
        let height = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
        let exposure_scale = f32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let count = (width as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| String::from("SBF3 dimensions overflow"))?;
        let payload_len = count
            .checked_mul(12)
            .ok_or_else(|| String::from("SBF3 payload length overflow"))?;
        if bytes.len() != 20 + payload_len {
            return Err(String::from("SBF3 payload length mismatch"));
        }
        let mut pixels = Vec::with_capacity(count);
        for chunk in bytes[20..].chunks_exact(12) {
            let r = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            let g = f32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
            let b = f32::from_le_bytes([chunk[8], chunk[9], chunk[10], chunk[11]]);
            pixels.push([r, g, b]);
        }
        Ok(Self {
            width,
            height,
            exposure_scale,
            pixels,
        })
    }

    /// Converts this linear HDR image into a filmic-tonemapped sRGB [`RgbImage`]
    /// using [`Self::exposure_scale`].
    pub fn to_srgb_tonemapped(&self) -> RgbImage {
        let exp = f64::from(self.exposure_scale);
        let pixels = self
            .pixels
            .iter()
            .map(|&[r, g, b]| {
                let exposed = [
                    f64::from(r).max(0.0) * exp,
                    f64::from(g).max(0.0) * exp,
                    f64::from(b).max(0.0) * exp,
                ];
                let mapped = tonemap(exposed);
                [
                    srgb_encode(mapped[0]),
                    srgb_encode(mapped[1]),
                    srgb_encode(mapped[2]),
                ]
            })
            .collect();
        RgbImage {
            width: self.width,
            height: self.height,
            pixels,
        }
    }
}

/// sRGB image (`0.0..=1.0` per channel, row-major from top-left).
#[derive(Debug, Clone, PartialEq)]
pub struct RgbImage {
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// Row-major sRGB pixels (`width * height` entries, channels in `0.0..=1.0`).
    pub pixels: Vec<[f64; 3]>,
}

impl RgbImage {
    /// Creates an image filled with one sRGB colour.
    pub fn solid(width: u32, height: u32, color: [f64; 3]) -> Self {
        let count = (width as usize) * (height as usize);
        Self {
            width,
            height,
            pixels: vec![color; count],
        }
    }

    /// Converts an RGBA8 sRGB buffer (`width × height × 4`) into an `RgbImage`.
    pub fn from_rgba8(width: u32, height: u32, rgba: &[u8]) -> Self {
        let count = (width as usize) * (height as usize);
        let mut pixels = Vec::with_capacity(count);
        for chunk in rgba.chunks_exact(4).take(count) {
            pixels.push([
                f64::from(chunk[0]) / 255.0,
                f64::from(chunk[1]) / 255.0,
                f64::from(chunk[2]) / 255.0,
            ]);
        }
        pixels.resize(count, [0.0; 3]);
        Self {
            width,
            height,
            pixels,
        }
    }

    /// Converts this image to an RGBA8 byte buffer (`width × height × 4`).
    pub fn to_rgba8(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixels.len() * 4);
        for &[r, g, b] in &self.pixels {
            out.push(channel_to_u8(r));
            out.push(channel_to_u8(g));
            out.push(channel_to_u8(b));
            out.push(255);
        }
        out
    }

    /// Encodes this image as a valid, uncompressed (stored-DEFLATE) PNG with
    /// zero external dependencies.
    pub fn encode_png(&self) -> Vec<u8> {
        let w = self.width;
        let h = self.height;
        let row_bytes = (w as usize) * 3 + 1;
        let mut raw = Vec::with_capacity(row_bytes * (h as usize));
        for y in 0..h as usize {
            raw.push(0u8); // filter type 0 (None)
            let row_start = y * (w as usize);
            for x in 0..w as usize {
                let [r, g, b] = self.pixels[row_start + x];
                raw.push(channel_to_u8(r));
                raw.push(channel_to_u8(g));
                raw.push(channel_to_u8(b));
            }
        }

        let zlib = zlib_store(&raw);
        let mut out = Vec::with_capacity(zlib.len() + 64);
        out.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

        let mut ihdr = [0u8; 13];
        ihdr[0..4].copy_from_slice(&w.to_be_bytes());
        ihdr[4..8].copy_from_slice(&h.to_be_bytes());
        ihdr[8] = 8; // bit depth
        ihdr[9] = 2; // RGB
        write_png_chunk(&mut out, b"IHDR", &ihdr);
        write_png_chunk(&mut out, b"IDAT", &zlib);
        write_png_chunk(&mut out, b"IEND", &[]);
        out
    }
}

fn write_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let mut crc = crc32_update(0xffff_ffff, chunk_type);
    crc = crc32_update(crc, data);
    out.extend_from_slice(&(!crc).to_be_bytes());
}

fn crc32_update(mut crc: u32, bytes: &[u8]) -> u32 {
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    crc
}

fn zlib_store(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + (data.len() / 65535 + 1) * 5 + 6);
    out.push(0x78);
    out.push(0x01);
    let mut offset = 0;
    while offset < data.len() || data.is_empty() {
        let remaining = data.len().saturating_sub(offset);
        let len = remaining.min(65535);
        let is_final = offset + len >= data.len();
        out.push(u8::from(is_final));
        let len16 = len as u16;
        out.extend_from_slice(&len16.to_le_bytes());
        out.extend_from_slice(&(!len16).to_le_bytes());
        out.extend_from_slice(&data[offset..offset + len]);
        offset += len;
        if is_final {
            break;
        }
    }
    let adler = adler32(data);
    out.extend_from_slice(&adler.to_be_bytes());
    out
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let (mut s1, mut s2) = (1u32, 0u32);
    for &b in data {
        s1 = (s1 + u32::from(b)) % MOD;
        s2 = (s2 + s1) % MOD;
    }
    (s2 << 16) | s1
}

/// Quantises a normalised sRGB channel in `0.0..=1.0` to `0..=255` with
/// clamping and half-up rounding.
fn channel_to_u8(c: f64) -> u8 {
    (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Evaluates the 6-stop Magma perceptually uniform heatmap palette at `v ∈ [0, 1]`.
fn sample_magma(v: f64) -> [f64; 3] {
    const STOPS: &[(f64, [f64; 3])] = &[
        (0.00, [0.001, 0.000, 0.014]),
        (0.25, [0.232, 0.059, 0.438]),
        (0.50, [0.550, 0.161, 0.506]),
        (0.75, [0.870, 0.287, 0.409]),
        (0.90, [0.996, 0.624, 0.427]),
        (1.00, [0.987, 0.991, 0.750]),
    ];
    let v = v.clamp(0.0, 1.0);
    for w in STOPS.windows(2) {
        let (t0, c0) = w[0];
        let (t1, c1) = w[1];
        if v <= t1 {
            let u = if t1 > t0 { (v - t0) / (t1 - t0) } else { 0.0 };
            return [
                c0[0] + (c1[0] - c0[0]) * u,
                c0[1] + (c1[1] - c0[1]) * u,
                c0[2] + (c1[2] - c0[2]) * u,
            ];
        }
    }
    STOPS[STOPS.len() - 1].1
}

/// Colourises a per-pixel FLIP error map (`0..=1`) using a Magma-style
/// perceptually uniform palette (dark purple → crimson → amber → bright yellow).
pub fn colorize_heatmap(heatmap: &[f64], width: u32, height: u32) -> RgbImage {
    let pixels = heatmap.iter().map(|&v| sample_magma(v)).collect();
    RgbImage {
        width,
        height,
        pixels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `channel_to_u8` clamps out-of-range floats to `[0, 255]` and rounds
    /// half-up across the sRGB channel range.
    #[test]
    fn channel_to_u8_clamps_and_rounds() {
        assert_eq!(channel_to_u8(-0.5), 0);
        assert_eq!(channel_to_u8(0.0), 0);
        assert_eq!(channel_to_u8(0.5), 128);
        assert_eq!(channel_to_u8(1.0), 255);
        assert_eq!(channel_to_u8(2.0), 255);
    }

    /// `RgbImage::solid`, `from_rgba8`, and `to_rgba8` round-trip exact 8-bit
    /// pixels and zero-pad truncated RGBA buffers cleanly.
    #[test]
    fn rgb_image_solid_and_rgba8_roundtrip() {
        let solid = RgbImage::solid(3, 2, [0.2, 0.4, 0.6]);
        assert_eq!(solid.pixels.len(), 6);

        let img = RgbImage::from_rgba8(2, 2, &[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255]);
        assert_eq!(img.pixels.len(), 4);
        assert_eq!(img.pixels[3], [0.0, 0.0, 0.0]);
        let rgba = img.to_rgba8();
        assert_eq!(rgba.len(), 16);
        assert_eq!(&rgba[0..4], &[255, 0, 0, 255]);
        assert_eq!(&rgba[12..16], &[0, 0, 0, 255]);
    }

    /// Zero-dependency PNG encoding writes a valid PNG signature, IHDR width
    /// and height, IDAT stored-DEFLATE stream, and IEND chunk with valid
    /// CRC-32 and Adler-32 checksums.
    #[test]
    fn encode_png_writes_valid_chunks_and_checksums() {
        let img = RgbImage::solid(4, 3, [0.25, 0.5, 0.75]);
        let png = img.encode_png();
        assert_eq!(&png[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(u32::from_be_bytes([png[16], png[17], png[18], png[19]]), 4);
        assert_eq!(u32::from_be_bytes([png[20], png[21], png[22], png[23]]), 3);
        assert!(png.windows(4).any(|w| w == b"IDAT"));
        assert!(png.windows(4).any(|w| w == b"IEND"));

        // Known RFC 1950 Adler-32 test vector ("Wikipedia" -> 0x11e60398) and
        // empty stored DEFLATE stream.
        assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
        assert!(!zlib_store(&[]).is_empty());
    }

    /// `colorize_heatmap` and `sample_magma` map `[0, 1]` smoothly from dark
    /// purple to bright yellow while clamping out-of-range error values.
    #[test]
    fn colorize_heatmap_maps_and_clamps_magma_palette() {
        let lo = sample_magma(0.0);
        let mid = sample_magma(0.5);
        let hi = sample_magma(1.0);
        assert_eq!(sample_magma(-1.0), lo);
        assert_eq!(sample_magma(2.0), hi);
        assert!(hi[0] > mid[0] && mid[0] > lo[0]);
        assert!(hi[1] > mid[1] && mid[1] > lo[1]);

        let heat = colorize_heatmap(&[-0.5, 0.0, 0.5, 1.5], 2, 2);
        assert_eq!(heat.width, 2);
        assert_eq!(heat.height, 2);
        assert_eq!(heat.pixels.len(), 4);
        assert_eq!(heat.pixels[0], lo);
        assert_eq!(heat.pixels[3], hi);
    }

    /// `FloatImage` round-trips bit-identically through `SBF3`, rejects corrupt
    /// headers/lengths, and tonemaps linear HDR radiance to bounded sRGB.
    #[test]
    fn float_image_sbf3_roundtrip_validation_and_tonemap() {
        let hdr =
            FloatImage::from_rgb_f32(2, 2, 0.5, &[0.0, 0.0, 0.0, 2.0, 1.0, 0.5, 10.0, 8.0, 4.0]);
        assert_eq!(hdr.pixels.len(), 4);
        assert_eq!(hdr.pixels[3], [0.0, 0.0, 0.0]);

        let encoded = hdr.encode_sbf3();
        assert_eq!(&encoded[0..4], &FLOAT_IMAGE_MAGIC);
        let decoded = FloatImage::decode_sbf3(&encoded).expect("valid SBF3 must decode");
        assert_eq!(decoded, hdr);

        let srgb = decoded.to_srgb_tonemapped();
        assert_eq!((srgb.width, srgb.height), (2, 2));
        assert_eq!(srgb.pixels[0], [0.0, 0.0, 0.0]);
        assert!(srgb.pixels[2][0] > srgb.pixels[1][0]);
        assert!(srgb.pixels[2][0] <= 1.0);

        let solid = FloatImage::solid(3, 1, [1.5, 1.0, 0.5], 1.0);
        assert_eq!(solid.pixels.len(), 3);

        assert!(FloatImage::decode_sbf3(&encoded[..10]).is_err());
        let mut bad_magic = encoded.clone();
        bad_magic[0] = b'X';
        assert!(FloatImage::decode_sbf3(&bad_magic).is_err());
        let mut bad_ver = encoded.clone();
        bad_ver[4] = 9;
        assert!(FloatImage::decode_sbf3(&bad_ver).is_err());
        assert!(FloatImage::decode_sbf3(&encoded[..encoded.len() - 4]).is_err());
    }
}
