//! Binary encoding and decoding for `.sbmesh` version-1 files, including
//! optional LOD chains, lowest-LOD physics colliders, and catalog material tags.

use alloc::string::String;
use alloc::vec::Vec;

use simbiguity_math::Vec3;

use crate::trimesh::TriMesh;

use super::{
    Model, ModelLod, Part, PbrFactors, SbmeshError, FLAG_SURFACE, FLAG_TRANSMISSION, FLAG_U16,
    HEADER_BYTES, HEADER_FLAGS_KNOWN, HEADER_FLAG_CATALOG_MATERIALS, HEADER_FLAG_COLLIDER,
    HEADER_FLAG_LODS, MAGIC, MATERIAL_FLOATS, SURFACE_FLOATS, TRANSMISSION_FLOATS, VERSION,
    VERTEX_FLOATS,
};

/// Encodes `model` in the `.sbmesh` version-1 layout.
pub(super) fn encode_model(model: &Model) -> Vec<u8> {
    let mut header_flags = 0u32;
    if !model.lods.is_empty() {
        header_flags |= HEADER_FLAG_LODS;
    }
    if model.collider.is_some() {
        header_flags |= HEADER_FLAG_COLLIDER;
    }
    if model.catalog_materials.iter().any(|s| !s.is_empty()) {
        header_flags |= HEADER_FLAG_CATALOG_MATERIALS;
    }

    let mut out = Vec::new();
    out.extend_from_slice(&MAGIC);
    put_u32(&mut out, VERSION);
    put_u32(&mut out, model.parts.len() as u32);
    put_u32(&mut out, header_flags);
    for part in &model.parts {
        encode_part(&mut out, part);
    }
    if header_flags & HEADER_FLAG_LODS != 0 {
        put_u32(&mut out, model.lods.len() as u32);
        for lod in &model.lods {
            put_f32(&mut out, lod.below_pixels);
            put_f32(&mut out, lod.error_m);
            put_u32(&mut out, lod.parts.len() as u32);
            for part in &lod.parts {
                encode_part(&mut out, part);
            }
        }
    }
    if let Some(collider) = &model.collider {
        let col_part = Part {
            mesh: collider.clone(),
            factors: PbrFactors::default(),
        };
        encode_part(&mut out, &col_part);
    }
    if header_flags & HEADER_FLAG_CATALOG_MATERIALS != 0 {
        put_u32(&mut out, model.catalog_materials.len() as u32);
        for tag in &model.catalog_materials {
            let bytes = tag.as_bytes();
            put_u32(&mut out, bytes.len() as u32);
            out.extend_from_slice(bytes);
            let pad = (4 - (bytes.len() % 4)) % 4;
            out.resize(out.len() + pad, 0);
        }
    }
    out
}

/// Decodes a `.sbmesh` version-1 byte buffer into a validated [`Model`].
pub(super) fn decode_model(bytes: &[u8]) -> Result<Model, SbmeshError> {
    if bytes.len() < HEADER_BYTES {
        return Err(SbmeshError::MissingHeader);
    }
    let mut r = Reader { bytes, at: 0 };
    let (count, header_flags) = read_header(&mut r)?;
    let mut parts = Vec::new();
    for part in 0..count {
        parts.push(read_part(&mut r, part)?);
    }
    let lods = if header_flags & HEADER_FLAG_LODS != 0 {
        read_lods(&mut r, count)?
    } else {
        Vec::new()
    };
    let collider = if header_flags & HEADER_FLAG_COLLIDER != 0 {
        Some(read_part(&mut r, count + lods.len())?.mesh)
    } else {
        None
    };
    let catalog_materials = if header_flags & HEADER_FLAG_CATALOG_MATERIALS != 0 {
        read_catalog_materials(&mut r, count)?
    } else {
        Vec::new()
    };
    let left = bytes.len() - r.at;
    if left != 0 {
        return Err(SbmeshError::TrailingBytes(left));
    }
    Ok(Model {
        parts,
        lods,
        collider,
        catalog_materials,
    })
}

fn read_lods(r: &mut Reader<'_>, part_base: usize) -> Result<Vec<ModelLod>, SbmeshError> {
    let short = SbmeshError::Truncated { part: part_base };
    let lod_count = r.u32().ok_or(short)? as usize;
    if lod_count > 64 {
        return Err(short);
    }
    let mut lods = Vec::with_capacity(lod_count);
    for li in 0..lod_count {
        let below_pixels = r.f32().ok_or(short)?;
        let error_m = r.f32().ok_or(short)?;
        let lparts_n = r.u32().ok_or(short)? as usize;
        let mut lparts = Vec::with_capacity(lparts_n.min(1024));
        for pi in 0..lparts_n {
            lparts.push(read_part(r, part_base + li * 1024 + pi)?);
        }
        lods.push(ModelLod {
            below_pixels,
            error_m,
            parts: lparts,
        });
    }
    Ok(lods)
}

fn read_catalog_materials(
    r: &mut Reader<'_>,
    part_base: usize,
) -> Result<Vec<String>, SbmeshError> {
    let short = SbmeshError::Truncated { part: part_base };
    let tag_count = r.u32().ok_or(short)? as usize;
    if tag_count > 10_000 {
        return Err(short);
    }
    let mut tags = Vec::with_capacity(tag_count);
    for _ in 0..tag_count {
        let len = r.u32().ok_or(short)? as usize;
        if r.left() < len {
            return Err(short);
        }
        let slice = &r.bytes[r.at..r.at + len];
        r.at += len;
        let pad = (4 - (len % 4)) % 4;
        if r.left() < pad {
            return Err(short);
        }
        r.at += pad;
        let s = core::str::from_utf8(slice).map_err(|_| short)?;
        tags.push(String::from(s));
    }
    Ok(tags)
}

/// The flags word for a part: [`FLAG_SURFACE`] when every vertex has a UV
/// and tangent, [`FLAG_U16`] when every index fits in 16 bits.
pub fn part_flags(mesh: &TriMesh) -> u32 {
    let surface = if mesh.has_surface() { FLAG_SURFACE } else { 0 };
    let small = if mesh.vertex_count() <= 1 << 16 {
        FLAG_U16
    } else {
        0
    };
    surface | small
}

/// Appends one part (counts, flags, material, vertices, surface, indices).
fn encode_part(out: &mut Vec<u8>, part: &Part) {
    let m = &part.mesh;
    let tx = if part.factors.has_transmission() {
        FLAG_TRANSMISSION
    } else {
        0
    };
    let flags = part_flags(m) | tx;
    put_u32(out, m.vertex_count() as u32);
    put_u32(out, m.indices.len() as u32);
    put_u32(out, flags);
    for f in part.factors.floats() {
        put_f32(out, f);
    }
    if tx != 0 {
        for f in part.factors.transmission_floats() {
            put_f32(out, f);
        }
    }
    for (p, n) in m.positions.iter().zip(&m.normals) {
        for v in [p.x, p.y, p.z, n.x, n.y, n.z] {
            put_f32(out, v as f32);
        }
    }
    if flags & FLAG_SURFACE != 0 {
        for (uv, t) in m.uvs.iter().zip(&m.tangents) {
            for v in [uv[0], uv[1], t[0], t[1], t[2], t[3]] {
                put_f32(out, v as f32);
            }
        }
    }
    put_indices(out, &m.indices, flags & FLAG_U16 != 0);
}

/// Appends `indices` as `u16` (`small`, padded to a multiple of four
/// bytes) or `u32`.
fn put_indices(out: &mut Vec<u8>, indices: &[u32], small: bool) {
    if small {
        for &i in indices {
            out.extend_from_slice(&(i as u16).to_le_bytes());
        }
        if indices.len() % 2 == 1 {
            out.extend_from_slice(&[0, 0]);
        }
    } else {
        for &i in indices {
            put_u32(out, i);
        }
    }
}

/// Checks the 16-byte header (magic, version, part count, header flags) and
/// returns `(part_count, header_flags)`.
fn read_header(r: &mut Reader<'_>) -> Result<(usize, u32), SbmeshError> {
    let magic = r.take::<4>().ok_or(SbmeshError::MissingHeader)?;
    if magic != MAGIC {
        return Err(SbmeshError::BadMagic(magic));
    }
    let version = r.u32().ok_or(SbmeshError::MissingHeader)?;
    if version != VERSION {
        return Err(SbmeshError::UnsupportedVersion(version));
    }
    let count = r.u32().ok_or(SbmeshError::MissingHeader)? as usize;
    let flags = r.u32().ok_or(SbmeshError::MissingHeader)?;
    if flags & !HEADER_FLAGS_KNOWN != 0 {
        return Err(SbmeshError::BadHeaderFlags(flags));
    }
    Ok((count, flags))
}

/// Bytes a part's body takes after its 40-byte preamble (counts, flags,
/// material): `n` vertices, `k` indices, laid out as `flags` says. `None`
/// when the size overflows, which only a corrupt count can cause.
pub fn part_body_bytes(n: usize, k: usize, flags: u32) -> Option<usize> {
    let floats = n.checked_mul(VERTEX_FLOATS)?;
    let surface_floats = if flags & FLAG_SURFACE != 0 {
        n.checked_mul(SURFACE_FLOATS)?
    } else {
        0
    };
    let index_bytes = if flags & FLAG_U16 != 0 {
        k.checked_mul(2)? + (k % 2) * 2
    } else {
        k.checked_mul(4)?
    };
    floats
        .checked_add(surface_floats)?
        .checked_mul(4)?
        .checked_add(index_bytes)
}

fn read_part(r: &mut Reader<'_>, part: usize) -> Result<Part, SbmeshError> {
    let short = SbmeshError::Truncated { part };
    let vertices = r.u32().ok_or(short)?;
    let indices = r.u32().ok_or(short)?;
    let flags = r.u32().ok_or(short)?;
    if flags & !(FLAG_SURFACE | FLAG_U16 | FLAG_TRANSMISSION) != 0 {
        return Err(SbmeshError::BadFlags { part, flags });
    }
    if indices % 3 != 0 {
        return Err(SbmeshError::NotTriangles { part, indices });
    }
    let mut mat = [0.0f32; MATERIAL_FLOATS];
    for f in &mut mat {
        *f = r.f32().ok_or(short)?;
    }
    let mut factors = PbrFactors::from_floats(mat);
    if flags & FLAG_TRANSMISSION != 0 {
        let mut tx = [0.0f32; TRANSMISSION_FLOATS];
        for f in &mut tx {
            *f = r.f32().ok_or(short)?;
        }
        factors = factors.with_transmission_floats(tx);
    }
    let (n, k) = (vertices as usize, indices as usize);
    let need = part_body_bytes(n, k, flags).ok_or(short)?;
    if r.left() < need {
        return Err(short);
    }

    let mut mesh = TriMesh {
        materials: alloc::vec![0; k / 3],
        ..TriMesh::default()
    };
    read_vertices(r, n, &mut mesh).ok_or(short)?;
    if flags & FLAG_SURFACE != 0 {
        read_surface(r, n, &mut mesh).ok_or(short)?;
    }
    mesh.indices = read_indices(r, k, flags & FLAG_U16 != 0).ok_or(short)?;
    if let Some(&index) = mesh.indices.iter().find(|&&i| i >= vertices) {
        return Err(SbmeshError::IndexOutOfRange {
            part,
            index,
            vertices,
        });
    }
    Ok(Part { mesh, factors })
}

/// Reads `n` stored vertices (position, normal) into `mesh`.
fn read_vertices(r: &mut Reader<'_>, n: usize, mesh: &mut TriMesh) -> Option<()> {
    mesh.positions.reserve(n);
    mesh.normals.reserve(n);
    for _ in 0..n {
        let v = r.f64s::<VERTEX_FLOATS>()?;
        mesh.positions.push(Vec3::new(v[0], v[1], v[2]));
        mesh.normals.push(Vec3::new(v[3], v[4], v[5]));
    }
    Some(())
}

/// Reads `n` stored surface entries (UV, tangent) into `mesh`.
fn read_surface(r: &mut Reader<'_>, n: usize, mesh: &mut TriMesh) -> Option<()> {
    mesh.uvs.reserve(n);
    mesh.tangents.reserve(n);
    for _ in 0..n {
        let s = r.f64s::<SURFACE_FLOATS>()?;
        mesh.uvs.push([s[0], s[1]]);
        mesh.tangents.push([s[2], s[3], s[4], s[5]]);
    }
    Some(())
}

/// Reads `k` indices stored as `u16` (`small`, skipping the padding after
/// an odd count) or `u32`.
fn read_indices(r: &mut Reader<'_>, k: usize, small: bool) -> Option<Vec<u32>> {
    let mut out = Vec::with_capacity(k);
    for _ in 0..k {
        out.push(if small { u32::from(r.u16()?) } else { r.u32()? });
    }
    if small && k % 2 == 1 {
        r.u16()?;
    }
    Some(out)
}

fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn put_f32(out: &mut Vec<u8>, v: f32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// A cursor over little-endian bytes; every read is `None` past the end.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn left(&self) -> usize {
        self.bytes.len() - self.at
    }

    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let s = self.bytes.get(self.at..self.at + N)?;
        let mut a = [0u8; N];
        a.copy_from_slice(s);
        self.at += N;
        Some(a)
    }

    #[inline(never)]
    fn u16(&mut self) -> Option<u16> {
        self.take::<2>().map(u16::from_le_bytes)
    }

    #[inline(never)]
    fn u32(&mut self) -> Option<u32> {
        self.take::<4>().map(u32::from_le_bytes)
    }

    #[inline(never)]
    fn f32(&mut self) -> Option<f32> {
        self.take::<4>().map(f32::from_le_bytes)
    }

    /// `N` stored `f32`s, each widened exactly to `f64`.
    fn f64s<const N: usize>(&mut self) -> Option<[f64; N]> {
        let mut out = [0.0f64; N];
        for f in &mut out {
            *f = f64::from(self.f32()?);
        }
        Some(out)
    }
}
