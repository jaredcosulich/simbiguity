//! `.sbmesh`: the compact binary model file, read into [`TriMesh`]es.
//!
//! Artists model in Blender and export glTF binary (`.glb`). Parsing glTF
//! means JSON, accessors, buffer views and a scene graph: too much to ship
//! to every page. So the import happens **offline**
//! (`cargo run -p xtask -- import-mesh chair.glb chair.sbmesh`): the xtask
//! flattens the scene graph, bakes every node transform into the vertices,
//! and writes the result here as plain arrays. At runtime a reader only has
//! to check a header and copy numbers.
//!
//! The format lives in this crate, not the renderer, so that physics and
//! acoustics can read the **same file** the renderer draws: one room,
//! loaded once.
//!
//! ## Layout (version 1)
//!
//! Everything is **little-endian**, the byte order of x86, ARM and WASM, so
//! a reader on any of them can copy the arrays straight out.
//!
//! ```text
//! header   16 bytes
//!   0  magic        4 bytes  "SBMS"
//!   4  version      u32      1
//!   8  part count   u32
//!  12  reserved     u32      0
//! each part
//!      vertex count u32
//!      index count  u32      a multiple of 3 (triangles)
//!      flags        u32      bit 0: has UVs + tangents; bit 1: u16 indices
//!      material     7 × f32  r, g, b, alpha, roughness, metallic, emissive
//!      vertices     6 × f32 per vertex   position, normal
//!      surface      6 × f32 per vertex   u, v, tangent xyz, sign (bit 0 only)
//!      indices      u16 or u32 per index; u16 lists of odd length get two
//!                   zero bytes of padding so the next part stays 4-aligned
//! ```
//!
//! A **part** is one mesh with one material: a chair with a wooden seat
//! and brass legs is two parts. Indices are stored as `u16` whenever every
//! vertex number fits (up to 65 536 vertices), which halves their size for
//! any ordinary piece of furniture.
//!
//! Numbers are stored as `f32` and read into `f64`; every `f32` is exactly
//! an `f64`, so writing a decoded model back gives the very same bytes.
//!
//! The decoder trusts nothing: a wrong magic, an unknown version, unknown
//! flag bits, an index that points past the vertices, a short file and
//! leftover bytes are each a distinct [`SbmeshError`], never a panic.

use alloc::string::String;
use alloc::vec::Vec;

use simbiguity_math::Vec3;

use crate::trimesh::TriMesh;

/// The first four bytes of every `.sbmesh` file.
pub const MAGIC: [u8; 4] = *b"SBMS";

/// The layout version this module reads and writes.
pub const VERSION: u32 = 1;

/// Bytes in the file header.
pub const HEADER_BYTES: usize = 16;

/// Flag bit: the part carries UVs and tangents.
pub const FLAG_SURFACE: u32 = 1;

/// Flag bit: the part's indices are stored as `u16`.
pub const FLAG_U16: u32 = 2;

/// Flag bit: the part carries six extra material floats after the base seven
/// for optical transmission (`transmission`, `ior`, `attenuation_color[0..3]`,
/// `attenuation_distance`).
pub const FLAG_TRANSMISSION: u32 = 8;

/// `f32`s in a stored material.
pub const MATERIAL_FLOATS: usize = 7;

/// Extra `f32`s stored when [`FLAG_TRANSMISSION`] is set.
pub const TRANSMISSION_FLOATS: usize = 6;

/// `f32`s per stored vertex: position then normal.
pub const VERTEX_FLOATS: usize = 6;

/// `f32`s per stored surface entry: UV then tangent (`xyz`, sign).
pub const SURFACE_FLOATS: usize = 6;

/// The physically based material factors of one part: the subset of a
/// glTF `pbrMetallicRoughness` material (plus `KHR_materials_transmission`,
/// `KHR_materials_ior` and `KHR_materials_volume`) that survives without textures.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PbrFactors {
    /// Linear RGB base colour, `0..=1` (glTF `baseColorFactor`).
    pub color: [f32; 3],
    /// Opacity, `0..=1` (the fourth `baseColorFactor` component).
    pub alpha: f32,
    /// Perceptual roughness, `0..=1` (glTF `roughnessFactor`).
    pub roughness: f32,
    /// Metalness, `0..=1` (glTF `metallicFactor`).
    pub metallic: f32,
    /// Self-illumination strength (the brightest `emissiveFactor` channel).
    pub emissive: f32,
    /// Optical transmission factor, `0..=1` (`KHR_materials_transmission`).
    pub transmission: f32,
    /// Index of refraction (`KHR_materials_ior`, default `1.5`).
    pub ior: f32,
    /// Linear RGB volumetric attenuation colour (`KHR_materials_volume`).
    pub attenuation_color: [f32; 3],
    /// Reference distance in metres (`KHR_materials_volume`, default `∞`).
    pub attenuation_distance: f32,
}

impl Default for PbrFactors {
    /// glTF's default material: white, fully rough, fully metallic. (The
    /// specification really does default `metallicFactor` to 1.)
    fn default() -> PbrFactors {
        PbrFactors {
            color: [1.0, 1.0, 1.0],
            alpha: 1.0,
            roughness: 1.0,
            metallic: 1.0,
            emissive: 0.0,
            transmission: 0.0,
            ior: 1.5,
            attenuation_color: [1.0, 1.0, 1.0],
            attenuation_distance: f32::INFINITY,
        }
    }
}

impl PbrFactors {
    /// The factors from the seven stored floats, in file order: r, g, b,
    /// alpha, roughness, metallic, emissive. The inverse of
    /// [`PbrFactors::floats`].
    pub fn from_floats(f: [f32; MATERIAL_FLOATS]) -> PbrFactors {
        PbrFactors {
            color: [f[0], f[1], f[2]],
            alpha: f[3],
            roughness: f[4],
            metallic: f[5],
            emissive: f[6],
            transmission: 0.0,
            ior: 1.5,
            attenuation_color: [1.0, 1.0, 1.0],
            attenuation_distance: f32::INFINITY,
        }
    }

    /// `true` when any transmission, non-default IOR, or volume attenuation
    /// field differs from the opaque defaults.
    pub fn has_transmission(&self) -> bool {
        self.transmission > 0.0
            || self.ior != 1.5
            || self.attenuation_color != [1.0, 1.0, 1.0]
            || self.attenuation_distance.is_finite()
    }

    /// The six transmission/volume floats stored when [`FLAG_TRANSMISSION`] is set.
    pub fn transmission_floats(&self) -> [f32; TRANSMISSION_FLOATS] {
        let [ar, ag, ab] = self.attenuation_color;
        [
            self.transmission,
            self.ior,
            ar,
            ag,
            ab,
            self.attenuation_distance,
        ]
    }

    /// Applies the six stored transmission/volume floats onto `self`.
    pub fn with_transmission_floats(mut self, t: [f32; TRANSMISSION_FLOATS]) -> PbrFactors {
        self.transmission = t[0];
        self.ior = t[1];
        self.attenuation_color = [t[2], t[3], t[4]];
        self.attenuation_distance = t[5];
        self
    }

    /// The seven floats stored in the file, in file order.
    pub fn floats(&self) -> [f32; MATERIAL_FLOATS] {
        let [r, g, b] = self.color;
        [
            r,
            g,
            b,
            self.alpha,
            self.roughness,
            self.metallic,
            self.emissive,
        ]
    }
}

/// One mesh and the material factors it is drawn with.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Part {
    /// The triangles, already in model space (node transforms baked in).
    pub mesh: TriMesh,
    /// How the surface reflects light.
    pub factors: PbrFactors,
}

/// An imported model: every part of one `.sbmesh` file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Model {
    /// The parts, in file order.
    pub parts: Vec<Part>,
}

/// Why bytes could not be read as an `.sbmesh` model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SbmeshError {
    /// Shorter than the 16-byte header.
    MissingHeader,
    /// The first four bytes are not `SBMS`: probably not an `.sbmesh` at all
    /// (a `.glb` starts with `glTF`).
    BadMagic([u8; 4]),
    /// A version this decoder does not know.
    UnsupportedVersion(u32),
    /// The file ends inside part `part`.
    Truncated {
        /// Zero-based part number.
        part: usize,
    },
    /// Part `part` sets flag bits this version does not define.
    BadFlags {
        /// Zero-based part number.
        part: usize,
        /// The flags word.
        flags: u32,
    },
    /// Part `part`'s index count is not a multiple of three.
    NotTriangles {
        /// Zero-based part number.
        part: usize,
        /// The index count.
        indices: u32,
    },
    /// Part `part` has an index `index` but only `vertices` vertices.
    IndexOutOfRange {
        /// Zero-based part number.
        part: usize,
        /// The offending index.
        index: u32,
        /// The part's vertex count.
        vertices: u32,
    },
    /// Bytes left over after the last part.
    TrailingBytes(usize),
}

impl SbmeshError {
    /// A sentence a learner can read on the demo page.
    pub fn message(&self) -> String {
        use alloc::format;
        match *self {
            SbmeshError::MissingHeader => {
                String::from("the file is shorter than the 16-byte .sbmesh header")
            }
            SbmeshError::BadMagic(m) => format!(
                "not an .sbmesh file: it starts with bytes {:02x} {:02x} {:02x} {:02x}, not \"SBMS\"",
                m[0], m[1], m[2], m[3]
            ),
            SbmeshError::UnsupportedVersion(v) => {
                format!(
                    ".sbmesh version {v} is not supported (this reader knows version {VERSION})"
                )
            }
            SbmeshError::Truncated { part } => {
                format!("the file ends early, inside part {part}")
            }
            SbmeshError::BadFlags { part, flags } => {
                format!("part {part} has unknown flags {flags:#x}")
            }
            SbmeshError::NotTriangles { part, indices } => {
                format!("part {part} has {indices} indices, which is not whole triangles")
            }
            SbmeshError::IndexOutOfRange {
                part,
                index,
                vertices,
            } => format!("part {part} refers to vertex {index} but has only {vertices}"),
            SbmeshError::TrailingBytes(n) => {
                format!("{n} unexpected bytes after the last part")
            }
        }
    }
}

impl core::fmt::Display for SbmeshError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.message())
    }
}

#[cfg(feature = "std")]
impl std::error::Error for SbmeshError {}

impl Model {
    /// Every part joined into one mesh, part `k`'s triangles in material
    /// slot `k`: what a physics collider or a room's acoustics wants.
    pub fn merged(&self) -> TriMesh {
        let mut out = TriMesh::default();
        for (k, part) in self.parts.iter().enumerate() {
            let start = out.materials.len();
            out.append(&part.mesh);
            out.materials[start..].fill(k as u16);
        }
        out
    }

    /// Writes the model in the version-1 layout described above. A part
    /// without a UV and tangent for every vertex is written without them.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&MAGIC);
        put_u32(&mut out, VERSION);
        put_u32(&mut out, self.parts.len() as u32);
        put_u32(&mut out, 0);
        for part in &self.parts {
            encode_part(&mut out, part);
        }
        out
    }

    /// Reads a model written by [`Model::encode`] (or by any tool following
    /// the layout above).
    pub fn decode(bytes: &[u8]) -> Result<Model, SbmeshError> {
        if bytes.len() < HEADER_BYTES {
            return Err(SbmeshError::MissingHeader);
        }
        let mut r = Reader { bytes, at: 0 };
        let count = read_header(&mut r)?;
        let mut parts = Vec::new();
        for part in 0..count {
            parts.push(read_part(&mut r, part)?);
        }
        let left = bytes.len() - r.at;
        if left != 0 {
            return Err(SbmeshError::TrailingBytes(left));
        }
        Ok(Model { parts })
    }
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

/// Checks the 16-byte header (magic, version, reserved word) and returns
/// the part count.
fn read_header(r: &mut Reader<'_>) -> Result<usize, SbmeshError> {
    let magic = r.take::<4>().ok_or(SbmeshError::MissingHeader)?;
    if magic != MAGIC {
        return Err(SbmeshError::BadMagic(magic));
    }
    let version = r.u32().ok_or(SbmeshError::MissingHeader)?;
    if version != VERSION {
        return Err(SbmeshError::UnsupportedVersion(version));
    }
    let count = r.u32().ok_or(SbmeshError::MissingHeader)? as usize;
    r.u32().ok_or(SbmeshError::MissingHeader)?;
    Ok(count)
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
    // Check the whole part fits before allocating, so a corrupt count can
    // never ask for gigabytes.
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

    fn u16(&mut self) -> Option<u16> {
        self.take::<2>().map(u16::from_le_bytes)
    }

    fn u32(&mut self) -> Option<u32> {
        self.take::<4>().map(u32::from_le_bytes)
    }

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

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// A part whose numbers are all exact in `f32`, so a round trip must
    /// give back exactly the same mesh.
    fn exact_part() -> Part {
        Part {
            mesh: TriMesh::cuboid(Vec3::new(2.0, 1.0, 4.0)),
            factors: PbrFactors {
                color: [0.5, 0.25, 1.0],
                alpha: 1.0,
                roughness: 0.75,
                metallic: 0.0,
                emissive: 0.0,
                ..PbrFactors::default()
            },
        }
    }

    /// Writing a model and reading it back gives the same parts, with
    /// UVs and tangents, when every number fits in `f32` exactly.
    #[test]
    fn sbmesh_round_trips_a_trimesh() {
        let model = Model {
            parts: vec![exact_part(), exact_part()],
        };
        let back = Model::decode(&model.encode()).unwrap();
        assert_eq!(back, model);
        assert!(back.parts[0].mesh.has_surface());
    }

    /// Material factors are stored as seven floats in file order;
    /// `from_floats` undoes `floats`.
    #[test]
    fn material_floats_round_trip() {
        let f = exact_part().factors;
        assert_eq!(f.floats(), [0.5, 0.25, 1.0, 1.0, 0.75, 0.0, 0.0]);
        assert_eq!(PbrFactors::from_floats(f.floats()), f);
    }

    /// A textured box gets both flags; an untextured mesh with more than
    /// 65 536 vertices gets neither.
    #[test]
    fn part_flags_say_what_is_stored() {
        let cube = TriMesh::cuboid(Vec3::new(1.0, 1.0, 1.0));
        assert_eq!(part_flags(&cube), FLAG_SURFACE | FLAG_U16);
        let big = TriMesh {
            positions: vec![Vec3::ZERO; 70_000],
            normals: vec![Vec3::Y; 70_000],
            ..TriMesh::default()
        };
        assert_eq!(part_flags(&big), 0);
    }

    /// One textured triangle: 3 vertices × (6 + 6) floats × 4 bytes = 144,
    /// plus 3 u16 indices (6 bytes) padded to 8: 152 bytes of body. A
    /// count that would overflow memory sizes is `None`, not a panic.
    #[test]
    fn part_body_bytes_worked_example() {
        assert_eq!(part_body_bytes(3, 3, FLAG_SURFACE | FLAG_U16), Some(152));
        assert_eq!(part_body_bytes(3, 3, 0), Some(72 + 12));
        assert_eq!(part_body_bytes(usize::MAX, 3, 0), None);
    }

    /// Merging gives part `k` material slot `k`, so acoustics can tell the
    /// wooden seat from the brass legs.
    #[test]
    fn merged_puts_each_part_in_its_own_slot() {
        let model = Model {
            parts: vec![exact_part(), exact_part(), exact_part()],
        };
        let m = model.merged();
        assert_eq!(m.triangle_count(), 36);
        assert_eq!(&m.materials[..12], &[0; 12]);
        assert_eq!(&m.materials[24..], &[2; 12]);
        assert_eq!(m.validate(), Ok(()));
    }

    /// A `.glb` file (which starts "glTF") is refused by its magic, and a
    /// version-2 file by its version, before anything else is read.
    #[test]
    fn header_is_checked_first() {
        let mut bytes = Model::default().encode();
        assert_eq!(Model::decode(&bytes), Ok(Model::default()));
        bytes[..4].copy_from_slice(b"glTF");
        assert_eq!(Model::decode(&bytes), Err(SbmeshError::BadMagic(*b"glTF")));
        let mut v2 = Model::default().encode();
        v2[4] = 2;
        assert_eq!(Model::decode(&v2), Err(SbmeshError::UnsupportedVersion(2)));
    }

    /// An index past the vertex count is named with its part, value and
    /// the part's vertex count.
    #[test]
    fn out_of_range_index_is_named() {
        let mut part = exact_part();
        part.mesh.indices[5] = 99;
        let bytes = Model { parts: vec![part] }.encode();
        assert_eq!(
            Model::decode(&bytes),
            Err(SbmeshError::IndexOutOfRange {
                part: 0,
                index: 99,
                vertices: 24
            })
        );
    }

    /// Transmissive `PbrFactors` set `FLAG_TRANSMISSION` and round-trip their
    /// 6 extra floats cleanly, while opaque parts omit the extra payload.
    #[test]
    fn transmission_factors_round_trip_with_flag() {
        let mut part = exact_part();
        assert!(!part.factors.has_transmission());
        let opaque_len = Model {
            parts: vec![part.clone()],
        }
        .encode()
        .len();
        part.factors = part
            .factors
            .with_transmission_floats([1.0, 1.52, 0.2, 0.75, 0.2, 0.08]);
        assert!(part.factors.has_transmission());
        assert_eq!(
            part.factors.transmission_floats(),
            [1.0, 1.52, 0.2, 0.75, 0.2, 0.08]
        );
        let model = Model { parts: vec![part] };
        let bytes = model.encode();
        assert_eq!(bytes.len(), opaque_len + TRANSMISSION_FLOATS * 4);
        let decoded = Model::decode(&bytes).expect("decode transmissive part");
        assert_eq!(decoded, model);
    }
}
