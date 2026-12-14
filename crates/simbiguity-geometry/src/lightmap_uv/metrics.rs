//! Lightmap atlas quality metrics: texel overlap detection and world-space
//! texel-density bounds.

use alloc::vec;

use simbiguity_math::float;

use crate::transform::Transform;
use crate::trimesh::TriMesh;

use super::pack::ceil_f64;

/// Counts how many atlas texels (at `resolution × resolution`) are covered by
/// more than one triangle across `meshes` (rasterised at texel centres
/// `(tx + 0.5, ty + 0.5)`).
///
/// A properly unwrapped and padded atlas has **0** overlapping texels.
pub fn count_overlapping_texels(meshes: &[&TriMesh], resolution: u32) -> usize {
    let res = resolution.max(1) as usize;
    let mut owners = vec![u32::MAX; res * res];
    let mut overlaps = vec![false; res * res];
    let mut global_tri = 0u32;
    let rf = res as f64;

    for mesh in meshes {
        if !mesh.has_lightmap_uvs() {
            continue;
        }
        for tri in mesh.indices.chunks_exact(3) {
            let tid = global_tri;
            global_tri = global_tri.wrapping_add(1);
            let a = mesh.lightmap_uvs[tri[0] as usize];
            let b = mesh.lightmap_uvs[tri[1] as usize];
            let c = mesh.lightmap_uvs[tri[2] as usize];
            let ax = a[0] * rf;
            let ay = a[1] * rf;
            let bx = b[0] * rf;
            let by = b[1] * rf;
            let cx = c[0] * rf;
            let cy = c[1] * rf;
            let area = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
            if area.abs() <= 1e-12 {
                continue;
            }
            let min_x = float::floor(ax.min(bx).min(cx)).max(0.0) as usize;
            let max_x = (ceil_f64(ax.max(bx).max(cx)) as usize).min(res.saturating_sub(1));
            let min_y = float::floor(ay.min(by).min(cy)).max(0.0) as usize;
            let max_y = (ceil_f64(ay.max(by).max(cy)) as usize).min(res.saturating_sub(1));
            let sign = if area > 0.0 { 1.0 } else { -1.0 };

            for ty in min_y..=max_y {
                let py = ty as f64 + 0.5;
                for tx in min_x..=max_x {
                    let px = tx as f64 + 0.5;
                    let e0 = ((bx - ax) * (py - ay) - (by - ay) * (px - ax)) * sign;
                    let e1 = ((cx - bx) * (py - by) - (cy - by) * (px - bx)) * sign;
                    let e2 = ((ax - cx) * (py - cy) - (ay - cy) * (px - cx)) * sign;
                    // Strict interior (shrunk by 1e-7 so a shared edge between
                    // two triangles in the same chart never double-counts a
                    // texel centre lying exactly on the shared edge).
                    if e0 > 1e-7 && e1 > 1e-7 && e2 > 1e-7 {
                        let idx = ty * res + tx;
                        if owners[idx] != u32::MAX && owners[idx] != tid {
                            overlaps[idx] = true;
                        } else {
                            owners[idx] = tid;
                        }
                    }
                }
            }
        }
    }

    overlaps.into_iter().filter(|&o| o).count()
}

/// Measures the `(min, max)` texel density (`sqrt(uv_texel_area / world_area)`,
/// in texels per metre) across all non-degenerate triangles with area above
/// `1e-5 m²`.
pub fn texel_density_bounds(meshes: &[(&TriMesh, Transform)], resolution: u32) -> (f64, f64) {
    let rf = f64::from(resolution.max(1));
    let mut min_d = f64::INFINITY;
    let mut max_d = 0.0f64;

    for (mesh, xform) in meshes {
        if !mesh.has_lightmap_uvs() {
            continue;
        }
        for tri in mesh.indices.chunks_exact(3) {
            let [i0, i1, i2] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
            let p0 = xform.transform_point(mesh.positions[i0]);
            let p1 = xform.transform_point(mesh.positions[i1]);
            let p2 = xform.transform_point(mesh.positions[i2]);
            let world_area = 0.5 * (p1 - p0).cross(p2 - p0).length();
            if world_area < 1e-5 {
                continue;
            }
            let a = mesh.lightmap_uvs[i0];
            let b = mesh.lightmap_uvs[i1];
            let c = mesh.lightmap_uvs[i2];
            let uv_area = 0.5
                * (((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) * rf * rf).abs();
            let density = float::sqrt(uv_area / world_area);
            if density > 0.0 && density.is_finite() {
                if density < min_d {
                    min_d = density;
                }
                if density > max_d {
                    max_d = density;
                }
            }
        }
    }

    if !min_d.is_finite() {
        (0.0, 0.0)
    } else {
        (min_d, max_d)
    }
}
