//! 3D terrain heightfield and dynamic water-surface mesh builders for
//! `simbiguity-rivers-wasm`.

use alloc::vec::Vec;

use simbiguity_math::float::{clamp_f64, sin};
use simbiguity_math::Vec3;
use simbiguity_render::Mesh;
use simbiguity_rivers::H_DRY;

/// World-to-render coordinate scale that centers any river preset inside a
/// consistent `~16`-unit 3D viewport with crisp vertical canyon relief.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderScale {
    /// Half horizontal span along X, metres.
    pub half_x: f64,
    /// Half horizontal span along Z, metres.
    pub half_z: f64,
    /// Scale from horizontal metres to render units.
    pub horiz_scale: f64,
    /// Scale from vertical metres to render units.
    pub vert_scale: f64,
    /// Minimum bed elevation subtracted before scaling, metres.
    pub base_y: f64,
}

impl RenderScale {
    /// Maps world point `(x_m, y_m, z_m)` into centered render coordinates.
    #[inline]
    pub fn world_to_render(&self, x_m: f64, y_m: f64, z_m: f64) -> Vec3 {
        Vec3::new(
            (x_m - self.half_x) * self.horiz_scale,
            (y_m - self.base_y) * self.vert_scale,
            (z_m - self.half_z) * self.horiz_scale,
        )
    }
}

/// Computes a [`RenderScale`] from grid dimensions `(w, h)`, cell spacing `dx`,
/// and bed elevations `bed` so every preset fills the camera cleanly.
pub fn compute_render_scale(w: usize, h: usize, dx: f64, bed: &[f64]) -> RenderScale {
    let span_x = ((w.saturating_sub(1)).max(1) as f64) * dx.max(1e-3);
    let span_z = ((h.saturating_sub(1)).max(1) as f64) * dx.max(1e-3);
    let max_span = span_x.max(span_z);
    let horiz_scale = 16.0 / max_span;

    let (mut min_b, mut max_b) = (f64::INFINITY, f64::NEG_INFINITY);
    for &b in bed {
        if b.is_finite() {
            if b < min_b {
                min_b = b;
            }
            if b > max_b {
                max_b = b;
            }
        }
    }
    if !min_b.is_finite() {
        min_b = 0.0;
        max_b = 1.0;
    }
    let elev_span = (max_b - min_b).max(1.0);
    // Keep vertical relief between ~2.2 and ~4.2 render units so canyon walls,
    // dams, and standing hydraulic jumps read clearly without looking spiky.
    let target_relief = clamp_f64(elev_span * 0.48, 2.2, 4.2);
    let vert_scale = target_relief / elev_span;

    RenderScale {
        half_x: 0.5 * span_x,
        half_z: 0.5 * span_z,
        horiz_scale,
        vert_scale,
        base_y: min_b,
    }
}

/// Builds counter-clockwise upward-facing triangle indices for a `w × h` grid.
pub fn grid_indices(w: usize, h: usize) -> Vec<u32> {
    if w < 2 || h < 2 {
        return Vec::new();
    }
    let mut indices = Vec::with_capacity((w - 1) * (h - 1) * 6);
    for z in 0..(h - 1) {
        for x in 0..(w - 1) {
            let a = (z * w + x) as u32;
            let b = a + 1;
            let c = a + w as u32;
            let d = c + 1;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    indices
}

/// Computes the smooth central-difference surface normal for height grid `heights`
/// at cell `(x, z)` in render coordinates.
pub fn compute_heightfield_normal(
    heights: &[f64],
    w: usize,
    h: usize,
    x: usize,
    z: usize,
    dx: f64,
    scale: &RenderScale,
) -> Vec3 {
    let xl = x.saturating_sub(1);
    let xr = (x + 1).min(w.saturating_sub(1));
    let zu = z.saturating_sub(1);
    let zd = (z + 1).min(h.saturating_sub(1));

    let dx_span = ((xr - xl).max(1) as f64) * dx * scale.horiz_scale;
    let dz_span = ((zd - zu).max(1) as f64) * dx * scale.horiz_scale;
    let dy_x = (heights[z * w + xr] - heights[z * w + xl]) * scale.vert_scale;
    let dy_z = (heights[zd * w + x] - heights[zu * w + x]) * scale.vert_scale;

    let tx = Vec3::new(dx_span, dy_x, 0.0);
    let tz = Vec3::new(0.0, dy_z, dz_span);
    tz.cross(tx).normalize().unwrap_or(Vec3::Y)
}

/// Computes the 3D water surface elevation at cell `idx`.
///
/// Dry cells (`depth <= H_DRY`) sink gently below the terrain bed so dry
/// riverbanks and canyon walls never z-fight with the water mesh.
#[inline]
pub fn water_surface_height(bed_m: f64, depth_m: f64) -> f64 {
    if depth_m <= H_DRY {
        bed_m - 0.14
    } else if depth_m < 0.04 {
        let t = (depth_m - H_DRY) / (0.04 - H_DRY);
        bed_m - 0.14 * (1.0 - t) + depth_m
    } else {
        bed_m + depth_m
    }
}

/// Builds the 3D terrain bed heightfield [`Mesh`] with central-difference
/// normals, normalized `[0, 1]^2` UVs, and tangents.
pub fn build_bed_mesh(w: usize, h: usize, dx: f64, bed: &[f64], scale: &RenderScale) -> Mesh {
    let count = w * h;
    let mut vertices = Vec::with_capacity(count * 6);
    let mut surface = Vec::with_capacity(count * 6);
    let inv_w = 1.0 / (w.saturating_sub(1).max(1) as f32);
    let inv_h = 1.0 / (h.saturating_sub(1).max(1) as f32);

    for z in 0..h {
        let wz = (z as f64) * dx;
        for x in 0..w {
            let wx = (x as f64) * dx;
            let idx = z * w + x;
            let p = scale.world_to_render(wx, bed[idx], wz);
            let n = compute_heightfield_normal(bed, w, h, x, z, dx, scale);
            let tang = Vec3::new(n.y, -n.x, 0.0).normalize().unwrap_or(Vec3::X);

            vertices.extend_from_slice(&[
                p.x as f32, p.y as f32, p.z as f32, n.x as f32, n.y as f32, n.z as f32,
            ]);
            surface.extend_from_slice(&[
                (x as f32) * inv_w,
                (z as f32) * inv_h,
                tang.x as f32,
                tang.y as f32,
                tang.z as f32,
                1.0,
            ]);
        }
    }

    Mesh {
        vertices,
        indices: grid_indices(w, h),
        surface,
    }
}

#[inline(never)]
fn water_ripple_normal(n: Vec3, wx: f64, wz: f64, u: f64, v: f64, time_s: f64) -> Vec3 {
    let speed = (u * u + v * v).sqrt();
    let amp = clamp_f64(0.015 + 0.035 * speed, 0.015, 0.14);
    let phase1 = (wx - u * time_s) * 2.1 + (wz - v * time_s) * 1.4;
    let phase2 = (wx * 1.3 + wz * 2.4) - (u + v) * time_s * 1.7;
    let rx = amp * sin(phase1);
    let rz = amp * sin(phase2);
    Vec3::new(n.x + rx, n.y, n.z + rz)
        .normalize()
        .unwrap_or(Vec3::Y)
}

#[inline(never)]
fn write_f32x6(dst: &mut [f32], src: [f32; 6], changed: &mut bool) {
    if !*changed {
        for i in 0..6 {
            if dst[i].to_bits() != src[i].to_bits() {
                *changed = true;
                break;
            }
        }
    }
    dst.copy_from_slice(&src);
}

/// Overwrites `mesh`'s dynamic 3D water-surface vertex and surface buffers in
/// place at `y = z + h` with normals derived from `∇(z + h)` plus flow-advected
/// micro-ripple detail normals, reusing the triangle index buffer when the
/// `(w, h)` grid topology is unchanged.
///
/// Uses `surf_h_scratch` to avoid heap allocations on warm ticks. Returns
/// `true` if any `vertices`, `surface`, or `indices` element changed
/// bit-for-bit relative to the previous contents of `mesh`.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub fn build_water_mesh_into(
    mesh: &mut Mesh,
    surf_h_scratch: &mut Vec<f64>,
    w: usize,
    h: usize,
    dx: f64,
    bed: &[f64],
    depth: &[f64],
    vx: &[f64],
    vz: &[f64],
    time_s: f64,
    scale: &RenderScale,
) -> bool {
    let count = w * h;
    surf_h_scratch.resize(count, 0.0);
    for i in 0..count {
        surf_h_scratch[i] = water_surface_height(bed[i], depth[i]);
    }

    let expected_floats = count * 6;
    let expected_indices = if w < 2 || h < 2 {
        0
    } else {
        (w - 1) * (h - 1) * 6
    };
    let mut changed = false;
    if mesh.vertices.len() != expected_floats || mesh.surface.len() != expected_floats {
        mesh.vertices.resize(expected_floats, 0.0);
        mesh.surface.resize(expected_floats, 0.0);
        changed = true;
    }
    if mesh.indices.len() != expected_indices {
        mesh.indices = grid_indices(w, h);
        changed = true;
    }

    let inv_w = 1.0 / (w.saturating_sub(1).max(1) as f32);
    let inv_h = 1.0 / (h.saturating_sub(1).max(1) as f32);

    for z in 0..h {
        let wz = (z as f64) * dx;
        let v_uv = (z as f32) * inv_h;
        for x in 0..w {
            let wx = (x as f64) * dx;
            let idx = z * w + x;
            let d = depth[idx];
            let p = scale.world_to_render(wx, surf_h_scratch[idx], wz);
            let mut n = compute_heightfield_normal(surf_h_scratch, w, h, x, z, dx, scale);

            // Flow-advected micro-ripple perturbation for shimmering Fresnel highlights.
            if d > 0.02 {
                n = water_ripple_normal(n, wx, wz, vx[idx], vz[idx], time_s);
            }

            let tang = Vec3::new(n.y, -n.x, 0.0).normalize().unwrap_or(Vec3::X);
            let off = idx * 6;
            let v_new = [
                p.x as f32, p.y as f32, p.z as f32, n.x as f32, n.y as f32, n.z as f32,
            ];
            let s_new = [
                (x as f32) * inv_w,
                v_uv,
                tang.x as f32,
                tang.y as f32,
                tang.z as f32,
                1.0,
            ];
            write_f32x6(&mut mesh.vertices[off..off + 6], v_new, &mut changed);
            write_f32x6(&mut mesh.surface[off..off + 6], s_new, &mut changed);
        }
    }

    changed
}

/// Builds the dynamic 3D water-surface [`Mesh`] at `y = z + h` with normals
/// derived from `∇(z + h)` plus flow-advected micro-ripple detail normals.
#[allow(clippy::too_many_arguments)]
pub fn build_water_mesh(
    w: usize,
    h: usize,
    dx: f64,
    bed: &[f64],
    depth: &[f64],
    vx: &[f64],
    vz: &[f64],
    time_s: f64,
    scale: &RenderScale,
) -> Mesh {
    let mut mesh = Mesh::default();
    let mut surf_h = Vec::with_capacity(w * h);
    let _ = build_water_mesh_into(
        &mut mesh,
        &mut surf_h,
        w,
        h,
        dx,
        bed,
        depth,
        vx,
        vz,
        time_s,
        scale,
    );
    mesh
}
