//! Zero-dependency GPU block-compression encoders (BC3/DXT5, ETC2 RGBA8/EAC,
//! ASTC 4×4), mipmap generation, high-pass detail extraction, and `.sbtex` v1
//! coarse-to-fine container encoding for `xtask assets`.

use simbiguity_texture::Image;

pub(crate) use crate::assets_astc::encode_astc_4x4;
pub(crate) use crate::assets_bc3::encode_bc3;
pub(crate) use crate::assets_etc2::encode_etc2_rgba8;

/// Magic bytes at the start of every `.sbtex` container (`"SBTX"`).
pub const SBTEX_MAGIC: [u8; 4] = *b"SBTX";
/// `.sbtex` container schema version.
pub const SBTEX_VERSION: u16 = 1;
/// Maximum width/height included in the fast coarse streaming prefix.
pub const COARSE_MAX_DIM: u32 = 64;

/// GPU compressed texture format stored inside a `.sbtex` file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum GpuFormat {
    /// Desktop BC3 / DXT5 (16 bytes per 4×4 block, RGBA).
    Bc3 = 1,
    /// Mobile ETC2 RGBA8 + EAC alpha (16 bytes per 4×4 block, RGBA).
    Etc2Rgba8 = 2,
    /// Mobile ASTC 4×4 LDR RGBA (16 bytes per 4×4 block, RGBA).
    Astc4x4 = 3,
}

impl GpuFormat {
    /// Short lowercase format tag used in filenames and `manifest.json`.
    pub(crate) const fn tag(self) -> &'static str {
        match self {
            GpuFormat::Bc3 => "bc3",
            GpuFormat::Etc2Rgba8 => "etc2",
            GpuFormat::Astc4x4 => "astc",
        }
    }

    /// File suffix including `.sbtex`.
    pub(crate) const fn file_ext(self) -> &'static str {
        match self {
            GpuFormat::Bc3 => "bc3.sbtex",
            GpuFormat::Etc2Rgba8 => "etc2.sbtex",
            GpuFormat::Astc4x4 => "astc.sbtex",
        }
    }

    /// High-resolution container file suffix including `.hi.sbtex`.
    pub(crate) const fn hi_file_ext(self) -> &'static str {
        match self {
            GpuFormat::Bc3 => "bc3.hi.sbtex",
            GpuFormat::Etc2Rgba8 => "etc2.hi.sbtex",
            GpuFormat::Astc4x4 => "astc.hi.sbtex",
        }
    }
}

/// Logical channel slot inside a `.sbtex` material bundle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ChannelSlot {
    /// sRGB albedo in RGB + linear height in A.
    AlbedoHeight = 0,
    /// Packed linear surface map: R=Nx, G=Ny, B=Roughness, A=AO.
    PackedSurface = 1,
    /// Fine-scale linear detail map: R=dNx, G=dNy, B=dRough(0.5=neutral), A=dAO.
    Detail = 2,
}

fn srgb_to_linear(u: u8) -> f64 {
    let s = f64::from(u) / 255.0;
    if s <= 0.040_45 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(v: f64) -> u8 {
    let c = v.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0 + 0.5).clamp(0.0, 255.0) as u8
}

/// Resizes an RGBA image to `dst_w × dst_h` using area-averaging box filtering
/// (with sRGB-aware RGB averaging when `srgb_rgb` is true, and tangent-normal
/// renormalization on R/G when `normal_xy` is true).
pub(crate) fn resize_image(
    src: &Image,
    dst_w: u32,
    dst_h: u32,
    srgb_rgb: bool,
    normal_xy: bool,
) -> Image {
    if src.width == dst_w && src.height == dst_h {
        return src.clone();
    }
    let mut out = Image::new(dst_w, dst_h);
    let sx_scale = f64::from(src.width) / f64::from(dst_w);
    let sy_scale = f64::from(src.height) / f64::from(dst_h);
    for dy in 0..dst_h {
        let y0 = (f64::from(dy) * sy_scale).floor() as u32;
        let y1 = ((f64::from(dy + 1) * sy_scale).ceil() as u32)
            .max(y0 + 1)
            .min(src.height);
        for dx in 0..dst_w {
            let x0 = (f64::from(dx) * sx_scale).floor() as u32;
            let x1 = ((f64::from(dx + 1) * sx_scale).ceil() as u32)
                .max(x0 + 1)
                .min(src.width);
            let mut acc = [0.0f64; 4];
            let mut n_acc = [0.0f64; 3];
            let mut count = 0.0f64;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let p = src.get(sx, sy);
                    if srgb_rgb {
                        acc[0] += srgb_to_linear(p[0]);
                        acc[1] += srgb_to_linear(p[1]);
                        acc[2] += srgb_to_linear(p[2]);
                        acc[3] += f64::from(p[3]) / 255.0;
                    } else if normal_xy {
                        let nx = (f64::from(p[0]) - 128.0) / 127.0;
                        let ny = (f64::from(p[1]) - 128.0) / 127.0;
                        let nz = (1.0 - nx * nx - ny * ny).max(0.0).sqrt();
                        n_acc[0] += nx;
                        n_acc[1] += ny;
                        n_acc[2] += nz;
                        acc[2] += f64::from(p[2]) / 255.0;
                        acc[3] += f64::from(p[3]) / 255.0;
                    } else {
                        for c in 0..4 {
                            acc[c] += f64::from(p[c]) / 255.0;
                        }
                    }
                    count += 1.0;
                }
            }
            let inv = 1.0 / count.max(1.0);
            let px = if srgb_rgb {
                [
                    linear_to_srgb(acc[0] * inv),
                    linear_to_srgb(acc[1] * inv),
                    linear_to_srgb(acc[2] * inv),
                    ((acc[3] * inv) * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
                ]
            } else if normal_xy {
                let len = (n_acc[0] * n_acc[0] + n_acc[1] * n_acc[1] + n_acc[2] * n_acc[2])
                    .sqrt()
                    .max(1e-9);
                let nx = (n_acc[0] / len).clamp(-1.0, 1.0);
                let ny = (n_acc[1] / len).clamp(-1.0, 1.0);
                [
                    (nx * 127.0 + 128.5).clamp(0.0, 255.0) as u8,
                    (ny * 127.0 + 128.5).clamp(0.0, 255.0) as u8,
                    ((acc[2] * inv) * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
                    ((acc[3] * inv) * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
                ]
            } else {
                [
                    ((acc[0] * inv) * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
                    ((acc[1] * inv) * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
                    ((acc[2] * inv) * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
                    ((acc[3] * inv) * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
                ]
            };
            out.set(dx, dy, px);
        }
    }
    out
}

/// Flips an image vertically (PNG top-down → OpenGL/renderer bottom-up `v = 0` at bottom).
pub(crate) fn flip_y(src: &Image) -> Image {
    let mut out = Image::new(src.width, src.height);
    let row_bytes = (src.width as usize) * 4;
    for y in 0..src.height as usize {
        let src_y = (src.height as usize - 1) - y;
        let s0 = src_y * row_bytes;
        let d0 = y * row_bytes;
        out.pixels[d0..d0 + row_bytes].copy_from_slice(&src.pixels[s0..s0 + row_bytes]);
    }
    out
}

/// Packs scanned Diffuse (sRGB) + Height (grayscale) into one RGBA image
/// (RGB = sRGB albedo, A = linear height).
pub(crate) fn pack_albedo_height(diff: &Image, height: &Image, size: u32) -> Image {
    let d = resize_image(&flip_y(diff), size, size, true, false);
    let h = resize_image(&flip_y(height), size, size, false, false);
    let mut out = Image::new(size, size);
    for y in 0..size {
        for x in 0..size {
            let dp = d.get(x, y);
            let hp = h.get(x, y);
            out.set(x, y, [dp[0], dp[1], dp[2], hp[0]]);
        }
    }
    out
}

/// Packs scanned Normal (`nor_gl`) + Roughness + AO into one RGBA image
/// (`R = Nx`, `G = Ny`, `B = Roughness`, `A = AO`).
pub(crate) fn pack_surface_nxy_r_ao(normal: &Image, rough: &Image, ao: &Image, size: u32) -> Image {
    let n = resize_image(&flip_y(normal), size, size, false, true);
    let r = resize_image(&flip_y(rough), size, size, false, false);
    let a = resize_image(&flip_y(ao), size, size, false, false);
    let mut out = Image::new(size, size);
    for y in 0..size {
        for x in 0..size {
            let np = n.get(x, y);
            let rp = r.get(x, y);
            let ap = a.get(x, y);
            out.set(x, y, [np[0], np[1], rp[0], ap[0]]);
        }
    }
    out
}

/// Extracts a tileable high-pass fine detail map (`detail_size × detail_size`)
/// from the full-resolution scanned normal, roughness, and AO maps by
/// subtracting a separable tile-wrapped box-blurred low-frequency base.
///
/// Output layout: `R = dNx` (`128` = flat), `G = dNy` (`128` = flat),
/// `B = dRough` (`128` = neutral), `A = dAO` (`255` = unoccluded).
pub(crate) fn extract_detail_map(
    normal: &Image,
    rough: &Image,
    ao: &Image,
    detail_size: u32,
) -> Image {
    // Work on a seamless crop/resize from the full-resolution scan so high
    // frequencies from the 1k photograph become crisp micro-detail.
    let n_src = flip_y(normal);
    let r_src = flip_y(rough);
    let a_src = flip_y(ao);
    let n_hi = resize_image(&n_src, detail_size, detail_size, false, true);
    let r_hi = resize_image(&r_src, detail_size, detail_size, false, false);
    let a_hi = resize_image(&a_src, detail_size, detail_size, false, false);

    // Low-pass blur via 4x downscale + bilinear/box upscale, isolating
    // fine micro-relief (sand, pores, weave, brush marks) without macro bias.
    let low_dim = (detail_size / 8).max(8);
    let n_lo = resize_image(&n_hi, low_dim, low_dim, false, true);
    let r_lo = resize_image(&r_hi, low_dim, low_dim, false, false);
    let a_lo = resize_image(&a_hi, low_dim, low_dim, false, false);
    let n_base = upsample_bilinear_wrap(&n_lo, detail_size, detail_size);
    let r_base = upsample_bilinear_wrap(&r_lo, detail_size, detail_size);
    let a_base = upsample_bilinear_wrap(&a_lo, detail_size, detail_size);

    let mut out = Image::new(detail_size, detail_size);
    for y in 0..detail_size {
        for x in 0..detail_size {
            let nh = n_hi.get(x, y);
            let nb = n_base.get(x, y);
            let rh = r_hi.get(x, y);
            let rb = r_base.get(x, y);
            let ah = a_hi.get(x, y);
            let ab = a_base.get(x, y);

            // High-pass normal delta (amplified 1.4x so detail carries crisp relief).
            let dnx = ((f64::from(nh[0]) - f64::from(nb[0])) * 1.4 + 128.5).clamp(0.0, 255.0) as u8;
            let dny = ((f64::from(nh[1]) - f64::from(nb[1])) * 1.4 + 128.5).clamp(0.0, 255.0) as u8;
            // High-pass roughness modulation centered at 128 (0.5).
            let dr = ((f64::from(rh[0]) - f64::from(rb[0])) * 1.5 + 128.5).clamp(0.0, 255.0) as u8;
            // Micro-cavity AO (255 = flat, darker only inside fine pits/grooves).
            let da_delta = (f64::from(ah[0]) - f64::from(ab[0])).min(0.0);
            let da = (255.0 + da_delta * 1.2).clamp(160.0, 255.0) as u8;
            out.set(x, y, [dnx, dny, dr, da]);
        }
    }
    out
}

fn upsample_bilinear_wrap(src: &Image, dst_w: u32, dst_h: u32) -> Image {
    let mut out = Image::new(dst_w, dst_h);
    let sw = src.width as i32;
    let sh = src.height as i32;
    for y in 0..dst_h {
        let fy = (f64::from(y) + 0.5) * f64::from(src.height) / f64::from(dst_h) - 0.5;
        let y0 = fy.floor() as i32;
        let ty = fy - f64::from(y0);
        let wy0 = y0.rem_euclid(sh) as u32;
        let wy1 = (y0 + 1).rem_euclid(sh) as u32;
        for x in 0..dst_w {
            let fx = (f64::from(x) + 0.5) * f64::from(src.width) / f64::from(dst_w) - 0.5;
            let x0 = fx.floor() as i32;
            let tx = fx - f64::from(x0);
            let wx0 = x0.rem_euclid(sw) as u32;
            let wx1 = (x0 + 1).rem_euclid(sw) as u32;
            let p00 = src.get(wx0, wy0);
            let p10 = src.get(wx1, wy0);
            let p01 = src.get(wx0, wy1);
            let p11 = src.get(wx1, wy1);
            let mut px = [0u8; 4];
            for c in 0..4 {
                let top = f64::from(p00[c]) * (1.0 - tx) + f64::from(p10[c]) * tx;
                let bot = f64::from(p01[c]) * (1.0 - tx) + f64::from(p11[c]) * tx;
                px[c] = (top * (1.0 - ty) + bot * ty + 0.5).clamp(0.0, 255.0) as u8;
            }
            out.set(x, y, px);
        }
    }
    out
}

/// Generates a full power-of-two mip chain from `base` down to `4×4`
/// (index 0 = finest mip, last index = `4×4` coarsest mip).
pub(crate) fn build_mip_chain(base: &Image, srgb_rgb: bool, normal_xy: bool) -> Vec<Image> {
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
        mips.push(resize_image(prev, nw, nh, srgb_rgb, normal_xy));
    }
    mips
}

pub(crate) fn read_block_4x4(img: &Image, bx: u32, by: u32) -> [[u8; 4]; 16] {
    let mut block = [[0u8; 4]; 16];
    for py in 0..4 {
        let y = (by * 4 + py).min(img.height - 1);
        for px in 0..4 {
            let x = (bx * 4 + px).min(img.width - 1);
            block[(py * 4 + px) as usize] = img.get(x, y);
        }
    }
    block
}

/// Compresses an image with the selected [`GpuFormat`].
pub(crate) fn compress_image(img: &Image, format: GpuFormat) -> Vec<u8> {
    match format {
        GpuFormat::Bc3 => encode_bc3(img),
        GpuFormat::Etc2Rgba8 => encode_etc2_rgba8(img),
        GpuFormat::Astc4x4 => encode_astc_4x4(img),
    }
}

/// Encodes one material's mip chains (`albedo_height`, `packed_surface`,
/// and optional `detail`) into a single coarse-to-fine `.sbtex` v1 container
/// for `format`. Passing an empty `detail_mips` produces a 2-channel high-res
/// `.hi.sbtex` container (e.g. `1024` first, then `2048`).
pub(crate) fn encode_sbtex_bundle(
    albedo_mips: &[Image],
    surface_mips: &[Image],
    detail_mips: &[Image],
    format: GpuFormat,
) -> Result<Vec<u8>, String> {
    if albedo_mips.is_empty() || surface_mips.is_empty() {
        return Err("mip chains must be non-empty".into());
    }

    struct RawEntry {
        channel: u8,
        mip_level: u8,
        width: u16,
        height: u16,
        payload: Vec<u8>,
    }

    let mut entries = Vec::new();
    for (channel, chain) in [
        (ChannelSlot::AlbedoHeight as u8, albedo_mips),
        (ChannelSlot::PackedSurface as u8, surface_mips),
        (ChannelSlot::Detail as u8, detail_mips),
    ] {
        for (mip_idx, img) in chain.iter().enumerate() {
            entries.push(RawEntry {
                channel,
                mip_level: mip_idx as u8,
                width: img.width as u16,
                height: img.height as u16,
                payload: compress_image(img, format),
            });
        }
    }

    // Order strictly COARSE -> FINE so incremental HTTP streaming delivers
    // 4x4 .. 64x64 for all 3 maps first, then 128, 256, 512 (and for hi
    // containers, 1024 first then 2048).
    entries.sort_by_key(|e| (e.width.max(e.height), e.channel));

    let header_bytes = 32usize;
    let table_bytes = entries.len() * 16;
    let mut cursor = header_bytes + table_bytes;
    let mut offsets = Vec::with_capacity(entries.len());
    let mut coarse_end_offset = cursor as u32;
    for e in &entries {
        offsets.push(cursor as u32);
        cursor += e.payload.len();
        if u32::from(e.width.max(e.height)) <= COARSE_MAX_DIM {
            coarse_end_offset = cursor as u32;
        }
    }

    let base_w = albedo_mips.iter().map(|m| m.width).max().unwrap_or(0) as u16;
    let base_h = albedo_mips.iter().map(|m| m.height).max().unwrap_or(0) as u16;
    let (channel_count, detail_w, detail_h) = if detail_mips.is_empty() {
        (2u8, 0u16, 0u16)
    } else {
        (
            3u8,
            detail_mips[0].width as u16,
            detail_mips[0].height as u16,
        )
    };

    let mut out = Vec::with_capacity(cursor);
    out.extend_from_slice(&SBTEX_MAGIC);
    out.extend_from_slice(&SBTEX_VERSION.to_le_bytes());
    out.push(format as u8);
    out.push(channel_count);
    out.extend_from_slice(&base_w.to_le_bytes());
    out.extend_from_slice(&base_h.to_le_bytes());
    out.extend_from_slice(&detail_w.to_le_bytes());
    out.extend_from_slice(&detail_h.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(&coarse_end_offset.to_le_bytes());
    out.extend_from_slice(&0b11u32.to_le_bytes()); // bit0=albedo sRGB, bit1=packed NxyRAO

    for (e, &off) in entries.iter().zip(&offsets) {
        out.push(e.channel);
        out.push(e.mip_level);
        out.extend_from_slice(&e.width.to_le_bytes());
        out.extend_from_slice(&e.height.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&off.to_le_bytes());
        out.extend_from_slice(&(e.payload.len() as u32).to_le_bytes());
    }

    for e in &entries {
        out.extend_from_slice(&e.payload);
    }
    Ok(out)
}
