//! Construction of [`TraceScene`] from renderer [`Scene`]s or raw test parts,
//! including world-space triangle baking and per-node refit metadata.

use alloc::vec::Vec;

use simbiguity_geometry::{Aabb, Bvh};
use simbiguity_math::{Mat4, Vec3};

use crate::brdf::{exposure, multiscatter_lut};
use crate::mesh::{SURFACE_STRIDE, VERTEX_STRIDE};
use crate::pathtrace::basis;
use crate::scene::{LightSource, Node, Scene, Shading};
use crate::trace::bsdf::Bsdf;
#[cfg(feature = "trace-outdoor")]
use crate::trace::outdoor::{
    append_alpha_tested_triangles, append_outdoor_geometry, detect_alpha_cutoff, TraceBuilder,
};
use crate::trace::refit::{build_bvh_refit_data, hash_mat4, hash_mesh_vertices};
use crate::trace::scene::{SpectralMode, TraceMaterial, TraceScene, TraceTriangle};
use crate::trace::sphere_light::{collect_scene_lights, SphereLight};

/// Computes the inverse-transpose normal matrix for `transform`.
#[inline(never)]
pub(super) fn normal_matrix(transform: &Mat4) -> Mat4 {
    transform
        .inverse()
        .map(|inv| inv.transpose())
        .unwrap_or(*transform)
}

pub(super) struct SceneBuildAccum<'a> {
    pub(super) triangles: &'a mut Vec<TraceTriangle>,
    pub(super) tangents: &'a mut Vec<([Vec3; 3], f64)>,
    #[cfg_attr(not(feature = "trace-outdoor"), allow(dead_code))]
    pub(super) alpha_masks: &'a mut Vec<u32>,
    pub(super) boxes: &'a mut Vec<Aabb>,
    pub(super) node_ranges: &'a mut Vec<u32>,
    pub(super) materials: &'a mut Vec<TraceMaterial>,
    pub(super) casts_shadow: &'a mut Vec<bool>,
    pub(super) alpha_cutoffs: &'a mut Vec<f32>,
    pub(super) transmission_diffuse: &'a mut Vec<f32>,
    pub(super) needs_lut: &'a mut bool,
}

#[inline(never)]
fn xform_dir_norm(m: &Mat4, v: Vec3) -> Option<Vec3> {
    m.transform_vector(v).normalize()
}

#[inline(never)]
fn load_vertex(verts: &[f32], vi: u32, tf: &Mat4) -> Option<(Vec3, Vec3)> {
    let base = vi as usize * VERTEX_STRIDE;
    let &[x, y, z, nx, ny, nz] = verts.get(base..base + VERTEX_STRIDE)? else {
        return None;
    };
    Some((
        tf.transform_point(Vec3::new(f64::from(x), f64::from(y), f64::from(z))),
        Vec3::new(f64::from(nx), f64::from(ny), f64::from(nz)),
    ))
}

#[inline(never)]
fn load_tangent(surf: &[f32], vi: u32, tf: &Mat4) -> (Vec3, f64) {
    let base = vi as usize * SURFACE_STRIDE + 2;
    let Some(&[tx, ty, tz, tw]) = surf.get(base..base + 4) else {
        return (Vec3::X, 1.0);
    };
    let tk = Vec3::new(f64::from(tx), f64::from(ty), f64::from(tz));
    (xform_dir_norm(tf, tk).unwrap_or(Vec3::X), f64::from(tw))
}

/// Transforms a single mesh triangle `[i0, i1, i2]` into world space, writing
/// directly into caller storage and returning `false` if degenerate.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn transform_mesh_triangle(
    mesh: &crate::mesh::Mesh,
    tri: [u32; 3],
    transform: &Mat4,
    normal_mat: &Mat4,
    material: usize,
    has_surf: bool,
    out_tri: &mut TraceTriangle,
    out_tan: Option<&mut ([Vec3; 3], f64)>,
    out_box: &mut Aabb,
) -> bool {
    let Some((p0, n0)) = load_vertex(&mesh.vertices, tri[0], transform) else {
        return false;
    };
    let Some((p1, n1)) = load_vertex(&mesh.vertices, tri[1], transform) else {
        return false;
    };
    let Some((p2, n2)) = load_vertex(&mesh.vertices, tri[2], transform) else {
        return false;
    };
    let Some(face_normal) = (p1 - p0).cross(p2 - p0).normalize() else {
        return false;
    };
    *out_tri = TraceTriangle {
        p: [p0, p1, p2],
        n: [
            xform_dir_norm(normal_mat, n0).unwrap_or(face_normal),
            xform_dir_norm(normal_mat, n1).unwrap_or(face_normal),
            xform_dir_norm(normal_mat, n2).unwrap_or(face_normal),
        ],
        face_normal,
        material,
    };
    if let Some(dst_tan) = out_tan {
        *dst_tan = if has_surf {
            let (t0, w0) = load_tangent(&mesh.surface, tri[0], transform);
            let (t1, _) = load_tangent(&mesh.surface, tri[1], transform);
            let (t2, _) = load_tangent(&mesh.surface, tri[2], transform);
            ([t0, t1, t2], w0)
        } else {
            let (t, _) = basis(face_normal);
            ([t, t, t], 1.0)
        };
    }
    *out_box = Aabb::point(p0).including(p1).including(p2);
    true
}

/// Transforms `mesh`'s triangles into world space, either appending them
/// (`replace == None`) or overwriting `replace = Some((start, count))`
/// in place. Returns `false` only if an in-place refit saw a different
/// non-degenerate triangle count.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn write_node_triangles(
    mesh: &crate::mesh::Mesh,
    transform: &Mat4,
    material: usize,
    triangles: &mut Vec<TraceTriangle>,
    tangents: &mut Vec<([Vec3; 3], f64)>,
    boxes: &mut Vec<Aabb>,
    replace: Option<(usize, usize)>,
) -> bool {
    let normal_mat = normal_matrix(transform);
    let has_surf = mesh.has_surface();
    let has_tans = replace.is_none() || tangents.len() == triangles.len();
    let (mut cursor, end) = match replace {
        Some((start, count)) => {
            let end = start + count;
            if end > triangles.len() || end > boxes.len() {
                return false;
            }
            (start, end)
        }
        None => (0, 0),
    };
    let mut world_tri = TraceTriangle {
        p: [Vec3::ZERO; 3],
        n: [Vec3::Y; 3],
        face_normal: Vec3::Y,
        material,
    };
    let mut tangent = ([Vec3::X; 3], 1.0);
    let mut aabb = Aabb::EMPTY;
    for tri in mesh.indices.chunks_exact(3) {
        let &[i0, i1, i2] = tri else { continue };
        let tan_out = if has_tans { Some(&mut tangent) } else { None };
        if !transform_mesh_triangle(
            mesh,
            [i0, i1, i2],
            transform,
            &normal_mat,
            material,
            has_surf,
            &mut world_tri,
            tan_out,
            &mut aabb,
        ) {
            continue;
        }
        if replace.is_some() {
            if cursor >= end {
                return false;
            }
            if let (Some(dt), Some(db)) = (triangles.get_mut(cursor), boxes.get_mut(cursor)) {
                world_tri.material = dt.material;
                *dt = world_tri;
                *db = aabb;
            }
            if has_tans {
                if let Some(dn) = tangents.get_mut(cursor) {
                    *dn = tangent;
                }
            }
            cursor += 1;
        } else {
            triangles.push(world_tri);
            tangents.push(tangent);
            boxes.push(aabb);
        }
    }
    replace.is_none() || cursor == end
}

/// Transforms `mesh`'s triangles into world space and appends them to
/// `triangles`, `tangents`, and `boxes`.
pub(super) fn append_node_triangles(
    mesh: &crate::mesh::Mesh,
    transform: &Mat4,
    material: usize,
    triangles: &mut Vec<TraceTriangle>,
    tangents: &mut Vec<([Vec3; 3], f64)>,
    boxes: &mut Vec<Aabb>,
) {
    let _ = write_node_triangles(mesh, transform, material, triangles, tangents, boxes, None);
}

/// Resolves one visible scene node's material, shadow flag, alpha cutoff, and
/// emission, appending them to `acc` and returning `(mat_idx, alpha_cutoff)`.
#[inline(never)]
fn push_node_material(
    scene: &Scene,
    node: &Node,
    mesh: &crate::mesh::Mesh,
    tex_means: &[[f32; 3]],
    exp: f64,
    acc: &mut SceneBuildAccum<'_>,
) -> (usize, f32, crate::scene::Material) {
    let mat = crate::scene::resolve_textured_material(node.material, tex_means);
    #[cfg(feature = "surface-weather")]
    let mat = crate::surface_weather::apply_node_surface_weather(
        mat,
        mesh,
        &node.transform,
        &scene.surface_weather,
    );
    #[cfg(not(feature = "surface-weather"))]
    let _ = mesh;

    let mat_idx = acc.materials.len();
    let emission = match mat.shading {
        Shading::Unlit => [
            f64::from(mat.color[0]) / exp,
            f64::from(mat.color[1]) / exp,
            f64::from(mat.color[2]) / exp,
        ],
        _ if mat.emissive > 0.0 => {
            let s = f64::from(mat.emissive) / exp;
            [
                f64::from(mat.color[0]) * s,
                f64::from(mat.color[1]) * s,
                f64::from(mat.color[2]) * s,
            ]
        }
        _ => [0.0; 3],
    };
    if mat.multiscatter {
        *acc.needs_lut = true;
    }
    #[cfg(feature = "trace-outdoor")]
    let alpha_cutoff = if node.material.alpha_cutoff > 0.0 {
        node.material.alpha_cutoff
    } else if node.material.maps.packed_surface {
        0.0
    } else {
        detect_alpha_cutoff(&scene.textures, node.material.maps.albedo)
    };
    #[cfg(not(feature = "trace-outdoor"))]
    let alpha_cutoff = {
        let _ = scene;
        0.0
    };
    acc.materials.push(TraceMaterial {
        bsdf: Bsdf::from_material(&mat),
        emission,
        #[cfg(not(target_arch = "wasm32"))]
        measured: None,
    });
    acc.casts_shadow
        .push(!(node.material.shading == Shading::Unlit && node.material.emissive > 0.0));
    acc.alpha_cutoffs.push(alpha_cutoff);
    acc.transmission_diffuse.push(mat.transmission_diffuse);
    (mat_idx, alpha_cutoff, mat)
}

/// Appends one visible scene node's world-space triangles and records its
/// packed node-range fingerprint for incremental refit.
///
/// When `scene.mesh_wear(node.mesh)` carries non-zero per-vertex wear bytes,
/// folds per-triangle mean wear into at most 16 quantized derived materials
/// per base material so the reference path tracer matches the live wear shader.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn append_scene_node(
    scene: &Scene,
    node_idx: usize,
    node: &Node,
    mesh: &crate::mesh::Mesh,
    mat_idx: usize,
    alpha_cutoff: f32,
    base_resolved: crate::scene::Material,
    acc: &mut SceneBuildAccum<'_>,
) {
    let tri_start = acc.triangles.len();
    #[cfg(feature = "trace-outdoor")]
    {
        let alpha_tex = node
            .material
            .maps
            .albedo
            .and_then(|id| scene.textures.get(id.0 as usize));
        let mut builder = TraceBuilder {
            triangles: acc.triangles,
            tangents: acc.tangents,
            alpha_masks: acc.alpha_masks,
            boxes: acc.boxes,
            materials: acc.materials,
            casts_shadow: acc.casts_shadow,
            alpha_cutoffs: acc.alpha_cutoffs,
            transmission_diffuse: acc.transmission_diffuse,
            needs_lut: acc.needs_lut,
        };
        append_alpha_tested_triangles(
            mesh,
            &node.transform,
            mat_idx,
            alpha_tex,
            alpha_cutoff,
            &mut builder,
        );
    }
    #[cfg(not(feature = "trace-outdoor"))]
    {
        let _ = alpha_cutoff;
        append_node_triangles(
            mesh,
            &node.transform,
            mat_idx,
            acc.triangles,
            acc.tangents,
            acc.boxes,
        );
    }
    let tri_count = acc.triangles.len() - tri_start;
    let _ = base_resolved;

    let is_dynamic_mesh = scene.dynamic_meshes.contains(&node.mesh);
    let mesh_hash = if is_dynamic_mesh {
        hash_mesh_vertices(&mesh.vertices)
    } else {
        0
    };
    let tf_hash = hash_mat4(&node.transform);
    acc.node_ranges.extend_from_slice(&[
        node_idx as u32,
        node.mesh.0,
        tri_start as u32,
        tri_count as u32,
        mesh.vertices.len() as u32,
        mesh.indices.len() as u32,
        tf_hash as u32,
        (tf_hash >> 32) as u32,
        mesh_hash as u32,
        (mesh_hash >> 32) as u32,
        u32::from(is_dynamic_mesh),
    ]);
}

impl TraceScene {
    /// Builds a [`TraceScene`] directly from a renderer [`Scene`].
    ///
    /// Point lights paired with a small unlit bulb mesh centred on the same
    /// position are promoted to [`SphereLight`]s so MIS sees finite lamp
    /// geometry and bulbs do not occlude their own shadow rays.
    pub fn from_scene(scene: &Scene) -> TraceScene {
        let (lights, area_lights, promoted_nodes) = collect_scene_lights(scene);
        let mut triangles = Vec::new();
        let mut tangents = Vec::new();
        let mut alpha_masks = Vec::new();
        let mut boxes = Vec::new();
        let mut node_ranges = Vec::new();
        let mut materials = Vec::new();
        let mut casts_shadow = Vec::new();
        let mut alpha_cutoffs = Vec::new();
        let mut transmission_diffuse = Vec::new();
        let mut needs_lut = scene.energy_lut.is_some();
        let exp = exposure(scene.ev100).max(1e-12);
        let tex_means = crate::scene::texture_means(&scene.textures);

        let mut acc = SceneBuildAccum {
            triangles: &mut triangles,
            tangents: &mut tangents,
            alpha_masks: &mut alpha_masks,
            boxes: &mut boxes,
            node_ranges: &mut node_ranges,
            materials: &mut materials,
            casts_shadow: &mut casts_shadow,
            alpha_cutoffs: &mut alpha_cutoffs,
            transmission_diffuse: &mut transmission_diffuse,
            needs_lut: &mut needs_lut,
        };
        #[cfg(feature = "trace-wear")]
        let mut worn_pending = Vec::new();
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
            let (mat_idx, alpha_cutoff, base_resolved) =
                push_node_material(scene, node, mesh, &tex_means, exp, &mut acc);
            #[cfg(feature = "trace-wear")]
            let tri_start = acc.triangles.len();
            append_scene_node(
                scene,
                node_idx,
                node,
                mesh,
                mat_idx,
                alpha_cutoff,
                base_resolved,
                &mut acc,
            );
            #[cfg(feature = "trace-wear")]
            crate::trace::wear::push_pending_worn_mesh(
                scene,
                node.mesh,
                node.material.shading,
                mesh,
                mat_idx,
                alpha_cutoff,
                base_resolved,
                tri_start,
                acc.triangles.len() - tri_start,
                &mut worn_pending,
            );
        }

        // Append wear-derived materials AFTER all base node materials so base
        // indices `0..N` remain 1-to-1 with visible scene nodes.
        #[cfg(feature = "trace-wear")]
        let worn_material_base =
            crate::trace::wear::apply_pending_worn_materials(scene, worn_pending, &mut acc);

        #[cfg(feature = "trace-outdoor")]
        append_outdoor_geometry(
            scene,
            &tex_means,
            exp,
            &mut TraceBuilder {
                triangles: &mut triangles,
                tangents: &mut tangents,
                alpha_masks: &mut alpha_masks,
                boxes: &mut boxes,
                materials: &mut materials,
                casts_shadow: &mut casts_shadow,
                alpha_cutoffs: &mut alpha_cutoffs,
                transmission_diffuse: &mut transmission_diffuse,
                needs_lut: &mut needs_lut,
            },
        );

        let ess_lut = if needs_lut {
            scene
                .energy_lut
                .and_then(|id| scene.textures.get(id.0 as usize).cloned())
                .or_else(|| Some(multiscatter_lut()))
        } else {
            None
        };

        let bvh = Bvh::build(&boxes);
        let (refit_data, refit_ranges_off) =
            build_bvh_refit_data(&bvh, triangles.len(), &node_ranges);

        let mut trace = TraceScene {
            bvh,
            triangles,
            tangents,
            alpha_masks,
            materials,
            casts_shadow,
            alpha_cutoffs,
            transmission_diffuse,
            lights: Vec::new(),
            ies_profiles: Vec::new(),
            ies_avg_cd: Vec::new(),
            projector_texture_ids: Vec::new(),
            projector_textures: Vec::new(),
            area_lights: Vec::new(),
            sky: [0.0; 3],
            #[cfg(feature = "trace-outdoor")]
            sky_ibl: None,
            ev100: scene.ev100,
            ess_lut,
            caustic_map: None,
            boxes,
            refit_data,
            refit_ranges_off,
            stamp_gen: 0,
            last_dirty_bvh_nodes: Vec::new(),
            last_dirty_tri_slots: Vec::new(),
            spectral: SpectralMode::Rgb,
            fixed_wavelength_nm: None,
            #[cfg(not(target_arch = "wasm32"))]
            light_spectra: Vec::new(),
            #[cfg(feature = "trace-wear")]
            worn_material_base,
        };
        trace.sync_scene_lighting(scene, lights, area_lights, true);
        trace
    }

    /// Adds a mesh with `transform` and `material`, then rebuilds the BVH.
    /// Useful for building focused test scenes directly.
    pub fn from_parts(
        triangles: Vec<TraceTriangle>,
        materials: Vec<TraceMaterial>,
        lights: Vec<LightSource>,
        area_lights: Vec<SphereLight>,
        sky: [f64; 3],
    ) -> TraceScene {
        let boxes: Vec<Aabb> = triangles.iter().map(|t| Aabb::around(t.p)).collect();
        let needs_lut = materials.iter().any(|m| match m.bsdf {
            Bsdf::Clearcoat { multiscatter, .. }
            | Bsdf::AnisoGgx { multiscatter, .. }
            | Bsdf::Layered { multiscatter, .. }
            | Bsdf::Spectral { multiscatter, .. } => multiscatter,
            _ => false,
        });
        let casts_shadow = alloc::vec![true; materials.len()];
        let alpha_cutoffs = alloc::vec![0.0; materials.len()];
        let transmission_diffuse = alloc::vec![0.0; materials.len()];
        let bvh = Bvh::build(&boxes);
        let (refit_data, refit_ranges_off) = build_bvh_refit_data(&bvh, triangles.len(), &[]);
        TraceScene {
            bvh,
            triangles,
            tangents: Vec::new(),
            alpha_masks: Vec::new(),
            materials,
            casts_shadow,
            alpha_cutoffs,
            transmission_diffuse,
            lights,
            ies_profiles: Vec::new(),
            ies_avg_cd: Vec::new(),
            projector_texture_ids: Vec::new(),
            projector_textures: Vec::new(),
            area_lights,
            sky,
            #[cfg(feature = "trace-outdoor")]
            sky_ibl: None,
            ev100: 4.0,
            ess_lut: needs_lut.then(multiscatter_lut),
            caustic_map: None,
            boxes,
            refit_data,
            refit_ranges_off,
            stamp_gen: 0,
            last_dirty_bvh_nodes: Vec::new(),
            last_dirty_tri_slots: Vec::new(),
            spectral: SpectralMode::Rgb,
            fixed_wavelength_nm: None,
            #[cfg(not(target_arch = "wasm32"))]
            light_spectra: Vec::new(),
            #[cfg(feature = "trace-wear")]
            worn_material_base: Vec::new(),
        }
    }
}
