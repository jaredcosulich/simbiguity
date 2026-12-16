//! Carbonate equilibrium chemistry for the open CO₂–H₂O–CaCO₃ system.
//!
//! Uses the empirical temperature-dependent mass-action constants of
//! Plummer & Busenberg (1982), *Geochimica et Cosmochimica Acta* 46:1011–1040,
//! for Henry's law ($K_H$), the first and second carbonic acid dissociations
//! ($K_1, K_2$), and calcite solubility ($K_c$), together with water
//! auto-ionization ($K_w$).
//!
//! Two solvers are provided:
//! - [`calcite_solubility_closed_form`]: the textbook cube-root approximation
//!   $[\text{Ca}^{2+}]^3 = P_{\text{CO}_2} K_1 K_c K_H / (4 K_2)$.
//! - [`calcite_solubility_open_system`]: full open-system electroneutrality
//!   for $\text{H}^+, \text{OH}^-, \text{HCO}_3^-, \text{CO}_3^{2-}, \text{Ca}^{2+}$
//!   via 1D Newton iteration on $\ln[\text{H}^+]$, with optional Davies
//!   activity coefficients.

use simbiguity_math::float;

use crate::error::{check_finite, check_positive, GroundwaterError};

const LN_10: f64 = core::f64::consts::LN_10;

/// Temperature-dependent equilibrium constants for the carbonate system at a
/// given temperature (mol/L units; $K_H$ in $\text{mol L}^{-1}\text{atm}^{-1}$).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CarbonateConstants {
    /// Temperature in Kelvin.
    pub temp_k: f64,
    /// Henry's law constant $K_H = [\text{H}_2\text{CO}_3^*] / P_{\text{CO}_2}$ ($\text{mol L}^{-1}\text{atm}^{-1}$).
    pub k_h: f64,
    /// First carbonic acid dissociation constant $K_1$ (mol/L).
    pub k_1: f64,
    /// Second carbonic acid dissociation constant $K_2$ (mol/L).
    pub k_2: f64,
    /// Calcite solubility product $K_c = a_{\text{Ca}^{2+}} a_{\text{CO}_3^{2-}}$ ($\text{mol}^2\text{L}^{-2}$).
    pub k_c: f64,
    /// Water auto-ionization constant $K_w = a_{\text{H}^+} a_{\text{OH}^-}$ ($\text{mol}^2\text{L}^{-2}$).
    pub k_w: f64,
}

impl CarbonateConstants {
    /// Evaluates Plummer & Busenberg (1982) equilibrium constants at `temp_c` (°C).
    ///
    /// Valid over $0^\circ\text{C} \le T \le 90^\circ\text{C}$ (returns an error
    /// if `temp_c` is non-finite or below $-20^\circ\text{C}$ or above $100^\circ\text{C}$).
    pub fn at_celsius(temp_c: f64) -> Result<Self, GroundwaterError> {
        check_finite("temp_c", temp_c)?;
        if !(-20.0..=100.0).contains(&temp_c) {
            return Err(GroundwaterError::InvalidParameter {
                name: "temp_c",
                value: temp_c,
            });
        }
        let t = temp_c + 273.15;
        let log10_t = float::ln(t) / LN_10;
        let inv_t = 1.0 / t;
        let inv_t2 = inv_t * inv_t;

        // Plummer & Busenberg (1982) Table 5.
        let log10_kh = 108.3865 + 0.019_850_76 * t - 6919.53 * inv_t - 40.451_54 * log10_t
            + 669_365.0 * inv_t2;
        let log10_k1 = -356.3094 - 0.060_919_64 * t + 21_834.37 * inv_t + 126.8339 * log10_t
            - 1_684_915.0 * inv_t2;
        let log10_k2 = -107.8871 - 0.032_528_49 * t + 5151.79 * inv_t + 38.925_61 * log10_t
            - 563_713.9 * inv_t2;
        let log10_kc = -171.9065 - 0.077_993 * t + 2839.319 * inv_t + 71.595 * log10_t;
        // Harned & Owen (1958) / Standard Methods water ionization fit.
        let log10_kw = -4470.99 * inv_t + 6.0875 - 0.017_06 * t;

        Ok(Self {
            temp_k: t,
            k_h: pow10(log10_kh),
            k_1: pow10(log10_k1),
            k_2: pow10(log10_k2),
            k_c: pow10(log10_kc),
            k_w: pow10(log10_kw),
        })
    }
}

/// Complete aqueous speciation of a calcite-saturated water open to fixed $P_{\text{CO}_2}$.
///
/// Concentrations are in $\text{mol/L}$ (numerically equal to $\text{kmol/m}^3$;
/// multiply by `1000.0` for $\text{mmol/L}$ or $\text{mol/m}^3$).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CarbonateSpeciation {
    /// Equilibrium calcium concentration $[\text{Ca}^{2+}]$ (mol/L).
    pub ca_mol_l: f64,
    /// Equilibrium calcium concentration $[\text{Ca}^{2+}]$ (mmol/L, equal to $\text{mol/m}^3$).
    pub ca_mmol_l: f64,
    /// Hydrogen ion molality $[\text{H}^+]$ (mol/L).
    pub h_mol_l: f64,
    /// Solution pH ($-\log_{10}(\gamma_1 [\text{H}^+])$).
    pub ph: f64,
    /// Hydroxide ion concentration $[\text{OH}^-]$ (mol/L).
    pub oh_mol_l: f64,
    /// Bicarbonate concentration $[\text{HCO}_3^-]$ (mol/L).
    pub hco3_mol_l: f64,
    /// Carbonate concentration $[\text{CO}_3^{2-}]$ (mol/L).
    pub co3_mol_l: f64,
    /// Dissolved $\text{CO}_2$ + carbonic acid $[\text{H}_2\text{CO}_3^*]$ (mol/L).
    pub h2co3_mol_l: f64,
    /// Ionic strength $I$ (mol/L).
    pub ionic_strength: f64,
    /// Monovalent activity coefficient $\gamma_1$ (`1.0` when Davies is disabled).
    pub gamma_1: f64,
    /// Divalent activity coefficient $\gamma_2$ (`1.0` when Davies is disabled).
    pub gamma_2: f64,
}

/// Closed-form textbook equilibrium calcite solubility (mol/L):
///
/// $$[\text{Ca}^{2+}]_{\text{eq}} = \left(\frac{P_{\text{CO}_2}\, K_1 K_c K_H}{4 K_2}\right)^{1/3}$$
///
/// Assumes $2[\text{Ca}^{2+}] \approx [\text{HCO}_3^-]$ and unit activity coefficients.
/// Multiply the result by `1000.0` to obtain $\text{mmol/L}$ ($\equiv \text{mol/m}^3$).
pub fn calcite_solubility_closed_form(temp_c: f64, pco2_atm: f64) -> Result<f64, GroundwaterError> {
    check_positive("pco2_atm", pco2_atm)?;
    let k = CarbonateConstants::at_celsius(temp_c)?;
    let ca_cubed = pco2_atm * k.k_1 * k.k_c * k.k_h / (4.0 * k.k_2);
    Ok(float::powf(ca_cubed, 1.0 / 3.0))
}

/// Full open-system equilibrium speciation at calcite saturation.
///
/// Solves the exact electroneutrality equation
/// $$2[\text{Ca}^{2+}] + [\text{H}^+] - [\text{HCO}_3^-] - 2[\text{CO}_3^{2-}] - [\text{OH}^-] = 0$$
/// by 1D Newton–Raphson on $x = \ln[\text{H}^+]$. When `use_davies` is `true`,
/// outer fixed-point iterations update the Davies activity coefficients
/// $\gamma_1, \gamma_2$ from ionic strength $I$.
pub fn calcite_solubility_open_system(
    temp_c: f64,
    pco2_atm: f64,
    use_davies: bool,
) -> Result<CarbonateSpeciation, GroundwaterError> {
    check_positive("pco2_atm", pco2_atm)?;
    let k = CarbonateConstants::at_celsius(temp_c)?;
    let h2co3 = k.k_h * pco2_atm;
    let a_dh = debye_huckel_a(temp_c);

    let mut gamma_1 = 1.0;
    let mut gamma_2 = 1.0;

    // Seed x = ln[H+] from the closed-form approximation.
    let ca_seed = float::powf(pco2_atm * k.k_1 * k.k_c * k.k_h / (4.0 * k.k_2), 1.0 / 3.0);
    let h_seed = (k.k_1 * h2co3 / (2.0 * ca_seed)).clamp(1e-13, 1e-2);
    let mut x = float::ln(h_seed);

    let outer_iters = if use_davies { 16 } else { 1 };
    let mut ca = ca_seed;
    let mut h = h_seed;
    let mut oh = 0.0;
    let mut hco3 = 0.0;
    let mut co3 = 0.0;
    let mut ionic_strength = 0.0;

    for _ in 0..outer_iters {
        let g1_sq = gamma_1 * gamma_1;
        // Coefficients in terms of h = exp(x):
        //   [Ca2+]  = c_ca * h^2
        //   [HCO3-] = c_hco3 / h
        //   [CO3--] = c_co3 / h^2
        //   [OH-]   = c_oh / h
        let c_ca = k.k_c * g1_sq / (gamma_2 * k.k_1 * k.k_2 * h2co3);
        let c_hco3 = k.k_1 * h2co3 / g1_sq;
        let c_co3 = k.k_1 * k.k_2 * h2co3 / (g1_sq * gamma_2);
        let c_oh = k.k_w / g1_sq;

        // f(x) = 2 c_ca e^{2x} + e^x - (c_hco3 + c_oh) e^{-x} - 2 c_co3 e^{-2x}
        // Strictly monotonically increasing for all real x!
        for _ in 0..40 {
            let ex = float::exp(x);
            let e2x = ex * ex;
            let inv_ex = 1.0 / ex;
            let inv_e2x = inv_ex * inv_ex;

            let pos2 = 2.0 * c_ca * e2x;
            let neg1 = (c_hco3 + c_oh) * inv_ex;
            let neg2 = 2.0 * c_co3 * inv_e2x;

            let f = pos2 + ex - neg1 - neg2;
            let df = 2.0 * pos2 + ex + neg1 + 2.0 * neg2;
            let step = (f / df).clamp(-2.0, 2.0);
            x -= step;
            if step.abs() < 1e-14 {
                break;
            }
        }

        h = float::exp(x);
        ca = c_ca * h * h;
        hco3 = c_hco3 / h;
        co3 = c_co3 / (h * h);
        oh = c_oh / h;
        ionic_strength = 0.5 * (4.0 * ca + h + hco3 + 4.0 * co3 + oh);

        if use_davies {
            let (next_g1, next_g2) = davies_gammas(ionic_strength, a_dh);
            let delta = (next_g1 - gamma_1).abs() + (next_g2 - gamma_2).abs();
            gamma_1 = next_g1;
            gamma_2 = next_g2;
            if delta < 1e-12 {
                break;
            }
        }
    }

    let ph = -float::ln((gamma_1 * h).max(1e-30)) / LN_10;
    Ok(CarbonateSpeciation {
        ca_mol_l: ca,
        ca_mmol_l: ca * 1000.0,
        h_mol_l: h,
        ph,
        oh_mol_l: oh,
        hco3_mol_l: hco3,
        co3_mol_l: co3,
        h2co3_mol_l: h2co3,
        ionic_strength,
        gamma_1,
        gamma_2,
    })
}

/// Debye–Hückel parameter $A(T)$ ($\approx 0.509$ at $25^\circ\text{C}$).
fn debye_huckel_a(temp_c: f64) -> f64 {
    0.4918 + 0.000_661_4 * temp_c + 4.975e-6 * temp_c * temp_c
}

/// Davies activity coefficients $(\gamma_1, \gamma_2)$ at ionic strength `i`.
fn davies_gammas(i: f64, a_dh: f64) -> (f64, f64) {
    let i_clamped = i.clamp(0.0, 0.5);
    let sqrt_i = float::sqrt(i_clamped);
    let factor = sqrt_i / (1.0 + sqrt_i) - 0.3 * i_clamped;
    let g1 = pow10(-a_dh * factor);
    let g2 = pow10(-4.0 * a_dh * factor);
    (g1, g2)
}

#[inline]
fn pow10(x: f64) -> f64 {
    float::exp(x * LN_10)
}
