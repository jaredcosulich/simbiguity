//! Affine `T · R · S` matrix decomposition and Shepperd quaternion extraction
//! for [`crate::interp::interpolate_mat4`].

use simbiguity_geometry::Transform;
use simbiguity_math::{float, Mat4, Quat, Vec3};

/// Decomposes a non-singular, shear-free `T · R · S` model matrix into its
/// [`Transform`] (`position`, unit `rotation`, `scale`), or returns `None` for
/// perspective, non-finite, singular (zero-scale), or sheared matrices.
#[inline(never)]
pub fn decompose_trs(m: &Mat4) -> Option<Transform> {
    if !is_affine_finite(m) {
        return None;
    }
    let position = Vec3::new(m.m[12], m.m[13], m.m[14]);
    let ([r0, r1, r2], scale) = extract_rotation_and_scale(m)?;
    let rotation = rotation_columns_to_quat(r0, r1, r2);
    Some(Transform {
        position,
        rotation,
        scale,
    })
}

/// Returns `true` when every entry of `m` is finite and its bottom row is
/// `[0, 0, 0, 1]` within affine tolerance (`1e-6`).
fn is_affine_finite(m: &Mat4) -> bool {
    m.m.iter().all(|v| v.is_finite())
        && float::abs(m.m[3]) <= 1e-6
        && float::abs(m.m[7]) <= 1e-6
        && float::abs(m.m[11]) <= 1e-6
        && float::abs(m.m[15] - 1.0) <= 1e-6
}

/// Extracts a right-handed orthonormal rotation basis `[r0, r1, r2]` and
/// per-axis scale vector `(sx, sy, sz)` from the upper-left 3×3 block of `m`,
/// returning `None` for singular (zero-scale) or sheared columns.
fn extract_rotation_and_scale(m: &Mat4) -> Option<([Vec3; 3], Vec3)> {
    let c0 = Vec3::new(m.m[0], m.m[1], m.m[2]);
    let c1 = Vec3::new(m.m[4], m.m[5], m.m[6]);
    let c2 = Vec3::new(m.m[8], m.m[9], m.m[10]);

    let sx = c0.length();
    let sy = c1.length();
    let mut sz = c2.length();
    if sx <= 1e-12 || sy <= 1e-12 || sz <= 1e-12 {
        return None;
    }

    let r0 = c0 / sx;
    let r1 = c1 / sy;
    let mut r2 = c2 / sz;

    if float::abs(r0.dot(r1)) > 1e-4
        || float::abs(r1.dot(r2)) > 1e-4
        || float::abs(r2.dot(r0)) > 1e-4
    {
        return None;
    }

    if r0.dot(r1.cross(r2)) < 0.0 {
        sz = -sz;
        r2 = -r2;
    }

    Some(([r0, r1, r2], Vec3::new(sx, sy, sz)))
}

/// Converts a right-handed orthonormal 3×3 rotation matrix with columns
/// `(r0, r1, r2)` into a unit quaternion using Shepperd's numerically stable
/// branch selection.
fn rotation_columns_to_quat(r0: Vec3, r1: Vec3, r2: Vec3) -> Quat {
    let (m00, m10, m20) = (r0.x, r0.y, r0.z);
    let (m01, m11, m21) = (r1.x, r1.y, r1.z);
    let (m02, m12, m22) = (r2.x, r2.y, r2.z);

    let trace = m00 + m11 + m22;
    let q = if trace > 0.0 {
        let s = 2.0 * float::sqrt((1.0 + trace).max(0.0));
        Quat::new(0.25 * s, (m21 - m12) / s, (m02 - m20) / s, (m10 - m01) / s)
    } else if m00 > m11 && m00 > m22 {
        let s = 2.0 * float::sqrt((1.0 + m00 - m11 - m22).max(0.0));
        Quat::new((m21 - m12) / s, 0.25 * s, (m01 + m10) / s, (m02 + m20) / s)
    } else if m11 > m22 {
        let s = 2.0 * float::sqrt((1.0 + m11 - m00 - m22).max(0.0));
        Quat::new((m02 - m20) / s, (m01 + m10) / s, 0.25 * s, (m12 + m21) / s)
    } else {
        let s = 2.0 * float::sqrt((1.0 + m22 - m00 - m11).max(0.0));
        Quat::new((m10 - m01) / s, (m02 + m20) / s, (m12 + m21) / s, 0.25 * s)
    };
    q.normalize()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mat4_max_err(a: &Mat4, b: &Mat4) -> f64 {
        a.m.iter()
            .zip(b.m.iter())
            .map(|(x, y)| float::abs(x - y))
            .fold(0.0_f64, f64::max)
    }

    /// `is_affine_finite` accepts clean affine transforms and rejects NaN,
    /// infinity, perspective bottom rows, and non-unit homogeneous entries.
    #[test]
    fn is_affine_finite_validates_entries_and_bottom_row() {
        assert!(is_affine_finite(&Mat4::IDENTITY));
        assert!(is_affine_finite(&Mat4::translation(Vec3::new(
            1.0, -2.0, 3.0
        ))));

        let mut nan_m = Mat4::IDENTITY;
        nan_m.m[0] = f64::NAN;
        assert!(!is_affine_finite(&nan_m));

        let mut inf_m = Mat4::IDENTITY;
        inf_m.m[12] = f64::INFINITY;
        assert!(!is_affine_finite(&inf_m));

        let mut persp = Mat4::IDENTITY;
        persp.m[11] = -1.0;
        assert!(!is_affine_finite(&persp));

        let mut bad_w = Mat4::IDENTITY;
        bad_w.m[15] = 2.0;
        assert!(!is_affine_finite(&bad_w));
    }

    /// `extract_rotation_and_scale` separates orthogonal scale and basis
    /// columns, converts left-handed reflections into right-handed rotations
    /// with negative Z scale, and rejects singular or sheared matrices.
    #[test]
    fn extract_rotation_and_scale_handles_reflections_and_rejects_bad_columns() {
        let reflected = Mat4::scale(Vec3::new(2.0, 3.0, -4.0));
        let ([r0, r1, r2], scale) =
            extract_rotation_and_scale(&reflected).expect("reflection decomposes");
        assert!((scale - Vec3::new(2.0, 3.0, -4.0)).length() < 1e-12);
        assert!(r0.dot(r1.cross(r2)) > 0.999);

        let zero_scale = Mat4::scale(Vec3::new(1.0, 0.0, 1.0));
        assert_eq!(extract_rotation_and_scale(&zero_scale), None);

        let mut sheared = Mat4::IDENTITY;
        sheared.m[4] = 0.25;
        assert_eq!(extract_rotation_and_scale(&sheared), None);
    }

    /// `rotation_columns_to_quat` exercises all four Shepperd branches
    /// (positive trace, dominant `m00`, dominant `m11`, dominant `m22`) plus
    /// oblique rotations and reproduces the original rotation matrix.
    #[test]
    fn rotation_columns_to_quat_covers_all_shepperd_branches() {
        let cases = [
            Quat::IDENTITY,
            Quat::from_axis_angle(Vec3::X, core::f64::consts::PI),
            Quat::from_axis_angle(Vec3::Y, core::f64::consts::PI),
            Quat::from_axis_angle(Vec3::Z, core::f64::consts::PI),
            Quat::from_axis_angle(Vec3::new(1.0, 2.0, -3.0).normalize().unwrap(), 1.37),
            Quat::from_axis_angle(Vec3::new(-2.0, 1.0, 4.0).normalize().unwrap(), 2.95),
        ];
        for q_in in cases {
            let m = Mat4::rotation(q_in);
            let r0 = Vec3::new(m.m[0], m.m[1], m.m[2]);
            let r1 = Vec3::new(m.m[4], m.m[5], m.m[6]);
            let r2 = Vec3::new(m.m[8], m.m[9], m.m[10]);
            let q_out = rotation_columns_to_quat(r0, r1, r2);
            let rebuilt = Mat4::rotation(q_out);
            assert!(
                mat4_max_err(&m, &rebuilt) < 1e-12,
                "rotation mismatch for {q_in:?}: err {}",
                mat4_max_err(&m, &rebuilt)
            );
        }
    }

    /// `decompose_trs` round-trips translations, rotations, non-uniform scales,
    /// and reflections back to the same matrix, while rejecting degenerate,
    /// sheared, perspective, and non-finite inputs.
    #[test]
    fn decompose_trs_round_trips_valid_transforms_and_rejects_invalid() {
        let transforms = [
            Transform::IDENTITY,
            Transform {
                position: Vec3::new(3.5, -1.25, 7.0),
                rotation: Quat::from_axis_angle(
                    Vec3::new(0.3, 0.8, -0.5).normalize().unwrap(),
                    0.9,
                ),
                scale: Vec3::new(0.5, 2.25, 1.4),
            },
            Transform {
                position: Vec3::new(-4.0, 0.0, 2.0),
                rotation: Quat::from_axis_angle(Vec3::Y, core::f64::consts::PI),
                scale: Vec3::new(1.5, 1.5, -1.5),
            },
        ];
        for tf in transforms {
            let mat = tf.to_mat4();
            let got = decompose_trs(&mat).expect("TRS matrix must decompose");
            assert!((got.position - tf.position).length() < 1e-12);
            assert!(
                mat4_max_err(&mat, &got.to_mat4()) < 1e-11,
                "recomposed matrix drift {}",
                mat4_max_err(&mat, &got.to_mat4())
            );
        }

        let mut sheared = Mat4::IDENTITY;
        sheared.m[1] = 0.5;
        assert_eq!(decompose_trs(&sheared), None);
        assert_eq!(decompose_trs(&Mat4::scale(Vec3::ZERO)), None);

        let mut persp = Mat4::IDENTITY;
        persp.m[3] = 0.1;
        assert_eq!(decompose_trs(&persp), None);
    }
}
