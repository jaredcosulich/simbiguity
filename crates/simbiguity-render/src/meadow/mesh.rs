//! Curved, tapered multi-blade grass clump mesh builder.

use alloc::vec::Vec;

use simbiguity_math::float::{powf, sin, sin_cos, sqrt};
use simbiguity_math::Vec3;

use crate::meadow::{DEFAULT_BLADE_WIDTH_RATIO, DEFAULT_CLUMP_RADIUS_RATIO};
use crate::mesh::Mesh;

/// Builds a shared multi-blade curved grass clump [`Mesh`] spanning `y ∈ [0, 1]`
/// from root to tip for [`crate::GrassLayer`] (`site/js/shaders/grass.vert`).
///
/// Each blade is tapered along `segments` vertical bands (typically 3) with a
/// quadratic outward arch and `uv.y` running smoothly from `0.0` at the root to
/// `1.0` at the pointed tip. Blades fan around the clump centre at golden-angle
/// intervals so silhouettes stay full from every azimuth, rendered double-sided
/// with `Cull::Off` and automatic back-face normal flipping in `grass.frag`.
pub fn build_blade_clump_mesh(blades: u32, segments: u32) -> Mesh {
    build_blade_clump_mesh_shaped(
        blades,
        segments,
        DEFAULT_BLADE_WIDTH_RATIO,
        DEFAULT_CLUMP_RADIUS_RATIO,
    )
}

/// Variant of [`build_blade_clump_mesh`] accepting explicit normalized blade
/// base `width_ratio` (`blade_width / blade_height`) and `clump_radius_ratio`
/// (`clump_radius / blade_height`).
#[inline(never)]
pub fn build_blade_clump_mesh_shaped(
    blades: u32,
    segments: u32,
    width_ratio: f64,
    clump_radius_ratio: f64,
) -> Mesh {
    let blade_count = blades.max(1);
    let seg_count = segments.max(1);
    let w_ratio = width_ratio.max(1e-4);
    let r_ratio = clump_radius_ratio.max(0.0);

    let verts_per_blade = (seg_count as usize) * 2 + 1;
    let tris_per_blade = ((seg_count as usize) - 1) * 2 + 1;
    let total_verts = (blade_count as usize) * verts_per_blade;
    let mut vertices = Vec::with_capacity(total_verts * 6);
    let mut surface = Vec::with_capacity(total_verts * 6);
    let mut indices = Vec::with_capacity((blade_count as usize) * tris_per_blade * 3);

    let golden_angle = 2.399_963_229_728_653_f64;

    for bi in 0..blade_count {
        let frac = (f64::from(bi) + 0.5) / f64::from(blade_count);
        let angle = f64::from(bi) * golden_angle + 0.17;
        let radial = if blade_count == 1 {
            0.0
        } else {
            r_ratio * sqrt(frac)
        };
        let (sa, ca) = sin_cos(angle);
        let ox = radial * ca;
        let oz = radial * sa;

        let yaw = if blade_count == 1 {
            0.0
        } else {
            angle + 0.25 * sin(f64::from(bi) * 1.9 + 0.3)
        };
        let (sy, cy) = sin_cos(yaw);

        let h_frac = if blade_count == 1 {
            1.0
        } else {
            0.80 + 0.20 * f64::from((bi.wrapping_mul(7).wrapping_add(3)) % 11) / 10.0
        };
        let lean = if blade_count == 1 {
            0.30
        } else {
            0.22 + 0.16 * frac
        };

        let xform = |lx: f64, ly: f64, lz: f64| -> Vec3 {
            let rx = lx * cy + lz * sy;
            let rz = -lx * sy + lz * cy;
            Vec3::new(rx + ox, ly, rz + oz)
        };
        let xnorm = |nx: f64, ny: f64, nz: f64| -> Vec3 {
            Vec3::new(nx * cy + nz * sy, ny, -nx * sy + nz * cy)
                .normalize()
                .unwrap_or(Vec3::Y)
        };
        let tx = cy as f32;
        let tz = (-sy) as f32;
        let base_v = (vertices.len() / 6) as u32;

        let mut push = |p: Vec3, n: Vec3, u: f64, v: f64| -> u32 {
            let id = (vertices.len() / 6) as u32;
            vertices.extend_from_slice(&[
                p.x as f32, p.y as f32, p.z as f32, n.x as f32, n.y as f32, n.z as f32,
            ]);
            surface.extend_from_slice(&[u as f32, v as f32, tx, 0.0, tz, 1.0]);
            id
        };

        for si in 0..seg_count {
            let t = f64::from(si) / f64::from(seg_count);
            // Parallel-sided lower sheath tapering cleanly to a sharp tip.
            let taper = (1.0 - powf(t, 3.4)).max(0.0);
            let half_w = 0.5 * w_ratio * taper;
            let y = t * h_frac;
            let z = lean * t * t * h_frac;
            let slope_z = 2.0 * lean * t;
            let n = xnorm(0.0, 0.28 + 0.55 * slope_z, 1.0);
            push(xform(-half_w, y, z), n, 0.0, t);
            push(xform(half_w, y, z), n, 1.0, t);
        }

        let tip_n = xnorm(0.0, 0.35 + 1.1 * lean, 1.0);
        let tip = push(xform(0.0, h_frac, lean * h_frac), tip_n, 0.5, 1.0);

        for si in 0..(seg_count - 1) {
            let r0 = base_v + si * 2;
            let r1 = r0 + 2;
            indices.extend_from_slice(&[r0, r0 + 1, r1 + 1, r0, r1 + 1, r1]);
        }
        let last_row = base_v + (seg_count - 1) * 2;
        indices.extend_from_slice(&[last_row, last_row + 1, tip]);
    }

    Mesh {
        vertices,
        indices,
        surface,
    }
}
