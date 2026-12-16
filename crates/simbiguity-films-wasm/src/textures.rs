//! Procedural textures for `simbiguity-films-wasm`:
//! - 1500 nm soap-bubble Airy interference LUT via `simbiguity-render`,
//! - live per-texel draining-bubble thickness map (`DrainingFilm` + `fbm`
//!   convection swirls),
//! - live 2D Hele-Shaw foam cell & circular-arc Plateau-border canvas.

use core::f64::consts::PI;
use std::vec;
use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_films::{DrainingFilm, Foam2d, FoamCell, FoamEdge};
use simbiguity_math::float;
use simbiguity_render::brdf::{thin_film_lut, ThinFilm};
use simbiguity_render::Texture;
use simbiguity_texture::noise::Noise;

use crate::presets::BUBBLE_MAX_THICKNESS_NM;

/// Resolution of the bubble's live film-thickness texture (`width × height`).
pub const THICKNESS_TEX_W: u32 = 96;
/// Vertical (meridian) resolution of the bubble's film-thickness texture.
pub const THICKNESS_TEX_H: u32 = 64;

/// Resolution of the 2D Hele-Shaw foam texture.
pub const FOAM_TEX_SIZE: u32 = 384;

/// Bakes the exact Airy interference LUT for a free-standing soap bubble
/// (`n = 1.33` in air) spanning `0..=1500 nm` so high-order pastel bands show.
pub fn bake_soap_lut() -> Texture {
    let mut soap = ThinFilm::soap_bubble();
    soap.max_thickness_nm = BUBBLE_MAX_THICKNESS_NM;
    thin_film_lut(&soap)
}

/// Creates a blank linear RGBA8 texture sized for the bubble thickness map.
pub fn create_thickness_texture() -> Texture {
    Texture {
        width: THICKNESS_TEX_W,
        height: THICKNESS_TEX_H,
        pixels: vec![0u8; (THICKNESS_TEX_W * THICKNESS_TEX_H * 4) as usize],
        srgb: false,
    }
}

/// Fills `out` with normalised per-texel bubble thickness (`d_nm / 1500 nm`)
/// combining the simulated [`DrainingFilm`] meridian profile with seeded
/// [`Noise::fbm`] swirling convection plumes that fade smoothly as the film
/// approaches black film.
pub fn bake_bubble_thickness_map(
    film: &DrainingFilm,
    noise: &Noise,
    time_s: f64,
    out: &mut Texture,
) {
    let w = out.width as usize;
    let h = out.height as usize;
    let arc_len = film.arclength_m();
    let floor_nm = film.params().black_film_nm;
    let inv_max = 1.0 / BUBBLE_MAX_THICKNESS_NM;

    let drift_u = time_s * 0.025;
    let drift_v = -time_s * 0.04;

    for y in 0..h {
        let v = y as f64 / (h - 1).max(1) as f64;
        let s_m = (1.0 - v) * arc_len;
        let base_nm = film.thickness_nm_at(s_m);

        let sin_theta = float::sin(v * PI);
        let head_room = (base_nm - floor_nm).max(0.0);
        let swirl_amp = (head_room * 0.24).min(130.0) * sin_theta;

        for x in 0..w {
            let u = x as f64 / w as f64;
            let n1 = noise.fbm(u + drift_u, v + drift_v, 3, 3, 2, 0.55);
            let n2 = noise.fbm(
                u - drift_u * 0.6 + 0.37,
                v * 1.2 + drift_v * 0.5,
                5,
                4,
                1,
                0.5,
            );
            let swirl = (0.68 * n1 + 0.32 * n2 - 0.5) * 2.0;
            let d_nm = (base_nm + swirl_amp * swirl).max(floor_nm);
            let byte = float::round(float::clamp_f64(d_nm * inv_max, 0.0, 1.0) * 255.0) as u8;

            let idx = (y * w + x) * 4;
            out.pixels[idx] = byte;
            out.pixels[idx + 1] = byte;
            out.pixels[idx + 2] = byte;
            out.pixels[idx + 3] = 255;
        }
    }
}

/// Creates a blank sRGB texture sized for the 2D Hele-Shaw foam display.
pub fn create_foam_texture() -> Texture {
    Texture {
        width: FOAM_TEX_SIZE,
        height: FOAM_TEX_SIZE,
        pixels: vec![0u8; (FOAM_TEX_SIZE * FOAM_TEX_SIZE * 4) as usize],
        srgb: true,
    }
}

#[inline]
fn wrap_delta(dx: f64, l: f64) -> f64 {
    let half = 0.5 * l;
    let mut d = dx;
    if d > half {
        d -= l;
    } else if d < -half {
        d += l;
    }
    d
}

fn cell_colour_srgb(sides: usize) -> [f64; 3] {
    match sides {
        0..=3 => [0.16, 0.42, 0.90],
        4 => [0.18, 0.56, 0.88],
        5 => [0.24, 0.72, 0.82],
        6 => [0.34, 0.39, 0.46],
        7 => [0.82, 0.64, 0.28],
        8 => [0.88, 0.46, 0.30],
        _ => [0.86, 0.30, 0.46],
    }
}

/// Renders the periodic 2D circular-arc [`Foam2d`] network into an sRGB RGBA8
/// texture: cells shaded by `n − 6` with subtle soapy radial sheen, crisp
/// circular-arc Plateau borders, and bright `120°` vertex nodes.
pub fn bake_foam_texture(foam: &Foam2d, out: &mut Texture) {
    let size = out.width as usize;
    let l = foam.box_size();
    let inv_size = l / size as f64;

    for px in out.pixels.chunks_exact_mut(4) {
        px[0] = 22;
        px[1] = 26;
        px[2] = 34;
        px[3] = 255;
    }

    let verts = foam.vertices();
    let edges = foam.edges();

    for cell in foam.cells() {
        if cell.alive && cell.vertices.len() >= 3 {
            rasterize_foam_cell(cell, verts, edges, l, size, inv_size, out);
        }
    }

    draw_foam_borders(
        edges,
        verts,
        &foam.state().vertex_alive,
        l,
        size,
        inv_size,
        out,
    );
}

fn rasterize_foam_cell(
    cell: &FoamCell,
    verts: &[[f64; 2]],
    edges: &[FoamEdge],
    l: f64,
    size: usize,
    inv_size: f64,
    out: &mut Texture,
) {
    let c = cell.centroid;
    let mut poly: Vec<[f64; 2]> = Vec::with_capacity(cell.edges.len() * 5);
    for &eid in &cell.edges {
        let e = edges[eid];
        if !e.alive {
            continue;
        }
        let (va, vb, sign) = if e.left == cell.id {
            (e.v0, e.v1, 1.0)
        } else {
            (e.v1, e.v0, -1.0)
        };
        let pa = verts[va];
        let p0 = [wrap_delta(pa[0] - c[0], l), wrap_delta(pa[1] - c[1], l)];
        let pb = verts[vb];
        let dx = wrap_delta(pb[0] - pa[0], l);
        let dy = wrap_delta(pb[1] - pa[1], l);
        let chord = float::sqrt(dx * dx + dy * dy);
        let alpha = e.half_angle * sign;
        let subs = 4usize;
        for k in 0..subs {
            let t = k as f64 / subs as f64;
            let mut px = p0[0] + dx * t;
            let mut py = p0[1] + dy * t;
            if chord > 1e-9 && float::abs(alpha) > 1e-4 {
                let sag = 0.5 * chord * float::tan(0.5 * alpha) * (4.0 * t * (1.0 - t));
                px += (dy / chord) * sag;
                py += (-dx / chord) * sag;
            }
            poly.push([px, py]);
        }
    }
    if poly.len() < 3 {
        return;
    }

    let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in &poly {
        min_x = min_x.min(p[0]);
        max_x = max_x.max(p[0]);
        min_y = min_y.min(p[1]);
        max_y = max_y.max(p[1]);
    }
    let rad = float::sqrt((cell.area / PI).max(1e-4));
    let base_col = cell_colour_srgb(cell.sides);

    let ix0 = float::floor((c[0] + min_x) / inv_size) as i32 - 1;
    let ix1 = float::floor((c[0] + max_x) / inv_size) as i32 + 1;
    let iy0 = float::floor((c[1] + min_y) / inv_size) as i32 - 1;
    let iy1 = float::floor((c[1] + max_y) / inv_size) as i32 + 1;

    for iy in iy0..=iy1 {
        let ry = (iy as f64 + 0.5) * inv_size - c[1];
        let ty = iy.rem_euclid(size as i32) as usize;
        for ix in ix0..=ix1 {
            let rx = (ix as f64 + 0.5) * inv_size - c[0];
            if !point_in_polygon(rx, ry, &poly) {
                continue;
            }
            let tx = ix.rem_euclid(size as i32) as usize;
            let d_norm = float::clamp_f64(float::sqrt(rx * rx + ry * ry) / rad, 0.0, 1.3);
            let hi_x = rx / rad + 0.25;
            let hi_y = ry / rad - 0.25;
            let sheen = 0.14 * float::exp(-(hi_x * hi_x + hi_y * hi_y) * 3.5);
            let rim = 0.80 + 0.20 * (1.0 - 0.35 * d_norm);
            let idx = (ty * size + tx) * 4;
            for (ch, &base) in base_col.iter().enumerate() {
                let v = float::clamp_f64(base * rim + sheen, 0.0, 1.0);
                out.pixels[idx + ch] = float::round(v * 255.0) as u8;
            }
            out.pixels[idx + 3] = 255;
        }
    }
}

fn draw_foam_borders(
    edges: &[FoamEdge],
    verts: &[[f64; 2]],
    vertex_alive: &[bool],
    l: f64,
    size: usize,
    inv_size: f64,
    out: &mut Texture,
) {
    for e in edges {
        if !e.alive {
            continue;
        }
        let p0 = verts[e.v0];
        let p1 = verts[e.v1];
        let dx = wrap_delta(p1[0] - p0[0], l);
        let dy = wrap_delta(p1[1] - p0[1], l);
        let chord = float::sqrt(dx * dx + dy * dy);
        if chord <= 1e-9 {
            continue;
        }
        let nrx = dy / chord;
        let nry = -dx / chord;
        let sag_max = 0.5 * chord * float::tan(0.5 * e.half_angle);
        let steps = ((chord / inv_size) * 1.8) as usize + 8;
        for s in 0..=steps {
            let t = s as f64 / steps as f64;
            let sag = sag_max * (4.0 * t * (1.0 - t));
            let wx = p0[0] + dx * t + nrx * sag;
            let wy = p0[1] + dy * t + nry * sag;
            stamp_disc(
                out,
                size,
                wx / inv_size,
                wy / inv_size,
                1.55,
                [238, 245, 255],
            );
        }
    }

    for (vid, p) in verts.iter().enumerate() {
        if vertex_alive[vid] {
            stamp_disc(
                out,
                size,
                p[0] / inv_size,
                p[1] / inv_size,
                2.2,
                [255, 255, 255],
            );
        }
    }
}

fn stamp_disc(tex: &mut Texture, size: usize, cx: f64, cy: f64, radius: f64, rgb: [u8; 3]) {
    let r_i = float::floor(radius) as i32 + 1;
    let ix0 = float::floor(cx) as i32;
    let iy0 = float::floor(cy) as i32;
    for dy in -r_i..=r_i {
        let py = (iy0 + dy) as f64 + 0.5;
        let ty = (iy0 + dy).rem_euclid(size as i32) as usize;
        for dx in -r_i..=r_i {
            let px = (ix0 + dx) as f64 + 0.5;
            let dist = float::sqrt((px - cx) * (px - cx) + (py - cy) * (py - cy));
            if dist > radius {
                continue;
            }
            let alpha = float::clamp_f64((radius - dist) / 0.85, 0.0, 1.0);
            let tx = (ix0 + dx).rem_euclid(size as i32) as usize;
            let idx = (ty * size + tx) * 4;
            for (c, &fg_u8) in rgb.iter().enumerate() {
                let bg = f64::from(tex.pixels[idx + c]);
                let fg = f64::from(fg_u8);
                tex.pixels[idx + c] = float::round(bg + (fg - bg) * alpha) as u8;
            }
        }
    }
}

fn point_in_polygon(x: f64, y: f64, poly: &[[f64; 2]]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = (poly[i][0], poly[i][1]);
        let (xj, yj) = (poly[j][0], poly[j][1]);
        let intersect =
            ((yi > y) != (yj > y)) && (x < (xj - xi) * (y - yi) / ((yj - yi) + 1e-30) + xi);
        if intersect {
            inside = !inside;
        }
        j = i;
    }
    inside
}
