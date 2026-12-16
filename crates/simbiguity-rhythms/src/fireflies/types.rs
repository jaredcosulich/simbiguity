//! Types, parameter validation, and pure Mirollo–Strogatz / Ermentrout math
//! for spatial pulse-coupled firefly swarms.

use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_math::{float, Vec3};

use crate::error::{check_non_negative, check_positive, RhythmsError};

#[inline]
pub(crate) fn clamp_f64(x: f64, lo: f64, hi: f64) -> f64 {
    if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

#[inline]
pub(crate) fn wrap_unit(phi: f64) -> f64 {
    let r = phi - float::floor(phi);
    if !(0.0..1.0).contains(&r) {
        0.0
    } else {
        r
    }
}

/// Mirollo–Strogatz strictly concave state function
/// `f_b(φ) = (1 / b) ln(1 + (e^b − 1) φ)` for `φ ∈ [0, 1]` and `b > 0`.
pub fn state_function(phi: f64, concavity: f64) -> f64 {
    let p = clamp_f64(phi, 0.0, 1.0);
    if concavity <= 1e-9 {
        return p;
    }
    let exp_b_minus_1 = float::exp(concavity) - 1.0;
    float::ln(1.0 + exp_b_minus_1 * p) / concavity
}

/// Inverse Mirollo–Strogatz state function
/// `g_b(x) = (e^{b x} − 1) / (e^b − 1)` for `x ∈ [0, 1]` and `b > 0`.
pub fn inverse_state_function(x: f64, concavity: f64) -> f64 {
    let clamped = clamp_f64(x, 0.0, 1.0);
    if concavity <= 1e-9 {
        return clamped;
    }
    let exp_b_minus_1 = float::exp(concavity) - 1.0;
    (float::exp(concavity * clamped) - 1.0) / exp_b_minus_1
}

#[inline]
pub(crate) fn ms_affine(delta_x: f64, concavity: f64, exp_b_minus_1: f64) -> (f64, f64) {
    if delta_x >= 1.0 {
        return (1.0, 1.0);
    }
    if concavity <= 1e-9 {
        return (1.0, delta_x);
    }
    let alpha = float::exp(concavity * delta_x);
    let beta = (alpha - 1.0) / exp_b_minus_1;
    (alpha, beta)
}

#[inline]
pub(crate) fn adapt_frequency(
    freq: &mut f64,
    natural_freq: f64,
    pre_phi: f64,
    weight: f64,
    params: FireflyParams,
) {
    let delta_f = -params.adaptation_rate * weight * natural_freq * float::sin(TAU * pre_phi);
    let lo = natural_freq * params.min_frequency_ratio;
    let hi = natural_freq * params.max_frequency_ratio;
    *freq = clamp_f64(*freq + delta_f, lo, hi);
}

/// Parameters controlling a pulse-coupled firefly [`Swarm`](super::Swarm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FireflyParams {
    /// Mean natural flash period `T₀` in seconds (`> 0`).
    pub natural_period_s: f64,
    /// Relative standard deviation of natural periods across fireflies (`>= 0`).
    pub period_spread: f64,
    /// Mirollo–Strogatz pulse strength `ε` per visible flash (`>= 0`).
    pub epsilon: f64,
    /// Concavity `b > 0` of the state function `f_b(φ)`.
    pub concavity: f64,
    /// Sight range in metres (`> 0`, or `f64::INFINITY` for all-to-all visibility).
    pub visibility_radius: f64,
    /// Ermentrout (1991) frequency adaptation gain (`>= 0`; `0` disables adaptation).
    pub adaptation_rate: f64,
    /// Lower frequency clamp `f_min / f₀` in `(0, 1]` for Ermentrout adaptation.
    pub min_frequency_ratio: f64,
    /// Upper frequency clamp `f_max / f₀` (`>= 1`) for Ermentrout adaptation.
    pub max_frequency_ratio: f64,
    /// Exponential visual decay time constant of a flash in seconds (`> 0`).
    pub flash_decay_s: f64,
    /// Post-flash refractory interval in seconds (`>= 0`) during which phase
    /// advances are ignored.
    pub refractory_s: f64,
}

impl Default for FireflyParams {
    fn default() -> Self {
        Self {
            natural_period_s: 1.0,
            period_spread: 0.0,
            epsilon: 0.05,
            concavity: 3.0,
            visibility_radius: f64::INFINITY,
            adaptation_rate: 0.0,
            min_frequency_ratio: 0.65,
            max_frequency_ratio: 1.50,
            flash_decay_s: 0.12,
            refractory_s: 0.04,
        }
    }
}

impl FireflyParams {
    /// Pure Mirollo–Strogatz (1990) all-to-all pulse-coupled parameters.
    pub fn mirollo_strogatz(epsilon: f64) -> Self {
        Self {
            epsilon,
            ..Self::default()
        }
    }

    /// Ermentrout (1991) frequency-adapting parameters suitable for torch
    /// entrainment and heterogeneous swarms.
    pub fn ermentrout(epsilon: f64, adaptation_rate: f64) -> Self {
        Self {
            epsilon,
            adaptation_rate,
            ..Self::default()
        }
    }

    /// Validates all parameter domains.
    pub fn validate(&self) -> Result<(), RhythmsError> {
        check_positive("natural_period_s", self.natural_period_s)?;
        check_non_negative("period_spread", self.period_spread)?;
        check_non_negative("epsilon", self.epsilon)?;
        check_positive("concavity", self.concavity)?;
        if self.visibility_radius.is_nan() || self.visibility_radius <= 0.0 {
            return Err(RhythmsError::InvalidParameter {
                name: "visibility_radius",
                value: self.visibility_radius,
            });
        }
        check_non_negative("adaptation_rate", self.adaptation_rate)?;
        if !self.min_frequency_ratio.is_finite()
            || self.min_frequency_ratio <= 0.0
            || self.min_frequency_ratio > 1.0
        {
            return Err(RhythmsError::InvalidParameter {
                name: "min_frequency_ratio",
                value: self.min_frequency_ratio,
            });
        }
        if !self.max_frequency_ratio.is_finite() || self.max_frequency_ratio < 1.0 {
            return Err(RhythmsError::InvalidParameter {
                name: "max_frequency_ratio",
                value: self.max_frequency_ratio,
            });
        }
        check_positive("flash_decay_s", self.flash_decay_s)?;
        check_non_negative("refractory_s", self.refractory_s)?;
        Ok(())
    }
}

/// An external periodic light source (torch or LED) that pulses the swarm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LedSource {
    /// World position, or `None` for a globally visible beacon.
    pub position: Option<Vec3>,
    /// Flash period in seconds (`> 0`).
    pub period_s: f64,
    /// Current normalized phase in `[0, 1)`.
    pub phase: f64,
    /// Pulse strength delivered to each firefly that sees the flash.
    pub strength: f64,
    /// Current emissive flash intensity in `[0, 1]`.
    pub flash_intensity: f64,
    /// Whether the beacon is currently flashing.
    pub enabled: bool,
}

/// An axis-aligned box occluder blocking line-of-sight between two positions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineOccluder {
    /// Minimum corner `(x, y, z)` in metres.
    pub min: Vec3,
    /// Maximum corner `(x, y, z)` in metres.
    pub max: Vec3,
}

impl LineOccluder {
    /// Creates a validated axis-aligned line-of-sight occluder box.
    pub fn new(min: Vec3, max: Vec3) -> Result<Self, RhythmsError> {
        if !min.is_finite() || !max.is_finite() {
            return Err(RhythmsError::InvalidParameter {
                name: "occluder",
                value: f64::NAN,
            });
        }
        Ok(Self {
            min: Vec3::new(min.x.min(max.x), min.y.min(max.y), min.z.min(max.z)),
            max: Vec3::new(min.x.max(max.x), min.y.max(max.y), min.z.max(max.z)),
        })
    }

    /// Returns `true` when the line segment `a → b` intersects this box.
    pub fn blocks(&self, a: Vec3, b: Vec3) -> bool {
        let d = b - a;
        let mut tmin = 0.0_f64;
        let mut tmax = 1.0_f64;
        for (orig, dir, lo, hi) in [
            (a.x, d.x, self.min.x, self.max.x),
            (a.y, d.y, self.min.y, self.max.y),
            (a.z, d.z, self.min.z, self.max.z),
        ] {
            if dir.abs() < 1e-12 {
                if orig < lo || orig > hi {
                    return false;
                }
            } else {
                let inv = 1.0 / dir;
                let mut t1 = (lo - orig) * inv;
                let mut t2 = (hi - orig) * inv;
                if t1 > t2 {
                    core::mem::swap(&mut t1, &mut t2);
                }
                tmin = tmin.max(t1);
                tmax = tmax.min(t2);
                if tmin > tmax {
                    return false;
                }
            }
        }
        true
    }
}

/// Observable state of a pulse-coupled firefly [`Swarm`](super::Swarm).
#[derive(Debug, Clone, PartialEq)]
pub struct SwarmState {
    /// Elapsed simulation time in seconds.
    pub time: f64,
    /// Firefly world positions in metres.
    pub positions: Vec<Vec3>,
    /// Current normalized phases `φᵢ ∈ [0, 1)`.
    pub phases: Vec<f64>,
    /// Current adaptive frequencies `fᵢ` in Hz.
    pub frequencies: Vec<f64>,
    /// Baseline natural frequencies `f₀,ᵢ` in Hz.
    pub natural_frequencies: Vec<f64>,
    /// Current emissive flash intensities in `[0, 1]`.
    pub flashes: Vec<f64>,
    /// Active swarm parameters.
    pub params: FireflyParams,
    /// External periodic LED / torch sources.
    pub leds: Vec<LedSource>,
    /// Axis-aligned line-of-sight occluders.
    pub occluders: Vec<LineOccluder>,
}

/// Control inputs applied to a [`Swarm`](super::Swarm) between steps.
#[derive(Debug, Clone, PartialEq)]
pub enum SwarmInput {
    /// Updates the Mirollo–Strogatz pulse strength `ε >= 0`.
    SetEpsilon(f64),
    /// Updates the visibility radius in metres (`> 0` or `f64::INFINITY`).
    SetVisibilityRadius(f64),
    /// Updates the Ermentrout frequency adaptation rate (`>= 0`).
    SetAdaptationRate(f64),
    /// Adds a periodic flashing LED/torch source.
    AddLed {
        /// Flash period in seconds (`> 0`).
        period_s: f64,
        /// Optional world position (`None` = globally visible).
        position: Option<Vec3>,
        /// Pulse strength (`>= 0`).
        strength: f64,
    },
    /// Updates an existing LED's flash period in seconds.
    SetLedPeriod {
        /// LED index.
        index: usize,
        /// New period in seconds (`> 0`).
        period_s: f64,
    },
    /// Enables or disables an existing LED.
    SetLedEnabled {
        /// LED index.
        index: usize,
        /// Whether the LED flashes.
        enabled: bool,
    },
    /// Removes all LED sources.
    ClearLeds,
    /// Appends a line-of-sight occluder box.
    AddOccluder(LineOccluder),
    /// Removes all line-of-sight occluders.
    ClearOccluders,
    /// Shifts one firefly's normalized phase by `delta` (wrapped to `[0, 1)`).
    NudgePhase {
        /// Firefly index.
        index: usize,
        /// Normalized phase delta.
        delta: f64,
    },
}
