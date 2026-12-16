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

use core::f64::consts::TAU;

use simbiguity_math::float::{clamp_f64, floor, sin, sqrt};

use crate::allometry::LimbArrangement;
use crate::error::LocomotionError;

/// Legged locomotion gait pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Gait {
    /// Inverted-pendulum walk (duty factor > 0.5; lateral sequence in quadrupeds).
    Walk,
    /// Bipedal spring-mass run (duty factor < 0.5 with aerial flight phases).
    Run,
    /// Symmetrical quadruped trot: diagonal pairs (FL+HR, FR+HL) move in phase.
    Trot,
    /// Symmetrical quadruped pace: lateral pairs (FL+HL, FR+HR) move in phase.
    Pace,
    /// Asymmetrical three-beat quadruped canter with one diagonal pair.
    Canter,
    /// Asymmetrical four-beat transverse gallop with a gathered suspension phase.
    Gallop,
}

impl Gait {
    /// Returns `true` if `self` is physically valid for `arrangement`.
    pub const fn is_valid_for(self, arrangement: LimbArrangement) -> bool {
        match arrangement {
            LimbArrangement::Biped => matches!(self, Gait::Walk | Gait::Run),
            LimbArrangement::Quadruped => {
                matches!(
                    self,
                    Gait::Walk | Gait::Trot | Gait::Pace | Gait::Canter | Gait::Gallop
                )
            }
        }
    }

    /// Returns `true` for bouncing spring-mass gaits (everything except [`Gait::Walk`]).
    pub const fn is_running(self) -> bool {
        !matches!(self, Gait::Walk)
    }

    /// Selects the natural gait from the dimensionless Froude number
    /// $\mathrm{Fr} = v^2 / (g L)$ (Alexander 1989), with mild hysteresis around
    /// each boundary so speed fluctuations near a threshold do not chatter.
    pub fn select_by_froude(
        arrangement: LimbArrangement,
        froude: f64,
        current: Gait,
        prefers_pace: bool,
    ) -> Gait {
        let fr = if froude.is_finite() && froude > 0.0 {
            froude
        } else {
            0.0
        };
        match arrangement {
            LimbArrangement::Biped => match current {
                Gait::Walk => {
                    if fr >= 0.50 {
                        Gait::Run
                    } else {
                        Gait::Walk
                    }
                }
                _ => {
                    if fr < 0.46 {
                        Gait::Walk
                    } else {
                        Gait::Run
                    }
                }
            },
            LimbArrangement::Quadruped => {
                let mid_gait = if prefers_pace { Gait::Pace } else { Gait::Trot };
                match current {
                    Gait::Walk => {
                        if fr >= 2.80 {
                            Gait::Gallop
                        } else if fr >= 1.80 {
                            Gait::Canter
                        } else if fr >= 0.50 {
                            mid_gait
                        } else {
                            Gait::Walk
                        }
                    }
                    Gait::Trot | Gait::Pace => {
                        if fr >= 2.80 {
                            Gait::Gallop
                        } else if fr >= 1.80 {
                            Gait::Canter
                        } else if fr < 0.46 {
                            Gait::Walk
                        } else {
                            mid_gait
                        }
                    }
                    Gait::Canter => {
                        if fr >= 2.80 {
                            Gait::Gallop
                        } else if fr < 0.46 {
                            Gait::Walk
                        } else if fr < 1.65 {
                            mid_gait
                        } else {
                            Gait::Canter
                        }
                    }
                    Gait::Gallop => {
                        if fr < 0.46 {
                            Gait::Walk
                        } else if fr < 1.65 {
                            mid_gait
                        } else if fr < 2.60 {
                            Gait::Canter
                        } else {
                            Gait::Gallop
                        }
                    }
                    Gait::Run => {
                        if fr < 0.50 {
                            Gait::Walk
                        } else if fr < 1.80 {
                            mid_gait
                        } else if fr < 2.80 {
                            Gait::Canter
                        } else {
                            Gait::Gallop
                        }
                    }
                }
            }
        }
    }

    /// Target relative phase offsets in stride cycles `[0, 1)` for up to 4 legs.
    ///
    /// - Biped order: `[Left, Right, _, _]`
    /// - Quadruped order: `[FrontLeft, FrontRight, HindLeft, HindRight]`
    pub const fn target_phase_offsets(self, arrangement: LimbArrangement) -> [f64; 4] {
        match arrangement {
            LimbArrangement::Biped => [0.0, 0.5, 0.0, 0.0],
            LimbArrangement::Quadruped => match self {
                // Lateral-sequence walk: HL (0.00) -> FL (0.25) -> HR (0.50) -> FR (0.75)
                Gait::Walk => [0.25, 0.75, 0.0, 0.50],
                // Diagonal pairs: FL+HR (0.00) and FR+HL (0.50)
                Gait::Trot | Gait::Run => [0.0, 0.50, 0.50, 0.0],
                // Lateral pairs: FL+HL (0.00) and FR+HR (0.50)
                Gait::Pace => [0.0, 0.50, 0.0, 0.50],
                // Three-beat asymmetric canter: HL (0.00) -> HR+FL (0.34) -> FR (0.66)
                Gait::Canter => [0.34, 0.66, 0.0, 0.34],
                // Transverse four-beat gallop: HL (0.00) -> HR (0.17) -> FL (0.45) -> FR (0.63)
                Gait::Gallop => [0.45, 0.63, 0.0, 0.17],
            },
        }
    }

    /// Duty factor $\beta$ (fraction of each stride cycle a foot spends on the
    /// ground) as a function of Froude number.
    ///
    /// Walking strictly obeys $\beta > 0.5$; running, trotting, pacing,
    /// cantering and galloping strictly obey $\beta < 0.5$.
    pub fn duty_factor(self, froude: f64) -> f64 {
        let fr = if froude.is_finite() && froude > 0.0 {
            froude
        } else {
            0.0
        };
        match self {
            Gait::Walk => clamp_f64(0.70 - 0.24 * (fr / 0.50).min(1.0), 0.56, 0.72),
            Gait::Run => clamp_f64(0.44 - 0.06 * (fr - 0.50).max(0.0), 0.26, 0.44),
            Gait::Trot | Gait::Pace => clamp_f64(0.46 - 0.06 * (fr - 0.50).max(0.0), 0.30, 0.46),
            Gait::Canter => clamp_f64(0.36 - 0.03 * (fr - 1.80).max(0.0), 0.26, 0.36),
            Gait::Gallop => clamp_f64(0.30 - 0.015 * (fr - 2.80).max(0.0), 0.20, 0.30),
        }
    }

    /// Computes a realistic stride frequency in Hz from speed, leg length and
    /// gravity (Alexander & Jayes 1983; Heglund & Taylor 1988).
    pub fn stride_frequency_hz(self, speed_m_s: f64, leg_length_m: f64, gravity: f64) -> f64 {
        if !speed_m_s.is_finite()
            || speed_m_s <= 1e-4
            || !leg_length_m.is_finite()
            || leg_length_m <= 0.0
            || !gravity.is_finite()
            || gravity <= 0.0
        {
            return 0.0;
        }
        let fr = (speed_m_s * speed_m_s) / (gravity * leg_length_m);
        let natural_hz = sqrt(gravity / leg_length_m) / TAU;
        // Dimensionless stride frequency scales gently with Fr^0.35 and shifts
        // upward slightly across running gaits.
        let base_mult = match self {
            Gait::Walk => 1.35 + 1.10 * sqrt(fr.min(1.0)),
            Gait::Run => 1.70 + 0.85 * sqrt(fr.min(6.0)),
            Gait::Trot | Gait::Pace => 1.80 + 0.80 * sqrt(fr.min(6.0)),
            Gait::Canter => 2.10 + 0.55 * sqrt(fr.min(8.0)),
            Gait::Gallop => 2.35 + 0.45 * sqrt(fr.min(12.0)),
        };
        clamp_f64(natural_hz * base_mult, 0.35, 6.5)
    }
}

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

    /// Number of active oscillators (`2` or `4`).
    pub const fn leg_count(&self) -> usize {
        self.arrangement.leg_count()
    }
}
