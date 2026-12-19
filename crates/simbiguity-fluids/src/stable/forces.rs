//! Stage 2 of a step: everything that pushes the air.
//!
//! Sources feed smoke, heat and motion in; buoyancy lifts warm air and
//! drags smoky air down; a steady body force drives a channel or a
//! draught; and vorticity confinement puts back the swirls that advection's
//! interpolation smooths away.

use alloc::vec::Vec;
use simbiguity_math::float;

use crate::grid::Grid;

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
    let r2 = radius * radius;
    for c in 0..grid.cell_count() {
        let ijk = grid.cell_ijk(c);
        if grid.is_solid(ijk) {
            continue;
        }
        let p = grid.cell_centre(ijk);
        let mut d2 = 0.0;
        for a in 0..3 {
            if grid.active(a) {
                d2 += (p[a] - centre[a]) * (p[a] - centre[a]);
            }
        }
        if d2 <= r2 {
            out.push(c);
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
            let d = self.grid.face_dims(1);
            for k in 0..d[2] {
                for j in 1..n[1] {
                    for i in 0..d[0] {
                        let below = self.grid.cell(i, j - 1, k);
                        let above = self.grid.cell(i, j, k);
                        let t =
                            0.5 * (self.state.temperature[below] + self.state.temperature[above]);
                        let s = 0.5 * (self.state.smoke[below] + self.state.smoke[above]);
                        let accel = p.gravity
                            * (p.thermal_expansion * (t - p.ambient_temperature)
                                - p.smoke_weight * s);
                        let f = self.grid.face(1, i, j, k);
                        self.state.u[1][f] += accel * dt;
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
    pub(super) fn confine_vorticity(&mut self, dt: f64) {
        let g = &self.grid;
        let n = g.dims();
        let h = g.spacing();
        let cells = g.cell_count();
        // Cell-centred velocity.
        for (c, value) in self.scratch.uc[..cells].iter_mut().enumerate() {
            let ijk = g.cell_ijk(c);
            for (a, comp) in value.iter_mut().enumerate() {
                let mut hi = ijk;
                hi[a] += 1;
                *comp = 0.5
                    * (self.state.u[a][g.face(a, ijk[0], ijk[1], ijk[2])]
                        + self.state.u[a][g.face(a, hi[0], hi[1], hi[2])]);
            }
        }
        // Central difference of component `comp` along axis `b` at `ijk`.
        let diff = |field: &dyn Fn(usize) -> f64, ijk: [usize; 3], b: usize| -> f64 {
            if !g.active(b) {
                return 0.0;
            }
            let mut lo = ijk;
            let mut hi = ijk;
            lo[b] = ijk[b].saturating_sub(1);
            hi[b] = (ijk[b] + 1).min(n[b] - 1);
            let span = (hi[b] - lo[b]) as f64 * h;
            if span == 0.0 {
                return 0.0;
            }
            (field(g.cell(hi[0], hi[1], hi[2])) - field(g.cell(lo[0], lo[1], lo[2]))) / span
        };
        let ucr = &self.scratch.uc;
        let comp = |a: usize| move |q: usize| ucr[q][a];
        for (c, w) in self.scratch.omega[..cells].iter_mut().enumerate() {
            let ijk = g.cell_ijk(c);
            w[0] = diff(&comp(2), ijk, 1) - diff(&comp(1), ijk, 2);
            w[1] = diff(&comp(0), ijk, 2) - diff(&comp(2), ijk, 0);
            w[2] = diff(&comp(1), ijk, 0) - diff(&comp(0), ijk, 1);
        }
        for (c, m) in self.scratch.mag[..cells].iter_mut().enumerate() {
            let w = self.scratch.omega[c];
            *m = float::sqrt(w[0] * w[0] + w[1] * w[1] + w[2] * w[2]);
        }
        let eps = self.params.vorticity;
        let mag = &self.scratch.mag;
        for (c, f) in self.scratch.force[..cells].iter_mut().enumerate() {
            let ijk = g.cell_ijk(c);
            if g.is_solid(ijk) {
                *f = [0.0; 3];
                continue;
            }
            let m = |q: usize| mag[q];
            let grad = [diff(&m, ijk, 0), diff(&m, ijk, 1), diff(&m, ijk, 2)];
            let len = float::sqrt(grad[0] * grad[0] + grad[1] * grad[1] + grad[2] * grad[2]);
            if len < 1e-12 {
                *f = [0.0; 3];
                continue;
            }
            let nv = [grad[0] / len, grad[1] / len, grad[2] / len];
            let w = self.scratch.omega[c];
            *f = [
                eps * h * (nv[1] * w[2] - nv[2] * w[1]),
                eps * h * (nv[2] * w[0] - nv[0] * w[2]),
                eps * h * (nv[0] * w[1] - nv[1] * w[0]),
            ];
        }
        // Spread each cell's force onto its faces.
        for a in 0..3 {
            if !g.active(a) {
                continue;
            }
            for (c, fc) in self.scratch.force[..cells].iter().enumerate() {
                let ijk = g.cell_ijk(c);
                for side in 0..2 {
                    let mut fi = ijk;
                    fi[a] += side;
                    let idx = g.face(a, fi[0], fi[1], fi[2]);
                    self.state.u[a][idx] += 0.5 * fc[a] * dt;
                }
            }
        }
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
