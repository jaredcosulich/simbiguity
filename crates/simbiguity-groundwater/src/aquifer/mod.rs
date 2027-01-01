//! 2D finite-volume Darcy groundwater flow solver (confined and unconfined).
//!
//! Discretizes steady and transient Darcy flow on a cell-centred `nx × ny` grid
//! using a 5-point finite-volume stencil with harmonic-mean interface hydraulic
//! conductivities:
//!
//! - **Confined aquifers** use constant transmissivity $T_i = K_i b$.
//! - **Unconfined aquifers** use Dupuit saturated thickness
//!   $b_i = \max(h_i - z_{\text{base}, i}, b_{\min})$ solved via Picard iteration.
//! - **Seepage-face springs** clamp cells whose water table reaches the ground
//!   surface $z_{\text{surf}, i}$ via active-set iteration and report positive
//!   outflows for external coupling (e.g. `simbiguity_rivers::RiverField::add_source`).
//! - **Small and medium grids** (`nx * ny <= 1024`) factor once with
//!   `simbiguity_math::sparse::{SparseMatrix, SymbolicLu, SparseLu}` and reuse
//!   the cached factorization whenever conductivity and active constraints are
//!   unchanged. **Large grids** (`nx * ny > 1024`) automatically switch to a
//!   geometric multigrid-preconditioned Conjugate Gradient (MGCG) solver on the
//!   same 5-point finite-volume operator so 256×256 steady solves finish in
//!   milliseconds.

mod accounting;
mod mg_level;
mod multigrid;
mod scratch;
mod solver;
mod types;
mod vcycle;

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::sparse::SymbolicLu;

use crate::error::{check_finite, check_positive, GroundwaterError};
use crate::springs::{SpringOutflow, WaterBalance};
use crate::wells::Well;

pub use solver::harmonic_mean;
pub use types::{AquiferConfig, AquiferMode, AquiferSnapshot, SolverMethod};

use multigrid::MgCache;
use scratch::AquiferScratch;

/// Newtype identifier for a [`Well`] in an [`Aquifer`], returned by
/// [`Aquifer::add_well`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WellId(pub usize);

impl WellId {
    /// The zero-based index into [`Aquifer::wells`].
    pub const fn index(self) -> usize {
        self.0
    }
}

/// Cell count threshold below which the direct sparse-LU solver is selected by
/// [`SolverMethod::Auto`].
pub(super) const SPARSE_LU_MAX_CELLS: usize = 1024;

/// Minimum saturated thickness (m) preventing singular cells in unconfined
/// Dupuit aquifers when a cell nearly dries out.
pub(super) const MIN_SATURATED_THICKNESS_M: f64 = 1e-4;

/// 2D cell-centred finite-volume Darcy aquifer.
#[derive(Debug, Clone)]
pub struct Aquifer {
    pub(super) nx: usize,
    pub(super) ny: usize,
    pub(super) dx: f64,
    pub(super) dy: f64,
    pub(super) mode: AquiferMode,
    pub(super) storativity: f64,
    pub(super) solver: SolverMethod,
    pub(super) conductivity: Vec<f64>,
    pub(super) base_elevation: Vec<f64>,
    pub(super) ground_surface: Vec<Option<f64>>,
    pub(super) fixed_head: Vec<Option<f64>>,
    pub(super) recharge: Vec<f64>,
    pub(super) wells: Vec<Well>,
    pub(super) head: Vec<f64>,
    pub(super) active_springs: Vec<bool>,
    pub(super) spring_outflows: Vec<SpringOutflow>,
    pub(super) water_balance: WaterBalance,
    // Cached steady-state sparse LU / multigrid / confined conductances.
    pub(super) cached_sym: Option<SymbolicLu>,
    pub(super) cached_lu_valid: bool,
    pub(super) cached_lu_s_coeff: f64,
    cached_mg: Option<MgCache>,
    pub(super) confined_c_ready: bool,
    pub(super) cached_mask_hash: u64,
    pub(super) k_dirty: bool,
    scratch: AquiferScratch,
}

impl Aquifer {
    /// Constructs a validated 2D aquifer from `config`.
    pub fn new(config: AquiferConfig) -> Result<Self, GroundwaterError> {
        if config.nx < 2 || config.ny < 1 {
            return Err(GroundwaterError::InvalidGridSize {
                nx: config.nx,
                ny: config.ny,
            });
        }
        check_positive("dx", config.dx)?;
        check_positive("dy", config.dy)?;
        check_positive("conductivity_m_s", config.conductivity_m_s)?;
        check_positive("storativity", config.storativity)?;
        check_finite("initial_head_m", config.initial_head_m)?;
        check_finite("base_elevation_m", config.base_elevation_m)?;
        if let AquiferMode::Confined { thickness_m } = config.mode {
            check_positive("thickness_m", thickness_m)?;
        }

        let n = config.nx * config.ny;
        Ok(Self {
            nx: config.nx,
            ny: config.ny,
            dx: config.dx,
            dy: config.dy,
            mode: config.mode,
            storativity: config.storativity,
            solver: config.solver,
            conductivity: vec![config.conductivity_m_s; n],
            base_elevation: vec![config.base_elevation_m; n],
            ground_surface: vec![None; n],
            fixed_head: vec![None; n],
            recharge: vec![0.0; n],
            wells: Vec::new(),
            head: vec![config.initial_head_m; n],
            active_springs: vec![false; n],
            spring_outflows: Vec::new(),
            water_balance: WaterBalance::default(),
            cached_sym: None,
            cached_lu_valid: false,
            cached_lu_s_coeff: 0.0,
            cached_mg: None,
            confined_c_ready: false,
            cached_mask_hash: 0,
            k_dirty: true,
            scratch: AquiferScratch::new(config.nx, config.ny),
        })
    }

    /// Number of columns (`nx`).
    #[inline]
    pub fn nx(&self) -> usize {
        self.nx
    }

    /// Number of rows (`ny`).
    #[inline]
    pub fn ny(&self) -> usize {
        self.ny
    }

    /// Cell width along `x` (m).
    #[inline]
    pub fn dx(&self) -> f64 {
        self.dx
    }

    /// Cell width along `y` (m).
    #[inline]
    pub fn dy(&self) -> f64 {
        self.dy
    }

    /// Total cell count (`nx * ny`).
    #[inline]
    pub fn cell_count(&self) -> usize {
        self.nx * self.ny
    }

    /// Aquifer mode (confined or unconfined).
    #[inline]
    pub fn mode(&self) -> AquiferMode {
        self.mode
    }

    /// Captures a deterministic snapshot of the aquifer state.
    pub fn snapshot(&self) -> AquiferSnapshot {
        AquiferSnapshot {
            nx: self.nx,
            ny: self.ny,
            dx: self.dx,
            dy: self.dy,
            mode: self.mode,
            storativity: self.storativity,
            solver: self.solver,
            conductivity: self.conductivity.clone(),
            base_elevation: self.base_elevation.clone(),
            ground_surface: self.ground_surface.clone(),
            fixed_head: self.fixed_head.clone(),
            recharge: self.recharge.clone(),
            wells: self.wells.clone(),
            head: self.head.clone(),
            active_springs: self.active_springs.clone(),
            spring_outflows: self.spring_outflows.clone(),
            water_balance: self.water_balance,
        }
    }

    /// Restores the aquifer from a previously captured snapshot.
    pub fn restore(&mut self, snap: &AquiferSnapshot) {
        let dims_changed = self.nx != snap.nx || self.ny != snap.ny;
        self.nx = snap.nx;
        self.ny = snap.ny;
        self.dx = snap.dx;
        self.dy = snap.dy;
        self.mode = snap.mode;
        self.storativity = snap.storativity;
        self.solver = snap.solver;
        self.conductivity = snap.conductivity.clone();
        self.base_elevation = snap.base_elevation.clone();
        self.ground_surface = snap.ground_surface.clone();
        self.fixed_head = snap.fixed_head.clone();
        self.recharge = snap.recharge.clone();
        self.wells = snap.wells.clone();
        self.head = snap.head.clone();
        self.active_springs = snap.active_springs.clone();
        self.spring_outflows = snap.spring_outflows.clone();
        self.water_balance = snap.water_balance;
        if dims_changed {
            self.scratch.resize(self.nx, self.ny);
            self.cached_mg = None;
            self.cached_sym = None;
        }
        self.invalidate_factorization();
    }

    #[inline]
    fn idx(&self, col: usize, row: usize) -> Result<usize, GroundwaterError> {
        if col < self.nx && row < self.ny {
            Ok(row * self.nx + col)
        } else {
            Err(GroundwaterError::OutOfBounds {
                col,
                row,
                nx: self.nx,
                ny: self.ny,
            })
        }
    }

    fn invalidate_factorization(&mut self) {
        self.k_dirty = true;
        self.confined_c_ready = false;
        self.cached_lu_valid = false;
        if let Some(mg) = &mut self.cached_mg {
            mg.invalidate();
        }
    }

    /// Sets hydraulic conductivity $K$ (m/s) at cell `(col, row)`.
    pub fn set_conductivity(
        &mut self,
        col: usize,
        row: usize,
        k_m_s: f64,
    ) -> Result<(), GroundwaterError> {
        check_positive("k_m_s", k_m_s)?;
        let i = self.idx(col, row)?;
        self.conductivity[i] = k_m_s;
        self.invalidate_factorization();
        Ok(())
    }

    /// Replaces the entire conductivity field (`nx * ny`, row-major).
    pub fn set_conductivity_field(&mut self, values: &[f64]) -> Result<(), GroundwaterError> {
        let n = self.cell_count();
        if values.len() != n {
            return Err(GroundwaterError::LengthMismatch {
                expected: n,
                got: values.len(),
            });
        }
        for &v in values {
            check_positive("conductivity", v)?;
        }
        self.conductivity.copy_from_slice(values);
        self.invalidate_factorization();
        Ok(())
    }

    /// Sets the aquifer base elevation $z_{\text{base}}$ (m) at cell `(col, row)`.
    pub fn set_base_elevation(
        &mut self,
        col: usize,
        row: usize,
        z_m: f64,
    ) -> Result<(), GroundwaterError> {
        check_finite("z_m", z_m)?;
        let i = self.idx(col, row)?;
        self.base_elevation[i] = z_m;
        Ok(())
    }

    /// Sets the ground-surface elevation $z_{\text{surf}}$ (m) at cell `(col, row)`
    /// for seepage-face spring detection (`None` disables seepage at that cell).
    pub fn set_ground_surface(
        &mut self,
        col: usize,
        row: usize,
        z_m: Option<f64>,
    ) -> Result<(), GroundwaterError> {
        if let Some(z) = z_m {
            check_finite("ground_surface", z)?;
        }
        let i = self.idx(col, row)?;
        self.ground_surface[i] = z_m;
        Ok(())
    }

    /// Sets a fixed-head (Dirichlet) boundary condition at cell `(col, row)`
    /// (`None` makes the cell free).
    pub fn set_fixed_head(
        &mut self,
        col: usize,
        row: usize,
        head_m: Option<f64>,
    ) -> Result<(), GroundwaterError> {
        if let Some(h) = head_m {
            check_finite("fixed_head", h)?;
        }
        let i = self.idx(col, row)?;
        if self.fixed_head[i].is_some() != head_m.is_some() {
            self.invalidate_factorization();
        }
        self.fixed_head[i] = head_m;
        if let Some(h) = head_m {
            self.head[i] = h;
        }
        Ok(())
    }

    /// Sets fixed head along the entire left (`col = 0`) column.
    pub fn set_left_head(&mut self, head_m: f64) -> Result<(), GroundwaterError> {
        check_finite("head_m", head_m)?;
        for row in 0..self.ny {
            self.set_fixed_head(0, row, Some(head_m))?;
        }
        Ok(())
    }

    /// Sets fixed head along the entire right (`col = nx - 1`) column.
    pub fn set_right_head(&mut self, head_m: f64) -> Result<(), GroundwaterError> {
        check_finite("head_m", head_m)?;
        let right = self.nx - 1;
        for row in 0..self.ny {
            self.set_fixed_head(right, row, Some(head_m))?;
        }
        Ok(())
    }

    /// Sets uniform areal recharge rate $R$ (m/s) across all cells.
    pub fn set_uniform_recharge(&mut self, recharge_m_s: f64) -> Result<(), GroundwaterError> {
        check_finite("recharge_m_s", recharge_m_s)?;
        self.recharge.fill(recharge_m_s);
        Ok(())
    }

    /// Sets areal recharge rate $R$ (m/s) at cell `(col, row)`.
    pub fn set_recharge(
        &mut self,
        col: usize,
        row: usize,
        recharge_m_s: f64,
    ) -> Result<(), GroundwaterError> {
        check_finite("recharge_m_s", recharge_m_s)?;
        let i = self.idx(col, row)?;
        self.recharge[i] = recharge_m_s;
        Ok(())
    }

    /// Adds a pumping or injection well, returning its [`WellId`].
    pub fn add_well(&mut self, well: Well) -> Result<WellId, GroundwaterError> {
        let _ = self.idx(well.col, well.row)?;
        let id = WellId(self.wells.len());
        self.wells.push(well);
        Ok(id)
    }

    /// Returns the well with identifier `id`, if it exists.
    pub fn well(&self, id: WellId) -> Option<&Well> {
        self.wells.get(id.index())
    }

    /// Updates the pumping rate of well `id` ($\text{m}^3/\text{s}$).
    pub fn set_well_rate(&mut self, id: WellId, rate_m3_s: f64) -> Result<(), GroundwaterError> {
        check_finite("rate_m3_s", rate_m3_s)?;
        let well = self
            .wells
            .get_mut(id.index())
            .ok_or(GroundwaterError::InvalidParameter {
                name: "well_id",
                value: id.index() as f64,
            })?;
        well.rate_m3_s = rate_m3_s;
        Ok(())
    }

    /// Removes all wells from the aquifer.
    pub fn clear_wells(&mut self) {
        self.wells.clear();
    }

    /// Read-only view of all configured wells.
    pub fn wells(&self) -> &[Well] {
        &self.wells
    }

    /// Hydraulic head slice (`nx * ny`, row-major, m).
    pub fn heads(&self) -> &[f64] {
        &self.head
    }

    /// Hydraulic conductivity slice (`nx * ny`, row-major, m/s).
    pub fn conductivities(&self) -> &[f64] {
        &self.conductivity
    }

    /// Hydraulic head at cell `(col, row)` (m), or `None` if out of bounds.
    pub fn head_at(&self, col: usize, row: usize) -> Option<f64> {
        (col < self.nx && row < self.ny).then(|| self.head[row * self.nx + col])
    }

    /// Water-table elevation at `(col, row)` (m): equal to head in unconfined
    /// aquifers, capped by ground surface where specified.
    pub fn water_table_at(&self, col: usize, row: usize) -> Option<f64> {
        if col >= self.nx || row >= self.ny {
            return None;
        }
        let i = row * self.nx + col;
        let h = self.head[i];
        Some(match self.ground_surface[i] {
            Some(z) => h.min(z),
            None => h,
        })
    }

    /// Active seepage-face spring outflows from the latest solve.
    pub fn spring_outflows(&self) -> &[SpringOutflow] {
        &self.spring_outflows
    }

    /// Total volumetric spring discharge across all active seepage faces ($\text{m}^3/\text{s}$).
    pub fn total_spring_discharge(&self) -> f64 {
        self.spring_outflows.iter().map(|s| s.discharge_m3_s).sum()
    }

    /// Steady-state water balance computed by the latest solve.
    pub fn water_balance(&self) -> WaterBalance {
        self.water_balance
    }

    /// Horizontal Darcy specific discharge $q_x = -K_{i+1/2} (h_{i+1,j} - h_{i,j}) / \Delta x$
    /// (m/s) across the eastern face of cell `(col, row)`.
    pub fn darcy_flux_x(&self, col: usize, row: usize) -> Option<f64> {
        if col + 1 >= self.nx || row >= self.ny {
            return None;
        }
        let a = row * self.nx + col;
        let b = a + 1;
        let k_face = harmonic_mean(self.conductivity[a], self.conductivity[b]);
        Some(-k_face * (self.head[b] - self.head[a]) / self.dx)
    }

    /// Vertical (`y`) Darcy specific discharge $q_y = -K_{j+1/2} (h_{i,j+1} - h_{i,j}) / \Delta y$
    /// (m/s) across the northern face of cell `(col, row)`.
    pub fn darcy_flux_y(&self, col: usize, row: usize) -> Option<f64> {
        if col >= self.nx || row + 1 >= self.ny {
            return None;
        }
        let a = row * self.nx + col;
        let b = a + self.nx;
        let k_face = harmonic_mean(self.conductivity[a], self.conductivity[b]);
        Some(-k_face * (self.head[b] - self.head[a]) / self.dy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `WellId` preserves its zero-based index and `Aquifer::well` /
    /// `set_well_rate` look up live wells while rejecting out-of-bounds IDs.
    #[test]
    fn typed_well_id_getters_and_rate_updates_check_bounds() {
        let cfg = AquiferConfig::new(
            5,
            5,
            10.0,
            AquiferMode::Confined { thickness_m: 10.0 },
            1e-4,
        );
        let mut aq = Aquifer::new(cfg).expect("aquifer");
        let w = Well::new(2, 2, -0.01, 0.1).expect("well");
        let id = aq.add_well(w).expect("add well");
        assert_eq!(id, WellId(0));
        assert_eq!(id.index(), 0);
        assert_eq!(aq.well(id).expect("live well").rate_m3_s, -0.01);
        assert!(aq.well(WellId(9)).is_none());

        aq.set_well_rate(id, -0.02).expect("update rate");
        assert_eq!(aq.well(id).expect("updated well").rate_m3_s, -0.02);
        assert!(aq.set_well_rate(WellId(9), -0.02).is_err());
    }
}
