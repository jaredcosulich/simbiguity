//! Morphology presets, validation, and body-wave envelopes for undulating fish.

use core::f64::consts::PI;

use simbiguity_math::float::{clamp_f64, exp, powf, sqrt};

use crate::error::LocomotionError;

/// Standard freshwater density in $\text{kg/m}^3$.
pub const WATER_DENSITY_FRESH: f64 = 1000.0;

/// Standard seawater density in $\text{kg/m}^3$.
pub const WATER_DENSITY_SEA: f64 = 1025.0;

/// Lower bound of the Taylor, Nudds & Thomas (2003) optimal cruising Strouhal band.
pub const STROUHAL_OPTIMAL_MIN: f64 = 0.2;

/// Upper bound of the Taylor, Nudds & Thomas (2003) optimal cruising Strouhal band.
pub const STROUHAL_OPTIMAL_MAX: f64 = 0.4;

/// Number of spine samples along the fish midline from snout (`0`) to tail (`L`).
pub const MIDLINE_POINTS: usize = 21;

/// Body undulation mode along the spine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SwimmingMode {
    /// Whole-body travelling wave (e.g. eel; Gray 1933, Tytell 2004).
    Anguilliform,
    /// Posterior-body undulation with stiff anterior torso (e.g. trout; Bainbridge 1958).
    Carangiform,
    /// Stiff fusiform body with oscillation concentrated at the lunate tail (e.g. tuna; Dewar & Graham 1994).
    Thunniform,
}

/// Built-in fish morphology presets with cited parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SwimmerPreset {
    /// Rainbow trout (*Oncorhynchus mykiss*, carangiform: $L = 0.30\ \text{m}$, $m = 0.30\ \text{kg}$; Bainbridge 1958, Webb 1975).
    Trout,
    /// American eel (*Anguilla rostrata*, anguilliform: $L = 0.50\ \text{m}$, $m = 0.20\ \text{kg}$; Gillis 1998, Tytell 2004).
    Eel,
    /// Yellowfin tuna (*Thunnus albacares*, thunniform: $L = 1.00\ \text{m}$, $m = 18.0\ \text{kg}$; Dewar & Graham 1994).
    Tuna,
}

/// Physical morphology and hydrodynamic properties of an undulating fish.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SwimmerPlan {
    /// Species archetype tag.
    pub preset: SwimmerPreset,
    /// Spine amplitude envelope class.
    pub mode: SwimmingMode,
    /// Total body mass in kg.
    pub mass_kg: f64,
    /// Snout-to-tail body length $L$ in metres.
    pub length_m: f64,
    /// Total wetted surface area $S_w$ in $\text{m}^2$.
    pub wetted_area_m2: f64,
    /// Caudal fin trailing-edge span $h_{\text{tail}}$ in metres.
    pub tail_height_m: f64,
    /// Ratio of body wave wavelength $\lambda$ to body length $L$ ($\lambda / L$).
    pub wavelength_ratio: f64,
    /// Active swimming wetted drag coefficient $C_d$ (dimensionless).
    pub drag_coeff: f64,
    /// Surrounding water density $\rho_w$ in $\text{kg/m}^3$.
    pub water_density_kg_m3: f64,
    /// Axial added-mass fraction (typically $\approx 0.15\text{–}0.25$ for streamlined fish).
    pub added_mass_fraction: f64,
    /// Nominal cruising tail-beat frequency in Hz.
    pub cruise_freq_hz: f64,
    /// Nominal cruising peak-to-peak tail excursion $A$ in metres ($\approx 0.16\text{–}0.20\,L$).
    pub cruise_amp_m: f64,
    /// Maximum sustainable sprint tail-beat frequency in Hz.
    pub max_freq_hz: f64,
    /// Maximum peak-to-peak tail excursion in metres.
    pub max_amp_m: f64,
}

impl SwimmerPlan {
    /// Rainbow trout (*Oncorhynchus mykiss*) carangiform preset (Bainbridge 1958; Webb 1975).
    pub const fn trout() -> Self {
        Self {
            preset: SwimmerPreset::Trout,
            mode: SwimmingMode::Carangiform,
            mass_kg: 0.30,
            length_m: 0.30,
            wetted_area_m2: 0.036,
            tail_height_m: 0.066,
            wavelength_ratio: 0.95,
            drag_coeff: 0.024,
            water_density_kg_m3: WATER_DENSITY_FRESH,
            added_mass_fraction: 0.20,
            cruise_freq_hz: 4.0,
            cruise_amp_m: 0.060,
            max_freq_hz: 14.0,
            max_amp_m: 0.090,
        }
    }

    /// American eel (*Anguilla rostrata*) anguilliform preset (Gillis 1998; Tytell 2004).
    pub const fn eel() -> Self {
        Self {
            preset: SwimmerPreset::Eel,
            mode: SwimmingMode::Anguilliform,
            mass_kg: 0.20,
            length_m: 0.50,
            wetted_area_m2: 0.045,
            tail_height_m: 0.040,
            wavelength_ratio: 0.65,
            drag_coeff: 0.011,
            water_density_kg_m3: WATER_DENSITY_FRESH,
            added_mass_fraction: 0.15,
            cruise_freq_hz: 3.0,
            cruise_amp_m: 0.080,
            max_freq_hz: 9.0,
            max_amp_m: 0.140,
        }
    }

    /// Yellowfin tuna (*Thunnus albacares*) thunniform preset (Dewar & Graham 1994).
    pub const fn tuna() -> Self {
        Self {
            preset: SwimmerPreset::Tuna,
            mode: SwimmingMode::Thunniform,
            mass_kg: 18.0,
            length_m: 1.00,
            wetted_area_m2: 0.45,
            tail_height_m: 0.24,
            wavelength_ratio: 1.20,
            drag_coeff: 0.018,
            water_density_kg_m3: WATER_DENSITY_SEA,
            added_mass_fraction: 0.20,
            cruise_freq_hz: 2.5,
            cruise_amp_m: 0.20,
            max_freq_hz: 9.0,
            max_amp_m: 0.28,
        }
    }

    /// Returns the built-in morphology plan for `preset`.
    pub const fn from_preset(preset: SwimmerPreset) -> Self {
        match preset {
            SwimmerPreset::Trout => Self::trout(),
            SwimmerPreset::Eel => Self::eel(),
            SwimmerPreset::Tuna => Self::tuna(),
        }
    }

    /// Validates that every physical quantity in this swimmer plan is finite and positive.
    pub fn validate(&self) -> Result<(), LocomotionError> {
        if !self.mass_kg.is_finite() || self.mass_kg <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan("mass_kg must be positive"));
        }
        if !self.length_m.is_finite() || self.length_m <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "length_m must be positive",
            ));
        }
        if !self.wetted_area_m2.is_finite() || self.wetted_area_m2 <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "wetted_area_m2 must be positive",
            ));
        }
        if !self.tail_height_m.is_finite() || self.tail_height_m <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "tail_height_m must be positive",
            ));
        }
        if !self.wavelength_ratio.is_finite() || self.wavelength_ratio <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "wavelength_ratio must be positive",
            ));
        }
        if !self.drag_coeff.is_finite() || self.drag_coeff <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "drag_coeff must be positive",
            ));
        }
        if !self.water_density_kg_m3.is_finite() || self.water_density_kg_m3 <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "water_density_kg_m3 must be positive",
            ));
        }
        if !self.added_mass_fraction.is_finite() || self.added_mass_fraction < 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "added_mass_fraction must be non-negative",
            ));
        }
        if !self.max_freq_hz.is_finite() || self.max_freq_hz <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "max_freq_hz must be positive",
            ));
        }
        if !self.max_amp_m.is_finite() || self.max_amp_m <= 0.0 {
            return Err(LocomotionError::InvalidBodyPlan(
                "max_amp_m must be positive",
            ));
        }
        Ok(())
    }

    /// Virtual fluid added mass per unit length at the caudal trailing edge:
    /// $m_a = \frac{\pi}{4}\rho_w h_{\text{tail}}^2$ (Lighthill 1960).
    pub fn added_mass_per_length(&self) -> f64 {
        0.25 * PI * self.water_density_kg_m3 * self.tail_height_m * self.tail_height_m
    }

    /// Body travelling-wave wavelength $\lambda = (\lambda/L)\,L$ in metres.
    pub fn wavelength_m(&self) -> f64 {
        self.wavelength_ratio * self.length_m
    }

    /// Normalised lateral amplitude envelope $e(\xi) \in (0, 1]$ at spine fraction
    /// $\xi = x / L \in [0, 1]$ (`0` = snout, `1` = tail tip, $e(1) = 1$).
    pub fn envelope(&self, xi: f64) -> f64 {
        let s = clamp_f64(xi, 0.0, 1.0);
        match self.mode {
            // Whole-body exponential undulation (Gray 1933, Tytell 2004): e(0) ~= 0.22, e(0.5) ~= 0.47, e(1) = 1.
            SwimmingMode::Anguilliform => exp(1.5 * (s - 1.0)),
            // Carangiform posterior bend (Videler & Hess 1984): stiff head, strong posterior half.
            SwimmingMode::Carangiform => 0.04 + 0.96 * powf(s, 2.2),
            // Thunniform stiff anterior torso, motion concentrated near caudal peduncle.
            SwimmingMode::Thunniform => 0.02 + 0.98 * powf(s, 3.2),
        }
    }

    /// Analytical equilibrium Strouhal number $\mathrm{St}_{\text{eq}} = f A / U_{\text{eq}}$
    /// predicted by balancing Lighthill reactive thrust against quadratic drag.
    pub fn equilibrium_strouhal(&self, peak_to_peak_amp_m: f64) -> f64 {
        let lam = self.wavelength_m();
        let ma = self.added_mass_per_length();
        if !peak_to_peak_amp_m.is_finite() || peak_to_peak_amp_m <= 0.0 || lam <= 0.0 || ma <= 0.0 {
            return 0.0;
        }
        let geom = peak_to_peak_amp_m / lam;
        let drag_term = (2.0 * self.water_density_kg_m3 * self.wetted_area_m2 * self.drag_coeff)
            / (PI * PI * ma);
        sqrt(geom * geom + drag_term)
    }
}
