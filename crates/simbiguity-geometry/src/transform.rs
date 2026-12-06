//! Placing a shape in the world: position, rotation and scale.
//!
//! A mesh is built once around its own origin. To put it somewhere, scale
//! it first, then rotate it, then move it: `world = T · R · S · local`.
//! Doing it in that order means "scale" always means "along the mesh's own
//! axes", whatever way it ends up facing.

use simbiguity_math::{Mat4, Quat, Vec3};

use crate::component_mul as mul;

/// Position, rotation and scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    /// Where the mesh's origin ends up, in metres.
    pub position: Vec3,
    /// Which way it faces (a unit quaternion).
    pub rotation: Quat,
    /// Stretch along the mesh's own x, y and z (1 = unchanged).
    pub scale: Vec3,
}

impl Default for Transform {
    fn default() -> Transform {
        Transform::IDENTITY
    }
}

impl Transform {
    /// Leaves everything where it is.
    pub const IDENTITY: Transform = Transform {
        position: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::new(1.0, 1.0, 1.0),
    };

    /// Just a move.
    pub fn from_position(position: Vec3) -> Transform {
        Transform {
            position,
            ..Transform::IDENTITY
        }
    }

    /// The same transform as one 4×4 matrix, `T · R · S`.
    pub fn to_mat4(&self) -> Mat4 {
        Mat4::translation(self.position) * Mat4::rotation(self.rotation) * Mat4::scale(self.scale)
    }

    /// Where a point of the mesh ends up.
    pub fn transform_point(&self, p: Vec3) -> Vec3 {
        self.position + self.rotation.rotate(mul(p, self.scale))
    }

    /// Where a direction along the surface (a tangent) ends up, unit length.
    pub fn transform_direction(&self, d: Vec3) -> Vec3 {
        let v = self.rotation.rotate(mul(d, self.scale));
        v.normalize().unwrap_or(v)
    }

    /// Where a surface normal ends up, unit length. A normal is not a
    /// direction along the surface: squash a ball flat and its normals turn
    /// *toward* the squashed axis. So normals are divided by the scale (the
    /// inverse-transpose rule), not multiplied.
    pub fn transform_normal(&self, n: Vec3) -> Vec3 {
        let inv = Vec3::new(n.x / self.scale.x, n.y / self.scale.y, n.z / self.scale.z);
        let v = self.rotation.rotate(inv);
        v.normalize().unwrap_or(v)
    }

    /// `true` when the scale mirrors the mesh (an odd number of negative
    /// axes), which turns counter-clockwise triangles clockwise.
    pub fn mirrors(&self) -> bool {
        self.scale.x * self.scale.y * self.scale.z < 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-12
    }

    /// Scale 2× in x, turn a quarter-turn about y, then move up 1 m: the
    /// point (1, 0, 0) becomes (2, 0, 0), then (0, 0, −2) (a quarter-turn
    /// about +y takes +x to −z), then (0, 1, −2). Scale first, move last.
    #[test]
    fn scale_then_rotate_then_move() {
        let t = Transform {
            position: Vec3::new(0.0, 1.0, 0.0),
            rotation: Quat::from_axis_angle(Vec3::Y, core::f64::consts::FRAC_PI_2),
            scale: Vec3::new(2.0, 1.0, 1.0),
        };
        let p = t.transform_point(Vec3::X);
        assert!(close(p, Vec3::new(0.0, 1.0, -2.0)), "{p:?}");
        // The 4×4 matrix form agrees.
        assert!(close(t.to_mat4().transform_point(Vec3::X), p));
    }

    /// The identity transform (also the default) leaves points alone.
    #[test]
    fn identity_changes_nothing() {
        let p = Vec3::new(1.5, -2.0, 3.25);
        assert_eq!(Transform::default().transform_point(p), p);
        assert_eq!(Transform::from_position(Vec3::X).transform_point(p).x, 2.5);
    }

    /// Squash a 45° slope (normal (1, 1, 0)/√2) to half its height: the
    /// surface becomes shallower, so its normal must turn toward +y.
    /// Multiplying by the scale would wrongly turn it toward +x; dividing
    /// (the inverse-transpose rule) gives (1, 2, 0)/√5, perpendicular to
    /// the squashed surface.
    #[test]
    fn normals_use_the_inverse_transpose() {
        let t = Transform {
            scale: Vec3::new(1.0, 0.5, 1.0),
            ..Transform::IDENTITY
        };
        let n = t.transform_normal(Vec3::new(1.0, 1.0, 0.0));
        let expected = Vec3::new(1.0, 2.0, 0.0).normalize().unwrap();
        assert!(close(n, expected), "{n:?}");
        // The surface direction (1, −1, 0) squashes to (1, −0.5, 0): still
        // perpendicular to the new normal.
        let along = t.transform_direction(Vec3::new(1.0, -1.0, 0.0));
        assert!(along.dot(n).abs() < 1e-12);
        assert!((along.length() - 1.0).abs() < 1e-12);
    }

    /// One or three negative scale axes mirror the shape; two do not (two
    /// mirrors make a rotation).
    #[test]
    fn an_odd_number_of_negative_axes_mirrors() {
        let with = |x, y, z| Transform {
            scale: Vec3::new(x, y, z),
            ..Transform::IDENTITY
        };
        assert!(with(-1.0, 1.0, 1.0).mirrors());
        assert!(!with(-1.0, -1.0, 1.0).mirrors());
        assert!(with(-1.0, -1.0, -1.0).mirrors());
        assert!(!Transform::IDENTITY.mirrors());
    }
}
