//! Post-trace linear coplanar denoising and seam gutter dilation for baked
//! diffuse lightmap layers.

#[cfg(all(feature = "wear", not(target_arch = "wasm32")))]
use alloc::vec;
#[cfg(all(feature = "wear", not(target_arch = "wasm32")))]
use alloc::vec::Vec;

use simbiguity_geometry::TriMesh;
use simbiguity_math::{Mat4, Vec3};

use super::lightmap::TexelSurface;

/// Geometry-only (strictly linear in radiance) 3×3 coplanar filter.
pub(super) fn coplanar_denoise_lightmap_layer(
    pixels: &mut [[f32; 3]],
    surfaces: &[Option<TexelSurface>],
    width: usize,
    height: usize,
) {
    let src = pixels.to_vec();
    for y in 0..height {
        for x in 0..width {
            let idx = y * width + x;
            let Some(center) = surfaces[idx] else {
                continue;
            };
            if center.priority < 2 {
                continue;
            }
            let mut sum = [0.0f64; 3];
            let mut w_sum = 0.0f64;
            let y0 = y.saturating_sub(1);
            let y1 = (y + 1).min(height - 1);
            let x0 = x.saturating_sub(1);
            let x1 = (x + 1).min(width - 1);
            for ny in y0..=y1 {
                for nx in x0..=x1 {
                    let nidx = ny * width + nx;
                    let Some(nb) = surfaces[nidx] else {
                        continue;
                    };
                    if nb.priority < 2 {
                        continue;
                    }
                    let spatial = match (
                        (nx as isize - x as isize).abs(),
                        (ny as isize - y as isize).abs(),
                    ) {
                        (0, 0) => 0.50,
                        (1, 0) | (0, 1) => 0.10,
                        _ => 0.025,
                    };
                    if nidx != idx {
                        if center.normal.dot(nb.normal) < 0.94 {
                            continue;
                        }
                        let delta = nb.point - center.point;
                        if delta.dot(center.geo_normal).abs() > 0.03 {
                            continue;
                        }
                        if delta.length_squared() > 0.35 * 0.35 {
                            continue;
                        }
                    }
                    sum[0] += f64::from(src[nidx][0]) * spatial;
                    sum[1] += f64::from(src[nidx][1]) * spatial;
                    sum[2] += f64::from(src[nidx][2]) * spatial;
                    w_sum += spatial;
                }
            }
            if w_sum > 1e-12 {
                let inv = 1.0 / w_sum;
                pixels[idx] = [
                    (sum[0] * inv) as f32,
                    (sum[1] * inv) as f32,
                    (sum[2] * inv) as f32,
                ];
            }
        }
    }
}

/// Fills unoccupied gutter texels by averaging their 8-connected occupied neighbours.
pub(super) fn dilate_lightmap_layer(
    pixels: &mut [[f32; 3]],
    occupied: &[bool],
    width: usize,
    height: usize,
    passes: usize,
) {
    let mut occ = occupied.to_vec();
    let mut next_occ = occ.clone();
    let mut next_px = pixels.to_vec();

    for _ in 0..passes {
        let mut changed = false;
        for y in 0..height {
            for x in 0..width {
                let idx = y * width + x;
                if occ[idx] {
                    continue;
                }
                let mut sum = [0.0f32; 3];
                let mut count = 0u32;
                let y0 = y.saturating_sub(1);
                let y1 = (y + 1).min(height - 1);
                let x0 = x.saturating_sub(1);
                let x1 = (x + 1).min(width - 1);
                for ny in y0..=y1 {
                    for nx in x0..=x1 {
                        let nidx = ny * width + nx;
                        if occ[nidx] {
                            sum[0] += pixels[nidx][0];
                            sum[1] += pixels[nidx][1];
                            sum[2] += pixels[nidx][2];
                            count += 1;
                        }
                    }
                }
                if count > 0 {
                    let inv = 1.0 / (count as f32);
                    next_px[idx] = [sum[0] * inv, sum[1] * inv, sum[2] * inv];
                    next_occ[idx] = true;
                    changed = true;
                }
            }
        }
        pixels.copy_from_slice(&next_px);
        occ.copy_from_slice(&next_occ);
        if !changed {
            break;
        }
    }
}

/// Applies `m` to positions, normals, and tangents of `src`.
pub(super) fn transform_trimesh_mat4(src: &TriMesh, m: &Mat4) -> TriMesh {
    let normal_m = m.inverse().map(|inv| inv.transpose()).unwrap_or(*m);
    let mut dst = src.clone();
    for p in &mut dst.positions {
        *p = m.transform_point(*p);
    }
    for n in &mut dst.normals {
        *n = normal_m.transform_vector(*n).normalize().unwrap_or(Vec3::Y);
    }
    for t in &mut dst.tangents {
        let d = m
            .transform_vector(Vec3::new(t[0], t[1], t[2]))
            .normalize()
            .unwrap_or(Vec3::X);
        *t = [d.x, d.y, d.z, t[3]];
    }
    dst
}

/// Remaps per-vertex RGBA8 wear bytes from `src` onto `dst` after lightmap UV
/// chart packing splits seam vertices (preserving exact `(pos, normal)` pairs).
#[cfg(all(feature = "wear", not(target_arch = "wasm32")))]
#[inline(never)]
pub(super) fn remap_packed_wear(src: &TriMesh, old_wear: &[u8], dst: &TriMesh) -> Vec<u8> {
    fn vhash(p: Vec3, n: Vec3) -> usize {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for bits in [
            p.x.to_bits(),
            p.y.to_bits(),
            p.z.to_bits(),
            n.x.to_bits(),
            n.y.to_bits(),
            n.z.to_bits(),
        ] {
            h ^= bits;
            h = h.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        }
        (h ^ (h >> 32)) as usize
    }
    let n_src = src.positions.len();
    let cap = (n_src.saturating_mul(2)).next_power_of_two().max(4);
    let mask = cap - 1;
    let mut table = vec![u32::MAX; cap];
    for sv in 0..n_src {
        let n = src.normals.get(sv).copied().unwrap_or(Vec3::Y);
        let mut slot = vhash(src.positions[sv], n) & mask;
        while table[slot] != u32::MAX {
            slot = (slot + 1) & mask;
        }
        table[slot] = sv as u32;
    }
    let mut out = vec![0u8; dst.positions.len() * 4];
    for (dv, &p) in dst.positions.iter().enumerate() {
        let n = dst.normals.get(dv).copied().unwrap_or(Vec3::Y);
        let mut slot = vhash(p, n) & mask;
        loop {
            let entry = table[slot];
            if entry == u32::MAX {
                break;
            }
            let sv = entry as usize;
            let sn = src.normals.get(sv).copied().unwrap_or(Vec3::Y);
            if src.positions[sv] == p && sn == n {
                out[dv * 4..dv * 4 + 4].copy_from_slice(&old_wear[sv * 4..sv * 4 + 4]);
                break;
            }
            slot = (slot + 1) & mask;
        }
    }
    out
}
