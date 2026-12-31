//! Box boundary conditions, validation, and per-face classification for [`Grid`].

use alloc::vec::Vec;

use crate::error::FluidError;

use super::Grid;

/// What happens at one side of the box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Boundary {
    /// A solid wall: no flow through it, and (for viscous flow) none along
    /// it either: the fluid sticks to it ("no slip").
    Wall,
    /// Open to still air at zero pressure: fluid may leave or enter freely,
    /// like the top of a chimney or an open doorway.
    Open,
    /// Air blown in at this speed (m/s), straight into the box: a fan or a
    /// draught through a window. Otherwise behaves like a wall.
    Inflow(f64),
    /// Wraps around to the opposite side, as if the box repeated forever
    /// along this axis. Both sides of an axis must be periodic together.
    Periodic,
    /// A solid wall moving tangentially at velocity `[u, v, w]` (m/s): no
    /// flow passes through it (the component normal to the wall must be
    /// zero), while viscous diffusion drags adjacent fluid toward the wall's
    /// tangential velocity.
    Sliding([f64; 3]),
}

/// The six sides of the box, as `[low, high]` pairs per axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Boundaries {
    /// The x = 0 and x = width sides.
    pub x: [Boundary; 2],
    /// The y = 0 (floor) and y = height (ceiling) sides.
    pub y: [Boundary; 2],
    /// The z = 0 and z = depth sides.
    pub z: [Boundary; 2],
}

impl Boundaries {
    /// A closed box: walls on every side.
    pub const fn closed() -> Boundaries {
        Boundaries {
            x: [Boundary::Wall; 2],
            y: [Boundary::Wall; 2],
            z: [Boundary::Wall; 2],
        }
    }

    /// The pair for axis `a` (0 = x, 1 = y, 2 = z).
    pub fn axis(&self, a: usize) -> [Boundary; 2] {
        match a {
            0 => self.x,
            1 => self.y,
            _ => self.z,
        }
    }

    /// Validates per-side boundary velocities: every [`Boundary::Inflow`] speed
    /// and [`Boundary::Sliding`] velocity must be finite, and the component of
    /// a sliding wall normal to its side must be zero.
    pub fn validate(&self) -> Result<(), FluidError> {
        for a in 0..3 {
            for side in self.axis(a) {
                match side {
                    Boundary::Inflow(s) if !s.is_finite() => {
                        return Err(FluidError::InvalidParameter("inflow speed"));
                    }
                    Boundary::Sliding(v) => {
                        if !v.iter().all(|c| c.is_finite()) {
                            return Err(FluidError::InvalidParameter("sliding wall velocity"));
                        }
                        if v[a] != 0.0 {
                            return Err(FluidError::InvalidParameter(
                                "sliding wall normal velocity must be zero",
                            ));
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }
}

/// A face's velocity is either solved for, or held at a known value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Face {
    /// The solver moves it.
    Free,
    /// Held at this value (m/s): zero at a wall or beside a solid cell, the
    /// blowing speed at an inflow.
    Fixed(f64),
}

impl Grid {
    /// The faces of component `a` that the solver does not move are reset
    /// to their fixed values in `field`.
    pub fn impose(&self, a: usize, field: &mut [f64]) {
        for (value, kind) in field.iter_mut().zip(&self.faces[a]) {
            if let Face::Fixed(v) = kind {
                *value = *v;
            }
        }
        if self.periodic(a) {
            // The last face along a periodic axis is the first one again.
            let d = self.face_dims(a);
            for k in 0..d[2] {
                for j in 0..d[1] {
                    for i in 0..d[0] {
                        let ijk = [i, j, k];
                        if ijk[a] == self.n[a] {
                            let mut first = ijk;
                            first[a] = 0;
                            field[self.face(a, i, j, k)] =
                                field[self.face(a, first[0], first[1], first[2])];
                        }
                    }
                }
            }
        }
    }

    /// Decides, for every face, whether the solver moves it.
    pub(super) fn classify_faces(&mut self) {
        for a in 0..3 {
            let d = self.face_dims(a);
            let mut kinds = Vec::with_capacity(d[0] * d[1] * d[2]);
            for k in 0..d[2] {
                for j in 0..d[1] {
                    for i in 0..d[0] {
                        kinds.push(self.classify(a, [i, j, k]));
                    }
                }
            }
            self.faces[a] = kinds;
        }
    }

    fn classify(&self, a: usize, ijk: [usize; 3]) -> Face {
        if !self.active(a) {
            return Face::Fixed(0.0);
        }
        let n = self.n[a];
        let [lo, hi] = self.boundaries.axis(a);
        // The cells on either side of this face (None = outside the box).
        let mut left = ijk;
        let right = ijk;
        let (left_cell, right_cell, side) = if ijk[a] == 0 {
            if lo == Boundary::Periodic {
                left[a] = n - 1;
                (Some(left), Some(right), None)
            } else {
                (None, Some(right), Some((lo, 1.0)))
            }
        } else if ijk[a] == n {
            left[a] = n - 1;
            if hi == Boundary::Periodic {
                let mut wrap = ijk;
                wrap[a] = 0;
                (Some(left), Some(wrap), None)
            } else {
                (Some(left), None, Some((hi, -1.0)))
            }
        } else {
            left[a] -= 1;
            (Some(left), Some(right), None)
        };
        let blocked = [left_cell, right_cell]
            .iter()
            .flatten()
            .any(|c| self.is_solid(*c));
        if blocked {
            return Face::Fixed(0.0);
        }
        match side {
            None => Face::Free,
            Some((Boundary::Open, _)) => Face::Free,
            Some((Boundary::Inflow(speed), inward)) => Face::Fixed(speed * inward),
            Some((Boundary::Wall | Boundary::Sliding(_) | Boundary::Periodic, _)) => {
                Face::Fixed(0.0)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sliding wall moves strictly in its own plane; any non-zero normal
    /// component (along x on an x-side, y on a y-side, or z on a z-side) is
    /// rejected by both `Boundaries::validate` and `Grid::new`.
    #[test]
    fn sliding_wall_rejects_nonzero_normal_velocity() {
        let mut bx = Boundaries::closed();
        bx.x[0] = Boundary::Sliding([0.5, 0.0, 0.0]);
        assert_eq!(
            bx.validate(),
            Err(FluidError::InvalidParameter(
                "sliding wall normal velocity must be zero"
            ))
        );
        assert_eq!(
            Grid::new(4, 4, 1, 0.1, bx),
            Err(FluidError::InvalidParameter(
                "sliding wall normal velocity must be zero"
            ))
        );

        let mut by = Boundaries::closed();
        by.y[1] = Boundary::Sliding([1.0, -0.25, 0.0]);
        assert_eq!(
            by.validate(),
            Err(FluidError::InvalidParameter(
                "sliding wall normal velocity must be zero"
            ))
        );

        let mut bz = Boundaries::closed();
        bz.z[1] = Boundary::Sliding([0.0, 0.0, 0.1]);
        assert_eq!(
            bz.validate(),
            Err(FluidError::InvalidParameter(
                "sliding wall normal velocity must be zero"
            ))
        );
    }

    /// Non-finite speeds on sliding or inflow sides would poison the viscous
    /// right-hand side or boundary faces, so validation refuses NaN and ±Inf.
    #[test]
    fn sliding_wall_and_inflow_reject_non_finite_velocities() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut b = Boundaries::closed();
            b.y[1] = Boundary::Sliding([bad, 0.0, 0.0]);
            assert_eq!(
                b.validate(),
                Err(FluidError::InvalidParameter("sliding wall velocity"))
            );

            let mut bi = Boundaries::closed();
            bi.x[0] = Boundary::Inflow(bad);
            assert_eq!(
                bi.validate(),
                Err(FluidError::InvalidParameter("inflow speed"))
            );
        }
    }

    /// A valid tangential sliding lid builds a grid whose normal faces on the
    /// sliding side remain fixed at zero (impermeable to pressure projection)
    /// while interior tangential faces remain free to move.
    #[test]
    fn sliding_wall_accepts_tangential_velocity_and_fixes_normal_faces() {
        let mut b = Boundaries::closed();
        b.y[1] = Boundary::Sliding([1.0, 0.0, 0.0]);
        let g = Grid::new(4, 4, 1, 0.25, b).expect("valid sliding lid");
        assert_eq!(g.face_kinds(1)[g.face(1, 2, 4, 0)], Face::Fixed(0.0));
        assert_eq!(g.face_kinds(1)[g.face(1, 2, 2, 0)], Face::Free);
        assert_eq!(g.face_kinds(0)[g.face(0, 2, 3, 0)], Face::Free);
    }
}
