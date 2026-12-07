//! The counterweighted lever: a beam on a pivot with weights along it.
//!
//! A lever balances when the moments about its pivot cancel,
//! `Σ mᵢ·g·xᵢ = 0` ([`moment_about_pivot`]): a light weight far out
//! balances a heavy one close in. Old houses are full of them: sash
//! windows, well sweeps, the counterweight that holds a trapdoor open.
//! [`counterweighted_lever`] builds one as a single rigid body (centre of
//! mass `Σ mᵢ·xᵢ / M`, inertia by the parallel-axis theorem) to hang on a
//! hinge.

use simbiguity_math::Vec3;

use crate::error::PhysicsError;
use crate::rigid::RigidBody;

/// The net torque (N·m) about a pivot from weights `(mass kg, arm m)`
/// under gravity `g`: `Σ mᵢ·g·xᵢ`, with arms signed (one side positive,
/// the other negative). Zero means the lever balances.
pub fn moment_about_pivot(weights: &[(f64, f64)], g: f64) -> f64 {
    weights.iter().map(|&(m, x)| m * g * x).sum()
}

/// One rigid body for a beam of `beam_mass` kg and half-length
/// `half_length` m, centred on `pivot` along x, with point weights
/// `(mass, arm)` fixed along it: its centre of mass is at
/// `Σ mᵢ·xᵢ / M` and its inertia comes from the parallel-axis theorem.
/// Hang it on a hinge at `pivot` about z to make a balance.
pub fn counterweighted_lever(
    pivot: Vec3,
    beam_mass: f64,
    half_length: f64,
    weights: &[(f64, f64)],
) -> Result<RigidBody, PhysicsError> {
    check_weights(weights)?;
    let thick = 0.01;
    let mut body = RigidBody::new_box(beam_mass, Vec3::new(half_length, thick, thick), pivot)?;
    let total = beam_mass + weights.iter().map(|w| w.0).sum::<f64>();
    let first: f64 = weights.iter().map(|&(m, x)| m * x).sum();
    let xc = first / total;
    let i_side = lever_side_inertia(beam_mass, half_length, xc, weights);
    let i_long = beam_mass * 2.0 * thick * thick / 3.0;
    body.mass = total;
    body.inv_mass = 1.0 / total;
    body.inv_inertia_body = Vec3::new(1.0 / i_long, 1.0 / i_side, 1.0 / i_side);
    body.position = pivot + Vec3::new(xc, 0.0, 0.0);
    Ok(body)
}

/// Refuses a weight that is not a positive, finite mass at a finite arm.
fn check_weights(weights: &[(f64, f64)]) -> Result<(), PhysicsError> {
    if weights
        .iter()
        .all(|&(m, x)| m > 0.0 && m.is_finite() && x.is_finite())
    {
        Ok(())
    } else {
        Err(PhysicsError::InvalidParameter)
    }
}

/// The beam's inertia (kg·m²) for turning about its centre of mass at
/// `xc`, by the parallel-axis theorem: the uniform beam's own `M·L²/3`
/// about its middle (half-length `L`) plus `M·xc²`, and each point weight
/// `m·(x − xc)²`.
fn lever_side_inertia(beam_mass: f64, half_length: f64, xc: f64, weights: &[(f64, f64)]) -> f64 {
    let beam = beam_mass * half_length * half_length / 3.0 + beam_mass * xc * xc;
    beam + weights
        .iter()
        .map(|&(m, x)| m * (x - xc) * (x - xc))
        .sum::<f64>()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0.2 kg at 0.3 m against 0.3 kg at 0.2 m on the other side: the
    /// moments 0.2·g·0.3 and 0.3·g·0.2 are equal, so the net is zero. A
    /// lighter weight balances a heavier one by sitting further out.
    #[test]
    fn moments_balance_on_a_counterweighted_lever() {
        let m = moment_about_pivot(&[(0.2, 0.3), (0.3, -0.2)], 9.81);
        assert_eq!(m, 0.0);
    }

    /// Weights must be real: a zero mass or an infinite arm is refused.
    #[test]
    fn a_lever_refuses_impossible_weights() {
        assert_eq!(check_weights(&[(0.2, 0.3), (0.3, -0.2)]), Ok(()));
        assert!(check_weights(&[(0.0, 0.3)]).is_err());
        assert!(check_weights(&[(0.2, f64::INFINITY)]).is_err());
    }

    /// A 0.1 kg beam of half-length 0.4 m with 0.2 kg at +0.3 m and 0.3 kg
    /// at −0.2 m balances (centre of mass at 0): its inertia is the beam's
    /// 0.1·0.16/3 plus 0.2·0.09 + 0.3·0.04 = 0.035333 kg·m².
    #[test]
    fn a_levers_inertia_follows_the_parallel_axis_theorem() {
        let i = lever_side_inertia(0.1, 0.4, 0.0, &[(0.2, 0.3), (0.3, -0.2)]);
        assert!(
            (i - (0.1 * 0.16 / 3.0 + 0.018 + 0.012)).abs() < 1e-15,
            "{i}"
        );
    }

    /// Moved off its own middle, the beam adds `M·xc²`: 0.1 kg at 0.1 m
    /// adds 0.001 kg·m².
    #[test]
    fn an_off_centre_beam_adds_its_parallel_axis_term() {
        let i = lever_side_inertia(0.1, 0.4, 0.1, &[]);
        assert!((i - (0.1 * 0.16 / 3.0 + 0.001)).abs() < 1e-15, "{i}");
    }

    /// The lever's body carries the beam and both weights (0.6 kg) with
    /// its centre of mass where the moments put it: 0.2·0.2 − 0.3·0.2 =
    /// −0.02 kg·m over 0.6 kg is 3.3 cm on the heavy side.
    #[test]
    fn the_lever_body_sits_at_its_centre_of_mass() {
        let b = counterweighted_lever(Vec3::ZERO, 0.1, 0.4, &[(0.2, 0.2), (0.3, -0.2)]).unwrap();
        assert!((b.mass - 0.6).abs() < 1e-15);
        assert!((b.position.x + 0.02 / 0.6).abs() < 1e-15);
    }
}
