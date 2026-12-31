//! Inline component-wise vector and quaternion arithmetic for hot rigid-body
//! solver loops.
//!
//! `simbiguity-math` compiles without cross-crate `#[inline]` in dev/test
//! builds (where LTO is off), turning every `Vec3` operator and `Quat::rotate`
//! inside the 48-sweep contact solver into an out-of-line indirect call. These
//! helpers reproduce the exact IEEE-754 expression order of `simbiguity-math`
//! inline so solver sweeps stay bit-identical and fast.

#[cfg(not(target_arch = "wasm32"))]
use simbiguity_math::F64x2;
use simbiguity_math::{Quat, Vec3};

/// Two 3D vectors packed into `F64x2` SIMD lanes `(lane0, lane1)`.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy)]
pub(crate) struct Vec3x2 {
    pub(crate) x: F64x2,
    pub(crate) y: F64x2,
    pub(crate) z: F64x2,
}

#[cfg(not(target_arch = "wasm32"))]
impl Vec3x2 {
    #[inline(always)]
    pub(crate) fn new(a: Vec3, b: Vec3) -> Self {
        Self {
            x: F64x2::new(a.x, b.x),
            y: F64x2::new(a.y, b.y),
            z: F64x2::new(a.z, b.z),
        }
    }

    #[inline(always)]
    pub(crate) fn unpack(self) -> (Vec3, Vec3) {
        let [x0, x1] = self.x.to_array();
        let [y0, y1] = self.y.to_array();
        let [z0, z1] = self.z.to_array();
        (Vec3::new(x0, y0, z0), Vec3::new(x1, y1, z1))
    }

    #[inline(always)]
    pub(crate) fn add(self, o: Self) -> Self {
        Self {
            x: self.x + o.x,
            y: self.y + o.y,
            z: self.z + o.z,
        }
    }

    #[inline(always)]
    pub(crate) fn scale(self, s: F64x2) -> Self {
        Self {
            x: self.x * s,
            y: self.y * s,
            z: self.z * s,
        }
    }

    #[inline(always)]
    pub(crate) fn dot(self, o: Self) -> F64x2 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    #[inline(always)]
    pub(crate) fn cross(self, o: Self) -> Self {
        Self {
            x: self.y * o.z - self.z * o.y,
            y: self.z * o.x - self.x * o.z,
            z: self.x * o.y - self.y * o.x,
        }
    }
}

/// Packs two unit quaternions into `[w, x, y, z]` `F64x2` lanes.
#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
pub(crate) fn pack_quats(q0: Quat, q1: Quat) -> [F64x2; 4] {
    [
        F64x2::new(q0.w, q1.w),
        F64x2::new(q0.x, q1.x),
        F64x2::new(q0.y, q1.y),
        F64x2::new(q0.z, q1.z),
    ]
}

/// Unpacks `[w, x, y, z]` `F64x2` lanes into two quaternions.
#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
pub(crate) fn unpack_quats(q: [F64x2; 4]) -> (Quat, Quat) {
    let ([w0, w1], [x0, x1], [y0, y1], [z0, z1]) = (
        q[0].to_array(),
        q[1].to_array(),
        q[2].to_array(),
        q[3].to_array(),
    );
    (Quat::new(w0, x0, y0, z0), Quat::new(w1, x1, y1, z1))
}

/// Rotates `v` by `q.conjugate()` for two quaternions packed in `F64x2` lanes.
#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
pub(crate) fn quat_conj_rotate_x2(q: [F64x2; 4], v: Vec3x2) -> Vec3x2 {
    let zero = F64x2::splat(0.0);
    let u = Vec3x2 {
        x: zero - q[1],
        y: zero - q[2],
        z: zero - q[3],
    };
    let t = u.cross(v).scale(F64x2::splat(2.0));
    v.add(t.scale(q[0])).add(u.cross(t))
}

/// Advances two unit quaternions in `F64x2` lanes by world angular velocity `w`.
#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
pub(crate) fn integrate_orientation_x2(q: &mut [F64x2; 4], w: Vec3x2, half_h: F64x2) {
    let [cw, cx, cy, cz] = *q;
    let dq_w = F64x2::splat(0.0) - w.x * cx - w.y * cy - w.z * cz;
    let dq_x = w.x * cw + w.y * cz - w.z * cy;
    let dq_y = w.y * cw + w.z * cx - w.x * cz;
    let dq_z = w.z * cw + w.x * cy - w.y * cx;
    let (nw, nx, ny, nz) = (
        cw + dq_w * half_h,
        cx + dq_x * half_h,
        cy + dq_y * half_h,
        cz + dq_z * half_h,
    );
    let len = (nw * nw + nx * nx + ny * ny + nz * nz).sqrt();
    let inv = F64x2::splat(1.0) / len;
    let ok = len.gt(F64x2::splat(0.0));
    q[0] = F64x2::select(ok, nw * inv, F64x2::splat(1.0));
    q[1] = F64x2::select(ok, nx * inv, F64x2::splat(0.0));
    q[2] = F64x2::select(ok, ny * inv, F64x2::splat(0.0));
    q[3] = F64x2::select(ok, nz * inv, F64x2::splat(0.0));
}

/// Component-wise vector addition matching `Vec3 + Vec3`.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn add(a: Vec3, b: Vec3) -> Vec3 {
    #[cfg(target_arch = "wasm32")]
    {
        a + b
    }
    #[cfg(not(target_arch = "wasm32"))]
    Vec3 {
        x: a.x + b.x,
        y: a.y + b.y,
        z: a.z + b.z,
    }
}

/// Component-wise vector subtraction matching `Vec3 - Vec3`.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn sub(a: Vec3, b: Vec3) -> Vec3 {
    #[cfg(target_arch = "wasm32")]
    {
        a - b
    }
    #[cfg(not(target_arch = "wasm32"))]
    Vec3 {
        x: a.x - b.x,
        y: a.y - b.y,
        z: a.z - b.z,
    }
}

/// Scalar multiplication matching `Vec3 * f64`.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn scale(v: Vec3, s: f64) -> Vec3 {
    #[cfg(target_arch = "wasm32")]
    {
        v * s
    }
    #[cfg(not(target_arch = "wasm32"))]
    Vec3 {
        x: v.x * s,
        y: v.y * s,
        z: v.z * s,
    }
}

/// Dot product matching `Vec3::dot` (`0.0 + a.x*b.x + a.y*b.y + a.z*b.z`).
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn dot(a: Vec3, b: Vec3) -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        a.dot(b)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        0.0 + a.x * b.x + a.y * b.y + a.z * b.z
    }
}

/// Cross product matching `Vec3::cross`.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn cross(a: Vec3, b: Vec3) -> Vec3 {
    #[cfg(target_arch = "wasm32")]
    {
        a.cross(b)
    }
    #[cfg(not(target_arch = "wasm32"))]
    Vec3 {
        x: a.y * b.z - a.z * b.y,
        y: a.z * b.x - a.x * b.z,
        z: a.x * b.y - a.y * b.x,
    }
}

/// Rotates `v` by unit quaternion `q`, matching `Quat::rotate` bit-for-bit.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn quat_rotate(q: Quat, v: Vec3) -> Vec3 {
    #[cfg(target_arch = "wasm32")]
    {
        q.rotate(v)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let u = Vec3 {
            x: q.x,
            y: q.y,
            z: q.z,
        };
        let t = scale(cross(u, v), 2.0);
        add(add(v, scale(t, q.w)), cross(u, t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_vec_bits_eq(a: Vec3, b: Vec3) {
        assert_eq!(a.x.to_bits(), b.x.to_bits());
        assert_eq!(a.y.to_bits(), b.y.to_bits());
        assert_eq!(a.z.to_bits(), b.z.to_bits());
    }

    /// Verifies inline `add`, `sub`, `scale`, `dot`, and `cross` are
    /// bit-identical to `simbiguity_math::Vec3` across zero, negative, and
    /// arbitrary vectors.
    #[test]
    fn inline_vec3_ops_are_bit_identical_to_simbiguity_math() {
        let samples = [
            Vec3::ZERO,
            Vec3::new(-0.0, 0.0, -0.0),
            Vec3::new(1.5, -2.25, 3.75),
            Vec3::new(-0.125, 4.1, -9.81),
        ];
        for &a in &samples {
            for &b in &samples {
                assert_vec_bits_eq(add(a, b), a + b);
                assert_vec_bits_eq(sub(a, b), a - b);
                assert_vec_bits_eq(cross(a, b), a.cross(b));
                assert_eq!(dot(a, b).to_bits(), a.dot(b).to_bits());
            }
            for s in [0.0, -1.0, 0.5, 2.75] {
                assert_vec_bits_eq(scale(a, s), a * s);
            }
        }
    }

    /// Verifies inline `quat_rotate` is bit-identical to `Quat::rotate` for
    /// identity, axis-aligned, and arbitrary tilted unit quaternions.
    #[test]
    fn inline_quat_rotate_is_bit_identical_to_simbiguity_math() {
        let quats = [
            Quat::IDENTITY,
            Quat::from_axis_angle(Vec3::Y, 1.2345),
            Quat::from_axis_angle(Vec3::new(1.0, -2.0, 3.0), 2.1),
        ];
        let vecs = [
            Vec3::ZERO,
            Vec3::X,
            Vec3::new(0.03, -0.0015, 0.01),
            Vec3::new(-4.43, 1.2, -0.7),
        ];
        for &q in &quats {
            for &v in &vecs {
                assert_vec_bits_eq(quat_rotate(q, v), q.rotate(v));
            }
        }
    }
}
