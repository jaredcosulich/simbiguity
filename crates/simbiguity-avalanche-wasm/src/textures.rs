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

#[inline]
fn to_u8(v: f64) -> u8 {
    clamp_f64(v * 255.0 + 0.5, 0.0, 255.0) as u8
}

#[inline]
fn lerp_rgb(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    let k = clamp_f64(t, 0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * k,
        a[1] + (b[1] - a[1]) * k,
        a[2] + (b[2] - a[2]) * k,
    ]
}

/// Allocates the dynamic terrain texture plus static powder-cloud and chalet textures.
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

#[inline]
fn bilerp_grid(arr: &[f64], n: usize, gx: f64, gz: f64) -> f64 {
    let ix0 = (gx as usize).min(n - 2);
    let iz0 = (gz as usize).min(n - 2);
    let tx = gx - ix0 as f64;
    let tz = gz - iz0 as f64;
    let i00 = iz0 * n + ix0;
    let a = arr[i00] * (1.0 - tx) + arr[i00 + 1] * tx;
    let b = arr[i00 + n] * (1.0 - tx) + arr[i00 + n + 1] * tx;
    a * (1.0 - tz) + b * tz
}

/// Computes the sRGB albedo for one alpine terrain texel `(u, v)` encoding
/// exposed granite, undisturbed snowpack, crown scars, berms, and flowing lobes.
fn sample_terrain_rgb(
    st: &simbiguity_avalanche::AvalancheState,
    kind: PresetKind,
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
        let c1 = sin(u * 43.7 - v * 58.3 + st.elapsed_s * 1.1 + 0.6 * cos(v * 33.1));
        let c2 = cos(u * 91.3 + v * 73.9 - st.elapsed_s * 0.7);
        let clump = 0.042 * (0.62 * c1 + 0.38 * c2);
        let speed_glow = clamp_f64(speed / 26.0, 0.0, 1.0);
        let lobe_col = match kind {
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
        };
        rgb = lerp_rgb(rgb, lobe_col, flow_t * 0.96);
    }

    rgb
}

/// Bakes the live `256 × 256` alpine terrain texture encoding rock outcrops,
/// snowpack, recessed blue-white fracture crown walls, V-shaped earth berms,
/// and flowing dry-snow / wet-slush / rocky-debris lobes.
pub(crate) fn bake_terrain_texture(
    scene: &mut Scene,
    tex_id: TextureId,
    kind: PresetKind,
    field: &AvalancheField,
) {
    let Some(tex) = scene.textures.get_mut(tex_id.0 as usize) else {
        return;
    };
    let st = field.state();
    let n = GRID_N;
    let sz = TERRAIN_TEX_SIZE as usize;

    for py in 0..sz {
        let v = py as f64 / (sz - 1) as f64;
        let gz = v * (n - 1) as f64;
        for px in 0..sz {
            let u = px as f64 / (sz - 1) as f64;
            let gx = u * (n - 1) as f64;
            let rgb = sample_terrain_rgb(st, kind, u, v, gx, gz);
            let off = (py * sz + px) * 4;
            tex.pixels[off] = to_u8(rgb[0]);
            tex.pixels[off + 1] = to_u8(rgb[1]);
            tex.pixels[off + 2] = to_u8(rgb[2]);
            tex.pixels[off + 3] = 255;
        }
    }
}
