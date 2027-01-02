//! # simbiguity-epidemics
//!
//! Epidemic spread on populations and contact networks: deterministic
//! Kermack–McKendrick SIR and SEIR compartments, exact final-size and
//! herd-immunity formulas, seeded stochastic Gillespie SIR for small towns,
//! and individual-based spread over Erdős–Rényi, Barabási–Albert,
//! Watts–Strogatz, and caller-supplied contact graphs with vaccination,
//! isolation, and distancing interventions.
//!
//! All simulation types implement [`simbiguity_core::Simulation`] and
//! [`simbiguity_core::Snapshot`] so an epidemic can be stepped on its own or
//! in lockstep beside other engines.
//!
//! # Quickstart
//!
//! See `examples/epidemics_quickstart.rs` for the full stepped `Seir` example
//! (`cargo run -p simbiguity-epidemics --example epidemics_quickstart`).
//!
//! ```
//! use simbiguity_epidemics::{final_size, herd_immunity_threshold};
//!
//! let z = final_size(2.0).unwrap();
//! let p_c = herd_immunity_threshold(2.0).unwrap();
//! assert!((z - 0.79681213).abs() < 1e-4);
//! assert!((p_c - 0.5).abs() < 1e-12);
//! ```

#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

use simbiguity_math::float;

pub mod compartments;
pub mod error;
pub mod gillespie;
pub mod interventions;
pub mod network;

pub use compartments::{
    Seir, SeirInput, SeirParams, SeirState, Sir, SirInput, SirParams, SirState,
};
pub use error::EpidemicsError;
pub use gillespie::{GillespieInput, GillespieSir, GillespieSirParams, GillespieState};
pub use interventions::{InterventionAction, TimedIntervention, VaccinationStrategy};
pub use network::{
    ContactNetwork, HealthStatus, NetworkEpidemic, NetworkEpidemicInput, NetworkEpidemicParams,
    NetworkEpidemicSnapshot, NetworkEpidemicState, PersonId,
};

/// Computes the basic reproduction number `R0 = beta / gamma` for a well-mixed
/// SIR or SEIR model.
///
/// `beta` is the transmission rate (1 / day or 1 / s, matching `gamma`), and
/// `gamma` is the recovery rate (must be finite and strictly positive).
pub fn basic_reproduction_number(beta: f64, gamma: f64) -> Result<f64, EpidemicsError> {
    if !beta.is_finite() || beta < 0.0 {
        return Err(EpidemicsError::InvalidParameter("beta"));
    }
    if !gamma.is_finite() || gamma <= 0.0 {
        return Err(EpidemicsError::InvalidParameter("gamma"));
    }
    Ok(beta / gamma)
}

/// Computes the effective reproduction number `R_eff = R0 * susceptible_fraction`.
pub fn effective_reproduction_number(
    r0: f64,
    susceptible_fraction: f64,
) -> Result<f64, EpidemicsError> {
    if !r0.is_finite() || r0 < 0.0 {
        return Err(EpidemicsError::InvalidParameter("r0"));
    }
    if !susceptible_fraction.is_finite() || !(0.0..=1.0).contains(&susceptible_fraction) {
        return Err(EpidemicsError::InvalidParameter("susceptible_fraction"));
    }
    Ok(r0 * susceptible_fraction)
}

/// Computes the critical herd-immunity threshold `p_c = max(0, 1 - 1 / R0)`.
///
/// When at least this fraction of a well-mixed population is immune before an
/// outbreak begins, the effective reproduction number satisfies `R_eff <= 1`
/// and no macroscopic epidemic can grow.
pub fn herd_immunity_threshold(r0: f64) -> Result<f64, EpidemicsError> {
    if !r0.is_finite() || r0 < 0.0 {
        return Err(EpidemicsError::InvalidParameter("r0"));
    }
    if r0 <= 1.0 {
        return Ok(0.0);
    }
    Ok(1.0 - 1.0 / r0)
}

/// Solves the Kermack–McKendrick final-size equation `z = 1 - exp(-R0 * z)`
/// for the fraction `z` of a fully susceptible well-mixed population eventually
/// infected by an epidemic with basic reproduction number `r0`.
///
/// For `r0 <= 1`, returns `0.0`. For `r0 > 1`, Newton–Raphson iteration on the
/// strictly convex residual `g(z) = z - 1 + exp(-R0 * z)` converges
/// monotonically from above to full `f64` precision.
pub fn final_size(r0: f64) -> Result<f64, EpidemicsError> {
    if !r0.is_finite() || r0 < 0.0 {
        return Err(EpidemicsError::InvalidParameter("r0"));
    }
    if r0 <= 1.0 {
        return Ok(0.0);
    }
    let mut z = 1.0 - float::exp(-r0);
    for _ in 0..64 {
        let e = float::exp(-r0 * z);
        let g = z - 1.0 + e;
        if float::abs(g) < 1e-15 {
            break;
        }
        let dg = 1.0 - r0 * e;
        if float::abs(dg) < 1e-15 {
            break;
        }
        let next = z - g / dg;
        if float::abs(next - z) < 1e-15 {
            z = next;
            break;
        }
        z = float::clamp_f64(next, 0.0, 1.0);
    }
    Ok(z)
}

fn validate_immunity_fractions(r0: f64, s0: f64, i0: f64) -> Result<(), EpidemicsError> {
    if !r0.is_finite() || r0 < 0.0 {
        return Err(EpidemicsError::InvalidParameter("r0"));
    }
    if !s0.is_finite() || !(0.0..=1.0).contains(&s0) {
        return Err(EpidemicsError::InvalidParameter("s0"));
    }
    if !i0.is_finite() || !(0.0..=1.0).contains(&i0) {
        return Err(EpidemicsError::InvalidParameter("i0"));
    }
    if s0 + i0 > 1.0 {
        return Err(EpidemicsError::InvalidParameter("initial_fractions"));
    }
    Ok(())
}

/// Bisects the strictly concave residual
/// `f(s) = s - s0 * exp(r0 * (s - s0 - i0))` on `[0, min(s0, 1 / r0)]`.
fn bisect_final_susceptible(r0: f64, s0: f64, i0: f64) -> f64 {
    let mut lo = 0.0_f64;
    let mut hi = s0.min(1.0 / r0);
    for _ in 0..100 {
        let mid = 0.5 * (lo + hi);
        if mid == lo || mid == hi {
            break;
        }
        let residual = mid - s0 * float::exp(r0 * (mid - s0 - i0));
        if residual < 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// Solves the Kermack–McKendrick first-integral relation
/// `s_inf = s0 * exp(R0 * (s_inf - s0 - i0))` by bisection for the final
/// susceptible fraction `s_inf` given basic reproduction number `r0`, initial
/// susceptible fraction `s0`, and initial infected fraction `i0`.
///
/// The initially immune (recovered or vaccinated) fraction is `1 - s0 - i0`.
/// When `i0 == 0` and `r0 * s0 <= 1`, no macroscopic outbreak occurs and `s0`
/// is returned directly; when `i0 == 0` and `r0 * s0 > 1`, the unique
/// nontrivial root in `(0, 1 / r0)` is returned (matching `1 - final_size(r0)`
/// when `s0 == 1`).
pub fn final_susceptible_fraction_with_immunity(
    r0: f64,
    s0: f64,
    i0: f64,
) -> Result<f64, EpidemicsError> {
    validate_immunity_fractions(r0, s0, i0)?;
    if s0 == 0.0 {
        return Ok(0.0);
    }
    if r0 == 0.0 || (i0 == 0.0 && r0 * s0 <= 1.0) {
        return Ok(s0);
    }
    Ok(bisect_final_susceptible(r0, s0, i0))
}
