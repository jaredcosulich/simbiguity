//! Low-level little-endian binary reader/writer and mesh hashing helpers for
//! the scene wire format.

use alloc::vec::Vec;

use simbiguity_math::{Mat4, Vec3};

use crate::frame::hash_f32_slice;
use crate::mesh::Mesh;
use crate::scene::{MeshId, Scene, TextureId};

use super::WireError;

pub(crate) fn fnv1a_bytes(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut chunks = bytes.chunks_exact(8);
    for chunk in &mut chunks {
        let word = u64::from_le_bytes([
            chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7],
        ]);
        h = (h ^ word).wrapping_mul(0x1000_0000_01b3);
    }
    for &b in chunks.remainder() {
        h = (h ^ u64::from(b)).wrapping_mul(0x1000_0000_01b3);
    }
    h
}

pub(crate) fn mesh_version_of(scene: &Scene, id: MeshId) -> u32 {
    #[cfg(feature = "shadow-cache")]
    {
        scene.mesh_version(id) as u32
    }
    #[cfg(not(feature = "shadow-cache"))]
    {
        let _ = (scene, id);
        0
    }
}

pub(crate) fn hash_mesh(mesh: &Mesh) -> u64 {
    let mut h = hash_f32_slice(&mesh.vertices);
    for &idx in &mesh.indices {
        h = (h ^ u64::from(idx)).wrapping_mul(0x1000_0000_01b3);
    }
    h ^= hash_f32_slice(&mesh.surface).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    h
}

pub(crate) struct BufWriter<'a> {
    pub(crate) buf: &'a mut Vec<u8>,
}

impl BufWriter<'_> {
    #[inline]
    pub(crate) fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    #[inline]
    pub(crate) fn bool(&mut self, v: bool) {
        self.u8(u8::from(v));
    }

    #[inline]
    pub(crate) fn u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub(crate) fn u64(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub(crate) fn i64(&mut self, v: i64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    #[inline]
    pub(crate) fn f32(&mut self, v: f32) {
        self.u32(v.to_bits());
    }

    #[inline]
    pub(crate) fn f64(&mut self, v: f64) {
        self.u64(v.to_bits());
    }

    #[inline]
    pub(crate) fn vec3(&mut self, v: Vec3) {
        self.f64(v.x);
        self.f64(v.y);
        self.f64(v.z);
    }

    #[inline]
    pub(crate) fn mat4(&mut self, m: &Mat4) {
        for &c in &m.m {
            self.f64(c);
        }
    }

    #[inline]
    pub(crate) fn opt_tex(&mut self, t: Option<TextureId>) {
        self.u32(t.map_or(u32::MAX, |id| id.0));
    }
}

pub(crate) struct BufReader<'a> {
    pub(crate) bytes: &'a [u8],
    pub(crate) pos: usize,
}

impl<'a> BufReader<'a> {
    #[inline]
    pub(crate) fn take(&mut self, n: usize) -> Result<&'a [u8], WireError> {
        let end = self.pos.checked_add(n).ok_or(WireError::Truncated)?;
        let slice = self.bytes.get(self.pos..end).ok_or(WireError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }

    #[inline]
    pub(crate) fn skip(&mut self, n: usize) -> Result<(), WireError> {
        let _ = self.take(n)?;
        Ok(())
    }

    #[inline]
    pub(crate) fn u8(&mut self) -> Result<u8, WireError> {
        Ok(self.take(1)?[0])
    }

    #[inline]
    pub(crate) fn bool(&mut self) -> Result<bool, WireError> {
        let b = self.u8()?;
        match b {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(WireError::BadTag {
                tag: b,
                at: self.pos.saturating_sub(1),
            }),
        }
    }

    #[inline]
    pub(crate) fn u32(&mut self) -> Result<u32, WireError> {
        let s = self.take(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    #[inline]
    pub(crate) fn u64(&mut self) -> Result<u64, WireError> {
        let s = self.take(8)?;
        Ok(u64::from_le_bytes([
            s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
        ]))
    }

    #[inline]
    pub(crate) fn i64(&mut self) -> Result<i64, WireError> {
        Ok(self.u64()? as i64)
    }

    #[inline]
    pub(crate) fn f32(&mut self) -> Result<f32, WireError> {
        Ok(f32::from_bits(self.u32()?))
    }

    #[inline]
    pub(crate) fn f64(&mut self) -> Result<f64, WireError> {
        Ok(f64::from_bits(self.u64()?))
    }

    #[inline]
    pub(crate) fn vec3(&mut self) -> Result<Vec3, WireError> {
        Ok(Vec3::new(self.f64()?, self.f64()?, self.f64()?))
    }

    #[inline]
    pub(crate) fn mat4(&mut self) -> Result<Mat4, WireError> {
        let mut m = [0.0f64; 16];
        for slot in &mut m {
            *slot = self.f64()?;
        }
        Ok(Mat4 { m })
    }

    #[inline]
    pub(crate) fn opt_tex(&mut self) -> Result<Option<TextureId>, WireError> {
        let raw = self.u32()?;
        Ok((raw != u32::MAX).then_some(TextureId(raw)))
    }
}

pub(crate) fn write_f32_slice(enc: &mut BufWriter<'_>, data: &[f32]) {
    enc.u32(data.len() as u32);
    enc.buf.reserve(data.len() * 4);
    for &v in data {
        enc.f32(v);
    }
}

pub(crate) fn read_f32_vec(dec: &mut BufReader<'_>) -> Result<Vec<f32>, WireError> {
    let n = dec.u32()? as usize;
    let raw = dec.take(
        n.checked_mul(4)
            .ok_or(WireError::InvalidData("f32 overflow"))?,
    )?;
    let mut out = Vec::with_capacity(n);
    for chunk in raw.chunks_exact(4) {
        out.push(f32::from_bits(u32::from_le_bytes([
            chunk[0], chunk[1], chunk[2], chunk[3],
        ])));
    }
    Ok(out)
}

pub(crate) fn write_u32_slice(enc: &mut BufWriter<'_>, data: &[u32]) {
    enc.u32(data.len() as u32);
    enc.buf.reserve(data.len() * 4);
    for &v in data {
        enc.u32(v);
    }
}

pub(crate) fn read_u32_vec(dec: &mut BufReader<'_>) -> Result<Vec<u32>, WireError> {
    let n = dec.u32()? as usize;
    let raw = dec.take(
        n.checked_mul(4)
            .ok_or(WireError::InvalidData("u32 overflow"))?,
    )?;
    let mut out = Vec::with_capacity(n);
    for chunk in raw.chunks_exact(4) {
        out.push(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    Ok(out)
}
