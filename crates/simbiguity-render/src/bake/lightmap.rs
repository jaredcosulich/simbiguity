//! Diffuse lightmap surface rasterization, hemisphere path tracing, linear
//! coplanar denoising, and seam gutter dilation.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_geometry::Ray;
use simbiguity_math::{clamp_f64, float, Vec3};

use crate::brdf::PI;
use crate::pathtrace::basis;
use crate::scene::Scene;
use crate::trace::integrator::trace_indirect_radiance;
use crate::trace::scene::TraceScene;

use super::baker::is_static_baked_node;
use super::item_seed;
use super::lightmap_filter::{coplanar_denoise_lightmap_layer, dilate_lightmap_layer};

/// Normal offset used when launching indirect hemisphere rays from a baked
/// lightmap texel so rays never self-intersect `f32`-narrowed geometry.
const TEXEL_RAY_BIAS: f64 = 1.5e-3;

/// R2 low-discrepancy quasirandom sequence constants (Roberts 2018).
const R2_G1: f64 = 0.754_877_666_246_692_7;
const R2_G2: f64 = 0.569_840_290_998_053_2;

/// Surface geometry recorded at one occupied lightmap texel.
#[derive(Clone, Copy)]
pub(super) struct TexelSurface {
    pub(super) point: Vec3,
    pub(super) normal: Vec3,
    pub(super) geo_normal: Vec3,
    pub(super) tri_p: [Vec3; 3],
    pub(super) tri_n: [Vec3; 3],
    pub(super) tri_uv_px: [[f64; 2]; 3],
    pub(super) priority: u8,
}

pub(super) fn rasterize_lightmap_surfaces(
    scene: &Scene,
    width: u32,
    height: u32,
) -> Vec<Option<TexelSurface>> {
    let w = width as usize;
    let h = height as usize;
    let wf = f64::from(width);
    let hf = f64::from(height);
    let mut grid: Vec<Option<TexelSurface>> = vec![None; w * h];

    for (ni, node) in scene.nodes.iter().enumerate() {
        if !is_static_baked_node(scene, ni) {
            continue;
        }
        let mesh = &scene.meshes[node.mesh.0 as usize];
        let lm_uvs = scene.mesh_lightmap_uvs(node.mesh);
        if lm_uvs.len() != mesh.vertex_count() * 2 {
            continue;
        }
        let normal_m = node
            .transform
            .inverse()
            .map(|inv| inv.transpose())
            .unwrap_or(node.transform);

        for tri in mesh.indices.chunks_exact(3) {
            let [i0, i1, i2] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
            let p0 = node.transform.transform_point(mesh.position(i0));
            let p1 = node.transform.transform_point(mesh.position(i1));
            let p2 = node.transform.transform_point(mesh.position(i2));
            let n0 = normal_m
                .transform_vector(mesh.normal(i0))
                .normalize()
                .unwrap_or(Vec3::Y);
            let n1 = normal_m
                .transform_vector(mesh.normal(i1))
                .normalize()
                .unwrap_or(Vec3::Y);
            let n2 = normal_m
                .transform_vector(mesh.normal(i2))
                .normalize()
                .unwrap_or(Vec3::Y);
            let geo_n = (p1 - p0).cross(p2 - p0).normalize().unwrap_or(n0);

            let uv0 = [
                f64::from(lm_uvs[i0 * 2]) * wf,
                f64::from(lm_uvs[i0 * 2 + 1]) * hf,
            ];
            let uv1 = [
                f64::from(lm_uvs[i1 * 2]) * wf,
                f64::from(lm_uvs[i1 * 2 + 1]) * hf,
            ];
            let uv2 = [
                f64::from(lm_uvs[i2 * 2]) * wf,
                f64::from(lm_uvs[i2 * 2 + 1]) * hf,
            ];

            let max_w = (width as i32) - 1;
            let max_h = (height as i32) - 1;
            let min_x = (float::floor(uv0[0].min(uv1[0]).min(uv2[0])) as i32 - 1)
                .max(0)
                .min(max_w) as usize;
            let max_x = ((-float::floor(-(uv0[0].max(uv1[0]).max(uv2[0])))) as i32 + 1)
                .max(0)
                .min(max_w) as usize;
            let min_y = (float::floor(uv0[1].min(uv1[1]).min(uv2[1])) as i32 - 1)
                .max(0)
                .min(max_h) as usize;
            let max_y = ((-float::floor(-(uv0[1].max(uv1[1]).max(uv2[1])))) as i32 + 1)
                .max(0)
                .min(max_h) as usize;

            let mut any_exact = false;
            for ty in min_y..=max_y {
                let py = ty as f64 + 0.5;
                for tx in min_x..=max_x {
                    let px = tx as f64 + 0.5;
                    let (bary, inside, _dist2) = barycentric_and_dist2([px, py], uv0, uv1, uv2);
                    if !inside {
                        continue;
                    }
                    any_exact = true;
                    let prio = 2u8;
                    let idx = ty * w + tx;
                    let replace = match grid[idx] {
                        None => true,
                        Some(prev) => prio > prev.priority,
                    };
                    if replace {
                        let b0 = bary[0] * 0.96 + (0.04 / 3.0);
                        let b1 = bary[1] * 0.96 + (0.04 / 3.0);
                        let b2 = bary[2] * 0.96 + (0.04 / 3.0);
                        let pt = p0 * b0 + p1 * b1 + p2 * b2;
                        let nrm = (n0 * b0 + n1 * b1 + n2 * b2).normalize().unwrap_or(geo_n);
                        grid[idx] = Some(TexelSurface {
                            point: pt,
                            normal: nrm,
                            geo_normal: geo_n,
                            tri_p: [p0, p1, p2],
                            tri_n: [n0, n1, n2],
                            tri_uv_px: [uv0, uv1, uv2],
                            priority: prio,
                        });
                    }
                }
            }

            if !any_exact {
                let cx = ((uv0[0] + uv1[0] + uv2[0]) / 3.0) as i32;
                let cy = ((uv0[1] + uv1[1] + uv2[1]) / 3.0) as i32;
                let tx = cx.max(0).min(max_w) as usize;
                let ty = cy.max(0).min(max_h) as usize;
                let idx = ty * w + tx;
                if grid[idx].is_none() {
                    let pt = (p0 + p1 + p2) * (1.0 / 3.0);
                    let nrm = (n0 + n1 + n2).normalize().unwrap_or(geo_n);
                    grid[idx] = Some(TexelSurface {
                        point: pt,
                        normal: nrm,
                        geo_normal: geo_n,
                        tri_p: [p0, p1, p2],
                        tri_n: [n0, n1, n2],
                        tri_uv_px: [uv0, uv1, uv2],
                        priority: 1,
                    });
                }
            }
        }
    }

    grid
}

fn barycentric_and_dist2(
    p: [f64; 2],
    a: [f64; 2],
    b: [f64; 2],
    c: [f64; 2],
) -> ([f64; 3], bool, f64) {
    let v0 = [b[0] - a[0], b[1] - a[1]];
    let v1 = [c[0] - a[0], c[1] - a[1]];
    let v2 = [p[0] - a[0], p[1] - a[1]];
    let denom = v0[0] * v1[1] - v1[0] * v0[1];
    if denom.abs() <= 1e-12 {
        let d2 = dist2_point_seg(p, a, b)
            .min(dist2_point_seg(p, b, c))
            .min(dist2_point_seg(p, c, a));
        return ([1.0 / 3.0; 3], false, d2);
    }
    let inv = 1.0 / denom;
    let w1 = (v2[0] * v1[1] - v1[0] * v2[1]) * inv;
    let w2 = (v0[0] * v2[1] - v2[0] * v0[1]) * inv;
    let w0 = 1.0 - w1 - w2;
    if w0 >= -1e-4 && w1 >= -1e-4 && w2 >= -1e-4 {
        let c0 = w0.max(0.0);
        let c1 = w1.max(0.0);
        let c2 = w2.max(0.0);
        let s = (c0 + c1 + c2).max(1e-12);
        return ([c0 / s, c1 / s, c2 / s], true, 0.0);
    }
    let candidates = [
        closest_bary_on_edge(p, a, b, 0, 1),
        closest_bary_on_edge(p, b, c, 1, 2),
        closest_bary_on_edge(p, c, a, 2, 0),
    ];
    let mut best = candidates[0];
    for cand in &candidates[1..] {
        if cand.1 < best.1 {
            best = *cand;
        }
    }
    (best.0, false, best.1)
}

fn dist2_point_seg(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let len2 = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if len2 > 1e-15 {
        clamp_f64(
            ((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / len2,
            0.0,
            1.0,
        )
    } else {
        0.0
    };
    let dx = p[0] - (a[0] + ab[0] * t);
    let dy = p[1] - (a[1] + ab[1] * t);
    dx * dx + dy * dy
}

fn closest_bary_on_edge(
    p: [f64; 2],
    a: [f64; 2],
    b: [f64; 2],
    ia: usize,
    ib: usize,
) -> ([f64; 3], f64) {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let len2 = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if len2 > 1e-15 {
        clamp_f64(
            ((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / len2,
            0.0,
            1.0,
        )
    } else {
        0.0
    };
    let qx = a[0] + ab[0] * t;
    let qy = a[1] + ab[1] * t;
    let d2 = (p[0] - qx) * (p[0] - qx) + (p[1] - qy) * (p[1] - qy);
    let mut bary = [0.0; 3];
    bary[ia] = 1.0 - t;
    bary[ib] = t;
    (bary, d2)
}

#[allow(clippy::too_many_arguments)]
fn bake_lightmap_row(
    trace_scene: &TraceScene,
    surfaces: &[Option<TexelSurface>],
    width: u32,
    y: u32,
    samples: u32,
    max_bounces: usize,
    base_seed: u64,
    channel_idx: usize,
    out_row: &mut [[f32; 3]],
) {
    let w = width as usize;
    let row_base = (y as usize) * w;
    let spp = samples.max(1);
    let inv_spp = PI / f64::from(spp);

    for (x, dst) in out_row.iter_mut().enumerate() {
        let Some(surf) = surfaces[row_base + x] else {
            *dst = [0.0; 3];
            continue;
        };
        // Common random numbers across light channels: every channel integrates
        // the same scrambled hemisphere paths at `(x, y)` so per-light bakes
        // add linearly to a combined bake sample-for-sample.
        let _ = channel_idx;
        let mut rng = Rng::new(item_seed(base_seed, 0, x as u32, y));
        let shift_u = rng.next_f64();
        let shift_v = rng.next_f64();
        let mut sum = [0.0f64; 3];

        for s in 0..spp {
            let sf = f64::from(s) + 1.0;
            let raw1 = shift_u + sf * R2_G1;
            let raw2 = shift_v + sf * R2_G2;
            let u1 = raw1 - float::floor(raw1);
            let u2 = raw2 - float::floor(raw2);

            let (pt, nrm) = if surf.priority == 2 {
                let jx = x as f64 + rng.next_f64();
                let jy = y as f64 + rng.next_f64();
                let (bary, _, _) = barycentric_and_dist2(
                    [jx, jy],
                    surf.tri_uv_px[0],
                    surf.tri_uv_px[1],
                    surf.tri_uv_px[2],
                );
                let b0 = bary[0] * 0.96 + (0.04 / 3.0);
                let b1 = bary[1] * 0.96 + (0.04 / 3.0);
                let b2 = bary[2] * 0.96 + (0.04 / 3.0);
                let p = surf.tri_p[0] * b0 + surf.tri_p[1] * b1 + surf.tri_p[2] * b2;
                let n = (surf.tri_n[0] * b0 + surf.tri_n[1] * b1 + surf.tri_n[2] * b2)
                    .normalize()
                    .unwrap_or(surf.normal);
                (p, n)
            } else {
                (surf.point, surf.normal)
            };

            let (t_ax, b_ax) = basis(nrm);
            let r = float::sqrt(u2.max(0.0));
            let z = float::sqrt((1.0 - u2).max(0.0));
            let (sp, cp) = float::sin_cos(2.0 * PI * u1);
            let mut dir = (t_ax * (r * cp) + b_ax * (r * sp) + nrm * z)
                .normalize()
                .unwrap_or(nrm);
            if dir.dot(surf.geo_normal) <= 1e-4 {
                dir = (dir + surf.geo_normal * (0.02 - dir.dot(surf.geo_normal)))
                    .normalize()
                    .unwrap_or(surf.geo_normal);
            }
            let origin = pt + surf.geo_normal * TEXEL_RAY_BIAS;
            let rad =
                trace_indirect_radiance(trace_scene, Ray::new(origin, dir), max_bounces, &mut rng);
            sum[0] += rad[0];
            sum[1] += rad[1];
            sum[2] += rad[2];
        }

        *dst = [
            (sum[0] * inv_spp).max(0.0) as f32,
            (sum[1] * inv_spp).max(0.0) as f32,
            (sum[2] * inv_spp).max(0.0) as f32,
        ];
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn bake_lightmap_layer(
    trace_scene: &TraceScene,
    surfaces: &[Option<TexelSurface>],
    width: u32,
    height: u32,
    samples: u32,
    max_bounces: usize,
    base_seed: u64,
    channel_idx: usize,
) -> Vec<[f32; 3]> {
    let w = width as usize;
    let h = height as usize;

    #[cfg(feature = "std")]
    let mut pixels = {
        let threads = std::thread::available_parallelism()
            .map(core::num::NonZeroUsize::get)
            .unwrap_or(1)
            .min(h)
            .max(1);
        let mut buckets: Vec<Vec<(usize, Vec<[f32; 3]>)>> = (0..threads)
            .map(|_| Vec::with_capacity(h.div_ceil(threads)))
            .collect();
        std::thread::scope(|scope| {
            for (tid, bucket) in buckets.iter_mut().enumerate() {
                scope.spawn(move || {
                    let mut y = tid;
                    while y < h {
                        let mut row = vec![[0.0; 3]; w];
                        bake_lightmap_row(
                            trace_scene,
                            surfaces,
                            width,
                            y as u32,
                            samples,
                            max_bounces,
                            base_seed,
                            channel_idx,
                            &mut row,
                        );
                        bucket.push((y, row));
                        y += threads;
                    }
                });
            }
        });
        let mut flat = vec![[0.0; 3]; w * h];
        for bucket in buckets {
            for (y, row) in bucket {
                flat[y * w..(y + 1) * w].copy_from_slice(&row);
            }
        }
        flat
    };

    #[cfg(not(feature = "std"))]
    let mut pixels = {
        let mut flat = vec![[0.0; 3]; w * h];
        for y in 0..h {
            bake_lightmap_row(
                trace_scene,
                surfaces,
                width,
                y as u32,
                samples,
                max_bounces,
                base_seed,
                channel_idx,
                &mut flat[y * w..(y + 1) * w],
            );
        }
        flat
    };

    coplanar_denoise_lightmap_layer(&mut pixels, surfaces, w, h);
    let occupied: Vec<bool> = surfaces.iter().map(Option::is_some).collect();
    dilate_lightmap_layer(&mut pixels, &occupied, w, h, 3);
    pixels
}
