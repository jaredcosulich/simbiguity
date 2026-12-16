//! Closed-form Bagnold (1941) aeolian saltation threshold and mass-flux laws,
//! plus grain material presets for dry quartz sand and age-cohesive snow
//! (Li & Pomeroy 1997).
//!
//! - **Fluid threshold friction velocity** (Bagnold 1941):
//!   ```text
//!   u*t = A · √(((ρs − ρ) / ρ) · g · d)
//!   ```
//!   For standard `0.25 mm` quartz sand (`A = 0.1`, `ρs = 2650 kg/m³`,
//!   `ρ = 1.225 kg/m³`, `g = 9.81 m/s²`), `u*t ≈ 0.230 m/s`.
//! - **Bagnold saltation mass flux** (Bagnold 1941):
//!   ```text
//!   q = C · √(d / D) · (ρ / g) · u*³    for u* ≥ u*t,  else 0
//!   ```
//!   with reference grain diameter `D = 0.25 mm` and empirical sorting factor
//!   `C = 1.8` for naturally graded dune sand. At `u* = 0.4 m/s`,
//!   `q ≈ 0.01439 kg/(m·s)`.
//! - **Snow cohesion with age** (Li & Pomeroy 1997): fresh dry snow starts
//!   with a lower threshold than quartz sand because of its lower grain
//!   density, while sintering over hours increases inter-grain cohesive shear
//!   stress and raises `u*t`.

use simbiguity_math::float::{exp, round, sqrt};

use crate::error::{check_non_negative, check_positive, check_range, AeolianError};

/// Standard sea-level gravitational acceleration `g` (m/s²).
pub const STANDARD_GRAVITY: f64 = 9.81;

/// Standard sea-level dry air density `ρ` at 15 °C (kg/m³).
pub const STANDARD_AIR_DENSITY: f64 = 1.225;

/// Bagnold's reference quartz grain diameter `D = 0.25 mm` (m).
pub const BAGNOLD_REFERENCE_DIAMETER_M: f64 = 0.000_25;

/// Leeward airflow separation / shadow-zone angle (15°, Werner 1995).
pub const SHADOW_ANGLE_DEG: f64 = 15.0;

/// Tangent of [`SHADOW_ANGLE_DEG`] (`tan(15°) ≈ 0.267949`).
pub const TAN_SHADOW_ANGLE: f64 = 0.267_949_192_431_122_7;

/// Physical properties of a wind-transported granular material (sand or snow).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GrainMaterial {
    /// Median grain diameter `d` (m).
    pub grain_diameter_m: f64,
    /// Solid grain density `ρs` (kg/m³).
    pub grain_density_kg_m3: f64,
    /// Packed bulk bed density `ρb` (kg/m³), converting mass flux to bulk volume flux.
    pub bulk_density_kg_m3: f64,
    /// Air density `ρ` (kg/m³).
    pub air_density_kg_m3: f64,
    /// Gravitational acceleration `g` (m/s²).
    pub gravity_m_s2: f64,
    /// Bagnold fluid threshold coefficient `A` (dimensionless, typically `0.1`).
    pub bagnold_a: f64,
    /// Bagnold flux sorting coefficient `C` (`1.5` uniform, `1.8` natural dune sand, `2.8` wide range).
    pub bagnold_c: f64,
    /// Angle of repose (degrees) limiting slip-face slopes during avalanching.
    pub angle_of_repose_deg: f64,
    /// Explicit inter-grain cohesive shear stress (Pa); `0.0` for dry sand.
    pub cohesion_pa: f64,
    /// Sintering age (hours) for snowpacks (Li & Pomeroy 1997); `0.0` for sand and fresh snow.
    pub age_hours: f64,
    /// Werner (1995) probability that a hopping slab deposits on an existing bed (`(0, 1]`).
    pub p_deposit_bed: f64,
    /// Werner (1995) probability that a hopping slab deposits on bare bedrock (`(0, 1]`).
    pub p_deposit_bare: f64,
}

impl GrainMaterial {
    /// Standard naturally graded `0.25 mm` desert quartz dune sand
    /// (`A = 0.1`, `C = 1.8`, `ρs = 2650 kg/m³`, `ρ = 1.225 kg/m³`, repose `33.0°`).
    pub const fn sand() -> Self {
        Self {
            grain_diameter_m: BAGNOLD_REFERENCE_DIAMETER_M,
            grain_density_kg_m3: 2_650.0,
            bulk_density_kg_m3: 1_600.0,
            air_density_kg_m3: STANDARD_AIR_DENSITY,
            gravity_m_s2: STANDARD_GRAVITY,
            bagnold_a: 0.1,
            bagnold_c: 1.8,
            angle_of_repose_deg: 33.0,
            cohesion_pa: 0.0,
            age_hours: 0.0,
            p_deposit_bed: 0.60,
            p_deposit_bare: 0.35,
        }
    }

    /// Fine `0.15 mm` quartz sand with a lower fluid threshold and slightly softer slip face.
    pub const fn fine_sand() -> Self {
        Self {
            grain_diameter_m: 0.000_15,
            grain_density_kg_m3: 2_650.0,
            bulk_density_kg_m3: 1_550.0,
            air_density_kg_m3: STANDARD_AIR_DENSITY,
            gravity_m_s2: STANDARD_GRAVITY,
            bagnold_a: 0.105,
            bagnold_c: 1.8,
            angle_of_repose_deg: 32.5,
            cohesion_pa: 0.0,
            age_hours: 0.0,
            p_deposit_bed: 0.58,
            p_deposit_bare: 0.34,
        }
    }

    /// Fresh, loose, dry alpine snow (`d = 0.35 mm`, ice-grain density `917 kg/m³`,
    /// bulk pack density `150 kg/m³`, zero sintering age, `u*t ≈ 0.156 m/s`).
    pub const fn fresh_snow() -> Self {
        Self {
            grain_diameter_m: 0.000_35,
            grain_density_kg_m3: 917.0,
            bulk_density_kg_m3: 150.0,
            air_density_kg_m3: 1.29,
            gravity_m_s2: STANDARD_GRAVITY,
            bagnold_a: 0.1,
            bagnold_c: 1.5,
            angle_of_repose_deg: 33.5,
            cohesion_pa: 0.0,
            age_hours: 0.0,
            p_deposit_bed: 0.65,
            p_deposit_bare: 0.40,
        }
    }

    /// Aged, wind-hardened sintered snow (`48 h` age + baseline cohesion,
    /// bulk pack density `320 kg/m³`, elevated threshold `u*t ≈ 0.416 m/s`
    /// after Li & Pomeroy 1997).
    pub const fn old_snow() -> Self {
        Self {
            grain_diameter_m: 0.000_35,
            grain_density_kg_m3: 917.0,
            bulk_density_kg_m3: 320.0,
            air_density_kg_m3: 1.29,
            gravity_m_s2: STANDARD_GRAVITY,
            bagnold_a: 0.1,
            bagnold_c: 1.5,
            angle_of_repose_deg: 34.0,
            cohesion_pa: 0.06,
            age_hours: 48.0,
            p_deposit_bed: 0.68,
            p_deposit_bare: 0.45,
        }
    }

    /// Returns a copy of this material with sintering `age_hours` (hours).
    pub const fn with_age_hours(mut self, age_hours: f64) -> Self {
        self.age_hours = age_hours;
        self
    }

    /// Returns a copy of this material with explicit inter-grain cohesion `cohesion_pa` (Pa).
    pub const fn with_cohesion_pa(mut self, cohesion_pa: f64) -> Self {
        self.cohesion_pa = cohesion_pa;
        self
    }

    /// Returns a copy of this material with angle of repose `angle_deg` (degrees).
    pub const fn with_angle_of_repose_deg(mut self, angle_deg: f64) -> Self {
        self.angle_of_repose_deg = angle_deg;
        self
    }

    /// Returns a copy of this material with grain diameter `diameter_m` (m).
    pub const fn with_grain_diameter_m(mut self, diameter_m: f64) -> Self {
        self.grain_diameter_m = diameter_m;
        self
    }

    /// Validates that every physical property is finite and within its domain.
    pub fn validate(&self) -> Result<(), AeolianError> {
        check_positive("grain_diameter_m", self.grain_diameter_m)?;
        check_positive("grain_density_kg_m3", self.grain_density_kg_m3)?;
        check_positive("bulk_density_kg_m3", self.bulk_density_kg_m3)?;
        check_positive("air_density_kg_m3", self.air_density_kg_m3)?;
        if self.grain_density_kg_m3 <= self.air_density_kg_m3 {
            return Err(AeolianError::InvalidParameter {
                name: "grain_density_kg_m3",
                value: self.grain_density_kg_m3,
                expected: "> air_density_kg_m3",
            });
        }
        check_positive("gravity_m_s2", self.gravity_m_s2)?;
        check_positive("bagnold_a", self.bagnold_a)?;
        check_positive("bagnold_c", self.bagnold_c)?;
        check_range(
            "angle_of_repose_deg",
            self.angle_of_repose_deg,
            5.0,
            80.0,
            "finite in [5, 80] degrees",
        )?;
        check_non_negative("cohesion_pa", self.cohesion_pa)?;
        check_non_negative("age_hours", self.age_hours)?;
        check_range(
            "p_deposit_bed",
            self.p_deposit_bed,
            0.05,
            1.0,
            "finite in [0.05, 1.0]",
        )?;
        check_range(
            "p_deposit_bare",
            self.p_deposit_bare,
            0.05,
            1.0,
            "finite in [0.05, 1.0]",
        )?;
        Ok(())
    }
}

/// Computes additional inter-grain cohesive shear stress (Pa) developed by
/// snow sintering over `age_hours` hours (Li & Pomeroy 1997).
///
/// Returns `0.0` for `age_hours <= 0.0` (dry sand and freshly fallen snow)
/// and saturates smoothly toward `0.18 Pa` with a `36 h` sintering timescale.
#[inline]
pub fn snow_age_cohesion_pa(age_hours: f64) -> f64 {
    if !age_hours.is_finite() || age_hours <= 0.0 {
        return 0.0;
    }
    0.18 * (1.0 - exp(-age_hours / 36.0))
}

/// Computes Bagnold's fluid threshold friction velocity `u*t` (m/s) for `material`:
///
/// ```text
/// u*t,g = A · √(((ρs − ρ) / ρ) · g · d)
/// u*t   = √(u*t,g² + τ_cohesion / ρ)
/// ```
///
/// For dry sand (`cohesion_pa == 0`, `age_hours == 0`), this reduces identically
/// to Bagnold's `A · √(((ρs − ρ) / ρ) · g · d)` (`0.2303 m/s` for `0.25 mm` quartz).
/// Returns `0.0` if the material has invalid non-positive densities or diameter.
pub fn threshold_friction_velocity(material: &GrainMaterial) -> f64 {
    if material.grain_diameter_m <= 0.0
        || material.air_density_kg_m3 <= 0.0
        || material.grain_density_kg_m3 <= material.air_density_kg_m3
        || material.gravity_m_s2 <= 0.0
        || material.bagnold_a <= 0.0
    {
        return 0.0;
    }
    let density_ratio =
        (material.grain_density_kg_m3 - material.air_density_kg_m3) / material.air_density_kg_m3;
    let u_grav = material.bagnold_a
        * sqrt(density_ratio * material.gravity_m_s2 * material.grain_diameter_m);
    let tau_c = material.cohesion_pa.max(0.0) + snow_age_cohesion_pa(material.age_hours);
    if tau_c <= 0.0 {
        u_grav
    } else {
        sqrt(u_grav * u_grav + tau_c / material.air_density_kg_m3)
    }
}

/// Computes Bagnold's equilibrium saltation mass flux `q` (kg/(m·s)) for
/// `material` at friction velocity `friction_velocity` (`u*`, m/s):
///
/// ```text
/// q = C · √(d / D) · (ρ / g) · u*³    if u* ≥ u*t
/// q = 0                               if u* < u*t
/// ```
///
/// Strictly returns `0.0` below [`threshold_friction_velocity`], for non-positive
/// wind, or for non-finite inputs.
pub fn bagnold_flux(material: &GrainMaterial, friction_velocity: f64) -> f64 {
    if !friction_velocity.is_finite() || friction_velocity <= 0.0 {
        return 0.0;
    }
    let u_t = threshold_friction_velocity(material);
    if u_t <= 0.0 || friction_velocity < u_t {
        return 0.0;
    }
    let size_factor = sqrt(material.grain_diameter_m / BAGNOLD_REFERENCE_DIAMETER_M);
    let u3 = friction_velocity * friction_velocity * friction_velocity;
    material.bagnold_c * size_factor * (material.air_density_kg_m3 / material.gravity_m_s2) * u3
}

/// Computes bulk volumetric saltation flux `q_v = q / ρ_bulk` (m²/s), the
/// cross-sectional bulk sand or snow volume passing a 1 m transverse line per second.
#[inline]
pub fn volumetric_flux(material: &GrainMaterial, friction_velocity: f64) -> f64 {
    if material.bulk_density_kg_m3 <= 0.0 {
        return 0.0;
    }
    bagnold_flux(material, friction_velocity) / material.bulk_density_kg_m3
}

/// Derives the discrete Werner slab hop length (in grid cells, clamped to `1..=4`)
/// from the excess friction velocity ratio `u* / u*t`.
#[inline]
pub fn saltation_hop_cells(material: &GrainMaterial, friction_velocity: f64) -> usize {
    let u_t = threshold_friction_velocity(material);
    if u_t <= 0.0 || !friction_velocity.is_finite() || friction_velocity < u_t {
        return 0;
    }
    let excess = friction_velocity / u_t;
    let raw = round(1.25 * excess) as usize;
    raw.clamp(1, 4)
}
