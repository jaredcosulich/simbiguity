//! Below-ground root architecture and water-uptake traits per botanical species.
//!
//! Parameters follow ArchiSimple (Pagès et al. 2014) for tip elongation,
//! gravitropism, hydrotropism, inter-branch spacing, and order-specific
//! lifespan, paired with Feddes water-stress potential thresholds.

use crate::error::PlantError;

/// Below-ground root architecture and water-uptake traits of a [`crate::Species`]
/// in the style of ArchiSimple (Pagès et al. 2014) with Feddes water-stress
/// reduction near permanent wilting (`−1.5 MPa`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RootTraits {
    /// Primary taproot elongation rate in unstressed wet soil, metres per day.
    pub taproot_elongation_m_per_day: f64,
    /// Elongation-rate multiplier per branching order (`0 < r <= 1`).
    pub lateral_elongation_ratio: f64,
    /// Tip radius of the primary taproot, metres.
    pub taproot_radius_m: f64,
    /// Radius multiplier per branching order (`0 < r <= 1`).
    pub lateral_radius_ratio: f64,
    /// Downward gravitropism steering strength (dimensionless).
    pub gravitropism: f64,
    /// Hydrotropic steering strength toward wetter soil gradients.
    pub hydrotropism: f64,
    /// Inter-branch distance along a parent root axis, metres.
    pub branching_spacing_m: f64,
    /// Unbranched apical zone behind each growing root tip, metres.
    pub apical_zone_m: f64,
    /// Emergence angle of new lateral roots from their parent axis, radians.
    pub branch_angle_rad: f64,
    /// Maximum branching order (`0` = taproot only, `1` = primary laterals, …).
    pub max_order: u32,
    /// Active growth lifespan per branching order (`[order0, order1, order2, order3+]`), days.
    pub order_lifespan_days: [f64; 4],
    /// Soil water potential below which Feddes water stress begins (MPa, `< 0`).
    pub stress_onset_potential_mpa: f64,
    /// Permanent wilting point water potential where uptake reaches zero (MPa, default `−1.5`).
    pub wilting_potential_mpa: f64,
    /// Nominal daily transpiration demand of a young plant, cubic metres per day.
    pub base_transpiration_m3_per_day: f64,
}

impl RootTraits {
    /// Deep taproot architecture characteristic of oak (*Quercus robur*).
    pub const fn oak() -> RootTraits {
        RootTraits {
            taproot_elongation_m_per_day: 0.01,
            lateral_elongation_ratio: 0.68,
            taproot_radius_m: 0.0055,
            lateral_radius_ratio: 0.58,
            gravitropism: 0.52,
            hydrotropism: 1.85,
            branching_spacing_m: 0.065,
            apical_zone_m: 0.04,
            branch_angle_rad: 1.05,
            max_order: 2,
            order_lifespan_days: [360.0, 200.0, 110.0, 60.0],
            stress_onset_potential_mpa: -0.10,
            wilting_potential_mpa: -1.50,
            base_transpiration_m3_per_day: 0.0045,
        }
    }

    /// Shallow, wide-spreading fibrous root system of silver birch (*Betula pendula*).
    pub const fn birch() -> RootTraits {
        RootTraits {
            taproot_elongation_m_per_day: 0.01,
            lateral_elongation_ratio: 0.78,
            taproot_radius_m: 0.0042,
            lateral_radius_ratio: 0.62,
            gravitropism: 0.34,
            hydrotropism: 2.15,
            branching_spacing_m: 0.055,
            apical_zone_m: 0.035,
            branch_angle_rad: 1.18,
            max_order: 2,
            order_lifespan_days: [320.0, 190.0, 100.0, 55.0],
            stress_onset_potential_mpa: -0.08,
            wilting_potential_mpa: -1.50,
            base_transpiration_m3_per_day: 0.0050,
        }
    }

    /// Spreading heart-root system of maple (*Acer rubrum*).
    pub const fn maple() -> RootTraits {
        RootTraits {
            taproot_elongation_m_per_day: 0.01,
            lateral_elongation_ratio: 0.74,
            taproot_radius_m: 0.0048,
            lateral_radius_ratio: 0.60,
            gravitropism: 0.42,
            hydrotropism: 2.00,
            branching_spacing_m: 0.060,
            apical_zone_m: 0.038,
            branch_angle_rad: 1.10,
            max_order: 2,
            order_lifespan_days: [340.0, 195.0, 105.0, 55.0],
            stress_onset_potential_mpa: -0.10,
            wilting_potential_mpa: -1.50,
            base_transpiration_m3_per_day: 0.0048,
        }
    }

    /// Deep drought-hardy taproot of Scots pine (*Pinus sylvestris*).
    pub const fn pine() -> RootTraits {
        RootTraits {
            taproot_elongation_m_per_day: 0.01,
            lateral_elongation_ratio: 0.62,
            taproot_radius_m: 0.0052,
            lateral_radius_ratio: 0.56,
            gravitropism: 0.62,
            hydrotropism: 1.60,
            branching_spacing_m: 0.075,
            apical_zone_m: 0.045,
            branch_angle_rad: 0.98,
            max_order: 2,
            order_lifespan_days: [400.0, 220.0, 120.0, 65.0],
            stress_onset_potential_mpa: -0.14,
            wilting_potential_mpa: -1.50,
            base_transpiration_m3_per_day: 0.0036,
        }
    }

    /// Compact orchard root system of apple (*Malus domestica*).
    pub const fn apple() -> RootTraits {
        RootTraits {
            taproot_elongation_m_per_day: 0.01,
            lateral_elongation_ratio: 0.72,
            taproot_radius_m: 0.0045,
            lateral_radius_ratio: 0.60,
            gravitropism: 0.44,
            hydrotropism: 1.95,
            branching_spacing_m: 0.058,
            apical_zone_m: 0.035,
            branch_angle_rad: 1.12,
            max_order: 2,
            order_lifespan_days: [330.0, 185.0, 95.0, 50.0],
            stress_onset_potential_mpa: -0.09,
            wilting_potential_mpa: -1.50,
            base_transpiration_m3_per_day: 0.0042,
        }
    }

    /// Dense shallow fine-root mat of a hedge shrub.
    pub const fn hedge() -> RootTraits {
        RootTraits {
            taproot_elongation_m_per_day: 0.01,
            lateral_elongation_ratio: 0.80,
            taproot_radius_m: 0.0034,
            lateral_radius_ratio: 0.64,
            gravitropism: 0.30,
            hydrotropism: 2.20,
            branching_spacing_m: 0.045,
            apical_zone_m: 0.028,
            branch_angle_rad: 1.22,
            max_order: 2,
            order_lifespan_days: [280.0, 160.0, 85.0, 45.0],
            stress_onset_potential_mpa: -0.08,
            wilting_potential_mpa: -1.50,
            base_transpiration_m3_per_day: 0.0030,
        }
    }

    /// Validates all root trait parameters.
    pub fn validate(&self) -> Result<(), PlantError> {
        if !(self.taproot_elongation_m_per_day.is_finite()
            && self.taproot_elongation_m_per_day > 0.0)
        {
            return Err(PlantError::InvalidSpecies(
                "taproot_elongation_m_per_day must be > 0",
            ));
        }
        if !(self.lateral_elongation_ratio.is_finite()
            && self.lateral_elongation_ratio > 0.0
            && self.lateral_elongation_ratio <= 1.0)
        {
            return Err(PlantError::InvalidSpecies(
                "lateral_elongation_ratio must be in (0, 1]",
            ));
        }
        if !(self.taproot_radius_m.is_finite() && self.taproot_radius_m > 0.0) {
            return Err(PlantError::InvalidSpecies("taproot_radius_m must be > 0"));
        }
        if !(self.lateral_radius_ratio.is_finite()
            && self.lateral_radius_ratio > 0.0
            && self.lateral_radius_ratio <= 1.0)
        {
            return Err(PlantError::InvalidSpecies(
                "lateral_radius_ratio must be in (0, 1]",
            ));
        }
        if !(self.gravitropism.is_finite() && self.gravitropism >= 0.0) {
            return Err(PlantError::InvalidSpecies("gravitropism must be >= 0"));
        }
        if !(self.hydrotropism.is_finite() && self.hydrotropism >= 0.0) {
            return Err(PlantError::InvalidSpecies("hydrotropism must be >= 0"));
        }
        if !(self.branching_spacing_m.is_finite() && self.branching_spacing_m > 0.0) {
            return Err(PlantError::InvalidSpecies(
                "branching_spacing_m must be > 0",
            ));
        }
        if !(self.apical_zone_m.is_finite() && self.apical_zone_m >= 0.0) {
            return Err(PlantError::InvalidSpecies("apical_zone_m must be >= 0"));
        }
        if !(self.branch_angle_rad.is_finite()
            && self.branch_angle_rad > 0.0
            && self.branch_angle_rad < core::f64::consts::PI)
        {
            return Err(PlantError::InvalidSpecies(
                "branch_angle_rad must be in (0, pi)",
            ));
        }
        if !(self.wilting_potential_mpa.is_finite()
            && self.stress_onset_potential_mpa.is_finite()
            && self.wilting_potential_mpa < self.stress_onset_potential_mpa
            && self.stress_onset_potential_mpa <= 0.0)
        {
            return Err(PlantError::InvalidSpecies(
                "wilting_potential_mpa must be < stress_onset_potential_mpa <= 0",
            ));
        }
        if !(self.base_transpiration_m3_per_day.is_finite()
            && self.base_transpiration_m3_per_day >= 0.0)
        {
            return Err(PlantError::InvalidSpecies(
                "base_transpiration_m3_per_day must be >= 0",
            ));
        }
        Ok(())
    }
}
