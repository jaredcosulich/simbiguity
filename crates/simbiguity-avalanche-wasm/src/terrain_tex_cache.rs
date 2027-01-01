//! Precomputed per-texel static terrain cache for bit-identical incremental
//! `256 × 256` alpine terrain texture baking without per-frame allocations.

use std::vec::Vec;

use simbiguity_avalanche::AvalancheField;
use simbiguity_core::Simulation;
use simbiguity_math::float::{clamp_f64, cos, sin, sqrt};
use simbiguity_render::{Scene, TextureId};

use crate::presets::{PresetKind, CELL_SIZE_M, GRID_N};
use crate::textures::{
    bilerp_grid, bilerp_weights, dirty_texel_bounds, lerp_rgb, sample_flow_lobe_rgb, to_u8,
    write_terrain_texel, TERRAIN_TEX_SIZE,
};

type GridBounds = (usize, usize, usize, usize);

#[derive(Clone, Copy)]
struct StaticTexel {
    slope: f64,
    grain: f64,
    init_snow: f64,
    berm_t: f64,
    berm_col: [f64; 3],
    rock_scree: [f64; 3],
    alpine_snow: [f64; 3],
    undisturbed_rgba: [u8; 4],
}

/// Cached per-texel static bedrock/slope/grain/berm data for the `256 × 256`
/// dynamic terrain texture, rebuilt only when bedrock geometry changes (init or
/// berm placement) so moving and settling avalanche frames avoid redundant
/// static `bilerp_grid` and trig evaluations while staying bit-identical.
pub(crate) struct TerrainTextureCache {
    texels: Vec<StaticTexel>,
    cos_v33: Vec<f64>,
}

impl TerrainTextureCache {
    /// Builds the static terrain cache for `field` and `kind`.
    pub(crate) fn build(kind: PresetKind, field: &AvalancheField) -> Self {
        let sz = TERRAIN_TEX_SIZE as usize;
        let mut cache = Self {
            texels: Vec::with_capacity(sz * sz),
            cos_v33: Vec::with_capacity(sz),
        };
        cache.rebuild(kind, field);
        cache
    }

    /// Rebuilds the cached static texels in place (reusing buffer capacity)
    /// whenever bedrock geometry changes.
    #[cfg_attr(target_arch = "wasm32", cold)]
    #[inline(never)]
    pub(crate) fn rebuild(&mut self, kind: PresetKind, field: &AvalancheField) {
        let st = field.state();
        let n = GRID_N;
        let sz = TERRAIN_TEX_SIZE as usize;
        let inv_sz = 1.0 / (sz - 1) as f64;
        let n_minus_1 = (n - 1) as f64;

        self.texels.clear();
        self.cos_v33.clear();

        let mut u_trig = [[0.0f64; 6]; TERRAIN_TEX_SIZE as usize];
        for (px, slot) in u_trig.iter_mut().enumerate() {
            let u = px as f64 * inv_sz;
            let a1 = u * 37.3;
            let a2 = u * 83.9 + 0.5 * cos(u * 51.4);
            let a3 = u * 33.4;
            *slot = [sin(a1), cos(a1), sin(a2), cos(a2), sin(a3), cos(a3)];
        }

        for py in 0..sz {
            let v = py as f64 * inv_sz;
            let gz = v * n_minus_1;
            let gz_p = (gz + 0.5).min(n_minus_1);
            let gz_m = (gz - 0.5).max(0.0);

            let sin_v29 = 0.4 * sin(v * 29.1);
            self.cos_v33.push(0.6 * cos(v * 33.1));
            let b1 = v * 61.7 + sin_v29;
            let b2 = v * 47.2;
            let b3 = v * 220.8;
            let (sv1, cv1) = (sin(b1), cos(b1));
            let (sv2, cv2) = (sin(b2), cos(b2));
            let (sv3, cv3) = (sin(b3), cos(b3));

            for (px, &[s1, c1, s2, c2, s3, c3]) in u_trig.iter().enumerate() {
                let u = px as f64 * inv_sz;
                let gx = u * n_minus_1;

                let bed = bilerp_grid(&st.bed, n, gx, gz);
                let init_bed = bilerp_grid(&st.initial_bed, n, gx, gz);
                let init_snow = bilerp_grid(&st.initial_snowpack, n, gx, gz);

                let bx = (bilerp_grid(&st.bed, n, (gx + 0.5).min(n_minus_1), gz)
                    - bilerp_grid(&st.bed, n, (gx - 0.5).max(0.0), gz))
                    / CELL_SIZE_M;
                let bz = (bilerp_grid(&st.bed, n, gx, gz_p) - bilerp_grid(&st.bed, n, gx, gz_m))
                    / CELL_SIZE_M;
                let slope = sqrt(bx * bx + bz * bz);

                let n1 = s1 * cv1 + c1 * sv1;
                let n2 = c2 * cv2 + s2 * sv2;
                let n3 = s3 * cv3 + c3 * sv3;
                let grain = 0.022 * (0.52 * n1 + 0.32 * n2 + 0.16 * n3);
                let rock_base = [0.28 + grain, 0.30 + grain, 0.34 + grain];
                let scree_base = [0.38 + grain, 0.36 + grain, 0.33 + grain];
                let alpine_snow = [0.90 + grain * 0.4, 0.93 + grain * 0.35, 0.97 + grain * 0.25];
                let rock_scree = lerp_rgb(scree_base, rock_base, clamp_f64(slope, 0.0, 1.0));
                let berm_h = (bed - init_bed).max(0.0);
                let (berm_t, berm_col) = if berm_h > 0.6 {
                    let bc = [0.46 + grain * 1.4, 0.36 + grain, 0.27 + grain * 0.8];
                    let cc = [0.56 + grain, 0.47 + grain, 0.38 + grain];
                    (
                        clamp_f64((berm_h - 0.6) / 3.2, 0.0, 1.0),
                        lerp_rgb(bc, cc, clamp_f64(berm_h / 16.0, 0.0, 1.0)),
                    )
                } else {
                    (0.0, [0.0; 3])
                };

                let rock_mix = match kind {
                    PresetKind::Rock => clamp_f64(0.75 + 0.35 * (slope - 0.45), 0.55, 0.98),
                    _ => clamp_f64((slope - 0.88) * 1.9 + (0.65 - init_snow) * 0.65, 0.0, 0.95),
                };
                let mut base_rgb = lerp_rgb(alpine_snow, rock_scree, rock_mix);
                if berm_t > 0.0 {
                    base_rgb = lerp_rgb(base_rgb, berm_col, berm_t);
                }
                let undisturbed_rgba = [
                    to_u8(base_rgb[0]),
                    to_u8(base_rgb[1]),
                    to_u8(base_rgb[2]),
                    255u8,
                ];

                self.texels.push(StaticTexel {
                    slope,
                    grain,
                    init_snow,
                    berm_t,
                    berm_col,
                    rock_scree,
                    alpine_snow,
                    undisturbed_rgba,
                });
            }
        }
    }

    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    #[allow(clippy::too_many_arguments)]
    fn shade_texel(
        &self,
        st: &simbiguity_avalanche::AvalancheState,
        kind: PresetKind,
        clump_time_s: f64,
        tex_idx: usize,
        u: f64,
        v: f64,
        cos_v33: f64,
        gx: f64,
        gz: f64,
        i00: usize,
        tx: f64,
        omx: f64,
        tz: f64,
        omz: f64,
        pixels: &mut [u8],
    ) -> bool {
        let n = GRID_N;
        let t = self.texels[tex_idx];
        let depth = bilerp_weights(&st.depth, n, i00, tx, omx, tz, omz);
        let snow = bilerp_weights(&st.snowpack, n, i00, tx, omx, tz, omz);
        let off = tex_idx * 4;

        if depth <= 0.04 && snow == t.init_snow {
            let next = t.undisturbed_rgba;
            if pixels[off..off + 4] != next {
                pixels[off..off + 4].copy_from_slice(&next);
                return true;
            }
            return false;
        }

        let rock_mix = match kind {
            PresetKind::Rock => clamp_f64(0.75 + 0.35 * (t.slope - 0.45), 0.55, 0.98),
            _ => clamp_f64((t.slope - 0.88) * 1.9 + (0.65 - snow) * 0.65, 0.0, 0.95),
        };
        let mut rgb = lerp_rgb(t.alpine_snow, t.rock_scree, rock_mix);

        let crown_scar = (t.init_snow - snow).max(0.0);
        if crown_scar > 0.22 && kind != PresetKind::Rock {
            let scar_t = clamp_f64((crown_scar - 0.22) / 1.1, 0.0, 1.0);
            let exposed_bed = [
                0.58 + t.grain * 0.4,
                0.68 + t.grain * 0.4,
                0.82 + t.grain * 0.3,
            ];
            rgb = lerp_rgb(rgb, exposed_bed, scar_t * 0.82);

            let snow_up = bilerp_grid(&st.snowpack, n, (gx - 0.65).max(0.0), gz);
            let crown_step = (snow_up - snow).max(0.0);
            if crown_step > 0.28 {
                let wall_t = clamp_f64((crown_step - 0.28) / 0.85, 0.0, 1.0);
                rgb = lerp_rgb(rgb, [0.32, 0.52, 0.78], wall_t * 0.92);
            }
        }

        if t.berm_t > 0.0 {
            rgb = lerp_rgb(rgb, t.berm_col, t.berm_t);
        }

        if depth > 0.04 {
            let qx = bilerp_weights(&st.qx, n, i00, tx, omx, tz, omz);
            let qz = bilerp_weights(&st.qz, n, i00, tx, omx, tz, omz);
            let speed = sqrt(qx * qx + qz * qz) / depth;
            let flow_t = clamp_f64((depth - 0.04) / 0.36, 0.0, 1.0);
            let lobe_col = sample_flow_lobe_rgb(kind, depth, speed, clump_time_s, u, v, cos_v33);
            rgb = lerp_rgb(rgb, lobe_col, flow_t * 0.96);
        }

        write_terrain_texel(pixels, off, rgb)
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn bake_region(
        &self,
        scene: &mut Scene,
        tex_id: TextureId,
        kind: PresetKind,
        field: &AvalancheField,
        clump_time_s: f64,
        dirty: Option<(&[bool], GridBounds)>,
    ) -> bool {
        let Some(tex) = scene.textures.get_mut(tex_id.0 as usize) else {
            return false;
        };
        let n = GRID_N;
        let sz = TERRAIN_TEX_SIZE as usize;
        let expected = sz * sz * 4;
        let (dirty_cells, (px_lo, px_hi, py_lo, py_hi)) = if tex.pixels.len() != expected {
            tex.pixels.resize(expected, 255);
            (None, (0, sz - 1, 0, sz - 1))
        } else if let Some((cells, bounds)) = dirty {
            if bounds.0 > bounds.1 || bounds.2 > bounds.3 || cells.len() < n * n {
                return false;
            }
            (Some(cells), dirty_texel_bounds(bounds))
        } else {
            (None, (0, sz - 1, 0, sz - 1))
        };

        let st = field.state();
        let inv_sz = 1.0 / (sz - 1) as f64;
        let n_minus_1 = (n - 1) as f64;
        let mut changed = false;

        for py in py_lo..=py_hi {
            let v = py as f64 * inv_sz;
            let gz = v * n_minus_1;
            let iz0 = (gz as usize).min(n - 2);
            let tz = gz - iz0 as f64;
            let omz = 1.0 - tz;
            let row0 = iz0 * n;
            let row1 = row0 + n;
            let cos_v33 = self.cos_v33[py];
            let py_base = py * sz;
            for px in px_lo..=px_hi {
                let u = px as f64 * inv_sz;
                let gx = u * n_minus_1;
                let ix0 = (gx as usize).min(n - 2);
                if let Some(cells) = dirty_cells {
                    if !(cells[row0 + ix0]
                        || cells[row0 + ix0 + 1]
                        || cells[row1 + ix0]
                        || cells[row1 + ix0 + 1])
                    {
                        continue;
                    }
                }
                let tx = gx - ix0 as f64;
                let omx = 1.0 - tx;
                changed |= self.shade_texel(
                    st,
                    kind,
                    clump_time_s,
                    py_base + px,
                    u,
                    v,
                    cos_v33,
                    gx,
                    gz,
                    row0 + ix0,
                    tx,
                    omx,
                    tz,
                    omz,
                    &mut tex.pixels,
                );
            }
        }
        changed
    }

    /// Re-bakes the entire `256 × 256` terrain texture using this cache.
    pub(crate) fn bake_full(
        &self,
        scene: &mut Scene,
        tex_id: TextureId,
        kind: PresetKind,
        field: &AvalancheField,
        clump_time_s: f64,
    ) -> bool {
        self.bake_region(scene, tex_id, kind, field, clump_time_s, None)
    }

    /// Re-bakes only the `256 × 256` texels whose 2×2 bilinear stencil touches
    /// at least one dirty grid cell, returning `true` iff any RGBA byte changed.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn bake_dirty(
        &self,
        scene: &mut Scene,
        tex_id: TextureId,
        kind: PresetKind,
        field: &AvalancheField,
        clump_time_s: f64,
        dirty_cells: &[bool],
        dirty_bounds: (usize, usize, usize, usize),
    ) -> bool {
        self.bake_region(
            scene,
            tex_id,
            kind,
            field,
            clump_time_s,
            Some((dirty_cells, dirty_bounds)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::build_preset_field;
    use crate::textures::{bake_terrain_texture, create_scene_textures};
    use simbiguity_avalanche::AvalancheInput;

    /// Verifies `TerrainTextureCache::bake_full` produces byte-identical RGBA8
    /// pixels to `bake_terrain_texture` across all four presets and after berm edits.
    #[test]
    fn terrain_texture_cache_matches_reference_bake_bit_for_bit() {
        for kind in [
            PresetKind::Dry,
            PresetKind::Wet,
            PresetKind::Berm,
            PresetKind::Rock,
        ] {
            let (mut field, _) =
                build_preset_field(kind, kind.default_slab_depth(), 6.0).expect("preset");
            let mut cached_scene = Scene::new();
            let (cached_tex, _, _) = create_scene_textures(&mut cached_scene);
            let mut ref_scene = Scene::new();
            let (ref_tex, _, _) = create_scene_textures(&mut ref_scene);

            let mut cache = TerrainTextureCache::build(kind, &field);
            let t = field.state().elapsed_s;
            cache.bake_full(&mut cached_scene, cached_tex, kind, &field, t);
            bake_terrain_texture(&mut ref_scene, ref_tex, kind, &field, t);
            assert_eq!(
                cached_scene.textures[cached_tex.0 as usize].pixels,
                ref_scene.textures[ref_tex.0 as usize].pixels,
                "preset {} mismatch before berm",
                kind.slug()
            );

            // Rebuilding cache after berm placement reuses capacity and stays bit-identical.
            let cap_before = cache.texels.capacity();
            field.apply(AvalancheInput::AddBerm {
                apex_x: 310.0,
                apex_z: 256.0,
                height_m: 30.0,
                arm_length_m: 100.0,
                half_angle_rad: 0.56,
                width_m: 13.0,
            });
            cache.rebuild(kind, &field);
            assert_eq!(cache.texels.capacity(), cap_before);
            cache.bake_full(&mut cached_scene, cached_tex, kind, &field, t);
            bake_terrain_texture(&mut ref_scene, ref_tex, kind, &field, t);
            assert_eq!(
                cached_scene.textures[cached_tex.0 as usize].pixels,
                ref_scene.textures[ref_tex.0 as usize].pixels,
                "preset {} mismatch after berm",
                kind.slug()
            );
        }
    }
}
