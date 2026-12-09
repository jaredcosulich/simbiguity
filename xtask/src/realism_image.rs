//! sRGB image buffer, zero-dependency PNG encoder, and Magma heatmap colouring
//! used by the native realism scoring pipeline.

/// sRGB image (`0.0..=1.0` per channel, row-major from top-left).
#[derive(Debug, Clone, PartialEq)]
pub struct RgbImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<[f64; 3]>,
}

impl RgbImage {
    /// Creates an image filled with one sRGB colour.
    #[allow(dead_code)]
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
    #[allow(dead_code)]
    pub fn to_rgba8(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixels.len() * 4);
        for &[r, g, b] in &self.pixels {
            out.push((r.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
            out.push((g.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
            out.push((b.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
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
                raw.push((r.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
                raw.push((g.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
                raw.push((b.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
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

/// Colourises a per-pixel FLIP error map (`0..=1`) using a Magma-style
/// perceptually uniform palette (dark purple → crimson → amber → bright yellow).
pub fn colorize_heatmap(heatmap: &[f64], width: u32, height: u32) -> RgbImage {
    const STOPS: &[(f64, [f64; 3])] = &[
        (0.00, [0.001, 0.000, 0.014]),
        (0.25, [0.232, 0.059, 0.438]),
        (0.50, [0.550, 0.161, 0.506]),
        (0.75, [0.870, 0.287, 0.409]),
        (0.90, [0.996, 0.624, 0.427]),
        (1.00, [0.987, 0.991, 0.750]),
    ];
    let pixels = heatmap
        .iter()
        .map(|&v| {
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
        })
        .collect();
    RgbImage {
        width,
        height,
        pixels,
    }
}
