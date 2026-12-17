//! Deterministic `WGPT` binary scene packer for the WebGPU compute path-tracer prototype.
//!
//! Serializes a `TraceScene` (SAH BVH nodes, leaf-ordered triangles, BSDF materials,
//! spectral Fresnel LUTs, analytic lights, MIS spherical area lights, `E_ss` LUT, and
//! IES profiles) into 16-byte-aligned little-endian sections for direct WGSL upload.

use simbiguity_render::scene::{LightShape, LightSource, Scene, Shading};
use simbiguity_render::trace::{TraceScene, TraceTriangle};

use crate::webgpu_bvh::{build_gpu_bvh, GpuBvhNode};
pub(crate) use crate::webgpu_pack_lights::{
    pack_analytic_lights, pack_area_lights, pack_ess_lut, pack_ies_profiles,
};
#[cfg(test)]
pub(crate) use crate::webgpu_pack_shading::pack_materials_and_fresnel_luts;
pub(crate) use crate::webgpu_pack_shading::{pack_materials_with_cutoffs, push_f32, push_u32};

/// Magic word for `scene.bin` ("WGPT" in little-endian).
pub(crate) const MAGIC: u32 = 0x5747_5054;
/// Binary format version for `scene.bin`.
pub(crate) const VERSION: u32 = 1;

/// Summary statistics of a packed `TraceScene`.
#[derive(Debug, Clone)]
pub(crate) struct SceneExportStats {
    pub tri_count: usize,
    pub bvh_node_count: usize,
    pub bvh_max_depth: usize,
    pub mat_count: usize,
    pub light_count: usize,
    pub area_light_count: usize,
    pub fresnel_lut_count: usize,
    pub ies_profile_count: usize,
    pub total_bytes: usize,
    pub bsdf_counts: [usize; 9],
}

/// Computes `casts_shadow` per `TraceScene::materials` entry using the exact
/// same promoted-bulb logic as `TraceScene::from_scene`.
pub(crate) fn compute_casts_shadow_flags(scene: &Scene, expected_mats: usize) -> Vec<bool> {
    let mut promoted = vec![false; scene.nodes.len()];
    for &light in &scene.lights {
        let pos = match light {
            LightSource::Point { position, .. } | LightSource::Spot { position, .. } => {
                Some(position)
            }
            LightSource::Area {
                position,
                shape: LightShape::Sphere { .. },
                ies: None,
                ..
            } => Some(position),
            _ => None,
        };
        if let Some(position) = pos {
            for (i, node) in scene.nodes.iter().enumerate() {
                if promoted[i] || !node.visible || node.material.shading != Shading::Unlit {
                    continue;
                }
                let Some(mesh) = scene.meshes.get(node.mesh.0 as usize) else {
                    continue;
                };
                let bounds = mesh.bounds().transformed(&node.transform);
                let ext = (bounds.max - bounds.min) * 0.5;
                let radius = (ext.x + ext.y + ext.z) / 3.0;
                if (bounds.centre() - position).length() <= 0.01 && radius > 1e-4 && radius < 0.5 {
                    promoted[i] = true;
                    break;
                }
            }
        }
    }
    let mut out = Vec::with_capacity(expected_mats);
    for (idx, node) in scene.nodes.iter().enumerate() {
        if !node.visible || promoted[idx] || node.material.shading == Shading::Glow {
            continue;
        }
        if scene.meshes.get(node.mesh.0 as usize).is_some() {
            out.push(!(node.material.shading == Shading::Unlit && node.material.emissive > 0.0));
        }
    }
    out.resize(expected_mats, true);
    out
}

/// Packs 32-byte `GpuBvhNode` records (emitting a zero placeholder when empty).
pub(crate) fn pack_bvh_nodes(nodes: &[GpuBvhNode]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(nodes.len().max(1) * 32);
    if nodes.is_empty() {
        for _ in 0..8 {
            push_u32(&mut buf, 0);
        }
        return buf;
    }
    for n in nodes {
        push_f32(&mut buf, n.bmin[0]);
        push_f32(&mut buf, n.bmin[1]);
        push_f32(&mut buf, n.bmin[2]);
        push_u32(&mut buf, n.left_or_start);
        push_f32(&mut buf, n.bmax[0]);
        push_f32(&mut buf, n.bmax[1]);
        push_f32(&mut buf, n.bmax[2]);
        push_u32(&mut buf, n.right_or_count);
    }
    buf
}

/// Packs triangles reordered in BVH leaf order (112 bytes / 28 words per triangle)
/// with per-triangle barycentric alpha masks folded into `flags` bits `1..32`.
pub(crate) fn pack_triangles_with_alpha(
    triangles: &[TraceTriangle],
    order: &[u32],
    casts_shadow: &[bool],
    alpha_masks: &[u32],
) -> Vec<u8> {
    let mut buf = Vec::with_capacity(order.len().max(1) * 112);
    if order.is_empty() {
        for _ in 0..28 {
            push_u32(&mut buf, 0);
        }
        return buf;
    }
    for &orig_idx in order {
        let t = &triangles[orig_idx as usize];
        let p0 = t.p[0];
        let e1 = t.p[1] - p0;
        let e2 = t.p[2] - p0;
        let casts = u32::from(casts_shadow.get(t.material).copied().unwrap_or(true));
        let alpha_bits = alpha_masks.get(orig_idx as usize).copied().unwrap_or(0) & !1u32;
        let flags = casts | alpha_bits;
        // vec4 0: p0.xyz, mat_idx
        push_f32(&mut buf, p0.x as f32);
        push_f32(&mut buf, p0.y as f32);
        push_f32(&mut buf, p0.z as f32);
        push_u32(&mut buf, t.material as u32);
        // vec4 1: e1.xyz, flags
        push_f32(&mut buf, e1.x as f32);
        push_f32(&mut buf, e1.y as f32);
        push_f32(&mut buf, e1.z as f32);
        push_u32(&mut buf, flags);
        // vec4 2: e2.xyz, orig_idx
        push_f32(&mut buf, e2.x as f32);
        push_f32(&mut buf, e2.y as f32);
        push_f32(&mut buf, e2.z as f32);
        push_u32(&mut buf, orig_idx);
        // vec4 3..5: n0, n1, n2
        for nv in &t.n {
            push_f32(&mut buf, nv.x as f32);
            push_f32(&mut buf, nv.y as f32);
            push_f32(&mut buf, nv.z as f32);
            push_f32(&mut buf, 0.0);
        }
        // vec4 6: face_normal.xyz, 0
        push_f32(&mut buf, t.face_normal.x as f32);
        push_f32(&mut buf, t.face_normal.y as f32);
        push_f32(&mut buf, t.face_normal.z as f32);
        push_f32(&mut buf, 0.0);
    }
    buf
}

#[cfg(test)]
pub(crate) fn pack_triangles(
    triangles: &[TraceTriangle],
    order: &[u32],
    casts_shadow: &[bool],
) -> Vec<u8> {
    pack_triangles_with_alpha(triangles, order, casts_shadow, &[])
}

/// Writes the 20-word (80-byte) `WGPT` header before the packed buffer sections.
#[allow(clippy::too_many_arguments)]
fn write_scene_header(out: &mut Vec<u8>, stats: &SceneExportStats, offsets: [usize; 8]) {
    push_u32(out, MAGIC);
    push_u32(out, VERSION);
    push_u32(out, stats.bvh_node_count as u32);
    push_u32(out, stats.tri_count as u32);
    push_u32(out, stats.mat_count as u32);
    push_u32(out, stats.light_count as u32);
    push_u32(out, stats.area_light_count as u32);
    push_u32(out, stats.fresnel_lut_count as u32);
    push_u32(out, 1024);
    push_u32(out, stats.ies_profile_count as u32);
    for off in offsets {
        push_u32(out, off as u32);
    }
    push_u32(out, stats.total_bytes as u32);
    push_u32(out, 0);
}

/// Packs `trace` (from `scene`) into the binary `scene.bin` buffer.
pub(crate) fn pack_trace_scene(scene: &Scene, trace: &TraceScene) -> (Vec<u8>, SceneExportStats) {
    let (nodes, order, max_depth) = build_gpu_bvh(&trace.triangles);
    let casts_shadow = if trace.casts_shadow().len() == trace.materials.len() {
        trace.casts_shadow().to_vec()
    } else {
        compute_casts_shadow_flags(scene, trace.materials.len())
    };

    let bvh_bytes = pack_bvh_nodes(&nodes);
    let tri_bytes =
        pack_triangles_with_alpha(&trace.triangles, &order, &casts_shadow, trace.alpha_masks());
    let (mat_bytes, fresnel_bytes, fresnel_lut_count, bsdf_counts) =
        pack_materials_with_cutoffs(&trace.materials, &casts_shadow, trace.alpha_cutoffs());
    let light_bytes = pack_analytic_lights(&trace.lights);
    let area_bytes = pack_area_lights(trace);
    let ess_bytes = pack_ess_lut(trace);
    let ies_bytes = pack_ies_profiles(trace);

    let header_bytes = 20 * 4;
    let bvh_off = header_bytes;
    let tri_off = bvh_off + bvh_bytes.len();
    let mat_off = tri_off + tri_bytes.len();
    let light_off = mat_off + mat_bytes.len();
    let area_off = light_off + light_bytes.len();
    let fresnel_off = area_off + area_bytes.len();
    let ess_off = fresnel_off + fresnel_bytes.len();
    let ies_off = ess_off + ess_bytes.len();
    let total_bytes = ies_off + ies_bytes.len();

    let stats = SceneExportStats {
        tri_count: order.len(),
        bvh_node_count: nodes.len(),
        bvh_max_depth: max_depth,
        mat_count: trace.materials.len(),
        light_count: trace.lights.len(),
        area_light_count: trace.area_lights.len(),
        fresnel_lut_count,
        ies_profile_count: trace.ies_profiles.len(),
        total_bytes,
        bsdf_counts,
    };

    let mut out = Vec::with_capacity(total_bytes);
    write_scene_header(
        &mut out,
        &stats,
        [
            bvh_off,
            tri_off,
            mat_off,
            light_off,
            area_off,
            fresnel_off,
            ess_off,
            ies_off,
        ],
    );
    out.extend_from_slice(&bvh_bytes);
    out.extend_from_slice(&tri_bytes);
    out.extend_from_slice(&mat_bytes);
    out.extend_from_slice(&light_bytes);
    out.extend_from_slice(&area_bytes);
    out.extend_from_slice(&fresnel_bytes);
    out.extend_from_slice(&ess_bytes);
    out.extend_from_slice(&ies_bytes);

    (out, stats)
}
