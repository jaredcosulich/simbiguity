//! Configuration, edge, snapshot, and cubic-law discharge helper for [`super::KarstNetwork`].

use alloc::vec::Vec;

use crate::dissolution::DissolutionKinetics;
use crate::error::{check_finite, check_non_negative, check_positive, GroundwaterError};

/// Freshwater density $\rho$ ($\text{kg/m}^3$).
pub const WATER_DENSITY_KG_M3: f64 = 1000.0;

/// Standard gravitational acceleration $g$ ($\text{m/s}^2$).
pub const GRAVITY_M_S2: f64 = 9.806_65;

/// Dynamic viscosity of water at $10^\circ\text{C}$ ($\text{Pa}\cdot\text{s}$).
pub const WATER_VISCOSITY_10C_PA_S: f64 = 1.307e-3;

/// Volumetric flow rate $Q$ ($\text{m}^3/\text{s}$) through a smooth parallel-plate
/// fracture of aperture `aperture_m`, width `width_m`, length `length_m`, under
/// hydraulic head difference `delta_h_m`, with fluid viscosity `viscosity_pa_s`:
///
/// $$Q = \frac{w \, a^3 \, \rho g \, \Delta H}{12 \, \mu \, L}$$
pub fn cubic_law_discharge(
    aperture_m: f64,
    width_m: f64,
    delta_h_m: f64,
    length_m: f64,
    viscosity_pa_s: f64,
) -> Result<f64, GroundwaterError> {
    check_non_negative("aperture_m", aperture_m)?;
    check_positive("width_m", width_m)?;
    check_finite("delta_h_m", delta_h_m)?;
    check_positive("length_m", length_m)?;
    check_positive("viscosity_pa_s", viscosity_pa_s)?;
    let a3 = aperture_m * aperture_m * aperture_m;
    Ok(
        width_m * a3 * WATER_DENSITY_KG_M3 * GRAVITY_M_S2 * delta_h_m
            / (12.0 * viscosity_pa_s * length_m),
    )
}

/// Configuration for a [`super::KarstNetwork`].
#[derive(Debug, Clone, PartialEq)]
pub struct KarstConfig {
    /// Number of node columns (`>= 2`). Inlet is at `col = 0`, outlet at `col = nx - 1`.
    pub nx: usize,
    /// Number of node rows (`>= 1`).
    pub ny: usize,
    /// Horizontal spacing between fracture intersections (m).
    pub dx_m: f64,
    /// Vertical spacing between fracture intersections (m).
    pub dy_m: f64,
    /// Out-of-plane fracture breadth $w$ (m).
    pub fracture_width_m: f64,
    /// Median initial fracture aperture $a_0$ (m), typically $1\times 10^{-4}$ to $4\times 10^{-4}$ m.
    pub initial_aperture_m: f64,
    /// Lognormal standard deviation $\sigma$ of $\ln(a / a_0)$ across edges.
    pub aperture_log_sigma: f64,
    /// Maximum conduit aperture (m) representing ceiling/rock-block limit after breakthrough.
    pub max_aperture_m: f64,
    /// Hydraulic head at the left inlet boundary (m).
    pub inlet_head_m: f64,
    /// Hydraulic head at the right outlet boundary (m).
    pub outlet_head_m: f64,
    /// Water temperature (°C).
    pub temp_c: f64,
    /// Soil $P_{\text{CO}_2}$ (atm) setting equilibrium calcite solubility $c_{\text{eq}}$.
    pub soil_pco2_atm: f64,
    /// Initial calcium saturation fraction $c_{\text{in}} / c_{\text{eq}} \in [0, 1)$ at the inlet.
    pub inlet_saturation: f64,
    /// Dynamic viscosity of water ($\text{Pa}\cdot\text{s}$).
    pub viscosity_pa_s: f64,
    /// Optional finite epikarst catchment supply conductance ($\text{m}^2/\text{s}$)
    /// per inlet node. When `Some(g)`, once one winning fracture breaks through it
    /// draws down the inlet head and starves rival fractures, reproducing realistic
    /// single-conduit karst capture (Dreybrodt 1990).
    pub inlet_catchment_conductance: Option<f64>,
    /// Optional single hill-foot spring outlet row (`0..ny`) on the right boundary.
    /// When `None`, every right-boundary node is fixed at `outlet_head_m`.
    pub spring_outlet_row: Option<usize>,
    /// Two-regime dissolution kinetics.
    pub kinetics: DissolutionKinetics,
}

impl Default for KarstConfig {
    /// A 10×5 fracture network (180 m × 80 m) that reaches karst breakthrough
    /// within 10,000 years with $>1000\times$ flow gain.
    fn default() -> Self {
        Self {
            nx: 10,
            ny: 5,
            dx_m: 20.0,
            dy_m: 20.0,
            fracture_width_m: 1.0,
            initial_aperture_m: 2.2e-4,
            aperture_log_sigma: 0.28,
            max_aperture_m: 0.40,
            inlet_head_m: 35.0,
            outlet_head_m: 5.0,
            temp_c: 10.0,
            soil_pco2_atm: 0.03,
            inlet_saturation: 0.0,
            viscosity_pa_s: WATER_VISCOSITY_10C_PA_S,
            inlet_catchment_conductance: Some(1.0e-3),
            spring_outlet_row: Some(0),
            kinetics: DissolutionKinetics::default(),
        }
    }
}

/// One fracture segment connecting node `a` and node `b` in a [`super::KarstNetwork`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FractureEdge {
    /// First endpoint node index (`row * nx + col`).
    pub a: usize,
    /// Second endpoint node index (`row * nx + col`).
    pub b: usize,
    /// True if horizontal (`b == a + 1`), false if vertical (`b == a + nx`).
    pub horizontal: bool,
    /// Fracture segment length $L$ (m).
    pub length_m: f64,
    /// Fracture breadth $w$ (m).
    pub width_m: f64,
    /// Current hydraulic aperture $a$ (m).
    pub aperture_m: f64,
    /// Latest volumetric discharge $Q$ ($\text{m}^3/\text{s}$; positive `a -> b`, negative `b -> a`).
    pub discharge_m3_s: f64,
    /// Latest mean dissolution flux along the segment ($\text{mol m}^{-2}\text{ s}^{-1}$).
    pub dissolution_flux: f64,
}

/// Snapshot of a [`super::KarstNetwork`] for deterministic save/restore.
#[derive(Debug, Clone, PartialEq)]
pub struct KarstSnapshot {
    pub(super) config: KarstConfig,
    pub(super) edges: Vec<FractureEdge>,
    pub(super) node_heads: Vec<f64>,
    pub(super) node_ca_mol_m3: Vec<f64>,
    pub(super) c_eq_mol_m3: f64,
    pub(super) elapsed_years: f64,
    pub(super) initial_outlet_discharge: f64,
    pub(super) outlet_discharge: f64,
    pub(super) breakthrough_year: Option<f64>,
}
