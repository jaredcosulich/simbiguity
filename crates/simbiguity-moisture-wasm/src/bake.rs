//! Dynamic PBR wetness/stain texture baking into existing texture buffers.

use std::vec::Vec;

use simbiguity_math::float;
use simbiguity_moisture::Sheet;
use simbiguity_render::rain::wet_material;
use simbiguity_render::{Material, Scene, TextureId};

use crate::srgb::linear_to_srgb_u8;

/// One sheet panel in world space plus its dynamic albedo & roughness textures.
#[derive(Debug, Clone)]
pub(crate) struct Panel {
    pub(crate) sheet: Sheet,
    /// World centre on the `y = 0` plane (`[x, z]`).
    pub(crate) center_xz: [f64; 2],
    /// World width along `+x` and depth along `+z`, in metres.
    pub(crate) size_xz: [f64; 2],
    pub(crate) albedo_tex: TextureId,
    pub(crate) rough_tex: TextureId,
    pub(crate) dry_material: Material,
    /// Per-cell stain colour tint accumulated from drips (`[r, g, b]` linear).
    pub(crate) tint_rgb: [f64; 3],
    /// Deterministic micro-grain pattern (`width * height`) in `-1..=1`.
    pub(crate) grain: Vec<f64>,
}

/// Re-renders every panel's albedo and metal/roughness textures in place from
/// the current moisture, surface-water, mobile-solute and stain grids using
/// [`simbiguity_render::rain::wet_material`].
pub(crate) fn rebake_panels(scene: &mut Scene, panels: &[Panel], is_glass: bool) {
    for panel in panels {
        let a_idx = panel.albedo_tex.0 as usize;
        let r_idx = panel.rough_tex.0 as usize;
        if a_idx == r_idx || a_idx >= scene.textures.len() || r_idx >= scene.textures.len() {
            continue;
        }
        let (albedo_tex, rough_tex) = if a_idx < r_idx {
            let (left, right) = scene.textures.split_at_mut(r_idx);
            (&mut left[a_idx], &mut right[0])
        } else {
            let (left, right) = scene.textures.split_at_mut(a_idx);
            (&mut right[0], &mut left[r_idx])
        };
        bake_panel_pixels(
            panel,
            is_glass,
            &mut albedo_tex.pixels,
            &mut rough_tex.pixels,
        );
    }
}

fn bake_panel_pixels(
    panel: &Panel,
    is_glass: bool,
    albedo_px: &mut Vec<u8>,
    rough_px: &mut Vec<u8>,
) {
    let (w, h) = panel.sheet.dimensions();
    let expected = w * h * 4;
    if albedo_px.len() != expected {
        albedo_px.resize(expected, 0);
    }
    if rough_px.len() != expected {
        rough_px.resize(expected, 0);
    }

    let dry_mat = panel.dry_material;
    let tint = panel.tint_rgb;

    let moisture = panel.sheet.moisture_grid();
    let surface = panel.sheet.surface_water_grid();
    let mobile = panel.sheet.mobile_solute_grid();
    let surf_sol = panel.sheet.surface_solute_grid();
    let stain = panel.sheet.stain_grid();
    let theta_sat = panel.sheet.material().saturated_moisture;

    for (i, (apx, rpx)) in albedo_px
        .chunks_exact_mut(4)
        .zip(rough_px.chunks_exact_mut(4))
        .enumerate()
    {
        let y = i / w;
        let x = i % w;
        let m_i = moisture[i];
        let surf_h = surface[i];
        let st_i = stain[i];
        let mob_i = mobile[i];
        let ss_i = surf_sol[i];
        let has_bead = surf_h > 1e-8;
        let g = 1.0 + 0.035 * panel.grain[i];

        let wm = if m_i <= 0.0 && !has_bead {
            dry_mat
        } else {
            let wetness = if theta_sat > 0.0 {
                (m_i / theta_sat).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let wet_eff = if has_bead { 1.0 } else { wetness * 0.78 };
            wet_material(dry_mat, wet_eff)
        };

        let mut rgb = [
            f64::from(wm.color[0]) * g,
            f64::from(wm.color[1]) * g,
            f64::from(wm.color[2]) * g,
        ];
        let mut rough = f64::from(wm.roughness);

        let pigment = st_i * 2.4 + mob_i * 0.75 + ss_i * 0.65;
        if pigment > 1e-6 {
            let absorb = 1.0 - float::exp(-pigment * 2.6);
            for c in 0..3 {
                rgb[c] *= 1.0 - absorb * (1.0 - tint[c]);
            }
        }

        if has_bead {
            shade_surface_bead(&mut rgb, &mut rough, surface, ss_i, w, h, x, y, is_glass);
        }

        apx[0] = linear_to_srgb_u8(rgb[0]);
        apx[1] = linear_to_srgb_u8(rgb[1]);
        apx[2] = linear_to_srgb_u8(rgb[2]);
        apx[3] = 255;

        rpx[0] = 0;
        rpx[1] = (rough.clamp(0.02, 1.0) * 255.0) as u8;
        rpx[2] = 0;
        rpx[3] = 255;
    }
}

#[allow(clippy::too_many_arguments)]
fn shade_surface_bead(
    rgb: &mut [f64; 3],
    rough: &mut f64,
    surface: &[f64],
    surf_sol: f64,
    w: usize,
    h: usize,
    x: usize,
    y: usize,
    is_glass: bool,
) {
    let i = y * w + x;
    let bead_alpha = (surface[i] / 1.4e-4).clamp(0.0, 1.0);
    let edge = bead_rim_factor(surface, w, h, x, y);
    if is_glass {
        let grad_x = if x + 1 < w && x > 0 {
            surface[i + 1] - surface[i - 1]
        } else {
            0.0
        };
        let grad_y = if y + 1 < h && y > 0 {
            surface[i + w] - surface[i - w]
        } else {
            0.0
        };
        let dome_light = ((-grad_x - grad_y) / 1.8e-4).clamp(-0.35, 0.55);
        let rim_shadow = 1.0 - 0.55 * edge;
        let base_tint = if surf_sol > 1e-4 {
            [1.0, 0.92, 0.80]
        } else {
            [0.78, 0.90, 0.98]
        };
        for c in 0..3 {
            let shaded =
                rgb[c] * base_tint[c] * rim_shadow + (0.28 * dome_light.max(0.0) * bead_alpha);
            rgb[c] = shaded.clamp(0.0, 1.0);
        }
        *rough = 0.025;
    } else {
        let sheen = 0.06 * edge * bead_alpha;
        for c in rgb.iter_mut() {
            *c = (*c + sheen).clamp(0.0, 1.0);
        }
        *rough = rough.min(0.08);
    }
}

fn bead_rim_factor(surface: &[f64], w: usize, h: usize, x: usize, y: usize) -> f64 {
    let center = surface[y * w + x];
    if center <= 1e-8 {
        return 0.0;
    }
    let mut dry_n = 0.0;
    let mut total = 0.0;
    for &(nx, ny) in &[
        (x.wrapping_sub(1), y),
        (x + 1, y),
        (x, y.wrapping_sub(1)),
        (x, y + 1),
    ] {
        if nx < w && ny < h {
            if surface[ny * w + nx] < center * 0.5 {
                dry_n += 1.0;
            }
            total += 1.0;
        }
    }
    if total > 0.0 {
        dry_n / total
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{build_preset, unit_top_quad, SceneKind};

    /// `rebake_panels` writes in place without replacing existing texture pixel
    /// buffers, keeping the backing pointers identical across rebakes.
    #[test]
    fn rebake_panels_reuses_texture_pixel_buffers_in_place() {
        let mut scene = Scene::new();
        let mesh = scene.add_mesh(unit_top_quad());
        let (mut panels, _) = build_preset(SceneKind::Cloth, &mut scene, mesh).unwrap();
        rebake_panels(&mut scene, &panels, false);

        let a_ptr = scene.textures[panels[0].albedo_tex.0 as usize]
            .pixels
            .as_ptr();
        let r_ptr = scene.textures[panels[0].rough_tex.0 as usize]
            .pixels
            .as_ptr();

        panels[0].sheet.step_seconds(0.5);
        rebake_panels(&mut scene, &panels, false);

        assert_eq!(
            scene.textures[panels[0].albedo_tex.0 as usize]
                .pixels
                .as_ptr(),
            a_ptr
        );
        assert_eq!(
            scene.textures[panels[0].rough_tex.0 as usize]
                .pixels
                .as_ptr(),
            r_ptr
        );
    }

    /// Wet and stained cells darken albedo and lower roughness relative to a
    /// dry sheet baked in place.
    #[test]
    fn bake_panel_pixels_darkens_wet_cells_and_handles_dry_cells() {
        let mut scene = Scene::new();
        let mesh = scene.add_mesh(unit_top_quad());
        let (mut panels, _) = build_preset(SceneKind::Paper, &mut scene, mesh).unwrap();
        let (w, h) = panels[0].sheet.dimensions();
        let (mut wet_a, mut wet_r) = (std::vec![0u8; w * h * 4], std::vec![0u8; w * h * 4]);
        bake_panel_pixels(&panels[0], false, &mut wet_a, &mut wet_r);

        let center = ((h / 2) * w + (w / 2)) * 4;
        let corner = 0usize;
        assert!(
            wet_a[center] < wet_a[corner],
            "wet/stained centre should be darker than dry corner"
        );
        assert!(
            wet_r[center + 1] < wet_r[corner + 1],
            "wet centre should be glossier (lower roughness) than dry corner"
        );

        // Resizing undersized destination buffers works safely.
        let (mut small_a, mut small_r) = (Vec::new(), Vec::new());
        panels[0].sheet = Sheet::from_catalog(w, h, 1.6e-3, 0.12e-3, "paper").unwrap();
        bake_panel_pixels(&panels[0], false, &mut small_a, &mut small_r);
        assert_eq!(small_a.len(), w * h * 4);
        assert_eq!(small_r.len(), w * h * 4);
    }
}
