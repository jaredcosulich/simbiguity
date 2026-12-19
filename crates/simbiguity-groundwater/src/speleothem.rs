//! Speleothem (stalactite and stalagmite) growth from cave drip water.
//!
//! Uses Dreybrodt's (1999) and Baker et al.'s (1998) thin-film precipitation
//! model: soil water equilibrated at $P_{\text{CO}_2, \text{soil}}$ enters a
//! cave chamber at lower $P_{\text{CO}_2, \text{cave}}$, degasses $\text{CO}_2$,
//! and deposits calcite at rate
//!
//! $$R = \alpha(T, \delta)\, (c - c_{\text{eq,cave}})\, \frac{M_{\text{CaCO}_3}}{\rho_{\text{calcite}}}$$
//!
//! Typical growth rates are $\approx 0.1\text{ mm/yr}$ (about 1 m per 10,000 yr).
//! When cave $P_{\text{CO}_2}$ equals or exceeds soil $P_{\text{CO}_2}$, drip
//! water is not supersaturated and deposition is identically zero.
//!
//! Each [`SpeleothemSite`] exposes its ceiling stalactite and floor stalagmite
//! as plain `[radius_m, y_m]` profile arrays that a bridge can pass straight
//! into `TriMesh::lathe`.

use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_math::float;

use crate::carbonate::calcite_solubility_open_system;
use crate::dissolution::{CALCITE_DENSITY_KG_M3, CALCITE_MOLAR_MASS_KG_MOL, SECONDS_PER_YEAR};
use crate::error::{check_finite, check_non_negative, check_positive, GroundwaterError};
use crate::speleothem_profile::{
    fill_stalactite_profile, fill_stalagmite_profile, PROFILE_CAPACITY,
};

/// Typical volume of one cave water drop ($0.1\text{ cm}^3 = 10^{-7}\text{ m}^3$).
pub const DEFAULT_DROP_VOLUME_M3: f64 = 1.0e-7;

/// Computes Dreybrodt (1999) / Baker et al. (1998) thin-film precipitation
/// kinetic constant $\alpha(T, \delta)$ (m/s) for temperature `temp_c` (°C)
/// and water film thickness `film_thickness_m` (m, typically $5\times 10^{-5}$
/// to $2\times 10^{-4}$ m).
///
/// Calibrated to Baker et al. (1998) Table 1 ($\alpha \approx 2\times 10^{-7}\text{ m/s}
/// = 2\times 10^{-5}\text{ cm/s}$ at $10^\circ\text{C}$ and $\delta = 0.01\text{ cm}$).
pub fn dreybrodt_alpha_m_s(temp_c: f64, film_thickness_m: f64) -> Result<f64, GroundwaterError> {
    check_finite("temp_c", temp_c)?;
    check_positive("film_thickness_m", film_thickness_m)?;
    // Baker et al. (1998) / Dreybrodt (1999): α increases roughly exponentially
    // with temperature (~6.5%/°C) and modestly with film thickness around 0.01 cm.
    let t_clamped = temp_c.clamp(0.0, 40.0);
    let temp_factor = float::exp(0.065 * (t_clamped - 10.0));
    let delta_cm = (film_thickness_m * 100.0).clamp(0.002, 0.05);
    let film_factor = float::powf(delta_cm / 0.01, 0.35);
    Ok(2.0e-7 * temp_factor * film_factor)
}

/// Calcite deposition velocity $R$ (m/s) from kinetic constant `alpha_m_s` (m/s)
/// and excess calcium concentration `excess_ca_mol_m3` ($c - c_{\text{eq,cave}}$,
/// in $\text{mol/m}^3 \equiv \text{mmol/L}$):
///
/// $$R = \alpha \, \max(c - c_{\text{eq,cave}}, 0) \, \frac{M_{\text{CaCO}_3}}{\rho_{\text{calcite}}}$$
#[inline]
pub fn deposition_rate_m_per_s(alpha_m_s: f64, excess_ca_mol_m3: f64) -> f64 {
    if !(alpha_m_s.is_finite() && excess_ca_mol_m3.is_finite())
        || alpha_m_s <= 0.0
        || excess_ca_mol_m3 <= 0.0
    {
        return 0.0;
    }
    alpha_m_s * excess_ca_mol_m3 * CALCITE_MOLAR_MASS_KG_MOL / CALCITE_DENSITY_KG_M3
}

/// Calcite deposition velocity $R$ (mm/yr) from `alpha_m_s` (m/s) and
/// `excess_ca_mol_m3` ($\text{mol/m}^3 \equiv \text{mmol/L}$).
#[inline]
pub fn deposition_rate_mm_per_yr(alpha_m_s: f64, excess_ca_mol_m3: f64) -> f64 {
    deposition_rate_m_per_s(alpha_m_s, excess_ca_mol_m3) * SECONDS_PER_YEAR * 1000.0
}

/// Configuration for one dripping [`SpeleothemSite`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeleothemConfig {
    /// Cave air & drip water temperature (°C).
    pub temp_c: f64,
    /// Soil $P_{\text{CO}_2}$ (atm) feeding the drip water.
    pub soil_pco2_atm: f64,
    /// Cave chamber air $P_{\text{CO}_2}$ (atm).
    pub cave_pco2_atm: f64,
    /// Time between consecutive drops $\tau_{\text{drip}}$ (s).
    pub drip_interval_s: f64,
    /// Water film thickness $\delta$ on the speleothem surface (m).
    pub film_thickness_m: f64,
    /// Drop volume $V_{\text{drop}}$ ($\text{m}^3$).
    pub drop_volume_m3: f64,
    /// Chamber ceiling-to-floor clearance height (m) so columns merge realistically.
    pub chamber_height_m: f64,
    /// Initial soda-straw tip radius (m).
    pub straw_radius_m: f64,
}

impl Default for SpeleothemConfig {
    fn default() -> Self {
        Self {
            temp_c: 10.0,
            soil_pco2_atm: 0.02,
            cave_pco2_atm: 0.0005,
            drip_interval_s: 30.0,
            film_thickness_m: 1.0e-4,
            drop_volume_m3: DEFAULT_DROP_VOLUME_M3,
            chamber_height_m: 4.0,
            straw_radius_m: 0.005,
        }
    }
}

/// Snapshot of a [`SpeleothemSite`] for deterministic save/restore.
#[derive(Debug, Clone, PartialEq)]
pub struct SpeleothemSnapshot {
    config: SpeleothemConfig,
    elapsed_years: f64,
    stalactite_length_m: f64,
    stalactite_base_radius_m: f64,
    stalagmite_height_m: f64,
    stalagmite_radius_m: f64,
    stalactite_radii: Vec<[f64; 2]>,
    stalagmite_radii: Vec<[f64; 2]>,
    growth_rate_mm_yr: f64,
}

/// A paired ceiling stalactite and floor stalagmite growing beneath a cave drip.
#[derive(Debug, Clone, PartialEq)]
pub struct SpeleothemSite {
    config: SpeleothemConfig,
    elapsed_years: f64,
    stalactite_length_m: f64,
    stalactite_base_radius_m: f64,
    stalagmite_height_m: f64,
    stalagmite_radius_m: f64,
    /// `[radius_m, distance_from_ceiling_m]` profile samples for the stalactite.
    stalactite_radii: Vec<[f64; 2]>,
    /// `[radius_m, height_above_floor_m]` profile samples for the stalagmite.
    stalagmite_radii: Vec<[f64; 2]>,
    /// Current vertical stalagmite growth rate (mm/yr).
    growth_rate_mm_yr: f64,
}

impl SpeleothemSite {
    /// Creates a new dripping speleothem site at `t = 0`.
    pub fn new(config: SpeleothemConfig) -> Result<Self, GroundwaterError> {
        check_positive("soil_pco2_atm", config.soil_pco2_atm)?;
        check_positive("cave_pco2_atm", config.cave_pco2_atm)?;
        check_positive("drip_interval_s", config.drip_interval_s)?;
        check_positive("film_thickness_m", config.film_thickness_m)?;
        check_positive("drop_volume_m3", config.drop_volume_m3)?;
        check_positive("chamber_height_m", config.chamber_height_m)?;
        check_positive("straw_radius_m", config.straw_radius_m)?;
        let _ = dreybrodt_alpha_m_s(config.temp_c, config.film_thickness_m)?;

        let mut site = Self {
            config,
            elapsed_years: 0.0,
            stalactite_length_m: 0.0,
            stalactite_base_radius_m: config.straw_radius_m,
            stalagmite_height_m: 0.0,
            stalagmite_radius_m: 0.03,
            stalactite_radii: Vec::with_capacity(PROFILE_CAPACITY),
            stalagmite_radii: Vec::with_capacity(PROFILE_CAPACITY),
            growth_rate_mm_yr: 0.0,
        };
        site.recompute_growth_rate()?;
        site.rebuild_profiles();
        Ok(site)
    }

    /// Current configuration.
    pub fn config(&self) -> &SpeleothemConfig {
        &self.config
    }

    /// Total elapsed growth time (years).
    #[inline]
    pub fn elapsed_years(&self) -> f64 {
        self.elapsed_years
    }

    /// Current ceiling stalactite length (m).
    #[inline]
    pub fn stalactite_length_m(&self) -> f64 {
        self.stalactite_length_m
    }

    /// Current floor stalagmite height (m).
    #[inline]
    pub fn stalagmite_height_m(&self) -> f64 {
        self.stalagmite_height_m
    }

    /// Current equilibrium stalagmite radius (m).
    #[inline]
    pub fn stalagmite_radius_m(&self) -> f64 {
        self.stalagmite_radius_m
    }

    /// Current instantaneous stalagmite vertical growth rate (mm/yr).
    #[inline]
    pub fn growth_rate_mm_yr(&self) -> f64 {
        self.growth_rate_mm_yr
    }

    /// Updates soil and cave $P_{\text{CO}_2}$ (atm) — for example during a
    /// climate shift or cave ventilation change.
    pub fn set_pco2(
        &mut self,
        soil_pco2_atm: f64,
        cave_pco2_atm: f64,
    ) -> Result<(), GroundwaterError> {
        check_positive("soil_pco2_atm", soil_pco2_atm)?;
        check_positive("cave_pco2_atm", cave_pco2_atm)?;
        self.config.soil_pco2_atm = soil_pco2_atm;
        self.config.cave_pco2_atm = cave_pco2_atm;
        self.recompute_growth_rate()
    }

    /// Updates the drip interval $\tau_{\text{drip}}$ (s).
    pub fn set_drip_interval(&mut self, drip_interval_s: f64) -> Result<(), GroundwaterError> {
        check_positive("drip_interval_s", drip_interval_s)?;
        self.config.drip_interval_s = drip_interval_s;
        self.recompute_growth_rate()
    }

    /// Returns the `[radius_m, y_m]` lathe profile for the ceiling stalactite,
    /// ordered bottom-to-top (`y = -length` at the tip up to `y = 0` at the ceiling)
    /// ready for `TriMesh::lathe`.
    pub fn stalactite_profile(&self) -> &[[f64; 2]] {
        &self.stalactite_radii
    }

    /// Returns the `[radius_m, y_m]` lathe profile for the floor stalagmite,
    /// ordered bottom-to-top (`y = 0` at the floor up to `y = height` at the apex)
    /// ready for `TriMesh::lathe`.
    pub fn stalagmite_profile(&self) -> &[[f64; 2]] {
        &self.stalagmite_radii
    }

    /// Captures a deterministic snapshot of the speleothem site.
    pub fn snapshot(&self) -> SpeleothemSnapshot {
        SpeleothemSnapshot {
            config: self.config,
            elapsed_years: self.elapsed_years,
            stalactite_length_m: self.stalactite_length_m,
            stalactite_base_radius_m: self.stalactite_base_radius_m,
            stalagmite_height_m: self.stalagmite_height_m,
            stalagmite_radius_m: self.stalagmite_radius_m,
            stalactite_radii: self.stalactite_radii.clone(),
            stalagmite_radii: self.stalagmite_radii.clone(),
            growth_rate_mm_yr: self.growth_rate_mm_yr,
        }
    }

    /// Restores the speleothem site from a snapshot.
    pub fn restore(&mut self, snap: &SpeleothemSnapshot) {
        self.config = snap.config;
        self.elapsed_years = snap.elapsed_years;
        self.stalactite_length_m = snap.stalactite_length_m;
        self.stalactite_base_radius_m = snap.stalactite_base_radius_m;
        self.stalagmite_height_m = snap.stalagmite_height_m;
        self.stalagmite_radius_m = snap.stalagmite_radius_m;
        self.stalactite_radii.clone_from(&snap.stalactite_radii);
        self.stalagmite_radii.clone_from(&snap.stalagmite_radii);
        self.growth_rate_mm_yr = snap.growth_rate_mm_yr;
    }

    /// Advances speleothem precipitation by `years` simulated Julian years.
    pub fn step_years(&mut self, years: f64) -> Result<(), GroundwaterError> {
        check_non_negative("years", years)?;
        if years == 0.0 {
            return Ok(());
        }
        let (alpha, excess_ca) = self.alpha_and_excess_ca()?;
        if excess_ca <= 0.0 {
            self.growth_rate_mm_yr = 0.0;
            self.elapsed_years += years;
            return Ok(());
        }

        // Dreybrodt (1999) film depletion between consecutive drops:
        //   f_dep = 1 - exp(-α τ_drip / δ)
        // Fraction deposited on the ceiling before drop detaches increases with
        // slower drip intervals.
        let tau = self.config.drip_interval_s;
        let delta = self.config.film_thickness_m;
        let ceiling_frac =
            (0.18 + 0.32 * (1.0 - float::exp(-alpha * tau / (2.0 * delta)))).clamp(0.15, 0.55);
        let floor_excess = excess_ca * (1.0 - 0.35 * ceiling_frac);

        // Stalagmite vertical growth rate (m/s), including drip-interval mixing efficiency.
        let eff = (delta / (alpha * tau)) * (1.0 - float::exp(-alpha * tau / delta));
        let eff = eff.clamp(0.05, 1.0);
        let floor_rate_m_s = deposition_rate_m_per_s(alpha, floor_excess) * eff;
        let ceil_rate_m_s =
            deposition_rate_m_per_s(alpha, excess_ca) * (0.65 + 0.55 * ceiling_frac);

        self.growth_rate_mm_yr = floor_rate_m_s * SECONDS_PER_YEAR * 1000.0;

        let dt_s = years * SECONDS_PER_YEAR;
        let max_total = self.config.chamber_height_m;
        let dh_floor = floor_rate_m_s * dt_s;
        let dh_ceil = ceil_rate_m_s * dt_s;

        // Prevent overlap past chamber clearance (forming a column when they meet).
        let remaining_gap =
            (max_total - self.stalactite_length_m - self.stalagmite_height_m).max(0.0);
        let total_dh = dh_floor + dh_ceil;
        if total_dh > remaining_gap && total_dh > 0.0 {
            let scale = remaining_gap / total_dh;
            self.stalagmite_height_m += dh_floor * scale;
            self.stalactite_length_m += dh_ceil * scale;
        } else {
            self.stalagmite_height_m += dh_floor;
            self.stalactite_length_m += dh_ceil;
        }

        // Dreybrodt (1999) equilibrium stalagmite radius: r_eq = sqrt(V / (π τ α)).
        let r_eq = float::sqrt(self.config.drop_volume_m3 / (PI * tau * alpha)).clamp(0.025, 0.35);
        let relax = 1.0 - float::exp(-years / 1500.0);
        self.stalagmite_radius_m += (r_eq - self.stalagmite_radius_m) * relax;

        // Stalactite transitions from thin soda-straw into tapered icicle cone.
        let target_base_r = (self.config.straw_radius_m + 0.11 * self.stalactite_length_m)
            .clamp(self.config.straw_radius_m, 0.28);
        self.stalactite_base_radius_m = self.stalactite_base_radius_m.max(target_base_r);

        self.elapsed_years += years;
        self.rebuild_profiles();
        Ok(())
    }

    fn alpha_and_excess_ca(&self) -> Result<(f64, f64), GroundwaterError> {
        let alpha = dreybrodt_alpha_m_s(self.config.temp_c, self.config.film_thickness_m)?;
        // Exact zero when cave P_CO2 matches or exceeds soil P_CO2.
        if self.config.cave_pco2_atm >= self.config.soil_pco2_atm {
            return Ok((alpha, 0.0));
        }
        let soil =
            calcite_solubility_open_system(self.config.temp_c, self.config.soil_pco2_atm, true)?;
        let cave =
            calcite_solubility_open_system(self.config.temp_c, self.config.cave_pco2_atm, true)?;
        Ok((alpha, (soil.ca_mmol_l - cave.ca_mmol_l).max(0.0)))
    }

    fn recompute_growth_rate(&mut self) -> Result<(), GroundwaterError> {
        let (alpha, excess_ca) = self.alpha_and_excess_ca()?;
        if excess_ca <= 0.0 {
            self.growth_rate_mm_yr = 0.0;
            return Ok(());
        }
        let tau = self.config.drip_interval_s;
        let delta = self.config.film_thickness_m;
        let ceiling_frac =
            (0.18 + 0.32 * (1.0 - float::exp(-alpha * tau / (2.0 * delta)))).clamp(0.15, 0.55);
        let floor_excess = excess_ca * (1.0 - 0.35 * ceiling_frac);
        let eff =
            ((delta / (alpha * tau)) * (1.0 - float::exp(-alpha * tau / delta))).clamp(0.05, 1.0);
        self.growth_rate_mm_yr = deposition_rate_mm_per_yr(alpha, floor_excess) * eff;
        Ok(())
    }

    fn rebuild_profiles(&mut self) {
        fill_stalactite_profile(
            self.stalactite_length_m,
            self.config.straw_radius_m,
            self.stalactite_base_radius_m,
            &mut self.stalactite_radii,
        );
        fill_stalagmite_profile(
            self.stalagmite_height_m,
            self.stalagmite_radius_m,
            &mut self.stalagmite_radii,
        );
    }
}
