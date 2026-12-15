//! Single-degree-of-freedom (SDOF) structural dynamics, height-dependent
//! building resonance, and elastic response spectra (Chopra, *Dynamics of
//! Structures*).
//!
//! A building of `N` storeys sways in its fundamental lateral mode with natural
//! period approximately `T_n ≈ 0.1 · N` s (code rule of thumb) and viscous
//! damping ratio `ζ ≈ 0.05`. Driven by earthquake base acceleration `a_g(t)`,
//! its relative roof displacement `u(t)` obeys:
//!
//! `u'' + 2 ζ ω_n u' + ω_n² u = -a_g(t)`, with `ω_n = 2π / T_n`.
//!
//! Integration uses the unconditionally stable Newmark average-acceleration
//! scheme (`γ = 1/2`, `β = 1/4`), which conserves mechanical energy identically
//! for undamped free vibration (`ζ = 0`).
//!
//! When crustal S-waves arrive with a dominant carrier near `1.6 Hz`
//! (`T ≈ 0.625 s`), a 6-storey mid-rise (`T_6 = 0.60 s`) sits right on the
//! resonant peak and amplifies roof drift by roughly `1 / (2ζ) ≈ 10×`, while
//! stiff 2-storey houses (`T_2 = 0.20 s`) and flexible 20-storey towers
//! (`T_20 = 2.0 s`) experience much smaller drift ratios — the frequency
//! selectivity made famous in Mexico City in 1985.

use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_math::{float, Vec2, Vec3};

pub use crate::building_row::{
    BuildingRow, BuildingRowInput, BuildingRowSnapshot, BuildingRowState,
};
use crate::error::{require_positive, QuakesError};

/// Standard inter-storey height used to convert storey count to total building
/// height (`3.0 m` per storey).
pub const STOREY_HEIGHT_M: f64 = 3.0;

/// Typical structural viscous damping ratio (`ζ = 5%` of critical).
pub const DEFAULT_DAMPING_RATIO: f64 = 0.05;

/// Approximate fundamental period per storey (`T_n ≈ 0.1 · N` s).
pub const PERIOD_PER_STOREY_S: f64 = 0.1;

/// Maximum storey count accepted by [`Building::new`].
pub const MAX_STOREYS: u32 = 200;

/// Damped single-degree-of-freedom (SDOF) oscillator integrated with the
/// Newmark average-acceleration method (`γ = 1/2`, `β = 1/4`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SdofOscillator {
    /// Undamped natural period `T_n` in seconds (`> 0`).
    pub period_s: f64,
    /// Viscous damping ratio `ζ` in `[0, 1)`.
    pub damping_ratio: f64,
    /// Relative displacement `u` in metres.
    pub u: f64,
    /// Relative velocity `u'` in m/s.
    pub v: f64,
    /// Relative acceleration `u''` in m/s².
    pub a: f64,
}

impl SdofOscillator {
    /// Creates an SDOF oscillator at rest with natural period `period_s` (s)
    /// and viscous damping ratio `damping_ratio` in `[0, 1)`.
    pub fn new(period_s: f64, damping_ratio: f64) -> Result<Self, QuakesError> {
        let period_s = require_positive("period_s", period_s)?;
        if !damping_ratio.is_finite() || !(0.0..1.0).contains(&damping_ratio) {
            return Err(QuakesError::InvalidDamping);
        }
        Ok(Self {
            period_s,
            damping_ratio,
            u: 0.0,
            v: 0.0,
            a: 0.0,
        })
    }

    /// Creates an SDOF oscillator from mass `m` (kg), lateral stiffness `k`
    /// (N/m), and viscous damping ratio `ζ ∈ [0, 1)` using `T = 2π√(m / k)`.
    pub fn from_mass_stiffness(
        mass_kg: f64,
        stiffness_n_m: f64,
        damping_ratio: f64,
    ) -> Result<Self, QuakesError> {
        let m = require_positive("mass_kg", mass_kg)?;
        let k = require_positive("stiffness_n_m", stiffness_n_m)?;
        let period_s = TAU * float::sqrt(m / k);
        Self::new(period_s, damping_ratio)
    }

    /// Sets the initial displacement `u0` (m) and velocity `v0` (m/s),
    /// computing the consistent initial acceleration `a0 = -2ζω_n v0 - ω_n² u0`.
    pub fn with_initial_state(mut self, u0: f64, v0: f64) -> Self {
        self.u = u0;
        self.v = v0;
        self.a = -self.damping_per_mass() * v0 - self.stiffness_per_mass() * u0;
        self
    }

    /// Undamped angular natural frequency `ω_n = 2π / T_n` (rad/s).
    #[inline]
    pub fn omega_n(&self) -> f64 {
        TAU / self.period_s
    }

    /// Stiffness-to-mass ratio `k / m = ω_n² = 4π² / T_n²` (s⁻²).
    #[inline]
    pub fn stiffness_per_mass(&self) -> f64 {
        let w = self.omega_n();
        w * w
    }

    /// Viscous damping-to-mass ratio `c / m = 2 ζ ω_n` (s⁻¹).
    #[inline]
    pub fn damping_per_mass(&self) -> f64 {
        2.0 * self.damping_ratio * self.omega_n()
    }

    /// Advances the oscillator by `dt` seconds under base acceleration
    /// `ground_accel_m_s2` (m/s²) using Newmark average acceleration
    /// (`γ = 1/2`, `β = 1/4`).
    #[inline]
    pub fn step_newmark(&mut self, dt: f64, ground_accel_m_s2: f64) {
        if !dt.is_finite() || dt <= 0.0 || !ground_accel_m_s2.is_finite() {
            return;
        }
        let k_m = self.stiffness_per_mass();
        let c_m = self.damping_per_mass();
        let half_dt = 0.5 * dt;
        let quarter_dt2 = 0.25 * dt * dt;

        let u_pred = self.u + dt * self.v + quarter_dt2 * self.a;
        let v_pred = self.v + half_dt * self.a;

        let denom = 1.0 + half_dt * c_m + quarter_dt2 * k_m;
        let a_next = (-ground_accel_m_s2 - c_m * v_pred - k_m * u_pred) / denom;

        self.u = u_pred + quarter_dt2 * a_next;
        self.v = v_pred + half_dt * a_next;
        self.a = a_next;
    }

    /// Specific mechanical energy `E / m = ½ v² + ½ (k / m) u²` (J/kg).
    #[inline]
    pub fn energy_per_mass(&self) -> f64 {
        0.5 * self.v * self.v + 0.5 * self.stiffness_per_mass() * self.u * self.u
    }

    /// Resets displacement, velocity, and acceleration to rest.
    pub fn reset(&mut self) {
        self.u = 0.0;
        self.v = 0.0;
        self.a = 0.0;
    }
}

/// A multi-storey building modelled as a biaxial first-mode SDOF oscillator at
/// a 3D surface footprint (`position_km`, with `z = 0` at ground level).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Building {
    /// Number of storeys (`1..=200`).
    pub storeys: u32,
    /// Footprint location `(x, y, z)` in km.
    pub position_km: Vec3,
    /// Primary horizontal SDOF oscillator (east-west / X axis).
    pub osc: SdofOscillator,
    /// Orthogonal horizontal SDOF oscillator (north-south / Y axis).
    pub osc_y: SdofOscillator,
    /// Maximum roof drift magnitude `|u|` observed so far (m).
    pub peak_drift_m: f64,
    /// Maximum roof drift ratio `|u| / (3 m · N)` observed so far.
    pub peak_drift_ratio: f64,
}

impl Building {
    /// Creates a building of `storeys` floors at `position_km` with natural
    /// period `T_n = 0.1 · storeys` s and standard `ζ = 0.05` damping.
    pub fn new(storeys: u32, position_km: Vec3) -> Result<Self, QuakesError> {
        Self::with_damping(storeys, position_km, DEFAULT_DAMPING_RATIO)
    }

    /// Creates a building with explicit viscous damping ratio `damping_ratio`.
    pub fn with_damping(
        storeys: u32,
        position_km: Vec3,
        damping_ratio: f64,
    ) -> Result<Self, QuakesError> {
        if storeys == 0 || storeys > MAX_STOREYS {
            return Err(QuakesError::InvalidStoreys);
        }
        if !position_km.x.is_finite() || !position_km.y.is_finite() || !position_km.z.is_finite() {
            return Err(QuakesError::NonFiniteParameter {
                name: "position_km",
            });
        }
        let period_s = PERIOD_PER_STOREY_S * f64::from(storeys);
        let osc = SdofOscillator::new(period_s, damping_ratio)?;
        Ok(Self {
            storeys,
            position_km,
            osc,
            osc_y: osc,
            peak_drift_m: 0.0,
            peak_drift_ratio: 0.0,
        })
    }

    /// Fundamental natural period `T_n = 0.1 · storeys` in seconds.
    #[inline]
    pub fn natural_period_s(&self) -> f64 {
        self.osc.period_s
    }

    /// Total building height `3.0 m · storeys` in metres.
    #[inline]
    pub fn height_m(&self) -> f64 {
        STOREY_HEIGHT_M * f64::from(self.storeys)
    }

    /// Instantaneous 2D horizontal roof drift vector `(u_x, u_y)` in metres.
    #[inline]
    pub fn roof_drift_vec_m(&self) -> Vec2 {
        Vec2::new(self.osc.u, self.osc_y.u)
    }

    /// Instantaneous roof drift in metres. Returns signed `osc.u` when excited
    /// purely along X, or the horizontal magnitude `√(u_x² + u_y²)` in 2D.
    #[inline]
    pub fn roof_drift_m(&self) -> f64 {
        if self.osc_y.u == 0.0 && self.osc_y.v == 0.0 {
            self.osc.u
        } else {
            float::sqrt(self.osc.u * self.osc.u + self.osc_y.u * self.osc_y.u)
        }
    }

    /// Instantaneous dimensionless roof drift ratio `|u| / (3 m · storeys)`.
    #[inline]
    pub fn drift_ratio(&self) -> f64 {
        let drift = float::sqrt(self.osc.u * self.osc.u + self.osc_y.u * self.osc_y.u);
        drift / self.height_m()
    }

    /// Advances both horizontal axes by `dt` seconds under horizontal base
    /// acceleration `(ax, ay)` (m/s²) and updates peak drift trackers.
    #[inline]
    pub fn step_accel(&mut self, dt: f64, accel_m_s2: Vec2) {
        self.osc.step_newmark(dt, accel_m_s2.x);
        self.osc_y.step_newmark(dt, accel_m_s2.y);
        let drift = float::sqrt(self.osc.u * self.osc.u + self.osc_y.u * self.osc_y.u);
        let ratio = drift / self.height_m();
        if drift > self.peak_drift_m {
            self.peak_drift_m = drift;
        }
        if ratio > self.peak_drift_ratio {
            self.peak_drift_ratio = ratio;
        }
    }

    /// Resets oscillators and peak drift statistics to rest.
    pub fn reset(&mut self) {
        self.osc.reset();
        self.osc_y.reset();
        self.peak_drift_m = 0.0;
        self.peak_drift_ratio = 0.0;
    }
}

/// Computes the elastic pseudo-acceleration response spectrum `S_a(T)` (m/s²)
/// across `periods_s` for a ground acceleration record `ground_accel_m_s2`
/// sampled at fixed step `dt_s` and viscous damping ratio `damping_ratio`.
///
/// For each natural period `T`, `S_a(T) = ω_n² · max_t |u(t)|`, where `u(t)`
/// is the Newmark average-acceleration SDOF response starting from rest.
pub fn response_spectrum(
    periods_s: &[f64],
    damping_ratio: f64,
    ground_accel_m_s2: &[f64],
    dt_s: f64,
) -> Result<Vec<f64>, QuakesError> {
    let dt = require_positive("dt_s", dt_s)?;
    if !damping_ratio.is_finite() || !(0.0..1.0).contains(&damping_ratio) {
        return Err(QuakesError::InvalidDamping);
    }
    for &ag in ground_accel_m_s2 {
        if !ag.is_finite() {
            return Err(QuakesError::NonFiniteParameter {
                name: "ground_accel_m_s2",
            });
        }
    }

    let mut spectrum = Vec::with_capacity(periods_s.len());
    for &period in periods_s {
        let mut osc = SdofOscillator::new(period, damping_ratio)?;
        let mut peak_u = 0.0_f64;
        for &ag in ground_accel_m_s2 {
            osc.step_newmark(dt, ag);
            let abs_u = float::abs(osc.u);
            if abs_u > peak_u {
                peak_u = abs_u;
            }
        }
        spectrum.push(osc.stiffness_per_mass() * peak_u);
    }
    Ok(spectrum)
}
