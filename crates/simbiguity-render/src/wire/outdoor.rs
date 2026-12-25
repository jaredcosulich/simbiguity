//! Outdoor scene layers wire codec: layered clipmap [`Terrain`],
//! [`Atmosphere`], and [`SkyIbl`] with uniform-texel run compression.

use alloc::vec::Vec;

use crate::clipmap::{Clipmap, ClipmapConfig, ClipmapLevel, RingIndexSlices, Terrain};
use crate::ibl::{Sh9, SkyIbl};
use crate::media::Atmosphere;
use crate::scene::{MeshId, Scene};

use super::codec::{read_f32_vec, read_u32_vec, BufReader, BufWriter};
use super::material::{read_material, write_material};
use super::WireError;

#[inline(never)]
pub(crate) fn write_terrain_meta(enc: &mut BufWriter<'_>, terrain: Option<&Terrain>) {
    let Some(t) = terrain else {
        enc.u8(0);
        return;
    };
    enc.u8(1);
    let c = &t.clipmap.config;
    enc.u32(c.grid_size as u32);
    enc.u32(c.levels as u32);
    enc.f64(c.base_spacing);
    enc.f64(c.min_height);
    enc.f64(c.max_height);

    enc.u32(t.clipmap.ring_slices.outer_count);
    for (first, count) in t.clipmap.ring_slices.trims {
        enc.u32(first);
        enc.u32(count);
    }
    enc.bool(t.clipmap.layered_splat);
    enc.u64(t.clipmap.version);

    enc.u32(t.clipmap.levels.len() as u32);
    for lv in &t.clipmap.levels {
        enc.u32(lv.level as u32);
        enc.f64(lv.spacing);
        enc.i64(lv.origin_gx);
        enc.i64(lv.origin_gz);
        enc.u8(lv.trim_dx);
        enc.u8(lv.trim_dz);
        enc.u32(lv.tile_size as u32);
    }

    enc.u32(t.center_mesh.0);
    enc.u32(t.ring_mesh.0);
    write_material(enc, &t.material);
    enc.f64(t.world_size);
    enc.bool(t.debug_rings);
    enc.bool(t.visible);
}

pub(crate) fn read_clipmap_config(dec: &mut BufReader<'_>) -> Result<ClipmapConfig, WireError> {
    Ok(ClipmapConfig {
        grid_size: dec.u32()? as usize,
        levels: dec.u32()? as usize,
        base_spacing: dec.f64()?,
        min_height: dec.f64()?,
        max_height: dec.f64()?,
    })
}

pub(crate) fn read_ring_slices(dec: &mut BufReader<'_>) -> Result<RingIndexSlices, WireError> {
    let outer_count = dec.u32()?;
    let mut trims = [(0u32, 0u32); 4];
    for slot in &mut trims {
        *slot = (dec.u32()?, dec.u32()?);
    }
    Ok(RingIndexSlices { outer_count, trims })
}

pub(crate) fn read_terrain(dec: &mut BufReader<'_>, scene: &mut Scene) -> Result<(), WireError> {
    let tag = dec.u8()?;
    match tag {
        0 => {
            scene.terrain = None;
            Ok(())
        }
        1 => {
            let config = read_clipmap_config(dec)?;
            let ring_slices = read_ring_slices(dec)?;
            let layered_splat = dec.bool()?;
            let version = dec.u64()?;
            let lv_len = dec.u32()? as usize;
            let mut levels = Vec::with_capacity(lv_len);
            for _ in 0..lv_len {
                levels.push(ClipmapLevel::from_wire(
                    dec.u32()? as usize,
                    dec.f64()?,
                    dec.i64()?,
                    dec.i64()?,
                    dec.u8()?,
                    dec.u8()?,
                    dec.u32()? as usize,
                ));
            }
            let center_mesh = MeshId(dec.u32()?);
            let ring_mesh = MeshId(dec.u32()?);
            let material = read_material(dec)?;
            let world_size = dec.f64()?;
            let debug_rings = dec.bool()?;
            let visible = dec.bool()?;
            let atlas_tag = dec.u8()?;
            let atlas_rgba = match atlas_tag {
                0 => scene
                    .terrain
                    .take()
                    .map(|prev| prev.clipmap.atlas_rgba)
                    .unwrap_or_default(),
                1 => read_u32_vec(dec)?,
                _ => {
                    return Err(WireError::BadTag {
                        tag: atlas_tag,
                        at: dec.pos.saturating_sub(1),
                    })
                }
            };
            let active_levels = levels.len();
            scene.terrain = Some(Terrain {
                clipmap: Clipmap {
                    config,
                    levels,
                    ring_slices,
                    atlas_rgba,
                    layered_splat,
                    active_levels,
                    version,
                },
                center_mesh,
                ring_mesh,
                material,
                world_size,
                debug_rings,
                visible,
            });
            Ok(())
        }
        _ => Err(WireError::BadTag {
            tag,
            at: dec.pos.saturating_sub(1),
        }),
    }
}

pub(crate) fn write_atmosphere(enc: &mut BufWriter<'_>, atmos: Option<&Atmosphere>) {
    let Some(a) = atmos else {
        enc.u8(0);
        return;
    };
    enc.u8(1);
    for c in a.rayleigh_beta {
        enc.f64(c);
    }
    for c in a.aerosol_beta {
        enc.f64(c);
    }
    enc.f64(a.rayleigh_scale_height);
    enc.f64(a.aerosol_scale_height);
    enc.f64(a.aerosol_g);
    enc.vec3(a.sun_direction);
    for c in a.sun_color {
        enc.f32(c);
    }
    enc.f64(a.sun_lux);
    for c in a.sky_color {
        enc.f32(c);
    }
    enc.f64(a.sky_nits);
    enc.f64(a.turbidity);
    enc.bool(a.enabled);
}

pub(crate) fn read_atmosphere(dec: &mut BufReader<'_>) -> Result<Option<Atmosphere>, WireError> {
    let tag = dec.u8()?;
    match tag {
        0 => Ok(None),
        1 => Ok(Some(Atmosphere {
            rayleigh_beta: [dec.f64()?, dec.f64()?, dec.f64()?],
            aerosol_beta: [dec.f64()?, dec.f64()?, dec.f64()?],
            rayleigh_scale_height: dec.f64()?,
            aerosol_scale_height: dec.f64()?,
            aerosol_g: dec.f64()?,
            sun_direction: dec.vec3()?,
            sun_color: [dec.f32()?, dec.f32()?, dec.f32()?],
            sun_lux: dec.f64()?,
            sky_color: [dec.f32()?, dec.f32()?, dec.f32()?],
            sky_nits: dec.f64()?,
            turbidity: dec.f64()?,
            enabled: dec.bool()?,
        })),
        _ => Err(WireError::BadTag {
            tag,
            at: dec.pos.saturating_sub(1),
        }),
    }
}

pub(crate) fn uniform_rgba_texel(texels: &[f32]) -> Option<[f32; 4]> {
    if texels.len() < 4 || texels.len() % 4 != 0 {
        return None;
    }
    let first = [
        texels[0].to_bits(),
        texels[1].to_bits(),
        texels[2].to_bits(),
        texels[3].to_bits(),
    ];
    for chunk in texels.chunks_exact(4).skip(1) {
        if chunk[0].to_bits() != first[0]
            || chunk[1].to_bits() != first[1]
            || chunk[2].to_bits() != first[2]
            || chunk[3].to_bits() != first[3]
        {
            return None;
        }
    }
    Some([texels[0], texels[1], texels[2], texels[3]])
}

#[inline(never)]
pub(crate) fn write_sky_ibl_meta(enc: &mut BufWriter<'_>, ibl: Option<&SkyIbl>) {
    let Some(s) = ibl else {
        enc.u8(0);
        return;
    };
    enc.u8(1);
    for band in s.sh.coeffs {
        for c in band {
            enc.f64(c);
        }
    }
    enc.u32(s.mip_count);
    enc.u32(s.tile_inner);
    enc.u32(s.tile_size);
    enc.u32(s.atlas_width);
    enc.u32(s.atlas_height);
    enc.bool(s.outdoor);
    enc.u64(s.version);
}

pub(crate) fn read_sky_ibl(dec: &mut BufReader<'_>, scene: &mut Scene) -> Result<(), WireError> {
    let tag = dec.u8()?;
    match tag {
        0 => {
            scene.sky_ibl = None;
            Ok(())
        }
        1 => {
            let mut coeffs = [[0.0f64; 3]; 9];
            for band in &mut coeffs {
                *band = [dec.f64()?, dec.f64()?, dec.f64()?];
            }
            let mip_count = dec.u32()?;
            let tile_inner = dec.u32()?;
            let tile_size = dec.u32()?;
            let atlas_width = dec.u32()?;
            let atlas_height = dec.u32()?;
            let outdoor = dec.bool()?;
            let version = dec.u64()?;
            let tex_tag = dec.u8()?;
            let texels = match tex_tag {
                0 => scene
                    .sky_ibl
                    .take()
                    .map(|prev| prev.texels)
                    .unwrap_or_default(),
                1 => {
                    let u = [dec.f32()?, dec.f32()?, dec.f32()?, dec.f32()?];
                    let count = (atlas_width as usize)
                        .checked_mul(atlas_height as usize)
                        .ok_or(WireError::InvalidData("sky_ibl atlas overflow"))?;
                    let mut v = Vec::with_capacity(count * 4);
                    for _ in 0..count {
                        v.extend_from_slice(&u);
                    }
                    v
                }
                2 => read_f32_vec(dec)?,
                _ => {
                    return Err(WireError::BadTag {
                        tag: tex_tag,
                        at: dec.pos.saturating_sub(1),
                    })
                }
            };
            scene.sky_ibl = Some(SkyIbl {
                sh: Sh9 { coeffs },
                mip_count,
                tile_inner,
                tile_size,
                atlas_width,
                atlas_height,
                texels,
                outdoor,
                version,
            });
            Ok(())
        }
        _ => Err(WireError::BadTag {
            tag,
            at: dec.pos.saturating_sub(1),
        }),
    }
}
