//! Central Pattern Generator (CPG) of coupled phase oscillators and
//! Froude-number gait selection.
//!
//! Each limb is driven by a phase oscillator $\theta_i \in [0, 2\pi)$ coupled
//! to every other limb through target gait phase offsets $\psi_i \in [0, 1)$:
//!
//! $$\dot{\theta}_i = \omega + \frac{K}{N} \sum_{j=0}^{N-1}
//!   \sin\!\bigl(\theta_j - \theta_i - 2\pi(\psi_j - \psi_i)\bigr).$$
//!
//! The oscillators are implemented directly in this crate so
//! `simbiguity-locomotion` remains an independent Layer-3 engine with no
//! cross-engine dependencies.

use core::f64::consts::{PI, TAU};

use simbiguity_math::float::{floor, sin};

use crate::allometry::LimbArrangement;
use crate::error::LocomotionError;
pub use crate::gait::Gait;

/// Wraps an angle in radians to `[0, 2π)` deterministically.
fn wrap_tau(theta: f64) -> f64 {
    let wrapped = theta - TAU * floor(theta / TAU);
    if wrapped >= TAU {
        0.0
    } else if wrapped < 0.0 {
        wrapped + TAU
    } else {
        wrapped
    }
}

/// Wraps an angle in radians to `(-π, π]` deterministically.
fn wrap_signed_pi(theta: f64) -> f64 {
    let wrapped = wrap_tau(theta);
    if wrapped > PI {
        wrapped - TAU
    } else {
        wrapped
    }
}

/// Wraps a cycle phase difference into `[0, 1)`.
pub fn wrap_unit(x: f64) -> f64 {
    let w = x - floor(x);
    if w >= 1.0 {
        0.0
    } else if w < 0.0 {
        w + 1.0
    } else {
        w
    }
}

/// Coupled-oscillator Central Pattern Generator driving up to four legs.
#[derive(Debug, Clone, PartialEq)]
pub struct CentralPatternGenerator {
    arrangement: LimbArrangement,
    /// Oscillator phases in radians `[0, 2π)`.
    phases_rad: [f64; 4],
    /// Active target phase offsets in cycles `[0, 1)`.
    target_offsets: [f64; 4],
    /// Phase coupling gain $K$ in rad/s.
    coupling_rad_s: f64,
}

impl CentralPatternGenerator {
    /// Creates a CPG initialised at the exact phase offsets of `initial_gait`.
    pub fn new(
        arrangement: LimbArrangement,
        initial_gait: Gait,
        coupling_rad_s: f64,
    ) -> Result<Self, LocomotionError> {
        if !initial_gait.is_valid_for(arrangement) {
            return Err(LocomotionError::IncompatibleGait {
                reason: "initial gait does not match limb arrangement",
            });
        }
        if !coupling_rad_s.is_finite() || coupling_rad_s < 0.0 {
            return Err(LocomotionError::InvalidParameter {
                name: "coupling_rad_s",
                value: coupling_rad_s,
            });
        }
        let target_offsets = initial_gait.target_phase_offsets(arrangement);
        let mut phases_rad = [0.0; 4];
        let n = arrangement.leg_count();
        for i in 0..n {
            phases_rad[i] = wrap_tau(target_offsets[i] * TAU);
        }
        Ok(Self {
            arrangement,
            phases_rad,
            target_offsets,
            coupling_rad_s,
        })
    }

    /// Infallible internal constructor for pre-validated built-in presets.
    pub(crate) fn new_preset(arrangement: LimbArrangement, coupling_rad_s: f64) -> Self {
        let target_offsets = Gait::Walk.target_phase_offsets(arrangement);
        let mut phases_rad = [0.0; 4];
        let n = arrangement.leg_count();
        for i in 0..n {
            phases_rad[i] = wrap_tau(target_offsets[i] * TAU);
        }
        Self {
            arrangement,
            phases_rad,
            target_offsets,
            coupling_rad_s,
        }
    }

    /// Updates the CPG's target phase offsets for `gait`.
    pub fn set_gait(&mut self, gait: Gait) {
        if gait.is_valid_for(self.arrangement) {
            self.target_offsets = gait.target_phase_offsets(self.arrangement);
        }
    }

    /// Perturbs leg `index`'s oscillator phase by `delta_rad` radians.
    pub fn perturb_phase(&mut self, index: usize, delta_rad: f64) {
        if index < self.arrangement.leg_count() && delta_rad.is_finite() {
            self.phases_rad[index] = wrap_tau(self.phases_rad[index] + delta_rad);
        }
    }

    /// Advances all coupled leg oscillators by `dt` seconds at stride frequency
    /// `freq_hz` using RK4 integration.
    pub fn step(&mut self, dt: f64, freq_hz: f64) {
        if !dt.is_finite() || dt <= 0.0 || !freq_hz.is_finite() || freq_hz < 0.0 {
            return;
        }
        let n = self.arrangement.leg_count();
        let omega = TAU * freq_hz;
        let max_sub = 0.005;
        let substeps = ((dt / max_sub) as usize).max(1);
        let h = dt / (substeps as f64);

        for _ in 0..substeps {
            let y0 = self.phases_rad;
            let k1 = self.rhs(&y0, omega, n);

            let mut y1 = y0;
            for i in 0..n {
                y1[i] = y0[i] + 0.5 * h * k1[i];
            }
            let k2 = self.rhs(&y1, omega, n);

            let mut y2 = y0;
            for i in 0..n {
                y2[i] = y0[i] + 0.5 * h * k2[i];
            }
            let k3 = self.rhs(&y2, omega, n);

            let mut y3 = y0;
            for i in 0..n {
                y3[i] = y0[i] + h * k3[i];
            }
            let k4 = self.rhs(&y3, omega, n);

            for i in 0..n {
                self.phases_rad[i] =
                    wrap_tau(y0[i] + (h / 6.0) * (k1[i] + 2.0 * k2[i] + 2.0 * k3[i] + k4[i]));
            }
        }
    }

    fn rhs(&self, theta: &[f64; 4], omega: f64, n: usize) -> [f64; 4] {
        let mut dtheta = [0.0; 4];
        let k_norm = self.coupling_rad_s / (n as f64);
        for i in 0..n {
            let mut sum = 0.0;
            for j in 0..n {
                if i == j {
                    continue;
                }
                let desired = TAU * (self.target_offsets[j] - self.target_offsets[i]);
                sum += sin(theta[j] - theta[i] - desired);
            }
            dtheta[i] = omega + k_norm * sum;
        }
        dtheta
    }

    /// Returns oscillator phase for leg `index` in cycles `[0, 1)`.
    pub fn phase_cycle(&self, index: usize) -> f64 {
        if index >= self.arrangement.leg_count() {
            return 0.0;
        }
        wrap_unit(self.phases_rad[index] / TAU)
    }

    /// Returns oscillator phase for leg `index` in radians `[0, 2π)`.
    pub fn phase_rad(&self, index: usize) -> f64 {
        if index >= self.arrangement.leg_count() {
            return 0.0;
        }
        self.phases_rad[index]
    }

    /// Returns the normalised phase offset `phase(leg_b) - phase(leg_a)` wrapped
    /// into `[0, 1)`.
    pub fn phase_offset(&self, leg_a: usize, leg_b: usize) -> f64 {
        let pa = self.phase_cycle(leg_a);
        let pb = self.phase_cycle(leg_b);
        wrap_unit(pb - pa)
    }

    /// Returns leg `leg`'s signed phase error relative to the gait mean in
    /// `(-π, π]` radians: the wrapped `δ_leg − mean(δ)` where
    /// `δ_i = θ_i − 2π ψ_i`.
    ///
    /// Returns `0.0` if `leg >= self.leg_count()`.
    pub fn phase_error(&self, leg: usize) -> f64 {
        let n = self.arrangement.leg_count();
        if leg >= n {
            return 0.0;
        }
        let delta_leg = self.phases_rad[leg] - TAU * self.target_offsets[leg];
        let mut sum_diff = 0.0;
        for j in 0..n {
            let delta_j = self.phases_rad[j] - TAU * self.target_offsets[j];
            sum_diff += wrap_signed_pi(delta_leg - delta_j);
        }
        wrap_signed_pi(sum_diff / (n as f64))
    }

    /// Number of active oscillators (`2` or `4`).
    pub const fn leg_count(&self) -> usize {
        self.arrangement.leg_count()
    }
}

#[cfg(test)]
mod tests {
    use core::f64::consts::{PI, TAU};

    use super::{wrap_signed_pi, CentralPatternGenerator, Gait};
    use crate::allometry::LimbArrangement;

    fn adler_phase(phi0: f64, k: f64, t: f64) -> f64 {
        2.0 * ((0.5 * phi0).tan() * (-k * t).exp()).atan()
    }

    /// Verifies `wrap_signed_pi` maps angles deterministically into `(-pi, pi]` across cut boundaries.
    #[test]
    fn wrap_signed_pi_maps_into_half_open_pi_interval() {
        assert!((wrap_signed_pi(0.0) - 0.0).abs() <= 1e-15);
        assert!((wrap_signed_pi(PI) - PI).abs() <= 1e-15);
        assert!((wrap_signed_pi(-PI) - PI).abs() <= 1e-15);
        assert!((wrap_signed_pi(TAU) - 0.0).abs() <= 1e-15);
        assert!((wrap_signed_pi(PI + 0.25) - (-PI + 0.25)).abs() <= 1e-14);
        assert!((wrap_signed_pi(-3.0 * TAU + 0.4) - 0.4).abs() <= 1e-14);
    }

    /// Verifies biped `phase_error` returns `±phi/2` along the exact Adler re-locking curve.
    #[test]
    fn phase_error_biped_matches_exact_adler_curve() {
        let mut cpg =
            CentralPatternGenerator::new(LimbArrangement::Biped, Gait::Walk, 10.0).unwrap();
        assert!(cpg.phase_error(0).abs() <= 1e-15);
        assert!(cpg.phase_error(1).abs() <= 1e-15);

        cpg.perturb_phase(1, 1.0);
        assert!((cpg.phase_error(1) - 0.5).abs() <= 1e-14);
        assert!((cpg.phase_error(0) + 0.5).abs() <= 1e-14);

        for _ in 0..50 {
            cpg.step(0.004, 1.5);
        }
        let expected_phi = adler_phase(1.0, 10.0, 0.2);
        assert!((cpg.phase_error(1) - 0.5 * expected_phi).abs() <= 1e-7);
        assert!((cpg.phase_error(0) + 0.5 * expected_phi).abs() <= 1e-7);
    }

    /// Verifies quadruped `phase_error` returns `+3*phi/4` on a single kicked leg and `-phi/4` on the other three.
    #[test]
    fn phase_error_quadruped_matches_exact_adler_curve() {
        let mut cpg =
            CentralPatternGenerator::new(LimbArrangement::Quadruped, Gait::Trot, 10.0).unwrap();
        cpg.perturb_phase(0, 1.0);
        assert!((cpg.phase_error(0) - 0.75).abs() <= 1e-14);
        for leg in 1..4 {
            assert!((cpg.phase_error(leg) + 0.25).abs() <= 1e-14);
        }

        for _ in 0..50 {
            cpg.step(0.004, 1.5);
        }
        let expected_phi = adler_phase(1.0, 10.0, 0.2);
        assert!((cpg.phase_error(0) - 0.75 * expected_phi).abs() <= 1e-7);
        for leg in 1..4 {
            assert!((cpg.phase_error(leg) + 0.25 * expected_phi).abs() <= 1e-7);
        }
        assert!(((cpg.phase_error(0) - cpg.phase_error(1)) - expected_phi).abs() <= 1e-7);
    }

    /// Verifies `phase_error` is invariant when legs straddle the `0 / 2*pi` phase wrap seam.
    #[test]
    fn phase_error_is_invariant_across_tau_wrap_boundary() {
        let mut cpg =
            CentralPatternGenerator::new(LimbArrangement::Quadruped, Gait::Trot, 10.0).unwrap();
        // Shift every leg uniformly to near 2*pi, then kick leg 0 across the wrap seam.
        for leg in 0..4 {
            cpg.perturb_phase(leg, TAU - 0.2);
        }
        cpg.perturb_phase(0, 0.6);
        assert!((cpg.phase_error(0) - 0.45).abs() <= 1e-14);
        for leg in 1..4 {
            assert!((cpg.phase_error(leg) + 0.15).abs() <= 1e-14);
        }
    }

    /// Verifies `phase_error` returns `0.0` for out-of-bounds leg indices instead of panicking.
    #[test]
    fn phase_error_returns_zero_for_out_of_bounds_leg() {
        let mut biped =
            CentralPatternGenerator::new(LimbArrangement::Biped, Gait::Walk, 10.0).unwrap();
        biped.perturb_phase(1, 1.0);
        assert_eq!(biped.phase_error(2), 0.0);
        assert_eq!(biped.phase_error(99), 0.0);
    }
}
