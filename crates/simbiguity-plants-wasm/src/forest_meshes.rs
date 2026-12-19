//! Procedural 3D wood, trunk, bare-branch, and fallen-log meshes for the
//! individual-based forest stand scene, paired with botanical leaf-card crowns
//! from [`crate::forest_foliage_meshes`].

use simbiguity_geometry::TriMesh;
use simbiguity_math::{float, Vec3};
use simbiguity_plants::SpeciesKind;
use simbiguity_render::Mesh;

use crate::forest_foliage_meshes::build_species_archetype;

/// All unit crown leaf-card meshes, matching woody crown-branch skeletons,
/// bare winter branch skeletons, tapered trunks, and fallen-log meshes.
pub(crate) struct CrownMeshes {
    pub(crate) cone: (Mesh, Mesh),
    pub(crate) ovoid: (Mesh, Mesh),
    pub(crate) ellipsoid: (Mesh, Mesh),
    pub(crate) dome: (Mesh, Mesh),
    pub(crate) wood_cone: (Mesh, Mesh),
    pub(crate) wood_ovoid: (Mesh, Mesh),
    pub(crate) wood_ellipsoid: (Mesh, Mesh),
    pub(crate) wood_dome: (Mesh, Mesh),
    pub(crate) bare: (Mesh, Mesh),
    pub(crate) trunk: (Mesh, Mesh),
    pub(crate) fallen_log: Mesh,
}

/// Builds per-species clustered alpha-tested leaf-card crowns (each spanning
/// `y ∈ [0.0, 1.0]` exactly) and paired woody branch skeletons grown from
/// [`simbiguity_plants::Plant`] space-colonisation architecture.
#[inline(never)]
pub(crate) fn build_crown_meshes() -> CrownMeshes {
    let (cone, wood_cone) = build_species_archetype(SpeciesKind::Pine, 101, 0.36, true);
    let (ovoid, wood_ovoid) = build_species_archetype(SpeciesKind::Birch, 202, 0.35, false);
    let (ellipsoid, wood_ellipsoid) = build_species_archetype(SpeciesKind::Oak, 303, 0.48, false);
    let (dome, wood_dome) = build_species_archetype(SpeciesKind::Maple, 404, 0.45, false);
    let bare = (wood_ovoid.0.clone(), wood_ovoid.1.clone());
    CrownMeshes {
        cone,
        ovoid,
        ellipsoid,
        dome,
        wood_cone,
        wood_ovoid,
        wood_ellipsoid,
        wood_dome,
        bare,
        trunk: (build_trunk_mesh(7), build_trunk_mesh(5)),
        fallen_log: build_fallen_log_mesh(6),
    }
}

/// Appends one tapered tubular limb from `start` to `end` into `m`.
#[inline(never)]
pub(crate) fn append_limb(m: &mut TriMesh, start: Vec3, end: Vec3, r0: f64, r1: f64, segs: usize) {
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
    let v_repeat = (len * 3.5).max(0.5);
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
            m.uvs.push([f, ring as f64 * v_repeat]);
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

/// Linearly rescales vertex Y coordinates of `m` so its local vertical bounds
/// span `[0.0, 1.0]` exactly (preserving `crown_base_m .. height_m` contract).
pub(crate) fn normalize_vertical_bounds(m: &mut TriMesh) {
    if m.positions.is_empty() {
        return;
    }
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for p in &m.positions {
        min_y = min_y.min(p.y);
        max_y = max_y.max(p.y);
    }
    let span = max_y - min_y;
    if span <= 1e-6 {
        return;
    }
    for p in &mut m.positions {
        p.y = ((p.y - min_y) / span).clamp(0.0, 1.0);
    }
}

/// Fallback tapered leader mesh used when plant generation fails.
#[inline(never)]
pub(crate) fn build_fallback_bare(detailed: bool) -> Mesh {
    let mut m = TriMesh::default();
    let segs = if detailed { 5 } else { 4 };
    append_limb(
        &mut m,
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        0.024,
        0.007,
        segs,
    );
    Mesh::from_trimesh(&m)
}

/// Builds a tapered vertical tree trunk spanning `y ∈ [0.0, 1.0]` with root flare
/// and vertical bark UVs.
fn build_trunk_mesh(segs: usize) -> Mesh {
    let mut m = TriMesh::default();
    let cols = segs.max(5);
    let rings: [(f64, f64, f64); 4] = [
        (0.0, 0.036, 0.0),
        (0.10, 0.023, 0.45),
        (0.55, 0.017, 2.2),
        (1.0, 0.011, 4.0),
    ];
    for &(y, rad, v_uv) in &rings {
        for c in 0..=cols {
            let u = c as f64 / cols as f64;
            let phi = u * core::f64::consts::TAU;
            let (sp, cp) = float::sin_cos(phi);
            m.positions.push(Vec3::new(rad * cp, y, rad * sp));
            m.normals.push(Vec3::new(cp, 0.0, sp));
            m.uvs.push([u * 1.5, v_uv]);
            m.tangents.push([-sp, 0.0, cp, 1.0]);
        }
    }
    let stride = (cols + 1) as u32;
    for r in 0..3u32 {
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
            m.uvs.push([u * 1.5, x * 3.5]);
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

#[cfg(test)]
mod tests {
    use super::build_fallback_bare;

    /// Verifies `build_fallback_bare` builds a valid tapered fallback stem for
    /// both coarse and detailed LOD segment counts.
    #[test]
    fn build_fallback_bare_produces_valid_tapered_limb_meshes() {
        let coarse = build_fallback_bare(false);
        let detailed = build_fallback_bare(true);
        assert!(!coarse.vertices.is_empty());
        assert!(!coarse.indices.is_empty());
        assert!(detailed.vertices.len() > coarse.vertices.len());
        assert!(detailed.indices.len() > coarse.indices.len());
    }
}
