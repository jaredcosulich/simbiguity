//! Engine-side stateful delta writer ([`SceneWriter`]) for the scene wire format.

use alloc::vec::Vec;

use crate::scene::{MeshId, Scene};

use super::camera_globals::{write_camera, write_globals};
use super::codec::{
    fnv1a_bytes, hash_mesh, mesh_version_of, write_f32_slice, write_u32_slice, BufWriter,
};
use super::geometry::{write_instances, write_nodes};
use super::lights::write_lights;
use super::outdoor::{
    uniform_rgba_texel, write_atmosphere, write_sky_ibl_meta, write_terrain_meta,
};
use super::{
    WireCamera, WireError, SEC_ATMOSPHERE, SEC_CAMERA, SEC_GLOBALS, SEC_INSTANCES, SEC_LIGHTS,
    SEC_MESHES, SEC_NODES, SEC_SKY_IBL, SEC_TERRAIN, WIRE_MAGIC, WIRE_VERSION,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MeshSig {
    v_ptr: usize,
    v_len: usize,
    i_ptr: usize,
    i_len: usize,
    s_ptr: usize,
    s_len: usize,
    scene_version: u32,
    content_hash: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct SectionStamp {
    len: usize,
    hash: u64,
}

fn emit_delta_section(
    enc: &mut BufWriter<'_>,
    full: bool,
    stamp: &mut Option<SectionStamp>,
    write_fn: impl FnOnce(&mut BufWriter<'_>),
) -> bool {
    let start = enc.buf.len();
    write_fn(enc);
    let len = enc.buf.len() - start;
    let hash = fnv1a_bytes(&enc.buf[start..]);
    let next = SectionStamp { len, hash };
    if !full && *stamp == Some(next) {
        enc.buf.truncate(start);
        false
    } else {
        *stamp = Some(next);
        true
    }
}

fn check_supported_layers(scene: &Scene) -> Result<(), WireError> {
    if scene.ocean.is_some() {
        return Err(WireError::Unsupported("ocean"));
    }
    if scene.grass.is_some() {
        return Err(WireError::Unsupported("grass"));
    }
    if !scene.instance_sets.is_empty() {
        return Err(WireError::Unsupported("instance_sets"));
    }
    if scene.clouds.is_some() {
        return Err(WireError::Unsupported("clouds"));
    }
    if scene.probes.is_some() {
        return Err(WireError::Unsupported("probes"));
    }
    if scene.baked_light.is_some() {
        return Err(WireError::Unsupported("baked_light"));
    }
    if scene.motes.is_some() {
        return Err(WireError::Unsupported("motes"));
    }
    if !scene.ies_profiles.is_empty() {
        return Err(WireError::Unsupported("ies_profiles"));
    }
    #[cfg(feature = "reflection-probes")]
    if scene.reflection_probes.is_some() {
        return Err(WireError::Unsupported("reflection_probes"));
    }
    #[cfg(feature = "skinning")]
    if !scene.bone_palettes.is_empty() {
        return Err(WireError::Unsupported("skinning"));
    }
    #[cfg(feature = "surface-weather")]
    if scene.surface_weather.is_active() {
        return Err(WireError::Unsupported("surface_weather"));
    }
    #[cfg(feature = "texture-uploads")]
    if scene.upload_textures_in_frame {
        return Err(WireError::Unsupported("texture_uploads"));
    }
    Ok(())
}

/// Stateful encoder on the engine side that serializes a [`Scene`] and
/// [`WireCamera`] into delta-compressed wire frames, resending meshes, terrain
/// atlases, and sky IBL texels only when their content changes.
#[derive(Debug, Default, Clone)]
pub struct SceneWriter {
    initialized: bool,
    mesh_sigs: Vec<MeshSig>,
    dynamic_stamp: Option<SectionStamp>,
    globals_stamp: Option<SectionStamp>,
    lights_stamp: Option<SectionStamp>,
    nodes_stamp: Option<SectionStamp>,
    instances_stamp: Option<SectionStamp>,
    terrain_meta_stamp: Option<SectionStamp>,
    terrain_atlas_key: Option<(u64, usize)>,
    atmosphere_stamp: Option<SectionStamp>,
    sky_ibl_meta_stamp: Option<SectionStamp>,
    sky_ibl_texels_key: Option<(u64, usize)>,
}

impl SceneWriter {
    /// Creates a fresh writer; the first call to [`SceneWriter::write`] emits
    /// a full scene state, and subsequent calls emit only changed sections.
    pub fn new() -> SceneWriter {
        SceneWriter::default()
    }

    /// Resets tracked delta state so the next [`SceneWriter::write`] emits a
    /// complete snapshot of the scene.
    pub fn reset(&mut self) {
        *self = SceneWriter::default();
    }

    /// Encodes only the camera section when `scene_unchanged` is `true` and an
    /// initial snapshot has already been emitted; otherwise runs full delta
    /// encoding via [`Self::write`].
    ///
    /// Bridges that already maintain a monotonic scene revision counter can
    /// pass `scene_unchanged = (rev == last_rev)` to avoid hashing unchanged
    /// scene metadata on steady-state camera-orbit frames.
    pub fn write_if_scene_unchanged(
        &mut self,
        scene: &Scene,
        camera: &WireCamera,
        scene_unchanged: bool,
        out: &mut Vec<u8>,
    ) -> Result<usize, WireError> {
        if self.initialized && scene_unchanged {
            out.clear();
            let mut enc = BufWriter { buf: out };
            enc.u32(WIRE_MAGIC);
            enc.u32(WIRE_VERSION);
            enc.u32(SEC_CAMERA);
            write_camera(&mut enc, camera);
            return Ok(enc.buf.len());
        }
        self.write(scene, camera, out)
    }

    /// Encodes `scene` and `camera` into `out` (cleared first), returning the
    /// number of bytes written.
    ///
    /// Returns [`WireError::Unsupported`] if `scene` activates any layer not
    /// supported by [`WIRE_VERSION`].
    pub fn write(
        &mut self,
        scene: &Scene,
        camera: &WireCamera,
        out: &mut Vec<u8>,
    ) -> Result<usize, WireError> {
        check_supported_layers(scene)?;

        let full = !self.initialized;
        out.clear();

        let mut enc = BufWriter { buf: out };
        enc.u32(WIRE_MAGIC);
        enc.u32(WIRE_VERSION);
        let mask_pos = enc.buf.len();
        enc.u32(0);

        let mut mask: u32 = SEC_CAMERA;
        write_camera(&mut enc, camera);

        if emit_delta_section(&mut enc, full, &mut self.globals_stamp, |e| {
            write_globals(e, scene);
        }) {
            mask |= SEC_GLOBALS;
        }
        if emit_delta_section(&mut enc, full, &mut self.lights_stamp, |e| {
            write_lights(e, &scene.lights, &scene.shadows);
        }) {
            mask |= SEC_LIGHTS;
        }
        if self.write_meshes_section(&mut enc, scene, full) {
            mask |= SEC_MESHES;
        }
        if emit_delta_section(&mut enc, full, &mut self.nodes_stamp, |e| {
            write_nodes(e, &scene.nodes);
        }) {
            mask |= SEC_NODES;
        }
        if emit_delta_section(&mut enc, full, &mut self.instances_stamp, |e| {
            write_instances(e, &scene.instances);
        }) {
            mask |= SEC_INSTANCES;
        }
        if self.write_terrain_section(&mut enc, scene, full) {
            mask |= SEC_TERRAIN;
        }
        if emit_delta_section(&mut enc, full, &mut self.atmosphere_stamp, |e| {
            write_atmosphere(e, scene.atmosphere.as_ref());
        }) {
            mask |= SEC_ATMOSPHERE;
        }
        if self.write_sky_ibl_section(&mut enc, scene, full) {
            mask |= SEC_SKY_IBL;
        }

        let mask_bytes = mask.to_le_bytes();
        enc.buf[mask_pos..mask_pos + 4].copy_from_slice(&mask_bytes);
        self.initialized = true;
        Ok(enc.buf.len())
    }

    fn write_meshes_section(&mut self, enc: &mut BufWriter<'_>, scene: &Scene, full: bool) -> bool {
        let mut changed_meshes: Vec<(u32, MeshSig)> = Vec::new();
        for (idx, mesh) in scene.meshes.iter().enumerate() {
            let id = MeshId(idx as u32);
            let sv = mesh_version_of(scene, id);
            let is_dynamic = scene.dynamic_meshes.contains(&id);
            let prev = self.mesh_sigs.get(idx).copied();
            let fast_same = !full
                && !is_dynamic
                && prev.is_some_and(|p| {
                    p.v_ptr == mesh.vertices.as_ptr() as usize
                        && p.v_len == mesh.vertices.len()
                        && p.i_ptr == mesh.indices.as_ptr() as usize
                        && p.i_len == mesh.indices.len()
                        && p.s_ptr == mesh.surface.as_ptr() as usize
                        && p.s_len == mesh.surface.len()
                        && p.scene_version == sv
                });
            if fast_same {
                continue;
            }
            let sig = MeshSig {
                v_ptr: mesh.vertices.as_ptr() as usize,
                v_len: mesh.vertices.len(),
                i_ptr: mesh.indices.as_ptr() as usize,
                i_len: mesh.indices.len(),
                s_ptr: mesh.surface.as_ptr() as usize,
                s_len: mesh.surface.len(),
                scene_version: sv,
                content_hash: hash_mesh(mesh),
            };
            let content_same = !full
                && prev.is_some_and(|p| {
                    p.v_len == sig.v_len
                        && p.i_len == sig.i_len
                        && p.s_len == sig.s_len
                        && p.content_hash == sig.content_hash
                });
            if content_same {
                if let Some(slot) = self.mesh_sigs.get_mut(idx) {
                    *slot = sig;
                }
            } else {
                changed_meshes.push((idx as u32, sig));
            }
        }

        let mut dyn_h: u64 = 0xcbf2_9ce4_8422_2325;
        for id in &scene.dynamic_meshes {
            dyn_h = (dyn_h ^ u64::from(id.0)).wrapping_mul(0x1000_0000_01b3);
        }
        let dyn_stamp = SectionStamp {
            len: scene.dynamic_meshes.len(),
            hash: dyn_h,
        };
        let mesh_count_changed = self.mesh_sigs.len() != scene.meshes.len();
        let dyn_changed = self.dynamic_stamp != Some(dyn_stamp);
        if !(full || mesh_count_changed || dyn_changed || !changed_meshes.is_empty()) {
            return false;
        }

        enc.u32(scene.meshes.len() as u32);
        enc.u32(scene.dynamic_meshes.len() as u32);
        for id in &scene.dynamic_meshes {
            enc.u32(id.0);
        }
        enc.u32(changed_meshes.len() as u32);
        for &(idx, sig) in &changed_meshes {
            let mesh = &scene.meshes[idx as usize];
            enc.u32(idx);
            write_f32_slice(enc, &mesh.vertices);
            write_u32_slice(enc, &mesh.indices);
            write_f32_slice(enc, &mesh.surface);
            if (idx as usize) < self.mesh_sigs.len() {
                self.mesh_sigs[idx as usize] = sig;
            } else {
                self.mesh_sigs.push(sig);
            }
        }
        self.mesh_sigs.truncate(scene.meshes.len());
        self.dynamic_stamp = Some(dyn_stamp);
        true
    }

    fn write_terrain_section(
        &mut self,
        enc: &mut BufWriter<'_>,
        scene: &Scene,
        full: bool,
    ) -> bool {
        let next_atlas_key = scene
            .terrain
            .as_ref()
            .map(|t| (t.clipmap.version, t.clipmap.atlas_rgba.len()));
        let atlas_changed = full || self.terrain_atlas_key != next_atlas_key;
        let start = enc.buf.len();
        write_terrain_meta(enc, scene.terrain.as_ref());
        let meta_stamp = SectionStamp {
            len: enc.buf.len() - start,
            hash: fnv1a_bytes(&enc.buf[start..]),
        };
        let meta_changed = full || self.terrain_meta_stamp != Some(meta_stamp);
        if !meta_changed && !atlas_changed {
            enc.buf.truncate(start);
            return false;
        }
        if let Some(t) = scene.terrain.as_ref() {
            if atlas_changed {
                enc.u8(1);
                write_u32_slice(enc, &t.clipmap.atlas_rgba);
            } else {
                enc.u8(0);
            }
        }
        self.terrain_meta_stamp = Some(meta_stamp);
        self.terrain_atlas_key = next_atlas_key;
        true
    }

    fn write_sky_ibl_section(
        &mut self,
        enc: &mut BufWriter<'_>,
        scene: &Scene,
        full: bool,
    ) -> bool {
        let next_texels_key = scene.sky_ibl.as_ref().map(|s| (s.version, s.texels.len()));
        let texels_changed = full || self.sky_ibl_texels_key != next_texels_key;
        let start = enc.buf.len();
        write_sky_ibl_meta(enc, scene.sky_ibl.as_ref());
        let meta_stamp = SectionStamp {
            len: enc.buf.len() - start,
            hash: fnv1a_bytes(&enc.buf[start..]),
        };
        let meta_changed = full || self.sky_ibl_meta_stamp != Some(meta_stamp);
        if !meta_changed && !texels_changed {
            enc.buf.truncate(start);
            return false;
        }
        if let Some(s) = scene.sky_ibl.as_ref() {
            if !texels_changed {
                enc.u8(0);
            } else if let Some(u) = uniform_rgba_texel(&s.texels) {
                enc.u8(1);
                for c in u {
                    enc.f32(c);
                }
            } else {
                enc.u8(2);
                write_f32_slice(enc, &s.texels);
            }
        }
        self.sky_ibl_meta_stamp = Some(meta_stamp);
        self.sky_ibl_texels_key = next_texels_key;
        true
    }
}
