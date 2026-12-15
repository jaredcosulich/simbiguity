//! Configuration, forcing, input, and observable state types for [`crate::IceColumn`].

use alloc::vec::Vec;

use crate::brine::{brine_volume_ppt, is_brine_permeable};
use crate::error::{check_non_negative, check_positive, check_range, IceError};
use crate::growth::{
    snow_equivalent_ice_m, DEFAULT_SNOW_CONDUCTIVITY, ICE_CONDUCTIVITY, ICE_DENSITY,
    SNOW_ICE_DENSITY,
};
use crate::safety::{
    effective_thickness_cm, gold_safe_load_kg, load_class_for_ice, LoadClass, GOLD_RECOMMENDED_A,
};
use crate::snow_load::{freeboard_m, snow_flooding_threshold_m};
use crate::water::{freezing_point, seawater_density};

/// Default snow density when none is specified, kg/m³.
pub const DEFAULT_SNOW_DENSITY: f64 = 300.0;

/// Configuration used to build an [`crate::IceColumn`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColumnConfig {
    /// Total water column depth, metres (`> 0`).
    pub depth_m: f64,
    /// Number of vertical finite-volume water layers (`>= 2`).
    pub n_layers: usize,
    /// Uniform initial water temperature, °C.
    pub initial_temp_c: f64,
    /// Uniform initial water salinity, psu (`>= 0`).
    pub initial_salinity_psu: f64,
    /// Initial clear black-ice thickness, metres (`>= 0`).
    pub initial_black_ice_m: f64,
    /// Initial white snow-ice thickness, metres (`>= 0`).
    pub initial_snow_ice_m: f64,
    /// Initial dry snow depth resting on the ice, metres (`>= 0`).
    pub initial_snow_depth_m: f64,
    /// Snow density on the ice, kg/m³ (`> 0`).
    pub snow_density_kg_m3: f64,
    /// Snow thermal conductivity, W/(m·K) (`> 0`).
    pub snow_conductivity_w_m_k: f64,
    /// Open-water surface heat-transfer coefficient, W/(m²·K) (`> 0`).
    pub air_transfer_w_m2_k: f64,
    /// Deterministic RNG seed for small crack/nucleation perturbations.
    pub seed: u64,
}

impl ColumnConfig {
    pub(crate) fn validate(&self) -> Result<(), IceError> {
        check_positive(self.depth_m, "depth_m")?;
        if self.n_layers < 2 {
            return Err(IceError::InvalidLayers(self.n_layers));
        }
        check_range(self.initial_temp_c, -5.0, 40.0, "initial_temp_c")?;
        check_range(self.initial_salinity_psu, 0.0, 45.0, "initial_salinity_psu")?;
        check_non_negative(self.initial_black_ice_m, "initial_black_ice_m")?;
        check_non_negative(self.initial_snow_ice_m, "initial_snow_ice_m")?;
        check_non_negative(self.initial_snow_depth_m, "initial_snow_depth_m")?;
        check_positive(self.snow_density_kg_m3, "snow_density_kg_m3")?;
        check_positive(self.snow_conductivity_w_m_k, "snow_conductivity_w_m_k")?;
        check_positive(self.air_transfer_w_m2_k, "air_transfer_w_m2_k")?;
        Ok(())
    }
}

impl Default for ColumnConfig {
    fn default() -> Self {
        Self {
            depth_m: 12.0,
            n_layers: 24,
            initial_temp_c: 8.0,
            initial_salinity_psu: 0.0,
            initial_black_ice_m: 0.0,
            initial_snow_ice_m: 0.0,
            initial_snow_depth_m: 0.0,
            snow_density_kg_m3: DEFAULT_SNOW_DENSITY,
            snow_conductivity_w_m_k: DEFAULT_SNOW_CONDUCTIVITY,
            air_transfer_w_m2_k: 22.0,
            seed: 1,
        }
    }
}

/// Atmospheric and snow forcing applied to [`crate::IceColumn`] on each step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColumnForcing {
    /// Air temperature above the ice/water surface, °C.
    pub air_temp_c: f64,
    /// Near-surface wind speed, m/s (`>= 0`).
    pub wind_speed_m_s: f64,
    /// Snowfall accumulation rate on top of existing ice, m/day (`>= 0`).
    pub snowfall_m_per_day: f64,
    /// Snow density for newly accumulated snow, kg/m³ (`> 0`).
    pub snow_density_kg_m3: f64,
    /// Thermal conductivity of the snowpack, W/(m·K) (`> 0`).
    pub snow_conductivity_w_m_k: f64,
}

impl Default for ColumnForcing {
    fn default() -> Self {
        Self {
            air_temp_c: -10.0,
            wind_speed_m_s: 3.0,
            snowfall_m_per_day: 0.0,
            snow_density_kg_m3: DEFAULT_SNOW_DENSITY,
            snow_conductivity_w_m_k: DEFAULT_SNOW_CONDUCTIVITY,
        }
    }
}

/// Input events accepted by [`crate::IceColumn`] via [`simbiguity_core::Simulation::apply`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ColumnInput {
    /// Replaces the active atmospheric and snow forcing.
    Forcing(ColumnForcing),
    /// Sets the dry snow depth on top of the ice directly (metres, `>= 0`).
    SetSnowDepth(f64),
    /// Sets the snow density (kg/m³) and thermal conductivity (W/(m·K)).
    SetSnowProperties {
        /// Snow density, kg/m³.
        density_kg_m3: f64,
        /// Snow thermal conductivity, W/(m·K).
        conductivity_w_m_k: f64,
    },
    /// Sets the clear black-ice thickness directly (metres, `>= 0`), e.g. for
    /// interactive load-safety exploration.
    SetBlackIceThickness(f64),
}

/// Observable state of [`crate::IceColumn`], exposed by [`simbiguity_core::Simulation::state`].
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnState {
    /// Elapsed simulated time, seconds.
    pub elapsed_s: f64,
    /// Total column depth, metres.
    pub depth_m: f64,
    /// Thickness of each finite-volume water layer, metres.
    pub dz_m: f64,
    /// Layer temperatures from surface (`[0]`) to bed (`[n - 1]`), °C.
    pub temp_c: Vec<f64>,
    /// Layer salinities from surface (`[0]`) to bed (`[n - 1]`), psu.
    pub salinity_psu: Vec<f64>,
    /// Clear congelation (black) ice thickness, metres.
    pub black_ice_m: f64,
    /// Flooded white snow-ice thickness, metres.
    pub snow_ice_m: f64,
    /// Dry snow depth resting on top of the ice, metres.
    pub snow_depth_m: f64,
    /// Current snow density, kg/m³.
    pub snow_density_kg_m3: f64,
    /// Current snow thermal conductivity, W/(m·K).
    pub snow_conductivity_w_m_k: f64,
    /// Bulk salinity of the sea-ice cover, psu (`0` for freshwater ice).
    pub ice_salinity_psu: f64,
    /// Estimated temperature at the upper ice surface, °C.
    pub ice_surface_temp_c: f64,
    /// Cumulative freezing degree-days (`°C·days`) since simulation start.
    pub freezing_degree_days: f64,
    /// Cumulative salt rejected from freezing ice into the water column, g/m².
    pub brine_rejected_g_m2: f64,
    /// Whether the most recent step experienced snow-load flooding.
    pub flooded: bool,
    /// Number of convective-adjustment overturn events since creation.
    pub turnover_events: u64,
}

impl ColumnState {
    /// Total ice thickness (`black_ice_m + snow_ice_m`), metres.
    #[inline]
    pub fn total_ice_m(&self) -> f64 {
        self.black_ice_m + self.snow_ice_m
    }

    /// Freezing point of the top water layer at surface pressure, °C.
    #[inline]
    pub fn surface_freezing_point_c(&self) -> f64 {
        let s = self.salinity_psu.first().copied().unwrap_or(0.0);
        freezing_point(s, 0.0)
    }

    /// Density of layer `i`, kg/m³.
    #[inline]
    pub fn layer_density(&self, i: usize) -> f64 {
        let t = self.temp_c.get(i).copied().unwrap_or(0.0);
        let s = self.salinity_psu.get(i).copied().unwrap_or(0.0);
        seawater_density(t, s)
    }

    /// Water temperature immediately under the ice (or at the free surface), °C.
    #[inline]
    pub fn surface_water_temp_c(&self) -> f64 {
        self.temp_c.first().copied().unwrap_or(0.0)
    }

    /// Water temperature at the lake or ocean bed, °C.
    #[inline]
    pub fn bed_temp_c(&self) -> f64 {
        self.temp_c.last().copied().unwrap_or(0.0)
    }

    /// Temperature spread `max(T) − min(T)` across the water column, °C.
    pub fn temp_spread_c(&self) -> f64 {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for &t in &self.temp_c {
            if t < lo {
                lo = t;
            }
            if t > hi {
                hi = t;
            }
        }
        if lo <= hi {
            hi - lo
        } else {
            0.0
        }
    }

    /// Ice-equivalent insulating thickness of the current snow cover, metres.
    #[inline]
    pub fn snow_equivalent_ice_m(&self) -> f64 {
        snow_equivalent_ice_m(
            self.snow_depth_m,
            self.snow_conductivity_w_m_k,
            ICE_CONDUCTIVITY,
        )
    }

    /// Mean density of the layered black-ice + snow-ice cover, kg/m³.
    pub(crate) fn mean_ice_density(&self) -> f64 {
        let h_tot = self.total_ice_m();
        if h_tot > 1e-9 {
            (self.black_ice_m * ICE_DENSITY + self.snow_ice_m * SNOW_ICE_DENSITY) / h_tot
        } else {
            ICE_DENSITY
        }
    }

    /// Current ice-surface freeboard above waterline, metres.
    pub fn freeboard_m(&self) -> f64 {
        freeboard_m(
            self.total_ice_m(),
            self.snow_depth_m,
            self.layer_density(0),
            self.mean_ice_density(),
            self.snow_density_kg_m3,
        )
    }

    /// Snow depth (metres) that would sink the current ice cover to the waterline.
    pub fn flooding_threshold_m(&self) -> f64 {
        snow_flooding_threshold_m(
            self.total_ice_m(),
            self.layer_density(0),
            self.mean_ice_density(),
            self.snow_density_kg_m3,
        )
    }

    /// Brine-volume fraction (`‰`) at the mid-ice temperature.
    pub fn brine_volume_ppt(&self) -> f64 {
        if self.total_ice_m() <= 0.0 || self.ice_salinity_psu <= 0.0 {
            return 0.0;
        }
        let tf = self.surface_freezing_point_c();
        let t_mid = 0.5 * (self.ice_surface_temp_c.min(tf) + tf);
        brine_volume_ppt(self.ice_salinity_psu, t_mid)
    }

    /// Whether the sea ice currently exceeds Golden's 5% (`50 ‰`) brine
    /// permeability threshold.
    #[inline]
    pub fn is_brine_permeable(&self) -> bool {
        is_brine_permeable(self.brine_volume_ppt())
    }

    /// Effective bearing thickness (`cm`), counting white snow-ice at 50%.
    #[inline]
    pub fn effective_bearing_cm(&self) -> f64 {
        effective_thickness_cm(self.black_ice_m, self.snow_ice_m)
    }

    /// Conservative Gold (1971) allowable load (`A = 3.5 kg/cm²`), kg.
    #[inline]
    pub fn safe_load_kg(&self) -> f64 {
        gold_safe_load_kg(self.black_ice_m, self.snow_ice_m, GOLD_RECOMMENDED_A)
    }

    /// Highest conservative [`LoadClass`] supported by the current ice cover.
    #[inline]
    pub fn load_class(&self) -> LoadClass {
        load_class_for_ice(self.black_ice_m, self.snow_ice_m)
    }
}
