//! Instanced shadow-caster helpers for [`crate::shadow_pass`].
//!
//! Includes shadow-casting [`crate::InstanceSet`] transforms in the shadow
//! pass's caster bounding volume and issues one frustum-culled instanced depth
//! draw per casting set using its coarsest LOD mesh.

use alloc::vec::Vec;

use simbiguity_math::{Mat4, Vec3};

use crate::commands::{CommandBuffer, Program, Uniform, INSTANCE_TRANSFORM_STRIDE};
use crate::cull::Frustum;
use crate::frame::mat;
#[cfg(feature = "shadow-cache")]
use crate::frame::CachedMeshBounds;
use crate::pick::Aabb;
use crate::scene::Scene;
#[cfg(feature = "shadow-cache")]
use crate::shadow_cache::{fnv_f64s, fnv_u64, planes_intersect_aabb};

/// Expands `bounds` to cover every shadow-casting [`crate::InstanceSet`] in `scene`.
pub(crate) fn append_instanced_caster_bounds(
    scene: &Scene,
    mesh_aabb: &impl Fn(usize) -> Aabb,
    mut bounds: Aabb,
) -> Aabb {
    for set in &scene.instance_sets {
        if !set.casts_shadow || set.transforms.is_empty() {
            continue;
        }
        let idx = set.mesh.0 as usize;
        if idx >= scene.meshes.len() {
            continue;
        }
        let local = mesh_aabb(idx);
        if local.is_empty() {
            continue;
        }
        let local_c = (local.min + local.max) * 0.5;
        let local_r = ((local.max - local.min) * 0.5).length();
        for t in &set.transforms {
            let s = t.scale.max(0.0);
            let c = t.translation + t.rotation.rotate(local_c * s);
            let ext = Vec3::new(local_r * s, local_r * s, local_r * s);
            bounds = bounds.including(c - ext).including(c + ext);
        }
    }
    bounds
}

/// Emits one frustum-culled instanced depth draw (`Program::InstancedDepth`)
/// per shadow-casting [`crate::InstanceSet`], supporting alpha-cutout shadows
/// for foliage leaf-card crowns (using detailed LOD0 on near cascade 0 for
/// crisp dappled leaf shadows and coarse LODs on distant cascades).
/// Emits zero commands when no set casts shadows.
pub(crate) fn draw_instanced_casters(
    scene: &Scene,
    view_proj: &Mat4,
    light: [f64; 4],
    cascade_idx: usize,
    out: &mut CommandBuffer,
) {
    if !scene
        .instance_sets
        .iter()
        .any(|s| s.casts_shadow && !s.transforms.is_empty())
    {
        return;
    }
    let frustum = Frustum::from_view_projection(view_proj);
    let mut switched = false;
    let mut alpha_active = false;
    let mut packed: Vec<[f32; INSTANCE_TRANSFORM_STRIDE]> = Vec::new();
    for set in &scene.instance_sets {
        if !set.casts_shadow || set.transforms.is_empty() {
            continue;
        }
        let cutoff = set.material.alpha_cutoff;
        // Near cascade 0 uses LOD0 for alpha-tested foliage so ground sunflecks
        // carry crisp dappled leaf silhouettes; distant cascades & opaque sets
        // use the coarsest LOD mesh to save depth-pass cost.
        let mesh_id = if cutoff > 0.0 && cascade_idx == 0 {
            set.mesh
        } else {
            set.lods.last().map_or(set.mesh, |l| l.mesh)
        };
        let Some(mesh) = scene.meshes.get(mesh_id.0 as usize) else {
            continue;
        };
        let count = mesh.indices.len() as u32;
        if count == 0 {
            continue;
        }
        let local = mesh.bounds();
        if local.is_empty() {
            continue;
        }
        let local_c = (local.min + local.max) * 0.5;
        let local_r = ((local.max - local.min) * 0.5).length();
        packed.clear();
        packed.reserve(set.transforms.len());
        for t in &set.transforms {
            let s = t.scale.max(0.0);
            let c = t.translation + t.rotation.rotate(local_c * s);
            let ext = Vec3::new(local_r * s, local_r * s, local_r * s);
            if frustum.intersects_aabb(&Aabb {
                min: c - ext,
                max: c + ext,
            }) {
                packed.push(t.pack(Vec3::ZERO));
            }
        }
        if packed.is_empty() {
            continue;
        }
        if !switched {
            out.push_op1(3, Program::InstancedDepth as u32);
            out.push_vec4(
                Uniform::ShadowLight,
                [
                    light[0] as f32,
                    light[1] as f32,
                    light[2] as f32,
                    light[3] as f32,
                ],
            );
            out.push_mat4(Uniform::ViewProj, mat(view_proj));
            out.push_vec4(Uniform::Foliage, [0.0; 4]);
            switched = true;
            alpha_active = false;
        }
        crate::shadow_pass::bind_alpha_cutout_shadow(&set.material, &mut alpha_active, out);
        out.push_op1(7, mesh_id.0);
        out.push_draw_instanced_transforms(count, &packed);
    }
    if switched {
        if alpha_active {
            out.push_vec4(Uniform::Foliage, [0.0; 4]);
        }
        out.push_op1(3, Program::Depth as u32);
    }
}

/// Mixes every shadow-casting [`crate::InstanceSet`] instance intersecting
/// `planes` into the running 64-bit shadow-view fingerprint `hash`.
#[cfg(feature = "shadow-cache")]
#[inline(never)]
pub(crate) fn fingerprint_instanced_casters(
    scene: &Scene,
    mesh_bounds: &[CachedMeshBounds],
    planes: &[[f64; 4]; 6],
    cascade_idx: usize,
    hash: &mut u64,
) {
    for (set_idx, set) in scene.instance_sets.iter().enumerate() {
        if !set.casts_shadow || set.transforms.is_empty() {
            continue;
        }
        let cutoff = set.material.alpha_cutoff;
        let mesh_id = if cutoff > 0.0 && cascade_idx == 0 {
            set.mesh
        } else {
            set.lods.last().map_or(set.mesh, |l| l.mesh)
        };
        let Some(mesh) = scene.meshes.get(mesh_id.0 as usize) else {
            continue;
        };
        if mesh.indices.is_empty() {
            continue;
        }
        let (local, version) = mesh_bounds.get(mesh_id.0 as usize).map_or_else(
            || (mesh.bounds(), 0u64),
            |mb| (mb.bounds, u64::from(mb.version)),
        );
        if local.is_empty() {
            continue;
        }
        let local_c = (local.min + local.max) * 0.5;
        let local_r = ((local.max - local.min) * 0.5).length();
        let mut count = 0u64;
        for t in &set.transforms {
            let s = t.scale.max(0.0);
            let c = t.translation + t.rotation.rotate(local_c * s);
            let ext = Vec3::new(local_r * s, local_r * s, local_r * s);
            if planes_intersect_aabb(
                planes,
                &Aabb {
                    min: c - ext,
                    max: c + ext,
                },
            ) {
                if count == 0 {
                    fnv_u64(hash, set_idx as u64);
                    fnv_u64(hash, u64::from(mesh_id.0));
                    fnv_u64(hash, mesh.indices.len() as u64);
                    fnv_u64(hash, version);
                    fnv_u64(
                        hash,
                        u64::from(if cutoff == 0.0 { 0 } else { cutoff.to_bits() }),
                    );
                    if cutoff > 0.0 {
                        for w in set.material.maps.words() {
                            fnv_u64(hash, u64::from(w));
                        }
                    }
                }
                fnv_f64s(
                    hash,
                    &[
                        t.translation.x,
                        t.translation.y,
                        t.translation.z,
                        t.rotation.x,
                        t.rotation.y,
                        t.rotation.z,
                        t.rotation.w,
                        t.scale,
                    ],
                );
                count += 1;
            }
        }
        if count > 0 {
            fnv_u64(hash, count);
        }
    }
}
