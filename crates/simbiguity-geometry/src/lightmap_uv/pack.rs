//! Skyline shelf packing and mesh vertex-remapping for lightmap UV charts.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::{float, Vec3};

use crate::trimesh::TriMesh;

use super::{
    finalize_chart, orthonormal_basis_for, project_mesh_tri, tris_strictly_overlap_2d, Chart,
    LightmapAtlasConfig, LightmapAtlasStats,
};

/// Fast path for strictly coplanar meshes (e.g. subdivided flat walls and
/// floors): keeps the entire non-overlapping planar face as ONE lightmap chart
/// regardless of `max_chart_tris`.
#[inline(never)]
pub(super) fn try_extract_planar_chart(
    mesh_idx: usize,
    mesh: &TriMesh,
    world_pos: &[Vec3],
    tri_buckets: &[usize],
    tri_normals: &[Vec3],
    tri_areas: &[f64],
) -> Option<Chart> {
    let n_tris = mesh.triangle_count();
    let first = (0..n_tris).find(|&t| tri_areas[t] > 1e-15)?;
    let bucket = tri_buckets[first];
    let n0 = tri_normals[first];
    let p0 = world_pos[mesh.indices[first * 3] as usize];
    for t in 0..n_tris {
        if tri_areas[t] <= 1e-15 {
            continue;
        }
        if tri_buckets[t] != bucket || tri_normals[t].dot(n0) < 0.9999 {
            return None;
        }
        for k in 0..3 {
            let vi = mesh.indices[t * 3 + k] as usize;
            if vi >= world_pos.len() || (world_pos[vi] - p0).dot(n0).abs() > 1e-4 {
                return None;
            }
        }
    }

    let (u_m, v_m) = orthonormal_basis_for(n0);
    let mut proj_2d = Vec::with_capacity(n_tris);
    for (t, &area) in tri_areas.iter().enumerate().take(n_tris) {
        let p = project_mesh_tri(mesh, world_pos, t, u_m, v_m);
        if area > 1e-15 && p.signed_area2() <= 1e-15 {
            return None;
        }
        for existing in &proj_2d {
            if tris_strictly_overlap_2d(&p, existing) {
                return None;
            }
        }
        proj_2d.push(p);
    }

    Some(finalize_chart(mesh_idx, (0..n_tris).collect(), &proj_2d))
}

#[derive(Clone, Copy)]
pub(super) struct PlacedRect {
    pub(super) x: u32,
    pub(super) y: u32,
    pub(super) inner_w: u32,
    pub(super) inner_h: u32,
    pub(super) rotated: bool,
}

pub(super) fn ceil_f64(x: f64) -> f64 {
    -float::floor(-x)
}

fn chart_inner_dims(world_w: f64, world_h: f64, tpm: f64) -> (u32, u32) {
    let span_w = if world_w > 1e-7 {
        ceil_f64(world_w * tpm) as u32
    } else {
        0
    };
    let span_h = if world_h > 1e-7 {
        ceil_f64(world_h * tpm) as u32
    } else {
        0
    };
    let iw = if span_w == 0 { 1 } else { span_w + 1 };
    let ih = if span_h == 0 { 1 } else { span_h + 1 };
    (iw, ih)
}

/// Deterministic heapsort on quantized 3D position keys (avoids `slice::sort` bloat).
pub(super) fn sort_pos_keys(arr: &mut [([i64; 3], usize)]) {
    let n = arr.len();
    if n < 2 {
        return;
    }
    let less = |a: ([i64; 3], usize), b: ([i64; 3], usize)| -> bool {
        a.0 < b.0 || (a.0 == b.0 && a.1 < b.1)
    };
    let sift = |slice: &mut [([i64; 3], usize)], mut root: usize, end: usize| loop {
        let left = root * 2 + 1;
        if left >= end {
            break;
        }
        let mut swap = root;
        if less(slice[swap], slice[left]) {
            swap = left;
        }
        let right = left + 1;
        if right < end && less(slice[swap], slice[right]) {
            swap = right;
        }
        if swap == root {
            break;
        }
        slice.swap(root, swap);
        root = swap;
    };
    let mut start = n / 2;
    while start > 0 {
        start -= 1;
        sift(arr, start, n);
    }
    let mut end = n;
    while end > 1 {
        end -= 1;
        arr.swap(0, end);
        sift(arr, 0, end);
    }
}

/// Deterministic heapsort on `(order_index)` by descending `(h, w)` and ascending `id`
/// (avoids `core::slice::sort` monomorphization bloat in WASM).
fn sort_chart_order(order: &mut [usize], dims: &[(u32, u32)]) {
    let n = order.len();
    if n < 2 {
        return;
    }
    let greater = |a: usize, b: usize| -> bool {
        let (aw, ah) = dims[a];
        let (bw, bh) = dims[b];
        ah < bh || (ah == bh && (aw < bw || (aw == bw && a > b)))
    };
    let sift_down = |arr: &mut [usize], mut root: usize, end: usize| loop {
        let left = root * 2 + 1;
        if left >= end {
            break;
        }
        let mut swap = root;
        if greater(arr[left], arr[swap]) {
            swap = left;
        }
        let right = left + 1;
        if right < end && greater(arr[right], arr[swap]) {
            swap = right;
        }
        if swap == root {
            break;
        }
        arr.swap(root, swap);
        root = swap;
    };
    let mut start = n / 2;
    while start > 0 {
        start -= 1;
        sift_down(order, start, n);
    }
    let mut end = n;
    while end > 1 {
        end -= 1;
        order.swap(0, end);
        sift_down(order, 0, end);
    }
}

/// Attempts deterministic shelf packing of `charts` at uniform scale `tpm`
/// inside `res × res` with at least `pad` empty gutter texels between charts
/// and around the outer border.
fn try_pack(
    charts: &[Chart],
    tpm: f64,
    res: u32,
    pad: u32,
    allow_rotate: bool,
) -> Option<Vec<PlacedRect>> {
    let n = charts.len();
    if n == 0 {
        return Some(Vec::new());
    }
    let usable = res.checked_sub(pad.saturating_mul(2))?;
    if usable == 0 {
        return None;
    }
    let mut dims = Vec::with_capacity(n);
    let mut rotated = Vec::with_capacity(n);
    for c in charts {
        let (mut iw, mut ih) = chart_inner_dims(c.world_w, c.world_h, tpm);
        let mut rot = false;
        if allow_rotate && ih > iw {
            core::mem::swap(&mut iw, &mut ih);
            rot = true;
        }
        if iw > usable || ih > usable {
            return None;
        }
        dims.push((iw, ih));
        rotated.push(rot);
    }

    let mut order: Vec<usize> = (0..n).collect();
    sort_chart_order(&mut order, &dims);

    let mut placed = vec![
        PlacedRect {
            x: 0,
            y: 0,
            inner_w: 1,
            inner_h: 1,
            rotated: false,
        };
        n
    ];

    let mut cursor_x = pad;
    let mut cursor_y = pad;
    let mut shelf_h = 0u32;

    for idx in order {
        let (iw, ih) = dims[idx];
        if cursor_x + iw + pad > res {
            cursor_x = pad;
            cursor_y = cursor_y.checked_add(shelf_h)?.checked_add(pad)?;
            shelf_h = 0;
        }
        if cursor_y + ih + pad > res {
            return None;
        }
        placed[idx] = PlacedRect {
            x: cursor_x,
            y: cursor_y,
            inner_w: iw,
            inner_h: ih,
            rotated: rotated[idx],
        };
        cursor_x = cursor_x.checked_add(iw)?.checked_add(pad)?;
        if ih > shelf_h {
            shelf_h = ih;
        }
    }

    Some(placed)
}

pub(super) fn pack_charts(
    charts: &[Chart],
    config: LightmapAtlasConfig,
) -> (Vec<PlacedRect>, LightmapAtlasStats) {
    let res = config.resolution.max(16);
    let pad = config.padding.max(1).min(res / 4);

    if charts.is_empty() {
        return (
            Vec::new(),
            LightmapAtlasStats {
                chart_count: 0,
                texels_per_metre: 0.0,
                occupancy: 0.0,
                resolution: res,
                padding: pad,
            },
        );
    }

    let mut total_area = 0.0f64;
    let mut max_dim = 0.0f64;
    for c in charts {
        total_area += c.world_w * c.world_h;
        max_dim = max_dim.max(c.world_w).max(c.world_h);
    }

    let usable = f64::from(res.saturating_sub(pad.saturating_mul(2)).max(1));
    let area_bound = if total_area > 1e-9 {
        usable / float::sqrt(total_area)
    } else {
        usable
    };
    let dim_bound = if max_dim > 1e-6 {
        (usable - 1.0).max(1.0) / max_dim
    } else {
        usable
    };
    let mut hi = area_bound.min(dim_bound).max(0.01);
    let mut lo = 0.0f64;
    let mut best = try_pack(charts, lo, res, pad, true);
    let mut best_tpm = 0.0f64;

    if best.is_none() {
        let min_pad = 1u32;
        if let Some(p) = try_pack(charts, 0.0, res, min_pad, true) {
            best = Some(p);
        }
    }

    let eff_pad = if try_pack(charts, 0.0, res, pad, true).is_some() {
        pad
    } else {
        1
    };

    if best.is_some() {
        for _ in 0..22 {
            let mid = 0.5 * (lo + hi);
            if let Some(p) = try_pack(charts, mid, res, eff_pad, true) {
                best = Some(p);
                best_tpm = mid;
                lo = mid;
            } else {
                hi = mid;
            }
        }
    }

    let placed = best.unwrap_or_else(|| {
        let side = (ceil_f64(float::sqrt(charts.len() as f64)) as u32).max(1);
        charts
            .iter()
            .enumerate()
            .map(|(i, _)| {
                let gx = (i as u32) % side;
                let gy = (i as u32) / side;
                PlacedRect {
                    x: gx.min(res - 1),
                    y: gy.min(res - 1),
                    inner_w: 1,
                    inner_h: 1,
                    rotated: false,
                }
            })
            .collect()
    });

    let mut used_texels = 0u64;
    for r in &placed {
        used_texels += u64::from(r.inner_w) * u64::from(r.inner_h);
    }
    let total_texels = u64::from(res) * u64::from(res);
    let occupancy = if total_texels > 0 {
        (used_texels as f64) / (total_texels as f64)
    } else {
        0.0
    };

    (
        placed,
        LightmapAtlasStats {
            chart_count: charts.len(),
            texels_per_metre: best_tpm,
            occupancy,
            resolution: res,
            padding: eff_pad,
        },
    )
}

/// Rebuilds each mesh with split chart-seam vertices and packed `lightmap_uvs`.
pub(super) fn apply_packed_charts(
    meshes: &[TriMesh],
    charts: &[Chart],
    placed: &[PlacedRect],
    stats: LightmapAtlasStats,
) -> Vec<TriMesh> {
    let inv_res = 1.0 / f64::from(stats.resolution.max(1));
    let mut out: Vec<TriMesh> = meshes
        .iter()
        .map(|src| TriMesh {
            palette: src.palette.clone(),
            ..TriMesh::default()
        })
        .collect();

    let mut chart_remap: Vec<u32> = Vec::new();
    let mut touched: Vec<u32> = Vec::new();

    for (chart, rect) in charts.iter().zip(placed.iter()) {
        let src = &meshes[chart.mesh_idx];
        let dst = &mut out[chart.mesh_idx];
        let has_surf = src.has_surface();
        let x0 = f64::from(rect.x) + 0.5;
        let y0 = f64::from(rect.y) + 0.5;
        let max_u_span = f64::from(rect.inner_w.saturating_sub(1));
        let max_v_span = f64::from(rect.inner_h.saturating_sub(1));

        if chart_remap.len() < src.positions.len() {
            chart_remap.resize(src.positions.len(), u32::MAX);
        }
        for &idx in &touched {
            chart_remap[idx as usize] = u32::MAX;
        }
        touched.clear();

        for (local_ti, &src_tri) in chart.triangles.iter().enumerate() {
            let mut new_tri = [0u32; 3];
            for (k, dst_corner) in new_tri.iter_mut().enumerate() {
                let src_vi = src.indices[src_tri * 3 + k];
                let svi = src_vi as usize;
                let existing = chart_remap.get(svi).copied().unwrap_or(u32::MAX);
                let dst_vi = if existing != u32::MAX {
                    existing
                } else {
                    let [lx, ly] = chart.local_uvs[local_ti * 3 + k];
                    let (px_off, py_off) = if rect.rotated {
                        (
                            (ly * stats.texels_per_metre).min(max_u_span),
                            (lx * stats.texels_per_metre).min(max_v_span),
                        )
                    } else {
                        (
                            (lx * stats.texels_per_metre).min(max_u_span),
                            (ly * stats.texels_per_metre).min(max_v_span),
                        )
                    };
                    let u = (x0 + px_off) * inv_res;
                    let v = (y0 + py_off) * inv_res;
                    let dv = dst.positions.len() as u32;
                    dst.positions.push(src.positions[svi]);
                    dst.normals.push(src.normals[svi]);
                    if has_surf {
                        dst.uvs.push(src.uvs[svi]);
                        dst.tangents.push(src.tangents[svi]);
                    }
                    dst.lightmap_uvs.push([u, v]);
                    chart_remap[svi] = dv;
                    touched.push(src_vi);
                    dv
                };
                *dst_corner = dst_vi;
            }
            dst.indices.extend_from_slice(&new_tri);
            let mat = src.materials.get(src_tri).copied().unwrap_or(0);
            dst.materials.push(mat);
        }
    }

    out
}
