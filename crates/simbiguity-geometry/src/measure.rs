//! Measuring a mesh: surface area, enclosed volume, centroids and area per
//! material.
//!
//! These are what the non-drawing engines want from a shape. Acoustics
//! needs a room's volume and the area of each material in it (Sabine's
//! reverberation formula); physics needs a solid's volume and centre of
//! mass; heat transfer needs surface areas.

use alloc::vec::Vec;

use simbiguity_math::Vec3;

use crate::trimesh::TriMesh;

/// The signed volume of the tetrahedron joining the origin to triangle
/// `a b c`: `a · (b × c) / 6`. Positive when the triangle, wound
/// counter-clockwise, faces away from the origin.
pub fn tetrahedron_signed_volume(a: Vec3, b: Vec3, c: Vec3) -> f64 {
    a.dot(b.cross(c)) / 6.0
}

impl TriMesh {
    /// Total surface area in m²: each triangle is half the length of the
    /// cross product of two of its edges.
    pub fn area(&self) -> f64 {
        (0..self.triangle_count())
            .map(|i| self.triangle_area(i))
            .sum()
    }

    /// Area of triangle `i` in m².
    pub fn triangle_area(&self, i: usize) -> f64 {
        let [a, b, c] = self.triangle(i);
        0.5 * (b - a).cross(c - a).length()
    }

    /// The **signed** volume the mesh encloses, in m³.
    ///
    /// By the divergence theorem, a closed surface's volume is a sum over
    /// its faces. Join each triangle `a b c` to the origin to make a
    /// tetrahedron of signed volume `a · (b × c) / 6`
    /// ([`tetrahedron_signed_volume`]); triangles facing away from the
    /// origin add, those facing toward it subtract, and what is left is
    /// exactly the inside. An outward-facing solid gives a positive volume,
    /// an inward-facing room shell a negative one. Only meaningful for a
    /// closed (watertight) mesh.
    pub fn signed_volume(&self) -> f64 {
        (0..self.triangle_count())
            .map(|i| {
                let [a, b, c] = self.triangle(i);
                tetrahedron_signed_volume(a, b, c)
            })
            .sum()
    }

    /// The enclosed volume in m³, whichever way the faces point.
    pub fn volume(&self) -> f64 {
        self.signed_volume().abs()
    }

    /// The centre of the enclosed volume (the centre of mass of a uniform
    /// solid), from the same origin tetrahedra as [`TriMesh::signed_volume`]:
    /// each tetrahedron's centre `(0 + a + b + c) / 4` weighted by its
    /// signed volume. `None` when the mesh encloses no volume.
    pub fn centroid(&self) -> Option<Vec3> {
        let mut sum = Vec3::ZERO;
        let mut volume = 0.0;
        for i in 0..self.triangle_count() {
            let [a, b, c] = self.triangle(i);
            let v = tetrahedron_signed_volume(a, b, c);
            volume += v;
            sum += (a + b + c) * (v / 4.0);
        }
        if volume.abs() < 1e-15 {
            None
        } else {
            Some(sum / volume)
        }
    }

    /// The area-weighted centre of the surface (works for open meshes too);
    /// `None` when the mesh has no area.
    pub fn surface_centroid(&self) -> Option<Vec3> {
        let mut sum = Vec3::ZERO;
        let mut total = 0.0;
        for i in 0..self.triangle_count() {
            let [a, b, c] = self.triangle(i);
            let area = self.triangle_area(i);
            total += area;
            sum += (a + b + c) * (area / 3.0);
        }
        if total <= 0.0 {
            None
        } else {
            Some(sum / total)
        }
    }

    /// Surface area per material slot, in m², sorted by slot. What room
    /// acoustics needs: Sabine's reverberation time sums `area × absorption`
    /// over the room's materials.
    pub fn area_per_material(&self) -> Vec<(u16, f64)> {
        let mut out: Vec<(u16, f64)> = Vec::new();
        for i in 0..self.triangle_count() {
            let slot = self.materials.get(i).copied().unwrap_or(0);
            let area = self.triangle_area(i);
            match out.binary_search_by_key(&slot, |&(s, _)| s) {
                Ok(k) => out[k].1 += area,
                Err(k) => out.insert(k, (slot, area)),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transform::Transform;

    /// The tetrahedron with corners at the origin and the three unit axes
    /// has volume 1/6 (a sixth of the unit cube); wound the other way, −1/6.
    #[test]
    fn unit_tetrahedron_is_one_sixth() {
        let v = tetrahedron_signed_volume(Vec3::X, Vec3::Y, Vec3::Z);
        assert!((v - 1.0 / 6.0).abs() < 1e-15);
        let back = tetrahedron_signed_volume(Vec3::X, Vec3::Z, Vec3::Y);
        assert!((back + 1.0 / 6.0).abs() < 1e-15);
    }

    /// A right triangle with legs 3 m and 4 m has area ½·3·4 = 6 m².
    #[test]
    fn three_four_five_triangle_has_area_six() {
        let mut m = TriMesh::default();
        for p in [
            Vec3::ZERO,
            Vec3::new(3.0, 0.0, 0.0),
            Vec3::new(0.0, 4.0, 0.0),
        ] {
            m.push(p, Vec3::Z, [0.0, 0.0], Vec3::X, 1.0);
        }
        m.tri(0, 1, 2);
        assert_eq!(m.triangle_area(0), 6.0);
        assert_eq!(m.area(), 6.0);
    }

    /// Volume does not care where the origin is: a 2 × 3 × 4 m box moved
    /// 10 m away still holds 24 m³, and its centroid moves with it.
    #[test]
    fn volume_and_centroid_follow_the_box() {
        let b = TriMesh::cuboid(Vec3::new(2.0, 3.0, 4.0))
            .transformed(&Transform::from_position(Vec3::new(10.0, -5.0, 2.0)));
        assert!((b.signed_volume() - 24.0).abs() < 1e-9);
        let c = b.centroid().unwrap();
        assert!((c - Vec3::new(10.0, -5.0, 2.0)).length() < 1e-9);
    }

    /// An inward-facing (flipped) box has negative signed volume, but
    /// `volume` reports the air inside either way.
    #[test]
    fn volume_ignores_which_way_faces_point() {
        let b = TriMesh::cuboid(Vec3::new(1.0, 2.0, 3.0)).flipped();
        assert!((b.signed_volume() + 6.0).abs() < 1e-12);
        assert!((b.volume() - 6.0).abs() < 1e-12);
    }

    /// A flat plane encloses nothing, so it has no volume centroid, but
    /// its surface centroid is its middle. An empty mesh has neither.
    #[test]
    fn centroids_of_open_and_empty_meshes() {
        let p = TriMesh::plane(2.0, 2.0)
            .transformed(&Transform::from_position(Vec3::new(1.0, 0.0, 0.0)));
        assert_eq!(p.centroid(), None);
        let s = p.surface_centroid().unwrap();
        assert!((s - Vec3::X).length() < 1e-12);
        assert_eq!(TriMesh::default().centroid(), None);
        assert_eq!(TriMesh::default().surface_centroid(), None);
    }

    /// Two 1 m boxes, oak (slot 0) and brass (slot 1), give 6 m² each,
    /// listed in slot order.
    #[test]
    fn area_per_material_sums_each_slot() {
        let mut m = TriMesh::cuboid(Vec3::new(1.0, 1.0, 1.0)).with_material("oak");
        m.append(&TriMesh::cuboid(Vec3::new(1.0, 1.0, 1.0)).with_material("brass"));
        let per = m.area_per_material();
        assert_eq!(per.len(), 2);
        assert_eq!(per[0].0, 0);
        assert!((per[0].1 - 6.0).abs() < 1e-12 && (per[1].1 - 6.0).abs() < 1e-12);
        assert!(TriMesh::default().area_per_material().is_empty());
    }
}
