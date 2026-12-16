//! # simbiguity-snow
//!
//! Snowfall accumulation, snowpack densification, energy-balance snowmelt,
//! clear-night hoarfrost, and Stefan's law lake/pond ice growth.
//!
//! # Quickstart
//!
//! See `examples/snow_quickstart.rs` for the full stepped `SnowCover`
//! Stefan's-law lake ice example
//! (`cargo run -p simbiguity-snow --example snow_quickstart`).
//!
//! ```
//! use simbiguity_snow::{
//!     stefan_thickness, DEFAULT_ICE_CONDUCTIVITY, DEFAULT_ICE_DENSITY,
//!     LATENT_HEAT_FUSION_J_PER_KG,
//! };
//!
//! let h_cm = stefan_thickness(
//!     10.0,
//!     86_400.0,
//!     DEFAULT_ICE_CONDUCTIVITY,
//!     DEFAULT_ICE_DENSITY,
//!     LATENT_HEAT_FUSION_J_PER_KG,
//! ) * 100.0;
//! assert!((h_cm - 11.141).abs() < 0.01);
//! ```
//!
//! ## Physical models
//!
//! - **Accumulation & shedding** ([`accumulate`]): each surface element
//!   receives snowfall in proportion to its upward exposure `max(0, n · up)`
//!   and sky visibility (`0..=1`) when air temperature is below `+1 °C`, sheds
//!   snow on slopes steeper than `50°`, leaves vertical walls bare, and
//!   redistributes dry snow from windward to leeward slopes while conserving
//!   snow water equivalent (SWE).
//! - **Snowpack density & compaction** ([`pack`]): fresh snow density follows
//!   Hedstrom & Pomeroy (1998), and compaction over time follows Anderson
//!   (1976) while strictly conserving SWE (`depth × density`).
//! - **Melting by surface energy balance** ([`melt`]): absorbed shortwave
//!   `(1 − α) · S` (with albedo decaying from `0.85` fresh to `0.50` old),
//!   longwave and sensible heat warm the pack to `0 °C` and melt solid snow at
//!   `L_f = 334 kJ/kg`.
//! - **Pond & lake ice** ([`ice`]): grows by Stefan's law
//!   `h = √(2 · k_ice · ΔT · t / (ρ_ice · L_f))` with Ashton (1986) snow
//!   insulation and thaws in reverse above `0 °C`.
//! - **Snow crystals** ([`crystal`]): hexagonal crystal growth by temperature
//!   and humidity via Reiter's (2005) fast cellular automaton and the
//!   Gravner–Griffeath (2009) diffusion-limited model, with bit-exact 60°
//!   symmetry and Nakaya–Libbrecht morphology mapping.
//!
//! Every function uses only the deterministic IEEE-754 float math in
//! `simbiguity-math`, so native and WASM builds agree bit-for-bit.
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

pub mod accumulate;
pub mod crystal;
mod element;
pub mod error;
pub mod ice;
pub mod melt;
pub mod pack;

pub use accumulate::{
    is_snow_temperature, slope_retention, upward_exposure, CRITICAL_SLOPE_COS,
    CRITICAL_SLOPE_DEGREES, DRIFT_THRESHOLD_M_S, RAIN_SNOW_THRESHOLD_C,
};
pub use crystal::{
    axial_to_xy, nakaya_conditions, xy_to_axial, Crystal, CrystalHabit, CrystalInput, CrystalModel,
    CrystalState, GravnerGriffeathParams, NakayaConditions, DEFAULT_CRYSTAL_RADIUS,
    DEFAULT_STEP_DT_S, MAX_CRYSTAL_RADIUS, MIN_CRYSTAL_RADIUS,
};
pub use element::{SnowElement, WeatherInputs};
pub use error::SnowError;
pub use ice::{
    stefan_thickness, Ice, DEFAULT_ICE_CONDUCTIVITY, DEFAULT_ICE_DENSITY,
    DEFAULT_SNOW_INSULATION_CONDUCTIVITY,
};
pub use melt::{
    apply_energy_balance, melt_energy_joules, surface_energy_flux, EnergyFlux,
    ICE_SPECIFIC_HEAT_J_PER_KG_K, LATENT_HEAT_FUSION_J_PER_KG, SNOW_EMISSIVITY, STEFAN_BOLTZMANN,
};
pub use pack::{
    compact_snow, fresh_snow_density, snow_albedo, snow_conductivity, swe_mm, FRESH_SNOW_ALBEDO,
    MAX_COMPACTED_DENSITY, MIN_SNOW_DENSITY, OLD_SNOW_ALBEDO, WATER_DENSITY,
};

use alloc::vec::Vec;

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_geometry::TriMesh;
use simbiguity_math::float::sqrt;
use simbiguity_math::Vec3;

use crate::accumulate::{accumulate_element, redistribute_wind_drift};
use crate::error::check_range;

/// Inputs accepted by [`SnowCover`] through the [`Simulation`] trait.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SnowInput {
    /// Updates the weather and solar forcing applied on subsequent `step` calls.
    Weather(WeatherInputs),
    /// Clears all snow and pond ice back to bare winter ground.
    Reset,
}

/// Read-only summary state exposed by [`Simulation::state`].
#[derive(Debug, Clone, PartialEq)]
pub struct SnowState {
    /// Elapsed simulation time, seconds.
    pub elapsed_s: f64,
    /// Per-element snowpack state.
    pub elements: Vec<SnowElement>,
    /// Pond / lake ice state.
    pub ice: Ice,
    /// Cumulative meltwater runoff across all elements, kg/m² (area-averaged).
    pub cumulative_runoff_mm: f64,
    /// Cumulative rainfall (liquid precipitation above +1 °C), mm.
    pub cumulative_rain_mm: f64,
    /// Cumulative snow shed from steep slopes, kg/m² (area-averaged).
    pub cumulative_shed_mm: f64,
}

/// Coverage map of snowpack elements coupled with a pond [`Ice`] slab.
///
/// Implements [`Simulation`] and [`Snapshot`] for lockstep composition with
/// `simbiguity-weather`, `simbiguity-sky`, and `simbiguity-thermal`.
#[derive(Debug, Clone, PartialEq)]
pub struct SnowCover {
    state: SnowState,
    weather: WeatherInputs,
    /// Optional element index whose snow depth insulates [`SnowState::ice`].
    pond_element: Option<usize>,
}

impl SnowCover {
    /// Builds a snow coverage map over `elements`.
    pub fn new(elements: Vec<SnowElement>) -> Result<Self, SnowError> {
        if elements.is_empty() {
            return Err(SnowError::EmptyElements);
        }
        Ok(Self {
            state: SnowState {
                elapsed_s: 0.0,
                elements,
                ice: Ice::new(),
                cumulative_runoff_mm: 0.0,
                cumulative_rain_mm: 0.0,
                cumulative_shed_mm: 0.0,
            },
            weather: WeatherInputs::default(),
            pond_element: None,
        })
    }

    /// Builds a snow coverage map with one [`SnowElement`] per triangle of
    /// `mesh`, deriving each element's face normal and area from its vertices.
    pub fn from_trimesh(mesh: &TriMesh, default_sky_visibility: f64) -> Result<Self, SnowError> {
        let sky = check_range(default_sky_visibility, 0.0, 1.0, "default_sky_visibility")?;
        if mesh.validate().is_err() || mesh.triangle_count() == 0 {
            return Err(SnowError::InvalidMesh);
        }
        let mut elements = Vec::with_capacity(mesh.triangle_count());
        for i in 0..mesh.triangle_count() {
            let [a, b, c] = mesh.triangle(i);
            let ab = b - a;
            let ac = c - a;
            let cross = ab.cross(ac);
            let twice_area = sqrt(cross.x * cross.x + cross.y * cross.y + cross.z * cross.z);
            let (normal, area) = if twice_area > 1e-12 {
                (
                    Vec3::new(
                        cross.x / twice_area,
                        cross.y / twice_area,
                        cross.z / twice_area,
                    ),
                    0.5 * twice_area,
                )
            } else {
                (Vec3::new(0.0, 1.0, 0.0), 1e-6)
            };
            let mut elem = SnowElement::new(normal, sky)?;
            elem.area_m2 = area;
            if let Some(mat_id) = mesh.material_of(i) {
                if let Ok(mat) = simbiguity_materials::find(mat_id) {
                    if let Some(look) = mat.look {
                        let [r, g, b] = look.albedo.value;
                        elem.substrate_albedo =
                            (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.02, 0.95);
                    }
                }
            }
            elements.push(elem);
        }
        Self::new(elements)
    }

    /// Links `element_index` as the snow surface resting on top of the pond
    /// ice, so its snow depth and thermal conductivity insulate [`Self::ice`].
    pub fn with_pond_element(mut self, element_index: usize) -> Result<Self, SnowError> {
        if element_index >= self.state.elements.len() {
            return Err(SnowError::IndexOutOfBounds(element_index));
        }
        self.pond_element = Some(element_index);
        Ok(self)
    }

    /// Replaces the pond [`Ice`] configuration.
    pub fn with_ice(mut self, ice: Ice) -> Self {
        self.state.ice = ice;
        self
    }

    /// Read-only access to all surface elements.
    #[inline]
    pub fn elements(&self) -> &[SnowElement] {
        &self.state.elements
    }

    /// Mutable access to all surface elements.
    #[inline]
    pub fn elements_mut(&mut self) -> &mut [SnowElement] {
        &mut self.state.elements
    }

    /// Read-only access to the pond ice state.
    #[inline]
    pub fn ice(&self) -> &Ice {
        &self.state.ice
    }

    /// Mutable access to the pond ice state.
    #[inline]
    pub fn ice_mut(&mut self) -> &mut Ice {
        &mut self.state.ice
    }

    /// Current weather inputs used by [`Simulation::step`].
    #[inline]
    pub fn weather(&self) -> WeatherInputs {
        self.weather
    }

    /// Total snow water equivalent across all elements weighted by area, kg.
    pub fn total_swe_kg(&self) -> f64 {
        self.state
            .elements
            .iter()
            .map(|e| e.swe_kg_m2() * e.area_m2)
            .sum()
    }

    /// Per-element visual snow coverage mask (`0..=1`), ready to upload to
    /// `pbr.frag` via the bridge.
    pub fn coverage_mask(&self) -> Vec<f32> {
        self.state
            .elements
            .iter()
            .map(|e| e.coverage() as f32)
            .collect()
    }

    /// Advances snowfall accumulation, wind drift, compaction, energy-balance
    /// melt, and pond ice growth by `dt_s` seconds under `weather_inputs`.
    pub fn step_with_weather(&mut self, dt_s: f64, weather_inputs: WeatherInputs) {
        self.weather = weather_inputs;
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return;
        }
        self.state.elapsed_s += dt_s;

        let total_area: f64 = self
            .state
            .elements
            .iter()
            .map(|e| e.area_m2)
            .sum::<f64>()
            .max(1e-12);

        let mut step_shed = 0.0;
        let mut step_rain = 0.0;
        let mut step_runoff = 0.0;

        // 1. Accumulation, steep-slope shedding, and clear-night frost.
        for elem in &mut self.state.elements {
            let (_added, shed, rain) = accumulate_element(
                elem,
                weather_inputs.air_temp_c,
                weather_inputs.precip_mm_per_h,
                weather_inputs.cloud_cover,
                weather_inputs.relative_humidity,
                dt_s,
            );
            step_shed += shed * elem.area_m2;
            step_rain += rain * elem.area_m2;
        }

        // 2. Wind-drift redistribution from windward to leeward slopes (conserves SWE).
        redistribute_wind_drift(&mut self.state.elements, weather_inputs.wind, dt_s);

        // 3. Snowpack aging, Anderson compaction (conserving SWE), and energy-balance melt.
        for elem in &mut self.state.elements {
            if elem.depth_m > 0.0 {
                elem.age_s += dt_s;
                let (new_depth, new_rho) = compact_snow(
                    elem.depth_m,
                    elem.density_kg_m3,
                    elem.temperature_c,
                    elem.liquid_water_kg_m2,
                    dt_s,
                );
                elem.depth_m = new_depth;
                elem.density_kg_m3 = new_rho;

                let flux = surface_energy_flux(elem, &weather_inputs);
                let (_melted, runoff) =
                    apply_energy_balance(elem, flux.net_w_m2, weather_inputs.air_temp_c, dt_s);
                step_runoff += runoff * elem.area_m2;
            }
        }

        self.state.cumulative_shed_mm += step_shed / total_area;
        self.state.cumulative_rain_mm += step_rain / total_area;
        self.state.cumulative_runoff_mm += step_runoff / total_area;

        // 4. Lake/pond ice growth by Stefan's law, insulated by snow on top if
        //    a pond element is linked and ice has formed.
        let (snow_h, snow_k) = match self.pond_element {
            Some(idx) if self.state.ice.thickness_m > 0.005 => {
                let e = &self.state.elements[idx];
                (e.depth_m, snow_conductivity(e.density_kg_m3))
            }
            _ => (0.0, self.state.ice.k_snow),
        };
        let sun_up = weather_inputs.sun_direction.y.max(0.0);
        let ice_solar = 0.35
            * (weather_inputs.direct_solar_w_m2.max(0.0) * sun_up
                + weather_inputs.diffuse_solar_w_m2.max(0.0));
        self.state
            .ice
            .step_with_snow_k(dt_s, weather_inputs.air_temp_c, snow_h, snow_k, ice_solar);
    }

    /// Deterministic 64-bit FNV-1a fingerprint over every state float, for
    /// verifying bit-identical native vs WebAssembly execution.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |v: f64| {
            // Canonicalise -0.0 to +0.0 before hashing.
            let bits = if v == 0.0 {
                0.0_f64.to_bits()
            } else {
                v.to_bits()
            };
            for b in bits.to_le_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        mix(self.state.elapsed_s);
        mix(self.state.ice.thickness_m);
        mix(self.state.ice.freezing_degree_days);
        mix(self.state.cumulative_runoff_mm);
        mix(self.state.cumulative_rain_mm);
        for e in &self.state.elements {
            mix(e.depth_m);
            mix(e.density_kg_m3);
            mix(e.age_s);
            mix(e.temperature_c);
            mix(e.liquid_water_kg_m2);
            mix(e.frost_kg_m2);
        }
        h
    }
}

impl Simulation for SnowCover {
    type State = SnowState;
    type Input = SnowInput;

    fn step(&mut self, dt: Seconds) {
        let w = self.weather;
        self.step_with_weather(dt.0, w);
    }

    fn apply(&mut self, input: SnowInput) {
        match input {
            SnowInput::Weather(w) => self.weather = w,
            SnowInput::Reset => {
                self.state.elapsed_s = 0.0;
                self.state.cumulative_runoff_mm = 0.0;
                self.state.cumulative_rain_mm = 0.0;
                self.state.cumulative_shed_mm = 0.0;
                self.state.ice.thickness_m = 0.0;
                self.state.ice.freezing_degree_days = 0.0;
                for e in &mut self.state.elements {
                    e.clear_snow();
                }
            }
        }
    }

    fn state(&self) -> &SnowState {
        &self.state
    }
}

impl Snapshot for SnowCover {
    type Snapshot = SnowCover;

    fn snapshot(&self) -> SnowCover {
        self.clone()
    }

    fn restore(&mut self, snapshot: &SnowCover) {
        *self = snapshot.clone();
    }
}

#[cfg(test)]
mod tests;
