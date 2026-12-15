//! Procedural 3D meshes for the soap-film studio scenes:
//! - double-sided iridescent [`SoapMesh`] rendering (catenoid & tetrahedral films),
//! - polished metal wire rings, tetrahedral frame, and Plateau border tubes,
//! - backlit Hele-Shaw foam plate, and bursting bubble micro-droplets.

use core::f64::consts::PI;
use std::vec;
use std::vec::Vec;

use simbiguity_films::SoapMesh;
use simbiguity_math::{float, Vec3};
use simbiguity_render::Mesh;

/// Appends one mesh's vertices, surface UVs/tangents, and offset indices into
/// a combined target mesh.
pub fn append_mesh(dst: &mut Mesh, src: &Mesh) {
    let base_v = dst.vertex_count() as u32;
    dst.vertices.extend_from_slice(&src.vertices);
    dst.surface.extend_from_slice(&src.surface);
    for &idx in &src.indices {
        dst.indices.push(base_v + idx);
    }
}

/// Converts a [`SoapMesh`] into a double-sided smooth-shaded [`Mesh`] with
/// radial/axial UVs so thin-film interference shows cleanly from both faces.
///
/// When `z_is_up` is `true`, the physics `+Z` axis maps to scene `+Y` (used
/// for the vertical coaxial catenoid).
pub fn build_soap_mesh_render(
    soap: &SoapMesh,
    center_y: f64,
    z_is_up: bool,
    uv_scale_r: f64,
) -> Mesh {
    let verts = soap.vertices();
    let tris = soap.triangles();
    let n = verts.len();

    let to_scene = |p: Vec3| -> Vec3 {
        if z_is_up {
            Vec3::new(p.x, p.z + center_y, p.y)
        } else {
            Vec3::new(p.x, p.y + center_y, p.z)
        }
    };

    // Accumulate smooth vertex normals from triangle areas.
    let mut normals = vec![Vec3::ZERO; n];
    for &[i0, i1, i2] in tris {
        let p0 = to_scene(verts[i0]);
        let p1 = to_scene(verts[i1]);
        let p2 = to_scene(verts[i2]);
        let cr = (p1 - p0).cross(p2 - p0);
        normals[i0] += cr;
        normals[i1] += cr;
        normals[i2] += cr;
    }
    for nm in &mut normals {
        let len = nm.length();
        *nm = if len > 1e-12 {
            *nm * (1.0 / len)
        } else {
            Vec3::Y
        };
    }

    let mut vertices = Vec::with_capacity(n * 12);
    let mut surface = Vec::with_capacity(n * 12);
    let mut indices = Vec::with_capacity(tris.len() * 6);
    let inv_scale = 1.0 / uv_scale_r.max(0.05);

    // Front side (indices 0..n) + Back side (indices n..2n) with flipped normals.
    for side in 0..2 {
        let sign = if side == 0 { 1.0 } else { -1.0 };
        for i in 0..n {
            let p = to_scene(verts[i]);
            let nm = normals[i] * sign;
            vertices.push(p.x as f32);
            vertices.push(p.y as f32);
            vertices.push(p.z as f32);
            vertices.push(nm.x as f32);
            vertices.push(nm.y as f32);
            vertices.push(nm.z as f32);

            let angle = float::atan2(p.z, p.x);
            let u = (angle / (2.0 * PI) + 0.5) as f32;
            let v = float::clamp_f64((p.y - center_y) * inv_scale + 0.5, 0.0, 1.0) as f32;
            surface.push(u);
            surface.push(v);
            surface.push(1.0);
            surface.push(0.0);
            surface.push(0.0);
            surface.push(1.0);
        }
    }

    for &[i0, i1, i2] in tris {
        indices.push(i0 as u32);
        indices.push(i1 as u32);
        indices.push(i2 as u32);
    }
    let off = n as u32;
    for &[i0, i1, i2] in tris {
        indices.push(off + i0 as u32);
        indices.push(off + i2 as u32);
        indices.push(off + i1 as u32);
    }

    Mesh {
        vertices,
        indices,
        surface,
    }
}

/// Builds a closed circular metal wire ring in the XZ plane at height `y`.
pub fn build_wire_ring_mesh(radius: f64, y: f64, wire_radius: f64) -> Mesh {
    let segs = 64usize;
    let mut path = Vec::with_capacity(segs + 1);
    for i in 0..=segs {
        let a = 2.0 * PI * (i as f64 / segs as f64);
        let (sa, ca) = float::sin_cos(a);
        path.push(Vec3::new(radius * ca, y, radius * sa));
    }
    Mesh::tube(&path, wire_radius, 12)
}

/// Builds both horizontal wire rings and vertical support posts for the
/// catenoid apparatus at separation `sep`.
pub fn build_catenoid_apparatus_mesh(ring_radius: f64, sep: f64, center_y: f64) -> Mesh {
    let half_h = 0.5 * sep;
    let y_bot = center_y - half_h;
    let y_top = center_y + half_h;
    let mut out = build_wire_ring_mesh(ring_radius, y_bot, 0.011);
    append_mesh(&mut out, &build_wire_ring_mesh(ring_radius, y_top, 0.011));

    // Slender side support arms connecting the two rings to a rear stand rod.
    let rod_x = -ring_radius - 0.14;
    let post = Mesh::tube(
        &[
            Vec3::new(rod_x, 0.0, 0.0),
            Vec3::new(rod_x, (y_top + 0.12).max(0.85), 0.0),
        ],
        0.014,
        12,
    );
    append_mesh(&mut out, &post);
    let arm_bot = Mesh::tube(
        &[
            Vec3::new(rod_x, y_bot, 0.0),
            Vec3::new(-ring_radius, y_bot, 0.0),
        ],
        0.0085,
        10,
    );
    let arm_top = Mesh::tube(
        &[
            Vec3::new(rod_x, y_top, 0.0),
            Vec3::new(-ring_radius, y_top, 0.0),
        ],
        0.0085,
        10,
    );
    append_mesh(&mut out, &arm_bot);
    append_mesh(&mut out, &arm_top);
    out
}

/// Builds the 6-edge regular tetrahedral wire frame plus support stem.
pub fn build_tetra_wire_mesh(corners: [Vec3; 4], center_y: f64, wire_radius: f64) -> Mesh {
    let shift = |p: Vec3| Vec3::new(p.x, p.y + center_y, p.z);
    let pairs = [(0usize, 1usize), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];
    let mut out = Mesh {
        vertices: Vec::new(),
        indices: Vec::new(),
        surface: Vec::new(),
    };
    for (a, b) in pairs {
        let tube = Mesh::tube(&[shift(corners[a]), shift(corners[b])], wire_radius, 12);
        append_mesh(&mut out, &tube);
    }
    // Find lowest corner to plant a subtle vertical stand rod into the studio floor.
    let mut lowest = shift(corners[0]);
    for &c in &corners[1..] {
        let sc = shift(c);
        if sc.y < lowest.y {
            lowest = sc;
        }
    }
    let stem = Mesh::tube(
        &[Vec3::new(lowest.x, 0.0, lowest.z), lowest],
        wire_radius * 1.15,
        10,
    );
    append_mesh(&mut out, &stem);
    out
}

/// Builds slender liquid tubes tracing the four internal Plateau borders
/// meeting at the tetrahedral central junction.
pub fn build_plateau_borders_mesh(
    lines: &[Vec<Vec3>; 4],
    center_y: f64,
    border_radius: f64,
) -> Mesh {
    let mut out = Mesh {
        vertices: Vec::new(),
        indices: Vec::new(),
        surface: Vec::new(),
    };
    for line in lines {
        if line.len() < 2 {
            continue;
        }
        let shifted: Vec<Vec3> = line
            .iter()
            .map(|&p| Vec3::new(p.x, p.y + center_y, p.z))
            .collect();
        let tube = Mesh::tube(&shifted, border_radius, 10);
        append_mesh(&mut out, &tube);
    }
    out
}

/// Horizontal glass plate carrying the 2D Hele-Shaw foam texture (`[-0.5, 0.5]²`).
pub fn build_hele_shaw_plate_mesh(half_size: f64, y: f64) -> Mesh {
    let h = half_size as f32;
    let yf = y as f32;
    Mesh {
        vertices: vec![
            -h, yf, h, 0.0, 1.0, 0.0, h, yf, h, 0.0, 1.0, 0.0, h, yf, -h, 0.0, 1.0, 0.0, -h, yf,
            -h, 0.0, 1.0, 0.0,
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
        surface: vec![
            0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0,
            1.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0,
        ],
    }
}

/// Generates an expanding spray ring of glistening micro-droplets after the
/// soap bubble bursts.
pub fn build_droplet_offsets(center_y: f64, radius: f64, age_s: f64) -> Vec<Vec3> {
    let mut out = Vec::with_capacity(96);
    let t = float::clamp_f64(age_s, 0.0, 3.0);
    let spread = 1.0 + 0.95 * t;
    let drop_y = -0.35 * t * t;
    for i in 0..96usize {
        let phi = PI * ((i as f64 + 0.5) / 96.0);
        let theta = i as f64 * 2.399_963_229_728_653; // golden angle
        let (sp, cp) = float::sin_cos(phi);
        let (st, ct) = float::sin_cos(theta);
        let jitter = 0.92 + 0.16 * float::sin(i as f64 * 7.13);
        let r = radius * spread * jitter;
        let x = r * sp * ct;
        let y = (center_y + r * cp + drop_y).max(0.015);
        let z = r * sp * st;
        out.push(Vec3::new(x, y, z));
    }
    out
}
