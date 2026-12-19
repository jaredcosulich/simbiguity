//! Flattens [`Terrain`] clipmaps into world-space [`TraceTriangle`]s
//! matching `terrain.vert`.

use simbiguity_math::{float, Vec3};

use crate::clipmap::Terrain;
use crate::mesh::Mesh;
use crate::scene::{Material, Scene};
use crate::terrain_material::{
    dominant_splat_layer, TERRAIN_LAYER_COUNT, TERRAIN_LAYER_LINEAR_COLOR, TERRAIN_LAYER_ROUGHNESS,
};
use crate::trace::outdoor::TraceBuilder;

pub(super) fn append_terrain_clipmap(
    scene: &Scene,
    tex_means: &[[f32; 3]],
    exp: f64,
    out: &mut TraceBuilder<'_>,
) {
    let Some(terrain) = &scene.terrain else {
        return;
    };
    if !terrain.visible {
        return;
    }
    let mat = crate::scene::resolve_textured_material(terrain.material, tex_means);
    let mat_idx = out.push_material(&mat, exp, true, 0.0);
    let layer_mats: Option<[usize; TERRAIN_LAYER_COUNT]> =
        terrain.clipmap.layered_splat.then(|| {
            core::array::from_fn(|layer| {
                let lm = Material::pbr(
                    TERRAIN_LAYER_LINEAR_COLOR[layer],
                    TERRAIN_LAYER_ROUGHNESS[layer],
                    0.0,
                );
                out.push_material(&lm, exp, true, 0.0)
            })
        });
    let slices = terrain.clipmap.ring_slices;

    for lv in &terrain.clipmap.levels {
        let (wx, wz) = lv.world_origin();
        let mesh = if lv.level == 0 {
            scene.meshes.get(terrain.center_mesh.0 as usize)
        } else {
            scene.meshes.get(terrain.ring_mesh.0 as usize)
        };
        let Some(mesh) = mesh else {
            continue;
        };
        let ranges: [(usize, usize); 2] = if lv.level == 0 {
            [(0, mesh.indices.len()), (0, 0)]
        } else {
            let (tf, tc) = slices.trims[lv.trim_index()];
            [(0, slices.outer_count as usize), (tf as usize, tc as usize)]
        };
        for (first, count) in ranges {
            if count == 0 {
                continue;
            }
            let Some(indices) = mesh.indices.get(first..first + count) else {
                continue;
            };
            append_terrain_ring_indices(
                terrain,
                lv.level,
                wx,
                wz,
                lv.spacing,
                mesh,
                indices,
                mat_idx,
                layer_mats.as_ref(),
                out,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn append_terrain_ring_indices(
    terrain: &Terrain,
    level: usize,
    wx: f64,
    wz: f64,
    spacing: f64,
    mesh: &Mesh,
    indices: &[u32],
    mat_idx: usize,
    layer_mats: Option<&[usize; TERRAIN_LAYER_COUNT]>,
    out: &mut TraceBuilder<'_>,
) {
    let lv = &terrain.clipmap.levels[level];
    let eval_vert = |vi: usize| -> (Vec3, Vec3, i32, i32) {
        let p = mesh.position(vi);
        let ix = float::floor(p.x + 0.5) as i32;
        let iz = float::floor(p.z + 0.5) as i32;
        let y = terrain.clipmap.morphed_height(level, ix, iz);
        let h_xm = terrain.clipmap.morphed_height(level, ix - 1, iz);
        let h_xp = terrain.clipmap.morphed_height(level, ix + 1, iz);
        let h_zm = terrain.clipmap.morphed_height(level, ix, iz - 1);
        let h_zp = terrain.clipmap.morphed_height(level, ix, iz + 1);
        let n = Vec3::new(h_xm - h_xp, 2.0 * spacing, h_zm - h_zp)
            .normalize()
            .unwrap_or(Vec3::Y);
        (
            Vec3::new(
                wx + f64::from(ix) * spacing,
                y,
                wz + f64::from(iz) * spacing,
            ),
            n,
            ix,
            iz,
        )
    };
    for tri in indices.chunks_exact(3) {
        let (p0, n0, ix0, iz0) = eval_vert(tri[0] as usize);
        let (p1, n1, ix1, iz1) = eval_vert(tri[1] as usize);
        let (p2, n2, ix2, iz2) = eval_vert(tri[2] as usize);
        let tri_mat = if let Some(mats) = layer_mats {
            let cx = i64::from((ix0 + ix1 + ix2) / 3);
            let cz = i64::from((iz0 + iz1 + iz2) / 3);
            let (sa, sb) = lv.cached_splat_words(lv.origin_gx + cx, lv.origin_gz + cz);
            mats[dominant_splat_layer(sa, sb)]
        } else {
            mat_idx
        };
        out.push_triangle([p0, p1, p2], [n0, n1, n2], tri_mat);
    }
}
