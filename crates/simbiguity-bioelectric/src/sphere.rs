//! Spherical volume conductors: homogeneous sphere (closed form) and concentric
//! multi-shell spherical head (Legendre polynomial series).
//!
//! ## Homogeneous sphere
//! On the surface of an insulating-boundary sphere of radius `R` and conductivity
//! `σ`, a current dipole `p` at `r_0` (`|r_0| < R`) produces the exact closed-form
//! potential (Brody, Terry & Ideker 1973; Yao 2000):
//!
//! ```text
//! V(r) = (1 / 4πσ) · p · [ 2d / d³ + (d + (d/R)·r) / (d · (R·d + R² - r·r_0)) ]
//! ```
//!
//! where `d = r - r_0` and `d = |d|`. For a central dipole (`r_0 = 0`), the
//! insulating boundary amplifies the infinite-medium surface potential by an
//! exact factor of 3.
//!
//! ## Concentric shells (brain, CSF, skull, scalp)
//! For `M` concentric shells with outer radii `0 < r_1 < … < r_M = R` and
//! conductivities `σ_1, …, σ_M`, matching potential and radial current density
//! across every interface gives a rescaled 2×2 transfer recurrence per multipole
//! degree `n ≥ 1` (using only powers `(r_{k-1}/r_k)^{2n+1} < 1`, so it never
//! overflows). When all shells share one conductivity, the series reduces
//! identically to the homogeneous sphere.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::PI;
use simbiguity_math::{float, Vec3};

use crate::dipole::{
    infinite_medium_potential, validate_conductivity, CurrentDipole, BRAIN_CONDUCTIVITY,
    CSF_CONDUCTIVITY, SCALP_CONDUCTIVITY, SKULL_CONDUCTIVITY,
};
use crate::error::BioelectricError;

/// Default outer head radius in metres (9.2 cm, Rush & Driscoll 1968).
pub const DEFAULT_HEAD_RADIUS: f64 = 0.092;

/// Default relative truncation tolerance for the concentric-shell Legendre series.
pub const DEFAULT_SERIES_TOLERANCE: f64 = 1e-10;

/// Default maximum multipole degree `n` for the concentric-shell series.
pub const DEFAULT_MAX_TERMS: usize = 200;

/// Relative tolerance for treating a sensor near the sphere boundary as on it.
const SURFACE_EPS: f64 = 1e-6;

/// A homogeneous conducting sphere surrounded by non-conducting air.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HomogeneousSphere {
    /// Sphere radius in metres.
    pub radius: f64,
    /// Uniform conductivity in S/m.
    pub conductivity: f64,
}

impl HomogeneousSphere {
    /// Creates a homogeneous conducting sphere of given `radius` (m) and
    /// `conductivity` (S/m).
    pub fn new(radius: f64, conductivity: f64) -> Result<Self, BioelectricError> {
        if !radius.is_finite() {
            return Err(BioelectricError::NonFiniteInput);
        }
        if radius <= 0.0 {
            return Err(BioelectricError::InvalidShellRadii);
        }
        validate_conductivity(conductivity)?;
        Ok(Self {
            radius,
            conductivity,
        })
    }

    /// Standard single-sphere head (`R = 0.092 m`, `σ = 0.33 S/m`).
    pub fn default_head() -> Self {
        Self {
            radius: DEFAULT_HEAD_RADIUS,
            conductivity: BRAIN_CONDUCTIVITY,
        }
    }

    /// Closed-form electric potential (V) at a surface point `sensor` (m) due
    /// to `dipole` inside the sphere.
    ///
    /// Returns [`BioelectricError::SourceOutsideConductor`] if `|r_0| >= R`, and
    /// [`BioelectricError::SensorInsideConductor`] if `|r| < R`.
    pub fn surface_potential(
        &self,
        dipole: &CurrentDipole,
        sensor: Vec3,
    ) -> Result<f64, BioelectricError> {
        dipole.validate()?;
        if !sensor.is_finite() {
            return Err(BioelectricError::NonFiniteInput);
        }
        let r0_len = dipole.position.length();
        if r0_len >= self.radius {
            return Err(BioelectricError::SourceOutsideConductor {
                distance: r0_len,
                limit: self.radius,
            });
        }
        let r_len = sensor.length();
        if r_len < self.radius * (1.0 - SURFACE_EPS) {
            return Err(BioelectricError::SensorInsideConductor {
                distance: r_len,
                radius: self.radius,
            });
        }
        let Some(r_hat) = sensor.normalize() else {
            return Err(BioelectricError::SensorInsideConductor {
                distance: r_len,
                radius: self.radius,
            });
        };
        // Evaluate on the boundary sphere at radius R along the sensor direction.
        let r = r_hat * self.radius;
        let d_vec = r - dipole.position;
        let d = d_vec.length();
        if d <= 1e-15 {
            return Err(BioelectricError::SingularObservation);
        }
        let big_r = self.radius;
        let denom = d * (big_r * d + big_r * big_r - r.dot(dipole.position));
        let field_vec = d_vec * (2.0 / (d * d * d)) + (d_vec + r * (d / big_r)) / denom;
        Ok(dipole.moment.dot(field_vec) / (4.0 * PI * self.conductivity))
    }
}

/// One spherical layer in a [`ConcentricSpheres`] volume conductor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shell {
    /// Outer radius of this shell in metres.
    pub outer_radius: f64,
    /// Isotropic conductivity of this shell in S/m.
    pub conductivity: f64,
}

impl Shell {
    /// Creates a spherical shell layer.
    pub const fn new(outer_radius: f64, conductivity: f64) -> Self {
        Self {
            outer_radius,
            conductivity,
        }
    }
}

/// Nested concentric conducting spheres (e.g., brain, CSF, skull, scalp)
/// evaluated by the Legendre multipole series truncated to a stated tolerance.
#[derive(Debug, Clone, PartialEq)]
pub struct ConcentricSpheres {
    shells: Vec<Shell>,
    tolerance: f64,
    max_terms: usize,
}

impl ConcentricSpheres {
    /// Builds a concentric-shell conductor from innermost to outermost shell.
    ///
    /// Radii must be strictly positive and strictly increasing; conductivities
    /// must be strictly positive.
    pub fn new(shells: Vec<Shell>) -> Result<Self, BioelectricError> {
        if shells.is_empty() {
            return Err(BioelectricError::InvalidShellRadii);
        }
        let mut prev_r = 0.0;
        for s in &shells {
            if !s.outer_radius.is_finite() {
                return Err(BioelectricError::NonFiniteInput);
            }
            if s.outer_radius <= prev_r {
                return Err(BioelectricError::InvalidShellRadii);
            }
            validate_conductivity(s.conductivity)?;
            prev_r = s.outer_radius;
        }
        Ok(Self {
            shells,
            tolerance: DEFAULT_SERIES_TOLERANCE,
            max_terms: DEFAULT_MAX_TERMS,
        })
    }

    /// Standard four-shell spherical head model:
    /// - Brain: `r = 0.079 m`, `σ = 0.33 S/m`
    /// - CSF:   `r = 0.081 m`, `σ = 1.79 S/m`
    /// - Skull: `r = 0.086 m`, `σ = 0.0042 S/m` (~1/80 of brain)
    /// - Scalp: `r = 0.092 m`, `σ = 0.33 S/m`
    pub fn four_shell_head() -> Self {
        Self {
            shells: vec![
                Shell::new(0.079, BRAIN_CONDUCTIVITY),
                Shell::new(0.081, CSF_CONDUCTIVITY),
                Shell::new(0.086, SKULL_CONDUCTIVITY),
                Shell::new(DEFAULT_HEAD_RADIUS, SCALP_CONDUCTIVITY),
            ],
            tolerance: DEFAULT_SERIES_TOLERANCE,
            max_terms: DEFAULT_MAX_TERMS,
        }
    }

    /// Sets the relative truncation tolerance for the Legendre series.
    pub fn with_tolerance(mut self, tolerance: f64) -> Result<Self, BioelectricError> {
        if !tolerance.is_finite() || tolerance <= 0.0 {
            return Err(BioelectricError::InvalidParameter { value: tolerance });
        }
        self.tolerance = tolerance;
        Ok(self)
    }

    /// Sets the maximum number of multipole terms evaluated.
    pub fn with_max_terms(mut self, max_terms: usize) -> Self {
        self.max_terms = max_terms.max(1);
        self
    }

    /// Innermost (source) compartment radius in metres.
    pub fn inner_radius(&self) -> f64 {
        self.shells[0].outer_radius
    }

    /// Outermost (scalp) radius in metres.
    pub fn outer_radius(&self) -> f64 {
        self.shells[self.shells.len() - 1].outer_radius
    }

    /// The shells from innermost to outermost.
    pub fn shells(&self) -> &[Shell] {
        &self.shells
    }

    /// The series truncation tolerance.
    pub fn tolerance(&self) -> f64 {
        self.tolerance
    }

    /// Computes the shell transfer factor `1 / β̃_1(n)` for multipole degree `n ≥ 1`.
    ///
    /// Starting at the outer insulating boundary with `V_M(R) = 1`, `J_M(R) = 0`,
    /// steps inward across each shell rescaled by `(r_{k-1}/r_k)^{n+1}` so only
    /// positive powers `ρ^{2n+1} < 1` ever appear.
    fn surface_transfer_factor(&self, n: usize) -> f64 {
        let nf = n as f64;
        let denom = 2.0 * nf + 1.0;
        let mut alpha = (nf + 1.0) / denom;
        let mut beta = nf / denom;

        for k in (1..self.shells.len()).rev() {
            let rho = self.shells[k - 1].outer_radius / self.shells[k].outer_radius;
            let rho_pow = pow_usize(rho, 2 * n + 1);
            let sigma_out = self.shells[k].conductivity;
            let sigma_in = self.shells[k - 1].conductivity;
            let v_tilde = alpha * rho_pow + beta;
            let j_over_sigma_in =
                (sigma_out / sigma_in) * (nf * alpha * rho_pow - (nf + 1.0) * beta);
            alpha = ((nf + 1.0) * v_tilde + j_over_sigma_in) / denom;
            beta = (nf * v_tilde - j_over_sigma_in) / denom;
        }
        1.0 / beta
    }

    /// Evaluates surface electric potential (V) at a single `sensor` (m) due to
    /// `dipole` inside the innermost compartment.
    pub fn surface_potential(
        &self,
        dipole: &CurrentDipole,
        sensor: Vec3,
    ) -> Result<f64, BioelectricError> {
        let vals = self.surface_potentials(dipole, &[sensor])?;
        Ok(vals[0])
    }

    /// Evaluates surface electric potentials (V) at every point in `sensors`
    /// in a single multipole sweep (computing each shell factor once per degree).
    pub fn surface_potentials(
        &self,
        dipole: &CurrentDipole,
        sensors: &[Vec3],
    ) -> Result<Vec<f64>, BioelectricError> {
        dipole.validate()?;
        let r0 = dipole.position.length();
        let inner_r = self.inner_radius();
        if r0 >= inner_r {
            return Err(BioelectricError::SourceOutsideConductor {
                distance: r0,
                limit: inner_r,
            });
        }
        let outer_r = self.outer_radius();
        let mut r_hats = Vec::with_capacity(sensors.len());
        for &s in sensors {
            if !s.is_finite() {
                return Err(BioelectricError::NonFiniteInput);
            }
            let s_len = s.length();
            if s_len < outer_r * (1.0 - SURFACE_EPS) {
                return Err(BioelectricError::SensorInsideConductor {
                    distance: s_len,
                    radius: outer_r,
                });
            }
            let Some(hat) = s.normalize() else {
                return Err(BioelectricError::SensorInsideConductor {
                    distance: s_len,
                    radius: outer_r,
                });
            };
            r_hats.push(hat);
        }

        let sigma1 = self.shells[0].conductivity;
        let pref = 1.0 / (4.0 * PI * sigma1 * outer_r * outer_r);

        // Central dipole: only the n = 1 dipole harmonic is non-zero.
        if r0 <= 1e-15 {
            let factor = self.surface_transfer_factor(1) * pref;
            return Ok(r_hats
                .iter()
                .map(|&r_hat| factor * dipole.moment.dot(r_hat))
                .collect());
        }

        let r0_hat = dipole.position / r0;
        let p_r = dipole.moment.dot(r0_hat);
        let p_t = dipole.moment - r0_hat * p_r;
        let u = r0 / outer_r;

        let mut sums = vec![0.0; r_hats.len()];
        let mut xs = Vec::with_capacity(r_hats.len());
        let mut pt_dots = Vec::with_capacity(r_hats.len());
        for &r_hat in &r_hats {
            xs.push(r_hat.dot(r0_hat).clamp(-1.0, 1.0));
            pt_dots.push(p_t.dot(r_hat));
        }

        // Recurrence state per sensor: P_{n-2}, P_{n-1}, P'_{n-1}.
        let mut p_prev2 = vec![1.0; r_hats.len()]; // P_0(x) = 1
        let mut p_prev1 = xs.clone(); // P_1(x) = x
        let mut dp_prev1 = vec![1.0; r_hats.len()]; // P'_1(x) = 1

        let mut u_pow = 1.0; // u^{n-1}
        let mut quiet_streak = 0usize;

        for n in 1..=self.max_terms {
            let nf = n as f64;
            let coeff = pref * self.surface_transfer_factor(n) * u_pow;
            let mut max_rel_term = 0.0_f64;

            for i in 0..r_hats.len() {
                let (pn, dpn) = if n == 1 {
                    (p_prev1[i], dp_prev1[i])
                } else {
                    let x = xs[i];
                    let pn = ((2.0 * nf - 1.0) * x * p_prev1[i] - (nf - 1.0) * p_prev2[i]) / nf;
                    let dpn = x * dp_prev1[i] + nf * p_prev1[i];
                    p_prev2[i] = p_prev1[i];
                    p_prev1[i] = pn;
                    dp_prev1[i] = dpn;
                    (pn, dpn)
                };
                let term = coeff * (nf * p_r * pn + pt_dots[i] * dpn);
                sums[i] += term;
                let denom = float::abs(sums[i]) + 1e-30;
                let rel = float::abs(term) / denom;
                if rel > max_rel_term {
                    max_rel_term = rel;
                }
            }

            if n >= 4 && max_rel_term <= self.tolerance {
                quiet_streak += 1;
                if quiet_streak >= 2 {
                    break;
                }
            } else {
                quiet_streak = 0;
            }
            u_pow *= u;
        }

        Ok(sums)
    }
}

/// Fast exponentiation by squaring for `base^exp` in `no_std`.
fn pow_usize(mut base: f64, mut exp: usize) -> f64 {
    let mut acc = 1.0;
    while exp > 0 {
        if exp & 1 == 1 {
            acc *= base;
        }
        base *= base;
        exp >>= 1;
    }
    acc
}

/// A volume-conductor forward model for EEG electric potentials.
#[derive(Debug, Clone, PartialEq)]
pub enum VolumeConductor {
    /// Unbounded homogeneous medium of conductivity `σ` (S/m).
    Infinite {
        /// Isotropic conductivity in S/m.
        conductivity: f64,
    },
    /// Closed-form homogeneous conducting sphere.
    Sphere(HomogeneousSphere),
    /// Concentric spherical shells (e.g., brain, CSF, skull, scalp).
    Shells(ConcentricSpheres),
}

impl VolumeConductor {
    /// Evaluates electric potential (V) at a single `sensor` (m).
    pub fn potential(&self, dipole: &CurrentDipole, sensor: Vec3) -> Result<f64, BioelectricError> {
        match self {
            VolumeConductor::Infinite { conductivity } => {
                infinite_medium_potential(dipole, sensor, *conductivity)
            }
            VolumeConductor::Sphere(sphere) => sphere.surface_potential(dipole, sensor),
            VolumeConductor::Shells(shells) => shells.surface_potential(dipole, sensor),
        }
    }

    /// Evaluates electric potentials (V) at every point in `sensors`.
    pub fn potentials(
        &self,
        dipole: &CurrentDipole,
        sensors: &[Vec3],
    ) -> Result<Vec<f64>, BioelectricError> {
        match self {
            VolumeConductor::Infinite { conductivity } => sensors
                .iter()
                .map(|&s| infinite_medium_potential(dipole, s, *conductivity))
                .collect(),
            VolumeConductor::Sphere(sphere) => sensors
                .iter()
                .map(|&s| sphere.surface_potential(dipole, s))
                .collect(),
            VolumeConductor::Shells(shells) => shells.surface_potentials(dipole, sensors),
        }
    }
}
