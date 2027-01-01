//! Procedural sRGB PBR textures for the alpine mountainside, recessed glacial
//! fracture crown scar, granular flow lobes, deflection berms, backlit powder
//! clouds, and timber valley chalets.

use std::vec;

use simbiguity_avalanche::AvalancheField;
use simbiguity_core::Simulation;
use simbiguity_math::float::{clamp_f64, cos, sin, sqrt};
use simbiguity_render::{Scene, Texture, TextureId};

use crate::presets::{PresetKind, CELL_SIZE_M, GRID_N};

/// Resolution of the dynamic alpine terrain + avalanche flow texture.
pub const TERRAIN_TEX_SIZE: u32 = 256;

/// Resolution of the static powder-cloud and chalet textures.
pub const AUX_TEX_SIZE: u32 = 64;

#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn to_u8(v: f64) -> u8 {
    clamp_f64(v * 255.0 + 0.5, 0.0, 255.0) as u8
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn lerp_rgb(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    let k = clamp_f64(t, 0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * k,
        a[1] + (b[1] - a[1]) * k,
        a[2] + (b[2] - a[2]) * k,
    ]
}

/// Allocates the dynamic terrain texture plus static powder-cloud and chalet textures.
#[cold]
#[inline(never)]
pub(crate) fn create_scene_textures(scene: &mut Scene) -> (TextureId, TextureId, TextureId) {
    let terrain = scene.add_texture(Texture {
        width: TERRAIN_TEX_SIZE,
        height: TERRAIN_TEX_SIZE,
        pixels: vec![225u8; (TERRAIN_TEX_SIZE * TERRAIN_TEX_SIZE * 4) as usize],
        srgb: true,
    });

    // Powder cloud texture: bright sunlit backlit snow aerosol (pure white-cream top, soft ice-blue base).
    let mut powder_px = vec![255u8; (AUX_TEX_SIZE * AUX_TEX_SIZE * 4) as usize];
    for py in 0..AUX_TEX_SIZE {
        let v = py as f64 / (AUX_TEX_SIZE - 1) as f64;
        for px in 0..AUX_TEX_SIZE {
            let u = px as f64 / (AUX_TEX_SIZE - 1) as f64;
            let base = lerp_rgb([0.84, 0.90, 0.98], [1.0, 0.995, 0.985], v);
            let sunlit = lerp_rgb(base, [1.0, 1.0, 1.0], 0.45 * u * v);
            let off = ((py * AUX_TEX_SIZE + px) * 4) as usize;
            powder_px[off] = to_u8(sunlit[0]);
            powder_px[off + 1] = to_u8(sunlit[1]);
            powder_px[off + 2] = to_u8(sunlit[2]);
            powder_px[off + 3] = 255;
        }
    }
    let powder = scene.add_texture(Texture {
        width: AUX_TEX_SIZE,
        height: AUX_TEX_SIZE,
        pixels: powder_px,
        srgb: true,
    });

    // Chalet texture: lower half (v < 0.5) warm alpine spruce timber with warm glowing windows;
    // upper half (v >= 0.5) snow-dusted slate roof.
    let mut chalet_px = vec![255u8; (AUX_TEX_SIZE * AUX_TEX_SIZE * 4) as usize];
    for py in 0..AUX_TEX_SIZE {
        let v = py as f64 / (AUX_TEX_SIZE - 1) as f64;
        for px in 0..AUX_TEX_SIZE {
            let u = px as f64 / (AUX_TEX_SIZE - 1) as f64;
            let rgb = if v < 0.5 {
                let plank = 0.04 * sin(v * 64.0);
                let is_win =
                    (v > 0.16 && v < 0.34) && ((u > 0.18 && u < 0.36) || (u > 0.62 && u < 0.80));
                if is_win {
                    [0.98, 0.84, 0.52]
                } else {
                    [0.42 + plank, 0.27 + plank * 0.7, 0.16 + plank * 0.5]
                }
            } else {
                // Crisp snow-blanketed alpine roof with subtle eaves overhang shadow.
                let edge = clamp_f64((v - 0.52) / 0.10, 0.0, 1.0);
                lerp_rgb([0.32, 0.35, 0.40], [0.93, 0.96, 0.99], edge)
            };
            let off = ((py * AUX_TEX_SIZE + px) * 4) as usize;
            chalet_px[off] = to_u8(rgb[0]);
            chalet_px[off + 1] = to_u8(rgb[1]);
            chalet_px[off + 2] = to_u8(rgb[2]);
            chalet_px[off + 3] = 255;
        }
    }
    let chalet = scene.add_texture(Texture {
        width: AUX_TEX_SIZE,
        height: AUX_TEX_SIZE,
        pixels: chalet_px,
        srgb: true,
    });

    (terrain, powder, chalet)
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn bilerp_weights(
    arr: &[f64],
    n: usize,
    i00: usize,
    tx: f64,
    omx: f64,
    tz: f64,
    omz: f64,
) -> f64 {
    let a = arr[i00] * omx + arr[i00 + 1] * tx;
    let b = arr[i00 + n] * omx + arr[i00 + n + 1] * tx;
    a * omz + b * tz
}

#[inline(never)]
pub(crate) fn bilerp_grid(arr: &[f64], n: usize, gx: f64, gz: f64) -> f64 {
    let ix0 = (gx as usize).min(n - 2);
    let iz0 = (gz as usize).min(n - 2);
    let tx = gx - ix0 as f64;
    let tz = gz - iz0 as f64;
    bilerp_weights(arr, n, iz0 * n + ix0, tx, 1.0 - tx, tz, 1.0 - tz)
}

#[inline(never)]
pub(crate) fn sample_flow_lobe_rgb(
    kind: PresetKind,
    depth: f64,
    speed: f64,
    clump_time_s: f64,
    u: f64,
    v: f64,
    cos_v33: f64,
) -> [f64; 3] {
    let c1 = sin(u * 43.7 - v * 58.3 + clump_time_s * 1.1 + cos_v33);
    let c2 = cos(u * 91.3 + v * 73.9 - clump_time_s * 0.7);
    let clump = 0.042 * (0.62 * c1 + 0.38 * c2);
    let speed_glow = clamp_f64(speed / 26.0, 0.0, 1.0);
    match kind {
        PresetKind::Dry => {
            let dense_core = [0.76 + clump, 0.85 + clump, 0.96 + clump * 0.5];
            let aerated_front = [0.96 + clump * 0.2, 0.98 + clump * 0.2, 1.0];
            lerp_rgb(dense_core, aerated_front, 0.35 + 0.65 * speed_glow)
        }
        PresetKind::Berm => {
            let dense_core = [0.64 + clump, 0.78 + clump, 0.94 + clump * 0.5];
            let aerated_front = [0.88 + clump * 0.25, 0.94 + clump * 0.2, 1.0];
            lerp_rgb(dense_core, aerated_front, 0.30 + 0.70 * speed_glow)
        }
        PresetKind::Wet => {
            let wet_slush = [0.56 + clump, 0.57 + clump, 0.60 + clump];
            let sheared_lobe = [0.69 + clump, 0.68 + clump, 0.70 + clump];
            lerp_rgb(wet_slush, sheared_lobe, clamp_f64(depth / 2.2, 0.0, 1.0))
        }
        PresetKind::Rock => {
            let dark_talus = [0.33 + clump * 1.5, 0.28 + clump * 1.2, 0.23 + clump];
            let dusty_boulder = [0.52 + clump * 1.1, 0.44 + clump, 0.36 + clump];
            lerp_rgb(dark_talus, dusty_boulder, 0.25 + 0.75 * speed_glow)
        }
    }
}

#[inline]
pub(crate) fn write_terrain_texel(pixels: &mut [u8], off: usize, rgb: [f64; 3]) -> bool {
    let next = [to_u8(rgb[0]), to_u8(rgb[1]), to_u8(rgb[2]), 255u8];
    if pixels[off..off + 4] != next {
        pixels[off..off + 4].copy_from_slice(&next);
        true
    } else {
        false
    }
}

#[inline(never)]
pub(crate) fn dirty_texel_bounds(
    dirty_bounds: (usize, usize, usize, usize),
) -> (usize, usize, usize, usize) {
    let (min_ix, max_ix, min_iz, max_iz) = dirty_bounds;
    let n = GRID_N;
    let sz = TERRAIN_TEX_SIZE as usize;
    let scale = (sz - 1) as f64 / (n - 1) as f64;

    let px_lo = if min_ix == 0 {
        0
    } else {
        (((min_ix - 1) as f64 * scale) as usize).saturating_sub(1)
    };
    let px_hi = if max_ix + 1 >= n {
        sz - 1
    } else {
        (((max_ix + 1) as f64 * scale) as usize + 2).min(sz - 1)
    };
    let py_lo = if min_iz == 0 {
        0
    } else {
        (((min_iz - 1) as f64 * scale) as usize).saturating_sub(1)
    };
    let py_hi = if max_iz + 1 >= n {
        sz - 1
    } else {
        (((max_iz + 1) as f64 * scale) as usize + 2).min(sz - 1)
    };
    (px_lo, px_hi, py_lo, py_hi)
}

/// Computes the sRGB albedo for one alpine terrain texel `(u, v)` encoding
/// exposed granite, undisturbed snowpack, crown scars, berms, and flowing lobes.
#[allow(dead_code)]
fn sample_terrain_rgb(
    st: &simbiguity_avalanche::AvalancheState,
    kind: PresetKind,
    clump_time_s: f64,
    u: f64,
    v: f64,
    gx: f64,
    gz: f64,
) -> [f64; 3] {
    let n = GRID_N;
    let bed = bilerp_grid(&st.bed, n, gx, gz);
    let init_bed = bilerp_grid(&st.initial_bed, n, gx, gz);
    let depth = bilerp_grid(&st.depth, n, gx, gz);
    let snow = bilerp_grid(&st.snowpack, n, gx, gz);
    let init_snow = bilerp_grid(&st.initial_snowpack, n, gx, gz);
    let qx = bilerp_grid(&st.qx, n, gx, gz);
    let qz = bilerp_grid(&st.qz, n, gx, gz);
    let speed = if depth > 0.02 {
        sqrt(qx * qx + qz * qz) / depth
    } else {
        0.0
    };

    let bx = (bilerp_grid(&st.bed, n, (gx + 0.5).min((n - 1) as f64), gz)
        - bilerp_grid(&st.bed, n, (gx - 0.5).max(0.0), gz))
        / CELL_SIZE_M;
    let bz = (bilerp_grid(&st.bed, n, gx, (gz + 0.5).min((n - 1) as f64))
        - bilerp_grid(&st.bed, n, gx, (gz - 0.5).max(0.0)))
        / CELL_SIZE_M;
    let slope = sqrt(bx * bx + bz * bz);

    let n1 = sin(u * 37.3 + v * 61.7 + 0.4 * sin(v * 29.1));
    let n2 = cos(u * 83.9 - v * 47.2 + 0.5 * cos(u * 51.4));
    let n3 = sin((u + v) * 127.1 - (u - v) * 93.7);
    let grain = 0.022 * (0.52 * n1 + 0.32 * n2 + 0.16 * n3);
    let rock_base = [0.28 + grain, 0.30 + grain, 0.34 + grain];
    let scree_base = [0.38 + grain, 0.36 + grain, 0.33 + grain];
    let alpine_snow = [0.90 + grain * 0.4, 0.93 + grain * 0.35, 0.97 + grain * 0.25];

    let rock_mix = match kind {
        PresetKind::Rock => clamp_f64(0.75 + 0.35 * (slope - 0.45), 0.55, 0.98),
        _ => clamp_f64((slope - 0.88) * 1.9 + (0.65 - snow) * 0.65, 0.0, 0.95),
    };
    let mut rgb = lerp_rgb(
        alpine_snow,
        lerp_rgb(scree_base, rock_base, clamp_f64(slope, 0.0, 1.0)),
        rock_mix,
    );

    let crown_scar = (init_snow - snow).max(0.0);
    if crown_scar > 0.22 && kind != PresetKind::Rock {
        let scar_t = clamp_f64((crown_scar - 0.22) / 1.1, 0.0, 1.0);
        let exposed_bed = [0.58 + grain * 0.4, 0.68 + grain * 0.4, 0.82 + grain * 0.3];
        rgb = lerp_rgb(rgb, exposed_bed, scar_t * 0.82);

        let snow_up = bilerp_grid(&st.snowpack, n, (gx - 0.65).max(0.0), gz);
        let crown_step = (snow_up - snow).max(0.0);
        if crown_step > 0.28 {
            let wall_t = clamp_f64((crown_step - 0.28) / 0.85, 0.0, 1.0);
            rgb = lerp_rgb(rgb, [0.32, 0.52, 0.78], wall_t * 0.92);
        }
    }

    let berm_h = (bed - init_bed).max(0.0);
    if berm_h > 0.6 {
        let berm_t = clamp_f64((berm_h - 0.6) / 3.2, 0.0, 1.0);
        let berm_col = [0.46 + grain * 1.4, 0.36 + grain, 0.27 + grain * 0.8];
        let crest_col = [0.56 + grain, 0.47 + grain, 0.38 + grain];
        let col = lerp_rgb(berm_col, crest_col, clamp_f64(berm_h / 16.0, 0.0, 1.0));
        rgb = lerp_rgb(rgb, col, berm_t);
    }

    if depth > 0.04 {
        let flow_t = clamp_f64((depth - 0.04) / 0.36, 0.0, 1.0);
        let lobe_col =
            sample_flow_lobe_rgb(kind, depth, speed, clump_time_s, u, v, 0.6 * cos(v * 33.1));
        rgb = lerp_rgb(rgb, lobe_col, flow_t * 0.96);
    }

    rgb
}

/// Bakes the live `256 × 256` alpine terrain texture in place, encoding rock
/// outcrops, snowpack, recessed blue-white fracture crown walls, V-shaped earth
/// berms, and flowing dry-snow / wet-slush / rocky-debris lobes. Returns `true`
/// if at least one pixel byte changed.
#[allow(dead_code)]
pub(crate) fn bake_terrain_texture(
    scene: &mut Scene,
    tex_id: TextureId,
    kind: PresetKind,
    field: &AvalancheField,
    clump_time_s: f64,
) -> bool {
    let Some(tex) = scene.textures.get_mut(tex_id.0 as usize) else {
        return false;
    };
    let st = field.state();
    let n = GRID_N;
    let sz = TERRAIN_TEX_SIZE as usize;
    let expected = sz * sz * 4;
    if tex.pixels.len() != expected {
        tex.pixels.resize(expected, 255);
    }

    let mut changed = false;
    for py in 0..sz {
        let v = py as f64 / (sz - 1) as f64;
        let gz = v * (n - 1) as f64;
        for px in 0..sz {
            let u = px as f64 / (sz - 1) as f64;
            let gx = u * (n - 1) as f64;
            let rgb = sample_terrain_rgb(st, kind, clump_time_s, u, v, gx, gz);
            let off = (py * sz + px) * 4;
            changed |= write_terrain_texel(&mut tex.pixels, off, rgb);
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::build_preset_field;
    use crate::terrain_tex_cache::TerrainTextureCache;
    use simbiguity_core::Seconds;

    /// Verifies `bilerp_grid` interpolates corners, midpoints, and edge clamps accurately.
    #[test]
    fn bilerp_grid_interpolates_corners_and_midpoints() {
        let grid = [0.0, 2.0, 4.0, 6.0];
        assert!((bilerp_grid(&grid, 2, 0.0, 0.0) - 0.0).abs() < 1e-12);
        assert!((bilerp_grid(&grid, 2, 1.0, 0.0) - 2.0).abs() < 1e-12);
        assert!((bilerp_grid(&grid, 2, 0.0, 1.0) - 4.0).abs() < 1e-12);
        assert!((bilerp_grid(&grid, 2, 1.0, 1.0) - 6.0).abs() < 1e-12);
        assert!((bilerp_grid(&grid, 2, 0.5, 0.5) - 3.0).abs() < 1e-12);
    }

    /// Verifies `dirty_texel_bounds` expands interior bounds safely and clamps to texture edges.
    #[test]
    fn dirty_texel_bounds_clamps_to_valid_texel_range() {
        let sz = TERRAIN_TEX_SIZE as usize;
        assert_eq!(
            dirty_texel_bounds((0, GRID_N - 1, 0, GRID_N - 1)),
            (0, sz - 1, 0, sz - 1)
        );
        let (x0, x1, y0, y1) = dirty_texel_bounds((20, 24, 30, 32));
        assert!(x0 < x1 && x1 < sz && y0 < y1 && y1 < sz);
    }

    /// Verifies `bake_terrain_texture` returns false on an identical rebake and
    /// `TerrainTextureCache::bake_dirty` produces byte-identical pixels to a full rebake.
    #[test]
    fn dirty_terrain_rebake_matches_full_rebake_and_skips_unchanged_pixels() {
        let (mut field, _) = build_preset_field(PresetKind::Dry, 2.6, 2.0).expect("dry");
        let mut inc_scene = Scene::new();
        let (inc_tex, _, _) = create_scene_textures(&mut inc_scene);
        let mut full_scene = Scene::new();
        let (full_tex, _, _) = create_scene_textures(&mut full_scene);
        let tex_cache = TerrainTextureCache::build(PresetKind::Dry, &field);

        let t0 = field.state().elapsed_s;
        assert!(bake_terrain_texture(
            &mut inc_scene,
            inc_tex,
            PresetKind::Dry,
            &field,
            t0
        ));
        assert!(!bake_terrain_texture(
            &mut inc_scene,
            inc_tex,
            PresetKind::Dry,
            &field,
            t0
        ));
        bake_terrain_texture(&mut full_scene, full_tex, PresetKind::Dry, &field, t0);

        // Step field and mark every changed cell dirty (including +1 x-neighbor for snowpack).
        let prev_depth = field.state().depth.clone();
        let prev_snow = field.state().snowpack.clone();
        let prev_qx = field.state().qx.clone();
        let prev_qz = field.state().qz.clone();
        field.step(Seconds(0.25));
        let st = field.state();
        let mut dirty = vec![false; GRID_N * GRID_N];
        let mut bounds = (GRID_N, 0usize, GRID_N, 0usize);
        for iz in 0..GRID_N {
            for ix in 0..GRID_N {
                let idx = iz * GRID_N + ix;
                let snow_diff = st.snowpack[idx].to_bits() != prev_snow[idx].to_bits();
                let any_diff = st.depth[idx].to_bits() != prev_depth[idx].to_bits()
                    || snow_diff
                    || st.qx[idx].to_bits() != prev_qx[idx].to_bits()
                    || st.qz[idx].to_bits() != prev_qz[idx].to_bits()
                    || st.depth[idx] > 0.04;
                if any_diff {
                    dirty[idx] = true;
                    bounds.0 = bounds.0.min(ix);
                    bounds.1 = bounds.1.max(ix);
                    bounds.2 = bounds.2.min(iz);
                    bounds.3 = bounds.3.max(iz);
                    if snow_diff && ix + 1 < GRID_N {
                        dirty[idx + 1] = true;
                        bounds.1 = bounds.1.max(ix + 1);
                    }
                }
            }
        }

        let t1 = st.elapsed_s;
        let ptr_before = inc_scene.textures[inc_tex.0 as usize].pixels.as_ptr();
        let cap_before = inc_scene.textures[inc_tex.0 as usize].pixels.capacity();
        tex_cache.bake_dirty(
            &mut inc_scene,
            inc_tex,
            PresetKind::Dry,
            &field,
            t1,
            &dirty,
            bounds,
        );
        bake_terrain_texture(&mut full_scene, full_tex, PresetKind::Dry, &field, t1);

        assert_eq!(
            inc_scene.textures[inc_tex.0 as usize].pixels.as_ptr(),
            ptr_before
        );
        assert_eq!(
            inc_scene.textures[inc_tex.0 as usize].pixels.capacity(),
            cap_before
        );
        assert_eq!(
            inc_scene.textures[inc_tex.0 as usize].pixels,
            full_scene.textures[full_tex.0 as usize].pixels
        );

        // Empty dirty bounds should short-circuit and return false.
        assert!(!tex_cache.bake_dirty(
            &mut inc_scene,
            inc_tex,
            PresetKind::Dry,
            &field,
            t1,
            &dirty,
            (GRID_N, 0, GRID_N, 0),
        ));
    }
}
