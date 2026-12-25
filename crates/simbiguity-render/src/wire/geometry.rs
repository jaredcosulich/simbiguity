//! Meshes, scene nodes, and particle instances wire codec.

use alloc::vec::Vec;

use crate::mesh::Mesh;
use crate::scene::{Instances, LodLevel, MeshId, Node, Scene};

use super::codec::{read_f32_vec, read_u32_vec, BufReader, BufWriter};
use super::material::{read_material, write_material};
use super::WireError;

pub(crate) fn read_meshes(dec: &mut BufReader<'_>, scene: &mut Scene) -> Result<(), WireError> {
    let total = dec.u32()? as usize;
    let dyn_len = dec.u32()? as usize;
    scene.dynamic_meshes.clear();
    scene.dynamic_meshes.reserve(dyn_len);
    for _ in 0..dyn_len {
        scene.dynamic_meshes.push(MeshId(dec.u32()?));
    }
    if scene.meshes.len() < total {
        scene.meshes.resize_with(total, || Mesh {
            vertices: Vec::new(),
            indices: Vec::new(),
            surface: Vec::new(),
        });
    } else if scene.meshes.len() > total {
        scene.meshes.truncate(total);
    }
    let changed = dec.u32()? as usize;
    for _ in 0..changed {
        let idx = dec.u32()? as usize;
        let vertices = read_f32_vec(dec)?;
        let indices = read_u32_vec(dec)?;
        let surface = read_f32_vec(dec)?;
        let slot = scene
            .meshes
            .get_mut(idx)
            .ok_or(WireError::InvalidData("mesh index out of range"))?;
        *slot = Mesh {
            vertices,
            indices,
            surface,
        };
    }
    Ok(())
}

#[inline(never)]
pub(crate) fn write_nodes(enc: &mut BufWriter<'_>, nodes: &[Node]) {
    enc.u32(nodes.len() as u32);
    for n in nodes {
        enc.u32(n.mesh.0);
        enc.mat4(&n.transform);
        match &n.prev_transform {
            Some(prev) => {
                enc.u8(1);
                enc.mat4(prev);
            }
            None => enc.u8(0),
        }
        enc.f32(n.velocity_scale);
        write_material(enc, &n.material);
        enc.bool(n.visible);
        match n.pick {
            Some(p) => {
                enc.u8(1);
                enc.u32(p);
            }
            None => enc.u8(0),
        }
        enc.u32(n.lod.len() as u32);
        for l in &n.lod {
            enc.u32(l.mesh.0);
            enc.f64(l.below_pixels);
        }
        enc.bool(n.baked_lightmap);
    }
}

pub(crate) fn read_nodes(dec: &mut BufReader<'_>, scene: &mut Scene) -> Result<(), WireError> {
    let n_len = dec.u32()? as usize;
    scene.nodes.clear();
    scene.nodes.reserve(n_len);
    for _ in 0..n_len {
        let mesh = MeshId(dec.u32()?);
        let transform = dec.mat4()?;
        let prev_transform = match dec.u8()? {
            0 => None,
            1 => Some(dec.mat4()?),
            tag => {
                return Err(WireError::BadTag {
                    tag,
                    at: dec.pos.saturating_sub(1),
                })
            }
        };
        let velocity_scale = dec.f32()?;
        let material = read_material(dec)?;
        let visible = dec.bool()?;
        let pick = match dec.u8()? {
            0 => None,
            1 => Some(dec.u32()?),
            tag => {
                return Err(WireError::BadTag {
                    tag,
                    at: dec.pos.saturating_sub(1),
                })
            }
        };
        let lod_len = dec.u32()? as usize;
        let mut lod = Vec::with_capacity(lod_len);
        for _ in 0..lod_len {
            lod.push(LodLevel {
                mesh: MeshId(dec.u32()?),
                below_pixels: dec.f64()?,
            });
        }
        let baked_lightmap = dec.bool()?;
        scene.nodes.push(Node {
            mesh,
            transform,
            prev_transform,
            step_transforms: None,
            velocity_scale,
            material,
            visible,
            pick,
            lod,
            baked_lightmap,
            #[cfg(feature = "skinning")]
            bone_palette: None,
        });
    }
    Ok(())
}

#[inline(never)]
pub(crate) fn write_instances(enc: &mut BufWriter<'_>, instances: &[Instances]) {
    enc.u32(instances.len() as u32);
    for inst in instances {
        enc.u32(inst.mesh.0);
        write_material(enc, &inst.material);
        enc.f64(inst.scale);
        enc.u32(inst.offsets.len() as u32);
        for o in &inst.offsets {
            enc.vec3(*o);
        }
    }
}

pub(crate) fn read_instances(dec: &mut BufReader<'_>, scene: &mut Scene) -> Result<(), WireError> {
    let len = dec.u32()? as usize;
    scene.instances.clear();
    scene.instances.reserve(len);
    for _ in 0..len {
        let mesh = MeshId(dec.u32()?);
        let material = read_material(dec)?;
        let scale = dec.f64()?;
        let off_len = dec.u32()? as usize;
        let mut offsets = Vec::with_capacity(off_len);
        for _ in 0..off_len {
            offsets.push(dec.vec3()?);
        }
        scene.instances.push(Instances {
            mesh,
            material,
            scale,
            offsets,
        });
    }
    Ok(())
}
