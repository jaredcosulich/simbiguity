//! A cam's shape. A cam is a wheel whose edge is not round: as it turns,
//! a follower resting on its edge is lifted and let down again. Music
//! boxes, engine valves and the bit of a lock's key are all cams. The
//! shape is a table of lifts round one turn ([`CamProfile`]); the
//! coupling that makes the follower ride it is
//! [`crate::mechanisms::Coupling::cam`].

use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_math::float::floor;

use crate::error::PhysicsError;

/// A cam's shape: how far it lifts its follower (metres) at each angle,
/// sampled at equal steps round one full turn and joined by straight
/// lines. `lifts[0]` is the lift at angle 0, `lifts[k]` at `k·2π/n`.
#[derive(Debug, Clone, PartialEq)]
pub struct CamProfile {
    lifts: Vec<f64>,
}

impl CamProfile {
    /// A profile from at least two finite lifts.
    pub fn new(lifts: Vec<f64>) -> Result<CamProfile, PhysicsError> {
        if lifts.len() < 2 || lifts.iter().any(|l| !l.is_finite()) {
            return Err(PhysicsError::InvalidParameter);
        }
        Ok(CamProfile { lifts })
    }

    /// The samples, one per `2π/n` of turn.
    pub fn lifts(&self) -> &[f64] {
        &self.lifts
    }

    /// Which segment angle `theta` falls in, and how far along it (0…1).
    fn segment(&self, theta: f64) -> (usize, usize, f64) {
        let n = self.lifts.len();
        let turns = theta / TAU;
        let t = (turns - floor(turns)) * n as f64;
        let i = (t as usize).min(n - 1);
        (i, (i + 1) % n, t - i as f64)
    }

    /// The lift (m) at angle `theta` (rad, any number of turns).
    pub fn lift(&self, theta: f64) -> f64 {
        let (i, j, f) = self.segment(theta);
        self.lifts[i] + f * (self.lifts[j] - self.lifts[i])
    }

    /// How fast the lift grows with angle there (m/rad): the cam's
    /// *pressure* on its follower.
    pub fn slope(&self, theta: f64) -> f64 {
        let (i, j, _) = self.segment(theta);
        (self.lifts[j] - self.lifts[i]) * self.lifts.len() as f64 / TAU
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f64::consts::PI;

    /// A two-sample cam that rises 1 cm over half a turn and falls back
    /// over the other half lifts 5 mm a quarter-turn in, and presses with
    /// slope 0.01 m / π rad.
    #[test]
    fn cam_profile_interpolates_between_samples() {
        let cam = CamProfile::new(alloc::vec![0.0, 0.01]).unwrap();
        assert!((cam.lift(0.5 * PI) - 0.005).abs() < 1e-12);
        assert!((cam.slope(0.5 * PI) - 0.01 / PI).abs() < 1e-12);
        assert!((cam.lift(1.5 * PI) - 0.005).abs() < 1e-12);
        assert!((cam.lift(TAU + 0.5 * PI) - 0.005).abs() < 1e-12);
    }

    /// A cam turned backwards past zero reads the end of its table: −¼
    /// turn is the same place as ¾ turn.
    #[test]
    fn a_cam_turned_backwards_wraps_round() {
        let cam = CamProfile::new(alloc::vec![0.0, 0.01, 0.02, 0.03]).unwrap();
        assert!((cam.lift(-0.5 * PI) - cam.lift(1.5 * PI)).abs() < 1e-15);
    }

    /// A cam needs at least two finite samples to have a shape.
    #[test]
    fn a_cam_profile_refuses_too_few_or_bad_samples() {
        assert!(CamProfile::new(alloc::vec![0.0]).is_err());
        assert!(CamProfile::new(alloc::vec![0.0, f64::NAN]).is_err());
    }
}
