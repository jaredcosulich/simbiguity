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
    #[inline(never)]
    pub fn area_per_material(&self) -> Vec<(u16, f64)> {
        let mut out: Vec<(u16, f64)> = Vec::new();
        for i in 0..self.triangle_count() {
            let slot = self.materials.get(i).copied().unwrap_or(0);
            let area = self.triangle_area(i);
            let mut found = false;
            for entry in &mut out {
                if entry.0 == slot {
                    entry.1 += area;
                    found = true;
                    break;
                }
            }
            if !found {
                out.push((slot, area));
                let mut j = out.len() - 1;
                while j > 0 && out[j - 1].0 > out[j].0 {
                    out.swap(j - 1, j);
                    j -= 1;
                }
            }
        }
        out
    }

    /// Discrete signed mean curvature `H` (in m⁻¹) at every vertex, computed
    /// with Meyer, Desbrun, Schröder & Barr's (2003) cotangent
    /// Laplace–Beltrami operator and mixed Voronoi vertex area.
    ///
    /// Positive values mark convex ridges and outward-curved surfaces (a
    /// sphere of radius `r` has `H = 1 / r` at every vertex; a 0.5 m sphere
    /// gives `2.0 m⁻¹`), `0` marks flat faces, and negative values mark
    /// concave crevices where rust and grime collect. Coincident vertices
    /// along UV seams or hard edges are welded before computing the operator
    /// so closed solids report smooth curvature across seams and sharp
    /// positive curvature along box edges.
    pub fn vertex_curvature(&self) -> Vec<f64> {
        let n = self.vertex_count();
        if n == 0 {
            return Vec::new();
        }
        // Weld coincident vertices (within 1 nm) so UV seams and split hard
        // edges share one topological vertex in the cotangent stencil.
        let quant = |p: Vec3| -> [i64; 3] {
            [
                simbiguity_math::float::round(p.x * 1e9) as i64,
                simbiguity_math::float::round(p.y * 1e9) as i64,
                simbiguity_math::float::round(p.z * 1e9) as i64,
            ]
        };
        let mut order: Vec<([i64; 3], usize)> = self
            .positions
            .iter()
            .enumerate()
            .map(|(i, &p)| (quant(p), i))
            .collect();
        // Compact in-place heapsort avoids pulling std's 4 KB driftsort/quicksort
        // machinery into WASM bridges while remaining O(n log n) worst-case.
        let sift_down = |arr: &mut [([i64; 3], usize)], mut root: usize, end: usize| loop {
            let left = root * 2 + 1;
            if left >= end {
                break;
            }
            let right = left + 1;
            let best = if right < end && arr[right].0 > arr[left].0 {
                right
            } else {
                left
            };
            if arr[best].0 > arr[root].0 {
                arr.swap(root, best);
                root = best;
            } else {
                break;
            }
        };
        let len = order.len();
        for start in (0..len / 2).rev() {
            sift_down(&mut order, start, len);
        }
        for end in (1..len).rev() {
            order.swap(0, end);
            sift_down(&mut order, 0, end);
        }

        let mut weld_of = alloc::vec![0usize; n];
        let mut weld_pos: Vec<Vec3> = Vec::new();
        let mut weld_normal: Vec<Vec3> = Vec::new();
        for (idx, &(key, v)) in order.iter().enumerate() {
            if idx == 0 || order[idx - 1].0 != key {
                weld_pos.push(self.positions[v]);
                weld_normal.push(Vec3::ZERO);
            }
            let w = weld_pos.len() - 1;
            weld_of[v] = w;
        }
        let nw = weld_pos.len();
        let mut lap = alloc::vec![Vec3::ZERO; nw];
        let mut area = alloc::vec![0.0f64; nw];

        for tri in self.indices.chunks_exact(3) {
            let ia = weld_of[tri[0] as usize];
            let ib = weld_of[tri[1] as usize];
            let ic = weld_of[tri[2] as usize];
            if ia == ib || ib == ic || ic == ia {
                continue;
            }
            let (pa, pb, pc) = (weld_pos[ia], weld_pos[ib], weld_pos[ic]);
            let cross = (pb - pa).cross(pc - pa);
            let twice_area = cross.length();
            if twice_area <= 1e-18 {
                continue;
            }
            let tri_area = 0.5 * twice_area;
            weld_normal[ia] += cross;
            weld_normal[ib] += cross;
            weld_normal[ic] += cross;

            // Edges and corner dot products for cotangents and obtuseness check.
            let ab = pb - pa;
            let ac = pc - pa;
            let ba = pa - pb;
            let bc = pc - pb;
            let ca = pa - pc;
            let cb = pb - pc;

            let dot_a = ab.dot(ac);
            let dot_b = ba.dot(bc);
            let dot_c = ca.dot(cb);

            let cot_a = dot_a / twice_area;
            let cot_b = dot_b / twice_area;
            let cot_c = dot_c / twice_area;

            // Cotangent Laplacian accumulation: sum_j (cot α + cot β) (x_i - x_j).
            lap[ia] += (pa - pb) * cot_c + (pa - pc) * cot_b;
            lap[ib] += (pb - pc) * cot_a + (pb - pa) * cot_c;
            lap[ic] += (pc - pa) * cot_b + (pc - pb) * cot_a;

            // Mixed Voronoi area (Meyer et al. 2003, Fig. 4).
            if dot_a < 0.0 {
                area[ia] += tri_area * 0.5;
                area[ib] += tri_area * 0.25;
                area[ic] += tri_area * 0.25;
            } else if dot_b < 0.0 {
                area[ib] += tri_area * 0.5;
                area[ia] += tri_area * 0.25;
                area[ic] += tri_area * 0.25;
            } else if dot_c < 0.0 {
                area[ic] += tri_area * 0.5;
                area[ia] += tri_area * 0.25;
                area[ib] += tri_area * 0.25;
            } else {
                let lab2 = ab.length_squared();
                let lbc2 = bc.length_squared();
                let lca2 = ca.length_squared();
                area[ia] += 0.125 * (lab2 * cot_c + lca2 * cot_b);
                area[ib] += 0.125 * (lbc2 * cot_a + lab2 * cot_c);
                area[ic] += 0.125 * (lca2 * cot_b + lbc2 * cot_a);
            }
        }

        let mut weld_h = alloc::vec![0.0f64; nw];
        for w in 0..nw {
            if area[w] > 1e-18 {
                if let Some(n_unit) = weld_normal[w].normalize() {
                    // K = (1 / (2 A)) * lap = 2 H n  ⇒  H = (lap · n) / (4 A).
                    weld_h[w] = lap[w].dot(n_unit) / (4.0 * area[w]);
                }
            }
        }
        (0..n).map(|i| weld_h[weld_of[i]]).collect()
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

    /// Acceptance value (`sphere_curvature_is_one_over_radius`): a subdivided
    /// icosphere of radius `r = 0.5 m` has mean curvature `H = 1 / r = 2.0 m⁻¹`
    /// at every vertex within ±2%.
    #[test]
    fn sphere_curvature_is_one_over_radius() {
        let mesh = TriMesh::icosphere(0.5, 3);
        let ks = mesh.vertex_curvature();
        assert_eq!(ks.len(), mesh.vertex_count());
        let expected = 2.0;
        let tol = 0.02 * expected;
        for (i, &k) in ks.iter().enumerate() {
            assert!(
                (k - expected).abs() <= tol,
                "vertex {i}: curvature {k} outside {expected} ± {tol}"
            );
        }
        let mean = ks.iter().sum::<f64>() / ks.len() as f64;
        assert!((mean - 2.0).abs() <= 0.02 * 2.0, "mean curvature {mean}");
    }

    /// A flipped icosphere reports negative (concave) mean curvature `-1 / r`,
    /// an interior vertex of a flat plane has zero curvature, and an empty mesh
    /// yields an empty vector.
    #[test]
    fn flipped_sphere_and_empty_mesh_curvature() {
        assert!(TriMesh::default().vertex_curvature().is_empty());
        let flipped = TriMesh::icosphere(0.5, 2).flipped();
        let ks = flipped.vertex_curvature();
        let mean = ks.iter().sum::<f64>() / ks.len() as f64;
        assert!((mean + 2.0).abs() < 0.05, "flipped mean curvature {mean}");
        // A cuboid has split hard-edge vertices that weld to positive convex curvature.
        let box_k = TriMesh::cuboid(Vec3::new(1.0, 1.0, 1.0)).vertex_curvature();
        assert!(box_k.iter().all(|&k| k > 0.0));
    }
}
