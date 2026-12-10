//! Golden-angle spiral phyllotaxis for leaf arrangement along shoots.
//!
//! Plants place successive leaves around a stem at the golden divergence angle:
//!
//! ```text
//! θ = 360° · (1 − 1/φ) ≈ 137.507764°
//! ```
//!
//! where `φ = (1 + √5) / 2` is the golden ratio. Because `1/φ` is the most
//! poorly approximated irrational number, no two leaves align directly above
//! one another, minimising self-shading along the shoot (Prusinkiewicz &
//! Lindenmayer 1990).

use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_math::{float, Quat, Vec3};

/// Golden ratio `φ = (1 + √5) / 2`.
pub fn golden_ratio() -> f64 {
    0.5 * (1.0 + float::sqrt(5.0))
}

/// Golden divergence angle in degrees: `360° · (1 − 1/φ) ≈ 137.507764°`.
pub fn golden_angle_deg() -> f64 {
    360.0 * (1.0 - 1.0 / golden_ratio())
}

/// Golden divergence angle in radians: `2π · (1 − 1/φ) ≈ 2.399963 rad`.
pub fn golden_angle_rad() -> f64 {
    2.0 * PI * (1.0 - 1.0 / golden_ratio())
}

/// One leaf transform produced by [`arrange_shoot_leaves`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LeafPlacement {
    /// World-space attachment position along the shoot, metres.
    pub position: Vec3,
    /// Unit quaternion orienting the leaf blade (+Z along midrib, +Y normal).
    pub rotation: Quat,
    /// Uniform blade scale factor, metres.
    pub scale: f64,
    /// Azimuth around the shoot axis, radians (steps by [`golden_angle_rad`]).
    pub azimuth_rad: f64,
}

/// Builds a right-handed orthonormal frame `(tangent_u, tangent_v, axis)` around
/// unit shoot direction `axis`.
pub(crate) fn shoot_frame(axis: Vec3) -> (Vec3, Vec3) {
    let helper = if float::abs(axis.y) < 0.9 {
        Vec3::Y
    } else {
        Vec3::X
    };
    let u = axis.cross(helper).normalize().unwrap_or(Vec3::X);
    let v = axis.cross(u).normalize().unwrap_or(Vec3::Z);
    (u, v)
}

/// Builds a unit quaternion rotating local `+Z` to `forward` and local `+Y`
/// toward `up_hint` (falling back cleanly when parallel).
pub(crate) fn quat_from_basis(forward: Vec3, up_hint: Vec3) -> Quat {
    let z = forward.normalize().unwrap_or(Vec3::Z);
    let mut x = up_hint.cross(z);
    if x.length_squared() < 1e-12 {
        let fallback = if float::abs(z.y) < 0.9 {
            Vec3::Y
        } else {
            Vec3::X
        };
        x = fallback.cross(z);
    }
    let x = x.normalize().unwrap_or(Vec3::X);
    let y = z.cross(x);

    // Convert orthonormal rotation matrix [x, y, z] (columns) to unit quaternion.
    let trace = x.x + y.y + z.z;
    let q = if trace > 0.0 {
        let s = 2.0 * float::sqrt(trace + 1.0);
        Quat::new((y.z - z.y) / s, (z.x - x.z) / s, (x.y - y.x) / s, 0.25 * s)
    } else if x.x > y.y && x.x > z.z {
        let s = 2.0 * float::sqrt((1.0 + x.x - y.y - z.z).max(1e-12));
        Quat::new(0.25 * s, (y.x + x.y) / s, (z.x + x.z) / s, (y.z - z.y) / s)
    } else if y.y > z.z {
        let s = 2.0 * float::sqrt((1.0 + y.y - x.x - z.z).max(1e-12));
        Quat::new((y.x + x.y) / s, 0.25 * s, (z.y + y.z) / s, (z.x - x.z) / s)
    } else {
        let s = 2.0 * float::sqrt((1.0 + z.z - x.x - y.y).max(1e-12));
        Quat::new((z.x + x.z) / s, (z.y + y.z) / s, 0.25 * s, (x.y - y.x) / s)
    };
    q.normalize()
}

/// Places `count` leaves spirally along the shoot from `start` to `end` using
/// the golden divergence angle [`golden_angle_rad`].
///
/// `phase_rad` sets the starting azimuth of node 0; consecutive leaves advance
/// by exact `golden_angle_rad()`. `leaf_size` is the nominal blade length in
/// metres, `petiole_angle_rad` tilts each blade outward from the shoot axis.
pub fn arrange_shoot_leaves(
    start: Vec3,
    end: Vec3,
    branch_radius: f64,
    count: u32,
    phase_rad: f64,
    leaf_size: f64,
    petiole_angle_rad: f64,
) -> Vec<LeafPlacement> {
    let mut out = Vec::with_capacity(count as usize);
    if count == 0 || leaf_size <= 0.0 {
        return out;
    }
    let delta = end - start;
    let Some(axis) = delta.normalize() else {
        return out;
    };
    let (u, v) = shoot_frame(axis);
    let step = golden_angle_rad();
    let (sin_p, cos_p) = float::sin_cos(petiole_angle_rad);

    for i in 0..count {
        let t = (f64::from(i) + 0.5) / f64::from(count);
        let azimuth = phase_rad + f64::from(i) * step;
        let (sa, ca) = float::sin_cos(azimuth);
        let radial = u * ca + v * sa;
        // Blade midrib points outward from the shoot at the petiole angle.
        let forward = (axis * cos_p + radial * sin_p)
            .normalize()
            .unwrap_or(radial);
        // Orient blade face mostly skyward while respecting shoot roll.
        let up_hint = (Vec3::Y * 0.7 + radial * 0.3)
            .normalize()
            .unwrap_or(Vec3::Y);
        let rotation = quat_from_basis(forward, up_hint);
        // Leaves taper gently near the shoot tip.
        let scale = leaf_size * (0.85 + 0.30 * (1.0 - float::abs(t - 0.55)));
        let position = start + delta * t + radial * (branch_radius + scale * 0.12);
        out.push(LeafPlacement {
            position,
            rotation,
            scale,
            azimuth_rad: azimuth,
        });
    }
    out
}
