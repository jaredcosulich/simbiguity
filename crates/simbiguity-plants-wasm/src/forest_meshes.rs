//! Procedural 3D meshes for the individual-based forest stand scene:
//! species crown families (pine cone, broadleaf clustered ovoid/ellipsoid/dome),
//! bare winter branch skeletons, tapered trunks, fallen logs, and floor quads.

use simbiguity_geometry::TriMesh;
use simbiguity_math::{float, Vec3};
use simbiguity_render::Mesh;

/// All unit crown, trunk, bare-branch, and fallen-log meshes built for a forest stand.
pub(crate) struct CrownMeshes {
    pub(crate) cone: (Mesh, Mesh),
    pub(crate) ovoid: (Mesh, Mesh),
    pub(crate) ellipsoid: (Mesh, Mesh),
    pub(crate) dome: (Mesh, Mesh),
    pub(crate) bare: (Mesh, Mesh),
    pub(crate) trunk: (Mesh, Mesh),
    pub(crate) fallen_log: Mesh,
}

/// Builds the unit crown meshes (each spanning `y ∈ [0.0, 1.0]`), bare winter
/// branch skeletons, tapered trunks, and fallen log cylinders in two LODs.
pub(crate) fn build_crown_meshes() -> CrownMeshes {
    CrownMeshes {
        cone: (build_pine_cone_mesh(9, 4), build_pine_cone_mesh(6, 2)),
        ovoid: (
            build_clustered_crown_mesh(0.30, 0.46, true),
            build_clustered_crown_mesh(0.30, 0.46, false),
        ),
        ellipsoid: (
            build_clustered_crown_mesh(0.42, 0.54, true),
            build_clustered_crown_mesh(0.42, 0.54, false),
        ),
        dome: (
            build_clustered_crown_mesh(0.40, 0.58, true),
            build_clustered_crown_mesh(0.40, 0.58, false),
        ),
        bare: (build_bare_branch_mesh(true), build_bare_branch_mesh(false)),
        trunk: (build_trunk_mesh(7), build_trunk_mesh(5)),
        fallen_log: build_fallen_log_mesh(6),
    }
}

/// Builds a forest floor quad covering `[0, extent_x] × [0, extent_z]` at `y = 0`
/// with exact `[0, 1]²` UVs matching `Forest::floor_light_grid`.
pub(crate) fn build_forest_floor_mesh(extent_x: f64, extent_z: f64) -> Mesh {
    let mut m = TriMesh::default();
    let corners = [
        (Vec3::new(0.0, 0.0, 0.0), [0.0, 0.0]),
        (Vec3::new(extent_x, 0.0, 0.0), [1.0, 0.0]),
        (Vec3::new(extent_x, 0.0, extent_z), [1.0, 1.0]),
        (Vec3::new(0.0, 0.0, extent_z), [0.0, 1.0]),
    ];
    for (p, uv) in corners {
        m.positions.push(p);
        m.normals.push(Vec3::Y);
        m.uvs.push(uv);
        m.tangents.push([1.0, 0.0, 0.0, 1.0]);
    }
    m.indices.extend_from_slice(&[0, 3, 2, 0, 2, 1]);
    Mesh::from_trimesh(&m)
}

/// Builds a wide woodland horizon surround centred on the stand.
pub(crate) fn build_surround_mesh(extent_x: f64, extent_z: f64, margin: f64) -> Mesh {
    let mut m = TriMesh::default();
    let x0 = -margin;
    let x1 = extent_x + margin;
    let z0 = -margin;
    let z1 = extent_z + margin;
    let corners = [
        (Vec3::new(x0, 0.0, z0), [0.0, 0.0]),
        (Vec3::new(x1, 0.0, z0), [1.0, 0.0]),
        (Vec3::new(x1, 0.0, z1), [1.0, 1.0]),
        (Vec3::new(x0, 0.0, z1), [0.0, 1.0]),
    ];
    for (p, uv) in corners {
        m.positions.push(p);
        m.normals.push(Vec3::Y);
        m.uvs.push(uv);
        m.tangents.push([1.0, 0.0, 0.0, 1.0]);
    }
    m.indices.extend_from_slice(&[0, 3, 2, 0, 2, 1]);
    Mesh::from_trimesh(&m)
}

/// Appends one outward-wound organic foliage tuft spheroid into `m`.
#[allow(clippy::too_many_arguments)]
fn append_foliage_tuft(
    m: &mut TriMesh,
    center: Vec3,
    rx: f64,
    ry: f64,
    rz: f64,
    lon_segs: usize,
    lat_segs: usize,
    phase: f64,
) {
    let base_idx = m.positions.len() as u32;
    let cols = lon_segs.max(5);
    let rows = lat_segs.max(3);
    for r in 0..=rows {
        let v = r as f64 / rows as f64;
        let theta = v * core::f64::consts::PI; // 0 = top (+Y), PI = bottom (-Y)
        let (st, ct) = float::sin_cos(theta);
        for c in 0..=cols {
            let u = c as f64 / cols as f64;
            let phi = u * core::f64::consts::TAU;
            let (sp, cp) = float::sin_cos(phi);
            let bump = 1.0
                + 0.14 * float::sin(3.0 * phi + phase + theta * 2.4) * st
                + 0.08 * float::cos(5.0 * phi - phase * 1.7) * st;
            let dx = st * cp * rx * bump;
            let dy = ct * ry * bump;
            let dz = st * sp * rz * bump;
            let p = Vec3::new(
                center.x + dx,
                (center.y + dy).clamp(0.0, 1.0),
                center.z + dz,
            );
            let n = Vec3::new(
                dx / (rx * rx).max(1e-4),
                dy / (ry * ry).max(1e-4),
                dz / (rz * rz).max(1e-4),
            )
            .normalize()
            .unwrap_or(Vec3::Y);
            m.positions.push(p);
            m.normals.push(n);
            m.uvs.push([u, v]);
            m.tangents.push([-sp, 0.0, cp, 1.0]);
        }
    }
    let stride = (cols + 1) as u32;
    for r in 0..rows as u32 {
        for c in 0..cols as u32 {
            let a = base_idx + r * stride + c;
            let b = a + 1;
            let d = base_idx + (r + 1) * stride + c;
            let e = d + 1;
            // Outward CCW winding (theta runs 0->PI down from +Y, phi runs 0->TAU).
            m.indices.extend_from_slice(&[a, b, e, a, e, d]);
        }
    }
}

/// Builds a multi-cluster botanical broadleaf crown spanning `y ∈ [0.0, 1.0]`
/// exactly, composed of overlapping foliage sub-clusters for natural silhouette
/// breaks and dappled self-shadowing.
fn build_clustered_crown_mesh(max_radius: f64, widest_t: f64, detailed: bool) -> Mesh {
    let mut m = TriMesh::default();
    if !detailed {
        // Coarse LOD1 / shadow-pass hull with exact [0, 1] vertical bounds.
        append_foliage_tuft(
            &mut m,
            Vec3::new(0.0, 0.5, 0.0),
            max_radius,
            0.5,
            max_radius,
            7,
            5,
            0.4,
        );
        return Mesh::from_trimesh(&m);
    }

    // Core crown mass guaranteeing exact y_min = 0.0 and y_max = 1.0.
    append_foliage_tuft(
        &mut m,
        Vec3::new(0.0, 0.5, 0.0),
        max_radius * 0.72,
        0.5,
        max_radius * 0.72,
        8,
        5,
        0.2,
    );

    // Lower-mid ring of 4 leafy bough clusters.
    let lower_y = (widest_t - 0.14).clamp(0.24, 0.45);
    for i in 0..4 {
        let ang = (i as f64) * core::f64::consts::FRAC_PI_2 + 0.35;
        let (sa, ca) = float::sin_cos(ang);
        let dist = max_radius * 0.52;
        let r = max_radius * 0.48;
        let ry = 0.24_f64.min(lower_y).min(1.0 - lower_y);
        append_foliage_tuft(
            &mut m,
            Vec3::new(dist * ca, lower_y, dist * sa),
            r,
            ry,
            r,
            7,
            4,
            (i as f64) * 1.4,
        );
    }

    // Upper ring of 4 sunlit crown tufts offset by 45 degrees.
    let upper_y = (widest_t + 0.16).clamp(0.56, 0.76);
    for i in 0..4 {
        let ang = (i as f64) * core::f64::consts::FRAC_PI_2 + 1.12;
        let (sa, ca) = float::sin_cos(ang);
        let dist = max_radius * 0.42;
        let r = max_radius * 0.44;
        let ry = 0.22_f64.min(upper_y).min(1.0 - upper_y);
        append_foliage_tuft(
            &mut m,
            Vec3::new(dist * ca, upper_y, dist * sa),
            r,
            ry,
            r,
            7,
            4,
            (i as f64) * 1.9 + 0.7,
        );
    }

    // Apical sunlit leader tuft reaching exact top y = 1.0.
    append_foliage_tuft(
        &mut m,
        Vec3::new(0.02 * max_radius, 0.80, -0.02 * max_radius),
        max_radius * 0.52,
        0.20,
        max_radius * 0.52,
        7,
        4,
        2.3,
    );

    Mesh::from_trimesh(&m)
}

/// Builds a tiered conical conifer crown (Scots pine) spanning `y ∈ [0.0, 1.0]` exactly.
fn build_pine_cone_mesh(segs: usize, tiers: usize) -> Mesh {
    let mut m = TriMesh::default();
    let cols = segs.max(5);
    let tier_count = tiers.max(2);

    for t in 0..tier_count {
        let f0 = t as f64 / tier_count as f64;
        let f1 = (t as f64 + 1.0) / tier_count as f64;
        let y_bot = f0 * 0.72;
        let y_top = if t + 1 == tier_count {
            1.0
        } else {
            (f1 * 0.88 + 0.12).min(1.0)
        };
        let r_bot = 0.34 * (1.0 - f0 * 0.56);
        let r_top = if t + 1 == tier_count {
            0.0
        } else {
            r_bot * 0.24
        };
        let base_idx = m.positions.len() as u32;
        for ring in 0..=1 {
            let y = if ring == 0 { y_bot } else { y_top };
            let r = if ring == 0 { r_bot } else { r_top };
            for c in 0..=cols {
                let u = c as f64 / cols as f64;
                let phi = u * core::f64::consts::TAU;
                let (sp, cp) = float::sin_cos(phi);
                let jitter = if r > 0.0 {
                    1.0 + 0.10 * float::sin(3.0 * phi + (t as f64) * 1.7)
                } else {
                    1.0
                };
                let rad = r * jitter;
                let n = Vec3::new(cp * 0.88, 0.47, sp * 0.88)
                    .normalize()
                    .unwrap_or(Vec3::Y);
                m.positions.push(Vec3::new(rad * cp, y, rad * sp));
                m.normals.push(n);
                m.uvs.push([u, y]);
                m.tangents.push([-sp, 0.0, cp, 1.0]);
            }
        }
        let stride = (cols + 1) as u32;
        for c in 0..cols as u32 {
            let a = base_idx + c;
            let b = a + 1;
            let d = base_idx + stride + c;
            let e = d + 1;
            // Outward CCW winding when ring 0 is bottom and ring 1 is top.
            m.indices.extend_from_slice(&[a, e, b, a, d, e]);
        }
        // Underside disc facing -Y so looking up from the floor shows solid boughs.
        let center_idx = m.positions.len() as u32;
        m.positions.push(Vec3::new(0.0, y_bot, 0.0));
        m.normals.push(-Vec3::Y);
        m.uvs.push([0.5, 0.5]);
        m.tangents.push([1.0, 0.0, 0.0, 1.0]);
        for c in 0..cols as u32 {
            let a = base_idx + c;
            let b = base_idx + c + 1;
            m.indices.extend_from_slice(&[center_idx, a, b]);
        }
    }
    Mesh::from_trimesh(&m)
}

/// Appends one tapered tubular limb from `start` to `end` into `m`.
fn append_limb(m: &mut TriMesh, start: Vec3, end: Vec3, r0: f64, r1: f64, segs: usize) {
    let axis = end - start;
    let len = axis.length();
    if len <= 1e-5 {
        return;
    }
    let dir = axis * (1.0 / len);
    let up = if float::abs(dir.y) < 0.92 {
        Vec3::Y
    } else {
        Vec3::X
    };
    let u_ax = dir.cross(up).normalize().unwrap_or(Vec3::X);
    let v_ax = dir.cross(u_ax);
    let base_idx = m.positions.len() as u32;
    for ring in 0..=1 {
        let p0 = if ring == 0 { start } else { end };
        let r = if ring == 0 { r0 } else { r1 };
        for c in 0..=segs {
            let f = c as f64 / segs as f64;
            let phi = f * core::f64::consts::TAU;
            let (sp, cp) = float::sin_cos(phi);
            let radial = u_ax * cp + v_ax * sp;
            m.positions.push(p0 + radial * r);
            m.normals.push(radial.normalize().unwrap_or(Vec3::Y));
            m.uvs.push([f, ring as f64]);
            m.tangents.push([u_ax.x, u_ax.y, u_ax.z, 1.0]);
        }
    }
    let stride = (segs + 1) as u32;
    for c in 0..segs as u32 {
        let a = base_idx + c;
        let b = a + 1;
        let d = base_idx + stride + c;
        let e = d + 1;
        m.indices.extend_from_slice(&[a, e, b, a, d, e]);
    }
}

/// Builds a bare winter deciduous crown skeleton spanning `y ∈ [0.0, 1.0]` exactly.
fn build_bare_branch_mesh(detailed: bool) -> Mesh {
    let mut m = TriMesh::default();
    let segs = if detailed { 5 } else { 4 };
    // Central leader from y = 0.0 to y = 1.0.
    append_limb(
        &mut m,
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        0.026,
        0.007,
        segs,
    );
    let boughs: &[(f64, f64, f64, f64)] = if detailed {
        &[
            (0.10, 0.0, 0.34, 0.62),
            (0.18, 1.55, 0.36, 0.72),
            (0.24, 3.12, 0.35, 0.78),
            (0.32, 4.70, 0.32, 0.84),
            (0.46, 0.78, 0.28, 0.92),
            (0.54, 2.38, 0.25, 0.96),
            (0.60, 3.94, 0.22, 0.98),
        ]
    } else {
        &[
            (0.14, 0.0, 0.34, 0.68),
            (0.26, 2.1, 0.33, 0.80),
            (0.42, 4.2, 0.28, 0.92),
        ]
    };
    for &(y0, az, spread, y1) in boughs {
        let (sa, ca) = float::sin_cos(az);
        let p0 = Vec3::new(0.0, y0, 0.0);
        let p1 = Vec3::new(spread * ca, y1, spread * sa);
        append_limb(&mut m, p0, p1, 0.018, 0.006, segs);
        if detailed {
            let mid = p0 * 0.45 + p1 * 0.55;
            let (sa2, ca2) = float::sin_cos(az + 0.55);
            let twig = Vec3::new(
                spread * 1.15 * ca2,
                (y1 + 0.08).min(0.99),
                spread * 1.15 * sa2,
            );
            append_limb(&mut m, mid, twig, 0.011, 0.005, 4);
        }
    }
    Mesh::from_trimesh(&m)
}

/// Builds a tapered vertical tree trunk spanning `y ∈ [0.0, 1.0]` with ground flare.
fn build_trunk_mesh(segs: usize) -> Mesh {
    let mut m = TriMesh::default();
    let cols = segs.max(5);
    let rings: [(f64, f64); 3] = [(0.0, 0.032), (0.14, 0.021), (1.0, 0.009)];
    for (ri, &(y, rad)) in rings.iter().enumerate() {
        for c in 0..=cols {
            let u = c as f64 / cols as f64;
            let phi = u * core::f64::consts::TAU;
            let (sp, cp) = float::sin_cos(phi);
            m.positions.push(Vec3::new(rad * cp, y, rad * sp));
            m.normals.push(Vec3::new(cp, 0.0, sp));
            m.uvs.push([u, ri as f64 * 0.5]);
            m.tangents.push([-sp, 0.0, cp, 1.0]);
        }
    }
    let stride = (cols + 1) as u32;
    for r in 0..2u32 {
        for c in 0..cols as u32 {
            let a = r * stride + c;
            let b = a + 1;
            let d = (r + 1) * stride + c;
            let e = d + 1;
            m.indices.extend_from_slice(&[a, e, b, a, d, e]);
        }
    }
    Mesh::from_trimesh(&m)
}

/// Builds a horizontal tapered fallen log along `+X` (`x ∈ [0, 1]`), resting
/// cleanly on `y = 0` (bottom vertices touch `y = 0.0` so nothing floats).
fn build_fallen_log_mesh(segs: usize) -> Mesh {
    let mut m = TriMesh::default();
    let cols = segs.max(5);
    let r_base = 0.030;
    let r_tip = 0.014;
    for ring in 0..=1 {
        let x = ring as f64;
        let rad = if ring == 0 { r_base } else { r_tip };
        let cy = rad;
        for c in 0..=cols {
            let u = c as f64 / cols as f64;
            let phi = u * core::f64::consts::TAU;
            let (sp, cp) = float::sin_cos(phi);
            m.positions.push(Vec3::new(x, cy + rad * cp, rad * sp));
            m.normals.push(Vec3::new(0.0, cp, sp));
            m.uvs.push([x, u]);
            m.tangents.push([1.0, 0.0, 0.0, 1.0]);
        }
    }
    let stride = (cols + 1) as u32;
    for c in 0..cols as u32 {
        let a = c;
        let b = a + 1;
        let d = stride + c;
        let e = d + 1;
        m.indices.extend_from_slice(&[a, e, d, a, b, e]);
    }
    Mesh::from_trimesh(&m)
}
