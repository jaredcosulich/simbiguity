//! 3D procedural meshes for the garden demo built on `simbiguity-geometry`'s
//! [`TriMesh::tube`], [`TriMesh::cylinder`] and [`TriMesh::plane`].

use simbiguity_geometry::TriMesh;
use simbiguity_math::Vec3;
use simbiguity_plants::BranchSegment;
use simbiguity_render::Mesh;

/// Builds a combined woody skeleton [`Mesh`] for `branches` by tapering
/// `TriMesh::tube` rings from [`BranchSegment::radius_start`] to
/// [`BranchSegment::radius`] along every segment, plus a flared root collar
/// from `TriMesh::cylinder`.
pub fn build_tree_wood_mesh(branches: &[BranchSegment]) -> Mesh {
    let mut out = Mesh::default();
    if branches.is_empty() {
        return out;
    }

    // Flared root collar at ground level using TriMesh::cylinder.
    let base_r = branches[0].radius_start.max(0.02);
    let collar_h = (base_r * 1.15).clamp(0.08, 0.45);
    let mut collar = TriMesh::cylinder(base_r * 1.18, collar_h, 10);
    for v in &mut collar.positions {
        v.y += collar_h * 0.42;
    }
    out.append(&Mesh::from_trimesh(&collar));

    for b in branches {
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
            // Taper ring 0 around `b.start` by `radius_start` and ring 1 around
            // `b.end` by `radius`, extending slightly past the joints to hide seams.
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
            out.append(&Mesh::from_trimesh(&tube));
        }
    }
    out
}

/// Sculpted 3-leaf botanical twig sprig mesh centred at its petiole base,
/// with one central leaf along `+Z` and two angled side leaves so every
/// instanced sprig catches front-lit and back-lit (`diffuse_transmission`)
/// sunlight from all viewing angles.
pub fn build_leaf_blade_mesh() -> Mesh {
    let mut m = TriMesh::default();
    let add_blade = |m: &mut TriMesh, offset: Vec3, yaw: f64, pitch: f64, scale: f64| {
        let (sy, cy) = simbiguity_math::float::sin_cos(yaw);
        let (sp, cp) = simbiguity_math::float::sin_cos(pitch);
        let xform = |v: Vec3| -> Vec3 {
            // Pitch around X, then yaw around Y, then scale & translate.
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
        // Compact 4-vertex kite/ovate blade (2 triangles per blade, 6 per sprig)
        // keeps instanced rendering fast in software WebGL while preserving
        // realistic silhouette and light-catching normals.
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

    // Central leaf + two angled flanking leaves forming a natural twig cluster.
    add_blade(&mut m, Vec3::ZERO, 0.0, -0.10, 1.0);
    add_blade(&mut m, Vec3::new(-0.08, 0.04, 0.18), -0.82, 0.22, 0.84);
    add_blade(&mut m, Vec3::new(0.08, -0.02, 0.22), 0.78, -0.24, 0.84);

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
