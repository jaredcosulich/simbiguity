//! Grid-accelerated Monte Carlo ray-triangle ground-cover estimator for grass meadows.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float::{clamp_f64, powf, sin_cos};
use simbiguity_math::Vec3;

use crate::meadow::DEFAULT_BLADE_WIDTH_RATIO;
use crate::mesh::Mesh;
use crate::scene::InstanceTransform;

/// Estimates ground cover `1 − P_gap` by casting `ray_count` seeded parallel rays
/// at `elevation_rad` above the horizontal through the actual triangles of `mesh`
/// placed at `transforms` (respecting horizontal width compensation stored in
/// `transform.tint[3]`).
///
/// Rays target interior ground points inside `[origin_xz, origin_xz + span_xz]`
/// inset by `max_height / tan(elevation_rad)` so oblique sightlines never leave
/// the patch before clearing the canopy top.
pub fn estimate_meadow_cover(
    mesh: &Mesh,
    transforms: &[InstanceTransform],
    origin_xz: [f64; 2],
    span_xz: [f64; 2],
    elevation_rad: f64,
    ray_count: usize,
    seed: u64,
) -> f64 {
    if transforms.is_empty() || mesh.indices.len() < 3 || ray_count == 0 {
        return 0.0;
    }
    let el = clamp_f64(elevation_rad, 0.05, core::f64::consts::FRAC_PI_2 - 0.02);
    let (sin_el, cos_el) = sin_cos(el);
    let cot_el = cos_el / sin_el;

    let mut max_h = 0.0_f64;
    let mut max_w = 1.0_f64;
    for t in transforms {
        if t.scale > max_h {
            max_h = t.scale;
        }
        let w = f64::from(t.tint[3]).max(1.0);
        if w > max_w {
            max_w = w;
        }
    }
    let reach = max_h * cot_el + max_h * 0.5 * max_w + 0.05;

    let ox = origin_xz[0];
    let oz = origin_xz[1];
    let sx = span_xz[0].max(1e-4);
    let sz = span_xz[1].max(1e-4);
    let margin_x = reach.min(sx * 0.25);
    let margin_z = reach.min(sz * 0.25);

    // Uniform 2D acceleration grid indexing clump root positions.
    let grid_n = 32usize;
    let inv_cell_x = (grid_n as f64) / sx;
    let inv_cell_z = (grid_n as f64) / sz;
    let mut cells: Vec<Vec<u32>> = vec![Vec::new(); grid_n * grid_n];
    for (idx, t) in transforms.iter().enumerate() {
        let max_g = (grid_n - 1) as isize;
        let gx = (((t.translation.x - ox) * inv_cell_x) as isize)
            .max(0)
            .min(max_g) as usize;
        let gz = (((t.translation.z - oz) * inv_cell_z) as isize)
            .max(0)
            .min(max_g) as usize;
        cells[gz * grid_n + gx].push(idx as u32);
    }

    // Pre-extract local mesh vertex positions and blade-width expansion vectors
    // once so width compensation matches `site/js/shaders/grass.vert` exactly.
    let vert_count = mesh.vertices.len() / 6;
    let has_surface = mesh.surface.len() >= vert_count * 6;
    let mut local_pos = Vec::with_capacity(vert_count);
    let mut local_expand = Vec::with_capacity(vert_count);
    for i in 0..vert_count {
        let p = mesh.position(i);
        local_pos.push(p);
        if has_surface {
            let s = &mesh.surface[i * 6..i * 6 + 6];
            let t = clamp_f64(p.y, 0.0, 1.0);
            let taper = (1.0 - powf(t, 3.4)).max(0.0);
            let edge = (f64::from(s[0]) - 0.5) * DEFAULT_BLADE_WIDTH_RATIO * taper;
            local_expand.push(Vec3::new(
                f64::from(s[2]) * edge,
                0.0,
                f64::from(s[4]) * edge,
            ));
        } else {
            local_expand.push(Vec3::ZERO);
        }
    }

    let mut rng = Rng::new(seed);
    let mut hits = 0usize;
    let ray_start_y = max_h + 1.0;

    for _ in 0..ray_count {
        let gx = ox + margin_x + rng.next_f64() * (sx - 2.0 * margin_x).max(1e-4);
        let gz = oz + margin_z + rng.next_f64() * (sz - 2.0 * margin_z).max(1e-4);
        let az = rng.next_f64() * core::f64::consts::TAU;
        let (saz, caz) = sin_cos(az);
        // Ray descends toward ground point (gx, 0, gz) along dir.
        let dir = Vec3::new(cos_el * caz, -sin_el, cos_el * saz);
        let t_ground = ray_start_y / sin_el;
        let ro = Vec3::new(gx - dir.x * t_ground, ray_start_y, gz - dir.z * t_ground);

        let top_x = gx - dir.x * (max_h / sin_el);
        let top_z = gz - dir.z * (max_h / sin_el);
        let pad = max_h * 0.55 * max_w + 0.05;
        let min_x = gx.min(top_x) - pad;
        let max_x = gx.max(top_x) + pad;
        let min_z = gz.min(top_z) - pad;
        let max_z = gz.max(top_z) + pad;

        let max_g = (grid_n - 1) as isize;
        let cx0 = (((min_x - ox) * inv_cell_x) as isize).max(0).min(max_g) as usize;
        let cx1 = (((max_x - ox) * inv_cell_x) as isize).max(0).min(max_g) as usize;
        let cz0 = (((min_z - oz) * inv_cell_z) as isize).max(0).min(max_g) as usize;
        let cz1 = (((max_z - oz) * inv_cell_z) as isize).max(0).min(max_g) as usize;

        let mut hit = false;
        'cells: for cz in cz0..=cz1 {
            for cx in cx0..=cx1 {
                for &ti in &cells[cz * grid_n + cx] {
                    let tr = &transforms[ti as usize];
                    let w_scale = clamp_f64(f64::from(tr.tint[3]), 1.0, 3.0);
                    let h = tr.scale;
                    let q = tr.rotation.normalize();
                    let r_bound = h * 0.55 * w_scale + 0.05;
                    let dx = tr.translation.x - gx;
                    let dz = tr.translation.z - gz;
                    let proj = (dx * (-dir.x) + dz * (-dir.z)) / (cos_el * cos_el).max(1e-6);
                    let clamped = clamp_f64(proj, 0.0, max_h / sin_el);
                    let px = gx - dir.x * clamped;
                    let pz = gz - dir.z * clamped;
                    let ddx = tr.translation.x - px;
                    let ddz = tr.translation.z - pz;
                    if ddx * ddx + ddz * ddz > r_bound * r_bound {
                        continue;
                    }
                    let xform_v = |vi: usize| -> Vec3 {
                        let widened = (local_pos[vi] + local_expand[vi] * (w_scale - 1.0)) * h;
                        tr.translation + q.rotate(widened)
                    };
                    for tri in mesh.indices.chunks_exact(3) {
                        let v0 = xform_v(tri[0] as usize);
                        let v1 = xform_v(tri[1] as usize);
                        let v2 = xform_v(tri[2] as usize);
                        if ray_hits_triangle(ro, dir, v0, v1, v2) {
                            hit = true;
                            break 'cells;
                        }
                    }
                }
            }
        }
        if hit {
            hits += 1;
        }
    }

    (hits as f64) / (ray_count as f64)
}

#[inline]
fn ray_hits_triangle(ro: Vec3, rd: Vec3, v0: Vec3, v1: Vec3, v2: Vec3) -> bool {
    let e1 = v1 - v0;
    let e2 = v2 - v0;
    let p = rd.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-12 {
        return false;
    }
    let inv_det = 1.0 / det;
    let tvec = ro - v0;
    let u = tvec.dot(p) * inv_det;
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let q = tvec.cross(e1);
    let v = rd.dot(q) * inv_det;
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    let t = e2.dot(q) * inv_det;
    t > 0.0
}
