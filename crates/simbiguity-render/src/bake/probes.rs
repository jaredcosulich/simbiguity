//! Per-light GGX-prefiltered octahedral reflection probe and movable-object
//! irradiance volume baking.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_geometry::{Aabb as GeoAabb, Ray};
use simbiguity_math::{clamp_f64, float, Vec3};

use crate::brdf::PI;
use crate::ibl::prefilter_ggx_octahedral;
use crate::probes::{
    fibonacci_direction, oct_decode, oct_encode, texel_direction, ProbeGrid, INNER, TILE,
};
use crate::scene::Scene;
use crate::trace::integrator::trace_indirect_radiance;
use crate::trace::scene::TraceScene;

use super::baker::{is_static_baked_node, ChannelSpec};
use super::item_seed;

/// Exponent sharpening the octahedral distance moments (matches `probes/blend.rs`).
const DEPTH_SHARPNESS: f64 = 8.0;

/// Traces one light channel's GGX-prefiltered octahedral reflection probe strip.
#[allow(clippy::too_many_arguments)]
pub(super) fn bake_reflection_probe_layer(
    trace_scene: &TraceScene,
    probe_pos: Vec3,
    inner: u32,
    mips: u32,
    samples: u32,
    max_bounces: usize,
    base_seed: u64,
    channel_idx: usize,
) -> Vec<f32> {
    let n = inner.max(4) as usize;
    let spp = samples.max(1);
    let inv_spp = 1.0 / f64::from(spp);
    let mut base_env = vec![[0.0f64; 3]; n * n];

    for iy in 0..n {
        for ix in 0..n {
            // Common random numbers across light channels for exact per-light linearity.
            let _ = channel_idx;
            let mut rng = Rng::new(item_seed(
                base_seed ^ 0x5245_464C_0000_0001,
                0,
                ix as u32,
                iy as u32,
            ));
            let mut sum = [0.0f64; 3];
            for _ in 0..spp {
                let u = ((ix as f64 + rng.next_f64()) / (n as f64)) * 2.0 - 1.0;
                let v = ((iy as f64 + rng.next_f64()) / (n as f64)) * 2.0 - 1.0;
                let dir = oct_decode([u, v]);
                let rad = trace_indirect_radiance(
                    trace_scene,
                    Ray::new(probe_pos, dir),
                    max_bounces,
                    &mut rng,
                );
                sum[0] += rad[0];
                sum[1] += rad[1];
                sum[2] += rad[2];
            }
            base_env[iy * n + ix] = [sum[0] * inv_spp, sum[1] * inv_spp, sum[2] * inv_spp];
        }
    }

    let eval_env = |dir: Vec3| -> [f64; 3] {
        let oct = oct_encode(dir);
        let fx = clamp_f64((oct[0] * 0.5 + 0.5) * (n as f64) - 0.5, 0.0, (n - 1) as f64);
        let fy = clamp_f64((oct[1] * 0.5 + 0.5) * (n as f64) - 0.5, 0.0, (n - 1) as f64);
        let x0 = (fx as usize).min(n - 1);
        let y0 = (fy as usize).min(n - 1);
        let x1 = (x0 + 1).min(n - 1);
        let y1 = (y0 + 1).min(n - 1);
        let tx = fx - x0 as f64;
        let ty = fy - y0 as f64;
        let a = base_env[y0 * n + x0];
        let b = base_env[y0 * n + x1];
        let c = base_env[y1 * n + x0];
        let d = base_env[y1 * n + x1];
        core::array::from_fn(|k| {
            let top = a[k] * (1.0 - tx) + b[k] * tx;
            let bot = c[k] * (1.0 - tx) + d[k] * tx;
            top * (1.0 - ty) + bot * ty
        })
    };

    prefilter_ggx_octahedral(&eval_env, mips.max(1), inner.max(4))
}

fn volume_atlas_size(grid: &ProbeGrid) -> (u32, u32) {
    let cols = grid.counts[0] * grid.counts[1];
    let rows = grid.counts[2];
    ((cols * TILE) as u32, (rows * TILE * 2) as u32)
}

fn write_oct_tile(
    atlas: &mut [f32],
    atlas_w: usize,
    layer_offset: usize,
    tile_x: usize,
    tile_y: usize,
    inner_vals: &[[f32; 4]; INNER * INNER],
) {
    let put = |buf: &mut [f32], x: usize, y: usize, v: [f32; 4]| {
        let o = layer_offset + (y * atlas_w + x) * 4;
        buf[o..o + 4].copy_from_slice(&v);
    };
    let get = |i: usize, j: usize| inner_vals[j * INNER + i];

    for j in 0..INNER {
        for i in 0..INNER {
            put(atlas, tile_x + 1 + i, tile_y + 1 + j, get(i, j));
        }
    }
    for i in 0..INNER {
        let m = INNER - 1 - i;
        put(atlas, tile_x + 1 + i, tile_y, get(m, 0));
        put(atlas, tile_x + 1 + i, tile_y + TILE - 1, get(m, INNER - 1));
        put(atlas, tile_x, tile_y + 1 + i, get(0, m));
        put(atlas, tile_x + TILE - 1, tile_y + 1 + i, get(INNER - 1, m));
    }
    put(atlas, tile_x, tile_y, get(INNER - 1, INNER - 1));
    put(atlas, tile_x + TILE - 1, tile_y, get(0, INNER - 1));
    put(atlas, tile_x, tile_y + TILE - 1, get(INNER - 1, 0));
    put(atlas, tile_x + TILE - 1, tile_y + TILE - 1, get(0, 0));
}

/// Bakes the per-light octahedral irradiance volume + shared geometry Chebyshev
/// distance moments from `TraceScene` for movable objects.
pub(super) fn bake_irradiance_volume(
    base_trace: &TraceScene,
    channels: &[ChannelSpec],
    grid: &ProbeGrid,
    rays_per_probe: usize,
    max_bounces: usize,
    base_seed: u64,
) -> (u32, u32, Vec<f32>) {
    let (vol_w, vol_h) = volume_atlas_size(grid);
    let cols = grid.counts[0] * grid.counts[1];
    let half_h = (vol_h / 2) as usize;
    let layer_floats = (vol_w as usize) * (vol_h as usize) * 4;
    let mut texels = vec![0.0f32; channels.len() * layer_floats];
    let n_probes = grid.len();
    let n_rays = rays_per_probe.max(16);
    let max_dist = 20.0;

    let dirs: Vec<Vec3> = (0..n_rays)
        .map(|k| fibonacci_direction(k, n_rays))
        .collect();
    let texel_dirs: Vec<Vec3> = (0..INNER * INNER)
        .map(|t| texel_direction(t % INNER, t / INNER))
        .collect();

    for pi in 0..n_probes {
        let pos = grid.position(pi);
        let mut dists = Vec::with_capacity(n_rays);
        for &d in &dirs {
            let hit_d = base_trace
                .intersect(&Ray::new(pos, d), max_dist)
                .map_or(max_dist, |h| h.distance);
            dists.push(hit_d);
        }
        let mut tile_dist = [[0.0f32; 4]; INNER * INNER];
        for (ti, &td) in texel_dirs.iter().enumerate() {
            let mut sum_d = 0.0;
            let mut sum_d2 = 0.0;
            let mut sum_w = 0.0;
            for (&d, &dist) in dirs.iter().zip(&dists) {
                let c = d.dot(td);
                if c > 0.0 {
                    let w = float::powf(c, DEPTH_SHARPNESS);
                    sum_d += dist * w;
                    sum_d2 += dist * dist * w;
                    sum_w += w;
                }
            }
            let (m1, m2) = if sum_w > 1e-12 {
                (sum_d / sum_w, sum_d2 / sum_w)
            } else {
                (max_dist, max_dist * max_dist)
            };
            tile_dist[ti] = [m1 as f32, m2 as f32, 0.0, 1.0];
        }
        let tx = (pi % cols) * TILE;
        let ty = half_h + (pi / cols) * TILE;
        write_oct_tile(&mut texels, vol_w as usize, 0, tx, ty, &tile_dist);
    }

    for (ci, ch) in channels.iter().enumerate() {
        let layer_offset = ci * layer_floats;
        for pi in 0..n_probes {
            let pos = grid.position(pi);
            let mut rng = Rng::new(item_seed(
                base_seed ^ 0x564F_4C55_4D45_0001,
                0,
                pi as u32,
                0,
            ));
            let mut rads = Vec::with_capacity(n_rays);
            for &d in &dirs {
                let rad = trace_indirect_radiance(
                    &ch.trace_scene,
                    Ray::new(pos, d),
                    max_bounces,
                    &mut rng,
                );
                rads.push(rad);
            }
            let mut tile_irrad = [[0.0f32; 4]; INNER * INNER];
            for (ti, &td) in texel_dirs.iter().enumerate() {
                let mut sum = [0.0f64; 3];
                let mut sum_w = 0.0;
                for (&d, &rad) in dirs.iter().zip(&rads) {
                    let c = d.dot(td);
                    if c > 0.0 {
                        sum[0] += rad[0] * c;
                        sum[1] += rad[1] * c;
                        sum[2] += rad[2] * c;
                        sum_w += c;
                    }
                }
                if sum_w > 1e-12 {
                    let scale = PI / sum_w;
                    tile_irrad[ti] = [
                        (sum[0] * scale).max(0.0) as f32,
                        (sum[1] * scale).max(0.0) as f32,
                        (sum[2] * scale).max(0.0) as f32,
                        1.0,
                    ];
                } else {
                    tile_irrad[ti] = [0.0, 0.0, 0.0, 1.0];
                }
            }
            let tx = (pi % cols) * TILE;
            let ty = (pi / cols) * TILE;
            write_oct_tile(
                &mut texels,
                vol_w as usize,
                layer_offset,
                tx,
                ty,
                &tile_irrad,
            );
        }
    }

    (vol_w, vol_h, texels)
}

/// Computes the bounding box of static baked geometry in `scene` for reflection
/// parallax correction and irradiance-volume placement.
pub(super) fn static_room_bounds(scene: &Scene) -> GeoAabb {
    let mut min = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut max = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut any = false;
    for (ni, node) in scene.nodes.iter().enumerate() {
        if !is_static_baked_node(scene, ni) {
            continue;
        }
        if let Some(m) = scene.meshes.get(node.mesh.0 as usize) {
            let b = m.bounds().transformed(&node.transform);
            min = Vec3::new(min.x.min(b.min.x), min.y.min(b.min.y), min.z.min(b.min.z));
            max = Vec3::new(max.x.max(b.max.x), max.y.max(b.max.y), max.z.max(b.max.z));
            any = true;
        }
    }
    if !any {
        GeoAabb {
            min: Vec3::new(-2.0, 0.0, -2.0),
            max: Vec3::new(2.0, 3.0, 2.0),
        }
    } else {
        GeoAabb { min, max }
    }
}

pub(super) fn choose_volume_grid(bounds: &GeoAabb, spacing: f64) -> ProbeGrid {
    let size = bounds.size();
    let min_dim = size.x.min(size.y).min(size.z).max(0.1);
    let inset = (min_dim * 0.12).min(0.25);
    let mut sp = spacing.max(0.25);
    let mut grid = ProbeGrid::spanning(bounds, sp, inset);
    while grid.len() > 96 {
        sp *= 1.15;
        grid = ProbeGrid::spanning(bounds, sp, inset);
    }
    grid
}
