//! Pumping and injection wells, Peaceman equivalent radius, and Thiem/Theis drawdown.

use core::f64::consts::PI;

use simbiguity_math::float;

use crate::error::{check_finite, check_positive, GroundwaterError};

/// Euler–Mascheroni constant $\gamma \approx 0.5772156649015329$.
const EULER_MASCHERONI: f64 = 0.577_215_664_901_532_9;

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

/// Power-series evaluation of $E_1(u)$ for $0 < u \le 1$:
/// $-\gamma - \ln u - \sum_{k=1}^{\infty} (-u)^k / (k \cdot k!)$.
fn e1_power_series(u: f64) -> f64 {
    let mut sum = -EULER_MASCHERONI - float::ln(u);
    let mut term = 1.0;
    for k in 1..=64 {
        let kf = k as f64;
        term *= -u / kf;
        let delta = -term / kf;
        sum += delta;
        if float::abs(delta) <= 1.0e-16 * float::abs(sum) {
            break;
        }
    }
    sum
}

/// Modified Lentz evaluation of the contracted Legendre–Laguerre continued
/// fraction for $E_1(u)$ (Abramowitz & Stegun 5.1.22) for $1 < u \le 750$.
fn e1_continued_fraction(u: f64) -> f64 {
    const TINY: f64 = 1.0e-30;
    let mut b = u + 1.0;
    let mut c = 1.0 / TINY;
    let mut d = 1.0 / b;
    let mut h = d;
    for i in 1..=200 {
        let i_f = i as f64;
        let a = -(i_f * i_f);
        b += 2.0;
        let denom_d = a * d + b;
        d = 1.0
            / if float::abs(denom_d) < TINY {
                TINY
            } else {
                denom_d
            };
        let num_c = b + a / c;
        c = if float::abs(num_c) < TINY {
            TINY
        } else {
            num_c
        };
        let del = c * d;
        h *= del;
        if float::abs(del - 1.0) <= 1.0e-15 {
            break;
        }
    }
    h * float::exp(-u)
}

/// Exponential integral $E_1(u) = \int_u^{\infty} \frac{e^{-t}}{t}\,dt$, known
/// in hydrogeology as the **Theis well function** $W(u)$ (Theis, 1935).
///
/// Uses the alternating power series for $0 < u \le 1$ and the contracted
/// Legendre–Laguerre continued fraction (Abramowitz & Stegun 5.1.22, evaluated
/// with modified Lentz) for $u > 1$. Returns [`GroundwaterError::InvalidParameter`]
/// if `u` is non-positive or non-finite.
pub fn exponential_integral_e1(u: f64) -> Result<f64, GroundwaterError> {
    check_positive("u", u)?;
    if u <= 1.0 {
        return Ok(e1_power_series(u));
    }
    // For u > 750, exp(-u)/u underflows below IEEE-754 f64 subnormal minimum.
    if u > 750.0 {
        return Ok(0.0);
    }
    Ok(e1_continued_fraction(u))
}

/// Analytical transient Theis (1935) drawdown $s(r, t)$ (m) at radial distance
/// `r_m` and elapsed time `t_s` after pumping begins at constant rate `q_m3_s`
/// in an infinite, homogeneous, isotropic confined aquifer with transmissivity
/// `transmissivity_m2_s` and dimensionless `storativity`:
///
/// $$u = \frac{r^2 S}{4 T t}, \qquad s(r, t) = \frac{Q}{4\pi T}\, W(u)$$
///
/// where $W(u) = E_1(u)$ is [`exponential_integral_e1`]. At late times
/// ($u \lesssim 0.05$), $W(u) \approx -\gamma - \ln u$, yielding the
/// Cooper–Jacob (1946) straight-line log-time slope
/// $\Delta s = \frac{\ln 10 \cdot Q}{4\pi T} \approx \frac{2.303\, Q}{4\pi T}$
/// per tenfold increase in time.
///
/// Returns [`GroundwaterError::InvalidParameter`] if `q_m3_s` is non-finite or
/// any of `transmissivity_m2_s`, `storativity`, `r_m`, or `t_s` is non-positive
/// or non-finite.
pub fn theis_drawdown(
    q_m3_s: f64,
    transmissivity_m2_s: f64,
    storativity: f64,
    r_m: f64,
    t_s: f64,
) -> Result<f64, GroundwaterError> {
    check_finite("q_m3_s", q_m3_s)?;
    check_positive("transmissivity_m2_s", transmissivity_m2_s)?;
    check_positive("storativity", storativity)?;
    check_positive("r_m", r_m)?;
    check_positive("t_s", t_s)?;
    let u = (r_m * r_m * storativity) / (4.0 * transmissivity_m2_s * t_s);
    let w = exponential_integral_e1(u)?;
    Ok(q_m3_s / (4.0 * PI * transmissivity_m2_s) * w)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `e1_power_series` and `e1_continued_fraction` agree at the
    /// `u = 1` branch seam and match known reference values across both regimes.
    #[test]
    fn e1_branches_agree_at_seam_and_endpoints() {
        let series_at_1 = e1_power_series(1.0);
        let cf_at_1 = e1_continued_fraction(1.0);
        let exact_1 = 0.219_383_934_395_520_3;
        assert!((series_at_1 - exact_1).abs() <= 1.0e-14);
        assert!((cf_at_1 - exact_1).abs() <= 1.0e-14);
        assert!((series_at_1 - cf_at_1).abs() <= 1.0e-14);

        let series_small = e1_power_series(1.0e-6);
        assert!((series_small - 13.238_295_893_062_489).abs() <= 1.0e-11);

        let cf_large = e1_continued_fraction(20.0);
        assert!(
            (cf_large - 9.835_525_290_649_884e-11).abs() / 9.835_525_290_649_884e-11 <= 1.0e-12
        );
    }

    /// Verifies `exponential_integral_e1` handles extreme large-u underflow
    /// and rejects zero, negative, NaN, and infinite inputs.
    #[test]
    fn exponential_integral_e1_edge_and_error_cases() {
        assert_eq!(exponential_integral_e1(751.0).unwrap(), 0.0);
        assert!(exponential_integral_e1(700.0).unwrap() > 0.0);
        for bad in [0.0, -0.5, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(matches!(
                exponential_integral_e1(bad),
                Err(GroundwaterError::InvalidParameter { name: "u", .. })
            ));
        }
    }

    /// Verifies `theis_drawdown` scales linearly with pumping rate (including
    /// zero and negative injection rates) and rejects invalid parameters.
    #[test]
    fn theis_drawdown_linearity_and_validation() {
        let s_pos = theis_drawdown(0.01, 2.0e-3, 1.0e-2, 10.0, 3600.0).unwrap();
        let s_dbl = theis_drawdown(0.02, 2.0e-3, 1.0e-2, 10.0, 3600.0).unwrap();
        let s_neg = theis_drawdown(-0.01, 2.0e-3, 1.0e-2, 10.0, 3600.0).unwrap();
        assert!((s_dbl - 2.0 * s_pos).abs() <= 1.0e-14);
        assert!((s_neg + s_pos).abs() <= 1.0e-14);
        assert_eq!(
            theis_drawdown(0.0, 2.0e-3, 1.0e-2, 10.0, 3600.0).unwrap(),
            0.0
        );
        assert!(theis_drawdown(f64::INFINITY, 2.0e-3, 1.0e-2, 10.0, 3600.0).is_err());
        assert!(theis_drawdown(0.01, -2.0e-3, 1.0e-2, 10.0, 3600.0).is_err());
        assert!(theis_drawdown(0.01, 2.0e-3, 0.0, 10.0, 3600.0).is_err());
        assert!(theis_drawdown(0.01, 2.0e-3, 1.0e-2, -10.0, 3600.0).is_err());
        assert!(theis_drawdown(0.01, 2.0e-3, 1.0e-2, 10.0, f64::NAN).is_err());
    }
}
