//! Bevelled solid primitives: rounded cuboids and bevelled cylinders with
//! smooth normals across every rounded edge so highlights read like real
//! machined or carpentry chamfers instead of razor-sharp polygons.

use alloc::vec::Vec;

use simbiguity_math::{float, Vec3};

use crate::component_mul;
use crate::trimesh::TriMesh;

const TAU: f64 = core::f64::consts::TAU;
const PI: f64 = core::f64::consts::PI;

impl TriMesh {
    /// An axis-aligned box of `size` with every edge and corner rounded to
    /// `radius`, centred on the origin, with smooth normals across the rounds.
    ///
    /// Built as the Minkowski sum of the inner core box `size − 2·radius` and
    /// a sphere of `radius`, projected from six cube-sphere face grids so all
    /// edges and 3-way corners meet watertight with `segments` subdivisions
    /// across each 90° round. Falls back to [`TriMesh::cuboid`] when `radius`
    /// is non-positive.
    #[inline(never)]
    pub fn rounded_cuboid(size: Vec3, radius: f64, segments: u32) -> TriMesh {
        let half = size * 0.5;
        let min_half = half.x.min(half.y).min(half.z);
        if !radius.is_finite() || radius <= 1e-9 || min_half <= 1e-9 {
            return TriMesh::cuboid(size);
        }
        let r = radius.min(min_half * (1.0 - 1e-6));
        let inner = Vec3::new(
            (half.x - r).max(0.0),
            (half.y - r).max(0.0),
            (half.z - r).max(0.0),
        );
        let half_seg = segments.div_ceil(2).max(1);
        let grid = 2 * half_seg + 2;
        let mut m = TriMesh::default();

        // Precompute (sign, tan(angle)) along one face axis: indices 0..=half_seg
        // sweep -45°..0° on the negative end; half_seg+1..=2*half_seg+1 sweep
        // 0°..+45° on the positive end, with the flat face bridging half_seg -> half_seg+1.
        let mut samples = Vec::with_capacity(grid as usize);
        for i in 0..grid {
            if i <= half_seg {
                let t = f64::from(half_seg - i) / f64::from(half_seg);
                let ang = -t * (PI * 0.25);
                samples.push((-1.0, float::sin(ang) / float::cos(ang), i));
            } else {
                let t = f64::from(i - (half_seg + 1)) / f64::from(half_seg);
                let ang = t * (PI * 0.25);
                samples.push((1.0, float::sin(ang) / float::cos(ang), i));
            }
        }

        let uv_for = |i: u32, inner_half: f64| -> f64 {
            let arc = r * (PI * 0.25);
            let total = (2.0 * inner_half + 2.0 * arc).max(1e-12);
            let s = if i <= half_seg {
                (f64::from(i) / f64::from(half_seg)) * arc
            } else {
                let frac = f64::from(i - (half_seg + 1)) / f64::from(half_seg);
                arc + 2.0 * inner_half + frac * arc
            };
            s / total
        };

        let faces = [
            (Vec3::X, Vec3::new(0.0, 0.0, -1.0), Vec3::Y),
            (-Vec3::X, Vec3::Z, Vec3::Y),
            (Vec3::Y, Vec3::X, Vec3::new(0.0, 0.0, -1.0)),
            (-Vec3::Y, Vec3::X, Vec3::Z),
            (Vec3::Z, Vec3::X, Vec3::Y),
            (-Vec3::Z, -Vec3::X, Vec3::Y),
        ];

        for (n_axis, u_axis, v_axis) in faces {
            let base_idx = m.vertex_count() as u32;
            let c_inner = component_mul(n_axis, inner);
            let u_inner = component_mul(u_axis, inner);
            let v_inner = component_mul(v_axis, inner);
            let u_half = u_inner.length();
            let v_half = v_inner.length();
            for &(sv, tv, iv) in &samples {
                let v_uv = uv_for(iv, v_half);
                for &(su, tu, iu) in &samples {
                    let u_uv = uv_for(iu, u_half);
                    let raw = n_axis + u_axis * tu + v_axis * tv;
                    let normal = raw.normalize().unwrap_or(n_axis);
                    let core_pt = c_inner + u_inner * su + v_inner * sv;
                    let pos = core_pt + normal * r;
                    let tangent = (u_axis - normal * normal.dot(u_axis))
                        .normalize()
                        .unwrap_or(u_axis);
                    m.push(pos, normal, [u_uv, v_uv], tangent, 1.0);
                }
            }
            m.stitch(base_idx, grid, grid, true);
        }
        m
    }

    /// A closed cylinder along +Y with smooth quarter-round bevels of radius
    /// `bevel` on both rims, centred on the origin. Falls back to
    /// [`TriMesh::cylinder`] when `bevel` is non-positive.
    pub fn bevelled_cylinder(
        radius: f64,
        height: f64,
        bevel: f64,
        segments: u32,
        bevel_segments: u32,
    ) -> TriMesh {
        let hy = height * 0.5;
        let max_bevel = radius.min(hy);
        if !bevel.is_finite() || bevel <= 1e-9 || max_bevel <= 1e-9 {
            return TriMesh::cylinder(radius, height, segments);
        }
        let b = bevel.min(max_bevel * (1.0 - 1e-6));
        let segments = segments.max(3);
        let bs = bevel_segments.max(1);
        let inner_r = (radius - b).max(0.0);
        let inner_hy = (hy - b).max(0.0);

        let arc_len = b * (PI * 0.5);
        let side_len = 2.0 * inner_hy;
        let total_len = (2.0 * arc_len + side_len).max(1e-12);

        let mut profile: Vec<(f64, f64, f64, f64, f64)> = Vec::new();
        // Bottom bevel: phi from -pi/2 (flat bottom cap rim) to 0 (straight side).
        for k in 0..=bs {
            let frac = f64::from(k) / f64::from(bs);
            let phi = -0.5 * PI * (1.0 - frac);
            let (sp, cp) = float::sin_cos(phi);
            let r = inner_r + b * cp;
            let y = -inner_hy + b * sp;
            let v = (frac * arc_len) / total_len;
            profile.push((r, y, cp, sp, v));
        }
        // Top bevel: phi from 0 (straight side) to +pi/2 (flat top cap rim).
        for k in 0..=bs {
            let frac = f64::from(k) / f64::from(bs);
            let phi = 0.5 * PI * frac;
            let (sp, cp) = float::sin_cos(phi);
            let r = inner_r + b * cp;
            let y = inner_hy + b * sp;
            let v = (arc_len + side_len + frac * arc_len) / total_len;
            profile.push((r, y, cp, sp, v));
        }

        let mut m = TriMesh::default();
        for &(ring_r, y, nr, ny, v) in &profile {
            for i in 0..=segments {
                let u = f64::from(i) / f64::from(segments);
                let (s, c) = float::sin_cos(TAU * u);
                m.push(
                    Vec3::new(ring_r * s, y, ring_r * c),
                    Vec3::new(nr * s, ny, nr * c),
                    [u, v],
                    Vec3::new(c, 0.0, -s),
                    1.0,
                );
            }
        }
        m.stitch(0, profile.len() as u32, segments + 1, true);
        if inner_r > 1e-9 {
            m.cap(hy, true, inner_r, segments);
            m.cap(-hy, false, inner_r, segments);
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Analytical volume of a 1 m cube with 3 mm rounded edges (acceptance value):
    /// `(a − 2r)³ + 6(a − 2r)²r + 3π(a − 2r)r² + (4/3)πr³ ≈ 0.99998`,
    /// matched within `±1e-4` at 16 segments per round.
    #[test]
    fn rounded_cuboid_volume() {
        let a = 1.0;
        let r = 0.003;
        let c = a - 2.0 * r;
        let analytic =
            c * c * c + 6.0 * c * c * r + 3.0 * PI * c * r * r + (4.0 / 3.0) * PI * r * r * r;
        assert!((analytic - 0.99998).abs() < 1e-5, "analytic={analytic}");

        let mesh = TriMesh::rounded_cuboid(Vec3::new(a, a, a), r, 16);
        let vol = mesh.signed_volume();
        assert!(
            (vol - 0.99998).abs() <= 1e-4,
            "rounded_cuboid volume {vol} outside 0.99998 ± 1e-4 (analytic {analytic})"
        );
        assert!(
            (vol - analytic).abs() <= 1e-4,
            "rounded_cuboid volume {vol} drifted from analytic {analytic}"
        );
        assert_eq!(mesh.validate(), Ok(()));
        assert!(mesh.has_surface());
    }

    /// Rounded cuboids fall back to a plain box for non-positive or NaN radii
    /// and clamp oversized radii to stay inside the box's half-extents.
    #[test]
    fn rounded_cuboid_edge_cases_and_bounds() {
        let size = Vec3::new(0.8, 0.4, 0.6);
        assert_eq!(TriMesh::rounded_cuboid(size, 0.0, 4), TriMesh::cuboid(size));
        assert_eq!(
            TriMesh::rounded_cuboid(size, -0.01, 4),
            TriMesh::cuboid(size)
        );
        assert_eq!(
            TriMesh::rounded_cuboid(size, f64::NAN, 4),
            TriMesh::cuboid(size)
        );

        let clamped = TriMesh::rounded_cuboid(size, 10.0, 8);
        assert_eq!(clamped.validate(), Ok(()));
        assert!(clamped.signed_volume() > 0.0);
        let b = clamped.bounds();
        assert!((b.size() - size).length() < 1e-6);
    }

    /// Bevelled cylinders keep exact overall bounds, enclose slightly less
    /// volume than a sharp cylinder of the same radius and height, have unit
    /// outward normals, and fall back to `TriMesh::cylinder` when bevel <= 0.
    #[test]
    fn bevelled_cylinder_matches_bounds_volume_and_fallback() {
        assert_eq!(
            TriMesh::bevelled_cylinder(0.25, 1.0, 0.0, 16, 4),
            TriMesh::cylinder(0.25, 1.0, 16)
        );
        assert_eq!(
            TriMesh::bevelled_cylinder(0.25, 1.0, -0.02, 16, 4),
            TriMesh::cylinder(0.25, 1.0, 16)
        );

        let sharp = TriMesh::cylinder(0.5, 1.2, 48);
        let bev = TriMesh::bevelled_cylinder(0.5, 1.2, 0.03, 48, 8);
        assert_eq!(bev.validate(), Ok(()));
        assert!(bev.has_surface());
        assert!(bev.signed_volume() > 0.9 * sharp.signed_volume());
        assert!(bev.signed_volume() < sharp.signed_volume());
        let b = bev.bounds();
        assert!((b.size().y - 1.2).abs() < 1e-9);
        assert!((b.size().x - 1.0).abs() < 1e-3);
        for n in &bev.normals {
            assert!((n.length() - 1.0).abs() < 1e-12);
        }
    }
}
