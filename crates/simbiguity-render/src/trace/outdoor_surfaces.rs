//! Flattens [`Terrain`] clipmaps and three-cascade spectral [`OceanLayer`]
//! surfaces into world-space [`TraceTriangle`]s matching `terrain.vert` and
//! `ocean.vert`.

use simbiguity_math::{float, Vec3};

use crate::clipmap::Terrain;
use crate::mesh::Mesh;
use crate::ocean::OceanLayer;
use crate::scene::{Material, Scene, Texture};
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

fn smoothstep_f64(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn sample_ocean_cascade(
    atlas: &Texture,
    world_xz: [f64; 2],
    cascade: usize,
    inv_size: f64,
    n_i: usize,
    max_disp_xz: f64,
    max_height: f64,
) -> (Vec3, Vec3) {
    let u = world_xz[0] * inv_size;
    let v = world_xz[1] * inv_size;
    let fx = (u - float::floor(u)) * n_i as f64;
    let fz = (v - float::floor(v)) * n_i as f64;
    let x0 = (float::floor(fx) as isize).rem_euclid(n_i as isize) as usize;
    let z0 = (float::floor(fz) as isize).rem_euclid(n_i as isize) as usize;
    let x1 = (x0 + 1) % n_i;
    let z1 = (z0 + 1) % n_i;
    let tx = fx - float::floor(fx);
    let tz = fz - float::floor(fz);
    let x_off = cascade * n_i;
    let w = atlas.width as usize;

    let fetch = |ax: usize, ay: usize| -> [f64; 4] {
        let base = (ay * w + ax) * 4;
        if base + 3 < atlas.pixels.len() {
            [
                f64::from(atlas.pixels[base]) / 255.0,
                f64::from(atlas.pixels[base + 1]) / 255.0,
                f64::from(atlas.pixels[base + 2]) / 255.0,
                f64::from(atlas.pixels[base + 3]) / 255.0,
            ]
        } else {
            [0.5, 0.5, 0.5, 0.0]
        }
    };
    let bilerp = |y_off: usize| -> [f64; 4] {
        let c00 = fetch(x_off + x0, y_off + z0);
        let c10 = fetch(x_off + x1, y_off + z0);
        let c01 = fetch(x_off + x0, y_off + z1);
        let c11 = fetch(x_off + x1, y_off + z1);
        core::array::from_fn(|k| {
            let a = c00[k] + (c10[k] - c00[k]) * tx;
            let b = c01[k] + (c11[k] - c01[k]) * tx;
            a + (b - a) * tz
        })
    };

    let df = bilerp(0);
    let nf = bilerp(n_i);
    let disp = Vec3::new(
        (df[0] * 2.0 - 1.0) * max_disp_xz,
        (df[1] * 2.0 - 1.0) * max_height,
        (df[2] * 2.0 - 1.0) * max_disp_xz,
    );
    let norm = Vec3::new(nf[0] * 2.0 - 1.0, nf[1].max(0.08), nf[2] * 2.0 - 1.0)
        .normalize()
        .unwrap_or(Vec3::Y);
    (disp, norm)
}

fn eval_ocean_point(ocean: &OceanLayer, atlas: Option<&Texture>, wx: f64, wz: f64) -> (Vec3, Vec3) {
    let Some(tex) = atlas else {
        return (Vec3::new(wx, 0.0, wz), Vec3::Y);
    };
    let n_i = (ocean.atlas_res as usize).max(4);
    let dist = float::sqrt(wx * wx + wz * wz);
    let weights = [
        smoothstep_f64(3200.0, 800.0, dist),
        smoothstep_f64(750.0, 140.0, dist),
        smoothstep_f64(180.0, 35.0, dist),
    ];
    let mut disp = Vec3::ZERO;
    let mut slope_x = 0.0;
    let mut slope_z = 0.0;
    for (ci, &w) in weights.iter().enumerate() {
        if w <= 0.001 {
            continue;
        }
        let inv_size = 1.0 / f64::from(ocean.cascade_sizes[ci].max(1e-3));
        let (d, n) = sample_ocean_cascade(
            tex,
            [wx, wz],
            ci,
            inv_size,
            n_i,
            f64::from(ocean.max_disp_xz.max(1e-3)),
            f64::from(ocean.max_height.max(1e-3)),
        );
        disp += d * w;
        let inv_ny = 1.0 / n.y.max(0.12);
        slope_x += n.x * inv_ny * w;
        slope_z += n.z * inv_ny * w;
    }
    let norm = Vec3::new(slope_x, 1.0, slope_z)
        .normalize()
        .unwrap_or(Vec3::Y);
    (Vec3::new(wx + disp.x, disp.y, wz + disp.z), norm)
}

pub(super) fn append_ocean_layer(
    scene: &Scene,
    tex_means: &[[f32; 3]],
    exp: f64,
    out: &mut TraceBuilder<'_>,
) {
    let Some(ocean) = &scene.ocean else {
        return;
    };
    if !ocean.visible {
        return;
    }
    let mut mat = crate::scene::resolve_textured_material(ocean.material, tex_means);
    mat.color = ocean.water_color;
    let mat_idx = out.push_material(&mat, exp, false, 0.0);
    let atlas = scene.textures.get(ocean.atlas_texture.0 as usize);
    let slices = ocean.clipmap.ring_slices;

    for lv in &ocean.clipmap.levels {
        let (ox, oz) = lv.world_origin();
        let mesh = if lv.level == 0 {
            scene.meshes.get(ocean.center_mesh.0 as usize)
        } else {
            scene.meshes.get(ocean.ring_mesh.0 as usize)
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
            for tri in indices.chunks_exact(3) {
                let eval = |vi: usize| {
                    let p = mesh.position(vi);
                    let wx = ox + p.x * lv.spacing;
                    let wz = oz + p.z * lv.spacing;
                    eval_ocean_point(ocean, atlas, wx, wz)
                };
                let (p0, n0) = eval(tri[0] as usize);
                let (p1, n1) = eval(tri[1] as usize);
                let (p2, n2) = eval(tri[2] as usize);
                out.push_triangle([p0, p1, p2], [n0, n1, n2], mat_idx);
            }
        }
    }
}
