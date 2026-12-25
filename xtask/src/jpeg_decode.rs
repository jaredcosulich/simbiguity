//! Hand-written zero-dependency baseline JPEG decoder and EXIF camera-setting
//! reader for `cargo xtask photo-pairs`.
//!
//! ## How a baseline JPEG stores an image
//!
//! A baseline sequential JPEG (`SOF0`, 8-bit, Huffman-coded) turns an RGB
//! photograph into compact frequency coefficients in five stages:
//!
//! 1. **Colour transform (RGB → YCbCr).** Luminance `Y` carries sharp detail;
//!    chroma `Cb` and `Cr` carry colour. Cameras often subsample chroma
//!    (`4:2:0` = 2×2 luma blocks per 1×1 chroma block, or `4:2:2` / `4:4:4`).
//! 2. **8×8 block tiling and level shift.** Each component is split into 8×8
//!    blocks with 128 subtracted so samples centre around zero (`−128..127`).
//! 3. **2-D Discrete Cosine Transform (FDCT).** Each 8×8 block is projected
//!    onto 64 cosine basis patterns from DC `(0, 0)` (average brightness) to
//!    highest horizontal/vertical frequency `(7, 7)`.
//! 4. **Quantization (`DQT`).** Each coefficient is divided by its 8×8
//!    quantization table entry and rounded — this is where lossy compression
//!    discards subtle high-frequency detail.
//! 5. **Zig-zag scan & Huffman coding (`DHT`).** Coefficients are ordered from
//!    low to high frequency along diagonals so trailing zeros collapse into
//!    run-length symbols (EOB / ZRL), while DC is stored as a difference from
//!    the previous block's DC.
//!
//! [`decode_jpeg`] reverses steps 5 → 1: parses headers via
//! [`crate::jpeg_headers::parse_jpeg_headers`], entropy-decodes each MCU,
//! dequantizes, runs the 2-D inverse DCT, upsamples chroma, and converts YCbCr
//! back to RGBA8 rows bottom-to-top matching [`crate::png_decode::decode_png`].
//!
//! Progressive JPEGs (`SOF2`) and arithmetic-coded JPEGs are refused with an
//! explicit message asking for a baseline export.

use simbiguity_texture::Image;

pub(crate) use crate::jpeg_exif::{read_exif_camera, ExifCamera};
use crate::jpeg_headers::{parse_jpeg_headers, HuffmanTable, JpegFrameHeader, ZIGZAG};

struct JpegBitReader<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u32,
    bits: u8,
}

impl<'a> JpegBitReader<'a> {
    fn new(data: &'a [u8], pos: usize) -> Self {
        Self {
            data,
            pos,
            buf: 0,
            bits: 0,
        }
    }

    fn next_byte(&mut self) -> Result<u8, String> {
        if self.pos >= self.data.len() {
            return Err("unexpected end of JPEG entropy stream".into());
        }
        let b = self.data[self.pos];
        self.pos += 1;
        if b == 0xFF {
            while self.pos < self.data.len() && self.data[self.pos] == 0xFF {
                self.pos += 1;
            }
            if self.pos >= self.data.len() {
                return Err("truncated JPEG marker inside scan".into());
            }
            let next = self.data[self.pos];
            if next == 0x00 {
                self.pos += 1;
                return Ok(0xFF);
            }
            self.pos -= 1;
            return Ok(0);
        }
        Ok(b)
    }

    fn read_bit(&mut self) -> Result<u16, String> {
        if self.bits == 0 {
            let byte = self.next_byte()?;
            self.buf = u32::from(byte);
            self.bits = 8;
        }
        self.bits -= 1;
        Ok(((self.buf >> self.bits) & 1) as u16)
    }

    fn read_bits(&mut self, count: u8) -> Result<u16, String> {
        let mut val: u16 = 0;
        for _ in 0..count {
            val = (val << 1) | self.read_bit()?;
        }
        Ok(val)
    }

    fn align_and_skip_rst(&mut self) {
        self.buf = 0;
        self.bits = 0;
        while self.pos < self.data.len() && self.data[self.pos] == 0xFF {
            if self.pos + 1 < self.data.len() {
                let m = self.data[self.pos + 1];
                if (0xD0..=0xD7).contains(&m) {
                    self.pos += 2;
                    return;
                }
                if m == 0xFF {
                    self.pos += 1;
                    continue;
                }
            }
            break;
        }
    }
}

fn extend_sign(value: u16, bits: u8) -> i32 {
    if bits == 0 {
        return 0;
    }
    let threshold = 1i32 << (bits - 1);
    let v = i32::from(value);
    if v < threshold {
        v - ((1i32 << bits) - 1)
    } else {
        v
    }
}

fn idct_8x8(block: &[i32; 64]) -> [u8; 64] {
    let mut cos_table = [[0.0_f64; 8]; 8];
    for (u, row) in cos_table.iter_mut().enumerate() {
        for (x, cell) in row.iter_mut().enumerate() {
            *cell = (((2 * x + 1) * u) as f64 * std::f64::consts::PI / 16.0).cos();
        }
    }
    let alpha = |k: usize| -> f64 {
        if k == 0 {
            core::f64::consts::FRAC_1_SQRT_2
        } else {
            1.0
        }
    };

    let mut tmp = [0.0_f64; 64];
    for y in 0..8 {
        for x in 0..8 {
            let mut sum = 0.0;
            for u in 0..8 {
                sum += alpha(u) * f64::from(block[y * 8 + u]) * cos_table[u][x];
            }
            tmp[y * 8 + x] = sum * 0.5;
        }
    }

    let mut out = [0u8; 64];
    for y in 0..8 {
        for x in 0..8 {
            let mut sum = 0.0;
            for v in 0..8 {
                sum += alpha(v) * tmp[v * 8 + x] * cos_table[v][y];
            }
            let val = (sum * 0.5 + 128.0).round().clamp(0.0, 255.0);
            out[y * 8 + x] = val as u8;
        }
    }
    out
}

fn decode_block(
    br: &mut JpegBitReader<'_>,
    dc_table: &HuffmanTable,
    ac_table: &HuffmanTable,
    qt: &[u16; 64],
    dc_pred: &mut i32,
) -> Result<[u8; 64], String> {
    let mut coeff = [0i32; 64];
    let dc_cat = dc_table.decode_symbol(|| br.read_bit())?;
    if dc_cat > 11 {
        return Err(format!("invalid JPEG DC category {dc_cat}"));
    }
    let dc_diff = if dc_cat == 0 {
        0
    } else {
        extend_sign(br.read_bits(dc_cat)?, dc_cat)
    };
    *dc_pred += dc_diff;
    coeff[0] = *dc_pred * i32::from(qt[0]);

    let mut k = 1usize;
    while k < 64 {
        let rs = ac_table.decode_symbol(|| br.read_bit())?;
        if rs == 0x00 {
            break;
        }
        let run = usize::from(rs >> 4);
        let size = rs & 0x0F;
        if size == 0 {
            if run == 15 {
                k += 16;
                continue;
            }
            break;
        }
        k += run;
        if k >= 64 {
            return Err("JPEG AC coefficient index out of bounds".into());
        }
        let val = extend_sign(br.read_bits(size)?, size);
        let natural = ZIGZAG[k];
        coeff[natural] = val * i32::from(qt[natural]);
        k += 1;
    }

    Ok(idct_8x8(&coeff))
}

fn ycbcr_to_rgb(y: u8, cb: u8, cr: u8) -> [u8; 3] {
    let yf = f64::from(y);
    let cbf = f64::from(cb) - 128.0;
    let crf = f64::from(cr) - 128.0;
    let r = (yf + 1.402 * crf).round().clamp(0.0, 255.0) as u8;
    let g = (yf - 0.344_136 * cbf - 0.714_136 * crf)
        .round()
        .clamp(0.0, 255.0) as u8;
    let b = (yf + 1.772 * cbf).round().clamp(0.0, 255.0) as u8;
    [r, g, b]
}

fn decode_mcu_planes(
    hdr: &JpegFrameHeader,
    br: &mut JpegBitReader<'_>,
    dc_pred: &mut [i32; 3],
    max_h: usize,
    max_v: usize,
) -> Result<[Vec<u8>; 3], String> {
    let mcu_w = max_h * 8;
    let mcu_h = max_v * 8;
    let mut planes = [
        vec![128u8; mcu_w * mcu_h],
        vec![128u8; mcu_w * mcu_h],
        vec![128u8; mcu_w * mcu_h],
    ];
    for (ci, comp) in hdr.components.iter().enumerate() {
        let h = usize::from(comp.h_samp);
        let v = usize::from(comp.v_samp);
        let scale_x = max_h / h;
        let scale_y = max_v / v;
        for bv in 0..v {
            for bh in 0..h {
                let block = decode_block(
                    br,
                    &hdr.dc_tables[comp.dc_id],
                    &hdr.ac_tables[comp.ac_id],
                    &hdr.qt[comp.qt_id],
                    &mut dc_pred[ci],
                )?;
                for by in 0..8 {
                    for bx in 0..8 {
                        let sample = block[by * 8 + bx];
                        let px0 = (bh * 8 + bx) * scale_x;
                        let py0 = (bv * 8 + by) * scale_y;
                        for dy in 0..scale_y {
                            for dx in 0..scale_x {
                                planes[ci][(py0 + dy) * mcu_w + (px0 + dx)] = sample;
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(planes)
}

fn blit_mcu(
    img: &mut Image,
    planes: &[Vec<u8>; 3],
    grayscale: bool,
    mcu_x: usize,
    mcu_y: usize,
    mcu_w: usize,
    mcu_h: usize,
) {
    let width = img.width as usize;
    let height = img.height as usize;
    for ly in 0..mcu_h {
        let y = mcu_y * mcu_h + ly;
        if y >= height {
            continue;
        }
        let out_y = (height - 1 - y) as u32;
        for lx in 0..mcu_w {
            let x = mcu_x * mcu_w + lx;
            if x >= width {
                continue;
            }
            let idx = ly * mcu_w + lx;
            let rgb = if grayscale {
                let g = planes[0][idx];
                [g, g, g]
            } else {
                ycbcr_to_rgb(planes[0][idx], planes[1][idx], planes[2][idx])
            };
            img.set(x as u32, out_y, [rgb[0], rgb[1], rgb[2], 255]);
        }
    }
}

/// Decodes a baseline sequential 8-bit JPEG (`SOF0`) into an RGBA8 [`Image`]
/// (rows bottom-to-top, matching [`crate::png_decode::decode_png`]).
///
/// Refuses progressive (`SOF2`) and arithmetic-coded JPEGs with a clear error
/// asking for a baseline export.
pub(crate) fn decode_jpeg(data: &[u8]) -> Result<Image, String> {
    let hdr = parse_jpeg_headers(data)?;
    let max_h = hdr
        .components
        .iter()
        .map(|c| usize::from(c.h_samp))
        .max()
        .unwrap_or(1);
    let max_v = hdr
        .components
        .iter()
        .map(|c| usize::from(c.v_samp))
        .max()
        .unwrap_or(1);
    let mcu_w = max_h * 8;
    let mcu_h = max_v * 8;
    let mcu_cols = usize::from(hdr.width).div_ceil(mcu_w);
    let mcu_rows = usize::from(hdr.height).div_ceil(mcu_h);

    let mut br = JpegBitReader::new(data, hdr.scan_data_start);
    let mut dc_pred = [0i32; 3];
    let mut img = Image::new(u32::from(hdr.width), u32::from(hdr.height));
    let mut mcu_index = 0usize;

    for mcu_y in 0..mcu_rows {
        for mcu_x in 0..mcu_cols {
            if hdr.restart_interval > 0
                && mcu_index > 0
                && mcu_index % usize::from(hdr.restart_interval) == 0
            {
                br.align_and_skip_rst();
                dc_pred = [0; 3];
            }
            let planes = decode_mcu_planes(&hdr, &mut br, &mut dc_pred, max_h, max_v)?;
            blit_mcu(
                &mut img,
                &planes,
                hdr.components.len() == 1,
                mcu_x,
                mcu_y,
                mcu_w,
                mcu_h,
            );
            mcu_index += 1;
        }
    }

    Ok(img)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::repo_root;

    fn build_handcrafted_exif_jpeg() -> Vec<u8> {
        // Little-endian TIFF with IFD0 pointing to ExifIFD (0x8769) AND a GPS IFD (0x8825)
        // that must be completely ignored.
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"II"); // little endian
        tiff.extend_from_slice(&42u16.to_le_bytes());
        tiff.extend_from_slice(&8u32.to_le_bytes()); // IFD0 offset

        // IFD0: 2 entries (ExifIFDPointer at offset 38, GPSInfoIFDPointer at offset 160)
        tiff.extend_from_slice(&2u16.to_le_bytes());
        // Entry 0: ExifIFDPointer (0x8769), LONG (4), count 1, offset 38
        tiff.extend_from_slice(&0x8769u16.to_le_bytes());
        tiff.extend_from_slice(&4u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&38u32.to_le_bytes());
        // Entry 1: GPSInfoIFDPointer (0x8825), LONG (4), count 1, offset 160
        tiff.extend_from_slice(&0x8825u16.to_le_bytes());
        tiff.extend_from_slice(&4u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&160u32.to_le_bytes());
        tiff.extend_from_slice(&0u32.to_le_bytes()); // next IFD = 0
        assert_eq!(tiff.len(), 38);

        // ExifIFD at offset 38: 5 entries -> size = 2 + 5*12 + 4 = 66 bytes -> data starts at 104
        let data_start = 104u32;
        tiff.extend_from_slice(&5u16.to_le_bytes());
        // 1. ExposureTime (0x829A), RATIONAL (5), offset 104 -> 1/60
        tiff.extend_from_slice(&0x829Au16.to_le_bytes());
        tiff.extend_from_slice(&5u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&data_start.to_le_bytes());
        // 2. FNumber (0x829D), RATIONAL (5), offset 112 -> 28/10 = 2.8
        tiff.extend_from_slice(&0x829Du16.to_le_bytes());
        tiff.extend_from_slice(&5u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&(data_start + 8).to_le_bytes());
        // 3. ISOSpeedRatings (0x8827), SHORT (3), inline value 400
        tiff.extend_from_slice(&0x8827u16.to_le_bytes());
        tiff.extend_from_slice(&3u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&400u16.to_le_bytes());
        tiff.extend_from_slice(&0u16.to_le_bytes());
        // 4. FocalLength (0x920A), RATIONAL (5), offset 120 -> 42/10 = 4.2
        tiff.extend_from_slice(&0x920Au16.to_le_bytes());
        tiff.extend_from_slice(&5u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&(data_start + 16).to_le_bytes());
        // 5. FocalLengthIn35mmFilm (0xA405), SHORT (3), inline value 26
        tiff.extend_from_slice(&0xA405u16.to_le_bytes());
        tiff.extend_from_slice(&3u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&26u16.to_le_bytes());
        tiff.extend_from_slice(&0u16.to_le_bytes());
        tiff.extend_from_slice(&0u32.to_le_bytes()); // next IFD
        assert_eq!(tiff.len(), data_start as usize);

        // Rationals at offsets 104, 112, 120
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&60u32.to_le_bytes());
        tiff.extend_from_slice(&28u32.to_le_bytes());
        tiff.extend_from_slice(&10u32.to_le_bytes());
        tiff.extend_from_slice(&42u32.to_le_bytes());
        tiff.extend_from_slice(&10u32.to_le_bytes());
        // Pad up to offset 160 and place a dummy GPS block that must be skipped.
        tiff.resize(160, 0);
        tiff.extend_from_slice(b"GPS_SECRET_COORDS");

        let mut app1 = Vec::from(&b"Exif\0\0"[..]);
        app1.extend_from_slice(&tiff);
        let seg_len = (app1.len() + 2) as u16;
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
        jpeg.extend_from_slice(&seg_len.to_be_bytes());
        jpeg.extend_from_slice(&app1);
        jpeg.extend_from_slice(&[0xFF, 0xD9]);
        jpeg
    }

    /// Decodes the self-encoded 16×16 baseline JPEG fixture and verifies every
    /// quadrant matches its known flat RGB colour within `<= 2` channel counts.
    #[test]
    fn jpeg_decodes_baseline_fixture() {
        let path = repo_root().join("xtask/tests/fixtures/quadrants_16x16.jpg");
        let bytes = std::fs::read(&path).expect("quadrants_16x16.jpg fixture");
        let img = decode_jpeg(&bytes).expect("decode_jpeg");
        assert_eq!((img.width, img.height), (16, 16));

        // Image rows are bottom-to-top: top-left is y=8..16, x=0..8.
        let expected = [
            ("TL", 0..8u32, 8..16u32, [220u8, 40, 40]),
            ("TR", 8..16u32, 8..16u32, [40u8, 200, 60]),
            ("BL", 0..8u32, 0..8u32, [40u8, 80, 220]),
            ("BR", 8..16u32, 0..8u32, [180u8, 175, 165]),
        ];
        let mut max_err = 0u8;
        for (label, xs, ys, exp) in expected {
            for y in ys {
                for x in xs.clone() {
                    let px = img.get(x, y);
                    assert_eq!(px[3], 255);
                    for c in 0..3 {
                        let err = px[c].abs_diff(exp[c]);
                        max_err = max_err.max(err);
                        assert!(
                            err <= 2,
                            "{label} ({x},{y}) ch {c}: got {}, expected {} (err {err})",
                            px[c],
                            exp[c]
                        );
                    }
                }
            }
        }
        assert!(max_err <= 2);
    }

    /// Progressive JPEGs (`SOF2`) are refused with an explicit error asking for
    /// a baseline sequential export.
    #[test]
    fn jpeg_refuses_progressive() {
        let progressive = [
            0xFF, 0xD8, // SOI
            0xFF, 0xC2, 0x00, 0x0B, // SOF2 (progressive)
            8, 0, 16, 0, 16, 1, 1, 0x11, 0, // header payload
            0xFF, 0xD9, // EOI
        ];
        let err = decode_jpeg(&progressive).expect_err("progressive JPEG must fail");
        assert!(
            err.to_lowercase().contains("progressive") && err.to_lowercase().contains("baseline"),
            "unexpected progressive error message: {err}"
        );
    }

    /// Reads `FNumber = 2.8`, `ExposureTime = 1/60`, `ISOSpeedRatings = 400`,
    /// and `FocalLengthIn35mmFilm = 26` from an EXIF APP1 block while ignoring
    /// GPS tags completely.
    #[test]
    fn exif_reads_camera_settings() {
        let jpeg = build_handcrafted_exif_jpeg();
        let cam = read_exif_camera(&jpeg).expect("read_exif_camera");
        assert!((cam.f_number.unwrap() - 2.8).abs() < 1e-9);
        assert!((cam.exposure_time_s.unwrap() - (1.0 / 60.0)).abs() < 1e-6);
        assert_eq!(cam.iso, Some(400));
        assert!((cam.focal_length_mm.unwrap() - 4.2).abs() < 1e-9);
        assert!((cam.focal_length_35mm.unwrap() - 26.0).abs() < 1e-9);
    }
}
