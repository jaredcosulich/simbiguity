//! Rothermel (1972) surface fire spread model with Anderson (1982) 13 and
//! Scott & Burgan (2005) 40 standard fire behavior fuel models.
//!
//! Public inputs and outputs use SI units (m, m/s, kg/m², m⁻¹, kJ/kg, kW/m²).
//! Internal algebra uses the exact US customary formulation of Rothermel (1972),
//! Albini (1976), and Andrews (2018, RMRS-GTR-371) so spread rates, reaction
//! intensities, wind factors `φ_w`, and slope factors `φ_s` match published
//! BehavePlus tables without unit-conversion coefficient drift.

use simbiguity_math::float::{clamp_f64, exp, powf, sqrt};

use crate::error::{check_finite, check_non_negative, WildfireError};
use crate::fuel_models::{
    FT_MIN_PER_M_S, INV_M_PER_INV_FT, KJ_KG_PER_BTU_LB, KJ_M2_PER_BTU_FT2, KJ_M3_PER_BTU_FT3,
    KW_M2_PER_BTU_FT2_MIN, M_PER_FT, M_S_PER_FT_MIN,
};
use crate::rothermel_weights::{
    build_fuel_classes, category_heat_sink, live_extinction_moisture, moisture_damping,
    weight_category, PARTICLE_DENSITY_LB_FT3,
};

pub use crate::fuel_models::{
    FuelModel, FuelMoisture, ANDERSON_13, NON_BURNABLE_FUEL, SCOTT_BURGAN_40,
};

/// Standard silica-free effective mineral content `S_e = 0.010`.
const EFFECTIVE_MINERAL_CONTENT: f64 = 0.010;

/// Complete Rothermel (1972) surface fire behavior output in SI units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpreadResult {
    /// No-wind, no-slope base spread rate `R_0` (m/s).
    pub base_spread_rate_m_s: f64,
    /// Head (maximum) rate of spread `R = R_0 * (1 + φ_w + φ_s)` (m/s).
    pub spread_rate_m_s: f64,
    /// Dimensionless wind factor `φ_w`.
    pub wind_factor: f64,
    /// Dimensionless slope factor `φ_s`.
    pub slope_factor: f64,
    /// Reaction intensity `I_R` (kW/m²).
    pub reaction_intensity_kw_m2: f64,
    /// Propagating flux ratio `ξ` (dimensionless).
    pub propagating_flux_ratio: f64,
    /// Heat sink `ρ_b · ε · Q_ig` (kJ/m³).
    pub heat_sink_kj_m3: f64,
    /// Flame residence time `t_r = 384 / σ̃` (s).
    pub residence_time_s: f64,
    /// Heat per unit area `H_A = I_R · t_r` (kJ/m²).
    pub heat_per_unit_area_kj_m2: f64,
    /// Effective midflame wind speed equivalent to the combined wind+slope factor (m/s).
    pub effective_wind_m_s: f64,
    /// Characteristic surface-area-to-volume ratio `σ̃` (m⁻¹).
    pub characteristic_sav_inv_m: f64,
    /// Packing ratio `β = ρ_b / ρ_p`.
    pub packing_ratio: f64,
    /// Optimum packing ratio `β_op`.
    pub optimum_packing_ratio: f64,
}

impl SpreadResult {
    /// Zeroed spread result for non-burnable or extinguished fuel.
    pub const ZERO: Self = Self {
        base_spread_rate_m_s: 0.0,
        spread_rate_m_s: 0.0,
        wind_factor: 0.0,
        slope_factor: 0.0,
        reaction_intensity_kw_m2: 0.0,
        propagating_flux_ratio: 0.0,
        heat_sink_kj_m3: 0.0,
        residence_time_s: 0.0,
        heat_per_unit_area_kj_m2: 0.0,
        effective_wind_m_s: 0.0,
        characteristic_sav_inv_m: 0.0,
        packing_ratio: 0.0,
        optimum_packing_ratio: 0.0,
    };
}

/// Precomputed Rothermel base quantities for a fuel bed and moisture state,
/// independent of wind and slope so directional vector evaluations are fast.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RothermelBase {
    pub r0_ft_min: f64,
    pub ir_btu_ft2_min: f64,
    pub xi: f64,
    pub heat_sink_btu_ft3: f64,
    pub residence_time_min: f64,
    pub char_sav_inv_ft: f64,
    pub beta: f64,
    pub beta_op: f64,
    pub wind_c: f64,
    pub wind_b: f64,
    pub beta_ratio_neg_e: f64,
    pub slope_coeff: f64,
}

impl RothermelBase {
    pub(crate) fn evaluate(fuel: &FuelModel, moisture: FuelMoisture) -> Self {
        if !fuel.is_burnable() {
            return Self::ZERO;
        }
        let depth_ft = fuel.depth_m / M_PER_FT;
        let heat_btu_lb = fuel.heat_content_kj_kg / KJ_KG_PER_BTU_LB;
        let (dead_classes, live_classes) = build_fuel_classes(fuel, moisture);
        let dead = weight_category(&dead_classes);
        let live = weight_category(&live_classes);

        let sum_a_total = dead.sum_a + live.sum_a;
        let total_load = dead.total_load + live.total_load;
        if sum_a_total <= 0.0 || total_load <= 0.0 || depth_ft <= 0.0 {
            return Self::ZERO;
        }

        let f_dead_cat = dead.sum_a / sum_a_total;
        let f_live_cat = live.sum_a / sum_a_total;
        let char_sav = f_dead_cat * dead.sav + f_live_cat * live.sav;
        if char_sav <= 0.0 {
            return Self::ZERO;
        }

        let rho_b = total_load / depth_ft;
        let beta = rho_b / PARTICLE_DENSITY_LB_FT3;
        let beta_op = 3.348 * powf(char_sav, -0.8189);
        let beta_ratio = beta / beta_op;

        let mx_dead = fuel.moisture_of_extinction;
        let mx_live = live_extinction_moisture(&dead_classes, &live_classes, mx_dead);
        let eta_m_dead = moisture_damping(dead.moisture, mx_dead);
        let eta_m_live = if live.sum_a > 0.0 && eta_m_dead > 0.0 {
            moisture_damping(live.moisture, mx_live)
        } else {
            0.0
        };
        let eta_s = clamp_f64(0.174 * powf(EFFECTIVE_MINERAL_CONTENT, -0.19), 0.0, 1.0);

        let sav_15 = char_sav * sqrt(char_sav);
        let gamma_max = sav_15 / (495.0 + 0.0594 * sav_15);
        let a_exp = 133.0 * powf(char_sav, -0.7913);
        let gamma = gamma_max * powf(beta_ratio, a_exp) * exp(a_exp * (1.0 - beta_ratio));

        let ir = gamma
            * (dead.net_load * heat_btu_lb * eta_m_dead * eta_s
                + live.net_load * heat_btu_lb * eta_m_live * eta_s);
        if ir <= 0.0 {
            return Self::ZERO;
        }

        let xi = exp((0.792 + 0.681 * sqrt(char_sav)) * (beta + 0.1)) / (192.0 + 0.2595 * char_sav);
        let dead_sink = category_heat_sink(&dead_classes, &dead.f);
        let live_sink = category_heat_sink(&live_classes, &live.f);
        let heat_sink = rho_b * (f_dead_cat * dead_sink + f_live_cat * live_sink);
        if heat_sink <= 0.0 {
            return Self::ZERO;
        }

        let wind_c = 7.47 * exp(-0.133 * powf(char_sav, 0.55));
        let wind_b = 0.02526 * powf(char_sav, 0.54);
        let wind_e = 0.715 * exp(-3.59e-4 * char_sav);

        Self {
            r0_ft_min: (ir * xi) / heat_sink,
            ir_btu_ft2_min: ir,
            xi,
            heat_sink_btu_ft3: heat_sink,
            residence_time_min: 384.0 / char_sav,
            char_sav_inv_ft: char_sav,
            beta,
            beta_op,
            wind_c,
            wind_b,
            beta_ratio_neg_e: powf(beta_ratio, -wind_e),
            slope_coeff: 5.275 * powf(beta, -0.3),
        }
    }

    pub(crate) const ZERO: Self = Self {
        r0_ft_min: 0.0,
        ir_btu_ft2_min: 0.0,
        xi: 0.0,
        heat_sink_btu_ft3: 0.0,
        residence_time_min: 0.0,
        char_sav_inv_ft: 0.0,
        beta: 0.0,
        beta_op: 0.0,
        wind_c: 0.0,
        wind_b: 0.0,
        beta_ratio_neg_e: 0.0,
        slope_coeff: 0.0,
    };

    /// Dimensionless Rothermel wind factor `φ_w` at midflame wind `wind_m_s` (m/s).
    #[inline]
    pub(crate) fn wind_factor(&self, wind_m_s: f64) -> f64 {
        if self.r0_ft_min <= 0.0 || wind_m_s <= 0.0 {
            return 0.0;
        }
        let u_ft_min = (wind_m_s * FT_MIN_PER_M_S).min(0.9 * self.ir_btu_ft2_min);
        self.wind_c * powf(u_ft_min, self.wind_b) * self.beta_ratio_neg_e
    }

    /// Dimensionless Rothermel slope factor `φ_s` for slope tangent `tan_slope = |∇h|`.
    #[inline]
    pub(crate) fn slope_factor(&self, tan_slope: f64) -> f64 {
        if self.r0_ft_min <= 0.0 || tan_slope <= 0.0 {
            return 0.0;
        }
        self.slope_coeff * tan_slope * tan_slope
    }

    /// Inverts `φ_ws = C * U_eff^B * (β/β_op)^(-E)` to obtain the effective
    /// midflame wind speed (m/s) used by Anderson's (1983) ellipse shape model.
    #[inline]
    pub(crate) fn effective_wind_m_s(&self, phi_combined: f64) -> f64 {
        if phi_combined <= 0.0 || self.wind_c <= 0.0 || self.wind_b <= 0.0 {
            return 0.0;
        }
        let denom = self.wind_c * self.beta_ratio_neg_e;
        if denom <= 0.0 {
            return 0.0;
        }
        let u_ft_min = powf(phi_combined / denom, 1.0 / self.wind_b);
        let u_capped = u_ft_min.min(0.9 * self.ir_btu_ft2_min);
        u_capped * M_S_PER_FT_MIN
    }

    /// Converts combined wind + slope factors into a full SI [`SpreadResult`].
    #[inline]
    pub(crate) fn to_spread_result(
        self,
        phi_w: f64,
        phi_s: f64,
        phi_combined: f64,
    ) -> SpreadResult {
        if self.r0_ft_min <= 0.0 {
            return SpreadResult::ZERO;
        }
        let max_u_ft_min = 0.9 * self.ir_btu_ft2_min;
        let max_phi = self.wind_c * powf(max_u_ft_min, self.wind_b) * self.beta_ratio_neg_e;
        let phi_eff = phi_combined.min(max_phi);

        let r0_m_s = self.r0_ft_min * M_S_PER_FT_MIN;
        let r_head_m_s = r0_m_s * (1.0 + phi_eff);
        let ir_kw_m2 = self.ir_btu_ft2_min * KW_M2_PER_BTU_FT2_MIN;
        let residence_s = self.residence_time_min * 60.0;
        let ha_kj_m2 = self.ir_btu_ft2_min * self.residence_time_min * KJ_M2_PER_BTU_FT2;

        SpreadResult {
            base_spread_rate_m_s: r0_m_s,
            spread_rate_m_s: r_head_m_s,
            wind_factor: phi_w,
            slope_factor: phi_s,
            reaction_intensity_kw_m2: ir_kw_m2,
            propagating_flux_ratio: self.xi,
            heat_sink_kj_m3: self.heat_sink_btu_ft3 * KJ_M3_PER_BTU_FT3,
            residence_time_s: residence_s,
            heat_per_unit_area_kj_m2: ha_kj_m2,
            effective_wind_m_s: self.effective_wind_m_s(phi_eff),
            characteristic_sav_inv_m: self.char_sav_inv_ft * INV_M_PER_INV_FT,
            packing_ratio: self.beta,
            optimum_packing_ratio: self.beta_op,
        }
    }
}

fn validate_moisture(moisture: FuelMoisture) -> Result<(), WildfireError> {
    check_non_negative("dead_1h", moisture.dead_1h)?;
    check_non_negative("dead_10h", moisture.dead_10h)?;
    check_non_negative("dead_100h", moisture.dead_100h)?;
    check_non_negative("live_herb", moisture.live_herb)?;
    check_non_negative("live_woody", moisture.live_woody)
}

/// Evaluates Rothermel's (1972) surface fire spread equation for aligned
/// midflame wind `midflame_wind_m_s` (m/s) and upslope gradient `slope_tan`
/// (`tan(slope_angle) = rise / run >= 0`).
pub fn spread_rate(
    fuel: &FuelModel,
    moisture: FuelMoisture,
    midflame_wind_m_s: f64,
    slope_tan: f64,
) -> Result<SpreadResult, WildfireError> {
    validate_moisture(moisture)?;
    check_non_negative("midflame_wind_m_s", midflame_wind_m_s)?;
    check_non_negative("slope_tan", slope_tan)?;

    let base = RothermelBase::evaluate(fuel, moisture);
    if base.r0_ft_min <= 0.0 {
        return Ok(SpreadResult::ZERO);
    }
    let phi_w = base.wind_factor(midflame_wind_m_s);
    let phi_s = base.slope_factor(slope_tan);
    Ok(base.to_spread_result(phi_w, phi_s, phi_w + phi_s))
}

/// Evaluates Rothermel's (1972) surface spread with arbitrary 2D horizontal
/// midflame wind vector `(wind_x, wind_z)` (m/s, blowing **toward** `(wind_x, wind_z)`)
/// and terrain elevation gradient `(dh_dx, dh_dz)` (pointing uphill).
///
/// Returns `(result, head_dir_x, head_dir_z)` where `(head_dir_x, head_dir_z)` is
/// the unit vector of maximum spread (`(1.0, 0.0)` when both wind and slope are zero).
pub fn spread_rate_2d(
    fuel: &FuelModel,
    moisture: FuelMoisture,
    wind_x: f64,
    wind_z: f64,
    dh_dx: f64,
    dh_dz: f64,
) -> Result<(SpreadResult, f64, f64), WildfireError> {
    validate_moisture(moisture)?;
    check_finite("wind_x", wind_x)?;
    check_finite("wind_z", wind_z)?;
    check_finite("dh_dx", dh_dx)?;
    check_finite("dh_dz", dh_dz)?;

    let base = RothermelBase::evaluate(fuel, moisture);
    Ok(spread_2d_from_base(&base, wind_x, wind_z, dh_dx, dh_dz))
}

/// Fast unchecked 2D Rothermel evaluation from a precomputed [`RothermelBase`].
#[inline]
pub(crate) fn spread_2d_from_base(
    base: &RothermelBase,
    wind_x: f64,
    wind_z: f64,
    dh_dx: f64,
    dh_dz: f64,
) -> (SpreadResult, f64, f64) {
    if base.r0_ft_min <= 0.0 {
        return (SpreadResult::ZERO, 1.0, 0.0);
    }
    let wind_speed = sqrt(wind_x * wind_x + wind_z * wind_z);
    let slope_tan = sqrt(dh_dx * dh_dx + dh_dz * dh_dz);

    let phi_w = base.wind_factor(wind_speed);
    let phi_s = base.slope_factor(slope_tan);

    let mut vx = 0.0;
    let mut vz = 0.0;
    if wind_speed > 1e-12 {
        vx += phi_w * (wind_x / wind_speed);
        vz += phi_w * (wind_z / wind_speed);
    }
    if slope_tan > 1e-12 {
        vx += phi_s * (dh_dx / slope_tan);
        vz += phi_s * (dh_dz / slope_tan);
    }

    let phi_combined = sqrt(vx * vx + vz * vz);
    let (dir_x, dir_z) = if phi_combined > 1e-12 {
        (vx / phi_combined, vz / phi_combined)
    } else {
        (1.0, 0.0)
    };

    (
        base.to_spread_result(phi_w, phi_s, phi_combined),
        dir_x,
        dir_z,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies Rothermel's slope factor for Anderson FM1 (short grass) on a
    /// tan(theta) = 0.30 slope equals 3.70 ± 1% (5.275 * beta^-0.3 * tan^2(theta)).
    #[test]
    fn rothermel_slope_factor_fm1_tan_0_3() {
        let fm1 = &ANDERSON_13[0];
        let moisture = FuelMoisture::from_dead(0.06);
        let (spread, _dx, _dz) =
            spread_rate_2d(fm1, moisture, 0.0, 0.0, 0.30, 0.0).expect("valid FM1 spread");
        let expected = 3.70;
        let rel_err = (spread.slope_factor - expected).abs() / expected;
        assert!(
            rel_err <= 0.01,
            "FM1 slope factor at tan=0.30 expected {expected} ± 1%, got {:.4} (rel_err={:.4})",
            spread.slope_factor,
            rel_err
        );
        assert!(
            (spread.spread_rate_m_s / spread.base_spread_rate_m_s - (1.0 + spread.slope_factor))
                .abs()
                <= 1e-12
        );
    }
}
