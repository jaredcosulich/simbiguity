//! What can be measured about the water: its volume (three ways), its
//! depth, its pressure, its speed and energy, and where its surface is.
//! These read the simulation and never change it.

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::float;

use super::motion::dot3;
use super::{transfer, Liquid};
use crate::poisson::cell_divergence;

impl Liquid {
    /// The water's volume, m³: particles × volume per particle, plus any deep
    /// grid-only interior cells kept by narrow-band FLIP.
    pub fn volume(&self) -> f64 {
        let h = self.grid.spacing();
        let interior = self.state.interior.iter().filter(|&&v| v).count() as f64;
        self.state.particles.len() as f64 * self.particle_volume() + interior * h * h * h
    }

    /// The volume of the cells the water occupies, m³. Unlike
    /// [`Liquid::volume`], this would grow if the particles spread apart
    /// and shrink if they bunched up, so it is the honest measure of
    /// whether the water keeps its volume as it moves.
    pub fn occupied_volume(&self) -> f64 {
        let h = self.grid.spacing();
        self.state.liquid.iter().filter(|&&l| l).count() as f64 * h * h * h
    }

    /// The volume inside the water's drawn surface, m³: the region where
    /// the smoothed particle density ([`crate::surface::particle_density`],
    /// four samples per cell, bumps one cell wide) is at least ½. This is
    /// the volume a learner *sees*, and it is what shrinks if the particles
    /// bunch up and grows if they spread out.
    pub fn surface_volume(&self) -> f64 {
        let field = crate::surface::particle_density_narrow_band(
            &self.grid,
            &self.state.particles,
            &self.state.interior,
            self.particles_per_cell(),
            4,
            self.grid.spacing(),
        );
        let inside = field.values.iter().filter(|&&v| v >= 0.5).count() as f64;
        let mut sample = 1.0;
        for a in 0..3 {
            sample *= if field.dims[a] > 1 {
                field.spacing
            } else {
                self.grid.spacing()
            };
        }
        inside * sample
    }

    /// Extracts the 3D free-surface triangle mesh (positions, outward unit
    /// normals, and triangle indices) where the smoothed particle density
    /// equals `iso` (typically `0.5`). Returns an empty mesh for 2D grids.
    pub fn surface_mesh(
        &self,
        samples_per_cell: usize,
        radius: f64,
        iso: f64,
    ) -> crate::surface::SurfaceMesh {
        crate::surface::extract_surface(
            &self.grid,
            &self.state.particles,
            &self.state.interior,
            self.particles_per_cell(),
            samples_per_cell,
            radius,
            iso,
        )
    }

    /// The depth of water above the floor in column `(i, k)`, metres: the
    /// water's volume in that column spread evenly over its footprint.
    /// Measured this way, the height varies smoothly as particles come and
    /// go, rather than jumping a whole cell at a time.
    pub fn column_depth(&self, i: usize, k: usize) -> f64 {
        let h = self.grid.spacing();
        let ny = self.grid.dims()[1];
        let interior_cells = (0..ny)
            .filter(|&j| self.state.interior[self.grid.cell(i, j, k)])
            .count();
        let count = self
            .state
            .particles
            .iter()
            .filter(|p| {
                let gi = p.position[0] / h;
                let gk = p.position[2] / h;
                gi >= i as f64 && gi < (i + 1) as f64 && gk >= k as f64 && gk < (k + 1) as f64
            })
            .count();
        interior_cells as f64 * h + count as f64 * self.particle_volume() / (h * h)
    }

    /// The pressure in cell `ijk`, pascals above atmospheric: `ρ·φ/dt`.
    pub fn pressure_pa(&self, ijk: [usize; 3]) -> f64 {
        let c = self.grid.cell(ijk[0], ijk[1], ijk[2]);
        self.state.pressure[c] * self.params.density / self.params.dt
    }

    /// The grid's velocity at `p`, m/s.
    pub fn velocity_at(&self, p: [f64; 3]) -> [f64; 3] {
        self.grid.velocity_at(&self.state.u, p)
    }

    /// The fastest water speed (over particles and deep interior cells), m/s.
    pub fn max_speed(&self) -> f64 {
        let mut fastest = self
            .state
            .particles
            .iter()
            .map(|p| float::sqrt(dot3(p.velocity, p.velocity)))
            .fold(0.0, f64::max);
        for (c, &is_int) in self.state.interior.iter().enumerate() {
            if is_int {
                let v = self
                    .grid
                    .velocity_at(&self.state.u, self.grid.cell_centre(self.grid.cell_ijk(c)));
                fastest = fastest.max(float::sqrt(dot3(v, v)));
            }
        }
        fastest
    }

    /// The largest divergence in any water cell, 1/s.
    pub fn max_divergence(&self) -> f64 {
        (0..self.grid.cell_count())
            .filter(|&c| self.state.liquid[c])
            .map(|c| float::abs(cell_divergence(&self.grid, &self.state.u, c)))
            .fold(0.0, f64::max)
    }

    /// Kinetic energy of the water, joules (per metre of depth in 2D times
    /// the cell depth): `½·m·v²` summed over particles and deep interior cells.
    pub fn kinetic_energy(&self) -> f64 {
        let m = self.particle_volume() * self.params.density;
        let mut ke: f64 = self
            .state
            .particles
            .iter()
            .map(|p| 0.5 * m * dot3(p.velocity, p.velocity))
            .sum();
        let h = self.grid.spacing();
        let cell_mass = h * h * h * self.params.density;
        for (c, &is_int) in self.state.interior.iter().enumerate() {
            if is_int {
                let v = self
                    .grid
                    .velocity_at(&self.state.u, self.grid.cell_centre(self.grid.cell_ijk(c)));
                ke += 0.5 * cell_mass * dot3(v, v);
            }
        }
        ke
    }

    /// Computes the level set into `out` using `scratch_counts` without allocating.
    pub fn level_into(&self, out: &mut [f64], scratch_counts: &mut [usize]) {
        compute_level_into(
            &self.grid,
            &self.state.particles,
            &self.state.interior,
            self.particles_per_cell(),
            out,
            scratch_counts,
        );
    }

    /// Where the surface is, one number per cell: `½ − f`, where `f` is how
    /// full the cell is: `1` for deep interior cells, or the particles counted
    /// in it over the number a full cell holds, at most 1. Negative in the
    /// water, positive in the air. Between a full cell (−½) and an empty one
    /// above it (+½) the level crosses zero exactly on the face between
    /// them, which is where the surface of a full cell is.
    pub fn level(&self) -> Vec<f64> {
        let cells = self.grid.cell_count();
        let mut out = vec![0.0; cells];
        let mut counts = vec![0usize; cells];
        self.level_into(&mut out, &mut counts);
        out
    }

    /// How crowded each cell is, 1 meaning the fill density: the
    /// particles' tent weights summed at the cell centre, divided by the
    /// particles a full cell holds.
    pub fn crowding(&self) -> Vec<f64> {
        transfer::crowding(&self.grid, &self.state.particles, self.particles_per_cell())
    }
}

/// Computes the level set into `out` using `scratch_counts` without allocating.
pub(super) fn compute_level_into(
    grid: &crate::grid::Grid,
    particles: &[super::Particle],
    interior: &[bool],
    per_cell: usize,
    out: &mut [f64],
    scratch_counts: &mut [usize],
) {
    transfer::fill_fractions_narrow_band_into(
        grid,
        particles,
        interior,
        per_cell,
        scratch_counts,
        out,
    );
    for v in out.iter_mut() {
        *v = 0.5 - *v;
    }
}

#[cfg(test)]
mod tests {
    use crate::flip::{Liquid, LiquidParams};

    /// A 2D box of 10 × 10 cells of 10 cm, with the bottom 3 rows filled.
    fn pool() -> Liquid {
        let mut l = Liquid::new(LiquidParams::water(10, 10, 1, 0.1, 0.01)).expect("valid");
        l.fill_box([0.0; 3], [1.0, 0.3, 1.0]);
        l
    }

    /// The level is −½ in a full cell and +½ in an empty one, so between
    /// the top full row and the empty row above it, it crosses zero exactly
    /// on the face between them: the water's surface, at 30 cm.
    #[test]
    fn level_is_minus_a_half_in_water_and_plus_a_half_in_air() {
        let l = pool();
        let level = l.level();
        let g = l.grid();
        assert_eq!(level[g.cell(4, 2, 0)], -0.5);
        assert_eq!(level[g.cell(4, 3, 0)], 0.5);
    }

    /// Each column of 3 full cells of 10 cm holds 30 cm of water, measured
    /// by counting its particles; an empty box has none.
    #[test]
    fn column_depth_is_the_water_above_the_floor() {
        let l = pool();
        assert!((l.column_depth(4, 0) - 0.3).abs() < 1e-12);
        let empty = Liquid::new(LiquidParams::water(4, 4, 1, 0.1, 0.01)).expect("valid");
        assert_eq!(empty.column_depth(1, 0), 0.0);
    }

    /// Still water has no kinetic energy and no fastest speed. Set every
    /// particle moving at 2 m/s and the energy is ½mv² summed: 30 cells ×
    /// 1 kg-per-litre × 1 litre of cell (10 cm × 10 cm × 10 cm) × ½ × 4 =
    /// 60 J, and the fastest speed is 2 m/s.
    #[test]
    fn kinetic_energy_is_half_m_v_squared() {
        let mut l = pool();
        assert_eq!(l.kinetic_energy(), 0.0);
        assert_eq!(l.max_speed(), 0.0);
        for p in &mut l.state.particles {
            p.velocity = [2.0, 0.0, 0.0];
        }
        assert!((l.kinetic_energy() - 60.0).abs() < 1e-9);
        assert_eq!(l.max_speed(), 2.0);
    }

    /// Three ways to measure the water agree on a fresh fill: counting
    /// particles, counting wet cells, and the volume inside the drawn
    /// surface are all 30 cells × 1 litre = 0.03 m³ (the last to within a
    /// sample row, since the surface is found on a lattice).
    #[test]
    fn the_three_volumes_agree_on_a_fresh_fill() {
        let l = pool();
        assert!((l.volume() - 0.03).abs() < 1e-12);
        assert!((l.occupied_volume() - 0.03).abs() < 1e-12);
        assert!(
            (l.surface_volume() - 0.03).abs() <= 0.0026,
            "{}",
            l.surface_volume()
        );
    }

    /// Before any step the water has no velocity and no pressure, so its
    /// largest divergence is zero and the pressure anywhere reads 0 Pa.
    #[test]
    fn a_fresh_fill_has_no_divergence_or_pressure() {
        let l = pool();
        assert_eq!(l.max_divergence(), 0.0);
        assert_eq!(l.pressure_pa([3, 0, 0]), 0.0);
        assert_eq!(l.velocity_at([0.5, 0.1, 0.05]), [0.0; 3]);
    }

    /// An evenly filled pool is exactly as crowded as it should be inside;
    /// the crowding measure reads about 1 well below the surface.
    #[test]
    fn crowding_of_a_fresh_fill_is_about_one() {
        let l = pool();
        let c = l.crowding()[l.grid().cell(5, 1, 0)];
        assert!((c - 1.0).abs() < 0.3, "crowding {c}");
    }

    /// `level_into` writes the same per-cell level values as `level` into
    /// caller-owned buffers without reallocating them across repeated calls.
    #[test]
    fn level_into_matches_level_and_reuses_buffers() {
        let l = pool();
        let expected = l.level();
        let cells = l.grid().cell_count();
        let mut out = alloc::vec![99.0; cells];
        let mut counts = alloc::vec![7usize; cells];
        l.level_into(&mut out, &mut counts);
        assert_eq!(out, expected);
    }

    /// `Liquid::surface_mesh` extracts a non-empty 3D iso-surface mesh for a
    /// filled 3D liquid and returns an empty mesh for a 2D liquid.
    #[test]
    fn surface_mesh_extracts_3d_free_surface_and_is_empty_in_2d() {
        let mut l3 = Liquid::new(LiquidParams::water(6, 6, 6, 0.05, 0.01)).expect("valid 3d");
        l3.fill_box([0.0; 3], [0.3, 0.15, 0.3]);
        let mesh3 = l3.surface_mesh(1, l3.grid().spacing() * 1.6, 0.5);
        assert!(mesh3.triangle_count() > 0, "expected 3D surface triangles");
        assert_eq!(mesh3.positions.len(), mesh3.normals.len());

        let l2 = pool();
        let mesh2 = l2.surface_mesh(1, l2.grid().spacing() * 1.6, 0.5);
        assert_eq!(mesh2.triangle_count(), 0);
    }
}
