//! Screen-sized rest highlights for small movable props in the Hands demo.
//!
//! Thin or tiny grabbable bodies (such as the 6 mm grab pin) shrink to one
//! or two pixels at the default room camera. Placing a translucent halo
//! scaled to a fixed minimum angular size keeps them easy to spot at rest
//! while leaving their physics collider untouched.

use simbiguity_math::{Mat4, Vec3};
use simbiguity_physics::joints::JointKind;
use simbiguity_render::Material;

use super::Hands;

/// Minimum screen-space diameter (in pixels on a [`REF_VIEWPORT_HEIGHT`]
/// canvas) of the rest highlight around small movable objects.
pub(super) const MIN_HIGHLIGHT_PX: f64 = 12.0;

/// Reference canvas height (16:10 at 960 px wide) used to convert
/// [`MIN_HIGHLIGHT_PX`] into a zoom-invariant angular radius.
pub(super) const REF_VIEWPORT_HEIGHT: f64 = 600.0;

/// Luminous translucent halo for small grabbable objects at rest.
pub(super) fn rest_highlight_material() -> Material {
    Material::emissive([0.35, 0.90, 1.0], 0.35, 1.1).with_alpha(0.45)
}

/// Minimum world-space halo radius at camera-space `depth` so the highlight
/// spans at least [`MIN_HIGHLIGHT_PX`] pixels on a [`REF_VIEWPORT_HEIGHT`]
/// viewport with vertical field of view `fov_y`.
pub(super) fn highlight_min_radius(depth: f64, fov_y: f64) -> f64 {
    if !depth.is_finite() || depth <= 0.0 || !fov_y.is_finite() || fov_y <= 0.0 {
        return 0.0;
    }
    depth * simbiguity_math::float::tan(fov_y * 0.5) * (MIN_HIGHLIGHT_PX / REF_VIEWPORT_HEIGHT)
}

/// World-space ellipsoid semi-axes for a body's rest highlight, or `None`
/// when the body is already large enough on screen (median half-extent at
/// least `min_radius`).
pub(super) fn rest_highlight_scale(half_extents: Vec3, min_radius: f64) -> Option<Vec3> {
    if !min_radius.is_finite() || min_radius <= 0.0 {
        return None;
    }
    let mut dims = [half_extents.x, half_extents.y, half_extents.z];
    dims.sort_by(f64::total_cmp);
    if dims[1] >= min_radius {
        return None;
    }
    let expand = |axis: f64| {
        if axis < min_radius {
            min_radius
        } else {
            axis + 0.25 * min_radius
        }
    };
    Some(Vec3::new(
        expand(half_extents.x),
        expand(half_extents.y),
        expand(half_extents.z),
    ))
}

impl Hands {
    /// Adds a screen-sized translucent halo around each small movable
    /// object at rest so thin or tiny grabbable props (such as the 6 mm
    /// pin) stay clearly visible at any zoom. Held objects are skipped
    /// because the grip marker covers them.
    pub(super) fn place_rest_highlights(&mut self) {
        let held = self.world.hands[0].grip.map(|g| g.body.index());
        let view = self.camera.view();
        let ball = self.meshes.ball;
        let mat = rest_highlight_material();

        for (i, body) in self.world.bodies.iter().enumerate() {
            if body.kinematic || held == Some(i) {
                continue;
            }
            let welded_part = self
                .world
                .joints
                .iter()
                .any(|j| j.kind == JointKind::Fixed && j.b.index() == i);
            if welded_part {
                continue;
            }
            let depth = -view.transform_point(body.position).z;
            if depth <= self.camera.near {
                continue;
            }
            let min_radius = highlight_min_radius(depth, self.camera.fov_y);
            let Some(scale) = rest_highlight_scale(body.shape.half_extents(), min_radius) else {
                continue;
            };
            let xform = Mat4::translation(body.position)
                * Mat4::rotation(body.orientation)
                * Mat4::scale(scale);
            self.scene.add_node(ball, xform, mat);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hands::{MARBLE, PIN};
    use alloc::vec::Vec;

    /// `highlight_min_radius` scales linearly with camera depth and returns
    /// zero for non-positive or non-finite inputs.
    #[test]
    fn highlight_min_radius_scales_with_depth_and_guards_invalid_inputs() {
        let fov = 45f64.to_radians();
        let r1 = highlight_min_radius(2.0, fov);
        let r2 = highlight_min_radius(4.0, fov);
        assert!(r1 > 0.0);
        assert!((r2 - 2.0 * r1).abs() < 1e-12);
        assert_eq!(highlight_min_radius(0.0, fov), 0.0);
        assert_eq!(highlight_min_radius(-1.0, fov), 0.0);
        assert_eq!(highlight_min_radius(f64::NAN, fov), 0.0);
        assert_eq!(highlight_min_radius(2.0, 0.0), 0.0);
    }

    /// `rest_highlight_scale` expands thin axes to `min_radius`, adds a
    /// gentle margin to long axes, and skips bodies already wide enough.
    #[test]
    fn rest_highlight_scale_expands_small_bodies_and_skips_large_ones() {
        let pin_half = Vec3::new(0.003, 0.05, 0.003);
        let s = rest_highlight_scale(pin_half, 0.03).expect("pin needs halo");
        assert!((s.x - 0.03).abs() < 1e-12);
        assert!((s.z - 0.03).abs() < 1e-12);
        assert!((s.y - (0.05 + 0.25 * 0.03)).abs() < 1e-12);

        let book_half = Vec3::new(0.1, 0.02, 0.14);
        assert_eq!(rest_highlight_scale(book_half, 0.03), None);
        assert_eq!(rest_highlight_scale(pin_half, 0.0), None);
        assert_eq!(rest_highlight_scale(pin_half, f64::NAN), None);
    }

    /// At rest, the pin and marble receive rest highlights while large
    /// bodies, welded puzzle-box walls, and kinematic bodies do not.
    #[test]
    fn place_rest_highlights_marks_only_small_free_movable_bodies() {
        let h = Hands::new().expect("room");
        let mat = rest_highlight_material();
        let centres: Vec<Vec3> = h
            .scene()
            .nodes
            .iter()
            .filter(|n| n.material == mat)
            .map(|n| n.transform.transform_point(Vec3::ZERO))
            .collect();
        assert_eq!(
            centres.len(),
            2,
            "expected halos only on pin and marble, got {centres:?}"
        );
        let pin_pos = h.world().bodies[PIN].position;
        let marble_pos = h.world().bodies[MARBLE].position;
        assert!(centres.iter().any(|&c| (c - pin_pos).length() < 1e-9));
        assert!(centres.iter().any(|&c| (c - marble_pos).length() < 1e-9));
    }
}
