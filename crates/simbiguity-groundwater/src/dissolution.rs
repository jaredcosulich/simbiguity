//! Calcite dissolution kinetics and limestone wall retreat.
//!
//! Implements the two-regime kinetic rate law of Dreybrodt (1996) and
//! Palmer (1991): linear surface-controlled dissolution far from equilibrium
//! switching to a steep fourth-order slowdown near saturation ($c \ge c_s$,
//! typically $c_s = 0.9\, c_{\text{eq}}$). That slowdown keeps water slightly
//! undersaturated over kilometres of fracture flow, allowing long karst
//! conduits to form instead of dissolving all rock at the inlet.

use crate::error::{check_non_negative, check_positive, GroundwaterError};

/// Molar mass of calcite ($\text{CaCO}_3$), $100.09\text{ g/mol} = 0.10009\text{ kg/mol}$.
pub const CALCITE_MOLAR_MASS_KG_MOL: f64 = 0.100_09;

/// Mineral density of calcite ($\text{CaCO}_3$), $2710\text{ kg/m}^3$.
pub const CALCITE_DENSITY_KG_M3: f64 = 2710.0;

/// Seconds in one Julian year ($365.25 \times 86400\text{ s}$).
pub const SECONDS_PER_YEAR: f64 = 31_557_600.0;

/// Two-regime calcite dissolution kinetics (Dreybrodt 1996; Palmer 1991).
///
/// - For $c < c_s$ (`switch_fraction * c_eq`):
///   $$F = k_1 \left(1 - \frac{c}{c_{\text{eq}}}\right)$$
/// - For $c_s \le c < c_{\text{eq}}$:
///   $$F = k_n \left(1 - \frac{c}{c_{\text{eq}}}\right)^4$$
/// - For $c \ge c_{\text{eq}}$: $F = 0$.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DissolutionKinetics {
    /// Linear rate constant $k_1$ ($\text{mol m}^{-2}\text{ s}^{-1}$).
    pub k1: f64,
    /// High-order rate constant $k_n$ ($\text{mol m}^{-2}\text{ s}^{-1}$).
    pub kn: f64,
    /// Fractional saturation $c_s / c_{\text{eq}} \in (0, 1)$ where kinetics
    /// switch from linear to fourth-order (default `0.9`).
    pub switch_fraction: f64,
    /// Optional external rate multiplier (e.g. Arrhenius temperature scaling).
    pub rate_scale: f64,
}

impl Default for DissolutionKinetics {
    /// Standard Dreybrodt (1990, 1996) limestone parameters at $10^\circ\text{C}$:
    /// $k_1 = 4 \times 10^{-7}\text{ mol m}^{-2}\text{ s}^{-1}$,
    /// $k_n = 4 \times 10^{-4}\text{ mol m}^{-2}\text{ s}^{-1}$,
    /// switch at $c_s = 0.9\, c_{\text{eq}}$.
    fn default() -> Self {
        Self {
            k1: 4.0e-7,
            kn: 4.0e-4,
            switch_fraction: 0.9,
            rate_scale: 1.0,
        }
    }
}

impl DissolutionKinetics {
    /// Constructs a validated two-regime dissolution law.
    pub fn new(k1: f64, kn: f64, switch_fraction: f64) -> Result<Self, GroundwaterError> {
        check_positive("k1", k1)?;
        check_positive("kn", kn)?;
        if !(switch_fraction.is_finite() && switch_fraction > 0.0 && switch_fraction < 1.0) {
            return Err(GroundwaterError::InvalidParameter {
                name: "switch_fraction",
                value: switch_fraction,
            });
        }
        Ok(Self {
            k1,
            kn,
            switch_fraction,
            rate_scale: 1.0,
        })
    }

    /// Returns a copy with an external multiplier applied to the dissolution flux
    /// (for example, an Arrhenius factor computed by `simbiguity-chemistry`).
    pub fn with_rate_scale(mut self, rate_scale: f64) -> Result<Self, GroundwaterError> {
        check_non_negative("rate_scale", rate_scale)?;
        self.rate_scale = rate_scale;
        Ok(self)
    }

    /// Evaluates the calcite dissolution flux $F$ ($\text{mol m}^{-2}\text{ s}^{-1}$)
    /// at calcium concentration `c` relative to equilibrium `c_eq` (both in the
    /// same units, e.g. $\text{mol/m}^3$ or $\text{mol/L}$).
    pub fn flux_mol_m2_s(&self, c: f64, c_eq: f64) -> f64 {
        if !(c.is_finite() && c_eq.is_finite() && c_eq > 0.0) {
            return 0.0;
        }
        let ratio = (c / c_eq).max(0.0);
        if ratio >= 1.0 {
            return 0.0;
        }
        let u = 1.0 - ratio;
        let base = if ratio < self.switch_fraction {
            self.k1 * u
        } else {
            let u2 = u * u;
            self.kn * u2 * u2
        };
        base * self.rate_scale
    }
}

/// Limestone wall retreat rate ($\text{m/s}$) corresponding to dissolution flux
/// `flux_mol_m2_s` ($\text{mol m}^{-2}\text{ s}^{-1}$):
///
/// $$w = \frac{F \cdot M_{\text{CaCO}_3}}{\rho_{\text{calcite}}}$$
#[inline]
pub fn wall_retreat_m_per_s(flux_mol_m2_s: f64) -> f64 {
    flux_mol_m2_s * CALCITE_MOLAR_MASS_KG_MOL / CALCITE_DENSITY_KG_M3
}

/// Limestone wall retreat rate ($\text{mm/yr}$) corresponding to dissolution
/// flux `flux_mol_m2_s` ($\text{mol m}^{-2}\text{ s}^{-1}$).
#[inline]
pub fn wall_retreat_mm_per_yr(flux_mol_m2_s: f64) -> f64 {
    wall_retreat_m_per_s(flux_mol_m2_s) * SECONDS_PER_YEAR * 1000.0
}
