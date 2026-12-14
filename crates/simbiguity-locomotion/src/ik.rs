//! Analytical two-link leg inverse kinematics (IK) in the sagittal plane.
//!
//! Converts a hip position and foot target into upper-leg (hip/shoulder) and
//! lower-leg (knee/hock) joint angles suitable for direct character skinning.

use core::f64::consts::PI;

use simbiguity_math::float::{abs, acos, atan2, clamp_f64, cos, sin, sqrt};
use simbiguity_math::Vec2;

/// Which side of the hip-to-foot line the middle joint (knee/hock) bends toward.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KneeBend {
    /// Knee bends forward (`+x` in the sagittal plane), as in a human leg.
    Forward,
    /// Joint bends backward (`-x` in the sagittal plane), as in a digitigrade hock.
    Backward,
}

/// Two-link joint angles in the leg's sagittal plane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TwoLinkAngles {
    /// Angle of the upper segment from straight-down vertical (radians; positive = forward).
    pub hip_rad: f64,
    /// Flexion angle at the knee/hock joint (radians; `0` = fully straight, positive = bent).
    pub knee_rad: f64,
}

/// Solved 2D sagittal-plane pose of a two-link leg.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TwoLinkPose {
    /// Hip/shoulder joint coordinates `(x = forward, y = up)`.
    pub hip: Vec2,
    /// Knee/hock joint coordinates `(x = forward, y = up)`.
    pub knee: Vec2,
    /// Achieved foot coordinates `(x = forward, y = up)`.
    pub foot: Vec2,
    /// Solved hip and knee angles.
    pub angles: TwoLinkAngles,
}

/// Solves analytical two-link inverse kinematics in the sagittal plane
/// (`x` = forward along heading, `y` = vertical up).
///
/// If `target` is farther than `upper_len + lower_len` (or closer than
/// `|upper_len - lower_len|`), the reach distance is clamped just inside the
/// workspace boundary so joint angles remain finite and smooth.
pub fn solve_two_link_ik(
    hip: Vec2,
    target: Vec2,
    upper_len: f64,
    lower_len: f64,
    bend: KneeBend,
) -> TwoLinkPose {
    let l1 = upper_len.max(1e-4);
    let l2 = lower_len.max(1e-4);
    let dx = target.x - hip.x;
    let dy = target.y - hip.y;
    let raw_dist = sqrt(dx * dx + dy * dy);
    let min_reach = abs(l1 - l2) + 1e-4;
    let max_reach = (l1 + l2 - 1e-4).max(min_reach);
    let dist = clamp_f64(raw_dist, min_reach, max_reach);

    // Angle of the hip->target ray measured from straight-down (0, -1), positive forward (+x).
    let base = if raw_dist > 1e-9 { atan2(dx, -dy) } else { 0.0 };

    let cos_alpha = clamp_f64(
        (l1 * l1 + dist * dist - l2 * l2) / (2.0 * l1 * dist),
        -1.0,
        1.0,
    );
    let alpha = acos(cos_alpha);

    let cos_gamma = clamp_f64(
        (l1 * l1 + l2 * l2 - dist * dist) / (2.0 * l1 * l2),
        -1.0,
        1.0,
    );
    let knee_rad = PI - acos(cos_gamma);

    let (hip_rad, shin_rad) = match bend {
        KneeBend::Forward => (base + alpha, base + alpha - knee_rad),
        KneeBend::Backward => (base - alpha, base - alpha + knee_rad),
    };

    let knee = Vec2::new(hip.x + l1 * sin(hip_rad), hip.y - l1 * cos(hip_rad));
    let foot = Vec2::new(knee.x + l2 * sin(shin_rad), knee.y - l2 * cos(shin_rad));

    TwoLinkPose {
        hip,
        knee,
        foot,
        angles: TwoLinkAngles { hip_rad, knee_rad },
    }
}

/// Forward kinematics companion to [`solve_two_link_ik`]: returns `(knee, foot)`
/// in the sagittal plane for given joint `angles`.
pub fn solve_two_link_fk(
    hip: Vec2,
    upper_len: f64,
    lower_len: f64,
    angles: TwoLinkAngles,
    bend: KneeBend,
) -> (Vec2, Vec2) {
    let knee = Vec2::new(
        hip.x + upper_len * sin(angles.hip_rad),
        hip.y - upper_len * cos(angles.hip_rad),
    );
    let shin_rad = match bend {
        KneeBend::Forward => angles.hip_rad - angles.knee_rad,
        KneeBend::Backward => angles.hip_rad + angles.knee_rad,
    };
    let foot = Vec2::new(
        knee.x + lower_len * sin(shin_rad),
        knee.y - lower_len * cos(shin_rad),
    );
    (knee, foot)
}
