//! Stage 2 of a step: everything that pushes the air.
//!
//! Sources feed smoke, heat and motion in; buoyancy lifts warm air and
//! drags smoky air down; a steady body force drives a channel or a
//! draught; and vorticity confinement puts back the swirls that advection's
//! interpolation smooths away.

use alloc::vec::Vec;
use simbiguity_math::float;

use crate::grid::Grid;

use super::vorticity::{
    cell_centered_velocity, compute_confinement_force, compute_vorticity_and_mag,
    spread_force_to_faces,
};
use super::Fluid;

/// Collects fluid cells whose centres lie within `radius` of `centre` into
/// `out` without allocating once `out` has capacity. A region smaller than a
/// cell still reaches the cell `centre` is in so a tiny wick is not lost.
pub(super) fn collect_cells_within(
    grid: &Grid,
    centre: [f64; 3],
    radius: f64,
    out: &mut Vec<usize>,
) {
    out.clear();
    let n = grid.dims();
    let h = grid.spacing();
    let inv_h = 1.0 / h;
    let r2 = radius * radius;
    let solids = grid.solids();
    let active = [grid.active(0), grid.active(1), grid.active(2)];
    let mut lo = [0usize; 3];
    let mut hi = [0usize; 3];
    for a in 0..3 {
        if active[a] {
            let min_i = float::floor((centre[a] - radius) * inv_h - 0.5).max(0.0) as usize;
            let max_i = ((float::floor((centre[a] + radius) * inv_h - 0.5) + 1.0).max(0.0)
                as usize)
                .min(n[a] - 1);
            lo[a] = min_i.min(n[a] - 1);
            hi[a] = max_i;
        } else {
            lo[a] = 0;
            hi[a] = n[a] - 1;
        }
    }
    let [nx, ny, _nz] = n;
    for k in lo[2]..=hi[2] {
        let dz = if active[2] {
            let d = (k as f64 + 0.5) * h - centre[2];
            d * d
        } else {
            0.0
        };
        if dz > r2 {
            continue;
        }
        let k_off = k * ny;
        for j in lo[1]..=hi[1] {
            let dy = if active[1] {
                let d = (j as f64 + 0.5) * h - centre[1];
                d * d
            } else {
                0.0
            };
            let dyz = dy + dz;
            if dyz > r2 {
                continue;
            }
            let row = (k_off + j) * nx;
            for i in lo[0]..=hi[0] {
                let c = row + i;
                if solids[c] {
                    continue;
                }
                let dx = if active[0] {
                    let d = (i as f64 + 0.5) * h - centre[0];
                    d * d
                } else {
                    0.0
                };
                if dx + dyz <= r2 {
                    out.push(c);
                }
            }
        }
    }
    if out.is_empty() {
        if let Ok(ijk) = grid.cell_at(centre) {
            if !grid.is_solid(ijk) {
                out.push(grid.cell(ijk[0], ijk[1], ijk[2]));
            }
        }
    }
}

impl Fluid {
    /// The fluid cells whose centres are within `radius` of `centre`.
    #[cfg(test)]
    pub(super) fn cells_within(&self, centre: [f64; 3], radius: f64) -> Vec<usize> {
        let mut found = Vec::new();
        collect_cells_within(&self.grid, centre, radius, &mut found);
        found
    }

    pub(super) fn feed_emitters(&mut self, dt: f64) {
        for idx in 0..self.emitters.len() {
            let e = self.emitters[idx];
            // One random wobble per emitter per step, from the seeded RNG.
            let mut wobble = [0.0; 3];
            if e.jitter > 0.0 {
                for (a, w) in wobble.iter_mut().enumerate() {
                    let r = self.rng.range(-1.0, 1.0);
                    if a != 1 && self.grid.active(a) {
                        *w = r * e.jitter;
                    }
                }
            }
            collect_cells_within(
                &self.grid,
                e.centre,
                e.radius,
                &mut self.scratch.emitter_cells,
            );
            for &c in &self.scratch.emitter_cells {
                self.state.smoke[c] += e.smoke_rate * dt;
                self.state.temperature[c] = e.temperature;
            }
            // Blow: set the faces around the fed cells.
            for &c in &self.scratch.emitter_cells {
                let ijk = self.grid.cell_ijk(c);
                for a in 0..3 {
                    if !self.grid.active(a) {
                        continue;
                    }
                    for side in 0..2 {
                        let mut f = ijk;
                        f[a] += side;
                        let idx = self.grid.face(a, f[0], f[1], f[2]);
                        self.state.u[a][idx] = e.velocity[a] + wobble[a];
                    }
                }
            }
        }
    }

    /// Boussinesq buoyancy on the vertical faces: `g·(β·(T − T₀) − α·s)`,
    /// with temperature and smoke averaged from the two cells each face
    /// separates; plus any steady body force on every face.
    pub(super) fn add_buoyancy_and_body_force(&mut self, dt: f64) {
        let p = self.params;
        let n = self.grid.dims();
        let buoyant = p.gravity > 0.0 && (p.thermal_expansion > 0.0 || p.smoke_weight != 0.0);
        if buoyant {
            let [nx, ny, nz] = n;
            let fy_stride = ny + 1;
            let temp = &self.state.temperature;
            let smoke = &self.state.smoke;
            let uy = &mut self.state.u[1];
            #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
            if let Some(exec_arc) = self.executor.as_ref() {
                if exec_arc.threads() > 1 && nz > 1 {
                    let plane = fy_stride * nx;
                    let chunks = simbiguity_core::parallel::Chunks::for_len(nz, 4);
                    simbiguity_core::parallel::parallel_for_chunks_mut(
                        exec_arc.as_ref(),
                        uy,
                        &chunks,
                        plane,
                        nx * ny * nz,
                        |_, kr, dst| {
                            let base_k = kr.start;
                            for k in kr {
                                let c_k = k * ny;
                                let local_k = (k - base_k) * fy_stride;
                                for j in 1..ny {
                                    let row_below = (c_k + (j - 1)) * nx;
                                    let row_above = (c_k + j) * nx;
                                    let row_f = (local_k + j) * nx;
                                    for i in 0..nx {
                                        let below = row_below + i;
                                        let above = row_above + i;
                                        let t = 0.5 * (temp[below] + temp[above]);
                                        let s = 0.5 * (smoke[below] + smoke[above]);
                                        let accel = p.gravity
                                            * (p.thermal_expansion * (t - p.ambient_temperature)
                                                - p.smoke_weight * s);
                                        dst[row_f + i] += accel * dt;
                                    }
                                }
                            }
                        },
                    );
                    for a in 0..3 {
                        if p.body_force[a] != 0.0 && self.grid.active(a) {
                            for v in self.state.u[a].iter_mut() {
                                *v += p.body_force[a] * dt;
                            }
                        }
                    }
                    return;
                }
            }
            for k in 0..nz {
                let c_k = k * ny;
                let f_k = k * fy_stride;
                for j in 1..ny {
                    let row_below = (c_k + (j - 1)) * nx;
                    let row_above = (c_k + j) * nx;
                    let row_f = (f_k + j) * nx;
                    for i in 0..nx {
                        let below = row_below + i;
                        let above = row_above + i;
                        let t = 0.5 * (temp[below] + temp[above]);
                        let s = 0.5 * (smoke[below] + smoke[above]);
                        let accel = p.gravity
                            * (p.thermal_expansion * (t - p.ambient_temperature)
                                - p.smoke_weight * s);
                        uy[row_f + i] += accel * dt;
                    }
                }
            }
        }
        for a in 0..3 {
            if p.body_force[a] != 0.0 && self.grid.active(a) {
                for v in self.state.u[a].iter_mut() {
                    *v += p.body_force[a] * dt;
                }
            }
        }
    }

    /// Vorticity confinement (Fedkiw, Stam & Jensen, *Visual Simulation of
    /// Smoke*, SIGGRAPH 2001): find where the fluid spins (`ω = ∇×u`) and
    /// push it to spin a little harder, along `ε·h·(N × ω)` where `N`
    /// points toward stronger spin. It puts back small eddies that
    /// interpolation has blurred away.
    #[inline(never)]
    pub(super) fn confine_vorticity(&mut self, dt: f64) {
        let dims = self.grid.dims();
        let h = self.grid.spacing();
        #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
        let exec_arc = self.executor.clone();
        #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
        let exec: &dyn simbiguity_core::parallel::Executor = exec_arc
            .as_deref()
            .unwrap_or(&simbiguity_core::parallel::Serial);
        #[cfg(not(any(not(target_arch = "wasm32"), target_os = "wasi")))]
        let exec: &dyn simbiguity_core::parallel::Executor = &simbiguity_core::parallel::Serial;
        cell_centered_velocity(exec, dims, &self.state.u, &mut self.scratch.uc);
        compute_vorticity_and_mag(
            exec,
            dims,
            h,
            &self.scratch.uc,
            &mut self.scratch.omega,
            &mut self.scratch.mag,
        );
        compute_confinement_force(
            exec,
            &self.grid,
            self.params.vorticity,
            &self.scratch.mag,
            &self.scratch.omega,
            &mut self.scratch.force,
        );
        spread_force_to_faces(exec, dims, dt, &self.scratch.force, &mut self.state.u);
    }
}

#[cfg(test)]
mod tests {
    use crate::params::{Emitter, FluidParams};
    use crate::stable::Fluid;

    /// A still 2D box of 6 × 6 one-centimetre cells, stepped every 10 ms.
    fn box6() -> Fluid {
        Fluid::new(FluidParams::air(6, 6, 1, 0.01, 0.01)).expect("valid params")
    }

    /// A centre between cells still reaches exactly one cell: a tiny candle
    /// wick on a coarse grid must not vanish.
    #[test]
    fn a_tiny_region_still_reaches_its_own_cell() {
        let f = box6();
        let cells = f.cells_within([0.025, 0.025, 0.005], 0.0001);
        assert_eq!(cells, [f.grid.cell(2, 2, 0)]);
    }

    /// A radius of 1.1 cells around a cell centre takes that cell and its
    /// four side neighbours (diagonals are √2 ≈ 1.41 cells away): a plus
    /// sign of five cells.
    #[test]
    fn a_radius_takes_the_cells_within_it() {
        let f = box6();
        let cells = f.cells_within([0.025, 0.025, 0.005], 0.011);
        assert_eq!(cells.len(), 5);
    }

    /// Room-temperature, smoke-free air feels no buoyancy at all: the
    /// Boussinesq force is proportional to T − T₀.
    #[test]
    fn room_air_feels_no_buoyancy() {
        let mut f = box6();
        f.add_buoyancy_and_body_force(0.01);
        assert!(f.state.u[1].iter().all(|&v| v == 0.0));
    }

    /// Hand-computed Boussinesq lift: air 29.3 K above a 20 °C room is
    /// 29.3/293 = 10 % lighter, so it accelerates up at 0.1 × 9.81 =
    /// 0.981 m/s², gaining 0.00981 m/s in one 10 ms step.
    #[test]
    fn warm_air_gets_the_boussinesq_lift() {
        let mut f = box6();
        f.state.temperature.iter_mut().for_each(|t| *t = 49.3);
        f.add_buoyancy_and_body_force(0.01);
        let inner = f.grid.face(1, 2, 3, 0);
        assert!((f.state.u[1][inner] - 0.00981).abs() < 1e-12);
    }

    /// A steady body force of 2 m/s² for 0.5 s adds 1 m/s to every x face.
    #[test]
    fn a_body_force_speeds_every_face_up() {
        let mut p = FluidParams::air(4, 4, 1, 0.01, 0.01);
        p.body_force = [2.0, 0.0, 0.0];
        let mut f = Fluid::new(p).expect("valid params");
        f.add_buoyancy_and_body_force(0.5);
        assert!(f.state.u[0].iter().all(|&v| v == 1.0));
    }

    /// Flow with no spin has nothing to confine, so vorticity confinement
    /// leaves still air exactly still.
    #[test]
    fn still_air_has_no_vorticity_to_confine() {
        let mut p = FluidParams::air(6, 6, 1, 0.01, 0.01);
        p.vorticity = 2.0;
        let mut f = Fluid::new(p).expect("valid params");
        f.confine_vorticity(0.01);
        assert!(f.state.u.iter().flatten().all(|&v| v == 0.0));
    }

    /// An emitter running for one 10 ms step at 50 units/s adds 0.5 units of
    /// smoke to its cell and holds it at the emitter's temperature.
    #[test]
    fn an_emitter_feeds_smoke_and_heat() {
        let mut f = box6();
        f.emitters.push(Emitter {
            centre: [0.025, 0.015, 0.005],
            radius: 0.001,
            smoke_rate: 50.0,
            temperature: 200.0,
            velocity: [0.0, 0.3, 0.0],
            jitter: 0.0,
        });
        f.feed_emitters(0.01);
        let c = f.grid.cell(2, 1, 0);
        assert_eq!(f.state.smoke[c], 0.5);
        assert_eq!(f.state.temperature[c], 200.0);
        assert_eq!(f.state.u[1][f.grid.face(1, 2, 2, 0)], 0.3);
    }
}
