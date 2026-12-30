//! In-place dirty-node BVH and triangle refit for animated [`TraceScene`] instances.

use alloc::vec::Vec;

use simbiguity_geometry::Bvh;
use simbiguity_math::Mat4;

use crate::brdf::PI;
use crate::scene::{LightSource, Scene, Shading, Texture};
use crate::trace::build::write_node_triangles;
use crate::trace::scene::{TraceScene, NODE_RANGE_STRIDE};
use crate::trace::sphere_light::collect_scene_lights;

/// Fast deterministic FNV-1a 64-bit hash over a dynamic mesh's vertex floats
/// (`pos + normal`), used to detect whether a deforming mesh (e.g. XPBD cloth)
/// changed since the last BVH refit.
#[inline(never)]
pub(super) fn hash_mesh_vertices(verts: &[f32]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &v in verts {
        let bits = if v == 0.0 { 0u32 } else { v.to_bits() };
        h ^= u64::from(bits);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Fast deterministic FNV-1a 64-bit hash over a node's 4×4 world transform.
#[inline(never)]
pub(super) fn hash_mat4(m: &Mat4) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &v in &m.m {
        let bits = if v == 0.0 { 0u64 } else { v.to_bits() };
        h ^= bits;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Builds the single packed `refit_data` buffer holding:
/// `[bvh_parents (N), node_stamps (N), tri_to_leaf (T), tri_to_slot (T), node_ranges]`
/// and returns `(refit_data, ranges_off)`.
#[inline(never)]
pub(super) fn build_bvh_refit_data(
    bvh: &Bvh,
    tri_count: usize,
    node_ranges: &[u32],
) -> (Vec<u32>, usize) {
    let nodes = bvh.nodes();
    let order = bvh.order();
    let n = nodes.len();
    let leaf_off = 2 * n;
    let slot_off = leaf_off + tri_count;
    let ranges_off = slot_off + tri_count;
    let mut data = Vec::with_capacity(ranges_off + node_ranges.len());
    data.resize(n, u32::MAX);
    data.resize(ranges_off, 0);
    for (idx, node) in nodes.iter().enumerate() {
        let idx_u32 = idx as u32;
        if node.is_leaf() {
            let start = node.start as usize;
            let end = (start + node.count as usize).min(order.len());
            if let Some(slice) = order.get(start..end) {
                for (k, &orig) in slice.iter().enumerate() {
                    let ti = orig as usize;
                    if ti < tri_count {
                        if let Some(dst) = data.get_mut(leaf_off + ti) {
                            *dst = idx_u32;
                        }
                        if let Some(dst) = data.get_mut(slot_off + ti) {
                            *dst = (start + k) as u32;
                        }
                    }
                }
            }
        } else {
            if let Some(dst) = data.get_mut(node.start as usize) {
                *dst = idx_u32;
            }
            if let Some(dst) = data.get_mut(node.right as usize) {
                *dst = idx_u32;
            }
        }
    }
    data.extend_from_slice(node_ranges);
    (data, ranges_off)
}

/// Compact deterministic ascending sort for `u32` indices, reusing the shared
/// `simbiguity_core::sort::heapsort_by` implementation in WASM.
pub(super) fn sort_u32_asc(slice: &mut [u32]) {
    simbiguity_core::sort::heapsort_by(slice, u32::cmp);
}

fn u64_from_pair(lo: u32, hi: u32) -> u64 {
    u64::from(lo) | (u64::from(hi) << 32)
}

/// Copies each unique projector texture referenced by `lights` out of `textures`
/// into parallel `(ids, dst)` vectors.
#[inline(never)]
fn collect_projector_textures(
    lights: &[LightSource],
    textures: &[Texture],
    ids: &mut Vec<u32>,
    dst: &mut Vec<Texture>,
) {
    ids.clear();
    dst.clear();
    for light in lights {
        if let Some(id) = light.projected_image() {
            if !ids.contains(&id.0) {
                if let Some(tex) = textures.get(id.0 as usize) {
                    ids.push(id.0);
                    dst.push(tex.clone());
                }
            }
        }
    }
}

impl TraceScene {
    /// Single-pass topology check + in-place triangle refit + dirty ancestor
    /// BVH bottom-up refit. Returns `false` whenever any structural mismatch
    /// requires [`Self::from_scene`] to rebuild the scene from scratch.
    #[inline(never)]
    fn refit_dirty_nodes_in_place(&mut self, scene: &Scene, promoted_nodes: &[bool]) -> bool {
        let n_bvh = self.bvh.nodes().len();
        let n_tri = self.triangles.len();
        let ranges_off = 2 * n_bvh + 2 * n_tri;
        if self.refit_ranges_off != ranges_off
            || self.refit_data.len() < ranges_off
            || self.boxes.len() != n_tri
        {
            return false;
        }
        let range_count = (self.refit_data.len() - ranges_off) / NODE_RANGE_STRIDE;
        #[cfg(feature = "trace-wear")]
        let base_mat_count = self
            .materials
            .len()
            .saturating_sub(self.worn_material_base.len());
        #[cfg(not(feature = "trace-wear"))]
        let base_mat_count = self.materials.len();
        if range_count != base_mat_count {
            return false;
        }
        let ranges_cover_all = if range_count == 0 {
            n_tri == 0
        } else {
            let last = ranges_off + (range_count - 1) * NODE_RANGE_STRIDE;
            matches!(
                self.refit_data.get(last + 2..last + 4),
                Some(&[s0, s1]) if (s0 + s1) as usize == n_tri
            )
        };
        if !ranges_cover_all {
            return false;
        }

        let leaf_off = 2 * n_bvh;
        let slot_off = leaf_off + n_tri;
        let Some((prefix, ranges)) = self.refit_data.split_at_mut_checked(ranges_off) else {
            return false;
        };
        if self.stamp_gen == u32::MAX {
            if let Some(stamps) = prefix.get_mut(n_bvh..leaf_off) {
                stamps.fill(0);
            }
            self.stamp_gen = 1;
        } else {
            self.stamp_gen += 1;
        }
        let stamp = self.stamp_gen;

        let mut range_iter = ranges.chunks_exact_mut(NODE_RANGE_STRIDE);
        let mut range_idx = 0usize;
        for (node_idx, node) in scene.nodes.iter().enumerate() {
            if !node.visible
                || promoted_nodes.get(node_idx).copied().unwrap_or(false)
                || node.material.shading == Shading::Glow
            {
                continue;
            }
            let Some(mesh) = scene.meshes.get(node.mesh.0 as usize) else {
                continue;
            };
            let Some(
                [r_node, r_mesh, r_start, r_cnt, r_vlen, r_ilen, tf_lo, tf_hi, mh_lo, mh_hi, r_dyn],
            ) = range_iter.next()
            else {
                return false;
            };
            if *r_node as usize != node_idx
                || *r_mesh != node.mesh.0
                || *r_vlen as usize != mesh.vertices.len()
                || *r_ilen as usize != mesh.indices.len()
            {
                return false;
            }
            let was_dynamic = *r_dyn != 0;
            let is_dynamic = was_dynamic || scene.dynamic_meshes.contains(&node.mesh);
            let tf_hash = hash_mat4(&node.transform);
            let mesh_hash = if is_dynamic {
                hash_mesh_vertices(&mesh.vertices)
            } else {
                0
            };
            let dirty = tf_hash != u64_from_pair(*tf_lo, *tf_hi)
                || (is_dynamic && (!was_dynamic || mesh_hash != u64_from_pair(*mh_lo, *mh_hi)));
            if dirty {
                let tri_start = *r_start as usize;
                let tri_count = *r_cnt as usize;
                if !write_node_triangles(
                    mesh,
                    &node.transform,
                    range_idx,
                    &mut self.triangles,
                    &mut self.tangents,
                    &mut self.boxes,
                    Some((tri_start, tri_count)),
                ) {
                    return false;
                }
                *tf_lo = tf_hash as u32;
                *tf_hi = (tf_hash >> 32) as u32;
                *mh_lo = mesh_hash as u32;
                *mh_hi = (mesh_hash >> 32) as u32;
                *r_dyn = u32::from(is_dynamic);

                for ti in tri_start..tri_start + tri_count {
                    if let Some(&slot) = prefix.get(slot_off + ti) {
                        self.last_dirty_tri_slots.push(slot);
                    }
                    let mut cur = prefix.get(leaf_off + ti).copied().unwrap_or(u32::MAX);
                    while cur != u32::MAX {
                        let ci = cur as usize;
                        let Some(st) = prefix.get_mut(n_bvh + ci) else {
                            break;
                        };
                        if *st == stamp {
                            break;
                        }
                        *st = stamp;
                        self.last_dirty_bvh_nodes.push(cur);
                        cur = prefix.get(ci).copied().unwrap_or(u32::MAX);
                    }
                }
            }
            range_idx += 1;
        }
        if range_idx != range_count {
            return false;
        }
        if !self.last_dirty_bvh_nodes.is_empty() {
            // Sort ascending, reverse to descending for bottom-up BVH refit, then
            // reverse back to ascending so sparse GPU packing emits ordered runs.
            sort_u32_asc(&mut self.last_dirty_bvh_nodes);
            self.last_dirty_bvh_nodes.reverse();
            if !self
                .bvh
                .refit_nodes_descending(&self.last_dirty_bvh_nodes, &self.boxes)
            {
                return false;
            }
            self.last_dirty_bvh_nodes.reverse();
            sort_u32_asc(&mut self.last_dirty_tri_slots);
        }
        true
    }

    /// Updates analytic lights, area lights, IES tables, sky, and exposure.
    #[inline(never)]
    pub(super) fn sync_scene_lighting(
        &mut self,
        scene: &Scene,
        lights: Vec<crate::scene::LightSource>,
        area_lights: Vec<crate::trace::SphereLight>,
        force_ies: bool,
    ) {
        self.lights = lights;
        self.area_lights = area_lights;
        if force_ies || self.ies_profiles.len() != scene.ies_profiles.len() {
            self.ies_profiles = scene.ies_profiles.clone();
            self.ies_avg_cd = scene
                .ies_profiles
                .iter()
                .map(|p| p.total_lumens() / (4.0 * PI))
                .collect();
        }
        collect_projector_textures(
            &self.lights,
            &scene.textures,
            &mut self.projector_texture_ids,
            &mut self.projector_textures,
        );
        self.sky = if scene.ambient_lux > 0.0 {
            [scene.ambient_lux / PI; 3]
        } else {
            [0.0; 3]
        };
        #[cfg(feature = "trace-outdoor")]
        {
            self.sky_ibl = crate::trace::outdoor_ocean::trace_outdoor_sky_ibl(scene);
        }
        self.ev100 = scene.ev100;
    }

    /// Refits only dirty (moved or deforming) scene nodes' world-space
    /// triangles, normals, tangents, lights, and ancestor BVH bounding boxes
    /// in-place from an animated `scene`, leaving static nodes untouched.
    ///
    /// Returns `true` when the scene's triangle topology matched and only dirty
    /// nodes were refitted without rebuilding SAH splits. Returns `false`
    /// after performing a full [`Self::from_scene`] rebuild when node
    /// visibility, mesh bindings, or triangle counts changed.
    #[inline(never)]
    pub fn refit_from_scene(&mut self, scene: &Scene) -> bool {
        let (lights, area_lights, promoted_nodes) = collect_scene_lights(scene);
        self.last_dirty_bvh_nodes.clear();
        self.last_dirty_tri_slots.clear();
        if !self.refit_dirty_nodes_in_place(scene, &promoted_nodes) {
            let spectral = self.spectral;
            let fixed_wavelength_nm = self.fixed_wavelength_nm;
            *self = Self::from_scene(scene);
            self.spectral = spectral;
            self.fixed_wavelength_nm = fixed_wavelength_nm;
            return false;
        }
        self.sync_scene_lighting(scene, lights, area_lights, false);
        true
    }
}

#[cfg(test)]
mod tests {
    use simbiguity_geometry::Ray;
    use simbiguity_math::{Mat4, Vec3};

    use crate::mesh::Mesh;
    use crate::scene::{LightSource, Material, Scene};
    use crate::trace::TraceScene;

    fn animated_scene() -> Scene {
        let mut scene = Scene::new();
        let cube = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        scene.add_node(
            cube,
            Mat4::translation(Vec3::new(0.0, 0.5, 0.0)),
            Material::pbr([0.8, 0.2, 0.2], 0.7, 0.0),
        );
        scene.add_node(
            cube,
            Mat4::translation(Vec3::new(4.0, 0.5, 0.0)),
            Material::pbr([0.2, 0.8, 0.2], 0.7, 0.0),
        );
        scene.lights.push(LightSource::Point {
            position: Vec3::new(0.0, 3.0, 0.0),
            lumens: 1500.0,
            range: 0.0,
            color: [1.0, 0.9, 0.8],
        });
        scene
    }

    /// Refitting after moving a node and light updates BVH intersection hits
    /// and light coordinates in-place and returns true.
    #[test]
    fn refit_from_scene_updates_moved_geometry_and_lights_in_place() {
        let mut scene = animated_scene();
        let mut trace = TraceScene::from_scene(&scene);

        // Move node 0 from x=0 to x=-3 and shift light 0 to x=-2.
        scene.nodes[0].transform = Mat4::translation(Vec3::new(-3.0, 0.5, 0.0));
        scene.lights[0] = LightSource::Point {
            position: Vec3::new(-2.0, 3.0, 0.0),
            lumens: 1500.0,
            range: 0.0,
            color: [1.0, 0.9, 0.8],
        };
        assert!(trace.refit_from_scene(&scene));

        let ray_old = Ray::new(Vec3::new(0.0, 0.5, 4.0), -Vec3::Z);
        assert!(trace.intersect(&ray_old, 20.0).is_none());

        let ray_new = Ray::new(Vec3::new(-3.0, 0.5, 4.0), -Vec3::Z);
        let hit = trace
            .intersect(&ray_new, 20.0)
            .expect("moved box must be hit after BVH refit");
        assert!((hit.distance - 3.5).abs() < 1e-6);
        assert_eq!(hit.material, 0);

        match trace.lights[0] {
            LightSource::Point { position, .. } => assert_eq!(position, Vec3::new(-2.0, 3.0, 0.0)),
            _ => panic!("expected point light"),
        }
    }

    /// Hiding a node changes triangle topology, so refit_from_scene falls back
    /// to a full rebuild and returns false.
    #[test]
    fn refit_from_scene_rebuilds_when_topology_changes() {
        let mut scene = animated_scene();
        let mut trace = TraceScene::from_scene(&scene);
        let tris_before = trace.triangles.len();

        scene.nodes[1].visible = false;
        assert!(!trace.refit_from_scene(&scene));
        assert!(trace.triangles.len() < tris_before);
        let ray_hidden = Ray::new(Vec3::new(4.0, 0.5, 4.0), -Vec3::Z);
        assert!(trace.intersect(&ray_hidden, 20.0).is_none());
    }

    /// Calling update_lights_from_scene directly refreshes lights, sky radiance,
    /// and camera EV100 in-place without rebuilding BVH geometry.
    #[test]
    fn update_lights_from_scene_refreshes_lights_sky_and_ev100() {
        let mut scene = animated_scene();
        let mut trace = TraceScene::from_scene(&scene);
        let tri_count = trace.triangles.len();

        scene.lights[0] = LightSource::Point {
            position: Vec3::new(1.5, 2.2, -1.0),
            lumens: 3200.0,
            range: 12.0,
            color: [0.9, 0.95, 1.0],
        };
        scene.ambient_lux = 18.0;
        scene.ev100 = 7.5;

        trace.update_lights_from_scene(&scene);
        assert_eq!(trace.triangles.len(), tri_count);
        assert!((trace.ev100 - 7.5).abs() < 1e-6);
        assert!((trace.sky[0] - 18.0 / core::f64::consts::PI).abs() < 1e-6);
        match trace.lights[0] {
            LightSource::Point {
                position, lumens, ..
            } => {
                assert_eq!(position, Vec3::new(1.5, 2.2, -1.0));
                assert!((lumens - 3200.0).abs() < 1e-6);
            }
            _ => panic!("expected updated point light"),
        }
    }

    /// `hash_mesh_vertices` normalizes `-0.0` to `+0.0` and changes whenever
    /// any vertex coordinate deforms, while `sort_u32_asc` sorts ascending.
    #[test]
    fn hash_mesh_vertices_and_sort_u32_behave_deterministically() {
        use super::{hash_mat4, hash_mesh_vertices, sort_u32_asc};
        assert_eq!(
            hash_mesh_vertices(&[0.0, 1.0, -2.0]),
            hash_mesh_vertices(&[-0.0, 1.0, -2.0])
        );
        assert_ne!(
            hash_mesh_vertices(&[0.0, 1.0, -2.0]),
            hash_mesh_vertices(&[0.0, 1.001, -2.0])
        );
        assert_ne!(
            hash_mat4(&Mat4::IDENTITY),
            hash_mat4(&Mat4::translation(Vec3::new(0.0, 1.0, 0.0)))
        );
        let mut empty: [u32; 0] = [];
        sort_u32_asc(&mut empty);
        let mut vals = [9u32, 3, 7, 3, 1, 8, 2];
        sort_u32_asc(&mut vals);
        assert_eq!(vals, [1, 2, 3, 3, 7, 8, 9]);
    }

    /// Dynamic mesh vertex deformations mark only that mesh's triangles and
    /// ancestor BVH nodes dirty, while untouched frames report empty dirty sets.
    #[test]
    fn refit_from_scene_tracks_dynamic_mesh_vertex_deformation_selectively() {
        let mut scene = animated_scene();
        let cloth_mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(0.5, 1.0, 0.05)));
        scene.dynamic_meshes.push(cloth_mesh);
        scene.add_node(
            cloth_mesh,
            Mat4::translation(Vec3::new(-4.0, 1.0, 0.0)),
            Material::pbr([0.9, 0.9, 0.85], 0.8, 0.0),
        );
        let mut trace = TraceScene::from_scene(&scene);
        let total_tris = trace.triangles.len();
        let cloth_tris = scene.meshes[cloth_mesh.0 as usize].indices.len() / 3;

        // Static frame with no edits -> empty dirty sets.
        assert!(trace.refit_from_scene(&scene));
        assert!(trace.last_dirty_bvh_nodes().is_empty());
        assert!(trace.last_dirty_tri_slots().is_empty());

        // Deform cloth mesh vertices in-place (simulating XPBD curtain breeze).
        for chunk in scene.meshes[cloth_mesh.0 as usize]
            .vertices
            .chunks_exact_mut(6)
        {
            chunk[2] += 0.25;
        }
        assert!(trace.refit_from_scene(&scene));
        assert_eq!(trace.last_dirty_tri_slots().len(), cloth_tris);
        assert!(trace.last_dirty_tri_slots().len() < total_tris);
        assert!(!trace.last_dirty_bvh_nodes().is_empty());
        assert!(trace.last_dirty_bvh_nodes().len() <= trace.bvh().nodes().len());
        // Verify sorted ascending order for sparse run coalescing.
        assert!(trace.last_dirty_bvh_nodes().windows(2).all(|w| w[0] < w[1]));
        assert!(trace.last_dirty_tri_slots().windows(2).all(|w| w[0] < w[1]));
    }

    /// `collect_projector_textures` deduplicates shared projector slide textures
    /// and `refit_from_scene` / `update_lights_from_scene` refresh or clear them.
    #[test]
    fn sync_scene_lighting_collects_deduplicated_projector_textures_on_refit() {
        use crate::scene::{Texture, TextureId};
        let mut scene = animated_scene();
        let tex_id = scene.add_texture(Texture {
            width: 2,
            height: 1,
            pixels: alloc::vec![255, 0, 0, 255, 0, 0, 255, 255],
            srgb: false,
        });
        let make_proj = |x: f64| LightSource::Projector {
            position: Vec3::new(x, 2.0, 2.0),
            direction: -Vec3::Z,
            lux: 50.0,
            throw: 2.0,
            half_width: 0.5,
            half_height: 0.5,
            image: tex_id,
            blur: 0.0,
            range: f64::INFINITY,
            color: [1.0; 3],
        };
        scene.lights.push(make_proj(0.0));
        scene.lights.push(make_proj(1.0));
        // Out-of-bounds texture id is ignored cleanly.
        scene.lights.push(LightSource::Projector {
            position: Vec3::new(2.0, 2.0, 2.0),
            direction: -Vec3::Z,
            lux: 50.0,
            throw: 2.0,
            half_width: 0.5,
            half_height: 0.5,
            image: TextureId(99),
            blur: 0.0,
            range: f64::INFINITY,
            color: [1.0; 3],
        });

        let mut trace = TraceScene::from_scene(&scene);
        assert_eq!(trace.projector_textures.len(), 1);
        assert_eq!(trace.projector_texture(tex_id).unwrap().width, 2);
        assert!(trace.projector_texture(TextureId(99)).is_none());

        // Removing projectors clears stored textures on light update.
        scene.lights.truncate(1);
        trace.update_lights_from_scene(&scene);
        assert!(trace.projector_textures.is_empty());
        assert!(trace.projector_texture(tex_id).is_none());
    }
}
