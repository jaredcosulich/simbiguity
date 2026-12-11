//! Cardiac electrophysiology: rotating heart dipole in a torso conductor,
//! Einthoven's triangle, limb leads I/II/III, augmented leads aVR/aVL/aVF,
//! electrical axis estimation, and first-class lead-swap faults.
//!
//! ## Frontal-plane convention
//! In standard clinical ECG hexaxial coordinates:
//! - `0°` points horizontally from right arm (RA) toward left arm (LA) — Lead I.
//! - `+60°` points downward and left (RA → LL) — Lead II (typical normal axis).
//! - `+90°` points straight inferior (toward LL) — aVF.
//! - `+120°` points downward and right (LA → LL) — Lead III.
//! - `-30°` points upward and left — aVL (left-axis deviation `< -30°`).
//! - `-150°` points upward and right — aVR.
//!
//! Using `simbiguity`'s `+Y = up` convention with `+X` pointing toward the
//! subject's anatomical left (viewer's right facing the chest), a frontal-plane
//! unit vector at ECG hexaxial angle `α` is `(cos α, -sin α, 0)`.
//!
//! Reference: Malmivuo & Plonsey, *Bioelectromagnetism*, ch. 15–16
//! (<https://www.bem.fi/book/>); Einthoven's triangle
//! (<https://en.wikipedia.org/wiki/Einthoven%27s_triangle>).

use alloc::vec::Vec;
use core::f64::consts::PI;
use simbiguity_math::{float, Vec3};

use crate::dipole::{CurrentDipole, TORSO_CONDUCTIVITY};
use crate::error::BioelectricError;
use crate::sphere::HomogeneousSphere;

/// Default effective spherical torso radius in metres (18 cm).
pub const DEFAULT_TORSO_RADIUS: f64 = 0.18;

/// Typical peak QRS cardiac dipole moment in A·m (~20 µA·m, giving ~1.16 mV
/// Lead II R-wave amplitude on a 0.18 m torso at 0.22 S/m).
pub const TYPICAL_HEART_DIPOLE_MOMENT: f64 = 2.0e-5;

/// First-class electrode misconnection (lead swap) on the three limb electrodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeadSwap {
    /// Correct limb electrode placement (RA, LA, LL in their standard places).
    None,
    /// Left arm and right arm electrodes swapped (the most common clinical ECG
    /// mistake: inverts Lead I, exchanges Leads II and III, and swaps aVR/aVL).
    LaRa,
    /// Right arm and left leg electrodes swapped (inverts Lead II and exchanges
    /// inverted Leads I and III).
    RaLl,
    /// Left arm and left leg electrodes swapped (exchanges Leads I and II and
    /// inverts Lead III).
    LaLl,
}

/// Six-lead frontal-plane ECG voltages (in volts) plus raw limb potentials.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EcgLeads {
    /// Lead I (`Φ_LA - Φ_RA`), volts.
    pub lead_i: f64,
    /// Lead II (`Φ_LL - Φ_RA`), volts.
    pub lead_ii: f64,
    /// Lead III (`Φ_LL - Φ_LA`), volts.
    pub lead_iii: f64,
    /// Augmented lead aVR (`Φ_RA - (Φ_LA + Φ_LL) / 2`), volts.
    pub avr: f64,
    /// Augmented lead aVL (`Φ_LA - (Φ_RA + Φ_LL) / 2`), volts.
    pub avl: f64,
    /// Augmented lead aVF (`Φ_LL - (Φ_RA + Φ_LA) / 2`), volts.
    pub avf: f64,
    /// Raw right-arm electrode potential `Φ_RA`, volts.
    pub phi_ra: f64,
    /// Raw left-arm electrode potential `Φ_LA`, volts.
    pub phi_la: f64,
    /// Raw left-leg electrode potential `Φ_LL`, volts.
    pub phi_ll: f64,
}

impl EcgLeads {
    /// Builds all six frontal-plane leads from the three limb potentials.
    pub fn from_limb_potentials(phi_ra: f64, phi_la: f64, phi_ll: f64) -> Self {
        let lead_i = phi_la - phi_ra;
        let lead_ii = phi_ll - phi_ra;
        let lead_iii = phi_ll - phi_la;
        let avr = phi_ra - 0.5 * (phi_la + phi_ll);
        let avl = phi_la - 0.5 * (phi_ra + phi_ll);
        let avf = phi_ll - 0.5 * (phi_ra + phi_la);
        Self {
            lead_i,
            lead_ii,
            lead_iii,
            avr,
            avl,
            avf,
            phi_ra,
            phi_la,
            phi_ll,
        }
    }

    /// Einthoven's law residual `I + III - II` (in volts).
    ///
    /// For any physically consistent three-electrode recording (even with
    /// swapped limb electrodes), Kirchhoff's voltage law forces this to be `0`.
    /// A non-zero residual catches a mislabelled or polarity-flipped trace.
    pub fn einthoven_residual(&self) -> f64 {
        einthoven_residual(self.lead_i, self.lead_ii, self.lead_iii)
    }

    /// Estimates the frontal-plane mean electrical axis (in radians) from
    /// Leads I and II via `atan2(2·II - I, √3·I)`.
    pub fn estimated_axis_radians(&self) -> f64 {
        let x = float::sqrt(3.0) * self.lead_i;
        let y = 2.0 * self.lead_ii - self.lead_i;
        float::atan2(y, x)
    }

    /// Returns a copy whose printed Lead II and Lead III trace labels have been
    /// swapped *without* re-referencing the underlying electrodes. Unless
    /// `Lead II == Lead III`, this breaks Einthoven's law (`I + III - II ≠ 0`),
    /// demonstrating how Einthoven's law detects mislabelled ECG channels.
    pub fn with_mislabeled_ii_iii(self) -> Self {
        Self {
            lead_ii: self.lead_iii,
            lead_iii: self.lead_ii,
            ..self
        }
    }
}

/// Einthoven's law residual `lead_i + lead_iii - lead_ii` (in volts).
pub fn einthoven_residual(lead_i: f64, lead_ii: f64, lead_iii: f64) -> f64 {
    lead_i + lead_iii - lead_ii
}

/// A homogeneous conducting torso with Einthoven's equilateral limb electrodes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Torso {
    sphere: HomogeneousSphere,
    /// Position of the heart dipole inside the torso (metres; default origin).
    pub heart_position: Vec3,
}

impl Torso {
    /// Creates a conducting torso of given `radius` (m) and `conductivity` (S/m)
    /// with the heart centered at the origin.
    pub fn new(radius: f64, conductivity: f64) -> Result<Self, BioelectricError> {
        Ok(Self {
            sphere: HomogeneousSphere::new(radius, conductivity)?,
            heart_position: Vec3::ZERO,
        })
    }

    /// Standard torso (`radius = 0.18 m`, `σ = 0.22 S/m`, centered heart).
    pub fn standard() -> Self {
        Self {
            sphere: HomogeneousSphere {
                radius: DEFAULT_TORSO_RADIUS,
                conductivity: TORSO_CONDUCTIVITY,
            },
            heart_position: Vec3::ZERO,
        }
    }

    /// Moves the heart dipole inside the torso (returns an error if outside).
    pub fn with_heart_position(mut self, position: Vec3) -> Result<Self, BioelectricError> {
        if !position.is_finite() {
            return Err(BioelectricError::NonFiniteInput);
        }
        let dist = position.length();
        if dist >= self.sphere.radius {
            return Err(BioelectricError::SourceOutsideConductor {
                distance: dist,
                limit: self.sphere.radius,
            });
        }
        self.heart_position = position;
        Ok(self)
    }

    /// Torso conductor radius in metres.
    pub fn radius(&self) -> f64 {
        self.sphere.radius
    }

    /// Torso conductivity in S/m.
    pub fn conductivity(&self) -> f64 {
        self.sphere.conductivity
    }

    /// Positions `[RA, LA, LL]` (in metres) of the three limb electrodes at the
    /// vertices of Einthoven's equilateral triangle (`-150°`, `-30°`, `+90°`).
    pub fn limb_electrodes(&self) -> [Vec3; 3] {
        let r = self.sphere.radius;
        let half = 0.5 * r;
        let half_sqrt3 = 0.5 * float::sqrt(3.0) * r;
        [
            Vec3::new(-half_sqrt3, half, 0.0), // RA (-150°: upper anatomical right)
            Vec3::new(half_sqrt3, half, 0.0),  // LA (-30°: upper anatomical left)
            Vec3::new(0.0, -r, 0.0),           // LL (+90°: inferior)
        ]
    }

    /// Builds a frontal-plane heart current dipole at `self.heart_position`
    /// oriented along ECG hexaxial angle `axis_radians` with `magnitude` (A·m).
    pub fn dipole_from_axis(&self, axis_radians: f64, magnitude: f64) -> CurrentDipole {
        let (s, c) = float::sin_cos(axis_radians);
        let dir = Vec3::new(c, -s, 0.0);
        CurrentDipole::new(self.heart_position, dir * magnitude)
    }

    /// Computes the six frontal-plane ECG leads for `dipole`, optionally
    /// applying a limb-electrode `swap`.
    pub fn leads(
        &self,
        dipole: &CurrentDipole,
        swap: LeadSwap,
    ) -> Result<EcgLeads, BioelectricError> {
        let [ra, la, ll] = self.limb_electrodes();
        let phi_ra = self.sphere.surface_potential(dipole, ra)?;
        let phi_la = self.sphere.surface_potential(dipole, la)?;
        let phi_ll = self.sphere.surface_potential(dipole, ll)?;

        let (r, l, f) = match swap {
            LeadSwap::None => (phi_ra, phi_la, phi_ll),
            LeadSwap::LaRa => (phi_la, phi_ra, phi_ll),
            LeadSwap::RaLl => (phi_ll, phi_la, phi_ra),
            LeadSwap::LaLl => (phi_ra, phi_ll, phi_la),
        };
        Ok(EcgLeads::from_limb_potentials(r, l, f))
    }

    /// Convenience helper: computes ECG leads for a frontal-plane heart dipole
    /// at hexaxial angle `axis_radians` with `magnitude` (A·m).
    pub fn leads_for_axis(
        &self,
        axis_radians: f64,
        magnitude: f64,
        swap: LeadSwap,
    ) -> Result<EcgLeads, BioelectricError> {
        if !axis_radians.is_finite() || !magnitude.is_finite() {
            return Err(BioelectricError::NonFiniteInput);
        }
        let dipole = self.dipole_from_axis(axis_radians, magnitude);
        self.leads(&dipole, swap)
    }

    /// Synthesizes one cardiac cycle (`samples` evenly spaced points over
    /// `t ∈ [0, 1)`) by driving a rotating P–QRS–T heart dipole vector through
    /// `self.leads(...)`. Every sample obeys Einthoven's law and responds
    /// physically to axis shifts and electrode swaps.
    pub fn synth_pqrst_cycle(
        &self,
        axis_radians: f64,
        magnitude: f64,
        swap: LeadSwap,
        samples: usize,
    ) -> Result<Vec<EcgLeads>, BioelectricError> {
        if !axis_radians.is_finite() || !magnitude.is_finite() {
            return Err(BioelectricError::NonFiniteInput);
        }
        let mut out = Vec::with_capacity(samples);
        if samples == 0 {
            return Ok(out);
        }
        let (sin_a, cos_a) = float::sin_cos(axis_radians);
        // Basis vectors along and perpendicular to the mean QRS axis.
        let axis_dir = Vec3::new(cos_a, -sin_a, 0.0);
        let perp_dir = Vec3::new(sin_a, cos_a, 0.0);

        for i in 0..samples {
            let t = i as f64 / samples as f64;
            // Smooth Gaussian-pulse cardiac dipole trajectory (P, Q, R, S, T).
            let p_wave = 0.14 * gauss(t, 0.16, 0.032);
            let q_wave = -0.10 * gauss(t, 0.34, 0.011);
            let r_wave = 1.00 * gauss(t, 0.37, 0.014);
            let s_wave = -0.22 * gauss(t, 0.40, 0.013);
            let t_wave = 0.28 * gauss(t, 0.66, 0.052);

            // Slight lateral loop curvature during QRS/T (vectorcardiogram loop).
            let along = p_wave + q_wave + r_wave + s_wave + t_wave;
            let across = 0.04 * gauss(t, 0.16, 0.032) - 0.14 * gauss(t, 0.355, 0.012)
                + 0.16 * gauss(t, 0.388, 0.013)
                + 0.05 * gauss(t, 0.66, 0.052);

            let moment = (axis_dir * along + perp_dir * across) * magnitude;
            let dipole = CurrentDipole::new(self.heart_position, moment);
            out.push(self.leads(&dipole, swap)?);
        }
        Ok(out)
    }
}

/// Normalized Gaussian pulse centered at `mu` with width `sigma`.
fn gauss(t: f64, mu: f64, sigma: f64) -> f64 {
    let z = (t - mu) / sigma;
    float::exp(-0.5 * z * z)
}

/// Converts degrees to radians.
pub fn deg_to_rad(deg: f64) -> f64 {
    deg * (PI / 180.0)
}

/// Converts radians to degrees.
pub fn rad_to_deg(rad: f64) -> f64 {
    rad * (180.0 / PI)
}
