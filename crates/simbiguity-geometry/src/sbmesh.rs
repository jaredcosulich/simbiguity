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

use crate::trimesh::TriMesh;

mod codec;
pub use codec::{part_body_bytes, part_flags};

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

/// Header flag bit (word 3): a multi-level LOD chain follows the LOD 0 parts.
pub const HEADER_FLAG_LODS: u32 = 1;

/// Header flag bit (word 3): a lowest-LOD physics collider mesh follows the LOD section.
pub const HEADER_FLAG_COLLIDER: u32 = 2;

/// Header flag bit (word 3): per-part catalog material ids follow the collider section.
pub const HEADER_FLAG_CATALOG_MATERIALS: u32 = 4;

const HEADER_FLAGS_KNOWN: u32 =
    HEADER_FLAG_LODS | HEADER_FLAG_COLLIDER | HEADER_FLAG_CATALOG_MATERIALS;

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

/// One coarser level-of-detail representation of a [`Model`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ModelLod {
    /// Projected screen height (pixels) below which this LOD level activates.
    pub below_pixels: f32,
    /// Measured maximum geometric error relative to LOD 0, metres.
    pub error_m: f32,
    /// Simplified parts matching LOD 0's part order.
    pub parts: Vec<Part>,
}

/// An imported model: every part of one `.sbmesh` file, plus optional
/// automatic LOD chains, a lowest-LOD physics collider, and catalog material
/// tags linking parts to `simbiguity-materials` / scanned CC0 sets.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Model {
    /// The LOD 0 parts, in file order.
    pub parts: Vec<Part>,
    /// Coarser level-of-detail representations (finest coarse first, coarsest last).
    pub lods: Vec<ModelLod>,
    /// Optional simplified physics collider mesh (derived from the lowest LOD).
    pub collider: Option<TriMesh>,
    /// Optional catalog material id per part (parallel to `parts`; empty string means none).
    pub catalog_materials: Vec<String>,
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
    /// Header word 3 sets flag bits this version does not define.
    BadHeaderFlags(u32),
    /// Bytes left over after the last part.
    TrailingBytes(usize),
}

fn push_u64_dec(out: &mut String, mut n: u64) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    for &b in &buf[i..] {
        out.push(b as char);
    }
}

fn push_hex_byte(out: &mut String, b: u8) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    out.push(HEX[(b >> 4) as usize] as char);
    out.push(HEX[(b & 0xf) as usize] as char);
}

fn push_hex_u32(out: &mut String, mut v: u32) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    out.push_str("0x");
    if v == 0 {
        out.push('0');
        return;
    }
    let mut buf = [0u8; 8];
    let mut i = buf.len();
    while v != 0 {
        i -= 1;
        buf[i] = HEX[(v & 0xf) as usize];
        v >>= 4;
    }
    for &b in &buf[i..] {
        out.push(b as char);
    }
}

impl SbmeshError {
    /// A sentence a learner can read on the demo page.
    #[inline(never)]
    pub fn message(&self) -> String {
        let mut s = String::new();
        match *self {
            SbmeshError::MissingHeader => {
                s.push_str("the file is shorter than the 16-byte .sbmesh header");
            }
            SbmeshError::BadMagic(m) => {
                s.push_str("not an .sbmesh file: it starts with bytes ");
                for (i, &b) in m.iter().enumerate() {
                    if i > 0 {
                        s.push(' ');
                    }
                    push_hex_byte(&mut s, b);
                }
                s.push_str(", not \"SBMS\"");
            }
            SbmeshError::UnsupportedVersion(v) => {
                s.push_str(".sbmesh version ");
                push_u64_dec(&mut s, u64::from(v));
                s.push_str(" is not supported (this reader knows version ");
                push_u64_dec(&mut s, u64::from(VERSION));
                s.push(')');
            }
            SbmeshError::Truncated { part } => {
                s.push_str("the file ends early, inside part ");
                push_u64_dec(&mut s, part as u64);
            }
            SbmeshError::BadFlags { part, flags } => {
                s.push_str("part ");
                push_u64_dec(&mut s, part as u64);
                s.push_str(" has unknown flags ");
                push_hex_u32(&mut s, flags);
            }
            SbmeshError::NotTriangles { part, indices } => {
                s.push_str("part ");
                push_u64_dec(&mut s, part as u64);
                s.push_str(" has ");
                push_u64_dec(&mut s, u64::from(indices));
                s.push_str(" indices, which is not whole triangles");
            }
            SbmeshError::IndexOutOfRange {
                part,
                index,
                vertices,
            } => {
                s.push_str("part ");
                push_u64_dec(&mut s, part as u64);
                s.push_str(" refers to vertex ");
                push_u64_dec(&mut s, u64::from(index));
                s.push_str(" but has only ");
                push_u64_dec(&mut s, u64::from(vertices));
            }
            SbmeshError::BadHeaderFlags(flags) => {
                s.push_str("file header has unknown flags ");
                push_hex_u32(&mut s, flags);
            }
            SbmeshError::TrailingBytes(n) => {
                push_u64_dec(&mut s, n as u64);
                s.push_str(" unexpected bytes after the last part");
            }
        }
        s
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
    /// Builds a plain model with only LOD 0 `parts` (no extra LOD chain,
    /// collider, or catalog material tags).
    pub fn new(parts: Vec<Part>) -> Model {
        Model {
            parts,
            ..Model::default()
        }
    }

    /// The catalog material id recorded for `part_index`, if non-empty.
    pub fn catalog_material(&self, part_index: usize) -> Option<&str> {
        self.catalog_materials
            .get(part_index)
            .map(String::as_str)
            .filter(|s| !s.is_empty())
    }

    /// Every part joined into one mesh, part `k`'s triangles in material
    /// slot `k`: what a physics collider or a room's acoustics wants.
    pub fn merged(&self) -> TriMesh {
        merged_parts(&self.parts)
    }

    /// Returns the physics collider mesh: the stored lowest-LOD collider if
    /// present, else the merged coarsest LOD, else the merged LOD 0 mesh.
    pub fn collider_mesh(&self) -> TriMesh {
        if let Some(c) = &self.collider {
            return c.clone();
        }
        if let Some(last) = self.lods.last() {
            return merged_parts(&last.parts);
        }
        self.merged()
    }

    /// Writes the model in the version-1 layout described above. A part
    /// without a UV and tangent for every vertex is written without them.
    pub fn encode(&self) -> Vec<u8> {
        codec::encode_model(self)
    }

    /// Reads a model written by [`Model::encode`] (or by any tool following
    /// the layout above).
    pub fn decode(bytes: &[u8]) -> Result<Model, SbmeshError> {
        codec::decode_model(bytes)
    }
}

fn merged_parts(parts: &[Part]) -> TriMesh {
    let mut out = TriMesh::default();
    for (k, part) in parts.iter().enumerate() {
        let start = out.materials.len();
        out.append(&part.mesh);
        out.materials[start..].fill(k as u16);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use simbiguity_math::Vec3;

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
        let model = Model::new(vec![exact_part(), exact_part()]);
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
        let model = Model::new(vec![exact_part(), exact_part(), exact_part()]);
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
        let bytes = Model::new(vec![part]).encode();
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
        let opaque_len = Model::new(vec![part.clone()]).encode().len();
        part.factors = part
            .factors
            .with_transmission_floats([1.0, 1.52, 0.2, 0.75, 0.2, 0.08]);
        assert!(part.factors.has_transmission());
        assert_eq!(
            part.factors.transmission_floats(),
            [1.0, 1.52, 0.2, 0.75, 0.2, 0.08]
        );
        let model = Model::new(vec![part]);
        let bytes = model.encode();
        assert_eq!(bytes.len(), opaque_len + TRANSMISSION_FLOATS * 4);
        let decoded = Model::decode(&bytes).expect("decode transmissive part");
        assert_eq!(decoded, model);
    }

    /// `.sbmesh` v1 models round-trip LOD chains, lowest-LOD physics colliders,
    /// and per-part catalog material tags, while unknown header flag bits are refused.
    #[test]
    fn sbmesh_v1_round_trips_lods_collider_and_catalog_materials() {
        let base = exact_part();
        let coarse = Part {
            mesh: TriMesh::cuboid(Vec3::new(1.0, 1.0, 1.0)),
            factors: base.factors,
        };
        let collider = TriMesh::cuboid(Vec3::new(2.0, 1.0, 4.0));
        let model = Model {
            parts: vec![base.clone()],
            lods: vec![ModelLod {
                below_pixels: 96.0,
                error_m: 0.0125,
                parts: vec![coarse],
            }],
            collider: Some(collider.clone()),
            catalog_materials: vec![String::from("granite")],
        };
        let bytes = model.encode();
        let decoded = Model::decode(&bytes).expect("decode v1 model");
        assert_eq!(decoded, model);
        assert_eq!(decoded.catalog_material(0), Some("granite"));
        assert_eq!(decoded.catalog_material(1), None);
        assert_eq!(
            decoded.collider_mesh().triangle_count(),
            collider.triangle_count()
        );

        let mut bad = bytes.clone();
        bad[12] |= 0x80;
        assert!(matches!(
            Model::decode(&bad),
            Err(SbmeshError::BadHeaderFlags(_))
        ));
    }
}
