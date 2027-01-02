//! Velocity initialization and deferred [`FluidInput`] application for
//! [`super::Fluid`].

use crate::advect::{face_position, falloff};
use crate::params::FluidInput;

use super::{forces, Fluid};

impl Fluid {
    /// Sets every active velocity face from `velocity(pos) -> [vx, vy, vz]`,
    /// evaluated at each face's world position (metres), then re-imposes
    /// boundary conditions so walls, solids, inflows and periodic faces stay
    /// consistent.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn set_velocity_field(&mut self, mut velocity: impl FnMut([f64; 3]) -> [f64; 3]) {
        for a in 0..3 {
            if !self.grid.active(a) {
                continue;
            }
            let d = self.grid.face_dims(a);
            let count = d[0] * d[1] * d[2];
            for f in 0..count {
                let p = face_position(&self.grid, a, self.grid.face_ijk(a, f));
                self.state.u[a][f] = velocity(p)[a];
            }
            self.grid.impose(a, &mut self.state.u[a]);
        }
    }

    /// Sets every fluid cell's temperature (°C) from `temperature(pos)`,
    /// evaluated at each cell's world centre (metres), keeping solid cells at
    /// [`crate::params::FluidParams::ambient_temperature`].
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn set_temperature_field(&mut self, mut temperature: impl FnMut([f64; 3]) -> f64) {
        let ambient = self.params.ambient_temperature;
        let solids = self.grid.solids();
        for (c, (dst, &is_solid)) in self.state.temperature.iter_mut().zip(solids).enumerate() {
            *dst = if is_solid {
                ambient
            } else {
                temperature(self.grid.cell_centre(self.grid.cell_ijk(c)))
            };
        }
    }

    pub(super) fn apply_now(&mut self, input: FluidInput) {
        match input {
            FluidInput::Push {
                centre,
                radius,
                velocity,
            } => self.apply_push(centre, radius, velocity),
            FluidInput::Inject {
                centre,
                radius,
                smoke,
                temperature,
            } => {
                forces::collect_cells_within(
                    &self.grid,
                    centre,
                    radius,
                    &mut self.scratch.emitter_cells,
                );
                for &c in &self.scratch.emitter_cells {
                    self.state.smoke[c] += smoke;
                    if let Some(t) = temperature {
                        self.state.temperature[c] = t;
                    }
                }
            }
            FluidInput::AddEmitter(e) => self.emitters.push(e),
            FluidInput::ClearEmitters => self.emitters.clear(),
            FluidInput::Calm => self.apply_calm(),
        }
    }

    fn apply_push(&mut self, centre: [f64; 3], radius: f64, velocity: [f64; 3]) {
        if radius.is_nan() || radius <= 0.0 {
            return;
        }
        for (a, target) in velocity.iter().enumerate() {
            if !self.grid.active(a) {
                continue;
            }
            let d = self.grid.face_dims(a);
            for f in 0..d[0] * d[1] * d[2] {
                let p = face_position(&self.grid, a, self.grid.face_ijk(a, f));
                let w = falloff(p, centre, radius);
                if w > 0.0 {
                    let v = &mut self.state.u[a][f];
                    *v += (target - *v) * w;
                }
            }
            self.grid.impose(a, &mut self.state.u[a]);
        }
    }

    fn apply_calm(&mut self) {
        self.emitters.clear();
        for field in &mut self.state.u {
            field.iter_mut().for_each(|v| *v = 0.0);
        }
        for (a, field) in self.state.u.iter_mut().enumerate() {
            self.grid.impose(a, field);
        }
        self.state.smoke.iter_mut().for_each(|s| *s = 0.0);
        let ambient = self.params.ambient_temperature;
        self.state.temperature.iter_mut().for_each(|t| *t = ambient);
        self.state.pressure.iter_mut().for_each(|p| *p = 0.0);
    }
}

#[cfg(test)]
mod tests {
    use core::f64::consts::PI;

    use crate::grid::Boundary;
    use crate::params::FluidParams;
    use crate::stable::Fluid;

    /// `set_velocity_field` evaluates the callback at every staggered face
    /// position and re-imposes boundary conditions: walls stay zero while
    /// interior faces carry the requested field.
    #[test]
    fn set_velocity_field_populates_faces_and_respects_walls() {
        let mut f = Fluid::new(FluidParams::air(6, 6, 1, 0.25, 0.01)).expect("valid fluid");
        f.set_velocity_field(|[x, y, _]| [x + 1.0, y + 2.0, 9.0]);
        let g = f.grid();
        // Closed box: boundary normal faces must be zeroed by impose().
        for j in 0..6 {
            assert_eq!(f.fields().u[0][g.face(0, 0, j, 0)], 0.0);
            assert_eq!(f.fields().u[0][g.face(0, 6, j, 0)], 0.0);
        }
        // Interior x-face (2, 3, 0) sits at x = 0.5 -> u = 1.5.
        assert!((f.fields().u[0][g.face(0, 2, 3, 0)] - 1.5).abs() < 1e-12);
        // Interior y-face (2, 3, 0) sits at y = 0.75 -> v = 2.75.
        assert!((f.fields().u[1][g.face(1, 2, 3, 0)] - 2.75).abs() < 1e-12);
        // Inactive z-axis stays zero in 2D.
        assert!(f.fields().u[2].iter().all(|&v| v == 0.0));
    }

    /// `set_temperature_field` evaluates the callback at every fluid cell's
    /// world centre and keeps solid cells pinned to `ambient_temperature`.
    #[test]
    fn set_temperature_field_populates_cells_and_keeps_solids_at_ambient() {
        let mut p = FluidParams::air(6, 5, 1, 0.25, 0.01);
        p.ambient_temperature = 18.5;
        let mut f = Fluid::new(p).expect("valid fluid");
        f.set_solid([2, 3, 0], true).expect("solid cell in bounds");
        f.set_solid([4, 1, 0], true).expect("solid cell in bounds");

        // First set an initial non-ambient field to ensure overwrite works.
        f.set_temperature_field(|_| 99.0);
        assert_eq!(f.fields().temperature[f.grid().cell(2, 3, 0)], 18.5);
        assert_eq!(f.fields().temperature[f.grid().cell(0, 0, 0)], 99.0);

        // Now set a spatially varying field depending on cell-centre (x, y).
        f.set_temperature_field(|[x, y, _]| 10.0 + 4.0 * x + 20.0 * y);
        let g = f.grid();
        for j in 0..5 {
            for i in 0..6 {
                let c = g.cell(i, j, 0);
                let got = f.fields().temperature[c];
                if g.is_solid([i, j, 0]) {
                    assert_eq!(got, 18.5, "solid cell ({i},{j}) must stay at ambient");
                } else {
                    let [cx, cy, _] = g.cell_centre([i, j, 0]);
                    let expected = 10.0 + 4.0 * cx + 20.0 * cy;
                    assert!(
                        (got - expected).abs() < 1e-12,
                        "cell ({i},{j}): got {got}, expected {expected}"
                    );
                }
            }
        }
    }

    /// Setting a divergence-free Taylor–Green field on a periodic MAC grid
    /// via `set_velocity_field` gives exact discrete incompressibility
    /// (`max_divergence < 1e-13`) and matching periodic seam faces.
    #[test]
    fn set_velocity_field_initializes_periodic_taylor_green_divergence_free() {
        let n = 16;
        let mut p = FluidParams::air(n, n, 1, 1.0 / n as f64, 0.01);
        p.boundaries.x = [Boundary::Periodic; 2];
        p.boundaries.y = [Boundary::Periodic; 2];
        let mut f = Fluid::new(p).expect("valid periodic fluid");
        let k = 2.0 * PI;
        f.set_velocity_field(|[x, y, _]| {
            [
                (k * x).sin() * (k * y).cos(),
                -(k * x).cos() * (k * y).sin(),
                0.0,
            ]
        });
        assert!(
            f.max_divergence() < 1e-13,
            "expected zero discrete divergence, got {}",
            f.max_divergence()
        );
        let g = f.grid();
        for j in 0..n {
            assert_eq!(
                f.fields().u[0][g.face(0, 0, j, 0)],
                f.fields().u[0][g.face(0, n, j, 0)]
            );
        }
    }
}
