//! Procedural limestone bedding-plane, head-coloured cutaway, and wet calcite
//! flowstone textures for `simbiguity-groundwater-wasm`.
//!
//! Draws limestone albedo from `simbiguity_materials::find("limestone")` and
//! procedural bedding/flowstone grain from `simbiguity_texture::Noise`.

use std::vec;

use simbiguity_groundwater::{Aquifer, KarstNetwork};
use simbiguity_materials::find as find_material;
use simbiguity_math::float::{clamp_f64, ln, sin};
use simbiguity_render::{Scene, Texture, TextureId};
use simbiguity_texture::Noise;

use crate::presets::{PresetKind, HILL_NX, HILL_NY, WELL_N};

/// Resolution of the baked surface/cut-face textures.
pub const TEX_SIZE: u32 = 160;

/// Allocates the dynamic cut-face texture, limestone bedding texture, and karst water texture.
pub(crate) fn create_textures(scene: &mut Scene) -> (TextureId, TextureId, TextureId) {
    let blank = vec![128u8; (TEX_SIZE * TEX_SIZE * 4) as usize];
    let cut_tex = scene.add_texture(Texture {
        width: TEX_SIZE,
        height: TEX_SIZE,
        pixels: blank.clone(),
        srgb: true,
    });
    let rock_tex = scene.add_texture(Texture {
        width: TEX_SIZE,
        height: TEX_SIZE,
        pixels: blank.clone(),
        srgb: true,
    });
    let water_tex = scene.add_texture(Texture {
        width: TEX_SIZE,
        height: TEX_SIZE,
        pixels: blank,
        srgb: true,
    });
    (cut_tex, rock_tex, water_tex)
}

/// Bakes a shimmering karst spring-water / phreatic sheet albedo texture.
pub(crate) fn bake_water_texture(scene: &mut Scene, tex_id: TextureId) {
    let Some(tex) = scene.textures.get_mut(tex_id.0 as usize) else {
        return;
    };
    let noise = Noise::new(4242);
    let size = TEX_SIZE as usize;
    for py in 0..size {
        let v = py as f64 / (size - 1) as f64;
        for px in 0..size {
            let u = px as f64 / (size - 1) as f64;
            let n = noise.value(u * 10.0, v * 10.0, 10, 10) - 0.5;
            let ripple = 0.04 * sin((u * 14.0 + v * 9.0) + n * 3.0);
            let rgb = [0.14 + ripple * 0.5, 0.54 + ripple, 0.84 + ripple * 0.8];
            write_rgba(&mut tex.pixels, (py * size + px) * 4, rgb);
        }
    }
}

/// Returns the catalog limestone base linear albedo (or fallback if absent).
pub(crate) fn limestone_albedo() -> [f64; 3] {
    if let Ok(mat) = find_material("limestone") {
        if let Some(look) = mat.look {
            return [
                look.albedo.value[0],
                look.albedo.value[1],
                look.albedo.value[2],
            ];
        }
    }
    [0.64, 0.61, 0.54]
}

/// Bakes the static stratified limestone + flowstone texture (used on hillside
/// top/sides and cave chamber walls).
pub(crate) fn bake_limestone_texture(scene: &mut Scene, tex_id: TextureId, kind: PresetKind) {
    let Some(tex) = scene.textures.get_mut(tex_id.0 as usize) else {
        return;
    };
    let base = limestone_albedo();
    let noise = Noise::new(7711);
    let size = TEX_SIZE as usize;

    for py in 0..size {
        let v = py as f64 / (size - 1) as f64;
        for px in 0..size {
            let u = px as f64 / (size - 1) as f64;
            let n1 = noise.value(u * 8.0, v * 8.0, 8, 8) - 0.5;
            let n2 = noise.value(u * 24.0, v * 16.0, 24, 16) - 0.5;

            let col = match kind {
                PresetKind::Chamber => {
                    // Warm subterranean travertine / damp limestone cavern walls.
                    let damp = 0.42 + 0.18 * n1 + 0.10 * sin(v * 28.0 + n1 * 3.0);
                    let flow = 0.08 * sin(u * 38.0 + n2 * 4.0);
                    [
                        base[0] * damp + 0.05 + flow,
                        base[1] * damp + 0.03 + flow * 0.8,
                        base[2] * damp + 0.01 + flow * 0.5,
                    ]
                }
                PresetKind::Well => {
                    // Grassy plateau meadow over pale karst limestone.
                    let meadow = [0.34 + 0.10 * n1, 0.50 + 0.12 * n1, 0.28 + 0.06 * n2];
                    let outcrop = clamp_f64((n1 + 0.25) * 1.4, 0.0, 0.45);
                    lerp_rgb(meadow, base, outcrop)
                }
                PresetKind::Hillside | PresetKind::Karst => {
                    // Green soil & karst grass on the ridge transitioning to exposed grey-buff limestone.
                    let strata = 0.06 * sin(v * 42.0 + n1 * 2.5) + 0.05 * n2;
                    let grass = [0.30 + 0.08 * n1, 0.48 + 0.09 * n1, 0.24 + 0.05 * n2];
                    let lime = [base[0] + strata, base[1] + strata, base[2] + strata * 0.9];
                    let grass_mask = clamp_f64(0.85 - 0.5 * u + 0.25 * n1, 0.15, 0.85);
                    lerp_rgb(lime, grass, grass_mask)
                }
            };

            let off = (py * size + px) * 4;
            tex.pixels[off] = to_u8(col[0]);
            tex.pixels[off + 1] = to_u8(col[1]);
            tex.pixels[off + 2] = to_u8(col[2]);
            tex.pixels[off + 3] = 255;
        }
    }
}

/// Bakes the dynamic front cut-face texture showing hydraulic head contours,
/// saturated vs. unsaturated limestone strata, active seepage springs, or
/// enlarging karst fracture conduits.
pub(crate) fn bake_cutface_texture(
    scene: &mut Scene,
    tex_id: TextureId,
    kind: PresetKind,
    aquifer: &Aquifer,
    karst: &KarstNetwork,
    surface_elev: &[f64],
) {
    let Some(tex) = scene.textures.get_mut(tex_id.0 as usize) else {
        return;
    };
    let base = limestone_albedo();
    let noise = Noise::new(31415);
    let size = TEX_SIZE as usize;

    match kind {
        PresetKind::Hillside | PresetKind::Karst => {
            bake_hillside_cutface(
                &mut tex.pixels,
                size,
                base,
                &noise,
                kind,
                aquifer,
                karst,
                surface_elev,
            );
        }
        PresetKind::Well => bake_well_head_map(&mut tex.pixels, size, aquifer),
        PresetKind::Chamber => bake_chamber_calcite(&mut tex.pixels, size, &noise),
    }
}

#[allow(clippy::too_many_arguments)]
fn bake_hillside_cutface(
    pixels: &mut [u8],
    size: usize,
    base: [f64; 3],
    noise: &Noise,
    kind: PresetKind,
    aquifer: &Aquifer,
    karst: &KarstNetwork,
    surface_elev: &[f64],
) {
    let max_z = 52.0;
    for py in 0..size {
        let v = 1.0 - py as f64 / (size - 1) as f64;
        let z = v * max_z;
        for px in 0..size {
            let u = px as f64 / (size - 1) as f64;
            let col_f = u * (HILL_NX - 1) as f64;
            let c0 = (col_f as usize).min(HILL_NX - 1);
            let c1 = (c0 + 1).min(HILL_NX - 1);
            let tc = col_f - c0 as f64;
            let mid_row = HILL_NY / 2;
            let h0 = aquifer.head_at(c0, mid_row).unwrap_or(12.0);
            let h1 = aquifer.head_at(c1, mid_row).unwrap_or(12.0);
            let head = h0 + (h1 - h0) * tc;
            let z_surf = surface_elev[mid_row * HILL_NX + c0] * (1.0 - tc)
                + surface_elev[mid_row * HILL_NX + c1] * tc;

            let n = noise.value(u * 12.0, v * 12.0, 12, 12) - 0.5;
            let strata = 0.055 * sin(z * 0.95 + u * 2.4 + n * 1.6);

            let mut rgb = if z > z_surf - 1.6 {
                [0.36 + 0.05 * n, 0.27 + 0.04 * n, 0.17 + 0.03 * n]
            } else if z <= head {
                let h_norm = clamp_f64((head - 12.0) / 30.0, 0.0, 1.0);
                let head_col = lerp_rgb([0.10, 0.34, 0.62], [0.22, 0.64, 0.86], h_norm);
                let rock = [
                    base[0] * 0.55 + strata,
                    base[1] * 0.58 + strata,
                    base[2] * 0.62 + strata,
                ];
                let mut c = lerp_rgb(rock, head_col, 0.68);
                if (head - z).abs() < 0.75 {
                    c = lerp_rgb(c, [0.76, 0.94, 1.0], 0.85);
                }
                c
            } else {
                [
                    base[0] * 0.94 + strata + 0.04 * n,
                    base[1] * 0.90 + strata + 0.03 * n,
                    base[2] * 0.82 + strata + 0.02 * n,
                ]
            };

            if kind == PresetKind::Karst {
                rgb = overlay_karst_conduits(rgb, u, z, karst);
            }

            write_rgba(pixels, (py * size + px) * 4, rgb);
        }
    }
}

fn bake_well_head_map(pixels: &mut [u8], size: usize, aquifer: &Aquifer) {
    let mut h_min = f64::INFINITY;
    let mut h_max = f64::NEG_INFINITY;
    for &h in aquifer.heads() {
        h_min = h_min.min(h);
        h_max = h_max.max(h);
    }
    let span = (h_max - h_min).max(0.5);
    for py in 0..size {
        let v = py as f64 / (size - 1) as f64;
        let rf = v * (WELL_N - 1) as f64;
        let r0 = (rf as usize).min(WELL_N - 1);
        let r1 = (r0 + 1).min(WELL_N - 1);
        let tr = rf - r0 as f64;
        for px in 0..size {
            let u = px as f64 / (size - 1) as f64;
            let cf = u * (WELL_N - 1) as f64;
            let c0 = (cf as usize).min(WELL_N - 1);
            let c1 = (c0 + 1).min(WELL_N - 1);
            let tc = cf - c0 as f64;

            let a = aquifer.head_at(c0, r0).unwrap_or(28.0);
            let b = aquifer.head_at(c1, r0).unwrap_or(28.0);
            let c = aquifer.head_at(c0, r1).unwrap_or(28.0);
            let d = aquifer.head_at(c1, r1).unwrap_or(28.0);
            let h = (a + (b - a) * tc) * (1.0 - tr) + (c + (d - c) * tc) * tr;
            let norm = clamp_f64((h - h_min) / span, 0.0, 1.0);

            let mut rgb = if norm < 0.5 {
                lerp_rgb([0.08, 0.16, 0.44], [0.16, 0.56, 0.80], norm * 2.0)
            } else {
                lerp_rgb([0.16, 0.56, 0.80], [0.66, 0.88, 0.94], (norm - 0.5) * 2.0)
            };
            let frac = (h * 2.0).fract().abs();
            if frac < 0.08 || frac > 0.92 {
                rgb = lerp_rgb(rgb, [1.0, 1.0, 1.0], 0.35);
            }
            write_rgba(pixels, (py * size + px) * 4, rgb);
        }
    }
}

fn bake_chamber_calcite(pixels: &mut [u8], size: usize, noise: &Noise) {
    for py in 0..size {
        let v = py as f64 / (size - 1) as f64;
        for px in 0..size {
            let u = px as f64 / (size - 1) as f64;
            let n = noise.value(u * 10.0, v * 18.0, 10, 18) - 0.5;
            let ring = 0.06 * sin(v * 52.0 + n * 2.2);
            let rgb = [
                0.86 + ring + 0.04 * n,
                0.76 + ring * 0.9 + 0.03 * n,
                0.58 + ring * 0.7 + 0.03 * n,
            ];
            write_rgba(pixels, (py * size + px) * 4, rgb);
        }
    }
}

#[inline]
fn write_rgba(pixels: &mut [u8], off: usize, rgb: [f64; 3]) {
    pixels[off] = to_u8(rgb[0]);
    pixels[off + 1] = to_u8(rgb[1]);
    pixels[off + 2] = to_u8(rgb[2]);
    pixels[off + 3] = 255;
}

/// Overlays karst fracture segments on the vertical limestone cutaway texture.
fn overlay_karst_conduits(mut rgb: [f64; 3], u: f64, z: f64, karst: &KarstNetwork) -> [f64; 3] {
    let nx = karst.nx();
    let ny = karst.ny();
    let z_lo = 6.0;
    let z_hi = 26.0;

    for e in karst.edges() {
        let ca = (e.a % nx) as f64 / (nx - 1) as f64;
        let ra = (e.a / nx) as f64 / (ny.saturating_sub(1).max(1)) as f64;
        let cb = (e.b % nx) as f64 / (nx - 1) as f64;
        let rb = (e.b / nx) as f64 / (ny.saturating_sub(1).max(1)) as f64;

        let u0 = 0.08 + 0.84 * ca;
        let z0 = z_lo + (z_hi - z_lo) * ra;
        let u1 = 0.08 + 0.84 * cb;
        let z1 = z_lo + (z_hi - z_lo) * rb;

        // Distance from pixel `(u, z)` to segment `(u0, z0)-(u1, z1)` in normalized metrics.
        let du = u1 - u0;
        let dz = (z1 - z0) / 52.0;
        let pu = u - u0;
        let pz = (z - z0) / 52.0;
        let len2 = (du * du + dz * dz).max(1e-12);
        let t = clamp_f64((pu * du + pz * dz) / len2, 0.0, 1.0);
        let dx = pu - t * du;
        let dy = pz - t * dz;
        let dist = simbiguity_math::float::sqrt(dx * dx + dy * dy);

        // Log-scaled visual thickness from initial hairline (0.2 mm) up to cave passage (45 cm).
        let log_ap = clamp_f64(
            (ln(e.aperture_m.max(1e-5)) - ln(1.5e-4)) / (ln(0.45) - ln(1.5e-4)),
            0.0,
            1.0,
        );
        let half_w = 0.004 + 0.024 * log_ap;
        if dist < half_w {
            let core = 1.0 - dist / half_w;
            if log_ap > 0.55 {
                // Wide breakthrough cave passage: dark vaulted void with bright cyan underground stream.
                let void_col = [0.05, 0.12, 0.22];
                let stream_col = [0.22, 0.82, 0.98];
                let c = if core > 0.45 { stream_col } else { void_col };
                rgb = lerp_rgb(rgb, c, 0.92);
            } else {
                // Hairline dissolving fissure glowing bright turquoise.
                let fissure = [0.18, 0.68, 0.92];
                rgb = lerp_rgb(rgb, fissure, 0.45 + 0.45 * log_ap);
            }
        }
    }
    rgb
}

#[inline]
fn lerp_rgb(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    let u = clamp_f64(t, 0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * u,
        a[1] + (b[1] - a[1]) * u,
        a[2] + (b[2] - a[2]) * u,
    ]
}

#[inline]
fn to_u8(c: f64) -> u8 {
    (clamp_f64(c, 0.0, 1.0) * 255.0 + 0.5) as u8
}
