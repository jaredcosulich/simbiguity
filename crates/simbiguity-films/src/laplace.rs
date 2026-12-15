//! Young-Laplace capillary pressure relations for soap bubbles, liquid drops,
//! and curved soap films.

use crate::error::{check_finite, check_non_negative, check_positive, FilmsError};

/// Typical surface tension of an aqueous soap solution (`0.025 N/m`), roughly
/// one-third of pure water (`0.072 N/m`).
pub const SOAP_SURFACE_TENSION: f64 = 0.025;

/// Excess internal pressure `Δp = 4 γ / r` (Pa) of a spherical soap bubble of
/// radius `r` (m) and surface tension `γ` (N/m).
///
/// A soap bubble has two air-liquid interfaces (inner and outer), doubling the
/// capillary jump relative to a single-interface liquid drop.
pub fn bubble_pressure(surface_tension: f64, radius: f64) -> Result<f64, FilmsError> {
    let gamma = check_non_negative("surface_tension", surface_tension)?;
    let r = check_positive("radius", radius)?;
    Ok(4.0 * gamma / r)
}

/// Excess internal pressure `Δp = 2 γ / r` (Pa) of a spherical liquid drop (or
/// submerged gas bubble) with a single interface of surface tension `γ` (N/m)
/// and radius `r` (m).
pub fn drop_pressure(surface_tension: f64, radius: f64) -> Result<f64, FilmsError> {
    let gamma = check_non_negative("surface_tension", surface_tension)?;
    let r = check_positive("radius", radius)?;
    Ok(2.0 * gamma / r)
}

/// General Young-Laplace pressure jump `Δp = γ (κ₁ + κ₂)` (Pa) across a single
/// fluid interface with principal curvatures `k1`, `k2` (`m⁻¹`) and surface
/// tension `γ` (N/m).
pub fn young_laplace(surface_tension: f64, k1: f64, k2: f64) -> Result<f64, FilmsError> {
    let gamma = check_non_negative("surface_tension", surface_tension)?;
    let c1 = check_finite("k1", k1)?;
    let c2 = check_finite("k2", k2)?;
    Ok(gamma * (c1 + c2))
}

/// General Young-Laplace pressure jump `Δp = 2 γ (κ₁ + κ₂)` (Pa) across a
/// double-sided soap film with principal curvatures `k1`, `k2` (`m⁻¹`) and
/// surface tension `γ` (N/m).
///
/// For any minimal surface (`κ₁ + κ₂ = 0`, e.g. a catenoid), `Δp = 0`.
pub fn young_laplace_film(surface_tension: f64, k1: f64, k2: f64) -> Result<f64, FilmsError> {
    let gamma = check_non_negative("surface_tension", surface_tension)?;
    let c1 = check_finite("k1", k1)?;
    let c2 = check_finite("k2", k2)?;
    Ok(2.0 * gamma * (c1 + c2))
}
