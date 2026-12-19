//! Karst fracture network speleogenesis: cubic-law flow, calcium transport,
//! dissolution enlargement, and conduit breakthrough.
//!
//! Models a 2D network of intersecting limestone fractures (`nx × ny` nodes,
//! horizontal and vertical fracture segments) under an imposed hydraulic head
//! gradient. Initial fracture apertures follow a deterministic lognormal spread
//! seeded through [`simbiguity_core::Rng`].
//!
//! Every step:
//! 1. Nodal hydraulic heads are solved using `SparseMatrix` + `SymbolicLu` + `SparseLu`
//!    with cubic-law fracture conductances $Q = w a^3 \rho g \Delta H / (12 \mu L)$.
//! 2. Nodes are processed in topological order of descending head so dissolved
//!    calcium mixes conservatively at every junction.
//! 3. Along each fracture, the two-regime Dreybrodt–Palmer rate law is integrated
//!    analytically over the segment length, guaranteeing $c \in [c_{\text{in}}, c_{\text{eq}})$
//!    and exact calcite mass balance.
//! 4. Both fracture walls retreat by $F \cdot M / \rho$, creating the positive
//!    feedback that culminates in **breakthrough** — a sudden $>10^3\times$
//!    jump in discharge as one winning pathway opens into a cave conduit.

mod solver;
mod types;

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float;
use simbiguity_math::sparse::SymbolicLu;

use crate::carbonate::calcite_solubility_open_system;
use crate::dissolution::{wall_retreat_m_per_s, SECONDS_PER_YEAR};
use crate::error::{check_finite, check_non_negative, check_positive, GroundwaterError};

use solver::KarstScratch;
pub use types::{
    cubic_law_discharge, FractureEdge, KarstConfig, KarstSnapshot, GRAVITY_M_S2,
    WATER_DENSITY_KG_M3, WATER_VISCOSITY_10C_PA_S,
};

/// Evolving 2D limestone fracture network exhibiting karst breakthrough.
#[derive(Debug, Clone)]
pub struct KarstNetwork {
    pub(super) config: KarstConfig,
    pub(super) edges: Vec<FractureEdge>,
    pub(super) adj: Vec<Vec<usize>>,
    pub(super) node_heads: Vec<f64>,
    pub(super) node_ca_mol_m3: Vec<f64>,
    pub(super) c_eq_mol_m3: f64,
    pub(super) elapsed_years: f64,
    pub(super) initial_outlet_discharge: f64,
    pub(super) outlet_discharge: f64,
    pub(super) breakthrough_year: Option<f64>,
    pub(super) cached_sym: Option<SymbolicLu>,
    scratch: KarstScratch,
}

impl KarstNetwork {
    /// Builds a seeded fracture network from `config` and solves the initial
    /// hydraulic state.
    pub fn new(config: KarstConfig, rng: &mut Rng) -> Result<Self, GroundwaterError> {
        if config.nx < 2 || config.ny < 1 {
            return Err(GroundwaterError::InvalidGridSize {
                nx: config.nx,
                ny: config.ny,
            });
        }
        check_positive("dx_m", config.dx_m)?;
        check_positive("dy_m", config.dy_m)?;
        check_positive("fracture_width_m", config.fracture_width_m)?;
        check_positive("initial_aperture_m", config.initial_aperture_m)?;
        check_non_negative("aperture_log_sigma", config.aperture_log_sigma)?;
        check_positive("max_aperture_m", config.max_aperture_m)?;
        check_finite("inlet_head_m", config.inlet_head_m)?;
        check_finite("outlet_head_m", config.outlet_head_m)?;
        check_positive("viscosity_pa_s", config.viscosity_pa_s)?;
        if !(config.inlet_saturation.is_finite()
            && config.inlet_saturation >= 0.0
            && config.inlet_saturation < 1.0)
        {
            return Err(GroundwaterError::InvalidParameter {
                name: "inlet_saturation",
                value: config.inlet_saturation,
            });
        }

        let spec = calcite_solubility_open_system(config.temp_c, config.soil_pco2_atm, true)?;
        let c_eq_mol_m3 = spec.ca_mmol_l; // 1 mmol/L == 1 mol/m^3

        let n_nodes = config.nx * config.ny;
        let mut edges = Vec::new();
        let mut adj = vec![Vec::new(); n_nodes];

        let mut push_edge = |a: usize, b: usize, horizontal: bool, length_m: f64| {
            let z = if config.aperture_log_sigma > 0.0 {
                rng.normal_with(0.0, config.aperture_log_sigma)
            } else {
                0.0
            };
            let ap = (config.initial_aperture_m * float::exp(z)).clamp(1e-6, config.max_aperture_m);
            let eid = edges.len();
            edges.push(FractureEdge {
                a,
                b,
                horizontal,
                length_m,
                width_m: config.fracture_width_m,
                aperture_m: ap,
                discharge_m3_s: 0.0,
                dissolution_flux: 0.0,
            });
            adj[a].push(eid);
            adj[b].push(eid);
        };

        for r in 0..config.ny {
            for c in 0..(config.nx - 1) {
                let a = r * config.nx + c;
                push_edge(a, a + 1, true, config.dx_m);
            }
        }
        for r in 0..config.ny.saturating_sub(1) {
            for c in 0..config.nx {
                let a = r * config.nx + c;
                push_edge(a, a + config.nx, false, config.dy_m);
            }
        }

        let mut net = Self {
            config,
            edges,
            adj,
            node_heads: vec![0.0; n_nodes],
            node_ca_mol_m3: vec![0.0; n_nodes],
            c_eq_mol_m3,
            elapsed_years: 0.0,
            initial_outlet_discharge: 0.0,
            outlet_discharge: 0.0,
            breakthrough_year: None,
            cached_sym: None,
            scratch: KarstScratch::new(n_nodes),
        };
        net.solve_hydraulics()?;
        net.initial_outlet_discharge = net.outlet_discharge;
        Ok(net)
    }

    /// Network grid column count.
    #[inline]
    pub fn nx(&self) -> usize {
        self.config.nx
    }

    /// Network grid row count.
    #[inline]
    pub fn ny(&self) -> usize {
        self.config.ny
    }

    /// Configuration parameters.
    pub fn config(&self) -> &KarstConfig {
        &self.config
    }

    /// Read-only view of all fracture edges.
    pub fn edges(&self) -> &[FractureEdge] {
        &self.edges
    }

    /// Current nodal hydraulic heads (m, row-major `nx * ny`).
    pub fn node_heads(&self) -> &[f64] {
        &self.node_heads
    }

    /// Current nodal dissolved calcium concentrations ($\text{mol/m}^3 \equiv \text{mmol/L}$).
    pub fn node_ca_mol_m3(&self) -> &[f64] {
        &self.node_ca_mol_m3
    }

    /// Equilibrium calcium concentration $c_{\text{eq}}$ ($\text{mol/m}^3 \equiv \text{mmol/L}$).
    #[inline]
    pub fn equilibrium_ca_mol_m3(&self) -> f64 {
        self.c_eq_mol_m3
    }

    /// Total simulated karst dissolution time (years).
    #[inline]
    pub fn elapsed_years(&self) -> f64 {
        self.elapsed_years
    }

    /// Initial outlet discharge before any dissolution ($\text{m}^3/\text{s}$).
    #[inline]
    pub fn initial_outlet_discharge(&self) -> f64 {
        self.initial_outlet_discharge
    }

    /// Current outlet discharge at the right boundary ($\text{m}^3/\text{s}$).
    #[inline]
    pub fn outlet_discharge(&self) -> f64 {
        self.outlet_discharge
    }

    /// Ratio of current outlet discharge to initial outlet discharge.
    #[inline]
    pub fn flow_gain(&self) -> f64 {
        if self.initial_outlet_discharge > 0.0 {
            self.outlet_discharge / self.initial_outlet_discharge
        } else {
            1.0
        }
    }

    /// Year when flow gain first crossed `1000.0`, if breakthrough has occurred.
    #[inline]
    pub fn breakthrough_year(&self) -> Option<f64> {
        self.breakthrough_year
    }

    /// Maximum aperture across all fracture segments (m).
    pub fn max_aperture(&self) -> f64 {
        self.edges
            .iter()
            .map(|e| e.aperture_m)
            .fold(0.0_f64, f64::max)
    }

    /// Maximum aperture among fractures touching node `(col, row)` (m).
    pub fn aperture_at(&self, col: usize, row: usize) -> Option<f64> {
        if col >= self.config.nx || row >= self.config.ny {
            return None;
        }
        let nid = row * self.config.nx + col;
        let max_ap = self.adj[nid]
            .iter()
            .map(|&eid| self.edges[eid].aperture_m)
            .fold(0.0_f64, f64::max);
        Some(max_ap)
    }

    /// Updates soil $P_{\text{CO}_2}$ (atm) and recomputes $c_{\text{eq}}$.
    pub fn set_soil_pco2(&mut self, pco2_atm: f64) -> Result<(), GroundwaterError> {
        check_positive("soil_pco2_atm", pco2_atm)?;
        let spec = calcite_solubility_open_system(self.config.temp_c, pco2_atm, true)?;
        self.config.soil_pco2_atm = pco2_atm;
        self.c_eq_mol_m3 = spec.ca_mmol_l;
        Ok(())
    }

    /// Captures a deterministic snapshot of the fracture network.
    pub fn snapshot(&self) -> KarstSnapshot {
        KarstSnapshot {
            config: self.config.clone(),
            edges: self.edges.clone(),
            node_heads: self.node_heads.clone(),
            node_ca_mol_m3: self.node_ca_mol_m3.clone(),
            c_eq_mol_m3: self.c_eq_mol_m3,
            elapsed_years: self.elapsed_years,
            initial_outlet_discharge: self.initial_outlet_discharge,
            outlet_discharge: self.outlet_discharge,
            breakthrough_year: self.breakthrough_year,
        }
    }

    /// Restores the fracture network from a snapshot.
    pub fn restore(&mut self, snap: &KarstSnapshot) {
        self.config = snap.config.clone();
        self.edges = snap.edges.clone();
        self.node_heads = snap.node_heads.clone();
        self.node_ca_mol_m3 = snap.node_ca_mol_m3.clone();
        self.c_eq_mol_m3 = snap.c_eq_mol_m3;
        self.elapsed_years = snap.elapsed_years;
        self.initial_outlet_discharge = snap.initial_outlet_discharge;
        self.outlet_discharge = snap.outlet_discharge;
        self.breakthrough_year = snap.breakthrough_year;
        self.rebuild_adj();
        self.scratch.resize(self.config.nx * self.config.ny);
        self.cached_sym = None;
    }

    fn rebuild_adj(&mut self) {
        let n_nodes = self.config.nx * self.config.ny;
        self.adj = vec![Vec::new(); n_nodes];
        for (eid, e) in self.edges.iter().enumerate() {
            self.adj[e.a].push(eid);
            self.adj[e.b].push(eid);
        }
    }

    /// Advances karst dissolution by `years` simulated Julian years using
    /// adaptive substepping so rapid breakthrough widening stays accurate.
    pub fn step_years(&mut self, years: f64) -> Result<(), GroundwaterError> {
        check_non_negative("years", years)?;
        if years == 0.0 {
            return Ok(());
        }
        let mut remaining_yr = years;
        let max_substeps = 4000;
        for _ in 0..max_substeps {
            if remaining_yr <= 1e-9 {
                break;
            }
            self.solve_hydraulics()?;
            self.transport_and_dissolution();

            let mut max_rel_rate_per_yr = 0.0_f64;
            for e in &self.edges {
                if e.aperture_m < self.config.max_aperture_m && e.dissolution_flux > 0.0 {
                    let da_per_yr =
                        2.0 * wall_retreat_m_per_s(e.dissolution_flux) * SECONDS_PER_YEAR;
                    let rel = da_per_yr / e.aperture_m.max(1e-6);
                    if rel > max_rel_rate_per_yr {
                        max_rel_rate_per_yr = rel;
                    }
                }
            }
            let dt_yr = if max_rel_rate_per_yr > 0.0 {
                (0.12 / max_rel_rate_per_yr).clamp(0.25, remaining_yr.min(250.0))
            } else {
                remaining_yr
            };
            let dt_yr = dt_yr.min(remaining_yr);
            let dt_s = dt_yr * SECONDS_PER_YEAR;

            for e in &mut self.edges {
                if e.dissolution_flux > 0.0 && e.aperture_m < self.config.max_aperture_m {
                    let da = 2.0 * wall_retreat_m_per_s(e.dissolution_flux) * dt_s;
                    e.aperture_m = (e.aperture_m + da).min(self.config.max_aperture_m);
                }
            }

            self.elapsed_years += dt_yr;
            remaining_yr -= dt_yr;

            self.solve_hydraulics()?;
            if self.breakthrough_year.is_none() && self.flow_gain() >= 1000.0 {
                self.breakthrough_year = Some(self.elapsed_years);
            }
        }
        Ok(())
    }
}
