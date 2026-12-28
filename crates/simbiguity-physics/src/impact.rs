//! Contact impact records collected during particle collision resolution.

use alloc::vec::Vec;
use simbiguity_math::Vec3;

/// Maximum number of impacts retained per step (the strongest win).
pub const MAX_IMPACTS: usize = 32;

/// Minimum normal impulse (N·s) recorded as an audible impact; smaller
/// impulses are treated as silent resting contact.
pub const IMPACT_THRESHOLD: f64 = 1e-4;

/// Multiple of one-step gravitational drift (`g · dt`) below which closing
/// speed is treated as resting support under gravity rather than a new hit.
/// In zero gravity (`g = 0`) this floor is `0.0`.
pub(crate) const RESTING_GRAVITY_FACTOR: f64 = 1.5;

/// What two bodies met in a recorded [`Impact`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImpactKind {
    /// Two balls collided (`0`).
    BallBall = 0,
    /// A ball struck the floor (`1`).
    BallFloor = 1,
}

/// One contact impact recorded during [`crate::World::step`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Impact {
    /// Normal impulse magnitude, in N·s.
    pub impulse: f64,
    /// Closing speed along the contact normal, in m/s (positive).
    pub speed: f64,
    /// Contact position, in world metres.
    pub position: Vec3,
    /// Whether this was a ball–ball or ball–floor impact.
    pub kind: ImpactKind,
}

/// Records `impact` into a fixed-capacity buffer of at most [`MAX_IMPACTS`]
/// entries, ignoring impulses below [`IMPACT_THRESHOLD`] or non-finite values.
/// When the buffer is full, `impact` replaces the weakest entry if stronger.
pub fn record_impact(impacts: &mut Vec<Impact>, impact: Impact) {
    if !impact.impulse.is_finite()
        || !impact.speed.is_finite()
        || impact.impulse < IMPACT_THRESHOLD
        || impact.speed <= 0.0
    {
        return;
    }
    if impacts.len() < MAX_IMPACTS {
        impacts.push(impact);
        return;
    }
    let mut min_idx = 0;
    let mut min_impulse = impacts[0].impulse;
    for (idx, existing) in impacts.iter().enumerate().skip(1) {
        if existing.impulse < min_impulse {
            min_impulse = existing.impulse;
            min_idx = idx;
        }
    }
    if impact.impulse > min_impulse {
        impacts[min_idx] = impact;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(impulse: f64, speed: f64, kind: ImpactKind) -> Impact {
        Impact {
            impulse,
            speed,
            position: Vec3::ZERO,
            kind,
        }
    }

    /// Ignores impulses below IMPACT_THRESHOLD, zero/negative speed, and non-finite inputs.
    #[test]
    fn record_impact_filters_subthreshold_and_non_finite() {
        let mut buf = Vec::with_capacity(MAX_IMPACTS);
        record_impact(
            &mut buf,
            mk(IMPACT_THRESHOLD * 0.5, 1.0, ImpactKind::BallBall),
        );
        record_impact(&mut buf, mk(1.0, 0.0, ImpactKind::BallBall));
        record_impact(&mut buf, mk(1.0, -2.0, ImpactKind::BallFloor));
        record_impact(&mut buf, mk(f64::NAN, 1.0, ImpactKind::BallBall));
        record_impact(&mut buf, mk(1.0, f64::INFINITY, ImpactKind::BallBall));
        assert!(buf.is_empty());

        record_impact(&mut buf, mk(IMPACT_THRESHOLD, 0.5, ImpactKind::BallFloor));
        assert_eq!(buf.len(), 1);
        assert_eq!(buf[0].kind, ImpactKind::BallFloor);
    }

    /// Retains at most MAX_IMPACTS entries, keeping the strongest impulses when more arrive.
    #[test]
    fn record_impact_keeps_strongest_32() {
        let mut buf = Vec::with_capacity(MAX_IMPACTS);
        for i in 1..=64 {
            record_impact(&mut buf, mk(i as f64 * 0.1, 1.0, ImpactKind::BallBall));
        }
        assert_eq!(buf.len(), MAX_IMPACTS);
        let mut impulses: Vec<f64> = buf.iter().map(|imp| imp.impulse).collect();
        impulses.sort_by(|a, b| a.total_cmp(b));
        assert!((impulses[0] - 3.3).abs() < 1e-12);
        assert!((impulses[MAX_IMPACTS - 1] - 6.4).abs() < 1e-12);
    }
}
