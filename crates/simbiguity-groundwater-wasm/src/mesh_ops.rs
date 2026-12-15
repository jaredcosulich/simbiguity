//! Low-level `TriMesh` builder primitives shared across groundwater 3D scenes.

use simbiguity_geometry::TriMesh;
use simbiguity_math::float::{cos, sin, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::Mesh;

/// Helper to push a vertex into a [`TriMesh`] via its public fields.
#[inline]
pub(crate) fn push_v(m: &mut TriMesh, p: Vec3, n: Vec3, uv: [f64; 2], t: Vec3, w: f64) {
    m.positions.push(p);
    m.normals.push(n);
    m.uvs.push(uv);
    m.tangents.push([t.x, t.y, t.z, w]);
}

#[inline]
pub(crate) fn push_tri(m: &mut TriMesh, a: u32, b: u32, c: u32) {
    m.indices.extend_from_slice(&[a, b, c]);
}

#[inline]
pub(crate) fn push_quad(m: &mut TriMesh, a: u32, b: u32, c: u32, d: u32) {
    m.indices.extend_from_slice(&[a, b, c, a, c, d]);
}

pub(crate) fn empty_sentinel_mesh() -> Mesh {
    let mut m = TriMesh::default();
    append_box(
        &mut m,
        Vec3::new(-0.01, -0.02, -0.01),
        Vec3::new(0.01, -0.01, 0.01),
    );
    Mesh::from_trimesh(&m)
}

pub(crate) fn push_wall_strip<F>(
    m: &mut TriMesh,
    count: usize,
    top_pos: F,
    normal: Vec3,
    flip_winding: bool,
) where
    F: Fn(usize) -> (f64, f64, f64),
{
    let base = m.vertex_count() as u32;
    let tang = if normal.x.abs() > 0.5 {
        Vec3::Z
    } else {
        Vec3::X
    };
    for i in 0..count {
        let u = i as f64 / (count - 1).max(1) as f64;
        let (x, y_top, z) = top_pos(i);
        push_v(m, Vec3::new(x, 0.0, z), normal, [u, 1.0], tang, 1.0);
        push_v(m, Vec3::new(x, y_top, z), normal, [u, 0.0], tang, 1.0);
    }
    for i in 0..count.saturating_sub(1) {
        let a = base + (i * 2) as u32;
        if flip_winding {
            push_quad(m, a, a + 1, a + 3, a + 2);
        } else {
            push_quad(m, a, a + 2, a + 3, a + 1);
        }
    }
}

pub(crate) fn append_trimesh(dst: &mut TriMesh, src: &TriMesh, offset: Vec3) {
    let base = dst.vertex_count() as u32;
    for i in 0..src.vertex_count() {
        let p = src.positions[i] + offset;
        let n = src.normals[i];
        let uv = if i < src.uvs.len() {
            src.uvs[i]
        } else {
            [0.0, 0.0]
        };
        let tg = if i < src.tangents.len() {
            Vec3::new(src.tangents[i][0], src.tangents[i][1], src.tangents[i][2])
        } else {
            Vec3::X
        };
        let sign = if i < src.tangents.len() {
            src.tangents[i][3]
        } else {
            1.0
        };
        push_v(dst, p, n, uv, tg, sign);
    }
    for tri in src.indices.chunks_exact(3) {
        push_tri(dst, base + tri[0], base + tri[1], base + tri[2]);
    }
}

pub(crate) fn append_box(m: &mut TriMesh, lo: Vec3, hi: Vec3) {
    let faces: [([Vec3; 4], Vec3); 6] = [
        (
            [
                Vec3::new(lo.x, hi.y, lo.z),
                Vec3::new(lo.x, hi.y, hi.z),
                Vec3::new(hi.x, hi.y, hi.z),
                Vec3::new(hi.x, hi.y, lo.z),
            ],
            Vec3::Y,
        ),
        (
            [
                Vec3::new(lo.x, lo.y, lo.z),
                Vec3::new(hi.x, lo.y, lo.z),
                Vec3::new(hi.x, lo.y, hi.z),
                Vec3::new(lo.x, lo.y, hi.z),
            ],
            Vec3::new(0.0, -1.0, 0.0),
        ),
        (
            [
                Vec3::new(lo.x, lo.y, hi.z),
                Vec3::new(hi.x, lo.y, hi.z),
                Vec3::new(hi.x, hi.y, hi.z),
                Vec3::new(lo.x, hi.y, hi.z),
            ],
            Vec3::Z,
        ),
        (
            [
                Vec3::new(hi.x, lo.y, lo.z),
                Vec3::new(lo.x, lo.y, lo.z),
                Vec3::new(lo.x, hi.y, lo.z),
                Vec3::new(hi.x, hi.y, lo.z),
            ],
            Vec3::new(0.0, 0.0, -1.0),
        ),
        (
            [
                Vec3::new(hi.x, lo.y, hi.z),
                Vec3::new(hi.x, lo.y, lo.z),
                Vec3::new(hi.x, hi.y, lo.z),
                Vec3::new(hi.x, hi.y, hi.z),
            ],
            Vec3::X,
        ),
        (
            [
                Vec3::new(lo.x, lo.y, lo.z),
                Vec3::new(lo.x, lo.y, hi.z),
                Vec3::new(lo.x, hi.y, hi.z),
                Vec3::new(lo.x, hi.y, lo.z),
            ],
            Vec3::new(-1.0, 0.0, 0.0),
        ),
    ];
    for (pts, n) in faces {
        let b = m.vertex_count() as u32;
        let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        for (p, uv) in pts.iter().zip(uvs.iter()) {
            push_v(m, *p, n, *uv, Vec3::X, 1.0);
        }
        push_quad(m, b, b + 1, b + 2, b + 3);
    }
}

pub(crate) fn append_cylinder_segment(
    m: &mut TriMesh,
    a: Vec3,
    b: Vec3,
    radius: f64,
    sides: usize,
) {
    let dir = b - a;
    let len = sqrt(dir.x * dir.x + dir.y * dir.y + dir.z * dir.z);
    if len < 1e-6 {
        return;
    }
    let axis = dir * (1.0 / len);
    let up = if axis.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    let u = up.cross(axis).normalize().unwrap_or(Vec3::X);
    let v = axis.cross(u).normalize().unwrap_or(Vec3::Z);

    let base = m.vertex_count() as u32;
    for i in 0..=sides {
        let frac = i as f64 / sides as f64;
        let ang = core::f64::consts::TAU * frac;
        let n = u * cos(ang) + v * sin(ang);
        let p0 = a + n * radius;
        let p1 = b + n * radius;
        push_v(m, p0, n, [frac, 0.0], axis, 1.0);
        push_v(m, p1, n, [frac, 1.0], axis, 1.0);
    }
    for i in 0..sides {
        let i0 = base + (i * 2) as u32;
        push_quad(m, i0, i0 + 2, i0 + 3, i0 + 1);
    }
}
