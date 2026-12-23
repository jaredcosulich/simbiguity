//! Per-triangle wear material bucketing for [`crate::trace::TraceScene`].

use alloc::vec::Vec;

use crate::mesh::Mesh;
use crate::scene::{Material, MeshId, Scene, Shading};
use crate::trace::bsdf::Bsdf;
use crate::trace::build::SceneBuildAccum;
use crate::trace::scene::TraceMaterial;

/// Deferred per-node wear assignment collected while building base materials.
pub(super) struct PendingWornMesh {
    pub(super) mesh_idx: usize,
    pub(super) mat_idx: usize,
    pub(super) alpha_cutoff: f32,
    pub(super) base_resolved: Material,
    pub(super) tri_start: usize,
    pub(super) tri_count: usize,
}

/// Records `node` for deferred wear-material bucketing if it is an opaque PBR
/// mesh carrying non-zero RGBA8 vertex wear bytes.
#[allow(clippy::too_many_arguments)]
pub(super) fn push_pending_worn_mesh(
    scene: &Scene,
    mesh_id: MeshId,
    shading: Shading,
    mesh: &Mesh,
    mat_idx: usize,
    alpha_cutoff: f32,
    base_resolved: Material,
    tri_start: usize,
    tri_count: usize,
    pending: &mut Vec<PendingWornMesh>,
) {
    let wear_bytes = scene.mesh_wear(mesh_id);
    if shading == Shading::Pbr
        && wear_bytes.len() == mesh.vertex_count() * 4
        && wear_bytes.iter().any(|&b| b != 0)
    {
        pending.push(PendingWornMesh {
            mesh_idx: mesh_id.0 as usize,
            mat_idx,
            alpha_cutoff,
            base_resolved,
            tri_start,
            tri_count,
        });
    }
}

/// Appends wear-derived materials after all base node materials and returns the
/// `(derived_material_index, base_material_index)` mapping table.
pub(super) fn apply_pending_worn_materials(
    scene: &Scene,
    pending: Vec<PendingWornMesh>,
    acc: &mut SceneBuildAccum<'_>,
) -> Vec<(usize, usize)> {
    let mut worn_material_base = Vec::new();
    for item in pending {
        let mesh = &scene.meshes[item.mesh_idx];
        let wear_bytes = scene.mesh_wear(MeshId(item.mesh_idx as u32));
        assign_worn_triangle_materials(
            mesh,
            item.mat_idx,
            item.alpha_cutoff,
            item.base_resolved,
            wear_bytes,
            item.tri_start,
            item.tri_count,
            acc,
            &mut worn_material_base,
        );
    }
    worn_material_base
}

/// Folds per-triangle mean RGBA8 vertex wear into at most 16 derived
/// [`TraceMaterial`]s (a 4×4 quantization over the mesh's two dominant wear
/// channels) and reassigns the already-appended triangles' `material` slots.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn assign_worn_triangle_materials(
    mesh: &Mesh,
    base_mat_idx: usize,
    alpha_cutoff: f32,
    base_resolved: Material,
    wear_bytes: &[u8],
    tri_start: usize,
    tri_count: usize,
    acc: &mut SceneBuildAccum<'_>,
    worn_material_base: &mut Vec<(usize, usize)>,
) {
    let mut ch_max = [0u8; 4];
    for px in wear_bytes.chunks_exact(4) {
        for c in 0..4 {
            ch_max[c] = ch_max[c].max(px[c]);
        }
    }
    let (mut c0, mut c1) = (0usize, 1usize);
    for c in 0..4 {
        if ch_max[c] > ch_max[c0] {
            c1 = c0;
            c0 = c;
        } else if c != c0 && ch_max[c] >= ch_max[c1] {
            c1 = c;
        }
    }

    let mut bucket_sum = [[0u32; 4]; 16];
    let mut bucket_cnt = [0u32; 16];

    for (ti, tri) in mesh.indices.chunks_exact(3).enumerate() {
        let mut s = [0u32; 4];
        for &vi in tri {
            let off = (vi as usize) * 4;
            if off + 4 <= wear_bytes.len() {
                for c in 0..4 {
                    s[c] += u32::from(wear_bytes[off + c]);
                }
            }
        }
        let b = ((((s[c0] * 3 + 382) / 765) as usize).min(3) << 2)
            | (((s[c1] * 3 + 382) / 765) as usize).min(3);
        for c in 0..4 {
            bucket_sum[b][c] += s[c];
        }
        bucket_cnt[b] += 1;
        if ti < tri_count {
            acc.triangles[tri_start + ti].material = b;
        }
    }

    let base_emission = acc.materials[base_mat_idx].emission;
    #[cfg(not(target_arch = "wasm32"))]
    let base_measured = acc.materials[base_mat_idx].measured.clone();
    let base_shadow = acc.casts_shadow[base_mat_idx];
    let mut bucket_mat = [base_mat_idx; 16];
    for b in 0..16 {
        let cnt = bucket_cnt[b];
        if cnt == 0 {
            continue;
        }
        let sum = bucket_sum[b];
        if sum[0] + sum[1] + sum[2] + sum[3] == 0 {
            continue;
        }
        let inv = 1.0 / (cnt as f32 * 765.0);
        let mean_w = [
            sum[0] as f32 * inv,
            sum[1] as f32 * inv,
            sum[2] as f32 * inv,
            sum[3] as f32 * inv,
        ];
        let worn_mat = crate::wear::apply_wear_to_material(base_resolved, mean_w);
        if worn_mat.multiscatter {
            *acc.needs_lut = true;
        }
        let idx = acc.materials.len();
        bucket_mat[b] = idx;
        worn_material_base.push((idx, base_mat_idx));
        acc.materials.push(TraceMaterial {
            bsdf: Bsdf::from_material(&worn_mat),
            emission: base_emission,
            #[cfg(not(target_arch = "wasm32"))]
            measured: base_measured.clone(),
        });
        acc.casts_shadow.push(base_shadow);
        acc.alpha_cutoffs.push(alpha_cutoff);
        acc.transmission_diffuse.push(worn_mat.transmission_diffuse);
    }

    for dst in &mut acc.triangles[tri_start..tri_start + tri_count] {
        dst.material = bucket_mat[dst.material];
    }
}
