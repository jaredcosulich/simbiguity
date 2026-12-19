//! # simbiguity-ice
//!
//! Floating lake and sea ice covers: the `4 °C` freshwater density maximum and
//! autumn turnover, UNESCO EOS-80 seawater freezing and brine rejection,
//! Stefan/Anderson/Lebedev ice growth with snow insulation and snow-ice
//! flooding, Gold's safe-load rule, and 2D wind-driven pack ice with pressure
//! ridges and open leads.
//!
//! # Quickstart
//!
//! See `examples/ice_quickstart.rs` for a full stepped lake-column and sea-ice
//! example (`cargo run -p simbiguity-ice --example ice_quickstart`).
//!
//! ```
//! use simbiguity_ice::{
//!     fresh_water_density, freezing_point, gold_safe_load_kg, stefan_thickness_from_fdd,
//!     GOLD_RECOMMENDED_A,
//! };
//!
//! let h_100 = stefan_thickness_from_fdd(100.0);
//! assert!((h_100 - 0.3523).abs() < 1e-3);
//! assert!((freezing_point(35.0, 0.0) - (-1.9223)).abs() < 1e-3);
//! assert!((gold_safe_load_kg(0.20, 0.0, GOLD_RECOMMENDED_A) - 1400.0).abs() < 1e-6);
//! assert!(fresh_water_density(3.98) > fresh_water_density(0.0));
//! ```
//!
//! Every transcendental function uses `simbiguity_math::float`, so native and
//! WebAssembly builds agree bit-for-bit.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod brine;
pub mod column;
mod column_numerics;
mod column_state;
pub mod error;
pub mod growth;
pub mod pack;
mod pack_advect;
mod pack_forcing;
mod pack_ridge;
mod pack_state;
pub mod safety;
pub mod snow_load;
pub mod water;

pub use brine::{
    brine_volume_ppt, bulk_ice_salinity_psu, cox_weeks_segregation, is_brine_permeable,
    rejected_salt_g_m2, BRINE_PERMEABILITY_THRESHOLD_PPT,
};
pub use column::{
    ColumnConfig, ColumnForcing, ColumnInput, ColumnState, IceColumn, DEFAULT_SNOW_DENSITY,
};
pub use error::IceError;
pub use growth::{
    anderson_1961_thickness_cm, lebedev_thickness_cm, snow_equivalent_ice_m, stefan_thickness,
    stefan_thickness_from_fdd, DEFAULT_SNOW_CONDUCTIVITY, FRESH_WATER_DENSITY_REF,
    ICE_CONDUCTIVITY, ICE_DENSITY, LATENT_HEAT_FUSION, SEAWATER_DENSITY_REF, SECONDS_PER_DAY,
    SNOW_ICE_CONDUCTIVITY, SNOW_ICE_DENSITY, WATER_SPECIFIC_HEAT,
};
pub use pack::{
    free_drift_velocity, free_drift_wind_factor, IcePack, PackForcing, PackInput, PackParams,
    PackState, DEFAULT_AIR_DENSITY, DEFAULT_AIR_DRAG, DEFAULT_EKMAN_ANGLE_DEG,
    DEFAULT_RIDGE_FACTOR, DEFAULT_WATER_DRAG,
};
pub use safety::{
    effective_thickness_cm, gold_safe_load_kg, load_class_for_ice, required_thickness_cm,
    LoadClass, GOLD_FAILURE_A, GOLD_RECOMMENDED_A, SAFETY_DISCLAIMER, SNOW_ICE_EQUIVALENCE,
};
pub use snow_load::{flood_snow_to_snow_ice, freeboard_m, snow_flooding_threshold_m};
pub use water::{
    freezing_point, fresh_water_density, max_density_freezing_crossover_psu, seawater_density,
    temperature_of_max_density, FRESH_WATER_MAX_DENSITY_KG_M3, FRESH_WATER_MAX_DENSITY_TEMP_C,
};
