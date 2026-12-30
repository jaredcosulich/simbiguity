//! Finding the water's surface: from particles to a smooth shape.
//!
//! The liquid is a cloud of particles ([`crate::flip`]); to draw it we need
//! a surface. Two steps:
//!
//! 1. **A smooth density field.** Every particle spreads a soft bump,
//!    `k(s) = (1 − s²)³` for `s = distance / radius < 1`, onto a fine grid
//!    of sample points. Summing the bumps and dividing by what a completely
//!    full region would give makes a field that is about 1 deep in the
//!    water, 0 in the air and passes smoothly through ½ at the surface.
//! 2. **An iso-surface.** The surface is where the field equals ½. In 3D,
//!    [`marching_tetrahedra`] finds it: each little cube of samples is cut
//!    into six tetrahedra, and in each one the surface crosses the edges
//!    whose two ends lie on opposite sides of ½, at the point found by
//!    linear interpolation. A tetrahedron has only three cases (no
//!    crossing, one corner cut off, or two corners split from two), so
//!    unlike classic marching cubes it needs no 256-entry table and has no
//!    ambiguous cases that leave holes.
//!
//! The normal at each surface point is the field's gradient, pointing out
//! of the water (toward lower density), which is what lighting needs.
//! In 2D the field itself is drawn: each pixel reads it and is water
//! wherever it is above ½.

mod mesh;

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::float;

pub use mesh::{extract_surface, marching_tetrahedra, SurfaceMesh};

use crate::flip::Particle;
use crate::grid::{Boundary, Grid};

/// Samples of a scalar on a regular lattice: sample `(i, j, k)` sits at
/// `origin + (i, j, k)·spacing`.
#[derive(Debug, Clone, PartialEq)]
pub struct ScalarField {
    /// Samples along x, y and z (1 along a flat axis).
    pub dims: [usize; 3],
    /// Distance between samples, metres.
    pub spacing: f64,
    /// Where sample (0, 0, 0) sits, metres.
    pub origin: [f64; 3],
    /// The values, x fastest, then y, then z.
    pub values: Vec<f64>,
}

impl ScalarField {
    /// The flat index of sample `(i, j, k)`.
    pub fn index(&self, i: usize, j: usize, k: usize) -> usize {
        i + self.dims[0] * (j + self.dims[1] * k)
    }

    /// The value of sample `(i, j, k)`.
    pub fn at(&self, i: usize, j: usize, k: usize) -> f64 {
        self.values[self.index(i, j, k)]
    }

    /// Where sample `(i, j, k)` sits, metres.
    pub fn position(&self, i: usize, j: usize, k: usize) -> [f64; 3] {
        [
            self.origin[0] + i as f64 * self.spacing,
            self.origin[1] + j as f64 * self.spacing,
            self.origin[2] + k as f64 * self.spacing,
        ]
    }

    /// Bilinear/trilinear interpolation at `p` (clamped to the lattice).
    pub fn sample(&self, p: [f64; 3]) -> f64 {
        let mut idx = [[0usize; 2]; 3];
        let mut t = [0.0; 3];
        for a in 0..3 {
            if self.dims[a] < 2 {
                continue;
            }
            let last = (self.dims[a] - 1) as f64;
            let g = simbiguity_math::clamp_f64((p[a] - self.origin[a]) / self.spacing, 0.0, last);
            let i0 = (g as usize).min(self.dims[a] - 2);
            idx[a] = [i0, i0 + 1];
            t[a] = g - i0 as f64;
        }
        let mut total = 0.0;
        for (dk, wk) in [(0, 1.0 - t[2]), (1, t[2])] {
            for (dj, wj) in [(0, 1.0 - t[1]), (1, t[1])] {
                for (di, wi) in [(0, 1.0 - t[0]), (1, t[0])] {
                    let w = wi * wj * wk;
                    if w != 0.0 {
                        total += w * self.at(idx[0][di], idx[1][dj], idx[2][dk]);
                    }
                }
            }
        }
        total
    }

    /// The gradient at sample `(i, j, k)` by central differences (one-sided
    /// at the edges; zero along a flat axis).
    pub fn gradient(&self, ijk: [usize; 3]) -> [f64; 3] {
        let mut g = [0.0; 3];
        for (a, ga) in g.iter_mut().enumerate() {
            if self.dims[a] < 2 {
                continue;
            }
            let mut lo = ijk;
            let mut hi = ijk;
            if ijk[a] > 0 {
                lo[a] -= 1;
            }
            if ijk[a] + 1 < self.dims[a] {
                hi[a] += 1;
            }
            let span = (hi[a] - lo[a]) as f64 * self.spacing;
            *ga = (self.at(hi[0], hi[1], hi[2]) - self.at(lo[0], lo[1], lo[2])) / span;
        }
        g
    }
}

/// The smooth "how much water is here" field: `samples_per_cell` samples
/// per grid cell along each active axis, each particle spreading a bump of
/// `radius` metres, normalised so a region full of particles at the
/// fill density reads about 1.
pub fn particle_density(
    grid: &Grid,
    particles: &[Particle],
    particles_per_cell: usize,
    samples_per_cell: usize,
    radius: f64,
) -> ScalarField {
    splat(
        grid,
        particles,
        particles_per_cell,
        samples_per_cell,
        radius,
    )
}

/// Marks every lattice sample inside a deep grid-only `interior` cell with
/// density at least `1.0` so narrow-band surfaces have no hollow cavity.
fn fill_interior_density(grid: &Grid, interior: &[bool], field: &mut ScalarField) {
    if interior.len() != grid.cell_count() || !interior.iter().any(|&v| v) {
        return;
    }
    let n = grid.dims();
    let h = grid.spacing();
    let [dx, dy, dz] = field.dims;
    for k in 0..dz {
        let pz = field.origin[2] + k as f64 * field.spacing;
        let ck = if n[2] > 1 {
            (float::floor(pz / h).max(0.0) as usize).min(n[2] - 1)
        } else {
            0
        };
        for j in 0..dy {
            let py = field.origin[1] + j as f64 * field.spacing;
            let cj = (float::floor(py / h).max(0.0) as usize).min(n[1] - 1);
            for i in 0..dx {
                let px = field.origin[0] + i as f64 * field.spacing;
                let ci = (float::floor(px / h).max(0.0) as usize).min(n[0] - 1);
                if interior[grid.cell(ci, cj, ck)] {
                    let idx = i + dx * (j + dy * k);
                    if field.values[idx] < 1.0 {
                        field.values[idx] = 1.0;
                    }
                }
            }
        }
    }
}

/// Like [`particle_density`], but fills in deep grid-only `interior` cells
/// (whose particles were culled by narrow-band FLIP) with density `1.0` so
/// the drawn surface has no hollow cavity inside the water.
pub fn particle_density_narrow_band(
    grid: &Grid,
    particles: &[Particle],
    interior: &[bool],
    particles_per_cell: usize,
    samples_per_cell: usize,
    radius: f64,
) -> ScalarField {
    let mut field = splat(
        grid,
        particles,
        particles_per_cell,
        samples_per_cell,
        radius,
    );
    fill_interior_density(grid, interior, &mut field);
    field
}

/// Spreads every particle's bump onto a lattice of `samples_per_cell`
/// samples per cell, starting on the box's corner.
fn splat(
    grid: &Grid,
    particles: &[Particle],
    particles_per_cell: usize,
    samples_per_cell: usize,
    radius: f64,
) -> ScalarField {
    let n = grid.dims();
    let h = grid.spacing();
    let spc = samples_per_cell.max(1);
    let spacing = h / spc as f64;
    let size = grid.size();
    let mut dims = [1usize; 3];
    let mut origin = [0.0; 3];
    let mut active = 0;
    for a in 0..3 {
        if grid.active(a) {
            dims[a] = n[a] * spc + 1;
            active += 1;
        } else {
            origin[a] = 0.5 * size[a];
        }
    }
    let mut values = vec![0.0; dims[0] * dims[1] * dims[2]];
    let r = radius.max(1e-9);
    // ∫ k over the bump: πR²/4 in 2D, (64π/315)·R³ in 3D. Times the
    // number of particles per unit area or volume, that is what a full
    // region sums to.
    let pi = core::f64::consts::PI;
    let full = if active == 3 {
        particles_per_cell as f64 / (h * h * h) * 64.0 * pi / 315.0 * r * r * r
    } else {
        particles_per_cell as f64 / (h * h) * pi / 4.0 * r * r
    };
    let reach = float::floor(r / spacing) as i64 + 1;
    let mut bump = |pos: [f64; 3]| {
        let mut lo = [0i64; 3];
        let mut hi = [0i64; 3];
        for a in 0..3 {
            if dims[a] > 1 {
                let c = float::round((pos[a] - origin[a]) / spacing) as i64;
                lo[a] = (c - reach).max(0);
                hi[a] = (c + reach).min(dims[a] as i64 - 1);
            }
        }
        for k in lo[2]..=hi[2] {
            for j in lo[1]..=hi[1] {
                for i in lo[0]..=hi[0] {
                    let q = [
                        origin[0] + i as f64 * spacing,
                        origin[1] + j as f64 * spacing,
                        origin[2] + k as f64 * spacing,
                    ];
                    let mut d2 = 0.0;
                    for a in 0..3 {
                        if dims[a] > 1 {
                            let d = q[a] - pos[a];
                            d2 += d * d;
                        }
                    }
                    let s2 = d2 / (r * r);
                    if s2 < 1.0 {
                        let w = 1.0 - s2;
                        let idx = i as usize + dims[0] * (j as usize + dims[1] * k as usize);
                        values[idx] += w * w * w;
                    }
                }
            }
        }
    };
    // A wall of the box reflects: each particle near one also counts as
    // its mirror image beyond it. Otherwise the water would look thinner
    // against every wall (there are no particles inside the wall to fill
    // out the bump sum), and the surface would seem to dip there.
    let reflects = |a: usize, side: usize| {
        let b = grid.boundaries().axis(a)[side];
        grid.active(a) && b != Boundary::Open && b != Boundary::Periodic
    };
    for p in particles {
        let mut options = [[p.position[0]; 2], [p.position[1]; 2], [p.position[2]; 2]];
        let mut count = [1usize; 3];
        for a in 0..3 {
            let x = p.position[a];
            if reflects(a, 0) && x < r {
                options[a][1] = -x;
                count[a] = 2;
            } else if reflects(a, 1) && size[a] - x < r {
                options[a][1] = 2.0 * size[a] - x;
                count[a] = 2;
            }
        }
        for k in 0..count[2] {
            for j in 0..count[1] {
                for i in 0..count[0] {
                    bump([options[0][i], options[1][j], options[2][k]]);
                }
            }
        }
    }
    if full > 0.0 {
        values.iter_mut().for_each(|v| *v /= full);
    }
    ScalarField {
        dims,
        spacing,
        origin,
        values,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::Boundaries;

    /// A 2 × 2 lattice of one-metre spacing holding 0, 1 (bottom row) and
    /// 2, 3 (top row).
    fn square() -> ScalarField {
        ScalarField {
            dims: [2, 2, 1],
            spacing: 1.0,
            origin: [0.0; 3],
            values: vec![0.0, 1.0, 2.0, 3.0],
        }
    }

    /// Bilinear interpolation: the middle of the square is the average of
    /// its four corners, (0 + 1 + 2 + 3) / 4 = 1.5, halfway along the
    /// bottom edge is 0.5, and a point outside is clamped to the edge.
    #[test]
    fn sample_interpolates_between_lattice_points() {
        let f = square();
        assert_eq!(f.sample([0.5, 0.5, 0.0]), 1.5);
        assert_eq!(f.sample([0.5, 0.0, 0.0]), 0.5);
        assert_eq!(f.sample([5.0, -5.0, 0.0]), 1.0);
    }

    /// Lattice bookkeeping: sample (1, 1) is fourth in x-fastest order,
    /// holds 3, and sits one metre along each axis from the origin.
    #[test]
    fn index_at_and_position_agree() {
        let f = square();
        assert_eq!(f.index(1, 1, 0), 3);
        assert_eq!(f.at(1, 1, 0), 3.0);
        assert_eq!(f.position(1, 1, 0), [1.0, 1.0, 0.0]);
    }

    /// The field rises by 1 per metre in x and 2 per metre in y, so its
    /// gradient is (1, 2, 0) everywhere, flat z included.
    #[test]
    fn gradient_of_a_plane_is_its_slope() {
        let f = square();
        assert_eq!(f.gradient([0, 0, 0]), [1.0, 2.0, 0.0]);
        assert_eq!(f.gradient([1, 1, 0]), [1.0, 2.0, 0.0]);
    }

    /// Particles at the fill density read about 1 deep in the water, even
    /// right against a wall (each particle near one is mirrored beyond it),
    /// and 0 well up in the air.
    #[test]
    fn particle_density_is_one_in_water_and_zero_in_air() {
        let g = Grid::new(8, 8, 1, 0.1, Boundaries::closed()).expect("valid grid");
        let mut water = Vec::new();
        for j in 0..8 {
            for i in 0..16 {
                water.push(Particle {
                    position: [0.025 + 0.05 * i as f64, 0.025 + 0.05 * j as f64, 0.05],
                    velocity: [0.0; 3],
                });
            }
        }
        let f = particle_density(&g, &water, 4, 2, 0.1);
        let middle = f.sample([0.4, 0.15, 0.05]);
        let wall = f.sample([0.0, 0.15, 0.05]);
        assert!((middle - 1.0).abs() < 0.05, "middle {middle}");
        assert!((wall - 1.0).abs() < 0.05, "wall {wall}");
        assert_eq!(f.sample([0.4, 0.7, 0.05]), 0.0);
    }

    /// Deep narrow-band interior cells with zero particles still read density
    /// 1.0 so the rendered surface stays solid instead of hollow, while air
    /// cells stay at 0.0.
    #[test]
    fn particle_density_narrow_band_fills_interior_cavity_only() {
        let g = Grid::new(4, 4, 1, 0.1, Boundaries::closed()).expect("valid");
        let mut interior = vec![false; g.cell_count()];
        interior[g.cell(1, 1, 0)] = true;
        let f = particle_density_narrow_band(&g, &[], &interior, 4, 2, 0.1);
        assert_eq!(f.sample([0.15, 0.15, 0.05]), 1.0);
        assert_eq!(f.sample([0.35, 0.35, 0.05]), 0.0);
    }
}
