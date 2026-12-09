//! Liquid water with a free surface: FLIP/PIC particles on the MAC grid.
//!
//! Smoke fills its whole box, so a grid alone can carry it. Water does not:
//! it has a **surface**, with air above it, and that surface moves, splashes
//! and breaks. This module tracks the water with **particles** and uses the
//! grid only for the step a grid is good at, the pressure solve.
//!
//! Each step (Zhu & Bridson, *Animating Sand as a Fluid*, SIGGRAPH 2005):
//!
//! 1. **Particles to grid.** Every particle shares its velocity with the
//!    nearby faces, weighted by distance (a "tent" weight). Any cell that
//!    holds a particle is a **liquid** cell; the rest are air.
//! 2. **Gravity** pulls every face down by `g·dt`.
//! 3. **Project** ([`crate::poisson`]): the same pressure solve as for
//!    smoke, except that air cells are held at zero pressure. That is the
//!    whole free-surface boundary condition: the air pushes on the water
//!    with atmospheric pressure, which we call zero.
//! 4. **Extrapolate** the new velocity a few cells into the air, so a
//!    particle near the surface reads a sensible velocity.
//! 5. **Grid to particles.** Each particle takes its new velocity back from
//!    the grid, blending two recipes (see [`LiquidParams::flip_ratio`]).
//! 6. **Move** the particles through the grid's velocity (second-order
//!    Runge–Kutta), keeping them out of walls and solid cells, and removing
//!    those that fall into a drain.
//!
//! **FLIP or PIC?** *PIC* (particle-in-cell, Harlow 1964) gives each
//! particle the grid velocity outright. Averaging onto the grid and back
//! smooths the flow every step, so PIC water feels like honey. *FLIP*
//! (fluid-implicit-particle, Brackbill & Ruppel 1986) adds only the grid's
//! *change* in velocity to what the particle already had, so nothing is
//! smoothed away, but the noise the averaging would have removed stays too.
//! A blend of about 95 % FLIP and 5 % PIC is the standard compromise.
//!
//! The water's volume is the number of particles times the volume each one
//! stands for, so pouring and draining are exact bookkeeping; see
//! [`crate::emitters`].

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_core::{FixedClock, Rng, Seconds};
use simbiguity_math::float;

use crate::emitters::{Drain, Splash, Tap};
use crate::error::FluidError;
use crate::grid::Grid;
use crate::poisson::{project_with_sources, PressureSystem, SolveStats};

mod extrapolate;
mod measure;
mod motion;
mod sparse;
mod transfer;
mod types;

use extrapolate::{extrapolate, face_touches_mask, faces_touching_liquid};
use motion::{
    cell_of, dot3, mark_liquid_mask, move_particles, rebalance_narrow_band, seed_cell_particles,
    sub3, subcell_occupancy,
};
use sparse::{active_bounds, SparseDomain};
use transfer::{advect_interior_faces, crowding_sources_narrow_band, particles_to_grid};
pub use types::{LiquidInput, LiquidParams, LiquidState, Particle, WATER_DENSITY};

/// Liquid water in a box.
#[derive(Debug, Clone, PartialEq)]
pub struct Liquid {
    params: LiquidParams,
    grid: Grid,
    state: LiquidState,
    taps: Vec<Tap>,
    /// Particle-volumes each tap still owes (carried between steps).
    owed: Vec<f64>,
    drains: Vec<Drain>,
    pending: Vec<LiquidInput>,
    rng: Rng,
    clock: FixedClock,
}

impl Liquid {
    /// An empty box: no water yet. Fill it with [`LiquidInput::Fill`] or
    /// [`Liquid::fill_box`], or turn on a tap.
    pub fn new(params: LiquidParams) -> Result<Liquid, FluidError> {
        params.validate()?;
        let grid = Grid::new(
            params.nx,
            params.ny,
            params.nz,
            params.cell_size,
            params.boundaries,
        )?;
        let cells = grid.cell_count();
        let u = [
            vec![0.0; grid.face_dims(0).iter().product()],
            vec![0.0; grid.face_dims(1).iter().product()],
            vec![0.0; grid.face_dims(2).iter().product()],
        ];
        Ok(Liquid {
            state: LiquidState {
                particles: Vec::new(),
                u,
                liquid: vec![false; cells],
                interior: vec![false; cells],
                pressure: vec![0.0; cells],
                time: 0.0,
                steps: 0,
                poured: 0.0,
                drained: 0.0,
                last_solve: SolveStats::default(),
            },
            taps: Vec::new(),
            owed: Vec::new(),
            drains: Vec::new(),
            pending: Vec::new(),
            rng: Rng::new(params.seed),
            clock: FixedClock::new(Seconds(params.dt)).with_max_steps(u32::MAX),
            grid,
            params,
        })
    }

    /// The parameters it was built with.
    pub fn params(&self) -> &LiquidParams {
        &self.params
    }

    /// The grid (size, spacing, solids).
    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    /// The water and the fields of the last step.
    pub fn fields(&self) -> &LiquidState {
        &self.state
    }

    /// The water's particles.
    pub fn particles(&self) -> &[Particle] {
        &self.state.particles
    }

    /// The taps that are running.
    pub fn taps(&self) -> &[Tap] {
        &self.taps
    }

    /// The open drains.
    pub fn drains(&self) -> &[Drain] {
        &self.drains
    }

    /// Makes every cell whose centre lies in `[lo, hi]` solid (a wall, a
    /// basin's side, a rock). Water already there is removed. Returns the
    /// number of cells made solid.
    pub fn add_solid_box(&mut self, lo: [f64; 3], hi: [f64; 3]) -> usize {
        let count = self.grid.add_solid_box(lo, hi);
        let grid = &self.grid;
        self.state
            .particles
            .retain(|p| cell_of(grid, p.position).is_some_and(|c| !grid.solids()[c]));
        for (c, is_int) in self.state.interior.iter_mut().enumerate() {
            if grid.solids()[c] {
                *is_int = false;
            }
        }
        self.mark_liquid();
        count
    }

    /// The volume one particle stands for, m³: a cell's volume divided by
    /// the particles a full cell holds.
    pub fn particle_volume(&self) -> f64 {
        let h = self.grid.spacing();
        h * h * h / self.particles_per_cell() as f64
    }

    /// Particles in a freshly filled cell: `particles_per_axis` to the power
    /// of the number of active axes.
    pub fn particles_per_cell(&self) -> usize {
        let m = self.params.particles_per_axis;
        (0..3)
            .filter(|&a| self.grid.active(a))
            .fold(1, |n, _| n * m)
    }

    /// Fills `[lo, hi]` with still water now: `particles_per_axis` particles
    /// per cell per axis, each jittered (by the seeded generator) inside
    /// its own sub-cell so the water has no grid-shaped pattern. Cells that
    /// are solid, and sub-cells already holding water, are skipped. Returns
    /// the number of particles added.
    pub fn fill_box(&mut self, lo: [f64; 3], hi: [f64; 3]) -> usize {
        let m = self.params.particles_per_axis;
        let occupied = subcell_occupancy(&self.grid, m, &self.state.particles);
        let mut added = 0;
        for c in 0..self.grid.cell_count() {
            if self.grid.solids()[c] || self.state.interior[c] {
                continue;
            }
            added += seed_cell_particles(
                &self.grid,
                c,
                m,
                &occupied,
                &mut self.rng,
                &mut self.state.particles,
                |p| (0..3).all(|a| p[a] >= lo[a] && p[a] <= hi[a]),
                |_| [0.0; 3],
            );
        }
        self.mark_liquid();
        added
    }

    /// Marks each non-solid cell holding a particle or marked as deep
    /// narrow-band interior as liquid.
    fn mark_liquid(&mut self) {
        mark_liquid_mask(
            &self.grid,
            &self.state.particles,
            &self.state.interior,
            &mut self.state.liquid,
        );
    }

    /// Advances one fixed step of `params.dt` seconds.
    pub fn advance(&mut self) -> SolveStats {
        let dt = self.params.dt;
        let pending = core::mem::take(&mut self.pending);
        for input in pending {
            self.apply_now(input);
        }
        self.pour(dt);

        // 1. Particles to grid (plus semi-Lagrangian grid advection for deep
        //    interior cells in narrow-band mode), and classify liquid cells.
        let (mut u, mut weight) = particles_to_grid(&self.grid, &self.state.particles);
        if self.params.narrow_band_cells > 0 {
            advect_interior_faces(
                &self.grid,
                &self.state.u,
                &self.state.interior,
                &mut u,
                &mut weight,
                dt,
            );
        }
        self.mark_liquid();
        for (a, field) in u.iter_mut().enumerate() {
            let valid: Vec<bool> = weight[a].iter().map(|w| *w > 0.0).collect();
            extrapolate(&self.grid, a, field, valid);
            self.grid.impose(a, field);
        }
        let saved = u.clone();

        // 2. Gravity.
        if self.grid.active(1) {
            let g = self.params.gravity * dt;
            u[1].iter_mut().for_each(|v| *v -= g);
            self.grid.impose(1, &mut u[1]);
        }

        // 3. Pressure, with zero pressure in the air, placed where the
        //    surface really crosses between cells (the ghost-fluid method).
        //    When liquid occupies a small sub-region of a large box, solve
        //    only over its padded active bounding box.
        let sources = crowding_sources_narrow_band(
            &self.grid,
            &self.state.particles,
            &self.state.interior,
            self.particles_per_cell(),
            &self.state.liquid,
            self.params.density_correction,
            dt,
        );
        let stats = self.project_liquid(&mut u, &sources);
        self.state.last_solve = stats;

        // 4. Extend the new velocity into the air.
        for (a, field) in u.iter_mut().enumerate() {
            let valid = faces_touching_liquid(&self.grid, &self.state.liquid, a);
            extrapolate(&self.grid, a, field, valid);
            self.grid.impose(a, field);
        }

        // 5. Grid to particles: FLIP/PIC blend.
        let flip = self.params.flip_ratio;
        for p in &mut self.state.particles {
            let pic = self.grid.velocity_at(&u, p.position);
            let before = self.grid.velocity_at(&saved, p.position);
            for a in 0..3 {
                let flip_v = p.velocity[a] + (pic[a] - before[a]);
                p.velocity[a] = if self.grid.active(a) {
                    flip * flip_v + (1.0 - flip) * pic[a]
                } else {
                    0.0
                };
            }
        }
        self.state.u = u;

        // 6. Move the particles.
        let lost = move_particles(
            &self.grid,
            &self.state.u,
            &self.drains,
            &mut self.state.particles,
            dt,
        );
        self.state.drained += lost as f64 * self.particle_volume();

        // 7. Narrow-band rebalance: reseed interior cells near the surface and
        //    cull particles deeper than `narrow_band_cells + 1` from air.
        if self.params.narrow_band_cells > 0 {
            let drained_int = rebalance_narrow_band(
                &self.grid,
                &self.state.u,
                &mut self.state.liquid,
                &mut self.state.interior,
                &mut self.state.particles,
                &self.drains,
                self.params.particles_per_axis,
                self.params.narrow_band_cells,
                dt,
                &mut self.rng,
            );
            if drained_int > 0 {
                let h = self.grid.spacing();
                self.state.drained += drained_int as f64 * h * h * h;
            }
        }

        self.state.time += dt;
        self.state.steps += 1;
        stats
    }

    fn assemble_liquid_system(
        &self,
        grid: &Grid,
        liquid: &[bool],
        level: Option<&[f64]>,
    ) -> PressureSystem {
        if let Some(lvl) = level {
            PressureSystem::with_free_surface_preconditioner(
                grid,
                liquid,
                lvl,
                self.params.preconditioner,
            )
        } else {
            PressureSystem::with_liquid_preconditioner(grid, liquid, self.params.preconditioner)
        }
    }

    /// Solves the liquid pressure system. When water fills less than half of
    /// a non-periodic box, restricts the solve to a 1-cell-padded bounding box
    /// around the liquid cells for exact sparse-domain speedup.
    fn project_liquid(&mut self, u: &mut [Vec<f64>; 3], sources: &[f64]) -> SolveStats {
        let Some((lo, hi)) = active_bounds(&self.grid, &self.state.liquid) else {
            self.state.pressure.fill(0.0);
            return SolveStats {
                iterations: 0,
                residual: 0.0,
                converged: true,
            };
        };

        let level = self.params.ghost_fluid.then(|| self.level());
        if let Some(mut domain) = SparseDomain::pack(
            &self.grid,
            lo,
            hi,
            &self.state.liquid,
            &self.state.pressure,
            u,
            sources,
            level.as_deref(),
        ) {
            let system = self.assemble_liquid_system(
                &domain.grid,
                &domain.liquid,
                (!domain.level.is_empty()).then_some(domain.level.as_slice()),
            );
            let stats = project_with_sources(
                &domain.grid,
                &system,
                &mut domain.u,
                &mut domain.phi,
                &domain.sources,
                self.params.pressure_tolerance,
                self.params.max_iterations,
            );
            domain.scatter_back(&self.grid, &mut self.state.pressure, u);
            return stats;
        }

        let system = self.assemble_liquid_system(&self.grid, &self.state.liquid, level.as_deref());
        project_with_sources(
            &self.grid,
            &system,
            u,
            &mut self.state.pressure,
            sources,
            self.params.pressure_tolerance,
            self.params.max_iterations,
        )
    }

    /// Advances one step, reporting a pressure solve that did not reach
    /// its tolerance.
    pub fn try_advance(&mut self) -> Result<SolveStats, FluidError> {
        let stats = self.advance();
        if stats.converged {
            Ok(stats)
        } else {
            Err(FluidError::NotConverged {
                iterations: stats.iterations,
                residual: stats.residual,
            })
        }
    }

    fn apply_now(&mut self, input: LiquidInput) {
        match input {
            LiquidInput::Fill { lo, hi } => {
                self.fill_box(lo, hi);
            }
            LiquidInput::AddTap(t) => {
                if t.validate().is_ok() {
                    self.taps.push(t);
                    self.owed.push(0.0);
                }
            }
            LiquidInput::ClearTaps => {
                self.taps.clear();
                self.owed.clear();
            }
            LiquidInput::AddDrain(d) => self.drains.push(d),
            LiquidInput::Splash(s) => self.apply_splash(s),
        }
    }

    /// Applies a smooth velocity bump `s` to particles and any deep
    /// narrow-band interior grid faces inside its radius.
    fn apply_splash(&mut self, s: Splash) {
        if !(s.radius.is_finite() && s.radius > 0.0) {
            return;
        }
        let inv_r2 = 1.0 / (s.radius * s.radius);
        for p in &mut self.state.particles {
            let d = sub3(p.position, s.centre);
            let r2 = dot3(d, d) * inv_r2;
            if r2 < 1.0 {
                // A smooth bump: 1 at the centre, 0 at the edge.
                let w = (1.0 - r2) * (1.0 - r2);
                for a in 0..3 {
                    if self.grid.active(a) {
                        p.velocity[a] += (s.velocity[a] - p.velocity[a]) * w;
                    }
                }
            }
        }
        if self.state.interior.iter().any(|&v| v) {
            apply_splash_to_interior(&self.grid, &self.state.interior, &mut self.state.u, s);
        }
    }

    /// Each tap adds the particles it owes for this step, scattered (by the
    /// seeded generator) across its spout.
    fn pour(&mut self, dt: f64) {
        let pv = self.particle_volume();
        let size = self.grid.size();
        for (t, owed) in self.taps.iter().zip(self.owed.iter_mut()) {
            *owed += t.rate * dt / pv;
            // Whole particles only; the remainder waits for the next step.
            let count = float::floor(*owed);
            *owed -= count;
            let mut placed = 0.0;
            while placed < count {
                let mut p = t.centre;
                for (a, coord) in p.iter_mut().enumerate() {
                    if self.grid.active(a) {
                        *coord += self.rng.range(-t.radius, t.radius);
                    } else {
                        *coord = 0.5 * size[a];
                    }
                }
                if let Some(c) = cell_of(&self.grid, p) {
                    if !self.grid.solids()[c] {
                        self.state.particles.push(Particle {
                            position: p,
                            velocity: t.velocity,
                        });
                        self.state.poured += pv;
                    }
                }
                placed += 1.0;
            }
        }
    }
}

impl simbiguity_core::Simulation for Liquid {
    type State = LiquidState;
    type Input = LiquidInput;

    /// Advances by `dt` of simulated time in whole fixed steps.
    fn step(&mut self, dt: Seconds) {
        let count = self.clock.advance(dt);
        for _ in 0..count.steps {
            self.advance();
        }
    }

    fn apply(&mut self, input: LiquidInput) {
        self.pending.push(input);
    }

    fn state(&self) -> &LiquidState {
        &self.state
    }
}

impl simbiguity_core::Snapshot for Liquid {
    type Snapshot = Liquid;

    fn snapshot(&self) -> Liquid {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Liquid) {
        *self = snapshot.clone();
    }
}

/// Applies splash `s` to every grid face bordering a deep narrow-band
/// `interior` cell, then re-imposes wall boundary conditions.
fn apply_splash_to_interior(grid: &Grid, interior: &[bool], u: &mut [Vec<f64>; 3], s: Splash) {
    let inv_r2 = 1.0 / (s.radius * s.radius);
    for (a, field) in u.iter_mut().enumerate() {
        if !grid.active(a) {
            continue;
        }
        for (f, v) in field.iter_mut().enumerate() {
            let ijk = grid.face_ijk(a, f);
            if !face_touches_mask(grid, interior, a, ijk) {
                continue;
            }
            let p = crate::advect::face_position(grid, a, ijk);
            let d = sub3(p, s.centre);
            let r2 = dot3(d, d) * inv_r2;
            if r2 < 1.0 {
                let w = (1.0 - r2) * (1.0 - r2);
                *v += (s.velocity[a] - *v) * w;
            }
        }
        grid.impose(a, field);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emitters::{Drain, Splash};
    use simbiguity_core::{Simulation, Snapshot};
    use std::vec::Vec;

    const G: f64 = 9.81;

    fn liquid(params: LiquidParams) -> Liquid {
        Liquid::new(params).expect("valid liquid parameters")
    }

    /// The mean depth of the columns `cols`, metres.
    fn mean_depth(l: &Liquid, cols: core::ops::Range<usize>) -> f64 {
        let n = cols.len() as f64;
        cols.map(|i| l.column_depth(i, 0)).sum::<f64>() / n
    }

    /// A tall column of still water, 2D, with cells sized so that the
    /// bottom cell's centre sits exactly 1 m below the surface: 50½ cells of
    /// h = 1/50.5 m.
    fn one_metre_column() -> Liquid {
        let h = 1.0 / 50.5;
        let mut l = liquid(LiquidParams::water(10, 60, 1, h, 0.005));
        l.fill_box([0.0; 3], [10.0 * h, 51.0 * h, 1.0]);
        l
    }

    /// Hydrostatics, the first law of fluid statics: pressure grows with
    /// depth as p = ρgh, because each layer holds up the weight of the water
    /// above it. One metre under still water that is 1000 × 9.81 × 1 =
    /// 9810 Pa above the air's pressure, about a tenth of an atmosphere.
    #[test]
    fn still_water_pressure_at_one_metre() {
        let mut l = one_metre_column();
        for _ in 0..10 {
            l.advance();
        }
        let p = l.pressure_pa([5, 0, 0]);
        assert!((p - 9810.0).abs() <= 0.02 * 9810.0, "pressure {p} Pa");
    }

    /// Water at rest must stay at rest: no current may appear from
    /// nothing. Particles sit at random spots inside their cells, so a
    /// surface measured from them could look a hair higher in one column
    /// than the next and set the water sloshing; counting particles per cell
    /// reads it dead level, and after 200 steps nothing moves faster than
    /// 0.1 mm/s.
    #[test]
    fn still_water_stays_still() {
        let mut l = one_metre_column();
        for _ in 0..200 {
            l.advance();
        }
        assert!(l.max_speed() <= 1e-4, "fastest {} m/s", l.max_speed());
    }

    /// A dam break: a block of water collapses, races across the floor,
    /// slams into the far wall and sloshes back. Each particle carries a
    /// fixed volume, but if they bunched up the water would visibly shrink.
    /// After 500 steps of violent flow the volume inside the surface is
    /// within 2 % of where it started.
    #[test]
    fn liquid_volume_is_conserved() {
        let mut p = LiquidParams::water(40, 30, 1, 0.02, 0.005);
        p.seed = 3;
        let mut l = liquid(p);
        l.fill_box([0.0; 3], [0.3, 0.4, 1.0]);
        let v0 = l.surface_volume();
        for _ in 0..500 {
            l.advance();
        }
        let ratio = l.surface_volume() / v0;
        assert!((ratio - 1.0).abs() <= 0.02, "volume ratio {ratio}");
    }

    /// Torricelli's law (1643): water leaves a hole at depth h at
    /// √(2gh), the speed of a stone dropped from the surface, because the
    /// pressure ρgh at the hole turns into ½ρv². Half a metre down that is
    /// √(2 × 9.81 × 0.5) = 3.13 m/s. The level falls as the tank drains,
    /// so each sample is compared with √(2gh) for the head at that moment
    /// and the average ratio is scaled back to h = 0.5 m. The jet speed is
    /// read from the fastest tenth of the water just past the hole, its
    /// core, since the edges of a jet are slowed by mixing.
    #[test]
    fn torricelli_jet_from_half_a_metre() {
        let (h, dt, floor, hole) = (0.01, 0.001, 0.3, 0.04);
        let mut l = liquid(LiquidParams::water(100, 100, 1, h, dt));
        l.add_solid_box([0.0; 3], [0.64, floor, 1.0]);
        l.add_solid_box([0.6, floor + hole, 0.0], [0.64, 1.0, 1.0]);
        l.fill_box([0.0, floor, 0.0], [0.6, floor + hole / 2.0 + 0.5, 1.0]);
        l.apply(LiquidInput::AddDrain(Drain {
            lo: [0.64, 0.0, 0.0],
            hi: [1.0, 0.05, 1.0],
        }));
        let mut ratios = Vec::new();
        for s in 1..=450 {
            l.advance();
            if s >= 150 && s % 50 == 0 {
                let head = mean_depth(&l, 2..50) - hole / 2.0;
                let mut jet: Vec<f64> = l
                    .particles()
                    .iter()
                    .filter(|q| {
                        q.position[0] > 0.66 && q.position[0] < 0.76 && q.position[1] > floor - 0.1
                    })
                    .map(|q| q.velocity[0])
                    .collect();
                assert!(!jet.is_empty(), "no jet at step {s}");
                jet.sort_by(f64::total_cmp);
                ratios.push(jet[jet.len() * 9 / 10] / float::sqrt(2.0 * G * head));
            }
        }
        let ratio = ratios.iter().sum::<f64>() / ratios.len() as f64;
        let speed = ratio * float::sqrt(2.0 * G * 0.5);
        assert!(
            (speed - 3.13).abs() <= 0.05 * 3.13,
            "jet {speed} m/s, ratios {ratios:?}"
        );
    }

    /// Long waves in shallow water all travel at √(gh), whatever their
    /// shape: 0.990 m/s in 10 cm of water. The wave here is a seiche, the
    /// slosh of a 1 m tray whose surface starts tilted 15 mm (1.5 cells) up at
    /// one end so the crest stays resolved above the ghost-fluid `THETA_MIN`
    /// floor as it damps: it crosses the tray and back in one period T, so its
    /// speed is 2L/T. The tilt is counted as having changed sign only once it
    /// is 0.5 mm past level, so the jitter of single particles near zero does
    /// not count as an extra swing.
    #[test]
    fn shallow_wave_speed_in_ten_centimetres() {
        let (len, depth, a, h) = (1.0, 0.1, 0.015, 0.01);
        let nx = 100;
        let mut l = liquid(LiquidParams::water(nx, 20, 1, h, h / 4.0));
        for i in 0..nx {
            let x = (i as f64 + 0.5) * h;
            let top = depth + a * float::cos(core::f64::consts::PI * x / len);
            l.fill_box(
                [i as f64 * h, 0.0, 0.0],
                [(i + 1) as f64 * h - 1e-9, top, 1.0],
            );
        }
        let q = nx / 4;
        let tilt = |l: &Liquid| mean_depth(l, 0..q) - mean_depth(l, nx - q..nx);
        let mut sign = 1.0;
        let mut crossings = Vec::new();
        for _ in 0..1800 {
            l.advance();
            let e = tilt(&l);
            if e * sign < -0.0005 {
                sign = -sign;
                crossings.push(l.fields().time);
            }
        }
        assert!(crossings.len() >= 3, "crossings {crossings:?}");
        let n = crossings.len();
        let period = 2.0 * (crossings[n - 1] - crossings[0]) / (n - 1) as f64;
        let speed = 2.0 * len / period;
        // √(g·h) = √(9.81 × 0.1) = 0.990 m/s.
        let expected = 0.99;
        assert!((float::sqrt(G * depth) - expected).abs() < 0.001);
        assert!(
            (speed - expected).abs() <= 0.05 * expected,
            "speed {speed} m/s, crossings {crossings:?}"
        );
    }

    /// Two tanks joined at the bottom, one filled to 40 cm and the other
    /// to 15 cm: the deeper side pushes harder at the bottom, so water flows
    /// across until both surfaces are at the same height (the principle of
    /// a water level, and of a U-tube). They overshoot and slosh for a
    /// while; averaged over the sixth second they agree to within 1 cm.
    #[test]
    fn water_finds_its_level() {
        let mut p = LiquidParams::water(40, 30, 1, 0.02, 0.005);
        p.seed = 2;
        let mut l = liquid(p);
        l.add_solid_box([0.38, 0.1, 0.0], [0.42, 0.6, 1.0]);
        l.fill_box([0.0; 3], [0.38, 0.4, 1.0]);
        l.fill_box([0.42, 0.0, 0.0], [0.8, 0.15, 1.0]);
        l.fill_box([0.0; 3], [0.8, 0.1, 1.0]);
        let gap = |l: &Liquid| mean_depth(l, 2..17) - mean_depth(l, 23..38);
        assert!(gap(&l) > 0.2, "starts uneven");
        for _ in 0..1000 {
            l.advance();
        }
        let mut total = 0.0;
        for _ in 0..200 {
            l.advance();
            total += gap(&l);
        }
        let mean = total / 200.0;
        assert!(mean.abs() < 0.01, "left − right {mean} m");
    }

    /// Determinism: run a pour, take a snapshot, run on; then restore the
    /// snapshot and run the same steps again. Every particle must land on
    /// exactly the same bits, which is what lets a puzzle be checked, a
    /// step undone or a replay match the original.
    #[test]
    fn liquid_snapshot_restore_replay_is_bit_identical() {
        let mut l = liquid(LiquidParams::water(16, 16, 1, 0.05, 0.01));
        l.fill_box([0.0; 3], [0.4, 0.2, 1.0]);
        l.apply(LiquidInput::AddTap(Tap {
            centre: [0.6, 0.7, 0.0],
            radius: 0.03,
            velocity: [0.0, -1.0, 0.0],
            rate: 0.002,
        }));
        for _ in 0..20 {
            l.advance();
        }
        let snap = l.snapshot();
        for _ in 0..30 {
            l.advance();
        }
        let bits = |l: &Liquid| -> Vec<u64> {
            l.particles()
                .iter()
                .flat_map(|p| p.position.into_iter().chain(p.velocity).map(f64::to_bits))
                .collect()
        };
        let first = (bits(&l), l.fields().time.to_bits());
        l.restore(&snap);
        for _ in 0..30 {
            l.advance();
        }
        assert!(!first.0.is_empty());
        assert_eq!(first, (bits(&l), l.fields().time.to_bits()));
    }

    /// `LiquidParams::water` defaults to the geometric multigrid pressure
    /// preconditioner (matching `FluidParams::air` and `Preconditioner::default()`)
    /// while keeping full-particle fills (`narrow_band_cells == 0`) so small
    /// boxes do not silently pay for MIC(0) without overriding particle layout.
    #[test]
    fn liquid_params_water_defaults_to_multigrid() {
        let water = LiquidParams::water(16, 16, 1, 0.05, 0.01);
        let air = crate::params::FluidParams::air(16, 16, 1, 0.05, 0.01);
        assert_eq!(
            water.preconditioner,
            crate::poisson::Preconditioner::Multigrid
        );
        assert_eq!(water.preconditioner, air.preconditioner);
        assert_eq!(
            water.preconditioner,
            crate::poisson::Preconditioner::default()
        );
        assert_eq!(water.narrow_band_cells, 0);
    }

    /// Bad numbers are refused up front with the reason, rather than
    /// producing water that explodes later: a negative cell, a FLIP share
    /// above 1, zero particles per cell.
    #[test]
    fn liquid_params_reject_unusable_numbers() {
        let ok = LiquidParams::water(4, 4, 1, 0.1, 0.01);
        assert!(ok.validate().is_ok());
        let mut p = ok.clone();
        p.cell_size = -1.0;
        assert!(Liquid::new(p).is_err());
        let mut p = ok.clone();
        p.flip_ratio = 1.5;
        assert_eq!(
            p.validate(),
            Err(FluidError::InvalidParameter("FLIP ratio (0 to 1)"))
        );
        let mut p = ok;
        p.particles_per_axis = 0;
        assert!(p.validate().is_err());
    }

    /// Filling puts `particles_per_axis` particles per cell along each
    /// axis: 2 × 2 = 4 per cell in 2D. A 4 × 2-cell block holds 32, its
    /// volume is 8 cells, and filling the same place again adds nothing.
    #[test]
    fn fill_box_places_four_particles_per_cell_in_2d() {
        let mut l = liquid(LiquidParams::water(8, 8, 1, 0.1, 0.01));
        assert_eq!(l.particles_per_cell(), 4);
        assert_eq!(l.fill_box([0.0; 3], [0.4, 0.2, 1.0]), 32);
        assert!((l.volume() - 8.0 * 0.1 * 0.1 * 0.1).abs() < 1e-12);
        assert_eq!(l.fill_box([0.0; 3], [0.4, 0.2, 1.0]), 0);
        assert!((l.occupied_volume() - l.volume()).abs() < 1e-12);
    }

    /// A tap adds water at exactly its rate: 1 litre per second for half
    /// a second is half a litre, counted in whole particles (the remainder
    /// waits for the next step), and the bookkeeping matches the particles.
    #[test]
    fn a_tap_pours_at_its_rate() {
        let mut l = liquid(LiquidParams::water(10, 10, 1, 0.1, 0.01));
        l.apply(LiquidInput::AddTap(Tap {
            centre: [0.5, 0.8, 0.0],
            radius: 0.05,
            velocity: [0.0, 0.0, 0.0],
            rate: 0.001,
        }));
        for _ in 0..50 {
            l.advance();
        }
        let poured = l.fields().poured;
        assert!(
            (poured - 0.0005).abs() <= l.particle_volume(),
            "poured {poured} m³"
        );
        assert!((l.volume() - poured).abs() < 1e-12);
        l.apply(LiquidInput::ClearTaps);
        l.advance();
        assert!(l.taps().is_empty());
    }

    /// Water that reaches a drain leaves the simulation, and the volume it
    /// took is recorded, so poured − drained always equals what is left.
    #[test]
    fn a_drain_removes_water_and_counts_it() {
        let mut l = liquid(LiquidParams::water(10, 10, 1, 0.1, 0.01));
        l.fill_box([0.0; 3], [1.0, 0.3, 1.0]);
        let v0 = l.volume();
        l.apply(LiquidInput::AddDrain(Drain {
            lo: [0.0, 0.0, 0.0],
            hi: [1.0, 0.1, 1.0],
        }));
        l.advance();
        assert_eq!(l.drains().len(), 1);
        assert!(l.fields().drained > 0.0);
        assert!((l.volume() + l.fields().drained - v0).abs() < 1e-12);
    }

    /// A splash pushes the water under it: the centre takes the splash's
    /// velocity in full and particles outside its radius are untouched.
    #[test]
    fn a_splash_pushes_only_the_water_under_it() {
        let mut l = liquid(LiquidParams::water(10, 10, 1, 0.1, 0.01));
        l.fill_box([0.0; 3], [1.0, 0.5, 1.0]);
        l.apply_now(LiquidInput::Splash(Splash {
            centre: [0.5, 0.5, 0.05],
            radius: 0.2,
            velocity: [0.0, -2.0, 0.0],
        }));
        let near = l.particles().iter().filter(|p| p.velocity[1] < 0.0).count();
        assert!(near > 0);
        for p in l.particles() {
            let d = sub3(p.position, [0.5, 0.5, 0.05]);
            if dot3(d, d) >= 0.04 {
                assert_eq!(p.velocity, [0.0; 3]);
            }
            assert!(p.velocity[1] >= -2.0);
        }
    }

    /// Solid cells keep water out: making a box solid removes the water
    /// inside it, and filling skips it.
    #[test]
    fn solids_hold_no_water() {
        let mut l = liquid(LiquidParams::water(10, 10, 1, 0.1, 0.01));
        l.fill_box([0.0; 3], [1.0, 1.0, 1.0]);
        assert_eq!(l.particles().len(), 400);
        assert_eq!(l.add_solid_box([0.0; 3], [0.5, 0.5, 1.0]), 25);
        assert_eq!(l.particles().len(), 300);
        assert_eq!(l.fill_box([0.0; 3], [1.0, 1.0, 1.0]), 0);
    }

    /// Plan acceptance (required): narrow-band FLIP conserves liquid volume
    /// within 2% over 5 seconds of sloshing while actively culling deep
    /// interior particles.
    #[test]
    fn narrow_band_conserves_volume() {
        let mut p = LiquidParams::water(32, 24, 1, 0.025, 0.01);
        p.narrow_band_cells = 3;
        p.seed = 11;
        let mut l = liquid(p);
        // Deep tilted pool so rows near the floor enter the particle-free
        // interior while the surface sloshes for 5 full seconds (500 steps).
        for i in 0..32 {
            let frac = i as f64 / 31.0;
            let top = 0.30 + 0.08 * (1.0 - 2.0 * frac);
            l.fill_box(
                [i as f64 * 0.025, 0.0, 0.0],
                [(i + 1) as f64 * 0.025 - 1e-9, top, 1.0],
            );
        }
        let v0 = l.surface_volume();
        let initial_particles = l.particles().len();
        let mut saw_interior = false;
        for _ in 0..500 {
            l.advance();
            if l.fields().interior.iter().any(|&v| v) {
                saw_interior = true;
            }
        }
        assert!(saw_interior, "narrow band should cull deep interior cells");
        assert!(
            l.particles().len() < initial_particles,
            "narrow band should carry fewer particles than full fill ({} vs {})",
            l.particles().len(),
            initial_particles
        );
        let ratio = l.surface_volume() / v0;
        assert!(
            (ratio - 1.0).abs() <= 0.02,
            "5s narrow-band volume drift exceeded 2%: ratio={ratio}"
        );
    }

    /// A splash reaching into deep narrow-band interior cells imparts velocity
    /// to the interior grid faces as well as surface particles, and an empty
    /// liquid box returns zero iterations immediately.
    #[test]
    fn splash_reaches_interior_faces_and_empty_box_solves_in_zero_iterations() {
        let mut empty = liquid(LiquidParams::water(8, 8, 1, 0.1, 0.01));
        let stats = empty.advance();
        assert_eq!(stats.iterations, 0);
        assert!(stats.converged);

        let mut p = LiquidParams::water(10, 12, 1, 0.1, 0.01);
        p.narrow_band_cells = 2;
        let mut l = liquid(p);
        l.fill_box([0.0; 3], [1.0, 0.8, 1.0]);
        l.advance();
        assert!(l.fields().interior.iter().any(|&v| v));
        l.apply_now(LiquidInput::Splash(Splash {
            centre: [0.5, 0.15, 0.05],
            radius: 0.25,
            velocity: [2.0, 0.0, 0.0],
        }));
        assert!(l.fields().u[0].iter().any(|&v| v > 1.0));
    }
}
