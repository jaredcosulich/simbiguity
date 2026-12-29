//! Pure geometry and procedural mesh builders for [`crate::sky_dome::SkyDome`].
//!
//! Separated from scene-graph wiring so the math and fixed-topology lunar
//! phase vertex generator stay self-contained, `#![no_std]`-clean, and
//! straightforward to unit test.

use alloc::vec::Vec;

use simbiguity_math::float::sin_cos;
use simbiguity_math::{Mat4, Vec3};

use crate::mesh::{Mesh, VERTEX_STRIDE};

/// Faintest star magnitude shown when fully dark-adapted (matches the Yale
/// Bright Star Catalogue cutoff in `simbiguity-sky`).
pub const MAX_STAR_MAGNITUDE: f64 = 4.0;

fn norm_or(v: Vec3, fallback: Vec3) -> Vec3 {
    v.normalize().unwrap_or(fallback)
}

/// Converts astronomical horizontal coordinates `(altitude_deg, azimuth_deg)`
/// (azimuth clockwise from North = −Z, East = +X) into a unit 3D world
/// direction.
#[inline(never)]
pub fn horizontal_to_dir(altitude_deg: f64, azimuth_deg: f64) -> Vec3 {
    let (sa, ca) = sin_cos(altitude_deg.to_radians());
    let (saz, caz) = sin_cos(azimuth_deg.to_radians());
    norm_or(Vec3::new(ca * saz, sa, -ca * caz), Vec3::Y)
}

/// Unit tangent vector on the celestial sphere at `moon_dir` pointing along
/// the great circle toward `sun_dir` (the midpoint of the Moon's bright limb).
///
/// Falls back to a stable horizon-parallel tangent when the Sun and Moon are
/// collinear (exact new or full moon).
#[inline(never)]
pub fn bright_limb_tangent(moon_dir: Vec3, sun_dir: Vec3) -> Vec3 {
    let m = norm_or(moon_dir, Vec3::X);
    let s = norm_or(sun_dir, Vec3::Y);
    let proj = s - m * s.dot(m);
    if proj.length_squared() > 1e-12 {
        if let Some(t) = proj.normalize() {
            return t;
        }
    }
    let fallback = if m.y.abs() < 0.9 { Vec3::Y } else { Vec3::Z };
    norm_or(fallback - m * fallback.dot(m), Vec3::X)
}

/// Orthonormal right-handed basis `(right_toward_sun, cusp_up, toward_observer)`
/// for a Moon disc located along `direction` with its bright limb facing
/// `bright_limb_dir`.
///
/// `toward_observer` is `-direction.normalize()`, so a disc built in the local
/// XY plane with `+Z` normals faces the observer and has its bright limb at
/// local `+X`.
#[inline(never)]
pub fn moon_basis(direction: Vec3, bright_limb_dir: Vec3) -> (Vec3, Vec3, Vec3) {
    let dir = norm_or(direction, Vec3::X);
    let w = -dir;
    let u = bright_limb_tangent(dir, bright_limb_dir);
    let v = norm_or(w.cross(u), Vec3::Y);
    (u, v, w)
}

/// Builds a model-to-world matrix from an orthonormal basis `(u, v, w)`,
/// world-space centre `pos`, and positive radius `disc_radius`.
#[inline(never)]
pub(crate) fn basis_transform(u: Vec3, v: Vec3, w: Vec3, pos: Vec3, disc_radius: f64) -> Mat4 {
    let r = if disc_radius.is_finite() && disc_radius > 0.0 {
        disc_radius
    } else {
        1e-3
    };
    let (ur, vr, wr) = (u * r, v * r, w * r);
    Mat4 {
        m: [
            ur.x, ur.y, ur.z, 0.0, vr.x, vr.y, vr.z, 0.0, wr.x, wr.y, wr.z, 0.0, pos.x, pos.y,
            pos.z, 1.0,
        ],
    }
}

/// Model-to-world transform placing a unit-radius XY disc at
/// `origin + direction.normalize() * distance`, scaled to `disc_radius`, facing
/// the observer with local `+X` aligned to `bright_limb_dir`.
#[inline(never)]
pub fn moon_transform(
    origin: Vec3,
    distance: f64,
    direction: Vec3,
    bright_limb_dir: Vec3,
    disc_radius: f64,
) -> Mat4 {
    let dir = norm_or(direction, Vec3::X);
    let (u, v, w) = moon_basis(dir, bright_limb_dir);
    basis_transform(u, v, w, origin + dir * distance, disc_radius)
}

/// Apparent visual magnitude limit for stars under camera exposure `ev100`.
///
/// A dark-adapted moonless sky (`ev100 ≈ −11.5`) reveals the full bright-star
/// catalogue down to magnitude `4.0`; a full moon (`ev100 ≈ −4.5`) washes out
/// faint stars down to around magnitude `1.8`; bright twilight or daylight
/// suppresses stars altogether.
pub fn limiting_magnitude_for_ev100(ev100: f64) -> f64 {
    if !ev100.is_finite() {
        return -2.0;
    }
    (0.3 - 0.33 * ev100).clamp(-2.0, MAX_STAR_MAGNITUDE)
}

/// Builds a compact unit sphere mesh (radius `1.0`) for instanced star orbs.
pub fn build_star_orb_mesh(rings: usize, segments: usize) -> Mesh {
    Mesh::sphere(1.0, rings.max(2) as u32, segments.max(3) as u32)
}

/// Builds a unit-radius disc mesh in the XY plane facing `+Z` (CCW winding).
#[inline(never)]
pub fn build_disc_mesh(segments: usize) -> Mesh {
    build_moon_phase_mesh(1.0, segments.max(8))
}

/// Writes the vertex buffer (`(segments + 1) * 2 * 6` floats) for a unit-radius
/// phase-shaded lunar lune in the XY plane facing `+Z`, with its bright limb on
/// `+X` and terminator at `x = -(2k − 1) cos θ` for illuminated fraction `k`.
///
/// The vertex count and triangle connectivity stay constant across all phases
/// `k ∈ [0, 1]`, allowing zero-allocation in-place updates via
/// `Scene::dynamic_meshes`.
#[inline(never)]
pub fn write_moon_phase_vertices(illuminated_fraction: f64, segments: usize, vertices: &mut [f32]) {
    let segs = segments.max(4);
    let k = if illuminated_fraction.is_finite() {
        illuminated_fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cos_phase = 2.0 * k - 1.0;
    let needed = (segs + 1) * 2 * VERTEX_STRIDE;
    let Some(dst) = vertices.get_mut(..needed) else {
        return;
    };
    for (j, pair) in dst.chunks_exact_mut(2 * VERTEX_STRIDE).enumerate() {
        let theta =
            -core::f64::consts::FRAC_PI_2 + core::f64::consts::PI * (j as f64) / (segs as f64);
        let (sin_t, cos_t) = sin_cos(theta);
        let x_bright = cos_t as f32;
        let x_term = (-cos_phase * cos_t) as f32;
        let y = sin_t as f32;
        if let [a0, a1, a2, a3, a4, a5, b0, b1, b2, b3, b4, b5] = pair {
            *a0 = x_term;
            *a1 = y;
            *a2 = 0.0;
            *a3 = 0.0;
            *a4 = 0.0;
            *a5 = 1.0;
            *b0 = x_bright;
            *b1 = y;
            *b2 = 0.0;
            *b3 = 0.0;
            *b4 = 0.0;
            *b5 = 1.0;
        }
    }
}

/// Builds a unit-radius phase-shaded lunar lune mesh in the XY plane facing
/// `+Z` with bright limb toward `+X`.
#[inline(never)]
pub fn build_moon_phase_mesh(illuminated_fraction: f64, segments: usize) -> Mesh {
    let segs = segments.max(4);
    let mut vertices = alloc::vec![0.0f32; (segs + 1) * 2 * VERTEX_STRIDE];
    write_moon_phase_vertices(illuminated_fraction, segs, &mut vertices);
    let mut indices = Vec::with_capacity(segs * 6);
    for j in 0..segs as u32 {
        let bl = j * 2;
        let br = bl + 1;
        let tl = bl + 2;
        let tr = bl + 3;
        indices.extend_from_slice(&[bl, br, tr, bl, tr, tl]);
    }
    Mesh {
        vertices,
        surface: Vec::new(),
        indices,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cardinal bearings and the zenith map to unit directions with North = −Z,
    /// East = +X, South = +Z, West = −X, and zenith = +Y.
    #[test]
    fn horizontal_to_dir_maps_cardinals_and_zenith() {
        assert!((horizontal_to_dir(0.0, 0.0) - Vec3::new(0.0, 0.0, -1.0)).length() < 1e-12);
        assert!((horizontal_to_dir(0.0, 90.0) - Vec3::X).length() < 1e-12);
        assert!((horizontal_to_dir(0.0, 180.0) - Vec3::Z).length() < 1e-12);
        assert!((horizontal_to_dir(0.0, 270.0) - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-12);
        assert!((horizontal_to_dir(90.0, 42.0) - Vec3::Y).length() < 1e-12);
        let mid = horizontal_to_dir(45.0, 135.0);
        assert!((mid.length() - 1.0).abs() < 1e-12);
        assert!(mid.x > 0.0 && mid.y > 0.0 && mid.z > 0.0);
    }

    /// `bright_limb_tangent` lies tangent to the sphere at `moon_dir`, points
    /// toward `sun_dir`, and falls back to a valid unit tangent when collinear.
    #[test]
    fn bright_limb_tangent_is_orthogonal_and_handles_collinear_sun() {
        let moon = Vec3::new(1.0, 0.2, 0.0).normalize().unwrap();
        let sun = Vec3::new(1.0, -0.3, 0.4).normalize().unwrap();
        let t = bright_limb_tangent(moon, sun);
        assert!((t.length() - 1.0).abs() < 1e-12);
        assert!(t.dot(moon).abs() < 1e-12);
        assert!(t.dot(sun) > 0.0);

        // Collinear (exact new or full moon) still returns a unit tangent.
        let same = bright_limb_tangent(moon, moon);
        assert!((same.length() - 1.0).abs() < 1e-12);
        assert!(same.dot(moon).abs() < 1e-12);
        let opp = bright_limb_tangent(Vec3::Y, -Vec3::Y);
        assert!((opp.length() - 1.0).abs() < 1e-12);
        assert!(opp.dot(Vec3::Y).abs() < 1e-12);
    }

    /// `moon_basis` and `moon_transform` form a right-handed orthonormal frame
    /// facing the observer (`+Z` → `-direction`) with `+X` aligned to the
    /// bright limb and non-positive/NaN radii clamped safely.
    #[test]
    fn moon_basis_and_transform_are_right_handed_and_scaled() {
        let dir = Vec3::new(0.8, 0.4, -0.3).normalize().unwrap();
        let limb = bright_limb_tangent(dir, Vec3::new(0.5, -0.6, 0.2));
        let (u, v, w) = moon_basis(dir, limb);
        assert!((u.length() - 1.0).abs() < 1e-12);
        assert!((v.length() - 1.0).abs() < 1e-12);
        assert!((w + dir).length() < 1e-12);
        assert!(u.dot(v).abs() < 1e-12 && v.dot(w).abs() < 1e-12 && u.dot(w).abs() < 1e-12);
        assert!((u.cross(v) - w).length() < 1e-12);

        // Collinear bright_limb_dir still produces an orthonormal basis.
        let (fu, fv, fw) = moon_basis(Vec3::Y, Vec3::Y);
        assert!((fu.cross(fv) - fw).length() < 1e-12);

        let origin = Vec3::new(0.0, 1.4, 0.0);
        let xf = moon_transform(origin, 78.0, dir, limb, 1.5);
        let center = xf.transform_point(Vec3::ZERO);
        assert!((center - (origin + dir * 78.0)).length() < 1e-9);
        let right = xf.transform_point(Vec3::X) - center;
        assert!((right.length() - 1.5).abs() < 1e-9);
        assert!((right.normalize().unwrap() - u).length() < 1e-9);

        // Non-positive or NaN disc radius falls back cleanly to 1e-3.
        let fallback = moon_transform(origin, 78.0, dir, limb, f64::NAN);
        let f_right = fallback.transform_point(Vec3::X) - fallback.transform_point(Vec3::ZERO);
        assert!((f_right.length() - 1e-3).abs() < 1e-12);
    }

    /// Exposure-to-limiting-magnitude reveals all bright stars on moonless
    /// nights, washes out faint stars under a full moon, and suppresses stars
    /// in daylight or non-finite inputs.
    #[test]
    fn limiting_magnitude_tracks_exposure_from_moonless_to_daylight() {
        assert_eq!(limiting_magnitude_for_ev100(-11.5), MAX_STAR_MAGNITUDE);
        let full_moon = limiting_magnitude_for_ev100(-4.5);
        assert!((1.5..2.2).contains(&full_moon), "got {full_moon}");
        assert_eq!(limiting_magnitude_for_ev100(12.0), -2.0);
        assert_eq!(limiting_magnitude_for_ev100(f64::NAN), -2.0);
    }

    /// Procedural star orb, disc, and phase lune meshes clamp small segment
    /// counts, keep constant topology across phases, and place the terminator
    /// at `+cos θ` (new), `0` (quarter), and `-cos θ` (full).
    #[test]
    fn procedural_meshes_and_phase_terminator_match_illuminated_fraction() {
        let orb = build_star_orb_mesh(1, 1);
        assert!(!orb.vertices.is_empty() && !orb.indices.is_empty());

        let disc = build_disc_mesh(3);
        assert_eq!(disc.vertices.len(), (8 + 1) * 2 * VERTEX_STRIDE);
        assert_eq!(disc.indices.len(), 8 * 6);

        let quarter = build_moon_phase_mesh(0.5, 16);
        let full = build_moon_phase_mesh(1.0, 16);
        let crescent = build_moon_phase_mesh(0.12, 16);
        assert_eq!(quarter.vertices.len(), full.vertices.len());
        assert_eq!(quarter.indices, full.indices);

        // Equator row is j = 8 (theta = 0, cos_t = 1, sin_t = 0).
        let eq_left = 8 * 2 * VERTEX_STRIDE;
        let eq_right = eq_left + VERTEX_STRIDE;
        assert!((quarter.vertices[eq_left] - 0.0).abs() < 1e-6);
        assert!((quarter.vertices[eq_right] - 1.0).abs() < 1e-6);
        assert!((full.vertices[eq_left] + 1.0).abs() < 1e-6);
        assert!(crescent.vertices[eq_left] > 0.7);

        // Short vertex buffer and NaN phase are handled safely without panic.
        let mut tiny = [0.0f32; 4];
        write_moon_phase_vertices(f64::NAN, 8, &mut tiny);
        assert_eq!(tiny, [0.0; 4]);
    }
}
