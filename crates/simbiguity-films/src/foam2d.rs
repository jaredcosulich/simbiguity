//! 2D soap-foam coarsening under Plateau's 120° vertex law, circular-arc
//! Laplace pressures, gas diffusion (von Neumann's law
//! `dA/dt = (π/3) κ (n − 6)`), T1 neighbour swaps, and T2 cell disappearances.
//!
//! The foam lives on a periodic torus `[0, L) × [0, L)` so every cell is an
//! interior bubble with exact Euler characteristic `⟨n⟩ = 6` and no artificial
//! boundary walls.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;

use crate::error::{check_positive, FilmsError};
use crate::foam2d_types::{circular_lens_area, polygon_area_and_centroid, wrap_coord, wrap_delta};
pub use crate::foam2d_types::{
    von_neumann_rate, Foam2dInput, Foam2dParams, Foam2dSnapshot, Foam2dState, FoamCell, FoamEdge,
};
use crate::foam2d_voronoi::{build_periodic_voronoi, ceil_int_sqrt};

/// 2D periodic circular-arc vertex foam model implementing [`Simulation`] and
/// [`Snapshot`].
#[derive(Debug, Clone, PartialEq)]
pub struct Foam2d {
    pub(crate) params: Foam2dParams,
    pub(crate) state: Foam2dState,
    pub(crate) target_areas: Vec<f64>,
    pub(crate) initial_mean_area: f64,
}

impl Foam2d {
    /// Builds a seeded periodic Voronoi foam with `n_cells` bubbles (`>= 9`)
    /// in a square box of area `n_cells` (initial mean bubble area `1.0`),
    /// relaxed into 120° circular-arc Plateau equilibrium.
    pub fn voronoi(n_cells: usize, seed: u64) -> Result<Self, FilmsError> {
        Self::voronoi_with_params(n_cells, seed, Foam2dParams::default())
    }

    /// Builds a seeded periodic Voronoi foam with custom [`Foam2dParams`].
    pub fn voronoi_with_params(
        n_cells: usize,
        seed: u64,
        params: Foam2dParams,
    ) -> Result<Self, FilmsError> {
        params.validate()?;
        if n_cells < 9 {
            return Err(FilmsError::InvalidGeometry {
                name: "n_cells",
                value: n_cells,
            });
        }

        let box_size = float::sqrt(n_cells as f64);
        let mut rng = Rng::new(seed);

        let cols = ceil_int_sqrt(n_cells);
        let rows = n_cells.div_ceil(cols);
        let dx_cell = box_size / cols as f64;
        let dy_cell = box_size / rows as f64;
        let mut sites = Vec::with_capacity(n_cells);
        for idx in 0..n_cells {
            let gx = idx % cols;
            let gy = idx / cols;
            let jx = (rng.next_f64() - 0.5) * 0.72 * dx_cell;
            let jy = (rng.next_f64() - 0.5) * 0.72 * dy_cell;
            let eps_x = (rng.next_f64() - 0.5) * 1e-4 * dx_cell;
            let eps_y = (rng.next_f64() - 0.5) * 1e-4 * dy_cell;
            let x = wrap_coord((gx as f64 + 0.5) * dx_cell + jx + eps_x, box_size);
            let y = wrap_coord((gy as f64 + 0.5) * dy_cell + jy + eps_y, box_size);
            sites.push([x, y]);
        }

        let mut foam = build_periodic_voronoi(&sites, box_size, params)?;
        foam.relax_equilibrium(100);
        Ok(foam)
    }

    pub(crate) fn from_voronoi_state(params: Foam2dParams, state: Foam2dState) -> Self {
        let n = state.cells.len();
        let initial_mean_area = (state.box_size * state.box_size) / n.max(1) as f64;
        let mut foam = Self {
            params,
            state,
            target_areas: vec![0.0; n],
            initial_mean_area,
        };
        for cid in 0..n {
            let (area, centroid) = polygon_area_and_centroid(
                &foam.state.vertices,
                &foam.state.cells[cid].vertices,
                foam.state.box_size,
            );
            foam.target_areas[cid] = area;
            foam.state.cells[cid].area = area;
            foam.state.cells[cid].centroid = centroid;
        }
        foam
    }

    /// Active foam parameters.
    pub fn params(&self) -> &Foam2dParams {
        &self.params
    }

    /// Periodic square domain side length `L`.
    pub fn box_size(&self) -> f64 {
        self.state.box_size
    }

    /// All cells (check `cell.alive` for active bubbles).
    pub fn cells(&self) -> &[FoamCell] {
        &self.state.cells
    }

    /// All edges (check `edge.alive` for active soap films).
    pub fn edges(&self) -> &[FoamEdge] {
        &self.state.edges
    }

    /// All vertex positions `(x, y)` in `[0, L)²`.
    pub fn vertices(&self) -> &[[f64; 2]] {
        &self.state.vertices
    }

    /// Number of currently alive bubbles.
    pub fn alive_cell_count(&self) -> usize {
        self.state.cells.iter().filter(|c| c.alive).count()
    }

    /// Mean bubble area `⟨A⟩ = L² / N_alive`.
    pub fn mean_area(&self) -> f64 {
        let alive = self.alive_cell_count();
        if alive == 0 {
            return 0.0;
        }
        (self.state.box_size * self.state.box_size) / alive as f64
    }

    /// Cumulative T1 neighbour-swap events.
    pub fn t1_count(&self) -> u64 {
        self.state.t1_count
    }

    /// Cumulative T2 cell-disappearance events.
    pub fn t2_count(&self) -> u64 {
        self.state.t2_count
    }

    /// Advances the foam by `dt` via gas diffusion across circular-arc films,
    /// T1/T2 topological transitions, and 120° Plateau relaxation.
    pub fn try_step(&mut self, dt: Seconds) -> Result<(), FilmsError> {
        let dt_total = check_positive("dt", dt.get())?;
        if self.alive_cell_count() <= 4 {
            self.state.time_s += dt_total;
            self.state.steps += 1;
            return Ok(());
        }

        let max_dt = if self.params.kappa > 1e-12 {
            (0.03 * self.initial_mean_area / self.params.kappa).clamp(1e-4, 0.05)
        } else {
            dt_total
        };
        let n_sub = (float::floor(dt_total / max_dt) as usize + 1).clamp(1, 200);
        let dt_sub = dt_total / n_sub as f64;

        for _ in 0..n_sub {
            if self.alive_cell_count() <= 4 {
                break;
            }

            let kappa = self.params.kappa;
            if kappa > 0.0 {
                for e in &self.state.edges {
                    if !e.alive {
                        continue;
                    }
                    let flux = kappa * (2.0 * e.half_angle) * dt_sub;
                    self.target_areas[e.left] -= flux;
                    self.target_areas[e.right] += flux;
                }
            }

            let mut topology_changed = false;
            for _ in 0..8 {
                if self.alive_cell_count() <= 4 {
                    break;
                }
                if self.perform_t2_pass() {
                    topology_changed = true;
                    continue;
                }
                if self.perform_t1_pass() {
                    topology_changed = true;
                    continue;
                }
                break;
            }

            let iters = if topology_changed {
                self.params.relax_iters.max(20)
            } else {
                self.params.relax_iters
            };
            self.relax_equilibrium(iters);
        }

        self.state.time_s += dt_total;
        self.state.steps += 1;
        Ok(())
    }

    fn relax_equilibrium(&mut self, iters: usize) {
        let l = self.state.box_size;
        let n_verts = self.state.vertices.len();
        let mut forces = vec![[0.0_f64; 2]; n_verts];
        let mut min_chord_at_v = vec![f64::INFINITY; n_verts];

        for _ in 0..iters {
            self.solve_pressures(24);

            forces.fill([0.0, 0.0]);
            min_chord_at_v.fill(f64::INFINITY);

            for e in &self.state.edges {
                if !e.alive {
                    continue;
                }
                let p0 = self.state.vertices[e.v0];
                let p1 = self.state.vertices[e.v1];
                let dx = wrap_delta(p1[0] - p0[0], l);
                let dy = wrap_delta(p1[1] - p0[1], l);
                let s = float::sqrt(dx * dx + dy * dy);
                if s <= 1e-12 {
                    continue;
                }
                let ux = dx / s;
                let uy = dy / s;
                let (sa, ca) = float::sin_cos(e.half_angle);
                let t0x = ux * ca + uy * sa;
                let t0y = uy * ca - ux * sa;
                let t1x = -ux * ca + uy * sa;
                let t1y = -uy * ca - ux * sa;

                forces[e.v0][0] += t0x;
                forces[e.v0][1] += t0y;
                forces[e.v1][0] += t1x;
                forces[e.v1][1] += t1y;

                if s < min_chord_at_v[e.v0] {
                    min_chord_at_v[e.v0] = s;
                }
                if s < min_chord_at_v[e.v1] {
                    min_chord_at_v[e.v1] = s;
                }
            }

            for v in 0..n_verts {
                if !self.state.vertex_alive[v] {
                    continue;
                }
                let f = forces[v];
                let flen = float::sqrt(f[0] * f[0] + f[1] * f[1]);
                if flen <= 1e-14 {
                    continue;
                }
                let local_s = if min_chord_at_v[v].is_finite() {
                    min_chord_at_v[v]
                } else {
                    0.1
                };
                let step = (0.16 * local_s).min(0.08 * self.state.box_size);
                let move_len = (step * flen).min(0.22 * local_s);
                let scale = move_len / flen;
                self.state.vertices[v][0] = wrap_coord(self.state.vertices[v][0] + f[0] * scale, l);
                self.state.vertices[v][1] = wrap_coord(self.state.vertices[v][1] + f[1] * scale, l);
            }
        }

        self.solve_pressures(80);
        self.sync_cell_observables();
    }

    fn solve_pressures(&mut self, sweeps: usize) {
        let l = self.state.box_size;
        let gamma = self.params.line_tension;
        let n_cells = self.state.cells.len();

        let mut poly_areas = vec![0.0_f64; n_cells];
        for (cid, cell) in self.state.cells.iter().enumerate() {
            if !cell.alive || cell.vertices.len() < 3 {
                continue;
            }
            poly_areas[cid] = polygon_area_and_centroid(&self.state.vertices, &cell.vertices, l).0;
        }

        let n_edges = self.state.edges.len();
        let mut chords = vec![0.0_f64; n_edges];
        for (eid, e) in self.state.edges.iter().enumerate() {
            if !e.alive {
                continue;
            }
            let p0 = self.state.vertices[e.v0];
            let p1 = self.state.vertices[e.v1];
            let dx = wrap_delta(p1[0] - p0[0], l);
            let dy = wrap_delta(p1[1] - p0[1], l);
            chords[eid] = float::sqrt(dx * dx + dy * dy);
        }

        for _ in 0..sweeps {
            for (eid, e) in self.state.edges.iter_mut().enumerate() {
                if !e.alive {
                    continue;
                }
                let dp = self.state.cells[e.left].pressure - self.state.cells[e.right].pressure;
                let k = dp / gamma;
                e.curvature = k;
                let arg = float::clamp_f64(0.5 * k * chords[eid], -0.94, 0.94);
                e.half_angle = float::asin(arg);
            }

            let mut sum_p = 0.0;
            let mut count_p = 0usize;
            let mut max_err = 0.0_f64;
            for (cid, &poly_area) in poly_areas.iter().enumerate() {
                if !self.state.cells[cid].alive {
                    continue;
                }
                let mut cur_area = poly_area;
                let mut diag = 0.0;
                for &eid in &self.state.cells[cid].edges {
                    let e = self.state.edges[eid];
                    if !e.alive {
                        continue;
                    }
                    let s = chords[eid];
                    let lens = circular_lens_area(s, e.half_angle);
                    if e.left == cid {
                        cur_area += lens;
                    } else {
                        cur_area -= lens;
                    }
                    let cos_a = float::cos(e.half_angle).max(0.25);
                    diag += (s * s * s) / (12.0 * gamma * cos_a);
                }
                if diag > 1e-12 {
                    let err = self.target_areas[cid] - cur_area;
                    max_err = max_err.max(float::abs(err));
                    self.state.cells[cid].pressure += 0.80 * (err / diag);
                }
                sum_p += self.state.cells[cid].pressure;
                count_p += 1;
            }
            if count_p > 0 {
                let mean_p = sum_p / count_p as f64;
                for cell in &mut self.state.cells {
                    if cell.alive {
                        cell.pressure -= mean_p;
                    }
                }
            }
            if max_err < 1e-11 {
                break;
            }
        }

        for (eid, e) in self.state.edges.iter_mut().enumerate() {
            if !e.alive {
                continue;
            }
            let dp = self.state.cells[e.left].pressure - self.state.cells[e.right].pressure;
            let k = dp / gamma;
            e.curvature = k;
            let arg = float::clamp_f64(0.5 * k * chords[eid], -0.94, 0.94);
            e.half_angle = float::asin(arg);
        }
    }

    fn sync_cell_observables(&mut self) {
        let l = self.state.box_size;
        let n_cells = self.state.cells.len();
        for cid in 0..n_cells {
            if !self.state.cells[cid].alive {
                continue;
            }
            let (poly_area, centroid) =
                polygon_area_and_centroid(&self.state.vertices, &self.state.cells[cid].vertices, l);
            let mut lens_sum = 0.0;
            for &eid in &self.state.cells[cid].edges {
                let e = self.state.edges[eid];
                if !e.alive {
                    continue;
                }
                let p0 = self.state.vertices[e.v0];
                let p1 = self.state.vertices[e.v1];
                let dx = wrap_delta(p1[0] - p0[0], l);
                let dy = wrap_delta(p1[1] - p0[1], l);
                let s = float::sqrt(dx * dx + dy * dy);
                let lens = circular_lens_area(s, e.half_angle);
                if e.left == cid {
                    lens_sum += lens;
                } else {
                    lens_sum -= lens;
                }
            }
            self.state.cells[cid].sides = self.state.cells[cid].edges.len();
            self.state.cells[cid].area = (poly_area + lens_sum).max(0.0);
            self.state.cells[cid].centroid = centroid;
        }
    }

    /// Deterministic 64-bit FNV-1a fingerprint of the 2D foam state.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |hash: &mut u64, word: u64| {
            for b in word.to_le_bytes() {
                *hash ^= u64::from(b);
                *hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        };
        mix(&mut h, self.state.time_s.to_bits());
        mix(&mut h, self.state.steps);
        mix(&mut h, self.state.t1_count);
        mix(&mut h, self.state.t2_count);
        for c in &self.state.cells {
            mix(&mut h, u64::from(c.alive));
            mix(&mut h, c.sides as u64);
            mix(&mut h, c.area.to_bits());
            mix(&mut h, c.pressure.to_bits());
        }
        h
    }
}

impl Simulation for Foam2d {
    type State = Foam2dState;
    type Input = Foam2dInput;

    fn step(&mut self, dt: Seconds) {
        let _ = self.try_step(dt);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            Foam2dInput::SetKappa(k) if k.is_finite() && k >= 0.0 => {
                self.params.kappa = k;
            }
            _ => {}
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for Foam2d {
    type Snapshot = Foam2dSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        Foam2dSnapshot {
            params: self.params,
            state: self.state.clone(),
            target_areas: self.target_areas.clone(),
            initial_mean_area: self.initial_mean_area,
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        self.params = snapshot.params;
        self.state = snapshot.state.clone();
        self.target_areas = snapshot.target_areas.clone();
        self.initial_mean_area = snapshot.initial_mean_area;
    }
}
