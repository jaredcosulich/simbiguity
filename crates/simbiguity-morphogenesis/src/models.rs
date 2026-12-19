//! Two-species reaction–diffusion kinetic models.
//!
//! Each model defines local reaction rates `(f(u, v), g(u, v))`, scalar
//! diffusion coefficients `(D_u, D_v)`, the homogeneous steady state `(u*, v*)`,
//! and the exact `2 × 2` Jacobian at `(u*, v*)` used by [`crate::stability`].

use simbiguity_math::{float, F64x2};

use crate::MorphogenesisError;

/// Exact `2 × 2` reaction Jacobian evaluated at a homogeneous steady state
/// `(u*, v*)`:
///
/// ```text
/// J = [ f_u  f_v ]
///     [ g_u  g_v ]
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Jacobian {
    /// Partial derivative `∂f/∂u` at `(u*, v*)`.
    pub f_u: f64,
    /// Partial derivative `∂f/∂v` at `(u*, v*)`.
    pub f_v: f64,
    /// Partial derivative `∂g/∂u` at `(u*, v*)`.
    pub g_u: f64,
    /// Partial derivative `∂g/∂v` at `(u*, v*)`.
    pub g_v: f64,
}

impl Jacobian {
    /// Trace `f_u + g_v`.
    #[inline]
    pub fn trace(self) -> f64 {
        self.f_u + self.g_v
    }

    /// Determinant `f_u * g_v - f_v * g_u`.
    #[inline]
    pub fn det(self) -> f64 {
        self.f_u * self.g_v - self.f_v * self.g_u
    }
}

/// Validates that `value` is finite and strictly positive.
pub(crate) fn check_positive(name: &'static str, value: f64) -> Result<f64, MorphogenesisError> {
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        Err(MorphogenesisError::InvalidParameter { name, value })
    }
}

/// Validates that `value` is finite and non-negative.
pub(crate) fn check_non_negative(
    name: &'static str,
    value: f64,
) -> Result<f64, MorphogenesisError> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(MorphogenesisError::InvalidParameter { name, value })
    }
}

/// Gray–Scott substrate–activator reaction–diffusion model (Gray & Scott 1983;
/// Pearson 1993):
///
/// ```text
/// ∂u/∂t = D_u ∇²u − u v² + F (1 − u)
/// ∂v/∂t = D_v ∇²v + u v² − (F + k) v
/// ```
///
/// Here `u` is the faster-diffusing substrate (feed rate `F`) and `v` is the
/// slower-diffusing autocatalytic species (kill rate `k`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GrayScott {
    /// Feed rate `F > 0` replenishing substrate `u` toward `1`.
    pub feed: f64,
    /// Kill rate `k > 0` converting `v` into an inert product.
    pub kill: f64,
    /// Substrate diffusion coefficient `D_u > 0`.
    pub d_u: f64,
    /// Activator diffusion coefficient `D_v > 0`.
    pub d_v: f64,
}

impl GrayScott {
    /// Constructs a validated Gray–Scott model.
    pub fn new(feed: f64, kill: f64, d_u: f64, d_v: f64) -> Result<Self, MorphogenesisError> {
        Ok(Self {
            feed: check_positive("feed", feed)?,
            kill: check_positive("kill", kill)?,
            d_u: check_positive("d_u", d_u)?,
            d_v: check_positive("d_v", d_v)?,
        })
    }

    /// Evaluates the local reaction rates `(f(u, v), g(u, v))`.
    #[inline]
    pub fn react(&self, u: f64, v: f64) -> (f64, f64) {
        let uvv = u * v * v;
        let du = -uvv + self.feed * (1.0 - u);
        let dv = uvv - (self.feed + self.kill) * v;
        (du, dv)
    }

    /// Two-lane SIMD [`Self::react`], bit-identical per lane.
    #[inline(always)]
    pub fn react_x2(&self, u: F64x2, v: F64x2) -> (F64x2, F64x2) {
        let uvv = u * v * v;
        let du = -uvv + F64x2::splat(self.feed) * (F64x2::splat(1.0) - u);
        let dv = uvv - F64x2::splat(self.feed + self.kill) * v;
        (du, dv)
    }

    /// The trivial homogeneous steady state `(u*, v*) = (1, 0)`.
    #[inline]
    pub fn trivial_steady_state(&self) -> (f64, f64) {
        (1.0, 0.0)
    }

    /// The non-trivial upper-branch homogeneous steady state `(u*, v*)` when
    /// `1 - 4 (F + k)² / F >= 0`, or `None` when only the trivial state exists.
    pub fn nontrivial_steady_state(&self) -> Option<(f64, f64)> {
        let fk = self.feed + self.kill;
        let disc = 1.0 - 4.0 * fk * fk / self.feed;
        if disc < 0.0 {
            return None;
        }
        let u_star = 0.5 * (1.0 - float::sqrt(disc));
        let v_star = self.feed * (1.0 - u_star) / fk;
        Some((u_star, v_star))
    }

    /// Primary homogeneous steady state used for initialization: `(1, 0)`.
    ///
    /// Gray–Scott patterns are typically excited from `(1, 0)` with finite
    /// localized seeds; linear stability analysis in [`crate::stability`] uses
    /// [`Self::nontrivial_steady_state`] when present and falls back to `(1, 0)`.
    #[inline]
    pub fn steady_state(&self) -> (f64, f64) {
        self.trivial_steady_state()
    }

    /// Exact reaction Jacobian evaluated at `(u, v)`.
    #[inline]
    pub fn jacobian_at(&self, u: f64, v: f64) -> Jacobian {
        let vv = v * v;
        let two_uv = 2.0 * u * v;
        Jacobian {
            f_u: -vv - self.feed,
            f_v: -two_uv,
            g_u: vv,
            g_v: two_uv - (self.feed + self.kill),
        }
    }

    /// Reaction Jacobian at the non-trivial steady state if it exists, otherwise
    /// at the trivial steady state `(1, 0)`.
    pub fn jacobian(&self) -> Jacobian {
        let (u, v) = self
            .nontrivial_steady_state()
            .unwrap_or_else(|| self.trivial_steady_state());
        self.jacobian_at(u, v)
    }
}

/// Schnakenberg trimolecular reaction–diffusion model (Schnakenberg 1979;
/// Murray 2003):
///
/// ```text
/// ∂u/∂t = γ (a − u + u² v) + D_u ∇²u
/// ∂v/∂t = γ (b − u² v)     + D_v ∇²v
/// ```
///
/// Here `u` is the slow-diffusing activator and `v` is the fast-diffusing
/// substrate/inhibitor (`D_v > D_u` for Turing patterns).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Schnakenberg {
    /// Constant production rate `a >= 0` of activator `u`.
    pub a: f64,
    /// Constant production rate `b > 0` of substrate `v`.
    pub b: f64,
    /// Dimensionless reaction scale `γ > 0` (scales pattern wavenumber as `√γ`).
    pub gamma: f64,
    /// Activator diffusion coefficient `D_u > 0`.
    pub d_u: f64,
    /// Inhibitor/substrate diffusion coefficient `D_v > 0`.
    pub d_v: f64,
}

impl Schnakenberg {
    /// Constructs a validated Schnakenberg model.
    pub fn new(a: f64, b: f64, gamma: f64, d_u: f64, d_v: f64) -> Result<Self, MorphogenesisError> {
        let a = check_non_negative("a", a)?;
        let b = check_positive("b", b)?;
        let _ = check_positive("a + b", a + b)?;
        Ok(Self {
            a,
            b,
            gamma: check_positive("gamma", gamma)?,
            d_u: check_positive("d_u", d_u)?,
            d_v: check_positive("d_v", d_v)?,
        })
    }

    /// Evaluates the local reaction rates `(f(u, v), g(u, v))`.
    #[inline]
    pub fn react(&self, u: f64, v: f64) -> (f64, f64) {
        let u2v = u * u * v;
        let du = self.gamma * (self.a - u + u2v);
        let dv = self.gamma * (self.b - u2v);
        (du, dv)
    }

    /// Two-lane SIMD [`Self::react`], bit-identical per lane.
    #[inline(always)]
    pub fn react_x2(&self, u: F64x2, v: F64x2) -> (F64x2, F64x2) {
        let u2v = u * u * v;
        let g = F64x2::splat(self.gamma);
        let du = g * (F64x2::splat(self.a) - u + u2v);
        let dv = g * (F64x2::splat(self.b) - u2v);
        (du, dv)
    }

    /// Unique homogeneous steady state `u* = a + b`, `v* = b / (a + b)²`.
    #[inline]
    pub fn steady_state(&self) -> (f64, f64) {
        let u_star = self.a + self.b;
        let v_star = self.b / (u_star * u_star);
        (u_star, v_star)
    }

    /// Exact reaction Jacobian at `(u*, v*)`.
    #[inline]
    pub fn jacobian(&self) -> Jacobian {
        let u_star = self.a + self.b;
        let u2 = u_star * u_star;
        Jacobian {
            f_u: self.gamma * ((self.b - self.a) / u_star),
            f_v: self.gamma * u2,
            g_u: self.gamma * (-2.0 * self.b / u_star),
            g_v: -self.gamma * u2,
        }
    }
}

/// Gierer–Meinhardt activator–inhibitor model (Gierer & Meinhardt 1972) with
/// optional activator saturation `κ >= 0`:
///
/// ```text
/// ∂u/∂t = γ (ρ₀ + u² / (v (1 + κ u²)) − μ_u u) + D_u ∇²u
/// ∂v/∂t = γ (u² − μ_v v)                        + D_v ∇²v
/// ```
///
/// Here `u` is the short-range self-enhancing activator (`D_u`) and `v` is the
/// long-range inhibitor (`D_v > D_u`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GiererMeinhardt {
    /// Basal activator production `ρ₀ >= 0`.
    pub rho_0: f64,
    /// Activator decay rate `μ_u > 0`.
    pub mu_u: f64,
    /// Inhibitor decay rate `μ_v > 0`.
    pub mu_v: f64,
    /// Activator self-activation saturation `κ >= 0` (`0` = classical unsaturated).
    pub kappa: f64,
    /// Reaction rate scale `γ > 0`.
    pub gamma: f64,
    /// Activator diffusion coefficient `D_u > 0`.
    pub d_u: f64,
    /// Inhibitor diffusion coefficient `D_v > 0`.
    pub d_v: f64,
}

impl GiererMeinhardt {
    /// Constructs a validated Gierer–Meinhardt model.
    pub fn new(
        rho_0: f64,
        mu_u: f64,
        mu_v: f64,
        kappa: f64,
        gamma: f64,
        d_u: f64,
        d_v: f64,
    ) -> Result<Self, MorphogenesisError> {
        Ok(Self {
            rho_0: check_non_negative("rho_0", rho_0)?,
            mu_u: check_positive("mu_u", mu_u)?,
            mu_v: check_positive("mu_v", mu_v)?,
            kappa: check_non_negative("kappa", kappa)?,
            gamma: check_positive("gamma", gamma)?,
            d_u: check_positive("d_u", d_u)?,
            d_v: check_positive("d_v", d_v)?,
        })
    }

    /// Evaluates the local reaction rates `(f(u, v), g(u, v))`.
    ///
    /// Clamps the denominator `v` above `1e-9` only to prevent division by zero
    /// under extreme user-applied perturbations.
    #[inline]
    pub fn react(&self, u: f64, v: f64) -> (f64, f64) {
        let u2 = u * u;
        let denom = (if v > 1e-9 { v } else { 1e-9 }) * (1.0 + self.kappa * u2);
        let du = self.gamma * (self.rho_0 + u2 / denom - self.mu_u * u);
        let dv = self.gamma * (u2 - self.mu_v * v);
        (du, dv)
    }

    /// Two-lane SIMD [`Self::react`], bit-identical per lane.
    #[inline(always)]
    pub fn react_x2(&self, u: F64x2, v: F64x2) -> (F64x2, F64x2) {
        let u2 = u * u;
        let v_clamped = v.max(F64x2::splat(1e-9));
        let denom = v_clamped * (F64x2::splat(1.0) + F64x2::splat(self.kappa) * u2);
        let g = F64x2::splat(self.gamma);
        let du = g * (F64x2::splat(self.rho_0) + u2 / denom - F64x2::splat(self.mu_u) * u);
        let dv = g * (u2 - F64x2::splat(self.mu_v) * v);
        (du, dv)
    }

    /// Unique positive homogeneous steady state `(u*, v*)`.
    ///
    /// When `kappa == 0`, `u* = (ρ₀ + μ_v) / μ_u` and `v* = (u*)² / μ_v`.
    /// For `kappa > 0`, solves `ρ₀ + μ_v / (1 + κ u²) − μ_u u = 0` deterministically
    /// with Newton–Raphson iteration.
    pub fn steady_state(&self) -> (f64, f64) {
        let mut u = (self.rho_0 + self.mu_v) / self.mu_u;
        if self.kappa > 0.0 {
            for _ in 0..16 {
                let s = 1.0 + self.kappa * u * u;
                let f = self.rho_0 + self.mu_v / s - self.mu_u * u;
                let df = -2.0 * self.mu_v * self.kappa * u / (s * s) - self.mu_u;
                let next = u - f / df;
                if (next - u).abs() <= 1e-15 * (1.0 + u.abs()) {
                    u = next;
                    break;
                }
                u = if next > 1e-9 { next } else { 0.5 * u };
            }
        }
        let v = (u * u) / self.mu_v;
        (u, v)
    }

    /// Exact reaction Jacobian at `(u*, v*)`.
    pub fn jacobian(&self) -> Jacobian {
        let (u, v) = self.steady_state();
        let u2 = u * u;
        let s = 1.0 + self.kappa * u2;
        Jacobian {
            f_u: self.gamma * (2.0 * u / (v * s * s) - self.mu_u),
            f_v: -self.gamma * (u2 / (v * v * s)),
            g_u: self.gamma * (2.0 * u),
            g_v: -self.gamma * self.mu_v,
        }
    }
}

/// Polymorphic reaction–diffusion model supported by [`crate::Pattern`] and
/// [`crate::stability`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Model {
    /// Gray–Scott substrate–activator kinetics.
    GrayScott(GrayScott),
    /// Schnakenberg trimolecular activator–substrate kinetics.
    Schnakenberg(Schnakenberg),
    /// Gierer–Meinhardt activator–inhibitor kinetics.
    GiererMeinhardt(GiererMeinhardt),
}

impl Model {
    /// Evaluates the local reaction rates `(f(u, v), g(u, v))`.
    #[inline]
    pub fn react(&self, u: f64, v: f64) -> (f64, f64) {
        match self {
            Model::GrayScott(m) => m.react(u, v),
            Model::Schnakenberg(m) => m.react(u, v),
            Model::GiererMeinhardt(m) => m.react(u, v),
        }
    }

    /// Two-lane SIMD [`Self::react`], bit-identical per lane.
    #[inline]
    pub fn react_x2(&self, u: F64x2, v: F64x2) -> (F64x2, F64x2) {
        match self {
            Model::GrayScott(m) => m.react_x2(u, v),
            Model::Schnakenberg(m) => m.react_x2(u, v),
            Model::GiererMeinhardt(m) => m.react_x2(u, v),
        }
    }

    /// Returns `(D_u, D_v)`.
    #[inline]
    pub fn diffusions(&self) -> (f64, f64) {
        match self {
            Model::GrayScott(m) => (m.d_u, m.d_v),
            Model::Schnakenberg(m) => (m.d_u, m.d_v),
            Model::GiererMeinhardt(m) => (m.d_u, m.d_v),
        }
    }

    /// Returns the diffusion ratio of the faster-diffusing inhibitor/substrate
    /// to the slower-diffusing activator (`D_v / D_u` for Schnakenberg and
    /// Gierer–Meinhardt, `D_u / D_v` for Gray–Scott).
    #[inline]
    pub fn diffusion_ratio(&self) -> f64 {
        match self {
            Model::GrayScott(m) => m.d_u / m.d_v,
            Model::Schnakenberg(m) => m.d_v / m.d_u,
            Model::GiererMeinhardt(m) => m.d_v / m.d_u,
        }
    }

    /// Returns a copy of the model with the inhibitor-to-activator diffusion
    /// ratio set to `ratio > 0` (keeping the activator diffusivity fixed).
    pub fn with_diffusion_ratio(&self, ratio: f64) -> Result<Self, MorphogenesisError> {
        let ratio = check_positive("diffusion_ratio", ratio)?;
        Ok(match *self {
            Model::GrayScott(mut m) => {
                m.d_u = m.d_v * ratio;
                Model::GrayScott(m)
            }
            Model::Schnakenberg(mut m) => {
                m.d_v = m.d_u * ratio;
                Model::Schnakenberg(m)
            }
            Model::GiererMeinhardt(mut m) => {
                m.d_v = m.d_u * ratio;
                Model::GiererMeinhardt(m)
            }
        })
    }

    /// Returns the homogeneous steady state `(u*, v*)` used for uniform
    /// initialization.
    #[inline]
    pub fn steady_state(&self) -> (f64, f64) {
        match self {
            Model::GrayScott(m) => m.steady_state(),
            Model::Schnakenberg(m) => m.steady_state(),
            Model::GiererMeinhardt(m) => m.steady_state(),
        }
    }

    /// Exact `2 × 2` reaction Jacobian at the linear-stability steady state.
    #[inline]
    pub fn jacobian(&self) -> Jacobian {
        match self {
            Model::GrayScott(m) => m.jacobian(),
            Model::Schnakenberg(m) => m.jacobian(),
            Model::GiererMeinhardt(m) => m.jacobian(),
        }
    }

    /// Which chemical species is the pattern-forming activator (`0` for `u` in
    /// Schnakenberg/Gierer–Meinhardt, `1` for `v` in Gray–Scott).
    #[inline]
    pub fn activator_index(&self) -> usize {
        match self {
            Model::GrayScott(_) => 1,
            Model::Schnakenberg(_) | Model::GiererMeinhardt(_) => 0,
        }
    }
}
