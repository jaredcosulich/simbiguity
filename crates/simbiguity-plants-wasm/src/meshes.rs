//! 3D procedural meshes and fast in-place sway deformation rigs for the garden
//! demo, built on `simbiguity-geometry`'s [`TriMesh`].

use std::vec::Vec;

use simbiguity_geometry::TriMesh;
use simbiguity_math::{float, Vec3};
use simbiguity_plants::{BranchSegment, BranchTransform};
use simbiguity_render::Mesh;

/// Vertex-to-branch binding table enabling zero-allocation in-place wood mesh
/// deformation each frame as [`simbiguity_plants::BranchModes`] sways in the wind.
#[derive(Debug, Clone)]
pub struct WoodRig {
    /// Rest-pose interleaved `[px, py, pz, nx, ny, nz]` vertex buffer.
    rest_vertices: Vec<f32>,
    /// Branch index owning each vertex (`u32::MAX` for the fixed root collar).
    vertex_branch: Vec<u32>,
    /// Rest-pose segment start points indexed by branch id.
    rest_starts: Vec<Vec3>,
}

impl WoodRig {
    /// Writes wind-deformed vertex positions and normals into `out_vertices`,
    /// preserving exact triangle topology for `Command::UpdateMesh`.
    pub fn deform_into(&self, transforms: &[BranchTransform], out_vertices: &mut [f32]) {
        if out_vertices.len() != self.rest_vertices.len() {
            return;
        }
        for (vi, &bid) in self.vertex_branch.iter().enumerate() {
            let off = vi * 6;
            if bid == u32::MAX {
                out_vertices[off..off + 6].copy_from_slice(&self.rest_vertices[off..off + 6]);
                continue;
            }
            let idx = bid as usize;
            let (Some(xf), Some(&rest_start)) = (transforms.get(idx), self.rest_starts.get(idx))
            else {
                out_vertices[off..off + 6].copy_from_slice(&self.rest_vertices[off..off + 6]);
                continue;
            };
            let p = Vec3::new(
                f64::from(self.rest_vertices[off]),
                f64::from(self.rest_vertices[off + 1]),
                f64::from(self.rest_vertices[off + 2]),
            );
            let n = Vec3::new(
                f64::from(self.rest_vertices[off + 3]),
                f64::from(self.rest_vertices[off + 4]),
                f64::from(self.rest_vertices[off + 5]),
            );
            let dp = xf.start + xf.rotation.rotate(p - rest_start);
            let dn = xf.rotation.rotate(n).normalize().unwrap_or(n);
            out_vertices[off] = dp.x as f32;
            out_vertices[off + 1] = dp.y as f32;
            out_vertices[off + 2] = dp.z as f32;
            out_vertices[off + 3] = dn.x as f32;
            out_vertices[off + 4] = dn.y as f32;
            out_vertices[off + 5] = dn.z as f32;
        }
    }
}

/// Builds a combined woody skeleton [`Mesh`] and its [`WoodRig`] for `branches`
/// by tapering `TriMesh::tube` rings from [`BranchSegment::radius_start`] to
/// [`BranchSegment::radius`] along every segment, plus a flared root collar.
pub fn build_tree_wood_rig(branches: &[BranchSegment]) -> (Mesh, WoodRig) {
    let mut out = Mesh::default();
    let mut vertex_branch = Vec::new();
    let rest_starts: Vec<Vec3> = branches.iter().map(|b| b.start).collect();
    if branches.is_empty() {
        return (
            out,
            WoodRig {
                rest_vertices: Vec::new(),
                vertex_branch,
                rest_starts,
            },
        );
    }

    // Flared root collar anchored at ground level.
    let base_r = branches[0].radius_start.max(0.02);
    let collar_h = (base_r * 1.15).clamp(0.08, 0.45);
    let mut collar = TriMesh::cylinder(base_r * 1.18, collar_h, 10);
    for v in &mut collar.positions {
        v.y += collar_h * 0.42;
    }
    let collar_mesh = Mesh::from_trimesh(&collar);
    let collar_verts = collar_mesh.vertices.len() / 6;
    out.append(&collar_mesh);
    vertex_branch.resize(vertex_branch.len() + collar_verts, u32::MAX);

    for (bi, b) in branches.iter().enumerate() {
        let len = b.start.distance(b.end);
        if len <= 1e-4 {
            continue;
        }
        let segs = if b.radius_start > 0.08 {
            8
        } else if b.radius_start > 0.03 {
            6
        } else {
            5
        };
        let mut tube = TriMesh::tube(&[b.start, b.end], 1.0, segs);
        let ring_len = (segs + 1) as usize;
        if tube.positions.len() >= ring_len * 2 {
            let axis = (b.end - b.start) * (1.0 / len);
            let overlap = (b.radius_start * 0.25).min(len * 0.15);
            for p in tube.positions.iter_mut().take(ring_len) {
                let radial = *p - b.start;
                *p = b.start - axis * overlap + radial * b.radius_start;
            }
            for p in tube.positions.iter_mut().skip(ring_len).take(ring_len) {
                let radial = *p - b.end;
                *p = b.end + axis * (overlap * 0.6) + radial * b.radius;
            }
            let part = Mesh::from_trimesh(&tube);
            let nv = part.vertices.len() / 6;
            out.append(&part);
            vertex_branch.resize(vertex_branch.len() + nv, bi as u32);
        }
    }

    let rig = WoodRig {
        rest_vertices: out.vertices.clone(),
        vertex_branch,
        rest_starts,
    };
    (out, rig)
}

/// Builds a combined woody skeleton [`Mesh`] for `branches`.
pub fn build_tree_wood_mesh(branches: &[BranchSegment]) -> Mesh {
    build_tree_wood_rig(branches).0
}

/// Sculpted 3-leaf botanical twig sprig mesh centred at its petiole base,
/// with one central leaf along `+Z` and two angled side leaves so every
/// instanced sprig catches front-lit and back-lit (`diffuse_transmission`)
/// sunlight from all viewing angles.
pub fn build_leaf_blade_mesh() -> Mesh {
    let mut m = TriMesh::default();
    let add_blade = |m: &mut TriMesh, offset: Vec3, yaw: f64, pitch: f64, scale: f64| {
        let (sy, cy) = float::sin_cos(yaw);
        let (sp, cp) = float::sin_cos(pitch);
        let xform = |v: Vec3| -> Vec3 {
            let p1 = Vec3::new(v.x, v.y * cp - v.z * sp, v.y * sp + v.z * cp);
            let p2 = Vec3::new(p1.x * cy + p1.z * sy, p1.y, -p1.x * sy + p1.z * cy);
            p2 * scale + offset
        };
        let xnorm = |n: Vec3| -> Vec3 {
            let n1 = Vec3::new(n.x, n.y * cp - n.z * sp, n.y * sp + n.z * cp);
            let n2 = Vec3::new(n1.x * cy + n1.z * sy, n1.y, -n1.x * sy + n1.z * cy);
            n2.normalize().unwrap_or(Vec3::Y)
        };
        let mut push = |p: Vec3, n: Vec3, uv: [f64; 2]| -> u32 {
            let id = m.positions.len() as u32;
            m.positions.push(xform(p));
            m.normals.push(xnorm(n));
            m.uvs.push(uv);
            m.tangents.push([1.0, 0.0, 0.0, 1.0]);
            id
        };
        let base = push(Vec3::new(0.0, 0.0, 0.0), Vec3::Y, [0.5, 0.0]);
        let left = push(
            Vec3::new(-0.38, 0.07, 0.44),
            Vec3::new(-0.24, 0.95, 0.05),
            [0.05, 0.44],
        );
        let right = push(
            Vec3::new(0.38, 0.07, 0.44),
            Vec3::new(0.24, 0.95, 0.05),
            [0.95, 0.44],
        );
        let tip = push(
            Vec3::new(0.0, -0.02, 1.0),
            Vec3::new(0.0, 0.96, -0.26),
            [0.5, 1.0],
        );
        for [a, b, c] in [[base, right, left], [left, right, tip]] {
            m.indices.push(a);
            m.indices.push(b);
            m.indices.push(c);
        }
    };

    add_blade(&mut m, Vec3::ZERO, 0.0, -0.10, 1.0);
    add_blade(&mut m, Vec3::new(-0.08, 0.04, 0.18), -0.82, 0.22, 0.84);
    add_blade(&mut m, Vec3::new(0.08, -0.02, 0.22), 0.78, -0.24, 0.84);

    Mesh::from_trimesh(&m)
}

/// Multi-blade tapered grass tuft mesh spanning `y ∈ [0, 1]` from root to tip
/// for `Program::Grass` (`site/js/shaders/grass.vert`).
///
/// Three fanned blades with 3 vertical tiers bend smoothly along a quadratic
/// cantilever curve driven by the per-tile bend texture uploaded from Rust.
pub fn build_grass_tuft_mesh() -> Mesh {
    let mut m = TriMesh::default();
    let blade_specs: [(f64, f64, f64, f64, f64); 3] = [
        // (offset_x, offset_z, yaw_rad, lean_z, height_frac)
        (0.00, 0.00, 0.00, 0.14, 1.00),
        (-0.24, 0.16, 2.094, 0.20, 0.90),
        (0.24, 0.14, -2.094, 0.18, 0.94),
    ];

    for (ox, oz, yaw, lean, h_scale) in blade_specs {
        let (sy, cy) = float::sin_cos(yaw);
        let xform = |x: f64, y: f64, z: f64| -> Vec3 {
            let rx = x * cy + z * sy;
            let rz = -x * sy + z * cy;
            Vec3::new(rx + ox, y, rz + oz)
        };
        let xnorm = |nx: f64, ny: f64, nz: f64| -> Vec3 {
            Vec3::new(nx * cy + nz * sy, ny, -nx * sy + nz * cy)
                .normalize()
                .unwrap_or(Vec3::Y)
        };
        let mut push = |p: Vec3, n: Vec3, uv: [f64; 2]| -> u32 {
            let id = m.positions.len() as u32;
            m.positions.push(p);
            m.normals.push(n);
            m.uvs.push(uv);
            m.tangents.push([1.0, 0.0, 0.0, 1.0]);
            id
        };

        // Two-segment tapered blade (3 triangles per blade, 9 per tuft) keeps
        // instanced meadow rendering responsive even in software WebGL while
        // preserving smooth quadratic wind curvature from root to tip.
        let w0 = 0.15;
        let w1 = 0.095;
        let y1 = 0.52 * h_scale;
        let y2 = 1.00 * h_scale;
        let z1 = lean * 0.35;
        let z2 = lean;

        let n0 = xnorm(0.0, 0.30, 0.95);
        let n1 = xnorm(0.0, 0.50, 0.87);
        let n2 = xnorm(0.0, 0.72, 0.69);

        let b0l = push(xform(-w0, 0.0, 0.0), n0, [0.0, 0.0]);
        let b0r = push(xform(w0, 0.0, 0.0), n0, [1.0, 0.0]);
        let b1l = push(xform(-w1, y1, z1), n1, [0.0, 0.52]);
        let b1r = push(xform(w1, y1, z1), n1, [1.0, 0.52]);
        let tip = push(xform(0.0, y2, z2), n2, [0.5, 1.0]);

        for [a, b, c] in [[b0l, b0r, b1r], [b0l, b1r, b1l], [b1l, b1r, tip]] {
            m.indices.push(a);
            m.indices.push(b);
            m.indices.push(c);
        }
    }

    Mesh::from_trimesh(&m)
}

/// Meadow ground disc / plane centred at the origin (`y = 0`).
pub fn build_ground_mesh(size: f64) -> Mesh {
    Mesh::from_trimesh(&TriMesh::plane(size, size))
}

/// Small sun marker disc / sphere mesh for visualising the solar direction.
pub fn build_sun_marker_mesh() -> Mesh {
    Mesh::from_trimesh(&TriMesh::icosphere(0.65, 1))
}

/// Sculpted single autumn leaf blade centred at the origin in the XZ plane
/// (chord along `X`, span along `Z`, face normal `+Y`), double-sided so both
/// faces read cleanly during end-over-end tumbling and side-to-side flutter.
pub fn build_single_leaf_mesh() -> Mesh {
    let mut m = TriMesh::default();
    let pts: [(Vec3, Vec3); 6] = [
        (Vec3::new(-0.55, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0)),
        (Vec3::new(-0.15, 0.05, 0.44), Vec3::new(0.0, 0.96, 0.25)),
        (Vec3::new(0.18, 0.04, 0.36), Vec3::new(0.0, 0.96, 0.22)),
        (Vec3::new(0.55, -0.02, 0.0), Vec3::new(0.0, 1.0, 0.0)),
        (Vec3::new(0.18, 0.04, -0.36), Vec3::new(0.0, 0.96, -0.22)),
        (Vec3::new(-0.15, 0.05, -0.44), Vec3::new(0.0, 0.96, -0.25)),
    ];
    let tris: [[u32; 3]; 4] = [[0, 1, 5], [1, 2, 5], [2, 4, 5], [2, 3, 4]];

    // Top face (+Y normal)
    for (p, n) in pts {
        m.positions.push(p);
        m.normals.push(n.normalize().unwrap_or(Vec3::Y));
        m.uvs.push([0.5 + p.x, 0.5 + p.z]);
        m.tangents.push([1.0, 0.0, 0.0, 1.0]);
    }
    for [a, b, c] in tris {
        m.indices.push(a);
        m.indices.push(c);
        m.indices.push(b);
    }

    // Bottom face (-Y normal) so tumbling leaves remain bright from below.
    let base = m.positions.len() as u32;
    for (p, n) in pts {
        m.positions.push(Vec3::new(p.x, p.y - 0.006, p.z));
        m.normals.push((-n).normalize().unwrap_or(-Vec3::Y));
        m.uvs.push([0.5 + p.x, 0.5 + p.z]);
        m.tangents.push([1.0, 0.0, 0.0, 1.0]);
    }
    for [a, b, c] in tris {
        m.indices.push(base + a);
        m.indices.push(base + b);
        m.indices.push(base + c);
    }

    Mesh::from_trimesh(&m)
}

/// Sculpted single-winged maple samara mesh: plump seed nutlet near the origin
/// (centre of gravity) with an asymmetrical veined papery wing extending along
/// `+X` so autorotating seeds read clearly as miniature spinning helicopters.
pub fn build_samara_mesh() -> Mesh {
    let mut m = TriMesh::default();

    // Seed nutlet (low-poly ellipsoid near CG at x ≈ -0.10).
    let mut nut = TriMesh::icosphere(0.16, 0);
    for p in &mut nut.positions {
        p.x = p.x * 1.25 - 0.08;
        p.y *= 0.72;
        p.z *= 0.85;
    }
    for i in 0..nut.positions.len() {
        m.positions.push(nut.positions[i]);
        m.normals.push(nut.normals[i]);
        m.uvs.push(nut.uvs[i]);
        m.tangents.push(nut.tangents[i]);
    }
    for &idx in &nut.indices {
        m.indices.push(idx);
    }

    // Asymmetrical papery helicopter blade extending along +X (0..1.15).
    let wing_pts: [Vec3; 6] = [
        Vec3::new(0.02, 0.01, -0.07),
        Vec3::new(0.02, 0.01, 0.09),
        Vec3::new(0.55, 0.03, 0.24),
        Vec3::new(1.08, 0.01, 0.14),
        Vec3::new(1.16, 0.0, -0.04),
        Vec3::new(0.58, 0.02, -0.11),
    ];
    let wing_tris: [[u32; 3]; 4] = [[0, 1, 5], [1, 2, 5], [2, 4, 5], [2, 3, 4]];

    // Upper surface
    let top_base = m.positions.len() as u32;
    for p in wing_pts {
        m.positions.push(p);
        m.normals.push(Vec3::Y);
        m.uvs.push([p.x, 0.5 + p.z]);
        m.tangents.push([1.0, 0.0, 0.0, 1.0]);
    }
    for [a, b, c] in wing_tris {
        m.indices.push(top_base + a);
        m.indices.push(top_base + c);
        m.indices.push(top_base + b);
    }
    // Lower surface
    let bot_base = m.positions.len() as u32;
    for p in wing_pts {
        m.positions.push(Vec3::new(p.x, p.y - 0.006, p.z));
        m.normals.push(-Vec3::Y);
        m.uvs.push([p.x, 0.5 + p.z]);
        m.tangents.push([1.0, 0.0, 0.0, 1.0]);
    }
    for [a, b, c] in wing_tris {
        m.indices.push(bot_base + a);
        m.indices.push(bot_base + b);
        m.indices.push(bot_base + c);
    }

    Mesh::from_trimesh(&m)
}
