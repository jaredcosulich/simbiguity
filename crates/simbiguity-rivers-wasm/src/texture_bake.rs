//! Stateful incremental PBR texture baking and byte-diff change detection
//! for `simbiguity-rivers-wasm`.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_math::float::{clamp_f64, sqrt};
use simbiguity_render::{Scene, TextureId};

use crate::scenes::RiverScene;
use crate::textures::{
    beer_lambert_water_rgb, compute_foam_factor, dry_terrain_rgb, froude_overlay_rgb, hash_noise,
    sample_bilinear, to_u8, wet_bank_material, BilinearTap, RiverTextures, DRY_BANK_ROUGHNESS,
    WATER_DRY_THRESHOLD,
};

/// Pre-allocated scratch buffers and per-texel bed cache for zero-allocation
/// incremental river texture baking and byte-exact change detection.
pub(crate) struct RiverTextureCache {
    width: usize,
    height: usize,
    grad_h: Vec<f64>,
    dry_rgb: Vec<[f32; 3]>,
    ao_u8: Vec<u8>,
    noise: Vec<f64>,
    prev_wet_bits: Vec<u64>,
    bed_ready: bool,
}

impl RiverTextureCache {
    /// Allocates reusable scratch buffers sized to `tex` and simulation grid
    /// `gw × gh`.
    #[cold]
    #[inline(never)]
    pub(crate) fn new(tex: RiverTextures, gw: usize, gh: usize) -> Self {
        let tw = tex.width as usize;
        let th = tex.height as usize;
        let ntex = tw * th;
        let mut noise = Vec::with_capacity(ntex);
        for tz in 0..th {
            for tx in 0..tw {
                noise.push(hash_noise(tx, tz));
            }
        }
        Self {
            width: tw,
            height: th,
            grad_h: vec![0.0; gw * gh],
            dry_rgb: vec![[0.0; 3]; ntex],
            ao_u8: vec![255; ntex],
            noise,
            prev_wet_bits: vec![u64::MAX; ntex],
            bed_ready: false,
        }
    }
}

#[inline]
fn write_rgba(buf: &mut [u8], off: usize, px: [u8; 4], touched: &mut bool) {
    let dst = &mut buf[off..off + 4];
    if dst != px {
        dst.copy_from_slice(&px);
        *touched = true;
    }
}

#[inline(never)]
fn fill_grad_h(grad_h: &mut [f64], depth: &[f64], gw: usize, gh: usize, dx: f64) {
    let inv_2dx = 1.0 / (2.0 * dx);
    for z in 0..gh {
        let zu = z.saturating_sub(1);
        let zd = (z + 1).min(gh - 1);
        let row = z * gw;
        let row_u = zu * gw;
        let row_d = zd * gw;
        for x in 0..gw {
            let xl = x.saturating_sub(1);
            let xr = (x + 1).min(gw - 1);
            let dhx = (depth[row + xr] - depth[row + xl]) * inv_2dx;
            let dhz = (depth[row_d + x] - depth[row_u + x]) * inv_2dx;
            grad_h[row + x] = if dhx == 0.0 && dhz == 0.0 {
                0.0
            } else {
                sqrt(dhx * dhx + dhz * dhz)
            };
        }
    }
}

#[cold]
#[inline(never)]
fn rebuild_dry_bed_cache(
    cache: &mut RiverTextureCache,
    bed: &[f64],
    gw: usize,
    gh: usize,
    dx: f64,
) {
    let (mut min_b, mut max_b) = (f64::INFINITY, f64::NEG_INFINITY);
    for &b in bed {
        if b < min_b {
            min_b = b;
        }
        if b > max_b {
            max_b = b;
        }
    }
    let span_b = (max_b - min_b).max(1e-3);
    let tw = cache.width;
    let th = cache.height;
    let inv_tw = 1.0 / (tw - 1).max(1) as f64;
    let inv_th = 1.0 / (th - 1).max(1) as f64;
    let step_u = 1.0 / gw as f64;
    let step_v = 1.0 / gh as f64;

    for tz in 0..th {
        let v = tz as f64 * inv_th;
        let v_next = (v + step_v).min(1.0);
        let row = tz * tw;
        for tx in 0..tw {
            let u = tx as f64 * inv_tw;
            let u_next = (u + step_u).min(1.0);
            let tidx = row + tx;
            let b = sample_bilinear(bed, gw, gh, u, v);
            let bu = sample_bilinear(bed, gw, gh, u_next, v);
            let bv = sample_bilinear(bed, gw, gh, u, v_next);
            let slope = sqrt((bu - b).powi(2) + (bv - b).powi(2)) / dx;
            cache.dry_rgb[tidx] =
                dry_terrain_rgb((b - min_b) / span_b, slope, cache.noise[tidx], b);
            cache.ao_u8[tidx] = to_u8(clamp_f64(1.0 - 0.14 * slope.min(1.0), 0.82, 1.0));
            cache.prev_wet_bits[tidx] = u64::MAX;
        }
    }
    cache.bed_ready = true;
}

#[inline(never)]
fn split_texture_pair_mut(
    scene: &mut Scene,
    a: TextureId,
    b: TextureId,
) -> Option<(&mut [u8], &mut [u8])> {
    let ai = a.0 as usize;
    let bi = b.0 as usize;
    if ai >= scene.textures.len() || bi >= scene.textures.len() || ai == bi {
        return None;
    }
    if ai < bi {
        let (l, r) = scene.textures.split_at_mut(bi);
        Some((&mut l[ai].pixels, &mut r[0].pixels))
    } else {
        let (l, r) = scene.textures.split_at_mut(ai);
        Some((&mut r[0].pixels, &mut l[bi].pixels))
    }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn bake_bed_textures(
    scene: &mut Scene,
    tex: RiverTextures,
    submerged: &[f64],
    gw: usize,
    gh: usize,
    bed_dirty: bool,
    cache: &mut RiverTextureCache,
) -> bool {
    let Some((bed_albedo_px, bed_orm_px)) =
        split_texture_pair_mut(scene, tex.bed_albedo, tex.bed_orm)
    else {
        return false;
    };
    let tw = cache.width;
    let th = cache.height;
    let inv_tw = 1.0 / (tw - 1).max(1) as f64;
    let inv_th = 1.0 / (th - 1).max(1) as f64;
    let mut touched = false;

    for tz in 0..th {
        let v = tz as f64 * inv_th;
        let row = tz * tw;
        for tx in 0..tw {
            let tidx = row + tx;
            let u = tx as f64 * inv_tw;
            let wet = sample_bilinear(submerged, gw, gh, u, v);
            let wet_bits = wet.to_bits();
            if !bed_dirty && wet_bits == cache.prev_wet_bits[tidx] {
                continue;
            }
            cache.prev_wet_bits[tidx] = wet_bits;
            let bank_mat = wet_bank_material(cache.dry_rgb[tidx], DRY_BANK_ROUGHNESS, wet);
            let off = tidx * 4;
            write_rgba(
                bed_albedo_px,
                off,
                [
                    to_u8(f64::from(bank_mat.color[0])),
                    to_u8(f64::from(bank_mat.color[1])),
                    to_u8(f64::from(bank_mat.color[2])),
                    255,
                ],
                &mut touched,
            );
            write_rgba(
                bed_orm_px,
                off,
                [
                    cache.ao_u8[tidx],
                    to_u8(f64::from(bank_mat.roughness)),
                    0,
                    255,
                ],
                &mut touched,
            );
        }
    }
    touched
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn bake_water_textures(
    scene: &mut Scene,
    tex: RiverTextures,
    sim: &RiverScene,
    depth: &[f64],
    gw: usize,
    gh: usize,
    froude_overlay: bool,
    cache: &RiverTextureCache,
) -> bool {
    let Some((water_albedo_px, water_orm_px)) =
        split_texture_pair_mut(scene, tex.water_albedo, tex.water_orm)
    else {
        return false;
    };
    let tw = cache.width;
    let th = cache.height;
    let inv_tw = 1.0 / (tw - 1).max(1) as f64;
    let inv_th = 1.0 / (th - 1).max(1) as f64;
    let dry_rgb = beer_lambert_water_rgb(0.0, 0.0);
    let dry_rgba = [to_u8(dry_rgb[0]), to_u8(dry_rgb[1]), to_u8(dry_rgb[2]), 255];
    let dry_orm = [255, to_u8(0.08), 0, 255];
    let mut touched = false;

    for tz in 0..th {
        let v = tz as f64 * inv_th;
        let row = tz * tw;
        for tx in 0..tw {
            let tidx = row + tx;
            let u = tx as f64 * inv_tw;
            let tap = BilinearTap::new(gw, gh, u, v);
            let d = tap.sample(depth);
            let (albedo, orm) = if !froude_overlay && d == 0.0 {
                (dry_rgba, dry_orm)
            } else {
                let foam = if d <= WATER_DRY_THRESHOLD {
                    0.0
                } else {
                    let fr = tap.sample(&sim.froude);
                    let gh_val = tap.sample(&cache.grad_h);
                    let vx = tap.sample(&sim.vx);
                    let vz = tap.sample(&sim.vz);
                    let speed = sqrt(vx * vx + vz * vz);
                    let foam_base = compute_foam_factor(d, fr, gh_val, speed);
                    clamp_f64(foam_base + 0.08 * cache.noise[tidx] * foam_base, 0.0, 1.0)
                };
                let w_rgb = if froude_overlay {
                    froude_overlay_rgb(tap.sample(&sim.froude), foam)
                } else {
                    beer_lambert_water_rgb(d, foam)
                };
                (
                    [to_u8(w_rgb[0]), to_u8(w_rgb[1]), to_u8(w_rgb[2]), 255],
                    [255, to_u8(0.08 + 0.58 * foam), 0, 255],
                )
            };
            let off = tidx * 4;
            write_rgba(water_albedo_px, off, albedo, &mut touched);
            write_rgba(water_orm_px, off, orm, &mut touched);
        }
    }
    touched
}

/// Bakes river textures in place into `scene` with zero heap allocations on
/// warm ticks, returning `true` if any pixel byte of the four dynamic textures
/// changed.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn bake_river_textures_into(
    scene: &mut Scene,
    tex: RiverTextures,
    sim: &RiverScene,
    submerged: &[f64],
    froude_overlay: bool,
    bed_dirty: bool,
    water_only: bool,
    cache: &mut RiverTextureCache,
) -> bool {
    let st = sim.field.state();
    let gw = st.width();
    let gh = st.height();
    let dx = st.cell_size().max(1e-3);
    let bed = st.bed();
    let depth = st.depth();

    let nbytes = (tex.width as usize) * (tex.height as usize) * 4;
    if cache.grad_h.len() != gw * gh {
        cache.grad_h.resize(gw * gh, 0.0);
    }
    if bed_dirty || !cache.bed_ready {
        rebuild_dry_bed_cache(cache, bed, gw, gh, dx);
    }
    fill_grad_h(&mut cache.grad_h, depth, gw, gh, dx);

    for id in [tex.bed_albedo, tex.bed_orm, tex.water_albedo, tex.water_orm] {
        if let Some(t) = scene.textures.get_mut(id.0 as usize) {
            if t.pixels.len() != nbytes {
                t.pixels.resize(nbytes, 255);
            }
        }
    }

    let bed_touched = if water_only {
        false
    } else {
        bake_bed_textures(scene, tex, submerged, gw, gh, bed_dirty, cache)
    };
    let water_touched = bake_water_textures(scene, tex, sim, depth, gw, gh, froude_overlay, cache);

    bed_touched || water_touched
}
