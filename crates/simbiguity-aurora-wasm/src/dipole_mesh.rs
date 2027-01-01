//! Geometry and texture builders for the 3D Earth Dipole Magnetic Bottle scene:
//! UV sphere mesh, Earth polar auroral oval texture, dipole field-line cage,
//! and helical Boris trajectory trail tubes.

use std::vec::Vec;

use simbiguity_aurora::{DipoleField, DEFAULT_ATMOSPHERE_ALT_KM};
use simbiguity_math::{float, Vec3};
use simbiguity_render::{Mesh, Texture};

use crate::dipole_scene::{geomag_re_to_world, DipoleBottleState};
use crate::fjord_view::solid_srgb_texture;
use crate::spectral::SpectralPrimaries;

/// Builds a UV-mapped sphere mesh of radius `radius`.
pub(crate) fn build_uv_sphere(radius: f64, segs_u: usize, segs_v: usize) -> Mesh {
    let mut vertices = Vec::with_capacity((segs_u + 1) * (segs_v + 1) * 6);
    let mut surface = Vec::with_capacity((segs_u + 1) * (segs_v + 1) * 6);
    let mut indices = Vec::with_capacity(segs_u * segs_v * 6);

    for iv in 0..=segs_v {
        let v = (iv as f64) / (segs_v as f64);
        let theta = v * core::f64::consts::PI; // 0 = north pole (+Y), pi = south pole (-Y)
        let (st, ct) = float::sin_cos(theta);
        for iu in 0..=segs_u {
            let u = (iu as f64) / (segs_u as f64);
            let phi = u * core::f64::consts::TAU;
            let (sp, cp) = float::sin_cos(phi);
            let nx = st * cp;
            let ny = ct;
            let nz = st * sp;
            vertices.extend_from_slice(&[
                (nx * radius) as f32,
                (ny * radius) as f32,
                (nz * radius) as f32,
                nx as f32,
                ny as f32,
                nz as f32,
            ]);
            surface.extend_from_slice(&[
                u as f32,
                (1.0 - v) as f32,
                -sp as f32,
                0.0,
                cp as f32,
                1.0,
            ]);
        }
    }
    let stride = (segs_u + 1) as u32;
    for iv in 0..segs_v {
        for iu in 0..segs_u {
            let a = (iv as u32) * stride + (iu as u32);
            let b = a + 1;
            let c = a + stride;
            let d = c + 1;
            indices.extend_from_slice(&[a, b, c, b, d, c]);
        }
    }
    Mesh {
        vertices,
        indices,
        surface,
    }
}

/// Bakes an Earth globe texture in place into `tex` with deep oceans, polar ice
/// caps, and glowing northern/southern auroral oval rings for `kp_index`.
pub(crate) fn bake_earth_oval_texture_into(
    tex: &mut Texture,
    kp_index: f64,
    primaries: &SpectralPrimaries,
) {
    const W: usize = 256;
    const H: usize = 128;
    if tex.pixels.len() != W * H * 4 {
        tex.pixels.resize(W * H * 4, 255);
    }
    tex.width = W as u32;
    tex.height = H as u32;
    tex.srgb = true;
    let oval_lat = DipoleField::auroral_oval_latitude_deg(kp_index);
    let oval_width = 3.8 + 0.45 * float::clamp_f64(kp_index, 0.0, 9.0);
    let inv_2w2 = 2.0 * oval_width * oval_width;
    let kp_scale = 0.65 + 0.12 * kp_index;

    let mut px_chunks = tex.pixels.chunks_exact_mut(4);
    for iy in 0..H {
        let v = (iy as f64 + 0.5) / (H as f64);
        // v = 0 -> south pole (-90°), v = 1 -> north pole (+90°)
        let lat_deg = (v - 0.5) * 180.0;
        let abs_lat = float::abs(lat_deg);
        let cos_lat = float::cos(lat_deg * 0.045);
        let dlat = abs_lat - oval_lat;
        let oval = float::exp(-(dlat * dlat) / inv_2w2);
        let lat_07 = lat_deg * 0.07;
        let lat_03 = lat_deg * 0.3;
        for ix in 0..W {
            let u = (ix as f64 + 0.5) / (W as f64);
            let lon = u * core::f64::consts::TAU;

            // Stylized midnight ocean + subtle dark continents + arctic/antarctic ice.
            let cont = float::sin(lon * 2.0 + 0.4) * cos_lat + 0.5 * float::sin(lon * 5.0 - lat_07);
            let is_land = cont > 0.35 && abs_lat < 74.0;
            let is_ice = abs_lat > 72.0 + 4.0 * float::sin(lon * 3.0);

            let (mut r, mut g, mut b) = if is_ice {
                (0.32, 0.42, 0.56)
            } else if is_land {
                (0.06, 0.11, 0.10)
            } else {
                (0.025, 0.060, 0.145)
            };

            // Luminous northern & southern auroral oval rings!
            let shimmer = 0.72 + 0.28 * float::sin(lon * 7.0 + lat_03);
            let glow = oval * shimmer * kp_scale;
            r = (r + 0.22 * glow).min(1.0);
            g = (g + 0.98 * glow).min(1.0);
            b = (b + 0.38 * glow).min(1.0);

            if let Some(px) = px_chunks.next() {
                px[0] = primaries.encode_srgb_u8(r);
                px[1] = primaries.encode_srgb_u8(g);
                px[2] = primaries.encode_srgb_u8(b);
                px[3] = 255;
            }
        }
    }
}

/// Bakes an Earth globe texture with deep oceans, polar ice caps, and glowing
/// northern/southern auroral oval rings whose latitude expands with `kp_index`.
pub(crate) fn bake_earth_oval_texture(kp_index: f64, primaries: &SpectralPrimaries) -> Texture {
    let mut tex = solid_srgb_texture(256, 128, 255);
    bake_earth_oval_texture_into(&mut tex, kp_index, primaries);
    tex
}

/// Appends a smooth cylindrical tube along `points` with radius `radius` into
/// `(vertices, indices)`.
fn append_tube(
    points: &[Vec3],
    radius: f64,
    sides: usize,
    vertices: &mut Vec<f32>,
    indices: &mut Vec<u32>,
) {
    if points.len() < 2 || sides < 3 {
        return;
    }
    let base_v = (vertices.len() / 6) as u32;
    for (i, &p) in points.iter().enumerate() {
        let prev = points[i.saturating_sub(1)];
        let next = points[(i + 1).min(points.len() - 1)];
        let tang = (next - prev).normalize().unwrap_or(Vec3::Y);
        let up_ref = if float::abs(tang.y) < 0.9 {
            Vec3::Y
        } else {
            Vec3::X
        };
        let b1 = tang.cross(up_ref).normalize().unwrap_or(Vec3::X);
        let b2 = tang.cross(b1).normalize().unwrap_or(Vec3::Z);

        for s in 0..sides {
            let ang = (s as f64) * core::f64::consts::TAU / (sides as f64);
            let (sa, ca) = float::sin_cos(ang);
            let n = b1 * ca + b2 * sa;
            let q = p + n * radius;
            vertices.extend_from_slice(&[
                q.x as f32, q.y as f32, q.z as f32, n.x as f32, n.y as f32, n.z as f32,
            ]);
        }
    }
    let s_u32 = sides as u32;
    for i in 0..(points.len() - 1) {
        let row0 = base_v + (i as u32) * s_u32;
        let row1 = row0 + s_u32;
        for s in 0..sides {
            let sn = ((s + 1) % sides) as u32;
            let a = row0 + s as u32;
            let b = row0 + sn;
            let c = row1 + s as u32;
            let d = row1 + sn;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
}

/// Builds the combined 3D dipole magnetic field-line cage mesh (`L = 3.5, 4.8, 6.2`).
pub(crate) fn build_dipole_field_lines_mesh(dipole: &DipoleField) -> Mesh {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let shells = [3.5_f64, 4.8, 6.2];
    let n_lon = 6usize;
    let steps = 40usize;

    for &l_shell in &shells {
        let Ok(lat_max) = dipole.footprint_latitude_rad(l_shell, DEFAULT_ATMOSPHERE_ALT_KM) else {
            continue;
        };
        for il in 0..n_lon {
            let lon = (il as f64) * core::f64::consts::TAU / (n_lon as f64) + 0.25;
            let mut pts = Vec::with_capacity(steps + 1);
            for k in 0..=steps {
                let frac = (k as f64) / (steps as f64);
                let lat = -lat_max + 2.0 * lat_max * frac;
                let p_re = dipole.field_line_point_re(l_shell, lon, lat);
                pts.push(geomag_re_to_world(p_re));
            }
            append_tube(&pts, 0.032, 6, &mut vertices, &mut indices);
        }
    }

    Mesh {
        vertices,
        indices,
        surface: Vec::new(),
    }
}

/// Rebuilds live helical trajectory trail tubes in place into `mesh`, reusing
/// existing vertex/index capacity and `pts_scratch` without heap allocations.
pub(crate) fn rebuild_particle_trails_mesh_into(
    mesh: &mut Mesh,
    state: &DipoleBottleState,
    loss_cone: bool,
    pts_scratch: &mut Vec<Vec3>,
) {
    mesh.vertices.clear();
    mesh.indices.clear();
    let rad = if loss_cone { 0.055 } else { 0.048 };
    for bp in &state.particles {
        if bp.is_loss_cone != loss_cone || bp.trail.len() < 2 {
            continue;
        }
        pts_scratch.clear();
        pts_scratch.extend(bp.trail.iter().copied());
        append_tube(pts_scratch, rad, 6, &mut mesh.vertices, &mut mesh.indices);
    }
}

/// Pre-allocates an empty trail mesh with capacity for maximum trail length so
/// initial and warm rebuilds allocate nothing.
pub(crate) fn empty_particle_trails_mesh(state: &DipoleBottleState, loss_cone: bool) -> Mesh {
    let count = state
        .particles
        .iter()
        .filter(|bp| bp.is_loss_cone == loss_cone)
        .count();
    let max_pts = crate::dipole_scene::TRAIL_LEN;
    let sides = 6usize;
    Mesh {
        vertices: Vec::with_capacity(count * max_pts * sides * 6),
        indices: Vec::with_capacity(count * max_pts.saturating_sub(1) * sides * 6),
        surface: Vec::new(),
    }
}

/// Builds live helical trajectory trail tubes for either trapped (`loss_cone == false`)
/// or loss-cone precipitating (`loss_cone == true`) particles, pre-reserving
/// capacity for maximum trail length so warm steps allocate nothing.
#[cfg(test)]
pub(crate) fn build_particle_trails_mesh(state: &DipoleBottleState, loss_cone: bool) -> Mesh {
    let mut mesh = empty_particle_trails_mesh(state, loss_cone);
    let mut pts_scratch = Vec::with_capacity(crate::dipole_scene::TRAIL_LEN);
    rebuild_particle_trails_mesh_into(&mut mesh, state, loss_cone, &mut pts_scratch);
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In-place `rebuild_particle_trails_mesh_into` and
    /// `bake_earth_oval_texture_into` match fresh builders bit-for-bit without
    /// reallocating pre-reserved buffers.
    #[test]
    fn dipole_in_place_rebuilds_match_fresh_builders_bit_for_bit() {
        let primaries = SpectralPrimaries::compute();
        let mut state = DipoleBottleState::new();
        let mut trapped = build_particle_trails_mesh(&state, false);
        let mut loss = build_particle_trails_mesh(&state, true);
        let trapped_ptr = trapped.vertices.as_ptr();
        let loss_ptr = loss.vertices.as_ptr();
        let mut scratch = Vec::with_capacity(crate::dipole_scene::TRAIL_LEN);

        state.advance(0.16);
        rebuild_particle_trails_mesh_into(&mut trapped, &state, false, &mut scratch);
        rebuild_particle_trails_mesh_into(&mut loss, &state, true, &mut scratch);

        let fresh_trapped = build_particle_trails_mesh(&state, false);
        let fresh_loss = build_particle_trails_mesh(&state, true);
        assert_eq!(trapped.vertices.as_ptr(), trapped_ptr);
        assert_eq!(loss.vertices.as_ptr(), loss_ptr);
        assert_eq!(trapped.vertices, fresh_trapped.vertices);
        assert_eq!(trapped.indices, fresh_trapped.indices);
        assert_eq!(loss.vertices, fresh_loss.vertices);
        assert_eq!(loss.indices, fresh_loss.indices);

        let mut earth = bake_earth_oval_texture(2.0, &primaries);
        let earth_ptr = earth.pixels.as_ptr();
        bake_earth_oval_texture_into(&mut earth, 7.5, &primaries);
        let fresh_earth = bake_earth_oval_texture(7.5, &primaries);
        assert_eq!(earth.pixels.as_ptr(), earth_ptr);
        assert_eq!(earth.pixels, fresh_earth.pixels);
    }
}
