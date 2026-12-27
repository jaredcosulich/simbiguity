//! `.sbmesh` models, ready to draw.
//!
//! The file format itself (its byte layout, the encoder and the decoder
//! that trusts nothing) lives in `simbiguity-geometry`'s
//! [`sbmesh`](simbiguity_geometry::sbmesh) module, so physics and acoustics
//! read the very same file into a shared `TriMesh`. This module wraps it
//! for drawing: each part becomes a GPU [`Mesh`] and its material factors
//! a renderer [`Material`].

use alloc::string::String;
use alloc::vec::Vec;

use simbiguity_geometry::sbmesh as format;
pub use simbiguity_geometry::sbmesh::{
    SbmeshError, FLAG_SURFACE, FLAG_TRANSMISSION, FLAG_U16, HEADER_BYTES,
    HEADER_FLAG_CATALOG_MATERIALS, HEADER_FLAG_COLLIDER, HEADER_FLAG_LODS, MAGIC, MATERIAL_FLOATS,
    TRANSMISSION_FLOATS, VERSION,
};
use simbiguity_geometry::TriMesh;

use crate::mesh::Mesh;
use crate::photometry::{profile_for_gltf_tag, IesProfile};
use crate::pick::Aabb;
use crate::scene::Material;

/// Resolves an IES luminaire tag carried by an imported glTF light (e.g.
/// `"drum-shade"`, `"downlight"`, `"desk-lamp"`, `"bare-bulb"`, or inline
/// `IESNA` LM-63 data) into an [`IesProfile`].
pub fn ies_profile_from_gltf_tag(tag: &str) -> Option<IesProfile> {
    profile_for_gltf_tag(tag)
}

/// The physically based material factors of one part: the subset of a
/// glTF `pbrMetallicRoughness` material (plus `KHR_materials_transmission`,
/// `KHR_materials_ior` and `KHR_materials_volume`) that survives without textures.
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
    /// Optical transmission factor, `0..=1` (`KHR_materials_transmission`).
    pub transmission: f32,
    /// Index of refraction (`KHR_materials_ior`, default `1.5`).
    pub ior: f32,
    /// Linear RGB volumetric attenuation colour (`KHR_materials_volume`).
    pub attenuation_color: [f32; 3],
    /// Reference distance in metres (`KHR_materials_volume`, default `∞`).
    pub attenuation_distance: f32,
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
            transmission: 0.0,
            ior: 1.5,
            attenuation_color: [1.0, 1.0, 1.0],
            attenuation_distance: f32::INFINITY,
        }
    }
}

impl PartMaterial {
    /// The renderer's [`Material`] for these factors ([`Shading::Pbr`](crate::Shading::Pbr)).
    #[inline(never)]
    pub fn to_material(&self) -> Material {
        let mut m = Material::pbr(self.color, self.roughness, self.metallic);
        m.alpha = self.alpha.clamp(0.0, 1.0);
        m.emissive = if self.emissive.is_finite() {
            self.emissive.max(0.0)
        } else {
            0.0
        };
        m.transmission = if self.transmission.is_finite() {
            self.transmission.clamp(0.0, 1.0)
        } else {
            0.0
        };
        m.ior = if self.ior.is_finite() {
            self.ior.clamp(1.0, 3.0)
        } else {
            1.5
        };
        m.attenuation_color = self.attenuation_color.map(|c| c.clamp(0.0, 1.0));
        m.attenuation_distance = if self.attenuation_distance.is_finite() {
            self.attenuation_distance.max(1e-6)
        } else {
            f32::INFINITY
        };
        m
    }

    /// The same factors as the file format stores them.
    pub fn to_factors(&self) -> format::PbrFactors {
        format::PbrFactors {
            color: self.color,
            alpha: self.alpha,
            roughness: self.roughness,
            metallic: self.metallic,
            emissive: self.emissive,
            transmission: self.transmission,
            ior: self.ior,
            attenuation_color: self.attenuation_color,
            attenuation_distance: self.attenuation_distance,
        }
    }
}

impl From<format::PbrFactors> for PartMaterial {
    fn from(f: format::PbrFactors) -> PartMaterial {
        PartMaterial {
            color: f.color,
            alpha: f.alpha,
            roughness: f.roughness,
            metallic: f.metallic,
            emissive: f.emissive,
            transmission: f.transmission,
            ior: f.ior,
            attenuation_color: f.attenuation_color,
            attenuation_distance: f.attenuation_distance,
        }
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

/// One coarser level-of-detail representation of a drawable [`Model`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ModelLod {
    /// Projected screen height (pixels) below which this LOD level activates.
    pub below_pixels: f32,
    /// Measured maximum geometric error relative to LOD 0, metres.
    pub error_m: f32,
    /// Simplified drawable parts matching LOD 0's part order.
    pub parts: Vec<Part>,
}

/// An imported model: every part of one `.sbmesh` file, plus optional LOD
/// chains, a lowest-LOD physics collider, and catalog material tags.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Model {
    /// The LOD 0 parts, in file order.
    pub parts: Vec<Part>,
    /// Coarser level-of-detail representations (finest coarse first, coarsest last).
    pub lods: Vec<ModelLod>,
    /// Optional simplified physics collider mesh (derived from the lowest LOD).
    pub collider: Option<TriMesh>,
    /// Optional catalog material id per part (parallel to `parts`).
    pub catalog_materials: Vec<String>,
}

impl Model {
    /// Builds a drawable model with only LOD 0 `parts`.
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

    /// Total LOD levels carried by this model (`1` for LOD 0 only, or `1 + lods.len()`).
    pub fn lod_count(&self) -> usize {
        if self.parts.is_empty() {
            0
        } else {
            1 + self.lods.len()
        }
    }

    /// Returns the physics collider mesh (stored lowest-LOD collider if
    /// present, else the merged coarsest LOD, else merged LOD 0).
    #[inline(never)]
    pub fn collider_mesh(&self) -> TriMesh {
        if let Some(c) = &self.collider {
            return c.clone();
        }
        let src: &[Part] = self
            .lods
            .last()
            .filter(|l| !l.parts.is_empty())
            .map_or(&self.parts, |l| &l.parts);
        let mut merged = TriMesh::default();
        for p in src {
            let tri = p.mesh.to_trimesh();
            let base = merged.positions.len() as u32;
            merged.positions.extend_from_slice(&tri.positions);
            merged.normals.extend_from_slice(&tri.normals);
            merged.indices.extend(tri.indices.iter().map(|&i| base + i));
        }
        merged
    }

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

    /// The same model as the shared file format holds it: each part's mesh
    /// as a `TriMesh` (`f32` widened exactly to `f64`).
    pub fn to_format(&self) -> format::Model {
        let convert_parts = |ps: &[Part]| -> Vec<format::Part> {
            ps.iter()
                .map(|p| format::Part {
                    mesh: p.mesh.to_trimesh(),
                    factors: p.material.to_factors(),
                })
                .collect()
        };
        format::Model {
            parts: convert_parts(&self.parts),
            lods: self
                .lods
                .iter()
                .map(|l| format::ModelLod {
                    below_pixels: l.below_pixels,
                    error_m: l.error_m,
                    parts: convert_parts(&l.parts),
                })
                .collect(),
            collider: self.collider.clone(),
            catalog_materials: self.catalog_materials.clone(),
        }
    }

    /// The drawable model for a decoded file.
    #[inline(never)]
    pub fn from_format(model: &format::Model) -> Model {
        #[inline(never)]
        fn convert_parts(ps: &[format::Part]) -> Vec<Part> {
            let mut out = Vec::with_capacity(ps.len());
            for p in ps {
                out.push(Part {
                    mesh: Mesh::from_trimesh(&p.mesh),
                    material: PartMaterial::from(p.factors),
                });
            }
            out
        }
        let mut lods = Vec::with_capacity(model.lods.len());
        for l in &model.lods {
            lods.push(ModelLod {
                below_pixels: l.below_pixels,
                error_m: l.error_m,
                parts: convert_parts(&l.parts),
            });
        }
        Model {
            parts: convert_parts(&model.parts),
            lods,
            collider: model.collider.clone(),
            catalog_materials: model.catalog_materials.clone(),
        }
    }

    /// Writes the model in the version-1 layout (see
    /// [`simbiguity_geometry::sbmesh`]). A part whose `surface` does not
    /// cover every vertex is written without one.
    pub fn encode(&self) -> Vec<u8> {
        self.to_format().encode()
    }

    /// Reads a model written by [`Model::encode`] (or by any tool following
    /// the layout).
    pub fn decode(bytes: &[u8]) -> Result<Model, SbmeshError> {
        format::Model::decode(bytes).map(|m| Model::from_format(&m))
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
        Model::new(vec![
            Part {
                mesh: Mesh::cuboid(Vec3::new(1.0, 2.0, 0.5)),
                material: PartMaterial {
                    color: [0.9, 0.6, 0.2],
                    alpha: 1.0,
                    roughness: 0.3,
                    metallic: 1.0,
                    emissive: 0.0,
                    ..PartMaterial::default()
                },
            },
            Part {
                mesh: triangle(),
                material: PartMaterial::default(),
            },
        ])
    }

    fn one_triangle_file() -> Vec<u8> {
        Model::new(vec![Part {
            mesh: triangle(),
            material: PartMaterial::default(),
        }])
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
        let model = Model::new(vec![Part {
            mesh,
            material: PartMaterial::default(),
        }]);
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

    /// The drawable model and the shared file-format model carry the same
    /// information: `to_format` widens each part to a `TriMesh` and copies
    /// its factors (`to_factors`), and `from_format` brings it back
    /// unchanged. So the renderer and physics can hand one model between
    /// them, and physics sees the brass part and the white part as two
    /// material slots.
    #[test]
    fn format_model_round_trips_the_drawable_model() {
        let model = two_parts();
        let brass = model.parts[0].material;
        let f = brass.to_factors();
        assert_eq!(f.color, brass.color);
        assert_eq!((f.roughness, f.metallic), (brass.roughness, brass.metallic));
        assert_eq!(PartMaterial::from(f), brass);

        let shared = model.to_format();
        assert_eq!(shared.parts.len(), 2);
        assert_eq!(shared.parts[0].factors, f);
        assert_eq!(shared.parts[1].mesh.triangle_count(), 1);
        assert_eq!(shared.merged().area_per_material().len(), 2);
        assert_eq!(Model::from_format(&shared), model);
    }

    /// Transmissive glass parts round-trip their transmission factor, IOR, and
    /// volume attenuation through `.sbmesh` encoding and convert into a
    /// transmissive renderer `Material`.
    #[test]
    fn transmissive_part_round_trips_and_builds_material() {
        let glass = PartMaterial {
            color: [0.95, 0.98, 0.95],
            alpha: 1.0,
            roughness: 0.05,
            metallic: 0.0,
            emissive: 0.0,
            transmission: 0.95,
            ior: 1.52,
            attenuation_color: [0.2, 0.75, 0.2],
            attenuation_distance: 0.08,
        };
        let model = Model::new(vec![Part {
            mesh: triangle(),
            material: glass,
        }]);
        let bytes = model.encode();
        let decoded = Model::decode(&bytes).expect("decode transmissive sbmesh");
        assert_eq!(decoded, model);
        let mat = decoded.parts[0].material.to_material();
        assert!(mat.is_transmissive());
        assert!((mat.ior - 1.52).abs() < 1e-6);
        assert!((mat.attenuation_distance - 0.08).abs() < 1e-6);
    }

    /// `ies_profile_from_gltf_tag` resolves named luminaire tags from imported
    /// glTF lights and returns `None` for unrecognised tags.
    #[test]
    fn ies_profile_from_gltf_tag_resolves_fixture_tags() {
        assert!(ies_profile_from_gltf_tag("drum-shade").is_some());
        assert!(ies_profile_from_gltf_tag("downlight").is_some());
        assert!(ies_profile_from_gltf_tag("unknown-fixture").is_none());
    }

    /// `Model::lod_count` reports `0` for an empty model, `1` for base-only
    /// geometry, and `1 + lods.len()` when embedded LODs are present.
    #[test]
    fn model_lod_count_tracks_base_and_embedded_lods() {
        assert_eq!(Model::new(vec![]).lod_count(), 0);
        let mut model = two_parts();
        assert_eq!(model.lod_count(), 1);
        model.lods.push(ModelLod {
            below_pixels: 40.0,
            error_m: 0.01,
            parts: model.parts.clone(),
        });
        assert_eq!(model.lod_count(), 2);
    }
}
