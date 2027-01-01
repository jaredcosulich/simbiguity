//! Shared texture-baking cache and dynamic coastal beach PBR texture baking
//! for `simbiguity-surf-wasm`: sloped sandy beach albedo & roughness using
//! `simbiguity_render::rain::wet_material` so receding swash sand darkens and
//! gleams with low roughness, skipped completely when sand inputs are unchanged.

use std::vec;

#[cfg(test)]
use simbiguity_math::float::sin;
#[cfg(test)]
use simbiguity_render::catalog_material::{catalog_material, Finish};
#[cfg(any(test, target_arch = "wasm32"))]
use simbiguity_render::rain::wet_material;
use simbiguity_render::{Material, Scene, Texture, TextureId};
use simbiguity_surf::SurfZone;

#[cfg(test)]
use crate::noise::linear_to_srgb_u8;
#[cfg(test)]
use crate::noise::value_noise;
use crate::noise::{lin_u8, srgb_lut, SrgbLut};
#[cfg(test)]
use crate::presets::{DOMAIN_X_M, DOMAIN_Z_M};
pub(crate) use crate::tex_cache::SurfTexCache;

/// Resolution of baked coastal albedo, roughness, and normal maps (`256 × 256`).
pub const SURF_TEX_SIZE: u32 = 256;

/// Texture IDs owned by the coastal scene.
#[derive(Debug, Clone, Copy)]
pub struct SurfTextures {
    /// Sandy beach albedo (sRGB, darkened in wet swash zone via `wet_material`).
    pub beach_albedo: TextureId,
    /// Sandy beach metallic/roughness map (linear, low roughness on wet sand).
    pub beach_mr: TextureId,
    /// Ocean surf albedo (sRGB: Beer-Lambert water + backlit turquoise SSS + foam + dye).
    pub water_albedo: TextureId,
    /// Ocean surf metallic/roughness map (linear: glossy water vs matte aerated foam).
    pub water_mr: TextureId,
    /// Ocean surf tangent-space normal map (linear: organic capillary ripples & foam).
    pub water_normal: TextureId,
}

/// Bilinearly samples a row-major simulation grid slice using precomputed axis indices.
#[inline(always)]
pub(crate) fn bilerp(
    field: &[f64],
    r0: usize,
    r1: usize,
    ix0: usize,
    ix1: usize,
    tx: f64,
    tz: f64,
) -> f64 {
    let a = field[r0 + ix0];
    let b = field[r0 + ix1];
    let c = field[r1 + ix0];
    let d = field[r1 + ix1];
    let top = a + (b - a) * tx;
    let bot = c + (d - c) * tx;
    top + (bot - top) * tz
}

/// Computes an FNV-1a 64-bit fingerprint over the beach-bake inputs (`bed` and
/// `wetness`) so unchanged frames skip beach baking completely.
#[inline(never)]
pub(crate) fn beach_inputs_fingerprint(bed: &[f64], wetness: &[f64]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &v in bed {
        h ^= v.to_bits();
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    for &v in wetness {
        h ^= v.to_bits();
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Registers blank `SURF_TEX_SIZE × SURF_TEX_SIZE` textures on `scene`.
pub(crate) fn create_surf_textures(scene: &mut Scene) -> SurfTextures {
    let bytes = (SURF_TEX_SIZE * SURF_TEX_SIZE * 4) as usize;
    let make = |srgb: bool| Texture {
        width: SURF_TEX_SIZE,
        height: SURF_TEX_SIZE,
        pixels: vec![0u8; bytes],
        srgb,
    };
    SurfTextures {
        beach_albedo: scene.add_texture(make(true)),
        beach_mr: scene.add_texture(make(false)),
        water_albedo: scene.add_texture(make(true)),
        water_mr: scene.add_texture(make(false)),
        water_normal: scene.add_texture(make(false)),
    }
}

/// Mutably borrows two distinct texture pixel buffers from `scene.textures`.
pub(crate) fn two_tex_pixels_mut(
    textures: &mut [Texture],
    a: TextureId,
    b: TextureId,
) -> Option<(&mut [u8], &mut [u8])> {
    let ia = a.0 as usize;
    let ib = b.0 as usize;
    if ia == ib || ia >= textures.len() || ib >= textures.len() {
        return None;
    }
    if ia < ib {
        let (left, right) = textures.split_at_mut(ib);
        Some((&mut left[ia].pixels, &mut right[0].pixels))
    } else {
        let (left, right) = textures.split_at_mut(ia);
        Some((&mut right[0].pixels, &mut left[ib].pixels))
    }
}

/// Mutably borrows three distinct texture pixel buffers from `scene.textures`.
pub(crate) fn three_tex_pixels_mut(
    textures: &mut [Texture],
    a: TextureId,
    b: TextureId,
    c: TextureId,
) -> Option<(&mut [u8], &mut [u8], &mut [u8])> {
    let ia = a.0 as usize;
    let ib = b.0 as usize;
    let ic = c.0 as usize;
    if ia == ib || ib == ic || ia == ic || ia.max(ib).max(ic) >= textures.len() {
        return None;
    }
    if ia < ib && ib < ic {
        let (head, rest) = textures.split_at_mut(ib);
        let (mid, tail) = rest.split_at_mut(ic - ib);
        return Some((
            &mut head[ia].pixels,
            &mut mid[0].pixels,
            &mut tail[0].pixels,
        ));
    }
    None
}

/// Marks simulation cells and rows whose wetness changed since the previous bake.
#[inline(never)]
fn mark_dirty_wet_cells(wetness: &[f64], cache: &mut SurfTexCache, w: usize, h: usize) {
    cache.dirty_wet_rows.fill(0);
    for iz in 0..h {
        let row = iz * w;
        let mut row_dirty = 0u8;
        for ix in 0..w {
            let idx = row + ix;
            let d = u8::from(wetness[idx].to_bits() != cache.last_wetness[idx].to_bits());
            cache.dirty_wet_cells[idx] = d;
            row_dirty |= d;
        }
        cache.dirty_wet_rows[iz] = row_dirty;
    }
}

/// Shades a single beach texel from cached dry sand color, bed depth, and
/// swash wetness into sRGB albedo RGB bytes and linear roughness byte.
///
/// Mirrors [`simbiguity_render::rain::wet_material`] inline without copying
/// the full `Material` struct per texel (65,536× on initial boot).
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
fn shade_beach_texel(
    dry_base: Material,
    dry_color: [f32; 3],
    bed: f64,
    wet: f64,
    lut: &SrgbLut,
) -> (u8, u8, u8, u8) {
    #[cfg(target_arch = "wasm32")]
    let (mut r, mut g, mut b, mut rough) = {
        let mut dry = dry_base;
        dry.color = dry_color;
        let m = wet_material(dry, wet);
        (
            f64::from(m.color[0]),
            f64::from(m.color[1]),
            f64::from(m.color[2]),
            f64::from(m.roughness),
        )
    };
    #[cfg(not(target_arch = "wasm32"))]
    let (mut r, mut g, mut b, mut rough) = {
        let w = wet.clamp(0.0, 1.0);
        let base_rough = f64::from(dry_base.roughness);
        if w == 0.0 {
            (
                f64::from(dry_color[0]),
                f64::from(dry_color[1]),
                f64::from(dry_color[2]),
                base_rough,
            )
        } else {
            let porosity =
                ((base_rough - 0.3) / 0.5).clamp(0.0, 1.0) * (1.0 - f64::from(dry_base.metallic));
            let dark = 1.0 - 0.8 * w * porosity;
            (
                f64::from((f64::from(dry_color[0]) * dark) as f32),
                f64::from((f64::from(dry_color[1]) * dark) as f32),
                f64::from((f64::from(dry_color[2]) * dark) as f32),
                f64::from((base_rough + (0.1f64.min(base_rough) - base_rough) * w) as f32),
            )
        }
    };

    if bed < -0.05 {
        let d_fade = ((-bed) / 4.5).clamp(0.0, 1.0);
        r *= 1.0 - 0.45 * d_fade;
        g *= 1.0 - 0.32 * d_fade;
        b *= 1.0 - 0.22 * d_fade;
        rough = rough.max(0.55);
    }

    (lut.encode(r), lut.encode(g), lut.encode(b), lin_u8(rough))
}

/// Bakes sandy beach albedo and wetness-driven roughness textures in place,
/// skipping the bake completely when `bed` and `wetness` are unchanged and
/// re-shading only swash texels whose sampled wetness cells changed.
///
/// Returns `true` if any beach texture pixel byte changed.
pub(crate) fn bake_beach_textures_cached(
    scene: &mut Scene,
    ids: SurfTextures,
    sim: &SurfZone,
    cache: &mut SurfTexCache,
) -> bool {
    let wetness = sim.wetness();
    let fp = beach_inputs_fingerprint(sim.bed(), wetness);
    if cache.beach_baked
        && fp == cache.beach_fingerprint
        && wetness
            .iter()
            .zip(cache.last_wetness.iter())
            .all(|(a, b)| a.to_bits() == b.to_bits())
    {
        return false;
    }

    let Some((albedo_px, mr_px)) =
        two_tex_pixels_mut(&mut scene.textures, ids.beach_albedo, ids.beach_mr)
    else {
        return false;
    };

    let res = SURF_TEX_SIZE as usize;
    let w = sim.params().width;
    let h = sim.params().height;
    let lut = srgb_lut();
    let dry_base = cache.dry_base;
    let full_bake = !cache.beach_baked;

    if !full_bake {
        mark_dirty_wet_cells(wetness, cache, w, h);
    }

    let mut changed = full_bake;
    for iy in 0..res {
        let z = cache.z_lut[iy];
        if !full_bake && cache.dirty_wet_rows[z.i0] == 0 && cache.dirty_wet_rows[z.i1] == 0 {
            continue;
        }
        let r0 = z.i0 * w;
        let r1 = z.i1 * w;
        let row_off = iy * res;

        for ix in 0..res {
            let x = cache.x_lut[ix];
            if !full_bake
                && (cache.dirty_wet_cells[r0 + x.i0]
                    | cache.dirty_wet_cells[r0 + x.i1]
                    | cache.dirty_wet_cells[r1 + x.i0]
                    | cache.dirty_wet_cells[r1 + x.i1])
                    == 0
            {
                continue;
            }

            let tidx = row_off + ix;
            let wet = bilerp(wetness, r0, r1, x.i0, x.i1, x.t, z.t).clamp(0.0, 1.0);
            let (ar, ag, ab, mg) = shade_beach_texel(
                dry_base,
                cache.beach_dry_color[tidx],
                cache.bed_texel[tidx],
                wet,
                lut,
            );

            let off = tidx * 4;
            if full_bake {
                albedo_px[off] = ar;
                albedo_px[off + 1] = ag;
                albedo_px[off + 2] = ab;
                albedo_px[off + 3] = 255;
                mr_px[off] = 0;
                mr_px[off + 1] = mg;
                mr_px[off + 2] = 0;
                mr_px[off + 3] = 255;
            } else if albedo_px[off] != ar
                || albedo_px[off + 1] != ag
                || albedo_px[off + 2] != ab
                || mr_px[off + 1] != mg
            {
                albedo_px[off] = ar;
                albedo_px[off + 1] = ag;
                albedo_px[off + 2] = ab;
                mr_px[off + 1] = mg;
                changed = true;
            }
        }
    }

    cache.last_wetness.copy_from_slice(wetness);
    cache.beach_fingerprint = fp;
    cache.beach_baked = true;
    changed
}

/// Bakes sandy beach albedo and wetness-driven roughness textures from scratch
/// using [`simbiguity_render::rain::wet_material`].
#[cfg(test)]
pub(crate) fn bake_beach_textures(scene: &mut Scene, ids: SurfTextures, sim: &SurfZone) {
    let res = SURF_TEX_SIZE as usize;
    let inv = 1.0 / (res - 1) as f64;
    let dry_base = catalog_material("dry-sand", Finish::Raw, 0.0, 0);

    let mut albedo_px = vec![0u8; res * res * 4];
    let mut mr_px = vec![0u8; res * res * 4];

    for iy in 0..res {
        let v = iy as f64 * inv;
        let wz = v * DOMAIN_Z_M;
        for ix in 0..res {
            let u = ix as f64 * inv;
            let wx = u * DOMAIN_X_M;
            let bed = sim.bed_at(wx, wz);
            let wet = sim.wetness_at(wx, wz);

            let grain = value_noise(wx * 2.6, wz * 2.6) * 0.08 - 0.04;
            let ripple = sin(wx * 1.8 + value_noise(wx * 0.35, wz * 0.35) * 2.8) * 0.02;
            let mut dry = dry_base;
            dry.color = [
                (0.76 + (grain + ripple) as f32).clamp(0.1, 0.95),
                (0.63 + (grain * 0.9 + ripple) as f32).clamp(0.1, 0.92),
                (0.44 + (grain * 0.8 + ripple * 0.8) as f32).clamp(0.08, 0.85),
            ];
            dry.roughness = 0.89;
            let m = wet_material(dry, wet);
            let mut r = f64::from(m.color[0]);
            let mut g = f64::from(m.color[1]);
            let mut b = f64::from(m.color[2]);
            let mut rough = f64::from(m.roughness);

            if bed < -0.05 {
                let d_fade = ((-bed) / 4.5).clamp(0.0, 1.0);
                r *= 1.0 - 0.45 * d_fade;
                g *= 1.0 - 0.32 * d_fade;
                b *= 1.0 - 0.22 * d_fade;
                rough = rough.max(0.55);
            }

            let off = (iy * res + ix) * 4;
            albedo_px[off] = linear_to_srgb_u8(r);
            albedo_px[off + 1] = linear_to_srgb_u8(g);
            albedo_px[off + 2] = linear_to_srgb_u8(b);
            albedo_px[off + 3] = 255;

            mr_px[off] = 0;
            mr_px[off + 1] = lin_u8(rough);
            mr_px[off + 2] = 0;
            mr_px[off + 3] = 255;
        }
    }

    if let Some(tex) = scene.textures.get_mut(ids.beach_albedo.0 as usize) {
        tex.pixels = albedo_px;
    }
    if let Some(tex) = scene.textures.get_mut(ids.beach_mr.0 as usize) {
        tex.pixels = mr_px;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{build_preset_surf, PresetKind};
    use simbiguity_core::{Seconds, Simulation};

    /// Verifies `beach_inputs_fingerprint` is deterministic for identical slices
    /// and changes when any bed or wetness entry is perturbed.
    #[test]
    fn beach_inputs_fingerprint_detects_bed_and_wetness_changes() {
        let bed = [0.0, -0.5, 0.2];
        let wet = [0.0, 0.25, 0.0];
        let fp0 = beach_inputs_fingerprint(&bed, &wet);
        assert_eq!(fp0, beach_inputs_fingerprint(&bed, &wet));
        assert_ne!(fp0, beach_inputs_fingerprint(&[0.0, -0.6, 0.2], &wet));
        assert_ne!(fp0, beach_inputs_fingerprint(&bed, &[0.0, 0.26, 0.0]));
    }

    /// Verifies `two_tex_pixels_mut` and `three_tex_pixels_mut` reject duplicate
    /// or out-of-range ids and borrow distinct buffers in either order.
    #[test]
    fn multi_tex_borrows_validate_ids_and_order() {
        let mut scene = Scene::new();
        let ids = create_surf_textures(&mut scene);
        assert!(
            two_tex_pixels_mut(&mut scene.textures, ids.beach_albedo, ids.beach_albedo).is_none()
        );
        assert!(two_tex_pixels_mut(&mut scene.textures, ids.beach_albedo, TextureId(99)).is_none());
        assert!(two_tex_pixels_mut(&mut scene.textures, ids.beach_mr, ids.beach_albedo).is_some());
        assert!(three_tex_pixels_mut(
            &mut scene.textures,
            ids.water_albedo,
            ids.water_albedo,
            ids.water_normal
        )
        .is_none());
        assert!(three_tex_pixels_mut(
            &mut scene.textures,
            ids.water_normal,
            ids.water_mr,
            ids.water_albedo
        )
        .is_none());
        assert!(three_tex_pixels_mut(
            &mut scene.textures,
            ids.water_albedo,
            ids.water_mr,
            ids.water_normal
        )
        .is_some());
    }

    /// Verifies `bake_beach_textures_cached` matches `bake_beach_textures`
    /// bit-for-bit on initial bake, returns `false` without rewriting when
    /// inputs do not change, and stays bit-identical after stepping swash wetness.
    #[test]
    fn bake_beach_textures_cached_skips_unchanged_and_matches_reference() {
        let (mut sim, _) = build_preset_surf(PresetKind::Rip).expect("rip preset");

        let mut scene_ref = Scene::new();
        let ids_ref = create_surf_textures(&mut scene_ref);
        bake_beach_textures(&mut scene_ref, ids_ref, &sim);

        let mut scene_fast = Scene::new();
        let ids_fast = create_surf_textures(&mut scene_fast);
        let mut cache = SurfTexCache::new(&sim);
        let ptr_before = scene_fast.textures[ids_fast.beach_albedo.0 as usize]
            .pixels
            .as_ptr();

        assert!(bake_beach_textures_cached(
            &mut scene_fast,
            ids_fast,
            &sim,
            &mut cache
        ));
        assert_eq!(
            ptr_before,
            scene_fast.textures[ids_fast.beach_albedo.0 as usize]
                .pixels
                .as_ptr()
        );
        assert_eq!(
            scene_fast.textures[ids_fast.beach_albedo.0 as usize].pixels,
            scene_ref.textures[ids_ref.beach_albedo.0 as usize].pixels
        );
        assert_eq!(
            scene_fast.textures[ids_fast.beach_mr.0 as usize].pixels,
            scene_ref.textures[ids_ref.beach_mr.0 as usize].pixels
        );

        // Second call with unchanged sand must skip cleanly and return false.
        assert!(!bake_beach_textures_cached(
            &mut scene_fast,
            ids_fast,
            &sim,
            &mut cache
        ));

        // Step the simulation so swash wetness updates; incremental bake must
        // match a fresh reference bake bit-for-bit.
        for _ in 0..5 {
            sim.step(Seconds(0.2));
        }
        bake_beach_textures(&mut scene_ref, ids_ref, &sim);
        let _ = bake_beach_textures_cached(&mut scene_fast, ids_fast, &sim, &mut cache);
        assert_eq!(
            scene_fast.textures[ids_fast.beach_albedo.0 as usize].pixels,
            scene_ref.textures[ids_ref.beach_albedo.0 as usize].pixels
        );
        assert_eq!(
            scene_fast.textures[ids_fast.beach_mr.0 as usize].pixels,
            scene_ref.textures[ids_ref.beach_mr.0 as usize].pixels
        );
    }
}
