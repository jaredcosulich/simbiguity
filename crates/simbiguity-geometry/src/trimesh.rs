//! The one triangle mesh every engine accepts.
//!
//! A [`TriMesh`] is a list of corners (vertices) and a list of triangles
//! that join them, three indices each, wound **counter-clockwise** seen from
//! the side the surface faces. Each vertex has a position and a normal, and
//! optionally a texture coordinate (UV) and tangent for drawing; each
//! triangle has a **material slot**, an index into [`TriMesh::palette`],
//! which holds `simbiguity-materials` ids such as `"oak"` or `"lime-plaster"`.
//!
//! The renderer turns it into GPU buffers, physics builds a collider from
//! it, and acoustics asks it for its surface area per material and the
//! volume of air it encloses.
//!
//! ## Texture coordinates and tangents
//!
//! A UV is the point `(u, v)` of a texture pinned to a vertex (`u` across,
//! `v` up, `0..1` per repeat). A normal map stores bumps relative to the
//! directions in which `u` and `v` grow across the surface, so each vertex
//! also gets a **tangent** `[tx, ty, tz, w]`: the unit direction of
//! increasing `u`, plus a sign `w` such that `w · (normal × tangent)` points
//! the way `v` grows. This is the `vec4` tangent of glTF and MikkTSpace.

use alloc::string::String;
use alloc::vec::Vec;

use simbiguity_math::Vec3;

use crate::aabb::Aabb;
use crate::error::GeometryError;
use crate::transform::Transform;

/// An indexed triangle mesh in `f64`, with a material slot per triangle.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TriMesh {
    /// Vertex positions, in metres.
    pub positions: Vec<Vec3>,
    /// Unit vertex normals, one per position.
    pub normals: Vec<Vec3>,
    /// Texture coordinates, one per position, or empty when untextured.
    pub uvs: Vec<[f64; 2]>,
    /// Tangents `[x, y, z, w]` (see the module docs), one per position, or
    /// empty. Present exactly when [`TriMesh::uvs`] is.
    pub tangents: Vec<[f64; 4]>,
    /// Second, non-overlapping UV set packed into `[0, 1]²` for baked
    /// lightmaps (one per position, or empty when not unwrapped).
    pub lightmap_uvs: Vec<[f64; 2]>,
    /// Triangle corners, three per triangle, counter-clockwise from outside.
    pub indices: Vec<u32>,
    /// One material slot per triangle: an index into [`TriMesh::palette`].
    pub materials: Vec<u16>,
    /// Material ids (from `simbiguity-materials`) the slots refer to. May be
    /// empty when nobody has said what the mesh is made of; the slots are
    /// still kept, so the parts can be told apart.
    pub palette: Vec<String>,
}

impl TriMesh {
    /// Number of vertices.
    pub fn vertex_count(&self) -> usize {
        self.positions.len()
    }

    /// Number of triangles.
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// `true` when every vertex has a UV and a tangent.
    pub fn has_surface(&self) -> bool {
        !self.positions.is_empty()
            && self.uvs.len() == self.positions.len()
            && self.tangents.len() == self.positions.len()
    }

    /// `true` when every vertex carries a non-overlapping lightmap UV coordinate.
    pub fn has_lightmap_uvs(&self) -> bool {
        !self.positions.is_empty() && self.lightmap_uvs.len() == self.positions.len()
    }

    /// The three corner positions of triangle `i`.
    pub fn triangle(&self, i: usize) -> [Vec3; 3] {
        let t = &self.indices[i * 3..i * 3 + 3];
        [
            self.positions[t[0] as usize],
            self.positions[t[1] as usize],
            self.positions[t[2] as usize],
        ]
    }

    /// The material id of triangle `i`, if the palette names one.
    pub fn material_of(&self, i: usize) -> Option<&str> {
        let slot = *self.materials.get(i)?;
        self.palette.get(usize::from(slot)).map(String::as_str)
    }

    /// Checks every list has the right length and every index names a real
    /// vertex, so later code can index without checking.
    pub fn validate(&self) -> Result<(), GeometryError> {
        let n = self.positions.len();
        if self.indices.len() % 3 != 0 {
            return Err(GeometryError::NotTriangles {
                indices: self.indices.len(),
            });
        }
        let check = |list: &'static str, found: usize, expected: usize| {
            if found == expected {
                Ok(())
            } else {
                Err(GeometryError::WrongLength {
                    list,
                    expected,
                    found,
                })
            }
        };
        check("normals", self.normals.len(), n)?;
        if !(self.uvs.is_empty() && self.tangents.is_empty()) {
            check("uvs", self.uvs.len(), n)?;
            check("tangents", self.tangents.len(), n)?;
        }
        if !self.lightmap_uvs.is_empty() {
            check("lightmap_uvs", self.lightmap_uvs.len(), n)?;
        }
        check("materials", self.materials.len(), self.triangle_count())?;
        if let Some(&index) = self.indices.iter().find(|&&i| i as usize >= n) {
            return Err(GeometryError::IndexOutOfRange { index, vertices: n });
        }
        Ok(())
    }

    /// The smallest box holding every vertex (empty mesh → a point at 0).
    #[inline(never)]
    pub fn bounds(&self) -> Aabb {
        let b = Aabb::around(self.positions.iter().copied());
        if b.is_empty() {
            Aabb::point(Vec3::ZERO)
        } else {
            b
        }
    }

    // ── Editing ─────────────────────────────────────────────────────────

    /// Appends `other`'s triangles. UVs and tangents survive only if both
    /// meshes have them, so they never go out of step with the vertices.
    /// `other`'s material slots are mapped onto this mesh's palette by id
    /// (new ids are added); when either palette is empty the slots are kept
    /// as they are.
    #[inline(never)]
    pub fn append(&mut self, other: &TriMesh) {
        let keep = (self.has_surface() || self.positions.is_empty()) && other.has_surface();
        let keep_lm =
            (self.has_lightmap_uvs() || self.positions.is_empty()) && other.has_lightmap_uvs();
        let base = self.vertex_count() as u32;
        self.positions.extend_from_slice(&other.positions);
        self.normals.extend_from_slice(&other.normals);
        self.indices.extend(other.indices.iter().map(|i| i + base));
        if keep {
            self.uvs.extend_from_slice(&other.uvs);
            self.tangents.extend_from_slice(&other.tangents);
        } else {
            self.uvs.clear();
            self.tangents.clear();
        }
        if keep_lm {
            self.lightmap_uvs.extend_from_slice(&other.lightmap_uvs);
        } else {
            self.lightmap_uvs.clear();
        }
        let remap = self.remap_palette(&other.palette);
        self.materials.extend(
            other
                .materials
                .iter()
                .map(|&s| remap.get(usize::from(s)).copied().unwrap_or(s)),
        );
    }

    /// Where each slot of another mesh's `palette` lands in this mesh's
    /// palette, matching by material id and adding ids this mesh lacks.
    /// Entry `k` is the new slot for the other mesh's slot `k`; an empty
    /// `palette` gives an empty table (slots are then kept as they are).
    pub fn remap_palette(&mut self, palette: &[String]) -> Vec<u16> {
        palette.iter().map(|id| self.slot_for(id)).collect()
    }

    /// The palette slot for material `id`, adding it if new.
    pub fn slot_for(&mut self, id: &str) -> u16 {
        if let Some(k) = self.palette.iter().position(|p| p == id) {
            return k as u16;
        }
        self.palette.push(String::from(id));
        (self.palette.len() - 1) as u16
    }

    /// Every triangle given material `id`.
    pub fn with_material(mut self, id: &str) -> TriMesh {
        self.palette.clear();
        let slot = self.slot_for(id);
        self.materials.iter_mut().for_each(|m| *m = slot);
        self
    }

    /// A copy placed by `transform`. Normals and tangents turn with it, and
    /// a mirroring scale swaps each triangle's winding so the faces still
    /// point the way their normals do.
    #[inline(never)]
    pub fn transformed(&self, transform: &Transform) -> TriMesh {
        let mut m = self.clone();
        for p in &mut m.positions {
            *p = transform.transform_point(*p);
        }
        for n in &mut m.normals {
            *n = transform.transform_normal(*n);
        }
        for t in &mut m.tangents {
            let d = transform.transform_direction(Vec3::new(t[0], t[1], t[2]));
            let w = if transform.mirrors() { -t[3] } else { t[3] };
            *t = [d.x, d.y, d.z, w];
        }
        if transform.mirrors() {
            m.reverse_winding();
        }
        m
    }

    /// Swaps two corners of every triangle, turning counter-clockwise into
    /// clockwise: the triangles now face the other way.
    pub fn reverse_winding(&mut self) {
        for tri in self.indices.chunks_mut(3) {
            tri.swap(1, 2);
        }
    }

    /// The same surface facing the other way: normals reversed and every
    /// triangle's winding swapped (a solid box becomes a room).
    pub fn flipped(&self) -> TriMesh {
        let mut m = self.clone();
        for n in &mut m.normals {
            *n = -*n;
        }
        for t in &mut m.tangents {
            t[3] = -t[3];
        }
        m.reverse_winding();
        m
    }

    // ── Building blocks ─────────────────────────────────────────────────

    /// Pushes a vertex with position `p`, normal `n`, texture coordinate
    /// `uv` and tangent `t` (bitangent sign `w`).
    pub(crate) fn push(&mut self, p: Vec3, n: Vec3, uv: [f64; 2], t: Vec3, w: f64) -> u32 {
        let i = self.vertex_count() as u32;
        self.positions.push(p);
        self.normals.push(n);
        self.uvs.push(uv);
        self.tangents.push([t.x, t.y, t.z, w]);
        i
    }

    pub(crate) fn tri(&mut self, a: u32, b: u32, c: u32) {
        self.indices.extend_from_slice(&[a, b, c]);
        self.materials.push(0);
    }

    /// Two triangles for the quad `a b c d` (counter-clockwise).
    pub(crate) fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.tri(a, b, c);
        self.tri(a, c, d);
    }
}

// The builders (cuboid, plane, cylinder, sphere, capsule, tube) live in
// `shapes.rs`, the room shell in `room.rs` and the measurements in
// `measure.rs`: each is its own `impl TriMesh` block.

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use simbiguity_math::Quat;

    /// One triangle in the z = 0 plane facing +z, untextured, slot 0.
    fn triangle() -> TriMesh {
        TriMesh {
            positions: vec![Vec3::ZERO, Vec3::X, Vec3::Y],
            normals: vec![Vec3::Z; 3],
            indices: vec![0, 1, 2],
            materials: vec![0],
            ..TriMesh::default()
        }
    }

    /// Counting: three positions are three vertices, three indices one
    /// triangle, and the triangle's corners come back in winding order.
    #[test]
    fn counts_and_corners() {
        let t = triangle();
        assert_eq!((t.vertex_count(), t.triangle_count()), (3, 1));
        assert_eq!(t.triangle(0), [Vec3::ZERO, Vec3::X, Vec3::Y]);
        assert!(!t.has_surface());
        assert!(!TriMesh::default().has_surface());
    }

    /// A well-formed mesh validates; each kind of mistake is named, so a
    /// bad import says what is wrong instead of crashing later.
    #[test]
    fn validate_names_each_mistake() {
        assert_eq!(triangle().validate(), Ok(()));

        let mut t = triangle();
        t.indices.push(0);
        assert_eq!(
            t.validate(),
            Err(GeometryError::NotTriangles { indices: 4 })
        );

        let mut t = triangle();
        t.normals.pop();
        assert_eq!(
            t.validate(),
            Err(GeometryError::WrongLength {
                list: "normals",
                expected: 3,
                found: 2
            })
        );

        let mut t = triangle();
        t.uvs = vec![[0.0, 0.0]; 3];
        assert!(matches!(
            t.validate(),
            Err(GeometryError::WrongLength {
                list: "tangents",
                ..
            })
        ));

        let mut t = triangle();
        t.materials.clear();
        assert!(matches!(
            t.validate(),
            Err(GeometryError::WrongLength {
                list: "materials",
                ..
            })
        ));

        let mut t = triangle();
        t.indices[2] = 7;
        assert_eq!(
            t.validate(),
            Err(GeometryError::IndexOutOfRange {
                index: 7,
                vertices: 3
            })
        );
    }

    /// The bounding box holds every vertex; an empty mesh's box is the
    /// point at the origin (never the inside-out empty box).
    #[test]
    fn bounds_hold_every_vertex() {
        let b = triangle().bounds();
        assert_eq!((b.min, b.max), (Vec3::ZERO, Vec3::new(1.0, 1.0, 0.0)));
        assert_eq!(TriMesh::default().bounds(), Aabb::point(Vec3::ZERO));
    }

    /// Material slots name palette entries; a slot past the palette, or a
    /// triangle that does not exist, has no material.
    #[test]
    fn material_of_reads_the_palette() {
        let t = triangle().with_material("oak");
        assert_eq!(t.material_of(0), Some("oak"));
        assert_eq!(t.material_of(1), None);
        assert_eq!(triangle().material_of(0), None);
    }

    /// `slot_for` reuses an id already in the palette and appends a new one.
    #[test]
    fn slot_for_reuses_and_adds() {
        let mut t = TriMesh::default();
        assert_eq!(t.slot_for("oak"), 0);
        assert_eq!(t.slot_for("brass"), 1);
        assert_eq!(t.slot_for("oak"), 0);
        assert_eq!(t.palette, ["oak", "brass"]);
    }

    /// Mapping another palette onto this one matches ids and adds the
    /// missing ones: ["brass", "oak"] onto ["oak"] gives slots [1, 0].
    #[test]
    fn remap_palette_matches_by_id() {
        let mut t = triangle().with_material("oak");
        let other = [String::from("brass"), String::from("oak")];
        assert_eq!(t.remap_palette(&other), [1, 0]);
        assert_eq!(t.palette, ["oak", "brass"]);
        assert!(t.remap_palette(&[]).is_empty());
    }

    /// Appending shifts the new triangle's indices past the existing
    /// vertices and maps its material onto this mesh's palette.
    #[test]
    fn append_offsets_indices_and_merges_materials() {
        let mut a = triangle().with_material("oak");
        a.append(&triangle().with_material("brass"));
        assert_eq!(a.indices, [0, 1, 2, 3, 4, 5]);
        assert_eq!(a.materials, [0, 1]);
        assert_eq!(a.material_of(1), Some("brass"));
        assert_eq!(a.validate(), Ok(()));
    }

    /// UVs and tangents survive appending only if both meshes have them,
    /// so they never fall out of step with the vertices.
    #[test]
    fn append_keeps_surface_only_when_both_have_it() {
        let mut both = TriMesh::cuboid(Vec3::new(1.0, 1.0, 1.0));
        both.append(&TriMesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        assert!(both.has_surface());
        assert_eq!(both.validate(), Ok(()));

        let mut mixed = TriMesh::cuboid(Vec3::new(1.0, 1.0, 1.0));
        mixed.append(&triangle());
        assert!(mixed.uvs.is_empty() && mixed.tangents.is_empty());
        assert_eq!(mixed.validate(), Ok(()));

        let mut empty = TriMesh::default();
        empty.append(&TriMesh::plane(1.0, 1.0));
        assert!(empty.has_surface());
    }

    /// Reversing the winding twice gives back the original triangles, and
    /// once flips the face normal computed from the corners.
    #[test]
    fn reverse_winding_flips_faces() {
        let mut t = triangle();
        t.reverse_winding();
        assert_eq!(t.indices, [0, 2, 1]);
        let [a, b, c] = t.triangle(0);
        assert!((b - a).cross(c - a).z < 0.0);
        t.reverse_winding();
        assert_eq!(t, triangle());
    }

    /// Flipping a 1 m box turns it into a 1 m³ room: normals reversed,
    /// winding swapped, signed volume negated.
    #[test]
    fn flipped_box_encloses_negative_volume() {
        let b = TriMesh::cuboid(Vec3::new(1.0, 1.0, 1.0));
        let f = b.flipped();
        assert!((f.signed_volume() + 1.0).abs() < 1e-12);
        assert_eq!(f.normals[0], -b.normals[0]);
        assert_eq!(f.tangents[0][3], -b.tangents[0][3]);
    }

    /// Moving a box moves its bounds; turning it a quarter-turn about y
    /// swaps its width and depth; scaling doubles its volume per doubled
    /// axis.
    #[test]
    fn transformed_moves_turns_and_scales() {
        let b = TriMesh::cuboid(Vec3::new(2.0, 1.0, 4.0));
        let moved = b.transformed(&Transform::from_position(Vec3::new(10.0, 0.0, 0.0)));
        assert_eq!(moved.bounds().centre(), Vec3::new(10.0, 0.0, 0.0));
        let turned = b.transformed(&Transform {
            rotation: Quat::from_axis_angle(Vec3::Y, core::f64::consts::FRAC_PI_2),
            ..Transform::IDENTITY
        });
        let s = turned.bounds().size();
        assert!((s.x - 4.0).abs() < 1e-12 && (s.z - 2.0).abs() < 1e-12);
        let scaled = b.transformed(&Transform {
            scale: Vec3::new(2.0, 1.0, 1.0),
            ..Transform::IDENTITY
        });
        assert!((scaled.volume() - 16.0).abs() < 1e-12);
    }

    /// A mirror (scale x by −1) would turn a box inside out; `transformed`
    /// re-winds the triangles so its signed volume stays positive.
    #[test]
    fn mirrored_mesh_still_faces_outward() {
        let b = TriMesh::cuboid(Vec3::new(1.0, 2.0, 3.0));
        let m = b.transformed(&Transform {
            scale: Vec3::new(-1.0, 1.0, 1.0),
            ..Transform::IDENTITY
        });
        assert!((m.signed_volume() - 6.0).abs() < 1e-12);
        assert_eq!(m.tangents[0][3], -b.tangents[0][3]);
    }
}
