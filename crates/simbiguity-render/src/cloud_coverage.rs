//! Optional 2D horizontal cloud coverage map sampling and uniform encoding
//! shared by [`crate::clouds::CloudLayer`] and `site/js/shaders/clouds.frag`.

use simbiguity_math::{float, Vec3};

use crate::scene::{Texture, TextureId};

/// Encodes `u_cloudCoverage = [xmin, zmin, 1 / (xmax - xmin), 1 / (zmax - zmin)]`,
/// or `[0.0; 4]` when `coverage_map` is `None` or degenerate.
pub(crate) fn coverage_uniform(coverage_map: Option<(TextureId, [f64; 4])>) -> [f32; 4] {
    if let Some((_, [xmin, zmin, xmax, zmax])) = coverage_map {
        let inv_dx = (1.0 / (xmax - xmin)) as f32;
        let inv_dz = (1.0 / (zmax - zmin)) as f32;
        if inv_dx > 0.0 && inv_dz > 0.0 && inv_dx.is_finite() && inv_dz.is_finite() {
            return [xmin as f32, zmin as f32, inv_dx, inv_dz];
        }
    }
    [0.0; 4]
}

/// Samples an optional 2D horizontal coverage map bilinearly at `(pos.x, pos.z)`.
/// Returns `1.0` when disabled or missing, `0.0` outside the world bounds.
pub(crate) fn sample_coverage_map(
    coverage_map: Option<(TextureId, [f64; 4])>,
    pos: Vec3,
    textures: &[Texture],
) -> f64 {
    let Some((tex_id, [xmin, zmin, xmax, zmax])) = coverage_map else {
        return 1.0;
    };
    let dx = xmax - xmin;
    let dz = zmax - zmin;
    if !(dx.is_finite() && dz.is_finite() && dx > 0.0 && dz > 0.0) {
        return 1.0;
    }
    let u = (pos.x - xmin) / dx;
    let v = (pos.z - zmin) / dz;
    if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
        return 0.0;
    }
    let Some(tex) = textures.get(tex_id.0 as usize) else {
        return 1.0;
    };
    sample_texture_red_bilinear(tex, u, v)
}

fn sample_texture_red_bilinear(tex: &Texture, u: f64, v: f64) -> f64 {
    let w = tex.width as usize;
    let h = tex.height as usize;
    if w == 0 || h == 0 || tex.pixels.len() < w * h * 4 {
        return 1.0;
    }
    let fx = (u.clamp(0.0, 1.0) * w as f64 - 0.5).clamp(0.0, (w - 1) as f64);
    let fy = (v.clamp(0.0, 1.0) * h as f64 - 0.5).clamp(0.0, (h - 1) as f64);
    let x0 = float::floor(fx) as usize;
    let y0 = float::floor(fy) as usize;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = fx - x0 as f64;
    let ty = fy - y0 as f64;
    let at = |x: usize, y: usize| f64::from(tex.pixels[(y * w + x) * 4]) / 255.0;
    let c00 = at(x0, y0);
    let c10 = at(x1, y0);
    let c01 = at(x0, y1);
    let c11 = at(x1, y1);
    let a = c00 + (c10 - c00) * tx;
    let b = c01 + (c11 - c01) * tx;
    a + (b - a) * ty
}
