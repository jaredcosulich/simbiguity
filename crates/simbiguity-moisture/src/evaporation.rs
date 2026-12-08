//! Evaporation to the air from a damp porous surface.
//!
//! Saturation vapour pressure follows the Magnus–Tetens formula:
//! `e_s(T) = 0.61078 · exp(17.27 · T / (T + 237.3))` in kilopascals for
//! temperature `T` in °C (2.338 kPa at 20 °C, within 0.04% of measured
//! 2.339 kPa). The driving potential is the vapour-pressure deficit
//! `VPD = e_s(T) · (1 − RH)`, scaled by an external mass-transfer coefficient
//! `k_m` (`m / (s · kPa)`).
//!
//! Along the perimeter of a wet patch where wet cells border drier cells,
//! vapour escapes into three dimensions rather than only upward, so
//! evaporation is strongly enhanced at the contact line (Deegan et al., 1997).

use simbiguity_math::float::exp;

use crate::MoistureError;

/// Default still-air evaporation mass-transfer coefficient in `m / (s · kPa)`.
///
/// At 20 °C and 40 % RH (`VPD ≈ 1.40 kPa`), this gives a flat-sheet
/// evaporation flux of `1.4 × 10⁻⁸ m/s` (`≈ 0.05 mm/h`), drying a 0.4 mm
/// cotton napkin over ~20–30 minutes and a 0.12 mm sheet of paper in several
/// minutes.
pub const DEFAULT_MASS_TRANSFER_COEFF: f64 = 1.0e-8;

/// Edge-evaporation enhancement factor at a wet/dry perimeter.
///
/// At the contact line of a drop on paper or cloth, vapour diffuses radially
/// into dry surrounding air rather than only upward through a humidified
/// boundary layer (Deegan et al., *Nature* 389, 1997). When every neighbour is
/// equally wet (such as a uniformly damp plaster wall), the edge factor is
/// zero and the baseline `k_m · VPD` flux applies uniformly.
pub const EDGE_EVAPORATION_BOOST: f64 = 30.0;

/// Ambient room air around a porous sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AmbientAir {
    /// Air temperature in degrees Celsius (°C).
    pub temp_c: f64,
    /// Relative humidity as a fraction `0..=1` (`0.5` = 50 % RH).
    pub relative_humidity: f64,
    /// Mass-transfer coefficient `k_m` in `m / (s · kPa)` (liquid water depth
    /// evaporated per second per kilopascal of vapour-pressure deficit).
    pub mass_transfer_coeff: f64,
}

impl AmbientAir {
    /// Standard indoor room air: 20 °C, 45 % RH, still air.
    pub const ROOM: AmbientAir = AmbientAir {
        temp_c: 20.0,
        relative_humidity: 0.45,
        mass_transfer_coeff: DEFAULT_MASS_TRANSFER_COEFF,
    };

    /// Warm, dry indoor air: 28 °C, 25 % RH.
    pub const WARM_DRY: AmbientAir = AmbientAir {
        temp_c: 28.0,
        relative_humidity: 0.25,
        mass_transfer_coeff: DEFAULT_MASS_TRANSFER_COEFF,
    };

    /// Cold, humid air: 10 °C, 80 % RH.
    pub const COLD_HUMID: AmbientAir = AmbientAir {
        temp_c: 10.0,
        relative_humidity: 0.80,
        mass_transfer_coeff: DEFAULT_MASS_TRANSFER_COEFF,
    };

    /// Creates an [`AmbientAir`] state with validated temperature (`-40..=100`
    /// °C), relative humidity (`0..=1`), and default mass-transfer coefficient.
    pub fn new(temp_c: f64, relative_humidity: f64) -> Result<AmbientAir, MoistureError> {
        let air = AmbientAir {
            temp_c,
            relative_humidity,
            mass_transfer_coeff: DEFAULT_MASS_TRANSFER_COEFF,
        };
        air.validate()?;
        Ok(air)
    }

    /// Returns a copy with a custom mass-transfer coefficient (`m / (s · kPa)`).
    pub fn with_mass_transfer_coeff(
        mut self,
        mass_transfer_coeff: f64,
    ) -> Result<AmbientAir, MoistureError> {
        if !mass_transfer_coeff.is_finite() || mass_transfer_coeff < 0.0 {
            return Err(MoistureError::InvalidParameter("mass_transfer_coeff"));
        }
        self.mass_transfer_coeff = mass_transfer_coeff;
        Ok(self)
    }

    /// Checks that temperature, relative humidity and mass-transfer coefficient
    /// are finite and within physical bounds.
    pub fn validate(&self) -> Result<(), MoistureError> {
        if !self.temp_c.is_finite() || !(-60.0..=120.0).contains(&self.temp_c) {
            return Err(MoistureError::InvalidParameter("temp_c"));
        }
        if !self.relative_humidity.is_finite() || !(0.0..=1.0).contains(&self.relative_humidity) {
            return Err(MoistureError::InvalidParameter("relative_humidity"));
        }
        if !self.mass_transfer_coeff.is_finite() || self.mass_transfer_coeff < 0.0 {
            return Err(MoistureError::InvalidParameter("mass_transfer_coeff"));
        }
        Ok(())
    }
}

impl Default for AmbientAir {
    fn default() -> Self {
        Self::ROOM
    }
}

/// Saturation vapour pressure of water at `temp_c` (°C), in kilopascals (kPa),
/// by the Magnus–Tetens formula:
/// `e_s(T) = 0.61078 · exp(17.27 · T / (T + 237.3))`.
pub fn saturation_vapour_pressure_kpa(temp_c: f64) -> f64 {
    if !temp_c.is_finite() || temp_c <= -237.0 {
        return 0.0;
    }
    0.610_78 * exp(17.27 * temp_c / (temp_c + 237.3))
}

/// Vapour-pressure deficit `e_s(T) · (1 − RH)` in kilopascals (kPa).
/// Zero at 100 % relative humidity; rises steeply with warmer, drier air.
pub fn vapour_pressure_deficit_kpa(air: AmbientAir) -> f64 {
    let rh = air.relative_humidity.clamp(0.0, 1.0);
    saturation_vapour_pressure_kpa(air.temp_c) * (1.0 - rh)
}

/// Baseline flat-sheet evaporation flux in metres of liquid water per second
/// (`m/s`), equal to `k_m · VPD`.
pub fn evaporation_flux_m_per_s(air: AmbientAir) -> f64 {
    if !air.mass_transfer_coeff.is_finite() || air.mass_transfer_coeff <= 0.0 {
        return 0.0;
    }
    air.mass_transfer_coeff * vapour_pressure_deficit_kpa(air)
}

/// Local perimeter-exposure factor `0..=1` for cell `(x, y)` on a sheet with
/// moisture grid `theta` and saturated moisture content `theta_sat`.
///
/// Measures the average fractional wetness deficit of the cell's 4-neighbours
/// relative to the cell itself. A uniformly damp wall has `0.0` everywhere;
/// the outer rim of a wet drop bordering dry pores approaches `0.5–0.75`.
pub(crate) fn perimeter_exposure(
    theta: &[f64],
    width: usize,
    height: usize,
    x: usize,
    y: usize,
    theta_sat: f64,
) -> f64 {
    if theta_sat <= 0.0 {
        return 0.0;
    }
    let idx = y * width + x;
    let s = theta[idx] / theta_sat;
    if s <= 1e-12 {
        return 0.0;
    }
    let mut dry_sum = 0.0;
    let mut count = 0.0;
    if x > 0 {
        let sn = theta[idx - 1] / theta_sat;
        if sn < s {
            dry_sum += (s - sn) / s;
        }
        count += 1.0;
    }
    if x + 1 < width {
        let sn = theta[idx + 1] / theta_sat;
        if sn < s {
            dry_sum += (s - sn) / s;
        }
        count += 1.0;
    }
    if y > 0 {
        let sn = theta[idx - width] / theta_sat;
        if sn < s {
            dry_sum += (s - sn) / s;
        }
        count += 1.0;
    }
    if y + 1 < height {
        let sn = theta[idx + width] / theta_sat;
        if sn < s {
            dry_sum += (s - sn) / s;
        }
        count += 1.0;
    }
    if count > 0.0 {
        dry_sum / count
    } else {
        0.0
    }
}

/// Stage-1 drying availability factor `s / (s + 0.01)` for relative saturation
/// `s = θ / θ_sat`. Remains close to `1` across the constant-rate drying
/// regime and smoothly tapers to `0` as the pores empty.
#[inline]
pub(crate) fn surface_availability(saturation: f64) -> f64 {
    let s = saturation.max(0.0);
    s / (s + 0.01)
}
