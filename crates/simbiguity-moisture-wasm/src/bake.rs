//! Dynamic PBR wetness/stain texture baking and sheet diagnostics.

use std::vec;
use std::vec::Vec;

use simbiguity_math::float;
use simbiguity_moisture::Sheet;
use simbiguity_render::rain::wet_material;
use simbiguity_render::{Material, Scene, TextureId};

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
    pub(crate) dry_albedo: [f32; 3],
    pub(crate) dry_roughness: f32,
    /// Per-cell stain colour tint accumulated from drips (`[r, g, b]` linear).
    pub(crate) tint_rgb: [f64; 3],
    /// Deterministic micro-grain pattern (`width * height`) in `-1..=1`.
    pub(crate) grain: Vec<f64>,
}

/// Re-renders every panel's albedo and metal/roughness textures from the
/// current moisture, surface-water, mobile-solute and stain grids using
/// [`simbiguity_render::rain::wet_material`].
pub(crate) fn rebake_panels(scene: &mut Scene, panels: &[Panel], is_glass: bool) {
    for panel in panels {
        let (albedo_px, rough_px) = bake_panel_pixels(panel, is_glass);
        if let Some(tex) = scene.textures.get_mut(panel.albedo_tex.0 as usize) {
            tex.pixels = albedo_px;
        }
        if let Some(tex) = scene.textures.get_mut(panel.rough_tex.0 as usize) {
            tex.pixels = rough_px;
        }
    }
}

fn bake_panel_pixels(panel: &Panel, is_glass: bool) -> (Vec<u8>, Vec<u8>) {
    let (w, h) = panel.sheet.dimensions();
    let dry_mat = Material::pbr(panel.dry_albedo, panel.dry_roughness, 0.0);
    let tint = panel.tint_rgb;

    let moisture = panel.sheet.moisture_grid();
    let surface = panel.sheet.surface_water_grid();
    let mobile = panel.sheet.mobile_solute_grid();
    let surf_sol = panel.sheet.surface_solute_grid();
    let stain = panel.sheet.stain_grid();
    let theta_sat = panel.sheet.material().saturated_moisture;

    let mut albedo_px = vec![0u8; w * h * 4];
    let mut rough_px = vec![0u8; w * h * 4];

    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let wetness = if theta_sat > 0.0 {
                (moisture[i] / theta_sat).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let surf_h = surface[i];
            let has_bead = surf_h > 1e-8;
            let wet_eff = if has_bead { 1.0 } else { wetness * 0.78 };
            let wm = wet_material(dry_mat, wet_eff);

            let g = 1.0 + 0.035 * panel.grain[i];
            let mut rgb = [
                f64::from(wm.color[0]) * g,
                f64::from(wm.color[1]) * g,
                f64::from(wm.color[2]) * g,
            ];
            let mut rough = f64::from(wm.roughness);

            let pigment = stain[i] * 2.4 + mobile[i] * 0.75 + surf_sol[i] * 0.65;
            if pigment > 1e-6 {
                let absorb = 1.0 - float::exp(-pigment * 2.6);
                for c in 0..3 {
                    rgb[c] *= 1.0 - absorb * (1.0 - tint[c]);
                }
            }

            if has_bead {
                shade_surface_bead(
                    &mut rgb,
                    &mut rough,
                    surface,
                    surf_sol[i],
                    w,
                    h,
                    x,
                    y,
                    is_glass,
                );
            }

            let o = i * 4;
            albedo_px[o] = linear_to_srgb_u8(rgb[0]);
            albedo_px[o + 1] = linear_to_srgb_u8(rgb[1]);
            albedo_px[o + 2] = linear_to_srgb_u8(rgb[2]);
            albedo_px[o + 3] = 255;

            rough_px[o] = 0;
            rough_px[o + 1] = (rough.clamp(0.02, 1.0) * 255.0) as u8;
            rough_px[o + 2] = 0;
            rough_px[o + 3] = 255;
        }
    }

    (albedo_px, rough_px)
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

fn linear_to_srgb_u8(linear: f64) -> u8 {
    let c = linear.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * float::powf(c, 1.0 / 2.4) - 0.055
    };
    (s.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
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

/// Computes `(ring_ratio, grain_aspect)` for the readouts panel:
/// - `ring_ratio`: peak stain at the rim divided by stain at the sheet centre;
/// - `grain_aspect`: horizontal-to-vertical wetted-spread standard-deviation ratio.
pub(crate) fn sheet_diagnostics(sheet: &Sheet) -> (f64, f64) {
    let (w, h) = sheet.dimensions();
    let cx = w / 2;
    let cy = h / 2;
    let center_stain = sheet.stain(cx, cy);
    let mut peak_rim = 0.0f64;
    for r in 2..(w / 2) {
        for &(px, py) in &[
            (cx + r, cy),
            (cx - r, cy),
            (cx, cy + r),
            (cx, cy.saturating_sub(r)),
        ] {
            if px < w && py < h {
                peak_rim = peak_rim.max(sheet.stain(px, py));
            }
        }
    }
    let ring_ratio = if center_stain > 1e-6 {
        peak_rim / center_stain
    } else if peak_rim > 1e-6 {
        9.99
    } else {
        1.0
    };

    let (mut sum_w, mut mx, mut my) = (0.0, 0.0, 0.0);
    for y in 0..h {
        for x in 0..w {
            let wt = sheet.moisture_content(x, y) + sheet.stain(x, y);
            if wt > 1e-6 {
                sum_w += wt;
                mx += wt * x as f64;
                my += wt * y as f64;
            }
        }
    }
    let aspect = if sum_w > 1e-9 {
        mx /= sum_w;
        my /= sum_w;
        let (mut vx, mut vy) = (0.0, 0.0);
        for y in 0..h {
            for x in 0..w {
                let wt = sheet.moisture_content(x, y) + sheet.stain(x, y);
                if wt > 1e-6 {
                    let dx = x as f64 - mx;
                    let dy = y as f64 - my;
                    vx += wt * dx * dx;
                    vy += wt * dy * dy;
                }
            }
        }
        if vy > 1e-9 {
            float::sqrt(vx / vy)
        } else {
            1.0
        }
    } else {
        1.0
    };

    (ring_ratio, aspect)
}
