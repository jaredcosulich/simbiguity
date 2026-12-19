//! Fracture network hydraulic solver and analytical two-regime calcium
//! transport along parallel-plate limestone fractures.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float;
use simbiguity_math::sparse::{SparseLu, SparseLuScratch, SparseMatrix, SymbolicLu};

use crate::dissolution::DissolutionKinetics;
use crate::error::GroundwaterError;

use super::types::{FractureEdge, GRAVITY_M_S2, WATER_DENSITY_KG_M3};
use super::KarstNetwork;

/// Reusable scratch storage for allocation-free karst hydraulic and transport steps.
#[derive(Debug, Clone)]
pub(super) struct KarstScratch {
    mat: SparseMatrix,
    rhs: Vec<f64>,
    lu: SparseLu,
    lu_scratch: SparseLuScratch,
    order: Vec<usize>,
    in_flux_ca: Vec<f64>,
    in_q: Vec<f64>,
}

impl KarstScratch {
    pub(super) fn new(n: usize) -> Self {
        let factor_cap = (n.saturating_mul(n) / 2).min(n.saturating_mul(64));
        Self {
            mat: SparseMatrix::new(n, n),
            rhs: vec![0.0; n],
            lu: SparseLu::with_capacity(n, factor_cap),
            lu_scratch: SparseLuScratch::new(n),
            order: (0..n).collect(),
            in_flux_ca: vec![0.0; n],
            in_q: vec![0.0; n],
        }
    }

    pub(super) fn resize(&mut self, n: usize) {
        self.mat.reset(n, n);
        self.rhs.resize(n, 0.0);
        self.order.resize(n, 0);
        self.in_flux_ca.resize(n, 0.0);
        self.in_q.resize(n, 0.0);
    }
}

impl KarstNetwork {
    fn edge_conductance(&self, e: &FractureEdge) -> f64 {
        let a3 = e.aperture_m * e.aperture_m * e.aperture_m;
        e.width_m * a3 * WATER_DENSITY_KG_M3 * GRAVITY_M_S2
            / (12.0 * self.config.viscosity_pa_s * e.length_m)
    }

    pub(super) fn solve_hydraulics(&mut self) -> Result<(), GroundwaterError> {
        let nx = self.config.nx;
        let ny = self.config.ny;
        let n = nx * ny;
        self.scratch.mat.reset(n, n);
        self.scratch.rhs.fill(0.0);

        let spring_outlet_row = self.config.spring_outlet_row;
        let is_outlet = |c: usize, r: usize| -> bool {
            c == nx - 1
                && match spring_outlet_row {
                    Some(sr) => r == sr.min(ny - 1),
                    None => true,
                }
        };

        for r in 0..ny {
            for c in 0..nx {
                let i = r * nx + c;
                if is_outlet(c, r) {
                    self.scratch.mat.add(i, i, 1.0);
                    self.scratch.rhs[i] = self.config.outlet_head_m;
                } else if c == 0 && self.config.inlet_catchment_conductance.is_none() {
                    self.scratch.mat.add(i, i, 1.0);
                    self.scratch.rhs[i] = self.config.inlet_head_m;
                } else {
                    let mut diag = 0.0;
                    for &eid in &self.adj[i] {
                        let e = &self.edges[eid];
                        let other = if e.a == i { e.b } else { e.a };
                        let g = self.edge_conductance(e);
                        diag += g;
                        self.scratch.mat.add(i, other, -g);
                    }
                    if c == 0 {
                        if let Some(g_in) = self.config.inlet_catchment_conductance {
                            diag += g_in;
                            self.scratch.rhs[i] = g_in * self.config.inlet_head_m;
                        }
                    }
                    self.scratch.mat.add(i, i, diag.max(1e-30));
                }
            }
        }

        if self.cached_sym.is_none() {
            self.cached_sym = Some(SymbolicLu::new(&self.scratch.mat));
        }
        let Some(sym) = self.cached_sym.as_ref() else {
            return Err(GroundwaterError::SingularSystem);
        };
        self.scratch
            .lu
            .factor_into(sym, &self.scratch.mat, &mut self.scratch.lu_scratch)
            .map_err(|_| GroundwaterError::SingularSystem)?;
        self.scratch
            .lu
            .solve_into(
                &self.scratch.rhs,
                &mut self.node_heads,
                &mut self.scratch.lu_scratch,
            )
            .map_err(|_| GroundwaterError::SingularSystem)?;

        let mut outlet_q = 0.0;
        for e in &mut self.edges {
            let g = {
                let a3 = e.aperture_m * e.aperture_m * e.aperture_m;
                e.width_m * a3 * WATER_DENSITY_KG_M3 * GRAVITY_M_S2
                    / (12.0 * self.config.viscosity_pa_s * e.length_m)
            };
            let q = g * (self.node_heads[e.a] - self.node_heads[e.b]);
            e.discharge_m3_s = q;
            let a_out = is_outlet(e.a % nx, e.a / nx);
            let b_out = is_outlet(e.b % nx, e.b / nx);
            if b_out && !a_out {
                outlet_q += q;
            } else if a_out && !b_out {
                outlet_q -= q;
            }
        }
        self.outlet_discharge = outlet_q.max(0.0);
        Ok(())
    }

    /// Propagates calcium in topological order of descending head and computes
    /// exact analytical mean dissolution flux on every fracture segment.
    pub(super) fn transport_and_dissolution(&mut self) {
        let nx = self.config.nx;
        let n = nx * self.config.ny;
        let c_eq = self.c_eq_mol_m3;
        let c_inlet = self.config.inlet_saturation * c_eq;

        // Sort nodes strictly by descending head (tie-break by index for determinism)
        // in place using unstable sort to avoid heap allocation.
        for (idx, slot) in self.scratch.order[..n].iter_mut().enumerate() {
            *slot = idx;
        }
        let node_heads = &self.node_heads;
        self.scratch.order[..n].sort_unstable_by(|&i, &j| {
            node_heads[j]
                .total_cmp(&node_heads[i])
                .then_with(|| i.cmp(&j))
        });

        self.scratch.in_flux_ca[..n].fill(0.0);
        self.scratch.in_q[..n].fill(0.0);
        self.node_ca_mol_m3.fill(c_inlet);

        for ord_idx in 0..n {
            let u = self.scratch.order[ord_idx];
            let col = u % nx;
            let c_u = if col == 0 {
                c_inlet
            } else if self.scratch.in_q[u] > 1e-30 {
                (self.scratch.in_flux_ca[u] / self.scratch.in_q[u]).clamp(0.0, c_eq)
            } else {
                c_eq
            };
            self.node_ca_mol_m3[u] = c_u;

            for &eid in &self.adj[u] {
                let e = &mut self.edges[eid];
                let (is_upstream, v, q_pos) = if e.a == u && e.discharge_m3_s > 0.0 {
                    (true, e.b, e.discharge_m3_s)
                } else if e.b == u && e.discharge_m3_s < 0.0 {
                    (true, e.a, -e.discharge_m3_s)
                } else {
                    (false, u, 0.0)
                };
                if !is_upstream {
                    continue;
                }
                let (c_out, mean_flux) = integrate_segment_dissolution(
                    c_u,
                    c_eq,
                    q_pos,
                    e.width_m,
                    e.length_m,
                    &self.config.kinetics,
                );
                e.dissolution_flux = mean_flux;
                self.scratch.in_q[v] += q_pos;
                self.scratch.in_flux_ca[v] += q_pos * c_out;
            }
        }
    }
}

/// Analytically integrates the two-regime Dreybrodt–Palmer dissolution ODE
/// along a parallel-plate fracture of length `length_m` and width `width_m`
/// carrying discharge `q_m3_s` (entering at `c_in`, equilibrium `c_eq`).
///
/// Returns `(c_out, mean_flux_mol_m2_s)`.
fn integrate_segment_dissolution(
    c_in: f64,
    c_eq: f64,
    q_m3_s: f64,
    width_m: f64,
    length_m: f64,
    kin: &DissolutionKinetics,
) -> (f64, f64) {
    if c_eq <= 0.0 || c_in >= c_eq || q_m3_s <= 1e-30 {
        return (c_eq.max(c_in), 0.0);
    }
    let area = 2.0 * width_m * length_m;
    let k1 = kin.k1 * kin.rate_scale;
    let kn = kin.kn * kin.rate_scale;
    let fs = kin.switch_fraction;

    let mut u = (1.0 - c_in / c_eq).clamp(0.0, 1.0);
    let u_switch = 1.0 - fs;
    let mut s_rem = length_m;

    // 1) Linear regime while u > u_switch (c < fs * c_eq).
    if u > u_switch && k1 > 0.0 {
        let lam1 = 2.0 * width_m * k1 / (q_m3_s * c_eq);
        let s_to_switch = float::ln(u / u_switch) / lam1;
        if s_to_switch >= s_rem {
            u *= float::exp(-lam1 * s_rem);
            s_rem = 0.0;
        } else {
            u = u_switch;
            s_rem -= s_to_switch;
        }
    }

    // 2) Fourth-order regime for remaining length: du/ds = -lam_n * u^4.
    if s_rem > 0.0 && u > 0.0 && kn > 0.0 {
        let lam_n = 2.0 * width_m * kn / (q_m3_s * c_eq);
        let inv_u3 = 1.0 / (u * u * u) + 3.0 * lam_n * s_rem;
        u = float::powf(inv_u3, -1.0 / 3.0);
    }

    let c_out = (c_eq * (1.0 - u)).clamp(c_in, c_eq);
    let mean_flux = q_m3_s * (c_out - c_in) / area;
    (c_out, mean_flux)
}
