#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! Subsurface hydrology and karst speleogenesis for `simbiguity`.
//!
//! `simbiguity-groundwater` is a Layer-3 `#![no_std]` + `alloc` simulation
//! engine covering five coupled subsurface processes:
//!
//! - **Darcy flow ([`aquifer`]):** 2D cell-centred finite-volume solver for
//!   confined and unconfined (Dupuit) aquifers with heterogeneous hydraulic
//!   conductivity, areal recharge, steady-state and backward-Euler transient
//!   stepping.
//! - **Wells and springs ([`wells`], [`springs`]):** point-sink wells with the
//!   Peaceman equivalent radius, analytical steady Thiem and transient Theis
//!   drawdown, plus seepage-face springs whose outflows can be fed by a caller
//!   into surface-water engines (such as `simbiguity-rivers`'s
//!   `RiverField::add_source`) without linking the crates.
//! - **Carbonate chemistry ([`carbonate`]):** Plummer & Busenberg (1982)
//!   temperature-dependent constants with both closed-form and full
//!   open-system charge-balance calcite solubility (optional Davies activities).
//! - **Dissolution kinetics ([`dissolution`]):** Dreybrodt (1996) / Palmer (1991)
//!   linear-to-fourth-order rate law and calcite wall retreat.
//! - **Karst conduits ([`karst`]) & speleothems ([`speleothem`]):** cubic-law
//!   fracture networks that enlarge until breakthrough turns a seep into a cave
//!   passage, and Dreybrodt thin-film stalactite/stalagmite growth exposed as
//!   lathe-ready profile arrays.
//!
//! All subsystems compose inside [`GroundwaterSim`], which implements
//! [`simbiguity_core::Simulation`] and [`simbiguity_core::Snapshot`] with a
//! deterministic [`simbiguity_core::Rng`].
//!
//! # Quickstart
//!
//! ```
//! use simbiguity_groundwater::{
//!     calcite_solubility_closed_form, thiem_drawdown, Aquifer, AquiferConfig, AquiferMode,
//! };
//!
//! // 1D homogeneous confined Darcy column (K = 1e-4 m/s, Δh = 10 m over L = 1000 m).
//! let cfg = AquiferConfig::new(101, 1, 10.0, AquiferMode::Confined { thickness_m: 10.0 }, 1.0e-4);
//! let mut aquifer = Aquifer::new(cfg).unwrap();
//! aquifer.set_left_head(20.0).unwrap();
//! aquifer.set_right_head(10.0).unwrap();
//! aquifer.solve_steady().unwrap();
//!
//! let qx = aquifer.darcy_flux_x(50, 0).unwrap();
//! assert!((qx - 1.0e-6).abs() / 1.0e-6 < 1.0e-12);
//!
//! // Analytical Thiem well drawdown and atmospheric calcite solubility.
//! let s = thiem_drawdown(0.01, 2.0e-3, 10.0, 100.0).unwrap();
//! assert!((s - 1.8323).abs() < 1.0e-3);
//! let ca_mmol_l = calcite_solubility_closed_form(25.0, 10.0_f64.powf(-3.5)).unwrap() * 1000.0;
//! assert!((ca_mmol_l - 0.4388).abs() / 0.4388 < 1.0e-3);
//! ```

#![no_std]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod aquifer;
pub mod carbonate;
pub mod dissolution;
pub mod error;
pub mod karst;
pub mod speleothem;
mod speleothem_profile;
pub mod springs;
pub mod wells;

use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};

pub use aquifer::{
    harmonic_mean, Aquifer, AquiferConfig, AquiferMode, AquiferSnapshot, SolverMethod, WellId,
};
pub use carbonate::{
    calcite_solubility_closed_form, calcite_solubility_open_system, CarbonateConstants,
    CarbonateSpeciation,
};
pub use dissolution::{
    wall_retreat_m_per_s, wall_retreat_mm_per_yr, DissolutionKinetics, CALCITE_DENSITY_KG_M3,
    CALCITE_MOLAR_MASS_KG_MOL, SECONDS_PER_YEAR,
};
pub use error::GroundwaterError;
pub use karst::{
    cubic_law_discharge, FractureEdge, KarstConfig, KarstNetwork, KarstSnapshot, GRAVITY_M_S2,
    WATER_DENSITY_KG_M3, WATER_VISCOSITY_10C_PA_S,
};
pub use speleothem::{
    deposition_rate_m_per_s, deposition_rate_mm_per_yr, dreybrodt_alpha_m_s, SpeleothemConfig,
    SpeleothemSite, SpeleothemSnapshot, DEFAULT_DROP_VOLUME_M3,
};
pub use springs::{SpringOutflow, WaterBalance};
pub use wells::{
    borehole_head, exponential_integral_e1, peaceman_radius, theis_drawdown, thiem_drawdown, Well,
};

/// Configuration for a composed [`GroundwaterSim`].
#[derive(Debug, Clone, PartialEq)]
pub struct GroundwaterConfig {
    /// Deterministic RNG seed used to generate initial fracture apertures.
    pub seed: u64,
    /// Aquifer grid configuration.
    pub aquifer: AquiferConfig,
    /// Karst fracture network configuration.
    pub karst: KarstConfig,
    /// Speleothem drip-site configurations.
    pub speleothems: Vec<SpeleothemConfig>,
    /// When `true`, `step(dt)` advances the aquifer transiently; when `false`,
    /// `step(dt)` refreshes steady-state Darcy head.
    pub transient_aquifer: bool,
}

impl Default for GroundwaterConfig {
    fn default() -> Self {
        Self {
            seed: 42,
            aquifer: AquiferConfig::new(24, 12, 20.0, AquiferMode::Unconfined, 2.0e-5),
            karst: KarstConfig::default(),
            speleothems: alloc::vec![SpeleothemConfig::default()],
            transient_aquifer: false,
        }
    }
}

/// External inputs applied to [`GroundwaterSim`] via [`Simulation::apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum GroundwaterInput {
    /// Sets uniform areal recharge rate (m/s) across the aquifer.
    SetUniformRecharge(f64),
    /// Updates pumping rate ($\text{m}^3/\text{s}$) of well `id`.
    SetWellRate {
        /// Identifier returned by `aquifer_mut().add_well(...)`.
        id: WellId,
        /// Extraction rate ($\text{m}^3/\text{s}$; positive pumps out).
        rate_m3_s: f64,
    },
    /// Updates soil and cave $P_{\text{CO}_2}$ (atm) across karst and speleothems.
    SetPco2 {
        /// Soil $P_{\text{CO}_2}$ (atm).
        soil_atm: f64,
        /// Cave chamber air $P_{\text{CO}_2}$ (atm).
        cave_atm: f64,
    },
}

/// Observable state of [`GroundwaterSim`].
#[derive(Debug, Clone)]
pub struct GroundwaterState {
    /// 2D Darcy aquifer (head, water table, wells, seepage springs).
    pub aquifer: Aquifer,
    /// Evolving limestone fracture network.
    pub karst: KarstNetwork,
    /// Dripping stalactite/stalagmite sites.
    pub speleothems: Vec<SpeleothemSite>,
    /// Cumulative simulated seconds.
    pub elapsed_seconds: f64,
}

/// Deterministic snapshot of [`GroundwaterSim`], including RNG state.
#[derive(Debug, Clone, PartialEq)]
pub struct GroundwaterSnapshot {
    aquifer: AquiferSnapshot,
    karst: KarstSnapshot,
    speleothems: Vec<SpeleothemSnapshot>,
    elapsed_seconds: f64,
    transient_aquifer: bool,
    rng: Rng,
}

/// Top-level groundwater, karst, and speleothem simulation implementing
/// [`Simulation`] and [`Snapshot`].
#[derive(Debug, Clone)]
pub struct GroundwaterSim {
    state: GroundwaterState,
    transient_aquifer: bool,
    rng: Rng,
}

impl GroundwaterSim {
    /// Constructs a new composed groundwater simulation from `config`.
    pub fn new(config: GroundwaterConfig) -> Result<Self, GroundwaterError> {
        let mut rng = Rng::new(config.seed);
        let aquifer = Aquifer::new(config.aquifer)?;
        let karst = KarstNetwork::new(config.karst, &mut rng)?;
        let mut speleothems = Vec::with_capacity(config.speleothems.len());
        for sc in config.speleothems {
            speleothems.push(SpeleothemSite::new(sc)?);
        }
        Ok(Self {
            state: GroundwaterState {
                aquifer,
                karst,
                speleothems,
                elapsed_seconds: 0.0,
            },
            transient_aquifer: config.transient_aquifer,
            rng,
        })
    }

    /// Mutable reference to the underlying aquifer for initial boundary/well setup.
    pub fn aquifer_mut(&mut self) -> &mut Aquifer {
        &mut self.state.aquifer
    }

    /// Mutable reference to the karst fracture network.
    pub fn karst_mut(&mut self) -> &mut KarstNetwork {
        &mut self.state.karst
    }

    /// Mutable reference to a speleothem site by index.
    pub fn speleothem_mut(&mut self, index: usize) -> Option<&mut SpeleothemSite> {
        self.state.speleothems.get_mut(index)
    }

    /// Hydraulic head at aquifer cell `(col, row)` (m).
    pub fn head_at(&self, col: usize, row: usize) -> Option<f64> {
        self.state.aquifer.head_at(col, row)
    }

    /// Water-table elevation at aquifer cell `(col, row)` (m).
    pub fn water_table_at(&self, col: usize, row: usize) -> Option<f64> {
        self.state.aquifer.water_table_at(col, row)
    }

    /// Total spring outflow ($\text{m}^3/\text{s}$).
    pub fn spring_discharge(&self) -> f64 {
        self.state.aquifer.total_spring_discharge()
    }

    /// Maximum fracture conduit aperture at karst node `(col, row)` (m).
    pub fn conduit_aperture_at(&self, col: usize, row: usize) -> Option<f64> {
        self.state.karst.aperture_at(col, row)
    }

    /// Read-only access to speleothem site `index`.
    pub fn speleothem(&self, index: usize) -> Option<&SpeleothemSite> {
        self.state.speleothems.get(index)
    }

    /// Computes a deterministic 64-bit FNV-1a fingerprint across all state
    /// fields (aquifer heads, fracture apertures, speleothem dimensions).
    pub fn state_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |acc: &mut u64, v: f64| {
            let bits = if v == 0.0 { 0u64 } else { v.to_bits() };
            *acc ^= bits;
            *acc = acc.wrapping_mul(0x0000_0100_0000_01b3);
        };
        mix(&mut h, self.state.elapsed_seconds);
        for &v in self.state.aquifer.heads() {
            mix(&mut h, v);
        }
        for e in self.state.karst.edges() {
            mix(&mut h, e.aperture_m);
            mix(&mut h, e.discharge_m3_s);
        }
        for s in &self.state.speleothems {
            mix(&mut h, s.stalactite_length_m());
            mix(&mut h, s.stalagmite_height_m());
            mix(&mut h, s.stalagmite_radius_m());
        }
        h
    }
}

impl Simulation for GroundwaterSim {
    type State = GroundwaterState;
    type Input = GroundwaterInput;

    fn step(&mut self, dt: Seconds) {
        let dt_s = dt.get();
        if !(dt_s.is_finite() && dt_s > 0.0) {
            return;
        }
        if self.transient_aquifer {
            let _ = self.state.aquifer.step_transient(dt_s);
        } else {
            let _ = self.state.aquifer.solve_steady();
        }
        let years = dt_s / SECONDS_PER_YEAR;
        let _ = self.state.karst.step_years(years);
        for s in &mut self.state.speleothems {
            let _ = s.step_years(years);
        }
        self.state.elapsed_seconds += dt_s;
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            GroundwaterInput::SetUniformRecharge(r) => {
                let _ = self.state.aquifer.set_uniform_recharge(r);
            }
            GroundwaterInput::SetWellRate { id, rate_m3_s } => {
                let _ = self.state.aquifer.set_well_rate(id, rate_m3_s);
            }
            GroundwaterInput::SetPco2 { soil_atm, cave_atm } => {
                let _ = self.state.karst.set_soil_pco2(soil_atm);
                for s in &mut self.state.speleothems {
                    let _ = s.set_pco2(soil_atm, cave_atm);
                }
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for GroundwaterSim {
    type Snapshot = GroundwaterSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        GroundwaterSnapshot {
            aquifer: self.state.aquifer.snapshot(),
            karst: self.state.karst.snapshot(),
            speleothems: self
                .state
                .speleothems
                .iter()
                .map(SpeleothemSite::snapshot)
                .collect(),
            elapsed_seconds: self.state.elapsed_seconds,
            transient_aquifer: self.transient_aquifer,
            rng: self.rng.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        self.state.aquifer.restore(&snapshot.aquifer);
        self.state.karst.restore(&snapshot.karst);
        if self.state.speleothems.len() == snapshot.speleothems.len() {
            for (site, snap) in self
                .state
                .speleothems
                .iter_mut()
                .zip(snapshot.speleothems.iter())
            {
                site.restore(snap);
            }
        }
        self.state.elapsed_seconds = snapshot.elapsed_seconds;
        self.transient_aquifer = snapshot.transient_aquifer;
        self.rng = snapshot.rng.clone();
    }
}
