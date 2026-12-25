//! Host-side persistent [`SceneMirror`] and bulk-payload byte measurement.

use crate::scene::Scene;

use super::camera_globals::{read_camera, read_globals};
use super::codec::BufReader;
use super::geometry::{read_instances, read_meshes, read_nodes};
use super::lights::read_lights;
use super::material::read_material;
use super::outdoor::{
    read_atmosphere, read_clipmap_config, read_ring_slices, read_sky_ibl, read_terrain,
};
use super::{
    WireCamera, WireError, SEC_ALL_MASK, SEC_ATMOSPHERE, SEC_CAMERA, SEC_GLOBALS, SEC_INSTANCES,
    SEC_LIGHTS, SEC_MESHES, SEC_NODES, SEC_SKY_IBL, SEC_TERRAIN, WIRE_MAGIC, WIRE_VERSION,
};

fn read_header(dec: &mut BufReader<'_>) -> Result<u32, WireError> {
    let magic = dec.u32()?;
    if magic != WIRE_MAGIC {
        return Err(WireError::BadMagic(magic));
    }
    let version = dec.u32()?;
    if version != WIRE_VERSION {
        return Err(WireError::UnsupportedVersion(version));
    }
    let mask = dec.u32()?;
    if mask & !SEC_ALL_MASK != 0 {
        return Err(WireError::InvalidData("unknown section mask bits"));
    }
    Ok(mask)
}

/// Stateful host-side scene mirror updated from [`super::SceneWriter`] wire
/// frames and passed directly to [`crate::encode_frame`].
///
/// Unchanged meshes stay in place at their existing allocations so
/// [`crate::FrameBuf`]'s pointer-keyed mesh-bounds cache behaves identically
/// to direct encoding.
#[derive(Debug, Default, Clone)]
pub struct SceneMirror {
    scene: Scene,
    camera: WireCamera,
}

impl SceneMirror {
    /// Creates an empty mirror ready to receive wire frames.
    pub fn new() -> SceneMirror {
        SceneMirror::default()
    }

    /// Borrowed mirrored [`Scene`] ready for [`crate::encode_frame`].
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Borrowed mirrored [`WireCamera`] ready for [`crate::encode_frame`].
    pub fn camera(&self) -> &WireCamera {
        &self.camera
    }

    /// Applies one wire frame produced by [`super::SceneWriter::write`] onto
    /// the persistent mirrored [`Scene`] and [`WireCamera`].
    pub fn apply(&mut self, bytes: &[u8]) -> Result<(), WireError> {
        let mut dec = BufReader { bytes, pos: 0 };
        let mask = read_header(&mut dec)?;

        if mask & SEC_CAMERA != 0 {
            self.camera = read_camera(&mut dec)?;
        }
        if mask & SEC_GLOBALS != 0 {
            read_globals(&mut dec, &mut self.scene)?;
        }
        if mask & SEC_LIGHTS != 0 {
            read_lights(&mut dec, &mut self.scene)?;
        }
        if mask & SEC_MESHES != 0 {
            read_meshes(&mut dec, &mut self.scene)?;
        }
        if mask & SEC_NODES != 0 {
            read_nodes(&mut dec, &mut self.scene)?;
        }
        if mask & SEC_INSTANCES != 0 {
            read_instances(&mut dec, &mut self.scene)?;
        }
        if mask & SEC_TERRAIN != 0 {
            read_terrain(&mut dec, &mut self.scene)?;
        }
        if mask & SEC_ATMOSPHERE != 0 {
            self.scene.atmosphere = read_atmosphere(&mut dec)?;
        }
        if mask & SEC_SKY_IBL != 0 {
            read_sky_ibl(&mut dec, &mut self.scene)?;
        }
        if dec.pos != bytes.len() {
            return Err(WireError::InvalidData("trailing bytes in wire frame"));
        }
        Ok(())
    }
}

fn count_meshes_payload(dec: &mut BufReader<'_>) -> Result<usize, WireError> {
    let _total = dec.u32()?;
    let dyn_len = dec.u32()? as usize;
    for _ in 0..dyn_len {
        let _ = dec.u32()?;
    }
    let changed = dec.u32()? as usize;
    let mut bytes = 0usize;
    for _ in 0..changed {
        let _idx = dec.u32()?;
        let v_len = dec.u32()? as usize;
        dec.skip(
            v_len
                .checked_mul(4)
                .ok_or(WireError::InvalidData("mesh overflow"))?,
        )?;
        let i_len = dec.u32()? as usize;
        dec.skip(
            i_len
                .checked_mul(4)
                .ok_or(WireError::InvalidData("mesh overflow"))?,
        )?;
        let s_len = dec.u32()? as usize;
        dec.skip(
            s_len
                .checked_mul(4)
                .ok_or(WireError::InvalidData("mesh overflow"))?,
        )?;
        bytes += (v_len + i_len + s_len) * 4;
    }
    Ok(bytes)
}

fn count_terrain_payload(dec: &mut BufReader<'_>) -> Result<usize, WireError> {
    let present = dec.u8()?;
    match present {
        0 => Ok(0),
        1 => {
            let _cfg = read_clipmap_config(dec)?;
            let _slices = read_ring_slices(dec)?;
            let _layered = dec.bool()?;
            let _ver = dec.u64()?;
            let lv_len = dec.u32()? as usize;
            for _ in 0..lv_len {
                let _ = (
                    dec.u32()?,
                    dec.f64()?,
                    dec.i64()?,
                    dec.i64()?,
                    dec.u8()?,
                    dec.u8()?,
                    dec.u32()?,
                );
            }
            let _center = dec.u32()?;
            let _ring = dec.u32()?;
            let _mat = read_material(dec)?;
            let _ws = dec.f64()?;
            let _dbg = dec.bool()?;
            let _vis = dec.bool()?;
            match dec.u8()? {
                0 => Ok(0),
                1 => {
                    let n = dec.u32()? as usize;
                    let nb = n
                        .checked_mul(4)
                        .ok_or(WireError::InvalidData("atlas overflow"))?;
                    dec.skip(nb)?;
                    Ok(nb)
                }
                tag => Err(WireError::BadTag {
                    tag,
                    at: dec.pos.saturating_sub(1),
                }),
            }
        }
        tag => Err(WireError::BadTag {
            tag,
            at: dec.pos.saturating_sub(1),
        }),
    }
}

fn count_sky_ibl_payload(dec: &mut BufReader<'_>) -> Result<usize, WireError> {
    let present = dec.u8()?;
    match present {
        0 => Ok(0),
        1 => {
            for _ in 0..9 {
                let _ = (dec.f64()?, dec.f64()?, dec.f64()?);
            }
            let _ = (
                dec.u32()?,
                dec.u32()?,
                dec.u32()?,
                dec.u32()?,
                dec.u32()?,
                dec.bool()?,
                dec.u64()?,
            );
            match dec.u8()? {
                0 => Ok(0),
                1 => {
                    dec.skip(16)?;
                    Ok(16)
                }
                2 => {
                    let n = dec.u32()? as usize;
                    let nb = n
                        .checked_mul(4)
                        .ok_or(WireError::InvalidData("ibl overflow"))?;
                    dec.skip(nb)?;
                    Ok(nb)
                }
                tag => Err(WireError::BadTag {
                    tag,
                    at: dec.pos.saturating_sub(1),
                }),
            }
        }
        tag => Err(WireError::BadTag {
            tag,
            at: dec.pos.saturating_sub(1),
        }),
    }
}

/// Counts total mesh, terrain-atlas, and sky-IBL bulk asset payload bytes
/// carried inside a single wire frame.
///
/// Used by tests to verify that a camera-only frame transmits `0` bulk asset
/// bytes.
pub fn wire_asset_payload_bytes(bytes: &[u8]) -> Result<usize, WireError> {
    let mut dec = BufReader { bytes, pos: 0 };
    let mask = read_header(&mut dec)?;
    let mut payload_bytes = 0usize;
    let mut scratch = Scene::new();

    if mask & SEC_CAMERA != 0 {
        let _ = read_camera(&mut dec)?;
    }
    if mask & SEC_GLOBALS != 0 {
        read_globals(&mut dec, &mut scratch)?;
    }
    if mask & SEC_LIGHTS != 0 {
        read_lights(&mut dec, &mut scratch)?;
    }
    if mask & SEC_MESHES != 0 {
        payload_bytes += count_meshes_payload(&mut dec)?;
    }
    if mask & SEC_NODES != 0 {
        read_nodes(&mut dec, &mut scratch)?;
    }
    if mask & SEC_INSTANCES != 0 {
        read_instances(&mut dec, &mut scratch)?;
    }
    if mask & SEC_TERRAIN != 0 {
        payload_bytes += count_terrain_payload(&mut dec)?;
    }
    if mask & SEC_ATMOSPHERE != 0 {
        let _ = read_atmosphere(&mut dec)?;
    }
    if mask & SEC_SKY_IBL != 0 {
        payload_bytes += count_sky_ibl_payload(&mut dec)?;
    }
    Ok(payload_bytes)
}
