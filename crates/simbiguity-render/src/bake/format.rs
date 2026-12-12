//! Compact, deterministic binary format (`.sbbake`) for baked room lighting.
//!
//! Stores per-light lightmaps, per-light GGX-prefiltered reflection probes, and
//! per-light irradiance volumes using shared-exponent **RGB9E5** (`u32`, 4 bytes
//! per HDR RGB texel, matching OpenGL `GL_RGB9_E5`) plus deterministic
//! run-length compression over the `u32` word stream (collapsing empty gutter
//! texels and dark regions).

use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use crate::probes::ProbeGrid;

use super::codec::{
    decode_rgb9e5, encode_rgb9e5, pack_f16_pair, push_f32, push_f64, push_u32, push_u64, push_vec3,
    read_rle_u32, unpack_f16_pair, write_rle_u32, Reader,
};
use super::{BakedLight, MAX_BAKED_LIGHTS};

/// Four-byte file magic identifying a simbiguity baked-light asset (`"SBBK"`).
pub const BAKE_MAGIC: [u8; 4] = *b"SBBK";

/// Binary format version written and accepted by this crate.
pub const BAKE_VERSION: u32 = 1;

/// Errors returned when decoding or applying a [`BakedLight`] asset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BakeError {
    /// Leading magic bytes did not match [`BAKE_MAGIC`].
    BadMagic,
    /// Format version is not supported by this build.
    UnsupportedVersion(u32),
    /// Byte stream ended before all declared fields or texels were read.
    Truncated,
    /// Dimensions or probe counts were zero, mismatched, or overflowed.
    InvalidDimensions,
    /// Asset declared more lights than [`MAX_BAKED_LIGHTS`].
    TooManyLights(usize),
    /// Scene geometry hash did not match the hash stored in the bake asset.
    GeometryMismatch {
        /// Hash recorded inside the `.sbbake` header.
        expected: u64,
        /// Hash computed from the current scene.
        found: u64,
    },
}

impl fmt::Display for BakeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            BakeError::BadMagic => write!(f, "bad bake magic (expected SBBK)"),
            BakeError::UnsupportedVersion(v) => write!(f, "unsupported bake version {v}"),
            BakeError::Truncated => write!(f, "truncated bake asset"),
            BakeError::InvalidDimensions => write!(f, "invalid bake dimensions"),
            BakeError::TooManyLights(n) => {
                write!(f, "too many baked lights ({n}, max {MAX_BAKED_LIGHTS})")
            }
            BakeError::GeometryMismatch { expected, found } => {
                write!(
                    f,
                    "bake geometry mismatch (expected {expected:#x}, found {found:#x})"
                )
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for BakeError {}

/// Serialises `baked` into the deterministic `.sbbake` binary format.
pub(super) fn encode_baked(baked: &BakedLight) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&BAKE_MAGIC);
    push_u32(&mut out, BAKE_VERSION);
    push_u64(&mut out, baked.seed);
    push_u64(&mut out, baked.geometry_hash);
    push_u32(&mut out, baked.atlas_resolution);
    push_u32(&mut out, baked.atlas_padding);
    push_u32(&mut out, baked.light_count as u32);
    push_u32(&mut out, baked.lm_width);
    push_u32(&mut out, baked.lm_height);
    push_u32(&mut out, baked.refl_inner);
    push_u32(&mut out, baked.refl_mips);
    push_u32(&mut out, baked.refl_width);
    push_u32(&mut out, baked.refl_height);
    push_vec3(&mut out, baked.refl_pos);
    push_vec3(&mut out, baked.refl_box_min);
    push_vec3(&mut out, baked.refl_box_max);
    push_vec3(&mut out, baked.vol_grid.origin);
    push_vec3(&mut out, baked.vol_grid.spacing);
    push_u32(&mut out, baked.vol_grid.counts[0] as u32);
    push_u32(&mut out, baked.vol_grid.counts[1] as u32);
    push_u32(&mut out, baked.vol_grid.counts[2] as u32);
    push_f64(&mut out, baked.vol_normal_bias);
    push_u32(&mut out, baked.vol_width);
    push_u32(&mut out, baked.vol_height);

    for k in 0..baked.light_count {
        let dw = baked.default_weights.get(k).copied().unwrap_or([1.0; 3]);
        push_f32(&mut out, dw[0]);
        push_f32(&mut out, dw[1]);
        push_f32(&mut out, dw[2]);
        let ri = baked.ref_intensities.get(k).copied().unwrap_or(1.0);
        push_f64(&mut out, ri);
        let sky = u8::from(baked.is_sky_channel.get(k).copied().unwrap_or(false));
        out.push(sky);
    }

    // Lightmaps: RGB9E5 words across all layers.
    let lm_words: Vec<u32> = baked
        .lightmap_texels
        .chunks_exact(4)
        .map(|px| encode_rgb9e5([px[0], px[1], px[2]]))
        .collect();
    write_rle_u32(&mut out, &lm_words);

    // Reflection probes: RGB9E5 words across all layers.
    let refl_words: Vec<u32> = baked
        .refl_texels
        .chunks_exact(4)
        .map(|px| encode_rgb9e5([px[0], px[1], px[2]]))
        .collect();
    write_rle_u32(&mut out, &refl_words);

    // Volume irradiance (top half of every layer) + shared geometry distance
    // (bottom half of layer 0).
    let half_h = (baked.vol_height / 2) as usize;
    let vol_w = baked.vol_width as usize;
    let layer_texels = vol_w * (baked.vol_height as usize);
    let half_texels = vol_w * half_h;
    let mut vol_irrad_words = Vec::with_capacity(baked.light_count * half_texels);
    for k in 0..baked.light_count {
        let base = k * layer_texels * 4;
        for i in 0..half_texels {
            let o = base + i * 4;
            vol_irrad_words.push(encode_rgb9e5([
                baked.vol_texels[o],
                baked.vol_texels[o + 1],
                baked.vol_texels[o + 2],
            ]));
        }
    }
    write_rle_u32(&mut out, &vol_irrad_words);

    let mut vol_dist_words = Vec::with_capacity(half_texels);
    if baked.light_count > 0 && half_texels > 0 {
        let base = half_texels * 4;
        for i in 0..half_texels {
            let o = base + i * 4;
            vol_dist_words.push(pack_f16_pair(baked.vol_texels[o], baked.vol_texels[o + 1]));
        }
    }
    write_rle_u32(&mut out, &vol_dist_words);

    out
}

/// Decodes a `.sbbake` byte slice back into a [`BakedLight`].
pub(super) fn decode_baked(bytes: &[u8]) -> Result<BakedLight, BakeError> {
    let mut r = Reader::new(bytes);
    let magic = r.take(4)?;
    if magic != BAKE_MAGIC {
        return Err(BakeError::BadMagic);
    }
    let version = r.read_u32()?;
    if version != BAKE_VERSION {
        return Err(BakeError::UnsupportedVersion(version));
    }
    let seed = r.read_u64()?;
    let geometry_hash = r.read_u64()?;
    let atlas_resolution = r.read_u32()?;
    let atlas_padding = r.read_u32()?;
    let light_count = r.read_u32()? as usize;
    if light_count == 0 || light_count > MAX_BAKED_LIGHTS {
        return Err(BakeError::TooManyLights(light_count));
    }
    let lm_width = r.read_u32()?;
    let lm_height = r.read_u32()?;
    let refl_inner = r.read_u32()?;
    let refl_mips = r.read_u32()?;
    let refl_width = r.read_u32()?;
    let refl_height = r.read_u32()?;
    if lm_width == 0 || lm_height == 0 || refl_width == 0 || refl_height == 0 {
        return Err(BakeError::InvalidDimensions);
    }
    let refl_pos = r.read_vec3()?;
    let refl_box_min = r.read_vec3()?;
    let refl_box_max = r.read_vec3()?;
    let vol_origin = r.read_vec3()?;
    let vol_spacing = r.read_vec3()?;
    let vc0 = r.read_u32()? as usize;
    let vc1 = r.read_u32()? as usize;
    let vc2 = r.read_u32()? as usize;
    let vol_normal_bias = r.read_f64()?;
    let vol_width = r.read_u32()?;
    let vol_height = r.read_u32()?;
    if vol_width == 0 || vol_height < 2 || vol_height % 2 != 0 {
        return Err(BakeError::InvalidDimensions);
    }

    let mut default_weights = Vec::with_capacity(light_count);
    let mut ref_intensities = Vec::with_capacity(light_count);
    let mut is_sky_channel = Vec::with_capacity(light_count);
    for _ in 0..light_count {
        let w = [r.read_f32()?, r.read_f32()?, r.read_f32()?];
        let ri = r.read_f64()?;
        let sky = r.read_u8()? != 0;
        default_weights.push(w);
        ref_intensities.push(ri);
        is_sky_channel.push(sky);
    }

    let lm_count = light_count
        .checked_mul(lm_width as usize)
        .and_then(|v| v.checked_mul(lm_height as usize))
        .ok_or(BakeError::InvalidDimensions)?;
    let lm_words = read_rle_u32(&mut r, lm_count)?;
    let mut lightmap_texels = Vec::with_capacity(lm_count * 4);
    for w in lm_words {
        let rgb = decode_rgb9e5(w);
        lightmap_texels.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 1.0]);
    }

    let refl_count = light_count
        .checked_mul(refl_width as usize)
        .and_then(|v| v.checked_mul(refl_height as usize))
        .ok_or(BakeError::InvalidDimensions)?;
    let refl_words = read_rle_u32(&mut r, refl_count)?;
    let mut refl_texels = Vec::with_capacity(refl_count * 4);
    for w in refl_words {
        let rgb = decode_rgb9e5(w);
        refl_texels.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 1.0]);
    }

    let half_h = (vol_height / 2) as usize;
    let vol_w = vol_width as usize;
    let half_texels = vol_w
        .checked_mul(half_h)
        .ok_or(BakeError::InvalidDimensions)?;
    let layer_texels = vol_w
        .checked_mul(vol_height as usize)
        .ok_or(BakeError::InvalidDimensions)?;
    let total_irrad = light_count
        .checked_mul(half_texels)
        .ok_or(BakeError::InvalidDimensions)?;
    let vol_irrad_words = read_rle_u32(&mut r, total_irrad)?;
    let vol_dist_words = read_rle_u32(&mut r, half_texels)?;

    let mut vol_texels = vec![0.0f32; light_count * layer_texels * 4];
    for k in 0..light_count {
        let layer_base = k * layer_texels * 4;
        for i in 0..half_texels {
            let rgb = decode_rgb9e5(vol_irrad_words[k * half_texels + i]);
            let o = layer_base + i * 4;
            vol_texels[o] = rgb[0];
            vol_texels[o + 1] = rgb[1];
            vol_texels[o + 2] = rgb[2];
            vol_texels[o + 3] = 1.0;
        }
        // Store distance moments in bottom half of layer 0 (shared by all lights).
        if k == 0 {
            let dist_base = layer_base + half_texels * 4;
            for (i, &dw) in vol_dist_words.iter().enumerate() {
                let [mean, mean2] = unpack_f16_pair(dw);
                let o = dist_base + i * 4;
                vol_texels[o] = mean;
                vol_texels[o + 1] = mean2;
                vol_texels[o + 2] = 0.0;
                vol_texels[o + 3] = 1.0;
            }
        }
    }

    let weights = default_weights.clone();
    Ok(BakedLight {
        seed,
        geometry_hash,
        atlas_resolution,
        atlas_padding,
        light_count,
        lm_width,
        lm_height,
        lightmap_texels,
        refl_pos,
        refl_box_min,
        refl_box_max,
        refl_inner,
        refl_mips,
        refl_width,
        refl_height,
        refl_texels,
        vol_grid: ProbeGrid {
            origin: vol_origin,
            spacing: vol_spacing,
            counts: [vc0, vc1, vc2],
        },
        vol_normal_bias,
        vol_width,
        vol_height,
        vol_texels,
        weights,
        default_weights,
        ref_intensities,
        is_sky_channel,
        version: 1,
    })
}
