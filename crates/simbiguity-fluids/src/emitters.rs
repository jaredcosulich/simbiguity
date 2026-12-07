//! Where water comes from and where it goes: taps, drains and splashes.
//!
//! A liquid simulation keeps its water as particles (see [`crate::flip`]),
//! so a source *adds* particles and a sink *removes* them:
//!
//! * A [`Tap`] pours water in at a steady **volume flow rate** `Q` (m³/s).
//!   Each step it owes `Q·dt` of water; it places one particle for every
//!   particle-volume of that debt and carries the remainder to the next
//!   step, so over time the delivered volume is exactly `Q·t`.
//! * A [`Drain`] is a box that swallows any particle that enters it: a
//!   plughole, an overflow, the floor under a leaking tank.
//! * A [`Splash`] is a one-off push: a pebble hitting the surface, a hand
//!   slapping the water. It sets the velocity of the water within a
//!   radius, and the pressure solve then spreads that push into waves.
//!
//! Solid obstacles are the grid's solid cells ([`crate::Grid::add_solid_box`]),
//! the same ones the smoke solver uses.

use crate::error::{positive, FluidError};

/// A steady source of water: a tap, a hose, a spring.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tap {
    /// The middle of the spout, metres.
    pub centre: [f64; 3],
    /// The spout's half-width, metres: water appears in a square (2D: a
    /// line) this far either side of `centre`, across the axes the flow
    /// does not point along.
    pub radius: f64,
    /// The speed and direction water leaves the spout, m/s.
    pub velocity: [f64; 3],
    /// Volume poured per second, m³/s. (A kitchen tap runs at about
    /// 0.1–0.2 litres per second, 1–2 × 10⁻⁴ m³/s. In a 2D simulation one
    /// cell deep, this is per that depth.)
    pub rate: f64,
}

impl Tap {
    /// Checks that the tap is usable: finite position and velocity, a
    /// positive radius and a non-negative rate.
    pub fn validate(&self) -> Result<(), FluidError> {
        positive(self.radius, "tap radius")?;
        if !(self.rate.is_finite() && self.rate >= 0.0) {
            return Err(FluidError::InvalidParameter("tap rate"));
        }
        if !self
            .centre
            .iter()
            .chain(&self.velocity)
            .all(|v| v.is_finite())
        {
            return Err(FluidError::InvalidParameter("tap position or velocity"));
        }
        Ok(())
    }
}

/// A box that removes any water that enters it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drain {
    /// The low corner, metres.
    pub lo: [f64; 3],
    /// The high corner, metres.
    pub hi: [f64; 3],
}

impl Drain {
    /// Whether point `p` is inside the drain.
    pub fn contains(&self, p: [f64; 3]) -> bool {
        (0..3).all(|a| p[a] >= self.lo[a] && p[a] <= self.hi[a])
    }
}

/// A one-off push on the water within `radius` of `centre`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Splash {
    /// Where it hits, metres.
    pub centre: [f64; 3],
    /// How far it reaches, metres.
    pub radius: f64,
    /// The velocity it gives the water at the very centre, m/s; the push
    /// fades smoothly to nothing at `radius`.
    pub velocity: [f64; 3],
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A drain is a closed box: points on its edge count as inside, points
    /// just past it do not.
    #[test]
    fn a_drain_contains_its_own_edges() {
        let d = Drain {
            lo: [0.0, 0.0, 0.0],
            hi: [1.0, 0.5, 1.0],
        };
        assert!(d.contains([1.0, 0.5, 0.0]));
        assert!(!d.contains([1.0, 0.500_001, 0.0]));
    }

    /// A tap needs a real spout and cannot run backwards: a negative flow
    /// rate or a zero-width spout is refused with the reason named.
    #[test]
    fn a_tap_refuses_a_negative_rate_or_no_spout() {
        let ok = Tap {
            centre: [0.1, 0.5, 0.0],
            radius: 0.02,
            velocity: [0.0, -1.0, 0.0],
            rate: 1e-4,
        };
        assert!(ok.validate().is_ok());
        let backwards = Tap { rate: -1.0, ..ok };
        assert_eq!(
            backwards.validate(),
            Err(FluidError::InvalidParameter("tap rate"))
        );
        let no_spout = Tap { radius: 0.0, ..ok };
        assert_eq!(
            no_spout.validate(),
            Err(FluidError::InvalidParameter("tap radius"))
        );
    }
}
