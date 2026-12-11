//! Optical properties of turbid media, multi-layer slabs, and cited presets.
//!
//! All internal lengths are in **metres** and all absorption/scattering
//! coefficients are in **m⁻¹** (`CONVENTIONS.md`). Because biomedical optics
//! papers commonly quote `mm⁻¹` and `mm`, convenience constructors such as
//! [`OpticalMedium::from_per_mm`] and [`OpticalMedium::from_reduced_per_mm`]
//! convert directly into SI units.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float;

use crate::chromophores::tissue_absorption;
use crate::error::TurbidError;

/// Optical transport parameters of a homogeneous scattering, absorbing medium.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpticalMedium {
    /// Absorption coefficient `μ_a` (`m⁻¹`, `≥ 0`).
    pub mu_a: f64,
    /// Scattering coefficient `μ_s` (`m⁻¹`, `≥ 0`).
    pub mu_s: f64,
    /// Henyey–Greenstein phase anisotropy `g ∈ (-1, 1)` (`0` is isotropic,
    /// `0.8–0.9` is forward-peaked biological tissue).
    pub g: f64,
    /// Refractive index `n ≥ 1.0` (`1.0` air, `1.33` water/CSF, `1.37–1.45` soft tissue).
    pub n: f64,
}

impl OpticalMedium {
    /// Constructs a medium from SI coefficients (`m⁻¹`), anisotropy `g ∈ (-1, 1)`,
    /// and refractive index `n ≥ 1.0`.
    pub fn new(mu_a: f64, mu_s: f64, g: f64, n: f64) -> Result<Self, TurbidError> {
        if !mu_a.is_finite() || mu_a < 0.0 {
            return Err(TurbidError::InvalidCoefficient {
                name: "mu_a",
                value: mu_a,
            });
        }
        if !mu_s.is_finite() || mu_s < 0.0 {
            return Err(TurbidError::InvalidCoefficient {
                name: "mu_s",
                value: mu_s,
            });
        }
        if !g.is_finite() || g <= -1.0 || g >= 1.0 {
            return Err(TurbidError::InvalidAnisotropy { g });
        }
        if !n.is_finite() || n < 1.0 {
            return Err(TurbidError::InvalidRefractiveIndex { n });
        }
        Ok(Self { mu_a, mu_s, g, n })
    }

    /// Constructs a medium from SI absorption `μ_a` (`m⁻¹`) and reduced
    /// scattering `μ_s′ = μ_s (1 − g)` (`m⁻¹`).
    pub fn from_reduced(mu_a: f64, mu_s_prime: f64, g: f64, n: f64) -> Result<Self, TurbidError> {
        if !mu_s_prime.is_finite() || mu_s_prime < 0.0 {
            return Err(TurbidError::InvalidCoefficient {
                name: "mu_s_prime",
                value: mu_s_prime,
            });
        }
        if !g.is_finite() || g <= -1.0 || g >= 1.0 {
            return Err(TurbidError::InvalidAnisotropy { g });
        }
        let mu_s = mu_s_prime / (1.0 - g);
        Self::new(mu_a, mu_s, g, n)
    }

    /// Convenience constructor accepting `μ_a` and `μ_s` in `mm⁻¹` (converted
    /// to SI `m⁻¹` by multiplying by `1000`).
    pub fn from_per_mm(
        mu_a_per_mm: f64,
        mu_s_per_mm: f64,
        g: f64,
        n: f64,
    ) -> Result<Self, TurbidError> {
        Self::new(mu_a_per_mm * 1000.0, mu_s_per_mm * 1000.0, g, n)
    }

    /// Convenience constructor accepting `μ_a` and reduced scattering `μ_s′`
    /// in `mm⁻¹` (converted to SI `m⁻¹`).
    pub fn from_reduced_per_mm(
        mu_a_per_mm: f64,
        mu_s_prime_per_mm: f64,
        g: f64,
        n: f64,
    ) -> Result<Self, TurbidError> {
        Self::from_reduced(mu_a_per_mm * 1000.0, mu_s_prime_per_mm * 1000.0, g, n)
    }

    /// Reduced scattering coefficient `μ_s′ = μ_s (1 − g)` (`m⁻¹`).
    #[inline]
    pub fn mu_s_prime(&self) -> f64 {
        self.mu_s * (1.0 - self.g)
    }

    /// Total interaction (extinction) coefficient `μ_t = μ_a + μ_s` (`m⁻¹`).
    #[inline]
    pub fn mu_t(&self) -> f64 {
        self.mu_a + self.mu_s
    }

    /// Total transport coefficient `μ_t′ = μ_a + μ_s′` (`m⁻¹`).
    #[inline]
    pub fn mu_t_prime(&self) -> f64 {
        self.mu_a + self.mu_s_prime()
    }

    /// Single-scattering albedo `a = μ_s / (μ_a + μ_s)` in `[0, 1]`.
    #[inline]
    pub fn albedo(&self) -> f64 {
        let mt = self.mu_t();
        if mt > 0.0 {
            self.mu_s / mt
        } else {
            0.0
        }
    }

    /// Reduced single-scattering albedo `a′ = μ_s′ / (μ_a + μ_s′)` in `[0, 1]`.
    #[inline]
    pub fn reduced_albedo(&self) -> f64 {
        let mtp = self.mu_t_prime();
        if mtp > 0.0 {
            self.mu_s_prime() / mtp
        } else {
            0.0
        }
    }

    /// Effective attenuation coefficient `μ_eff = √(3 μ_a (μ_a + μ_s′))` (`m⁻¹`).
    ///
    /// Also written `σ_tr` in graphics subsurface-scattering literature
    /// (Jensen et al. 2001).
    #[inline]
    pub fn effective_attenuation(&self) -> f64 {
        float::sqrt(3.0 * self.mu_a * self.mu_t_prime())
    }

    /// Optical penetration depth `δ = 1 / μ_eff` (`m`), the distance over
    /// which diffuse fluence drops by a factor of `e`.
    #[inline]
    pub fn penetration_depth(&self) -> f64 {
        let mu_eff = self.effective_attenuation();
        if mu_eff > 0.0 {
            1.0 / mu_eff
        } else {
            f64::INFINITY
        }
    }

    /// Diffuse mean free path `ℓ_d = 1 / σ_tr = 1 / μ_eff` (`m`), matching the
    /// `mean_free_path` stored in `simbiguity-materials`'s `Subsurface` catalog
    /// (Jensen et al. 2001, Table 1).
    #[inline]
    pub fn diffuse_mean_free_path(&self) -> f64 {
        self.penetration_depth()
    }

    /// Transport mean free path `ℓ_t′ = 1 / (μ_a + μ_s′)` (`m`), the average
    /// distance a photon travels before its direction is effectively randomised.
    #[inline]
    pub fn transport_mean_free_path(&self) -> f64 {
        let mtp = self.mu_t_prime();
        if mtp > 0.0 {
            1.0 / mtp
        } else {
            f64::INFINITY
        }
    }

    /// Diffusion coefficient `D = 1 / (3 (μ_a + μ_s′))` (`m`).
    #[inline]
    pub fn diffusion_coefficient(&self) -> f64 {
        let mtp = self.mu_t_prime();
        if mtp > 0.0 {
            1.0 / (3.0 * mtp)
        } else {
            f64::INFINITY
        }
    }
}

/// One planar layer in a [`LayeredSlab`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layer {
    /// Human-readable label (e.g. `"scalp"`, `"skull"`, `"csf"`, `"brain"`).
    pub name: &'static str,
    /// Layer thickness in metres (`f64::INFINITY` is allowed for the bottom
    /// semi-infinite layer).
    pub thickness_m: f64,
    /// Optical parameters inside this layer.
    pub medium: OpticalMedium,
}

impl Layer {
    /// Constructs a finite or semi-infinite (`f64::INFINITY`) planar layer.
    pub fn new(
        name: &'static str,
        thickness_m: f64,
        medium: OpticalMedium,
    ) -> Result<Self, TurbidError> {
        if thickness_m.is_nan() || thickness_m <= 0.0 {
            return Err(TurbidError::InvalidDistance {
                name: "thickness_m",
                value: thickness_m,
            });
        }
        Ok(Self {
            name,
            thickness_m,
            medium,
        })
    }
}

/// A stack of horizontal planar layers illuminated from above (`z = 0`), with
/// ambient refractive indices above (`z < 0`) and below the bottom layer.
#[derive(Debug, Clone, PartialEq)]
pub struct LayeredSlab {
    /// Refractive index of the ambient medium above `z = 0` (typically `1.0`, air).
    pub ambient_n_top: f64,
    /// Refractive index of the ambient medium below the last layer (typically `1.0`).
    pub ambient_n_bottom: f64,
    /// Ordered layers from top (`z = 0`) downward.
    pub layers: Vec<Layer>,
}

impl LayeredSlab {
    /// Constructs a validated multi-layer slab.
    ///
    /// Only the final layer may have infinite thickness.
    pub fn new(
        ambient_n_top: f64,
        ambient_n_bottom: f64,
        layers: Vec<Layer>,
    ) -> Result<Self, TurbidError> {
        if !ambient_n_top.is_finite() || ambient_n_top < 1.0 {
            return Err(TurbidError::InvalidRefractiveIndex { n: ambient_n_top });
        }
        if !ambient_n_bottom.is_finite() || ambient_n_bottom < 1.0 {
            return Err(TurbidError::InvalidRefractiveIndex {
                n: ambient_n_bottom,
            });
        }
        if layers.is_empty() {
            return Err(TurbidError::EmptyLayers);
        }
        for layer in &layers[..layers.len() - 1] {
            if !layer.thickness_m.is_finite() {
                return Err(TurbidError::InvalidDistance {
                    name: "thickness_m",
                    value: layer.thickness_m,
                });
            }
        }
        Ok(Self {
            ambient_n_top,
            ambient_n_bottom,
            layers,
        })
    }

    /// A semi-infinite homogeneous medium under air (`ambient_n = 1.0`).
    pub fn semi_infinite(medium: OpticalMedium) -> Self {
        Self {
            ambient_n_top: 1.0,
            ambient_n_bottom: medium.n,
            layers: vec![Layer {
                name: "medium",
                thickness_m: f64::INFINITY,
                medium,
            }],
        }
    }

    /// A single finite slab of thickness `thickness_m` surrounded by air (`n = 1.0`).
    pub fn finite_slab(
        name: &'static str,
        thickness_m: f64,
        medium: OpticalMedium,
    ) -> Result<Self, TurbidError> {
        if !thickness_m.is_finite() || thickness_m <= 0.0 {
            return Err(TurbidError::InvalidDistance {
                name: "thickness_m",
                value: thickness_m,
            });
        }
        Self::new(1.0, 1.0, vec![Layer::new(name, thickness_m, medium)?])
    }

    /// Returns `(z_top, z_bottom)` depth bounds in metres for each layer.
    pub fn layer_bounds(&self) -> Vec<(f64, f64)> {
        let mut bounds = Vec::with_capacity(self.layers.len());
        let mut z = 0.0;
        for layer in &self.layers {
            let next = if layer.thickness_m.is_finite() {
                z + layer.thickness_m
            } else {
                f64::INFINITY
            };
            bounds.push((z, next));
            z = next;
        }
        bounds
    }

    /// Adult four-layer fNIRS head slab (scalp, skull, CSF, brain) following
    /// Okada & Delpy (2003) and Strangman et al. (2003).
    ///
    /// - Layer 0 (`"scalp"`): 5 mm thick; baseline blood oxygenation shifted by
    ///   `scalp_delta_hbo2_um` and `scalp_delta_hbr_um` (µM).
    /// - Layer 1 (`"skull"`): 7 mm thick; low-absorption bone scattering.
    /// - Layer 2 (`"csf"`): 2 mm thick; weakly scattering cerebrospinal fluid.
    /// - Layer 3 (`"brain"`): semi-infinite cortex; baseline blood oxygenation
    ///   shifted by `brain_delta_hbo2_um` and `brain_delta_hbr_um` (µM).
    pub fn adult_head_fnirs(
        wavelength_nm: f64,
        brain_delta_hbo2_um: f64,
        brain_delta_hbr_um: f64,
        scalp_delta_hbo2_um: f64,
        scalp_delta_hbr_um: f64,
    ) -> Result<Self, TurbidError> {
        // Reduced scattering scales gently as (λ / 800 nm)^(-0.9) in tissue
        // (Jacques 2013 power law).
        let scatter_scale = float::powf(wavelength_nm / 800.0, -0.9);

        // Baseline haemoglobin concentrations (mol/L): scalp ~45 µM HbO₂ / 20 µM HbR,
        // brain ~65 µM HbO₂ / 30 µM HbR (total ~95 µM in grey matter).
        let scalp_o2 = (45.0e-6 + scalp_delta_hbo2_um * 1.0e-6).max(1.0e-6);
        let scalp_r = (20.0e-6 + scalp_delta_hbr_um * 1.0e-6).max(1.0e-6);
        let brain_o2 = (65.0e-6 + brain_delta_hbo2_um * 1.0e-6).max(1.0e-6);
        let brain_r = (30.0e-6 + brain_delta_hbr_um * 1.0e-6).max(1.0e-6);

        let mu_a_scalp = tissue_absorption(wavelength_nm, scalp_o2, scalp_r, 0.70, 0.002)?;
        let mu_a_skull = tissue_absorption(wavelength_nm, 22.0e-6, 10.0e-6, 0.35, 0.0)?;
        let mu_a_csf = tissue_absorption(wavelength_nm, 0.0, 0.0, 0.99, 0.0)?;
        let mu_a_brain = tissue_absorption(wavelength_nm, brain_o2, brain_r, 0.78, 0.0)?;

        let scalp = OpticalMedium::from_reduced(mu_a_scalp, 1100.0 * scatter_scale, 0.85, 1.40)?;
        let skull = OpticalMedium::from_reduced(mu_a_skull, 1400.0 * scatter_scale, 0.85, 1.40)?;
        let csf = OpticalMedium::from_reduced(mu_a_csf, 100.0 * scatter_scale, 0.85, 1.33)?;
        let brain = OpticalMedium::from_reduced(mu_a_brain, 1200.0 * scatter_scale, 0.85, 1.40)?;

        Self::new(
            1.0,
            1.40,
            vec![
                Layer::new("scalp", 0.005, scalp)?,
                Layer::new("skull", 0.007, skull)?,
                Layer::new("csf", 0.002, csf)?,
                Layer::new("brain", f64::INFINITY, brain)?,
            ],
        )
    }
}

pub use crate::presets::{
    finger_tissue_at, marble_jensen, milk_jensen, skin_jensen, wax_candle, RgbMedium,
};

#[cfg(test)]
#[path = "medium_tests.rs"]
mod tests;
