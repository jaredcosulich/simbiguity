//! Compact 3×3 column-major matrix algebra for tetrahedral soft bodies.

use simbiguity_math::float::abs;
use simbiguity_math::vec::Vec3;

use crate::vec_inline::{add, cross, dot, scale};

/// A 3×3 matrix stored by its three column vectors `[c0, c1, c2]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Mat3 {
    pub(crate) c0: Vec3,
    pub(crate) c1: Vec3,
    pub(crate) c2: Vec3,
}

impl Mat3 {
    #[inline]
    pub(crate) const fn from_cols(c0: Vec3, c1: Vec3, c2: Vec3) -> Self {
        Self { c0, c1, c2 }
    }

    #[inline(always)]
    pub(crate) fn det(self) -> f64 {
        dot(self.c0, cross(self.c1, self.c2))
    }

    #[inline]
    pub(crate) fn inverse(self) -> Option<Self> {
        let r0 = cross(self.c1, self.c2);
        let r1 = cross(self.c2, self.c0);
        let r2 = cross(self.c0, self.c1);
        let d = dot(self.c0, r0);
        if !d.is_finite() || abs(d) <= 1e-24 {
            return None;
        }
        let inv = 1.0 / d;
        Some(Self {
            c0: Vec3::new(r0.x * inv, r1.x * inv, r2.x * inv),
            c1: Vec3::new(r0.y * inv, r1.y * inv, r2.y * inv),
            c2: Vec3::new(r0.z * inv, r1.z * inv, r2.z * inv),
        })
    }

    #[inline(always)]
    pub(crate) fn mul_vec(self, v: Vec3) -> Vec3 {
        add(
            add(scale(self.c0, v.x), scale(self.c1, v.y)),
            scale(self.c2, v.z),
        )
    }

    #[inline(always)]
    pub(crate) fn mul(self, rhs: Self) -> Self {
        Self {
            c0: self.mul_vec(rhs.c0),
            c1: self.mul_vec(rhs.c1),
            c2: self.mul_vec(rhs.c2),
        }
    }

    #[inline(always)]
    pub(crate) fn frobenius_sq(self) -> f64 {
        dot(self.c0, self.c0) + dot(self.c1, self.c1) + dot(self.c2, self.c2)
    }

    /// Computes symmetric `selfᵀ · self` as `[s00, s11, s22, s01, s02, s12]`.
    #[inline(always)]
    pub(crate) fn transpose_self_mul(self) -> [f64; 6] {
        [
            dot(self.c0, self.c0),
            dot(self.c1, self.c1),
            dot(self.c2, self.c2),
            dot(self.c0, self.c1),
            dot(self.c0, self.c2),
            dot(self.c1, self.c2),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::Mat3;
    use simbiguity_math::vec::Vec3;

    /// Verifies `Mat3::det`, `inverse`, `mul`, `frobenius_sq`, and singular rejection.
    #[test]
    fn mat3_inverse_and_invariants() {
        let m = Mat3::from_cols(
            Vec3::new(2.0, 0.5, -0.25),
            Vec3::new(0.0, 3.0, 0.5),
            Vec3::new(1.0, -0.5, 4.0),
        );
        let inv = m.inverse().expect("non-singular matrix must invert");
        let id = m.mul(inv);
        assert!((id.c0 - Vec3::X).length() < 1e-12);
        assert!((id.c1 - Vec3::Y).length() < 1e-12);
        assert!((id.c2 - Vec3::Z).length() < 1e-12);
        assert!((m.det() * inv.det() - 1.0).abs() < 1e-12);
        assert!(m.frobenius_sq() > 0.0);

        let singular = Mat3::from_cols(Vec3::X, Vec3::X * 2.0, Vec3::Z);
        assert!(singular.inverse().is_none());
    }
}
