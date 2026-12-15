//! Analytic catenoid equations (critical separation, Goldschmidt switch,
//! stable-branch neck radius and area) and initial cylinder / two-disc mesh
//! generators for [`crate::minimal::SoapMesh`].

use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_math::{float, Vec3};

/// Solves `u · tanh(u) = 1` for the unique positive critical parameter
/// `u* ≈ 1.1996786402577338`.
fn critical_u() -> f64 {
    let mut u = 1.2_f64;
    for _ in 0..24 {
        let th = float::tanh(u);
        let ch = float::cosh(u);
        let f = u * th - 1.0;
        let df = th + u / (ch * ch);
        if float::abs(df) < 1e-18 {
            break;
        }
        let step = f / df;
        u -= step;
        if float::abs(step) < 1e-15 {
            break;
        }
    }
    u
}

/// Critical ring-separation ratio `(h / R)_crit = 2 u* / cosh(u*) ≈ 1.3254868`
/// above which no catenoid minimal surface spans two coaxial rings of radius
/// `R` separated by `h`.
pub fn critical_separation_ratio() -> f64 {
    let u = critical_u();
    2.0 * u / float::cosh(u)
}

/// Goldschmidt separation ratio `(h / R)_G ≈ 1.055368` above which two flat
/// circular discs (`2 π R²`) have strictly smaller total area than the stable
/// catenoid.
pub fn goldschmidt_ratio() -> f64 {
    // Solve 2u = 1 + exp(-2u) on (0, u*).
    let mut u = 0.64_f64;
    for _ in 0..24 {
        let e = float::exp(-2.0 * u);
        let f = 2.0 * u - 1.0 - e;
        let df = 2.0 + 2.0 * e;
        let step = f / df;
        u -= step;
        if float::abs(step) < 1e-15 {
            break;
        }
    }
    2.0 * u / float::cosh(u)
}

/// Stable-branch analytic catenoid neck radius `a` solving `R = a cosh(h / 2a)`
/// for two coaxial rings of radius `ring_radius` separated by `separation`.
///
/// Returns `None` if `separation / ring_radius` exceeds
/// [`critical_separation_ratio`] or if inputs are invalid.
pub fn catenoid_neck_radius(ring_radius: f64, separation: f64) -> Option<f64> {
    if !ring_radius.is_finite() || !separation.is_finite() || ring_radius <= 0.0 || separation < 0.0
    {
        return None;
    }
    if separation == 0.0 {
        return Some(ring_radius);
    }
    let ratio = separation / ring_radius;
    let u_star = critical_u();
    let crit = 2.0 * u_star / float::cosh(u_star);
    if ratio > crit + 1e-12 {
        return None;
    }
    if ratio >= crit - 1e-12 {
        return Some(separation / (2.0 * u_star));
    }

    // Bisect on the strictly increasing stable branch u in (0, u_star).
    let mut lo = 0.0_f64;
    let mut hi = u_star;
    for _ in 0..80 {
        let mid = 0.5 * (lo + hi);
        let val = 2.0 * mid / float::cosh(mid);
        if val < ratio {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let u = 0.5 * (lo + hi);
    Some(separation / (2.0 * u))
}

/// Analytic surface area `π a (h + a sinh(h / a))` of the stable catenoid
/// spanning two rings of radius `ring_radius` separated by `separation`.
///
/// Returns `None` past the critical separation ratio.
pub fn catenoid_area(ring_radius: f64, separation: f64) -> Option<f64> {
    let a = catenoid_neck_radius(ring_radius, separation)?;
    if separation == 0.0 {
        return Some(0.0);
    }
    Some(PI * a * (separation + a * float::sinh(separation / a)))
}

/// Total area `2 π R²` of the Goldschmidt two-disc solution spanning two rings
/// of radius `ring_radius`.
pub fn two_discs_area(ring_radius: f64) -> f64 {
    if !ring_radius.is_finite() || ring_radius <= 0.0 {
        return 0.0;
    }
    2.0 * PI * ring_radius * ring_radius
}

pub(crate) fn build_cylinder_mesh(
    ring_radius: f64,
    separation: f64,
    n_theta: usize,
    n_z: usize,
) -> (Vec<Vec3>, Vec<[usize; 3]>, Vec<bool>) {
    let n_verts = (n_z + 1) * n_theta;
    let mut vertices = Vec::with_capacity(n_verts);
    let mut fixed = Vec::with_capacity(n_verts);
    let half_h = 0.5 * separation;

    for iz in 0..=n_z {
        let frac = iz as f64 / n_z as f64;
        let z = -half_h + separation * frac;
        let is_boundary = iz == 0 || iz == n_z;
        for it in 0..n_theta {
            let angle = 2.0 * PI * (it as f64 / n_theta as f64);
            let (sa, ca) = float::sin_cos(angle);
            vertices.push(Vec3::new(ring_radius * ca, ring_radius * sa, z));
            fixed.push(is_boundary);
        }
    }

    let mut triangles = Vec::with_capacity(2 * n_z * n_theta);
    for iz in 0..n_z {
        for it in 0..n_theta {
            let it_next = (it + 1) % n_theta;
            let a = iz * n_theta + it;
            let b = iz * n_theta + it_next;
            let c = (iz + 1) * n_theta + it;
            let d = (iz + 1) * n_theta + it_next;
            triangles.push([a, b, d]);
            triangles.push([a, d, c]);
        }
    }

    (vertices, triangles, fixed)
}

pub(crate) fn build_two_discs_mesh(
    ring_radius: f64,
    separation: f64,
    n_theta: usize,
) -> (Vec<Vec3>, Vec<[usize; 3]>, Vec<bool>) {
    let half_h = 0.5 * separation;
    let mut vertices = Vec::with_capacity(2 * (n_theta + 1));
    let mut fixed = Vec::with_capacity(2 * (n_theta + 1));
    let mut triangles = Vec::with_capacity(2 * n_theta);

    for &(z, flip) in &[(-half_h, true), (half_h, false)] {
        let center_idx = vertices.len();
        vertices.push(Vec3::new(0.0, 0.0, z));
        fixed.push(false);
        let ring_start = vertices.len();
        for it in 0..n_theta {
            let angle = 2.0 * PI * (it as f64 / n_theta as f64);
            let (sa, ca) = float::sin_cos(angle);
            vertices.push(Vec3::new(ring_radius * ca, ring_radius * sa, z));
            fixed.push(true);
        }
        for it in 0..n_theta {
            let a = ring_start + it;
            let b = ring_start + (it + 1) % n_theta;
            if flip {
                triangles.push([center_idx, b, a]);
            } else {
                triangles.push([center_idx, a, b]);
            }
        }
    }

    (vertices, triangles, fixed)
}
