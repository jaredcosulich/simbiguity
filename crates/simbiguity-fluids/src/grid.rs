//! The staggered (MAC) grid: where each number lives and what the walls do.
//!
//! A fluid simulation stores two kinds of quantity:
//!
//! * **Things that sit in a cell**: smoke density, temperature, pressure.
//!   One number per cell, held at the cell's centre.
//! * **Velocity**, which is about flow *between* cells. Following Harlow and
//!   Welch's 1965 marker-and-cell (MAC) scheme, each velocity component lives
//!   on the cell **faces** it pushes through: `u` (along x) on the faces
//!   between left and right neighbours, `v` (along y) on the faces between
//!   lower and upper neighbours, `w` (along z) between front and back.
//!
//! Staggering is what makes incompressibility easy to state exactly: the
//! flow out of a cell is just "right face minus left face, plus top minus
//! bottom, plus back minus front". No averaging, no checkerboard modes that
//! a pressure solve cannot see.
//!
//! ```text
//!        v(i, j+1)
//!     +-----^-----+
//!     |           |
//! u(i,j) >  p(i,j)  > u(i+1, j)
//!     |           |
//!     +-----^-----+
//!        v(i, j)
//! ```
//!
//! A grid one cell deep in z is a **2D** simulation: its z faces are walls,
//! `w` is always zero, and nothing diffuses or interpolates in z.
//!
//! Positions are in metres from the grid's lower corner; cell `(i, j, k)`
//! spans `[i·h, (i+1)·h]` along x (and likewise in y, z) for spacing `h`.

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::{float, F64x2};

use crate::error::{positive, FluidError};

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

/// The axis names, for error messages.
const AXIS_NAMES: [&str; 3] = ["x", "y", "z"];

/// The geometry of a simulation: cell counts, spacing, the six sides and
/// which cells are solid.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid {
    n: [usize; 3],
    h: f64,
    boundaries: Boundaries,
    solid: Vec<bool>,
    /// Per velocity component, per face: free or fixed.
    faces: [Vec<Face>; 3],
}

impl Grid {
    /// A grid of `nx × ny × nz` cells, each `h` metres across. `nz = 1`
    /// makes it 2D.
    pub fn new(
        nx: usize,
        ny: usize,
        nz: usize,
        h: f64,
        boundaries: Boundaries,
    ) -> Result<Grid, FluidError> {
        positive(h, "cell size")?;
        if nx < 2 || ny < 2 || nz < 1 {
            return Err(FluidError::InvalidParameter(
                "cell counts (at least 2 across x and y, 1 in z)",
            ));
        }
        let n = [nx, ny, nz];
        for (a, name) in AXIS_NAMES.iter().enumerate() {
            let [lo, hi] = boundaries.axis(a);
            let lo_p = lo == Boundary::Periodic;
            let hi_p = hi == Boundary::Periodic;
            if lo_p != hi_p {
                return Err(FluidError::UnpairedPeriodic(name));
            }
            for side in [lo, hi] {
                if let Boundary::Inflow(s) = side {
                    if !s.is_finite() {
                        return Err(FluidError::InvalidParameter("inflow speed"));
                    }
                }
            }
            if n[a] == 1 && lo_p {
                return Err(FluidError::InvalidParameter(
                    "a flat (one-cell) axis cannot be periodic",
                ));
            }
        }
        let mut grid = Grid {
            n,
            h,
            boundaries,
            solid: vec![false; nx * ny * nz],
            faces: [Vec::new(), Vec::new(), Vec::new()],
        };
        grid.classify_faces();
        Ok(grid)
    }

    /// Cells along x, y and z.
    pub fn dims(&self) -> [usize; 3] {
        self.n
    }

    /// The cell size in metres.
    pub fn spacing(&self) -> f64 {
        self.h
    }

    /// The box's size in metres along x, y and z.
    pub fn size(&self) -> [f64; 3] {
        [
            self.n[0] as f64 * self.h,
            self.n[1] as f64 * self.h,
            self.n[2] as f64 * self.h,
        ]
    }

    /// The six sides.
    pub fn boundaries(&self) -> &Boundaries {
        &self.boundaries
    }

    /// Total number of cells.
    pub fn cell_count(&self) -> usize {
        self.n[0] * self.n[1] * self.n[2]
    }

    /// `true` for a 2D grid (one cell deep in z).
    pub fn is_2d(&self) -> bool {
        self.n[2] == 1
    }

    /// `true` when axis `a` has more than one cell, so flow along it exists.
    pub fn active(&self, a: usize) -> bool {
        self.n[a] > 1
    }

    /// `true` when axis `a` wraps around.
    pub fn periodic(&self, a: usize) -> bool {
        self.boundaries.axis(a)[0] == Boundary::Periodic
    }

    /// The flat index of cell `(i, j, k)`: x fastest, then y, then z.
    pub fn cell(&self, i: usize, j: usize, k: usize) -> usize {
        i + self.n[0] * (j + self.n[1] * k)
    }

    /// The `(i, j, k)` of flat cell index `c`.
    pub fn cell_ijk(&self, c: usize) -> [usize; 3] {
        let i = c % self.n[0];
        let j = (c / self.n[0]) % self.n[1];
        let k = c / (self.n[0] * self.n[1]);
        [i, j, k]
    }

    /// The cell containing position `p` (metres).
    pub fn cell_at(&self, p: [f64; 3]) -> Result<[usize; 3], FluidError> {
        let mut out = [0; 3];
        for a in 0..3 {
            let g = float::floor(p[a] / self.h);
            if !(g >= 0.0 && g < self.n[a] as f64) {
                return Err(FluidError::OutOfBounds);
            }
            out[a] = g as usize;
        }
        Ok(out)
    }

    /// The centre of cell `(i, j, k)` in metres.
    pub fn cell_centre(&self, ijk: [usize; 3]) -> [f64; 3] {
        [
            (ijk[0] as f64 + 0.5) * self.h,
            (ijk[1] as f64 + 0.5) * self.h,
            (ijk[2] as f64 + 0.5) * self.h,
        ]
    }

    /// Whether cell `(i, j, k)` is solid (a wall, a table, a kettle).
    pub fn is_solid(&self, ijk: [usize; 3]) -> bool {
        self.solid[self.cell(ijk[0], ijk[1], ijk[2])]
    }

    /// The solid flags, one per cell.
    pub fn solids(&self) -> &[bool] {
        &self.solid
    }

    /// Makes cell `(i, j, k)` solid or fluid.
    pub fn set_solid(&mut self, ijk: [usize; 3], solid: bool) -> Result<(), FluidError> {
        if (0..3).any(|a| ijk[a] >= self.n[a]) {
            return Err(FluidError::OutOfBounds);
        }
        let c = self.cell(ijk[0], ijk[1], ijk[2]);
        self.solid[c] = solid;
        self.classify_faces();
        Ok(())
    }

    /// Replaces the solid mask in bulk and reclassifies all faces once.
    pub(crate) fn set_solids(&mut self, solids: Vec<bool>) {
        if solids.len() == self.solid.len() {
            self.solid = solids;
            self.classify_faces();
        }
    }

    /// Makes every cell whose centre lies in the box `[lo, hi]` (metres)
    /// solid. Returns how many cells that was.
    pub fn add_solid_box(&mut self, lo: [f64; 3], hi: [f64; 3]) -> usize {
        let mut count = 0;
        for c in 0..self.cell_count() {
            let p = self.cell_centre(self.cell_ijk(c));
            if (0..3).all(|a| p[a] >= lo[a] && p[a] <= hi[a]) {
                self.solid[c] = true;
                count += 1;
            }
        }
        self.classify_faces();
        count
    }

    /// Face counts for velocity component `a`: one more than the cells
    /// along `a`.
    pub fn face_dims(&self, a: usize) -> [usize; 3] {
        let mut d = self.n;
        d[a] += 1;
        d
    }

    /// The flat index of face `(i, j, k)` of component `a`.
    pub fn face(&self, a: usize, i: usize, j: usize, k: usize) -> usize {
        let d = self.face_dims(a);
        i + d[0] * (j + d[1] * k)
    }

    /// The `(i, j, k)` of flat face index `f` of component `a`.
    pub fn face_ijk(&self, a: usize, f: usize) -> [usize; 3] {
        let d = self.face_dims(a);
        [f % d[0], (f / d[0]) % d[1], f / (d[0] * d[1])]
    }

    /// Whether each face of component `a` is free or fixed.
    pub fn face_kinds(&self, a: usize) -> &[Face] {
        &self.faces[a]
    }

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
    fn classify_faces(&mut self) {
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
            Some(_) => Face::Fixed(0.0),
        }
    }

    /// Interpolates a velocity component at position `p` (metres).
    pub fn sample_face(&self, a: usize, field: &[f64], p: [f64; 3]) -> f64 {
        let mut offset = [0.5; 3];
        offset[a] = 0.0;
        self.sample(field, self.face_dims(a), offset, p)
    }

    /// Interpolates a cell-centred field at position `p` (metres).
    pub fn sample_cell(&self, field: &[f64], p: [f64; 3]) -> f64 {
        self.sample(field, self.n, [0.5; 3], p)
    }

    /// The velocity at `p`: each component interpolated from its own faces.
    pub fn velocity_at(&self, u: &[Vec<f64>; 3], p: [f64; 3]) -> [f64; 3] {
        [
            self.sample_face(0, &u[0], p),
            self.sample_face(1, &u[1], p),
            self.sample_face(2, &u[2], p),
        ]
    }

    /// Two-lane SIMD [`Self::sample_face`], bit-identical to calling
    /// [`Self::sample_face`] on each lane independently.
    #[inline]
    pub fn sample_face_x2(&self, a: usize, field: &[f64], p: [F64x2; 3]) -> F64x2 {
        let mut offset = [0.5; 3];
        offset[a] = 0.0;
        self.sample_x2(field, self.face_dims(a), offset, p)
    }

    /// Two-lane SIMD [`Self::sample_cell`], bit-identical to calling
    /// [`Self::sample_cell`] on each lane independently.
    #[inline]
    pub fn sample_cell_x2(&self, field: &[f64], p: [F64x2; 3]) -> F64x2 {
        self.sample_x2(field, self.n, [0.5; 3], p)
    }

    /// Two-lane SIMD [`Self::velocity_at`], bit-identical to calling
    /// [`Self::velocity_at`] on each lane independently.
    #[inline]
    pub fn velocity_at_x2(&self, u: &[Vec<f64>; 3], p: [F64x2; 3]) -> [F64x2; 3] {
        [
            self.sample_face_x2(0, &u[0], p),
            self.sample_face_x2(1, &u[1], p),
            self.sample_face_x2(2, &u[2], p),
        ]
    }

    /// Computes the two-lane lower/upper grid indices and fractional weight
    /// along active axis `a`, matching [`Self::sample`] bit for bit.
    #[inline(always)]
    fn axis_bounds_x2(
        &self,
        a: usize,
        len_a: usize,
        offset_a: f64,
        p_a: F64x2,
    ) -> ([usize; 2], [usize; 2], F64x2) {
        let g = p_a / F64x2::splat(self.h) - F64x2::splat(offset_a);
        if self.periodic(a) {
            let na = self.n[a];
            let n = F64x2::splat(na as f64);
            let w = g - n * (g / n).floor();
            let [w0, w1] = w.to_array();
            let i0_a = (w0 as usize).min(na - 1);
            let i0_b = (w1 as usize).min(na - 1);
            (
                [i0_a, (i0_a + 1) % na],
                [i0_b, (i0_b + 1) % na],
                w - F64x2::new(i0_a as f64, i0_b as f64),
            )
        } else {
            let last = len_a - 1;
            let gc = g.clamp(F64x2::splat(0.0), F64x2::splat(last as f64));
            let [g0, g1] = gc.to_array();
            let cap = last.saturating_sub(1);
            let i0_a = (g0 as usize).min(cap);
            let i0_b = (g1 as usize).min(cap);
            (
                [i0_a, (i0_a + 1).min(last)],
                [i0_b, (i0_b + 1).min(last)],
                gc - F64x2::new(i0_a as f64, i0_b as f64),
            )
        }
    }

    /// Two-lane SIMD trilinear interpolation matching [`Self::sample`] bit for bit.
    #[inline]
    fn sample_x2(&self, field: &[f64], len: [usize; 3], offset: [f64; 3], p: [F64x2; 3]) -> F64x2 {
        let zero = F64x2::splat(0.0);
        let one = F64x2::splat(1.0);
        let neg_zero = F64x2::splat(-0.0);
        let mut idx0 = [[0usize; 2]; 3];
        let mut idx1 = [[0usize; 2]; 3];
        let mut t = [zero; 3];
        for a in 0..3 {
            if self.active(a) {
                let (i0, i1, ta) = self.axis_bounds_x2(a, len[a], offset[a], p[a]);
                idx0[a] = i0;
                idx1[a] = i1;
                t[a] = ta;
            }
        }
        let l0 = len[0];
        let l1 = len[1];
        let at0 = |di: usize, dj: usize, dk: usize| {
            field[idx0[0][di] + l0 * (idx0[1][dj] + l1 * idx0[2][dk])]
        };
        let at1 = |di: usize, dj: usize, dk: usize| {
            field[idx1[0][di] + l0 * (idx1[1][dj] + l1 * idx1[2][dk])]
        };
        let wx = [one - t[0], t[0]];
        let wy = [one - t[1], t[1]];
        let wz = [one - t[2], t[2]];
        let mut total = zero;
        let k_count = if self.active(2) { 2 } else { 1 };
        for (dk, &wk) in wz.iter().enumerate().take(k_count) {
            let mk = wk.ne(zero);
            if !mk.any() {
                continue;
            }
            for (dj, &wj) in wy.iter().enumerate() {
                let mjk = mk & wj.ne(zero);
                if !mjk.any() {
                    continue;
                }
                for (di, &wi) in wx.iter().enumerate() {
                    let m = mjk & wi.ne(zero);
                    if !m.any() {
                        continue;
                    }
                    let val = F64x2::new(at0(di, dj, dk), at1(di, dj, dk));
                    let term = ((wi * wj) * wk) * val;
                    total += F64x2::select(m, term, neg_zero);
                }
            }
        }
        total
    }

    /// Trilinear interpolation on a grid of `len` samples per axis, sample
    /// `idx` sitting at `(idx + offset)·h`. Outside the grid the nearest
    /// edge value is used (a periodic axis wraps around instead).
    fn sample(&self, field: &[f64], len: [usize; 3], offset: [f64; 3], p: [f64; 3]) -> f64 {
        // Per axis: the two sample indices and the weight of the second.
        let mut idx = [[0usize; 2]; 3];
        let mut t = [0.0; 3];
        for a in 0..3 {
            if !self.active(a) {
                continue;
            }
            let g = p[a] / self.h - offset[a];
            // For a non-negative number, truncating to an integer *is*
            // rounding down, and it is exact, so these casts are cheap,
            // deterministic floors.
            if self.periodic(a) {
                // n distinct samples along a wrapping axis (the extra face
                // is a copy of the first).
                let n = self.n[a] as f64;
                let w = g - n * float::floor(g / n);
                let i0 = (w as usize).min(self.n[a] - 1);
                idx[a] = [i0, (i0 + 1) % self.n[a]];
                t[a] = w - i0 as f64;
            } else {
                let last = len[a] - 1;
                let g = simbiguity_math::clamp_f64(g, 0.0, last as f64);
                let i0 = (g as usize).min(last.saturating_sub(1));
                idx[a] = [i0, (i0 + 1).min(last)];
                t[a] = g - i0 as f64;
            }
        }
        let at = |i: usize, j: usize, k: usize| field[i + len[0] * (j + len[1] * k)];
        let mut total = 0.0;
        for (dk, wk) in [(0, 1.0 - t[2]), (1, t[2])] {
            if wk == 0.0 {
                continue;
            }
            for (dj, wj) in [(0, 1.0 - t[1]), (1, t[1])] {
                if wj == 0.0 {
                    continue;
                }
                for (di, wi) in [(0, 1.0 - t[0]), (1, t[0])] {
                    if wi == 0.0 {
                        continue;
                    }
                    total += wi * wj * wk * at(idx[0][di], idx[1][dj], idx[2][dk]);
                }
            }
        }
        total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cells are numbered x fastest, then y, then z, and `cell_ijk` undoes
    /// `cell` for every cell of a 3 × 4 × 2 grid.
    #[test]
    fn cell_indices_round_trip() {
        let g = Grid::new(3, 4, 2, 0.1, Boundaries::closed()).expect("valid grid");
        assert_eq!(g.cell(1, 0, 0), 1);
        assert_eq!(g.cell(0, 1, 0), 3);
        assert_eq!(g.cell(0, 0, 1), 12);
        for c in 0..g.cell_count() {
            let [i, j, k] = g.cell_ijk(c);
            assert_eq!(g.cell(i, j, k), c);
        }
    }

    /// One wrapping side without the other makes no sense, so the grid
    /// refuses it and names the axis.
    #[test]
    fn periodic_sides_must_come_in_pairs() {
        let mut b = Boundaries::closed();
        b.x[0] = Boundary::Periodic;
        assert_eq!(
            Grid::new(4, 4, 1, 0.1, b),
            Err(FluidError::UnpairedPeriodic("x"))
        );
    }

    /// A one-cell-deep grid is 2D: the z axis is inactive.
    #[test]
    fn one_cell_deep_is_two_dimensional() {
        let g = Grid::new(4, 4, 1, 0.1, Boundaries::closed()).expect("valid grid");
        assert!(g.is_2d());
        assert!(g.active(0) && g.active(1) && !g.active(2));
    }

    /// The cell holding a point is found by dividing by the spacing; a
    /// point outside the box is an error, not a wrapped index.
    #[test]
    fn cell_at_finds_the_containing_cell() {
        let g = Grid::new(4, 4, 1, 0.5, Boundaries::closed()).expect("valid grid");
        assert_eq!(g.cell_at([1.2, 0.3, 0.1]), Ok([2, 0, 0]));
        assert_eq!(g.cell_at([2.5, 0.3, 0.1]), Err(FluidError::OutOfBounds));
    }

    /// Linear interpolation is exact on a linear field: sampling q = x
    /// (stored at cell centres 0.5, 1.5, …) between centres returns x.
    #[test]
    fn sampling_is_exact_on_a_linear_field() {
        let g = Grid::new(6, 6, 1, 1.0, Boundaries::closed()).expect("valid grid");
        let q: Vec<f64> = (0..g.cell_count())
            .map(|c| g.cell_centre(g.cell_ijk(c))[0])
            .collect();
        assert!((g.sample_cell(&q, [2.3, 3.7, 0.5]) - 2.3).abs() < 1e-12);
    }

    /// Walls hold their faces at zero; an inflow side holds them at the
    /// blowing speed. `impose` puts those values back whatever was there.
    #[test]
    fn impose_resets_wall_and_inflow_faces() {
        let mut b = Boundaries::closed();
        b.x[0] = Boundary::Inflow(0.25);
        let g = Grid::new(4, 4, 1, 0.1, b).expect("valid grid");
        let mut u = vec![9.0; g.face_dims(0).iter().product()];
        g.impose(0, &mut u);
        assert_eq!(u[g.face(0, 0, 2, 0)], 0.25);
        assert_eq!(u[g.face(0, 4, 2, 0)], 0.0);
        assert_eq!(u[g.face(0, 2, 2, 0)], 9.0);
    }

    /// A solid cell fixes all its faces at zero: no air passes into a
    /// table or a kettle.
    #[test]
    fn a_solid_cell_fixes_its_faces() {
        let mut g = Grid::new(5, 5, 1, 0.1, Boundaries::closed()).expect("valid grid");
        g.set_solid([2, 2, 0], true).expect("in range");
        assert_eq!(g.face_kinds(0)[g.face(0, 2, 2, 0)], Face::Fixed(0.0));
        assert_eq!(g.face_kinds(0)[g.face(0, 3, 2, 0)], Face::Fixed(0.0));
        assert_eq!(g.face_kinds(0)[g.face(0, 2, 1, 0)], Face::Free);
        assert!(g.is_solid([2, 2, 0]));
        assert!(!g.is_solid([1, 2, 0]));
    }

    /// `face_ijk` undoes `face` for every x face of a 3 × 2 grid (which has
    /// 4 × 2 x faces: one more than the cells along x).
    #[test]
    fn face_indices_round_trip() {
        let g = Grid::new(3, 2, 1, 0.1, Boundaries::closed()).expect("valid grid");
        assert_eq!(g.face_dims(0), [4, 2, 1]);
        for f in 0..8 {
            let [i, j, k] = g.face_ijk(0, f);
            assert_eq!(g.face(0, i, j, k), f);
        }
    }

    /// x velocities live on the left and right cell faces, so halfway
    /// between face values 0 and 2 (at x = 0.5 h) the sample is exactly 1.
    #[test]
    fn sample_face_interpolates_between_faces() {
        let g = Grid::new(3, 3, 1, 1.0, Boundaries::closed()).expect("valid grid");
        let u: Vec<f64> = (0..g.face_dims(0).iter().product())
            .map(|f| 2.0 * g.face_ijk(0, f)[0] as f64)
            .collect();
        assert!((g.sample_face(0, &u, [0.5, 1.5, 0.5]) - 1.0).abs() < 1e-12);
        assert!((g.sample_face(0, &u, [2.0, 1.5, 0.5]) - 4.0).abs() < 1e-12);
    }

    /// Two-lane SIMD sampling (`sample_cell_x2`, `sample_face_x2`,
    /// `velocity_at_x2` and `axis_bounds_x2`) must match scalar sampling bit
    /// for bit on both 2D and 3D grids, periodic and closed boundaries, and
    /// clamped out-of-bounds positions.
    #[test]
    fn sample_x2_matches_scalar_bit_for_bit() {
        let mut pb = Boundaries::closed();
        pb.x = [Boundary::Periodic; 2];
        let grids = [
            Grid::new(5, 4, 1, 0.25, Boundaries::closed()).expect("2d"),
            Grid::new(5, 4, 3, 0.2, pb).expect("3d periodic x"),
        ];
        for g in &grids {
            let q: Vec<f64> = (0..g.cell_count())
                .map(|c| ((c as f64) * 0.73).sin())
                .collect();
            let u = [
                (0..g.face_dims(0).iter().product())
                    .map(|f| ((f as f64) * 0.41).cos())
                    .collect::<Vec<_>>(),
                (0..g.face_dims(1).iter().product())
                    .map(|f| ((f as f64) * 0.59).sin())
                    .collect::<Vec<_>>(),
                (0..g.face_dims(2).iter().product())
                    .map(|f| ((f as f64) * 0.83).cos())
                    .collect::<Vec<_>>(),
            ];
            let pts = [
                ([-0.3, 0.1, 0.05], [2.5, 0.9, 0.55]),
                ([0.125, 0.5, 0.1], [0.625, 0.25, 0.3]),
                ([0.41, -0.2, 0.71], [0.99, 1.2, -0.1]),
            ];
            for (p0, p1) in pts {
                let pv = [
                    F64x2::new(p0[0], p1[0]),
                    F64x2::new(p0[1], p1[1]),
                    F64x2::new(p0[2], p1[2]),
                ];
                let c2 = g.sample_cell_x2(&q, pv).to_array();
                assert_eq!(c2[0].to_bits(), g.sample_cell(&q, p0).to_bits());
                assert_eq!(c2[1].to_bits(), g.sample_cell(&q, p1).to_bits());

                let v2 = g.velocity_at_x2(&u, pv);
                let s0 = g.velocity_at(&u, p0);
                let s1 = g.velocity_at(&u, p1);
                for a in 0..3 {
                    let lanes = v2[a].to_array();
                    assert_eq!(lanes[0].to_bits(), s0[a].to_bits());
                    assert_eq!(lanes[1].to_bits(), s1[a].to_bits());
                }
            }
        }
    }
}
