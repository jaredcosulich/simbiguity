//! Magma composition presets and validated physical parameter tables.

use crate::error::{check_non_negative, check_positive, LavaError};

/// Preset magma composition or custom physical parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LavaKind {
    /// Fluid, low-silica Hawaiian/Etna-like tholeiitic basalt (erupts ~1440 K,
    /// melt viscosity ~130 Pa·s, forms long channels and levées).
    Basalt,
    /// Viscous, intermediate-silica andesite (erupts ~1273 K, melt viscosity
    /// ~2×10⁴ Pa·s, forms thick stubby lobes with shorter runout).
    Andesite,
    /// Caller-supplied physical and rheological parameters.
    Custom(LavaParams),
}

impl LavaKind {
    /// Resolves this kind into its full [`LavaParams`] table.
    pub const fn params(self) -> LavaParams {
        match self {
            LavaKind::Basalt => LavaParams::basalt(),
            LavaKind::Andesite => LavaParams::andesite(),
            LavaKind::Custom(p) => p,
        }
    }
}

/// Complete physical, thermal, and rheological parameters for a lava flow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LavaParams {
    /// Bulk magma density `ρ` in kg/m³ (e.g. `2600.0` for basalt).
    pub density: f64,
    /// Specific heat capacity `c_p` in J/(kg·K).
    pub specific_heat: f64,
    /// Latent heat of crystallisation `L` in J/kg.
    pub latent_heat: f64,
    /// Surface thermal emissivity `ε` (`0..=1`, ~0.95 for basaltic crust).
    pub emissivity: f64,
    /// Bulk thermal conductivity `k` in W/(m·K).
    pub thermal_conductivity: f64,
    /// Air convective heat transfer coefficient `h_conv` in W/(m²·K).
    pub convective_coeff: f64,
    /// Ambient air and substrate reference temperature `T_amb` in K.
    pub ambient_temp: f64,
    /// Default eruption temperature `T_erupt` in K.
    pub eruption_temp: f64,
    /// Liquidus temperature `T_liq` in K (crystal fraction `φ = 0` above this).
    pub liquidus_temp: f64,
    /// Solidus temperature `T_sol` in K (crystal fraction approaches `φ_max` below this).
    pub solidus_temp: f64,
    /// VFT parameter `A` in log10(Pa·s) (Giordano et al. 2008: `-4.55`).
    pub vft_a: f64,
    /// VFT parameter `B` in K.
    pub vft_b: f64,
    /// VFT Vogel temperature `C` in K (`T > C` for liquid melt).
    pub vft_c: f64,
    /// Maximum crystal packing fraction `φ_max` (typically `0.60`).
    pub max_crystal_fraction: f64,
    /// Baseline yield stress `τ_y0` in Pa at zero crystallinity.
    pub base_yield_stress: f64,
    /// Crystallinity yield-stress prefactor `τ_scale` in Pa.
    pub yield_stress_scale: f64,
    /// Exponential yield-stress growth factor `b_τ` with normalised crystallinity.
    pub yield_stress_exp: f64,
    /// When `Some(mu)`, overrides VFT + Einstein–Roscoe with a constant viscosity in Pa·s.
    pub fixed_viscosity: Option<f64>,
    /// When `Some(tau_y)`, overrides crystallinity yield stress with a constant value in Pa.
    pub fixed_yield_stress: Option<f64>,
    /// Whether radiative/conductive cooling and crust growth are active.
    pub cooling_enabled: bool,
}

impl LavaParams {
    /// Tholeiitic basalt preset (Giordano et al. 2008 / Dragoni 1989).
    ///
    /// At `T = 1440 K` (`1167 °C`), melt viscosity is ~131 Pa·s and baseline
    /// yield stress is ~90 Pa; cooling toward `1223 K` raises viscosity by
    /// orders of magnitude and grows kilopascal-scale yield stresses that freeze
    /// thin lateral margins into levées.
    pub const fn basalt() -> Self {
        Self {
            density: 2600.0,
            specific_heat: 1150.0,
            latent_heat: 350_000.0,
            emissivity: 0.95,
            thermal_conductivity: 1.5,
            convective_coeff: 10.0,
            ambient_temp: 295.0,
            eruption_temp: 1440.0,
            liquidus_temp: 1455.0,
            solidus_temp: 1135.0,
            vft_a: -4.55,
            vft_b: 5900.0,
            vft_c: 550.0,
            max_crystal_fraction: 0.60,
            base_yield_stress: 80.0,
            yield_stress_scale: 3200.0,
            yield_stress_exp: 3.5,
            fixed_viscosity: None,
            fixed_yield_stress: None,
            cooling_enabled: true,
        }
    }

    /// Viscous calc-alkaline andesite preset (Giordano et al. 2008).
    ///
    /// At `T = 1273 K` (`1000 °C`), melt viscosity is ~2.1×10⁴ Pa·s with a high
    /// initial yield stress (`1500 Pa`), producing thick, slow lobes with short
    /// runout compared to basalt.
    pub const fn andesite() -> Self {
        Self {
            density: 2500.0,
            specific_heat: 1100.0,
            latent_heat: 320_000.0,
            emissivity: 0.95,
            thermal_conductivity: 1.4,
            convective_coeff: 10.0,
            ambient_temp: 295.0,
            eruption_temp: 1273.0,
            liquidus_temp: 1380.0,
            solidus_temp: 1120.0,
            vft_a: -4.55,
            vft_b: 7800.0,
            vft_c: 440.0,
            max_crystal_fraction: 0.60,
            base_yield_stress: 1600.0,
            yield_stress_scale: 14_000.0,
            yield_stress_exp: 3.5,
            fixed_viscosity: None,
            fixed_yield_stress: None,
            cooling_enabled: true,
        }
    }

    /// Isothermal constant-rheology preset with cooling disabled — useful for
    /// exact analytical Bingham / Jeffreys benchmarks.
    pub const fn isothermal(density: f64, viscosity: f64, yield_stress: f64) -> Self {
        let mut p = Self::basalt();
        p.density = density;
        p.fixed_viscosity = Some(viscosity);
        p.fixed_yield_stress = Some(yield_stress);
        p.cooling_enabled = false;
        p
    }

    /// Validates all physical invariants of this parameter set.
    pub fn validate(&self) -> Result<(), LavaError> {
        check_positive("density", self.density)?;
        check_positive("specific_heat", self.specific_heat)?;
        check_non_negative("latent_heat", self.latent_heat)?;
        if !(self.emissivity.is_finite() && self.emissivity >= 0.0 && self.emissivity <= 1.0) {
            return Err(LavaError::InvalidParameter {
                name: "emissivity",
                value: self.emissivity,
            });
        }
        check_non_negative("thermal_conductivity", self.thermal_conductivity)?;
        check_non_negative("convective_coeff", self.convective_coeff)?;
        check_positive("ambient_temp", self.ambient_temp)?;
        check_positive("eruption_temp", self.eruption_temp)?;
        check_positive("liquidus_temp", self.liquidus_temp)?;
        check_positive("solidus_temp", self.solidus_temp)?;
        if self.solidus_temp >= self.liquidus_temp {
            return Err(LavaError::InvalidParameter {
                name: "solidus_temp",
                value: self.solidus_temp,
            });
        }
        if !self.vft_a.is_finite() {
            return Err(LavaError::InvalidParameter {
                name: "vft_a",
                value: self.vft_a,
            });
        }
        check_positive("vft_b", self.vft_b)?;
        check_non_negative("vft_c", self.vft_c)?;
        if !(self.max_crystal_fraction.is_finite()
            && self.max_crystal_fraction > 0.0
            && self.max_crystal_fraction < 1.0)
        {
            return Err(LavaError::InvalidParameter {
                name: "max_crystal_fraction",
                value: self.max_crystal_fraction,
            });
        }
        check_non_negative("base_yield_stress", self.base_yield_stress)?;
        check_non_negative("yield_stress_scale", self.yield_stress_scale)?;
        check_non_negative("yield_stress_exp", self.yield_stress_exp)?;
        if let Some(mu) = self.fixed_viscosity {
            check_positive("fixed_viscosity", mu)?;
        }
        if let Some(ty) = self.fixed_yield_stress {
            check_non_negative("fixed_yield_stress", ty)?;
        }
        Ok(())
    }
}
