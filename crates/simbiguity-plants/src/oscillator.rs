//! 1D Euler–Bernoulli cantilever beam formulas, wood mechanical properties, and
//! exact analytic damped harmonic oscillator used by [`crate::sway`] and [`crate::grass`].

use core::f64::consts::{PI, TAU};

use simbiguity_math::float::{copysign, exp, sin_cos, sqrt};

use crate::error::PlantError;
use crate::species::SpeciesKind;

/// Standard sea-level air density `ρ_air`, kg/m³.
pub const AIR_DENSITY_KG_M3: f64 = 1.225;

/// First clamped-free cantilever eigenvalue `β₁L` (first positive root of
/// `cos(βL)·cosh(βL) = −1`).
pub const CANTILEVER_BETA1_L: f64 = 1.875_104_068_711_961;

/// Drag coefficient `C_d` of a circular woody stem/branch in cross-flow.
pub const BRANCH_DRAG_COEFF: f64 = 1.1;

/// Effective drag coefficient `C_d` of foliage clusters (accounts for leaf
/// streamlining/reconfiguration in wind).
pub const LEAF_DRAG_COEFF: f64 = 0.45;

/// Mechanical properties of wood governing branch natural frequency and damping.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WoodProperties {
    /// Young's modulus `E` along the grain, Pa (e.g. `12.3e9` Pa for oak).
    pub youngs_modulus_pa: f64,
    /// Wood density `ρ`, kg/m³ (e.g. `700.0` kg/m³ for oak).
    pub density_kg_m3: f64,
    /// Modal damping ratio `ζ` (`0` = undamped, `0.06..0.16` typical for leafy trees).
    pub damping_ratio: f64,
}

impl WoodProperties {
    /// Constructs and validates custom wood mechanical properties.
    pub fn new(
        youngs_modulus_pa: f64,
        density_kg_m3: f64,
        damping_ratio: f64,
    ) -> Result<Self, PlantError> {
        if !(youngs_modulus_pa.is_finite() && youngs_modulus_pa > 0.0) {
            return Err(PlantError::InvalidParameter(
                "youngs_modulus_pa must be finite and > 0",
            ));
        }
        if !(density_kg_m3.is_finite() && density_kg_m3 > 0.0) {
            return Err(PlantError::InvalidParameter(
                "density_kg_m3 must be finite and > 0",
            ));
        }
        if !(damping_ratio.is_finite() && damping_ratio >= 0.0) {
            return Err(PlantError::InvalidParameter(
                "damping_ratio must be finite and >= 0",
            ));
        }
        Ok(Self {
            youngs_modulus_pa,
            density_kg_m3,
            damping_ratio,
        })
    }

    /// Loads `youngs_modulus` and `density` from [`simbiguity_materials`]
    /// (e.g. `"oak"`, `"pine"`), scaling the structural loss factor into a
    /// leafy-branch modal damping ratio.
    pub fn from_catalog(id: &str) -> Result<Self, PlantError> {
        let (youngs_modulus, density, loss_factor) =
            simbiguity_materials::find_elastic_mechanics(id).map_err(|e| match e {
                simbiguity_materials::MaterialError::NoData(_) => {
                    PlantError::InvalidParameter("material has no elastic data")
                }
                _ => PlantError::InvalidParameter("unknown material id in catalog"),
            })?;
        let damping = (loss_factor * 8.0).clamp(0.04, 0.28);
        Self::new(youngs_modulus, density, damping)
    }

    /// Returns representative wood mechanical properties for a botanical species,
    /// drawing oak and pine directly from [`simbiguity_materials`].
    pub fn for_species(kind: SpeciesKind) -> Self {
        match kind {
            SpeciesKind::Oak => Self::from_catalog("oak").unwrap_or(Self {
                youngs_modulus_pa: 12.3e9,
                density_kg_m3: 700.0,
                damping_ratio: 0.08,
            }),
            SpeciesKind::Pine => Self::from_catalog("pine").unwrap_or(Self {
                youngs_modulus_pa: 8.5e9,
                density_kg_m3: 500.0,
                damping_ratio: 0.08,
            }),
            SpeciesKind::Birch => Self {
                youngs_modulus_pa: 10.5e9,
                density_kg_m3: 620.0,
                damping_ratio: 0.075,
            },
            SpeciesKind::Maple => Self {
                youngs_modulus_pa: 10.8e9,
                density_kg_m3: 630.0,
                damping_ratio: 0.085,
            },
            SpeciesKind::Apple => Self {
                youngs_modulus_pa: 9.5e9,
                density_kg_m3: 680.0,
                damping_ratio: 0.09,
            },
            SpeciesKind::Hedge => Self {
                youngs_modulus_pa: 7.5e9,
                density_kg_m3: 600.0,
                damping_ratio: 0.11,
            },
            SpeciesKind::Beech => Self {
                youngs_modulus_pa: 13.8e9,
                density_kg_m3: 710.0,
                damping_ratio: 0.08,
            },
        }
    }
}

/// First bending-mode natural frequency (Hz) of a circular cantilever beam:
///
/// ```text
/// f₁ = (β₁L)² / (2π) · √(E · I / (ρ · A · L⁴))
/// ```
///
/// where `A = π r²` and `I = π r⁴ / 4`. Returns `0.0` if any input is non-positive
/// or non-finite.
pub fn cantilever_first_mode_hz(
    length_m: f64,
    radius_m: f64,
    youngs_modulus_pa: f64,
    density_kg_m3: f64,
) -> f64 {
    if !(length_m.is_finite()
        && length_m > 0.0
        && radius_m.is_finite()
        && radius_m > 0.0
        && youngs_modulus_pa.is_finite()
        && youngs_modulus_pa > 0.0
        && density_kg_m3.is_finite()
        && density_kg_m3 > 0.0)
    {
        return 0.0;
    }
    let area = PI * radius_m * radius_m;
    let second_moment = 0.25 * PI * radius_m * radius_m * radius_m * radius_m;
    let l2 = length_m * length_m;
    let l4 = l2 * l2;
    let beta_sq = CANTILEVER_BETA1_L * CANTILEVER_BETA1_L;
    (beta_sq / TAU) * sqrt((youngs_modulus_pa * second_moment) / (density_kg_m3 * area * l4))
}

/// Exact Euler–Bernoulli static tip deflection (m) of a uniform circular
/// cantilever of length `length_m` and radius `radius_m` under uniform
/// cross-flow wind of speed `wind_speed_m_s`.
pub fn euler_bernoulli_drag_deflection_m(
    length_m: f64,
    radius_m: f64,
    youngs_modulus_pa: f64,
    wind_speed_m_s: f64,
) -> f64 {
    if !(length_m > 0.0 && radius_m > 0.0 && youngs_modulus_pa > 0.0) {
        return 0.0;
    }
    let q = 0.5
        * AIR_DENSITY_KG_M3
        * BRANCH_DRAG_COEFF
        * (2.0 * radius_m)
        * wind_speed_m_s
        * wind_speed_m_s;
    let second_moment = 0.25 * PI * radius_m * radius_m * radius_m * radius_m;
    let l2 = length_m * length_m;
    let l4 = l2 * l2;
    q * l4 / (8.0 * youngs_modulus_pa * second_moment)
}

/// Exact analytic 1D damped harmonic oscillator:
/// `ẍ + 2ζω₀ ẋ + ω₀² x = a_ext`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModalOscillator {
    /// Displacement `x`, metres (or dimensionless bend).
    pub x: f64,
    /// Velocity `ẋ`, m/s (or 1/s).
    pub v: f64,
    /// Undamped angular natural frequency `ω₀ = 2π f`, rad/s.
    pub omega: f64,
    /// Damping ratio `ζ >= 0`.
    pub damping_ratio: f64,
}

impl ModalOscillator {
    /// Creates an oscillator at rest with natural frequency `freq_hz` and `damping_ratio`.
    pub fn new(freq_hz: f64, damping_ratio: f64) -> Self {
        Self::from_omega(TAU * freq_hz.max(0.0), damping_ratio.max(0.0))
    }

    /// Creates an oscillator at rest with angular frequency `omega` (rad/s).
    pub fn from_omega(omega: f64, damping_ratio: f64) -> Self {
        Self {
            x: 0.0,
            v: 0.0,
            omega: omega.max(0.0),
            damping_ratio: damping_ratio.max(0.0),
        }
    }

    /// Resets displacement and velocity to zero.
    pub fn reset(&mut self) {
        self.x = 0.0;
        self.v = 0.0;
    }

    /// Specific mechanical energy `½ v² + ½ ω₀² x²`.
    pub fn energy(&self) -> f64 {
        0.5 * (self.v * self.v + self.omega * self.omega * self.x * self.x)
    }

    /// Advances the oscillator by `dt` seconds under constant external
    /// acceleration `accel = F / m`, using the closed-form analytic solution.
    pub fn step(&mut self, dt: f64, accel: f64) {
        if !(dt.is_finite() && dt > 0.0) || !(self.omega.is_finite() && self.omega > 1e-12) {
            return;
        }
        let a = if accel.is_finite() { accel } else { 0.0 };
        let w = self.omega;
        let z = self.damping_ratio;
        let x_eq = a / (w * w);
        let u0 = self.x - x_eq;
        let v0 = self.v;

        let (u1, v1) = if z == 0.0 {
            let p0 = w * u0;
            let q0 = v0;
            let r0_sq = p0 * p0 + q0 * q0;
            let (s, c) = sin_cos(w * dt);
            let p1 = p0 * c + q0 * s;
            let q1 = -p0 * s + q0 * c;
            let r1_sq = p1 * p1 + q1 * q1;
            let scale = if r1_sq > 0.0 {
                sqrt(r0_sq / r1_sq)
            } else {
                1.0
            };
            let mut u = (p1 * scale) / w;
            let mut v = q1 * scale;
            // Snap the dominant component onto the invariant circle (w*u)^2 + v^2 = r0^2
            // so dividing by `w` introduces zero secular energy drift over 10 000+ steps.
            if r0_sq > 0.0 {
                let wu = w * u;
                if v * v >= wu * wu {
                    let rem = r0_sq - wu * wu;
                    if rem >= 0.0 {
                        v = copysign(sqrt(rem), v);
                    }
                } else {
                    let rem = r0_sq - v * v;
                    if rem >= 0.0 {
                        let base = copysign(sqrt(rem) / w, u);
                        let e_base = (w * base) * (w * base) + v * v;
                        let alt = f64::from_bits(if e_base < r0_sq {
                            base.to_bits().saturating_add(1)
                        } else {
                            base.to_bits().saturating_sub(1)
                        });
                        let e_alt = (w * alt) * (w * alt) + v * v;
                        u = if (e_alt - r0_sq).abs() < (e_base - r0_sq).abs() {
                            alt
                        } else {
                            base
                        };
                    }
                }
            }
            (u, v)
        } else if z < 1.0 - 1e-7 {
            let gamma = z * w;
            let wd = w * sqrt(1.0 - z * z);
            let decay = exp(-gamma * dt);
            let (s, c) = sin_cos(wd * dt);
            let u = decay * (u0 * c + ((v0 + gamma * u0) / wd) * s);
            let v = decay * (v0 * c - ((gamma * v0 + w * w * u0) / wd) * s);
            (u, v)
        } else if z <= 1.0 + 1e-7 {
            let decay = exp(-w * dt);
            let b = v0 + w * u0;
            (decay * (u0 + b * dt), decay * (v0 - w * b * dt))
        } else {
            let r = w * sqrt(z * z - 1.0);
            let l1 = -z * w + r;
            let l2 = -z * w - r;
            let denom = l1 - l2;
            let c1 = (v0 - l2 * u0) / denom;
            let c2 = (l1 * u0 - v0) / denom;
            let e1 = exp(l1 * dt);
            let e2 = exp(l2 * dt);
            (c1 * e1 + c2 * e2, c1 * l1 * e1 + c2 * l2 * e2)
        };

        self.x = x_eq + u1;
        self.v = v1;
    }
}
