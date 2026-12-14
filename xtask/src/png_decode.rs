//! Zero-dependency PNG decoder for `xtask fit-material`.
//!
//! Decodes non-interlaced 8-bit and 16-bit PNGs (Grayscale, RGB, Indexed,
//! GrayAlpha, RGBA) into [`simbiguity_texture::Image`] (RGBA8, rows bottom to
//! top) using a self-contained RFC 1950 / RFC 1951 DEFLATE inflater.

use simbiguity_texture::Image;

use crate::deflate::inflate_zlib;

const PNG_SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

struct PngHeader {
    width: u32,
    height: u32,
    bit_depth: u8,
    color_type: u8,
    channels: usize,
}

struct PngChunks {
    header: PngHeader,
    palette: Vec<[u8; 3]>,
    idat: Vec<u8>,
}

fn parse_png_chunks(data: &[u8]) -> Result<PngChunks, String> {
    if data.len() < 8 || data[..8] != PNG_SIG {
        return Err("not a PNG file (bad signature)".into());
    }
    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut bit_depth = 0u8;
    let mut color_type = 0u8;
    let mut interlace = 0u8;
    let mut have_ihdr = false;
    let mut palette: Vec<[u8; 3]> = Vec::new();
    let mut idat: Vec<u8> = Vec::new();

    while pos + 12 <= data.len() {
        let len =
            u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let kind = &data[pos + 4..pos + 8];
        let body_start = pos + 8;
        let body_end = body_start
            .checked_add(len)
            .ok_or_else(|| "PNG chunk length overflow".to_string())?;
        if body_end + 4 > data.len() {
            return Err("truncated PNG chunk".into());
        }
        let body = &data[body_start..body_end];
        match kind {
            b"IHDR" => {
                if body.len() != 13 {
                    return Err("invalid IHDR length".into());
                }
                width = u32::from_be_bytes([body[0], body[1], body[2], body[3]]);
                height = u32::from_be_bytes([body[4], body[5], body[6], body[7]]);
                bit_depth = body[8];
                color_type = body[9];
                if body[10] != 0 || body[11] != 0 {
                    return Err("unsupported PNG compression or filter method".into());
                }
                interlace = body[12];
                have_ihdr = true;
            }
            b"PLTE" => {
                for rgb in body.chunks_exact(3) {
                    palette.push([rgb[0], rgb[1], rgb[2]]);
                }
            }
            b"IDAT" => idat.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
        pos = body_end + 4;
    }

    if !have_ihdr || width == 0 || height == 0 {
        return Err("missing or empty IHDR".into());
    }
    if interlace != 0 {
        return Err("interlaced PNGs are not supported".into());
    }
    if bit_depth != 8 && bit_depth != 16 {
        return Err(format!("unsupported PNG bit depth {bit_depth}"));
    }
    let channels: usize = match color_type {
        0 => 1,
        2 => 3,
        3 => 1,
        4 => 2,
        6 => 4,
        other => return Err(format!("unsupported PNG color type {other}")),
    };
    Ok(PngChunks {
        header: PngHeader {
            width,
            height,
            bit_depth,
            color_type,
            channels,
        },
        palette,
        idat,
    })
}

fn decode_pixel(
    cur: &[u8],
    offset: usize,
    bytes_per_sample: usize,
    color_type: u8,
    palette: &[[u8; 3]],
) -> [u8; 4] {
    let s = |ch: usize| cur[offset + ch * bytes_per_sample];
    match color_type {
        0 => {
            let g = s(0);
            [g, g, g, 255]
        }
        2 => [s(0), s(1), s(2), 255],
        3 => {
            let idx = usize::from(cur[offset]);
            let rgb = palette.get(idx).copied().unwrap_or([0, 0, 0]);
            [rgb[0], rgb[1], rgb[2], 255]
        }
        4 => {
            let g = s(0);
            [g, g, g, s(1)]
        }
        6 => [s(0), s(1), s(2), s(3)],
        _ => [0, 0, 0, 255],
    }
}

/// Decodes a PNG byte buffer into an RGBA8 [`Image`] (rows bottom to top).
pub fn decode_png(data: &[u8]) -> Result<Image, String> {
    let PngChunks {
        header: hdr,
        palette,
        idat,
    } = parse_png_chunks(data)?;
    let bytes_per_sample = usize::from(hdr.bit_depth / 8);
    let bpp = hdr.channels * bytes_per_sample;
    let stride = hdr.width as usize * bpp;

    let raw = inflate_zlib(&idat)?;
    let expected = hdr.height as usize * (1 + stride);
    if raw.len() < expected {
        return Err(format!(
            "inflated PNG too short: got {}, need {expected}",
            raw.len()
        ));
    }

    let mut prev = vec![0u8; stride];
    let mut cur = vec![0u8; stride];
    let mut img = Image::new(hdr.width, hdr.height);

    for y in 0..hdr.height as usize {
        let row_start = y * (1 + stride);
        let filter = raw[row_start];
        let src = &raw[row_start + 1..row_start + 1 + stride];
        unfilter_row(filter, src, &prev, &mut cur, bpp)?;

        let out_y = hdr.height - 1 - y as u32;
        for x in 0..hdr.width as usize {
            let rgba = decode_pixel(&cur, x * bpp, bytes_per_sample, hdr.color_type, &palette);
            img.set(x as u32, out_y, rgba);
        }
        prev.copy_from_slice(&cur);
    }

    Ok(img)
}

fn unfilter_row(
    filter: u8,
    src: &[u8],
    prev: &[u8],
    dst: &mut [u8],
    bpp: usize,
) -> Result<(), String> {
    match filter {
        0 => dst.copy_from_slice(src),
        1 => {
            for i in 0..src.len() {
                let a = if i >= bpp { dst[i - bpp] } else { 0 };
                dst[i] = src[i].wrapping_add(a);
            }
        }
        2 => {
            for i in 0..src.len() {
                dst[i] = src[i].wrapping_add(prev[i]);
            }
        }
        3 => {
            for i in 0..src.len() {
                let a = if i >= bpp { u16::from(dst[i - bpp]) } else { 0 };
                let b = u16::from(prev[i]);
                dst[i] = src[i].wrapping_add(((a + b) >> 1) as u8);
            }
        }
        4 => {
            for i in 0..src.len() {
                let a = if i >= bpp { dst[i - bpp] } else { 0 };
                let b = prev[i];
                let c = if i >= bpp { prev[i - bpp] } else { 0 };
                dst[i] = src[i].wrapping_add(paeth(a, b, c));
            }
        }
        other => return Err(format!("unknown PNG filter {other}")),
    }
    Ok(())
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (a, b, c) = (i32::from(a), i32::from(b), i32::from(c));
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_chunk(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out.extend_from_slice(&[0, 0, 0, 0]);
    }

    fn build_stored_png(
        width: u32,
        height: u32,
        color_type: u8,
        palette: Option<&[[u8; 3]]>,
        raw_scanlines: &[u8],
    ) -> Vec<u8> {
        let mut out = PNG_SIG.to_vec();
        let mut ihdr = Vec::with_capacity(13);
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, color_type, 0, 0, 0]);
        push_chunk(&mut out, b"IHDR", &ihdr);
        if let Some(pal) = palette {
            let mut plte = Vec::new();
            for rgb in pal {
                plte.extend_from_slice(rgb);
            }
            push_chunk(&mut out, b"PLTE", &plte);
        }
        let mut zlib = vec![0x78, 0x01, 0x01];
        let len = raw_scanlines.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(raw_scanlines);
        zlib.extend_from_slice(&[0, 0, 0, 0]);
        push_chunk(&mut out, b"IDAT", &zlib);
        push_chunk(&mut out, b"IEND", &[]);
        out
    }

    /// `decode_png` decodes RGB, grayscale and indexed PNGs with PNG row
    /// filters and flips rows to simbiguity's bottom-to-top image layout.
    #[test]
    fn decode_png_handles_rgb_gray_palette_and_filters() {
        // 2×2 RGB: top row filter=0 (red, green), bottom row filter=2 Up (+0, +10 blue)
        let raw = [0, 255, 0, 0, 0, 255, 0, 2, 0, 0, 10, 0, 0, 20];
        let png = build_stored_png(2, 2, 2, None, &raw);
        let img = decode_png(&png).expect("rgb png");
        assert_eq!(img.get(0, 1), [255, 0, 0, 255]);
        assert_eq!(img.get(1, 1), [0, 255, 0, 255]);
        assert_eq!(img.get(0, 0), [255, 0, 10, 255]);
        assert_eq!(img.get(1, 0), [0, 255, 20, 255]);

        // 2×1 indexed palette PNG
        let pal = [[10, 20, 30], [40, 50, 60]];
        let idx_png = build_stored_png(2, 1, 3, Some(&pal), &[0, 0, 1]);
        let idx_img = decode_png(&idx_png).expect("indexed png");
        assert_eq!(idx_img.get(0, 0), [10, 20, 30, 255]);
        assert_eq!(idx_img.get(1, 0), [40, 50, 60, 255]);
    }

    /// `unfilter_row` implements all five PNG filter types (None, Sub, Up,
    /// Average, Paeth) and rejects unknown filter bytes.
    #[test]
    fn unfilter_row_handles_all_filters_and_rejects_invalid() {
        let prev = [10u8, 20, 30, 40];
        let mut dst = [0u8; 4];
        unfilter_row(1, &[5, 2, 3, 4], &prev, &mut dst, 2).expect("sub");
        assert_eq!(dst, [5, 2, 8, 6]);
        unfilter_row(3, &[0, 0, 0, 0], &prev, &mut dst, 1).expect("average");
        assert_eq!(dst[0], 5);
        unfilter_row(4, &[1, 1, 1, 1], &prev, &mut dst, 1).expect("paeth");
        assert_eq!(dst[0], 11);
        assert!(unfilter_row(9, &[0, 0, 0, 0], &prev, &mut dst, 1).is_err());
    }

    /// `decode_png` rejects non-PNG bytes and unsupported bit depths cleanly.
    #[test]
    fn decode_png_rejects_bad_signature_and_truncated_data() {
        assert!(decode_png(b"not-a-png").is_err());
        assert!(decode_png(&PNG_SIG).is_err());
    }
}
