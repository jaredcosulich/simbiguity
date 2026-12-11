//! Cited RGB translucent material presets and vascularised soft-tissue optical models.
//!
//! Includes the measured scattering and absorption parameters of
//! **Jensen et al. (2001)** Table 1 (`skin_jensen`, `marble_jensen`, `milk_jensen`),
//! a candle wax preset (`wax_candle`), and a spectral finger-tissue helper
//! (`finger_tissue_at`) built on [`crate::chromophores::tissue_absorption`].

use simbiguity_math::float;

use crate::chromophores::tissue_absorption;
use crate::error::TurbidError;
use crate::medium::OpticalMedium;

/// Three-channel (RGB) turbid optical properties for comparing translucent
/// materials such as skin, marble, milk and candle wax.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RgbMedium {
    /// Red channel medium (~650 nm).
    pub red: OpticalMedium,
    /// Green channel medium (~550 nm).
    pub green: OpticalMedium,
    /// Blue channel medium (~450 nm).
    pub blue: OpticalMedium,
}

impl RgbMedium {
    /// Diffuse mean free paths `[ℓ_d,R, ℓ_d,G, ℓ_d,B]` in metres, matching the
    /// format of `simbiguity-materials`'s `Subsurface::mean_free_path`.
    pub fn diffuse_mean_free_paths(&self) -> [f64; 3] {
        [
            self.red.diffuse_mean_free_path(),
            self.green.diffuse_mean_free_path(),
            self.blue.diffuse_mean_free_path(),
        ]
    }
}

/// Human skin (Jensen et al. 2001, Table 1 Skin1; Donner & Jensen 2005):
/// `μ_s′ = [0.74, 0.88, 1.01] mm⁻¹`, `μ_a = [0.032, 0.17, 0.48] mm⁻¹`, `g = 0.80`, `n = 1.40`.
pub fn skin_jensen() -> RgbMedium {
    RgbMedium {
        red: OpticalMedium {
            mu_a: 32.0,
            mu_s: 740.0 / 0.20,
            g: 0.80,
            n: 1.40,
        },
        green: OpticalMedium {
            mu_a: 170.0,
            mu_s: 880.0 / 0.20,
            g: 0.80,
            n: 1.40,
        },
        blue: OpticalMedium {
            mu_a: 480.0,
            mu_s: 1010.0 / 0.20,
            g: 0.80,
            n: 1.40,
        },
    }
}

/// Carrara / white marble (Jensen et al. 2001, Table 1):
/// `μ_s′ = [2.19, 2.62, 3.00] mm⁻¹`, `μ_a = [0.0021, 0.0041, 0.0071] mm⁻¹`, `g = 0.0`, `n = 1.50`.
pub fn marble_jensen() -> RgbMedium {
    RgbMedium {
        red: OpticalMedium {
            mu_a: 2.1,
            mu_s: 2190.0,
            g: 0.0,
            n: 1.50,
        },
        green: OpticalMedium {
            mu_a: 4.1,
            mu_s: 2620.0,
            g: 0.0,
            n: 1.50,
        },
        blue: OpticalMedium {
            mu_a: 7.1,
            mu_s: 3000.0,
            g: 0.0,
            n: 1.50,
        },
    }
}

/// Whole milk (Jensen et al. 2001, Table 1):
/// `μ_s′ = [2.55, 3.21, 3.77] mm⁻¹`, `μ_a = [0.0011, 0.0024, 0.014] mm⁻¹`, `g = 0.75`, `n = 1.35`.
pub fn milk_jensen() -> RgbMedium {
    RgbMedium {
        red: OpticalMedium {
            mu_a: 1.1,
            mu_s: 2550.0 / 0.25,
            g: 0.75,
            n: 1.35,
        },
        green: OpticalMedium {
            mu_a: 2.4,
            mu_s: 3210.0 / 0.25,
            g: 0.75,
            n: 1.35,
        },
        blue: OpticalMedium {
            mu_a: 14.0,
            mu_s: 3770.0 / 0.25,
            g: 0.75,
            n: 1.35,
        },
    }
}

/// Paraffin / beeswax candle wax: deep warm red/amber penetration with strong
/// blue absorption so candle crowns glow amber (`g = 0.65`, `n = 1.44`).
pub fn wax_candle() -> RgbMedium {
    RgbMedium {
        red: OpticalMedium {
            mu_a: 1.9,
            mu_s: 900.0 / 0.35,
            g: 0.65,
            n: 1.44,
        },
        green: OpticalMedium {
            mu_a: 6.2,
            mu_s: 1030.0 / 0.35,
            g: 0.65,
            n: 1.44,
        },
        blue: OpticalMedium {
            mu_a: 34.0,
            mu_s: 1210.0 / 0.35,
            g: 0.65,
            n: 1.44,
        },
    }
}

/// Vascularised soft tissue (such as a human finger) at `wavelength_nm`
/// (`[450, 950]` nm), given blood oxygen saturation `spo2` in `[0, 1]` and
/// blood volume fraction `blood_fraction` (typically `0.02–0.05` for a finger;
/// whole blood haemoglobin concentration is `2.3 mM` = `150 g/L`).
pub fn finger_tissue_at(
    wavelength_nm: f64,
    spo2: f64,
    blood_fraction: f64,
) -> Result<OpticalMedium, TurbidError> {
    if !spo2.is_finite() || !(0.0..=1.0).contains(&spo2) {
        return Err(TurbidError::InvalidCoefficient {
            name: "spo2",
            value: spo2,
        });
    }
    if !blood_fraction.is_finite() || !(0.0..=1.0).contains(&blood_fraction) {
        return Err(TurbidError::InvalidCoefficient {
            name: "blood_fraction",
            value: blood_fraction,
        });
    }
    // Whole blood is ~150 g/L Hb ≈ 2.33 mmol/L (tetramer MW 64,500 g/mol).
    let total_hb_molar = 2.33e-3 * blood_fraction;
    let hbo2 = total_hb_molar * spo2;
    let hbr = total_hb_molar * (1.0 - spo2);
    // Bulk-averaged melanosome fraction across a ~10 mm finger (epidermis is ~0.06 mm).
    let mu_a = tissue_absorption(wavelength_nm, hbo2, hbr, 0.72, 0.0002)?;
    // Reduced scattering of dermis/soft tissue (Jacques 2013):
    // μ_s′ ≈ 1.2 mm⁻¹ at 650 nm, rising toward shorter wavelengths.
    let mu_s_prime = 1200.0 * float::powf(wavelength_nm / 650.0, -1.2);
    OpticalMedium::from_reduced(mu_a, mu_s_prime, 0.80, 1.40)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every Jensen material preset has red penetration greater than blue and
    /// positive diffuse mean free paths across all three RGB channels.
    #[test]
    fn rgb_presets_have_ordered_penetration_depths() {
        for preset in [skin_jensen(), marble_jensen(), milk_jensen(), wax_candle()] {
            let mfp = preset.diffuse_mean_free_paths();
            assert!(mfp[0] > mfp[1] && mfp[1] > mfp[2] && mfp[2] > 0.0);
        }
    }

    /// Finger soft tissue absorbs blue (450 nm) far more strongly than red
    /// (650 nm), and deoxygenating blood increases red absorption sharply.
    #[test]
    fn finger_tissue_red_penetrates_far_deeper_than_blue() {
        let red_oxy = finger_tissue_at(650.0, 0.96, 0.03).expect("red oxy");
        let blue_oxy = finger_tissue_at(450.0, 0.96, 0.03).expect("blue oxy");
        let red_deoxy = finger_tissue_at(650.0, 0.60, 0.03).expect("red deoxy");

        assert!(red_oxy.penetration_depth() > 5.0 * blue_oxy.penetration_depth());
        assert!(red_deoxy.mu_a > red_oxy.mu_a * 2.0);
    }

    /// Out-of-range oxygen saturation, blood volume fraction, or wavelength
    /// returns the matching `TurbidError`.
    #[test]
    fn finger_tissue_rejects_invalid_inputs() {
        assert!(matches!(
            finger_tissue_at(650.0, 1.2, 0.03),
            Err(TurbidError::InvalidCoefficient { name: "spo2", .. })
        ));
        assert!(matches!(
            finger_tissue_at(650.0, 0.95, -0.01),
            Err(TurbidError::InvalidCoefficient {
                name: "blood_fraction",
                ..
            })
        ));
        assert!(matches!(
            finger_tissue_at(300.0, 0.95, 0.03),
            Err(TurbidError::WavelengthOutOfRange { .. })
        ));
    }
}
