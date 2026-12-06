//! `.sbmesh`: the compact binary model format the browser loads.
//!
//! Artists model in Blender and export glTF binary (`.glb`). Parsing glTF
//! means JSON, accessors, buffer views and a scene graph: too much to ship
//! to every page. So the import happens **offline**
//! (`cargo run -p xtask -- import-mesh chair.glb chair.sbmesh`): the xtask
//! flattens the scene graph, bakes every node transform into the vertices,
//! and writes the result here as plain arrays. At runtime the renderer only
//! has to check a header and copy numbers.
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
//! A **part** is one [`Mesh`] with one material: a chair with a wooden seat
//! and brass legs is two parts. Indices are stored as `u16` whenever every
//! vertex number fits (up to 65 536 vertices), which halves their size for
//! any ordinary piece of furniture.
//!
//! The decoder trusts nothing: a wrong magic, an unknown version, unknown
//! flag bits, an index that points past the vertices, a short file and
//! leftover bytes are each a distinct [`SbmeshError`], never a panic.

use alloc::string::String;
use alloc::vec::Vec;

use crate::mesh::{Mesh, SURFACE_STRIDE, VERTEX_STRIDE};
use crate::pick::Aabb;
use crate::scene::Material;

/// The first four bytes of every `.sbmesh` file.
pub const MAGIC: [u8; 4] = *b"SBMS";

/// The layout version this module reads and writes.
pub const VERSION: u32 = 1;

/// Bytes in the file header.
pub const HEADER_BYTES: usize = 16;

/// Flag bit: the part carries UVs and tangents ([`Mesh::surface`]).
pub const FLAG_SURFACE: u32 = 1;

/// Flag bit: the part's indices are stored as `u16`.
pub const FLAG_U16: u32 = 2;

/// `f32`s in a stored material.
pub const MATERIAL_FLOATS: usize = 7;

/// The physically based material factors of one part: the subset of a
/// glTF `pbrMetallicRoughness` material that survives without textures.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PartMaterial {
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
}

impl Default for PartMaterial {
    /// glTF's default material: white, fully rough, fully metallic. (The
    /// specification really does default `metallicFactor` to 1.)
    fn default() -> PartMaterial {
        PartMaterial {
            color: [1.0, 1.0, 1.0],
            alpha: 1.0,
            roughness: 1.0,
            metallic: 1.0,
            emissive: 0.0,
        }
    }
}

impl PartMaterial {
    /// The renderer's [`Material`] for these factors ([`Shading::Pbr`](crate::Shading::Pbr)).
    pub fn to_material(&self) -> Material {
        Material::pbr(self.color, self.roughness, self.metallic)
            .with_alpha(self.alpha)
            .with_emissive(self.emissive)
    }

    fn floats(&self) -> [f32; MATERIAL_FLOATS] {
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

/// One mesh and the material it is drawn with.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Part {
    /// The triangles, already in model space (node transforms baked in).
    pub mesh: Mesh,
    /// How the surface reflects light.
    pub material: PartMaterial,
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

impl Model {
    /// Total triangles across every part.
    pub fn triangle_count(&self) -> usize {
        self.parts.iter().map(|p| p.mesh.triangle_count()).sum()
    }

    /// Total vertices across every part.
    pub fn vertex_count(&self) -> usize {
        self.parts.iter().map(|p| p.mesh.vertex_count()).sum()
    }

    /// The smallest box holding every part (empty model → a point at 0).
    pub fn bounds(&self) -> Aabb {
        let mut b = Aabb::EMPTY;
        for p in &self.parts {
            if p.mesh.vertex_count() > 0 {
                let m = p.mesh.bounds();
                b = b.including(m.min).including(m.max);
            }
        }
        if b.is_empty() {
            Aabb::point(simbiguity_math::Vec3::ZERO)
        } else {
            b
        }
    }

    /// Writes the model in the version-1 layout described above. A part
    /// whose `surface` does not cover every vertex is written without one.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&MAGIC);
        put_u32(&mut out, VERSION);
        put_u32(&mut out, self.parts.len() as u32);
        put_u32(&mut out, 0);
        for part in &self.parts {
            let m = &part.mesh;
            let vertices = m.vertex_count();
            let surface = m.has_surface();
            let small = vertices <= 1 << 16;
            let flags = if surface { FLAG_SURFACE } else { 0 } | if small { FLAG_U16 } else { 0 };
            put_u32(&mut out, vertices as u32);
            put_u32(&mut out, m.indices.len() as u32);
            put_u32(&mut out, flags);
            for f in part.material.floats() {
                put_f32(&mut out, f);
            }
            for &f in &m.vertices[..vertices * VERTEX_STRIDE] {
                put_f32(&mut out, f);
            }
            if surface {
                for &f in &m.surface {
                    put_f32(&mut out, f);
                }
            }
            if small {
                for &i in &m.indices {
                    out.extend_from_slice(&(i as u16).to_le_bytes());
                }
                if m.indices.len() % 2 == 1 {
                    out.extend_from_slice(&[0, 0]);
                }
            } else {
                for &i in &m.indices {
                    put_u32(&mut out, i);
                }
            }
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
        let magic = [bytes[0], bytes[1], bytes[2], bytes[3]];
        if magic != MAGIC {
            return Err(SbmeshError::BadMagic(magic));
        }
        r.at = 4;
        let version = r.u32().ok_or(SbmeshError::MissingHeader)?;
        if version != VERSION {
            return Err(SbmeshError::UnsupportedVersion(version));
        }
        let count = r.u32().ok_or(SbmeshError::MissingHeader)? as usize;
        r.u32().ok_or(SbmeshError::MissingHeader)?;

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

fn read_part(r: &mut Reader<'_>, part: usize) -> Result<Part, SbmeshError> {
    let short = SbmeshError::Truncated { part };
    let vertices = r.u32().ok_or(short)?;
    let indices = r.u32().ok_or(short)?;
    let flags = r.u32().ok_or(short)?;
    if flags & !(FLAG_SURFACE | FLAG_U16) != 0 {
        return Err(SbmeshError::BadFlags { part, flags });
    }
    if indices % 3 != 0 {
        return Err(SbmeshError::NotTriangles { part, indices });
    }
    let mut mat = [0.0f32; MATERIAL_FLOATS];
    for f in &mut mat {
        *f = r.f32().ok_or(short)?;
    }
    let (n, k) = (vertices as usize, indices as usize);
    // Check the whole part fits before allocating, so a corrupt count can
    // never ask for gigabytes.
    let floats = n.checked_mul(VERTEX_STRIDE).ok_or(short)?;
    let surface_floats = if flags & FLAG_SURFACE != 0 {
        n.checked_mul(SURFACE_STRIDE).ok_or(short)?
    } else {
        0
    };
    let index_bytes = if flags & FLAG_U16 != 0 {
        k.checked_mul(2).ok_or(short)? + (k % 2) * 2
    } else {
        k.checked_mul(4).ok_or(short)?
    };
    let need = (floats + surface_floats)
        .checked_mul(4)
        .and_then(|b| b.checked_add(index_bytes))
        .ok_or(short)?;
    if r.left() < need {
        return Err(short);
    }

    let mut mesh = Mesh {
        vertices: Vec::with_capacity(floats),
        indices: Vec::with_capacity(k),
        surface: Vec::with_capacity(surface_floats),
    };
    for _ in 0..floats {
        mesh.vertices.push(r.f32().ok_or(short)?);
    }
    for _ in 0..surface_floats {
        mesh.surface.push(r.f32().ok_or(short)?);
    }
    for _ in 0..k {
        let i = if flags & FLAG_U16 != 0 {
            u32::from(r.u16().ok_or(short)?)
        } else {
            r.u32().ok_or(short)?
        };
        if i >= vertices {
            return Err(SbmeshError::IndexOutOfRange {
                part,
                index: i,
                vertices,
            });
        }
        mesh.indices.push(i);
    }
    if flags & FLAG_U16 != 0 && k % 2 == 1 {
        r.u16().ok_or(short)?;
    }
    Ok(Part {
        mesh,
        material: PartMaterial {
            color: [mat[0], mat[1], mat[2]],
            alpha: mat[3],
            roughness: mat[4],
            metallic: mat[5],
            emissive: mat[6],
        },
    })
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use simbiguity_math::Vec3;

    /// One triangle in the z = 0 plane, facing +z, with no UVs.
    fn triangle() -> Mesh {
        Mesh {
            vertices: vec![
                0.0, 0.0, 0.0, 0.0, 0.0, 1.0, //
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, //
                0.0, 1.0, 0.0, 0.0, 0.0, 1.0,
            ],
            indices: vec![0, 1, 2],
            surface: Vec::new(),
        }
    }

    /// A brass part (a cube with UVs) and a white triangle.
    fn two_parts() -> Model {
        Model {
            parts: vec![
                Part {
                    mesh: Mesh::cuboid(Vec3::new(1.0, 2.0, 0.5)),
                    material: PartMaterial {
                        color: [0.9, 0.6, 0.2],
                        alpha: 1.0,
                        roughness: 0.3,
                        metallic: 1.0,
                        emissive: 0.0,
                    },
                },
                Part {
                    mesh: triangle(),
                    material: PartMaterial::default(),
                },
            ],
        }
    }

    fn one_triangle_file() -> Vec<u8> {
        Model {
            parts: vec![Part {
                mesh: triangle(),
                material: PartMaterial::default(),
            }],
        }
        .encode()
    }

    /// Encode → decode → encode gives the very same bytes (a difference of
    /// 0): nothing is lost or reordered on the way through, so a model can
    /// be checked, cached or hashed by its file alone. (Acceptance row:
    /// sbmesh_round_trips = 0.)
    #[test]
    fn sbmesh_round_trips() {
        let model = two_parts();
        let bytes = model.encode();
        let back = Model::decode(&bytes).unwrap();
        assert_eq!(back, model);
        let again = back.encode();
        let differing = bytes.iter().zip(&again).filter(|(a, b)| a != b).count()
            + bytes.len().abs_diff(again.len());
        assert_eq!(differing, 0);
    }

    /// A worked byte count for one triangle: 16 header, plus 12 counts and
    /// flags, plus 28 material (7 × 4), plus 72 vertices (3 × 6 × 4), plus 6
    /// index bytes (3 × u16), plus 2 padding bytes, is 136 bytes.
    #[test]
    fn one_triangle_is_136_bytes() {
        let bytes = one_triangle_file();
        assert_eq!(bytes.len(), 136);
        assert_eq!(&bytes[0..4], b"SBMS");
        assert_eq!(bytes[4], 1, "version 1, little-endian");
        let flags = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);
        assert_eq!(flags, FLAG_U16, "no UVs, and 3 vertices fit in u16");
    }

    /// Past 65 536 vertices an index no longer fits in 16 bits, so the part
    /// switches to u32 indices, and still round-trips.
    #[test]
    fn large_parts_use_u32_indices() {
        let n = (1 << 16) + 3;
        let mut mesh = Mesh::default();
        for i in 0..n {
            mesh.vertices
                .extend_from_slice(&[i as f32, 0.0, 0.0, 0.0, 0.0, 1.0]);
        }
        mesh.indices = vec![0, 1, (n - 1) as u32];
        let model = Model {
            parts: vec![Part {
                mesh,
                material: PartMaterial::default(),
            }],
        };
        let bytes = model.encode();
        let flags = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);
        assert_eq!(flags & FLAG_U16, 0);
        assert_eq!(Model::decode(&bytes).unwrap(), model);
    }

    /// A file that does not start with "SBMS" is refused as `BadMagic`,
    /// naming the four bytes it found: a `.glb` passed by mistake starts
    /// "glTF". (Acceptance row: bad_magic_is_an_error = 1.)
    #[test]
    fn bad_magic_is_an_error() {
        let mut bytes = one_triangle_file();
        bytes[0..4].copy_from_slice(b"glTF");
        let e = Model::decode(&bytes).unwrap_err();
        let is_bad_magic = u8::from(matches!(e, SbmeshError::BadMagic(m) if &m == b"glTF"));
        assert_eq!(is_bad_magic, 1);
        assert_eq!(
            e.message(),
            "not an .sbmesh file: it starts with bytes 67 6c 54 46, not \"SBMS\""
        );
    }

    /// Fewer than 16 bytes cannot even hold the header.
    #[test]
    fn short_header_is_missing_header() {
        assert_eq!(Model::decode(b"SBMS"), Err(SbmeshError::MissingHeader));
        assert_eq!(Model::decode(&[]), Err(SbmeshError::MissingHeader));
    }

    /// A version number this reader does not know is refused, not guessed at.
    #[test]
    fn unknown_version_is_refused() {
        let mut bytes = one_triangle_file();
        bytes[4] = 2;
        let e = Model::decode(&bytes).unwrap_err();
        assert_eq!(e, SbmeshError::UnsupportedVersion(2));
        assert!(e.message().contains("version 2"));
    }

    /// Cutting the file anywhere inside a part says which part ran out; the
    /// decoder never reads past the end or panics. (The demo's damaged file
    /// is the chair cut to 4000 bytes.)
    #[test]
    fn every_truncation_is_reported_not_panicked() {
        let bytes = two_parts().encode();
        for cut in HEADER_BYTES..bytes.len() {
            let e = Model::decode(&bytes[..cut]).unwrap_err();
            assert!(
                matches!(e, SbmeshError::Truncated { .. }),
                "cut at {cut}: {e:?}"
            );
        }
        assert_eq!(
            Model::decode(&bytes[..HEADER_BYTES + 4]),
            Err(SbmeshError::Truncated { part: 0 })
        );
    }

    /// A vertex count too large for the file is caught before any memory is
    /// allocated for it, so a corrupt count cannot ask for gigabytes.
    #[test]
    fn huge_counts_are_truncated_not_allocated() {
        let mut bytes = one_triangle_file();
        bytes[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(
            Model::decode(&bytes),
            Err(SbmeshError::Truncated { part: 0 })
        );
    }

    /// Flag bits this version does not define (here bit 2) are an error, so
    /// a file from a future version is not misread as this one.
    #[test]
    fn unknown_flags_are_refused() {
        let mut bytes = one_triangle_file();
        bytes[24] |= 4;
        let e = Model::decode(&bytes).unwrap_err();
        assert_eq!(e, SbmeshError::BadFlags { part: 0, flags: 6 });
        assert_eq!(e.message(), "part 0 has unknown flags 0x6");
    }

    /// An index count that is not a multiple of three cannot be triangles.
    #[test]
    fn index_count_must_be_whole_triangles() {
        let mut bytes = one_triangle_file();
        bytes[20] = 4;
        assert_eq!(
            Model::decode(&bytes),
            Err(SbmeshError::NotTriangles {
                part: 0,
                indices: 4
            })
        );
    }

    /// An index naming a vertex that does not exist (vertex 7 of 3) is
    /// refused, so the renderer can never read past a vertex buffer.
    #[test]
    fn out_of_range_index_is_refused() {
        let mut bytes = one_triangle_file();
        // Indices start after header, counts, material and vertices: 16 + 12 + 28 + 72.
        bytes[128] = 7;
        let e = Model::decode(&bytes).unwrap_err();
        assert_eq!(
            e,
            SbmeshError::IndexOutOfRange {
                part: 0,
                index: 7,
                vertices: 3
            }
        );
        assert_eq!(e.message(), "part 0 refers to vertex 7 but has only 3");
    }

    /// Extra bytes after the last part mean the file is not what its header
    /// says, so they are an error rather than silently ignored.
    #[test]
    fn trailing_bytes_are_refused() {
        let mut bytes = one_triangle_file();
        bytes.extend_from_slice(&[0, 0, 0]);
        let e = Model::decode(&bytes).unwrap_err();
        assert_eq!(e, SbmeshError::TrailingBytes(3));
        assert_eq!(e.message(), "3 unexpected bytes after the last part");
    }

    /// Counts and bounds add up over parts: a 1 × 2 × 0.5 box (24 vertices,
    /// 12 triangles) plus one triangle gives 27 vertices and 13 triangles,
    /// and the bounds reach from the box's corner to its opposite corner.
    #[test]
    fn counts_and_bounds_cover_every_part() {
        let m = two_parts();
        assert_eq!(m.vertex_count(), 27);
        assert_eq!(m.triangle_count(), 13);
        let b = m.bounds();
        assert_eq!((b.min.x, b.min.y, b.min.z), (-0.5, -1.0, -0.25));
        assert_eq!((b.max.x, b.max.y, b.max.z), (1.0, 1.0, 0.25));
        let empty = Model::default().bounds();
        assert_eq!((empty.min.x, empty.max.x), (0.0, 0.0));
    }

    /// glTF's default material is white, fully rough and (surprisingly)
    /// fully metallic; it becomes a PBR renderer material.
    #[test]
    fn default_material_follows_gltf() {
        let d = PartMaterial::default();
        assert_eq!(d.color, [1.0, 1.0, 1.0]);
        assert_eq!(
            (d.alpha, d.roughness, d.metallic, d.emissive),
            (1.0, 1.0, 1.0, 0.0)
        );
        let m = d.to_material();
        assert!(matches!(m.shading, crate::Shading::Pbr));
    }
}
