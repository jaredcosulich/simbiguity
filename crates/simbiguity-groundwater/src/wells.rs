//! Pumping and injection wells, Peaceman equivalent radius, and Thiem drawdown.

use core::f64::consts::PI;

use simbiguity_math::float;

use crate::error::{check_finite, check_positive, GroundwaterError};

/// A pumping (positive `rate_m3_s`) or injection (negative `rate_m3_s`) well
/// located in grid cell `(col, row)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Well {
    /// Grid column index (`0..nx`).
    pub col: usize,
    /// Grid row index (`0..ny`).
    pub row: usize,
    /// Extraction rate $Q$ ($\text{m}^3/\text{s}$). Positive withdraws water
    /// from the aquifer; negative injects water.
    pub rate_m3_s: f64,
    /// Physical borehole radius $r_w$ (m). Used with [`peaceman_radius`] to
    /// convert the containing cell's head to actual borehole head.
    pub radius_m: f64,
}

impl Well {
    /// Creates a validated well in cell `(col, row)`.
    pub fn new(
        col: usize,
        row: usize,
        rate_m3_s: f64,
        radius_m: f64,
    ) -> Result<Self, GroundwaterError> {
        check_finite("rate_m3_s", rate_m3_s)?;
        check_positive("radius_m", radius_m)?;
        Ok(Self {
            col,
            row,
            rate_m3_s,
            radius_m,
        })
    }
}

/// Peaceman (1978, 1983) equivalent wellblock radius $r_0$ (m) for a 5-point
/// cell-centred finite-volume block of dimensions `dx × dy` in an isotropic
/// medium:
///
/// $$r_0 = 0.28 \, \frac{\sqrt{\Delta x^2 + \Delta y^2}}{2} \approx 0.198\, \Delta x \text{ (for } \Delta x = \Delta y\text{)}$$
pub fn peaceman_radius(dx: f64, dy: f64) -> Result<f64, GroundwaterError> {
    check_positive("dx", dx)?;
    check_positive("dy", dy)?;
    Ok(0.28 * 0.5 * float::sqrt(dx * dx + dy * dy))
}

/// Analytical steady-state Thiem drawdown difference between radii `r1_m` and
/// `r2_m` around a well pumping at `q_m3_s` from a confined aquifer of
/// transmissivity `transmissivity_m2_s`:
///
/// $$s(r_1) - s(r_2) = h(r_2) - h(r_1) = \frac{Q}{2\pi T} \ln\left(\frac{r_2}{r_1}\right)$$
pub fn thiem_drawdown(
    q_m3_s: f64,
    transmissivity_m2_s: f64,
    r1_m: f64,
    r2_m: f64,
) -> Result<f64, GroundwaterError> {
    check_finite("q_m3_s", q_m3_s)?;
    check_positive("transmissivity_m2_s", transmissivity_m2_s)?;
    check_positive("r1_m", r1_m)?;
    check_positive("r2_m", r2_m)?;
    Ok(q_m3_s / (2.0 * PI * transmissivity_m2_s) * float::ln(r2_m / r1_m))
}

/// Converts the cell-centred hydraulic head `cell_head_m` of a well block into
/// the actual borehole head $h_w$ using Peaceman's radial inflow formula:
///
/// $$h_w = h_{\text{cell}} - \frac{Q}{2\pi T} \ln\left(\frac{r_0}{r_w}\right)$$
pub fn borehole_head(
    cell_head_m: f64,
    q_m3_s: f64,
    transmissivity_m2_s: f64,
    well_radius_m: f64,
    dx: f64,
    dy: f64,
) -> Result<f64, GroundwaterError> {
    check_finite("cell_head_m", cell_head_m)?;
    let r0 = peaceman_radius(dx, dy)?;
    let drop = thiem_drawdown(q_m3_s, transmissivity_m2_s, well_radius_m, r0)?;
    Ok(cell_head_m - drop)
}
