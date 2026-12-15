//! Seepage-face springs and steady-state water-balance accounting.

/// Outflow discharged by a single seepage-face spring cell where the water
/// table intersects the ground surface.
///
/// Callers composing engines can pass `(col, row, discharge_m3_s)` directly
/// into surface water sources (such as `simbiguity_rivers::RiverField::add_source`)
/// without coupling the two crates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringOutflow {
    /// Grid column index.
    pub col: usize,
    /// Grid row index.
    pub row: usize,
    /// Ground-surface elevation at the spring (m).
    pub elevation_m: f64,
    /// Volumetric discharge leaving the aquifer ($\text{m}^3/\text{s}$, always $> 0$).
    pub discharge_m3_s: f64,
}

/// Complete steady-state volumetric water budget for an [`crate::Aquifer`].
///
/// At steady state, conservation requires:
/// $$\text{recharge} - \text{springs} - \text{wells} - \text{boundary\_outflow} = 0$$
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WaterBalance {
    /// Total areal recharge entering free cells ($\text{m}^3/\text{s}$).
    pub recharge_m3_s: f64,
    /// Total discharge leaving through seepage-face springs ($\text{m}^3/\text{s}$).
    pub springs_m3_s: f64,
    /// Net extraction by pumping wells ($\text{m}^3/\text{s}$; positive = extraction).
    pub wells_m3_s: f64,
    /// Net discharge leaving through fixed-head boundary cells ($\text{m}^3/\text{s}$).
    pub boundary_outflow_m3_s: f64,
    /// Budget closure residual: `recharge - springs - wells - boundary_outflow` ($\text{m}^3/\text{s}$).
    pub residual_m3_s: f64,
    /// Dimensionless closure error `|residual| / max(total_inflow, total_outflow, 1e-30)`.
    pub relative_error: f64,
}

impl WaterBalance {
    /// Computes closure residual and relative error from the four flow terms.
    pub fn from_flows(
        recharge_m3_s: f64,
        springs_m3_s: f64,
        wells_m3_s: f64,
        boundary_outflow_m3_s: f64,
    ) -> Self {
        let residual_m3_s = recharge_m3_s - springs_m3_s - wells_m3_s - boundary_outflow_m3_s;
        let scale = recharge_m3_s
            .abs()
            .max(springs_m3_s.abs())
            .max(wells_m3_s.abs())
            .max(boundary_outflow_m3_s.abs())
            .max(
                (recharge_m3_s.abs()
                    + springs_m3_s.abs()
                    + wells_m3_s.abs()
                    + boundary_outflow_m3_s.abs())
                    * 0.5,
            )
            .max(1e-30);
        Self {
            recharge_m3_s,
            springs_m3_s,
            wells_m3_s,
            boundary_outflow_m3_s,
            residual_m3_s,
            relative_error: residual_m3_s.abs() / scale,
        }
    }
}
