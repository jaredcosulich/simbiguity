//! Procedural 3D storm-valley terrain, architecture, and overlay mesh builders.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_lightning::{rolling_sphere_height_2d, LightningRod};
use simbiguity_math::float::{cos, exp, sin, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::Mesh;

/// Deterministic signed pseudo-random hash in `[-1.0, 1.0]` from two `u64` keys.
#[inline]
pub(crate) fn hash_u64(a: u64, b: u64) -> f64 {
    let mut h = a
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(b.wrapping_mul(0xBF58_476D_1CE4_E5B9));
    h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    ((h & 0xFFFF) as f64 / 32767.5) - 1.0
}

/// Quantizes a normalized floating-point channel (`0.0..=1.0`) to `u8`.
#[inline]
pub(crate) fn to_u8(c: f64) -> u8 {
    (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Linearly interpolates two RGB triples with `t` clamped to `[0.0, 1.0]`.
#[inline]
pub(crate) fn lerp_rgb(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    let u = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * u,
        a[1] + (b[1] - a[1]) * u,
        a[2] + (b[2] - a[2]) * u,
    ]
}

/// Appends `src` into `dst` after applying a per-axis `scale` and world `offset`.
pub(crate) fn append_transformed(dst: &mut Mesh, src: &Mesh, offset: Vec3, scale: Vec3) {
    let base = dst.vertex_count() as u32;
    let keep_surf = (dst.has_surface() || dst.vertices.is_empty()) && src.has_surface();
    for v in src.vertices.chunks_exact(6) {
        let px = v[0] * scale.x as f32 + offset.x as f32;
        let py = v[1] * scale.y as f32 + offset.y as f32;
        let pz = v[2] * scale.z as f32 + offset.z as f32;
        dst.vertices
            .extend_from_slice(&[px, py, pz, v[3], v[4], v[5]]);
    }
    dst.indices.extend(src.indices.iter().map(|i| i + base));
    if keep_surf {
        dst.surface.extend_from_slice(&src.surface);
    } else {
        dst.surface.clear();
    }
}

/// Returns a tiny hidden degenerate triangle far below ground so dynamic mesh slots stay valid.
pub(crate) fn empty_hidden_mesh() -> Mesh {
    Mesh {
        vertices: vec![
            0.0, -500.0, 0.0, 0.0, 1.0, 0.0, 0.01, -500.0, 0.0, 0.0, 1.0, 0.0, 0.0, -500.0, 0.01,
            0.0, 1.0, 0.0,
        ],
        indices: vec![0, 1, 2],
        surface: Vec::new(),
    }
}

/// Appends a single tapered `sides`-sided cylinder tube from `p0` (radius `r0`)
/// to `p1` (radius `r1`) into `mesh`.
pub(crate) fn push_tapered_tube(
    mesh: &mut Mesh,
    p0: Vec3,
    p1: Vec3,
    r0: f64,
    r1: f64,
    sides: usize,
) {
    let delta = p1 - p0;
    let len = delta.length();
    if len < 1e-5 {
        return;
    }
    let axis = delta * (1.0 / len);
    let hint = if axis.y.abs() > 0.92 {
        Vec3::X
    } else {
        Vec3::Y
    };
    let right = axis.cross(hint).normalize().unwrap_or(Vec3::X);
    let fwd = right.cross(axis).normalize().unwrap_or(Vec3::Z);

    let base = mesh.vertex_count() as u32;
    let n = sides.max(3);
    let step = core::f64::consts::TAU / n as f64;

    for i in 0..n {
        let ang = i as f64 * step;
        let dir = right * cos(ang) + fwd * sin(ang);
        let v0 = p0 + dir * r0;
        let v1 = p1 + dir * r1;
        mesh.vertices.extend_from_slice(&[
            v0.x as f32,
            v0.y as f32,
            v0.z as f32,
            dir.x as f32,
            dir.y as f32,
            dir.z as f32,
            v1.x as f32,
            v1.y as f32,
            v1.z as f32,
            dir.x as f32,
            dir.y as f32,
            dir.z as f32,
        ]);
    }
    for i in 0..n {
        let next = (i + 1) % n;
        let a0 = base + (2 * i) as u32;
        let a1 = a0 + 1;
        let b0 = base + (2 * next) as u32;
        let b1 = b0 + 1;
        mesh.indices.extend_from_slice(&[a0, b0, a1, a1, b0, b1]);
    }
}

/// Evaluates the rolling storm-valley terrain elevation (metres) at `(x, z)`.
///
/// Keeps the central village plateau (`r < 48 m`) nearly flat around `y = 0`
/// and rises smoothly into surrounding wooded storm hills (`y ≈ 18..42 m`).
pub fn valley_elevation(x: f64, z: f64) -> f64 {
    let r = sqrt(x * x + z * z);
    let rim = ((r - 48.0) / 85.0).clamp(0.0, 1.0);
    let bowl = 28.0 * rim * rim;
    let back_hill = ((-z - 35.0) / 110.0).clamp(0.0, 1.0);
    let ridge = 24.0 * back_hill * back_hill;
    let undul =
        (3.5 * sin(x * 0.032 + 0.5) * cos(z * 0.028 - 0.3) + 2.2 * cos((x - z) * 0.045)) * rim;
    let ex = (x - 52.0) / 22.0;
    let ez = (z + 8.0) / 22.0;
    let knoll = 4.2 * exp(-(ex * ex + ez * ez));
    (bowl + ridge + undul + knoll).max(0.0)
}

/// Builds a storm-valley heightfield mesh with smooth outward normals and UVs.
pub(crate) fn build_terrain_mesh(half_extent: f64, grid_n: usize, flat: bool) -> Mesh {
    let n = grid_n.max(4);
    let span = 2.0 * half_extent;
    let mut vertices = Vec::with_capacity(n * n * 6);
    let mut surface = Vec::with_capacity(n * n * 6);
    let mut indices = Vec::with_capacity((n - 1) * (n - 1) * 6);

    let sample = |ix: usize, iz: usize| -> Vec3 {
        let u = ix as f64 / (n - 1) as f64;
        let v = iz as f64 / (n - 1) as f64;
        let x = -half_extent + u * span;
        let z = -half_extent + v * span;
        let y = if flat { 0.0 } else { valley_elevation(x, z) };
        Vec3::new(x, y, z)
    };

    for iz in 0..n {
        for ix in 0..n {
            let p = sample(ix, iz);
            let pl = sample(ix.saturating_sub(1), iz);
            let pr = sample((ix + 1).min(n - 1), iz);
            let pb = sample(ix, iz.saturating_sub(1));
            let pf = sample(ix, (iz + 1).min(n - 1));
            let tx = pr - pl;
            let tz = pf - pb;
            let norm = tz.cross(tx).normalize().unwrap_or(Vec3::Y);
            let tang = tx.normalize().unwrap_or(Vec3::X);

            vertices.extend_from_slice(&[
                p.x as f32,
                p.y as f32,
                p.z as f32,
                norm.x as f32,
                norm.y as f32,
                norm.z as f32,
            ]);
            let u = ix as f32 / (n - 1) as f32;
            let v = iz as f32 / (n - 1) as f32;
            surface.extend_from_slice(&[u, v, tang.x as f32, tang.y as f32, tang.z as f32, 1.0]);
        }
    }
    for iz in 0..(n - 1) {
        for ix in 0..(n - 1) {
            let a = (iz * n + ix) as u32;
            let b = a + 1;
            let c = a + n as u32;
            let d = c + 1;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    Mesh {
        vertices,
        indices,
        surface,
    }
}

/// Builds a pitched gable roof prism (ridge along X) centred at its base.
pub(crate) fn build_gable_roof_mesh(width_x: f64, depth_z: f64, ridge_h: f64) -> Mesh {
    let hx = (width_x * 0.5) as f32;
    let hz = (depth_z * 0.5) as f32;
    let h = ridge_h as f32;

    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    let mut push_quad = |a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]| {
        let va = Vec3::new(f64::from(a[0]), f64::from(a[1]), f64::from(a[2]));
        let vb = Vec3::new(f64::from(b[0]), f64::from(b[1]), f64::from(b[2]));
        let vc = Vec3::new(f64::from(c[0]), f64::from(c[1]), f64::from(c[2]));
        let n = (vb - va).cross(vc - va).normalize().unwrap_or(Vec3::Y);
        let nf = [n.x as f32, n.y as f32, n.z as f32];
        let base = (vertices.len() / 6) as u32;
        for p in [a, b, c, d] {
            vertices.extend_from_slice(&[p[0], p[1], p[2], nf[0], nf[1], nf[2]]);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    };

    push_quad([-hx, 0.0, hz], [hx, 0.0, hz], [hx, h, 0.0], [-hx, h, 0.0]);
    push_quad([hx, 0.0, -hz], [-hx, 0.0, -hz], [-hx, h, 0.0], [hx, h, 0.0]);

    let mut push_tri = |a: [f32; 3], b: [f32; 3], c: [f32; 3]| {
        let va = Vec3::new(f64::from(a[0]), f64::from(a[1]), f64::from(a[2]));
        let vb = Vec3::new(f64::from(b[0]), f64::from(b[1]), f64::from(b[2]));
        let vc = Vec3::new(f64::from(c[0]), f64::from(c[1]), f64::from(c[2]));
        let n = (vb - va).cross(vc - va).normalize().unwrap_or(Vec3::Y);
        let nf = [n.x as f32, n.y as f32, n.z as f32];
        let base = (vertices.len() / 6) as u32;
        for p in [a, b, c] {
            vertices.extend_from_slice(&[p[0], p[1], p[2], nf[0], nf[1], nf[2]]);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2]);
    };

    push_tri([hx, 0.0, hz], [hx, 0.0, -hz], [hx, h, 0.0]);
    push_tri([-hx, 0.0, -hz], [-hx, 0.0, hz], [-hx, h, 0.0]);

    Mesh {
        vertices,
        indices,
        surface: Vec::new(),
    }
}

/// Builds a multi-tier conifer pine foliage mesh (3 overlapping tapered cones).
pub(crate) fn build_pine_foliage_mesh() -> Mesh {
    let mut m = Mesh::default();
    let tiers: [(f64, f64, f64); 3] = [(0.0, 4.2, 6.2), (3.4, 3.3, 5.4), (6.4, 2.2, 4.6)];
    for (y0, r, h) in tiers {
        let mut cone = build_spire_cone_mesh(r, h, 8);
        for v in cone.vertices.chunks_exact_mut(6) {
            v[1] += y0 as f32;
        }
        m.append(&cone);
    }
    m
}

/// Builds an `sides`-sided tapered spire cone from `y = 0` (base `radius`) to `y = height`.
pub(crate) fn build_spire_cone_mesh(radius: f64, height: f64, sides: usize) -> Mesh {
    let n = sides.max(4);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let apex = Vec3::new(0.0, height, 0.0);

    for i in 0..n {
        let a0 = (i as f64) * core::f64::consts::TAU / n as f64;
        let a1 = ((i + 1) % n) as f64 * core::f64::consts::TAU / n as f64;
        let p0 = Vec3::new(radius * cos(a0), 0.0, radius * sin(a0));
        let p1 = Vec3::new(radius * cos(a1), 0.0, radius * sin(a1));
        let norm = (p1 - p0).cross(apex - p0).normalize().unwrap_or(Vec3::Y);
        let base = (vertices.len() / 6) as u32;
        for p in [p0, p1, apex] {
            vertices.extend_from_slice(&[
                p.x as f32,
                p.y as f32,
                p.z as f32,
                norm.x as f32,
                norm.y as f32,
                norm.z as f32,
            ]);
        }
        indices.extend_from_slice(&[base, base + 2, base + 1]);
    }

    Mesh {
        vertices,
        indices,
        surface: Vec::new(),
    }
}

/// Builds a 3D revolved IEC 62305 rolling-sphere protection tent around `(rod_x, 0, rod_z)`.
pub(crate) fn build_protection_cone_mesh(
    rod_x: f64,
    rod_z: f64,
    rod_height: f64,
    sphere_radius: f64,
) -> Mesh {
    let Ok(rod) = LightningRod::new(0.0, 0.0, 0.0, rod_height) else {
        return empty_hidden_mesh();
    };
    let max_r = if rod_height >= sphere_radius {
        sphere_radius
    } else {
        sqrt((2.0 * sphere_radius * rod_height - rod_height * rod_height).max(0.0))
    };
    if max_r < 0.5 {
        return empty_hidden_mesh();
    }

    let rings = 14usize;
    let segs = 32usize;
    let mut vertices = Vec::with_capacity((rings + 1) * segs * 6);
    let mut indices = Vec::with_capacity(rings * segs * 6);

    for ir in 0..=rings {
        let t = ir as f64 / rings as f64;
        let r = t * max_r;
        let y = rolling_sphere_height_2d(r, &[rod], 0.0, sphere_radius).unwrap_or(0.0);
        let r_next = ((t + 0.02).min(1.0)) * max_r;
        let y_next = rolling_sphere_height_2d(r_next, &[rod], 0.0, sphere_radius).unwrap_or(0.0);
        let slope = if r_next > r + 1e-4 {
            (y_next - y) / (r_next - r)
        } else {
            -1.0
        };
        for is in 0..segs {
            let ang = (is as f64) * core::f64::consts::TAU / segs as f64;
            let (sa, ca) = (sin(ang), cos(ang));
            let px = rod_x + r * ca;
            let pz = rod_z + r * sa;
            let n = Vec3::new(-slope * ca, 1.0, -slope * sa)
                .normalize()
                .unwrap_or(Vec3::Y);
            vertices.extend_from_slice(&[
                px as f32,
                y.max(0.05) as f32,
                pz as f32,
                n.x as f32,
                n.y as f32,
                n.z as f32,
            ]);
        }
    }

    for ir in 0..rings {
        for is in 0..segs {
            let next = (is + 1) % segs;
            let a = (ir * segs + is) as u32;
            let b = (ir * segs + next) as u32;
            let c = ((ir + 1) * segs + is) as u32;
            let d = ((ir + 1) * segs + next) as u32;
            indices.extend_from_slice(&[a, b, c, b, d, c]);
        }
    }

    Mesh {
        vertices,
        indices,
        surface: Vec::new(),
    }
}

/// Builds a circular copper ring mesh lying horizontally in the XZ plane at `y`.
pub(crate) fn build_copper_ring_mesh(radius: f64, tube_r: f64, y: f64) -> Mesh {
    let mut m = Mesh::default();
    let segs = 40usize;
    for i in 0..segs {
        let a0 = (i as f64) * core::f64::consts::TAU / segs as f64;
        let a1 = ((i + 1) % segs) as f64 * core::f64::consts::TAU / segs as f64;
        let p0 = Vec3::new(radius * cos(a0), y, radius * sin(a0));
        let p1 = Vec3::new(radius * cos(a1), y, radius * sin(a1));
        push_tapered_tube(&mut m, p0, p1, tube_r, tube_r, 6);
    }
    m
}

/// Builds a vertical quad mesh (with UVs) for displaying the Laplace `φ` field slice.
pub(crate) fn build_field_curtain_mesh(width: f64, height: f64, z_pos: f64) -> Mesh {
    let hw = (width * 0.5) as f32;
    let h = height as f32;
    let z = z_pos as f32;
    Mesh {
        vertices: vec![
            -hw, 0.0, z, 0.0, 0.0, 1.0, hw, 0.0, z, 0.0, 0.0, 1.0, hw, h, z, 0.0, 0.0, 1.0, -hw, h,
            z, 0.0, 0.0, 1.0,
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
        surface: vec![
            0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0,
            1.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0,
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `empty_hidden_mesh` produces a single degenerate triangle positioned below ground.
    #[test]
    fn empty_hidden_mesh_builds_below_ground_triangle() {
        let m = empty_hidden_mesh();
        assert_eq!(m.indices, vec![0, 1, 2]);
        assert_eq!(m.vertices.len(), 18);
        assert!(m.vertices[1] <= -500.0);
    }
}
