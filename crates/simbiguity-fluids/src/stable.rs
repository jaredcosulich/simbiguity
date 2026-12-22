//! Stam's "stable fluids": one fixed time step, in five plain stages.
//!
//! Air (and smoke and steam riding in it) obeys the incompressible
//! Navier–Stokes equations:
//!
//! ```text
//! ∂u/∂t = −(u·∇)u + ν∇²u − ∇p/ρ + f        (momentum)
//! ∇·u   = 0                                 (incompressibility)
//! ```
//!
//! Stam (SIGGRAPH 1999) noticed that splitting the right-hand side into its
//! terms and handling each one with a method that *cannot* blow up gives a
//! solver that is stable at any time step: exactly what an interactive
//! simulation needs. Each step here does, in order:
//!
//! 1. **Advect** ([`advect`]): carry velocity, smoke and heat along the
//!    flow. Semi-Lagrangian: for every sample, trace *backwards* along the
//!    velocity for one step and pick up whatever was there. The new value is
//!    always an interpolation of old values, so nothing can grow.
//! 2. **Forces**: sources (a candle, a kettle), buoyancy (hot light air
//!    rises, smoke-laden air sinks), any steady body force, and optional
//!    vorticity confinement to restore swirls that interpolation smears out.
//! 3. **Diffuse** ([`crate::diffuse`]): viscosity, solved implicitly.
//! 4. **Project** ([`crate::poisson`]): solve for the pressure that makes the
//!    flow divergence-free and subtract its gradient.
//! 5. **Scalars**: smoke spreads and fades, hot air cools toward the room.
//!
//! Buoyancy uses the **Boussinesq approximation**: density differences are
//! too small to matter anywhere *except* where gravity multiplies them, so
//! the fluid stays incompressible and the only effect of a temperature
//! difference `ΔT` is an upward acceleration `g·β·ΔT` (for air,
//! `β ≈ 1/T ≈ 1/293 K⁻¹`).

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_core::{FixedClock, Rng, Seconds};
use simbiguity_math::float;

use crate::advect::falloff;
use crate::diffuse::Stencil;
use crate::error::FluidError;
use crate::grid::Grid;
use crate::poisson::{cell_divergence, project, PressureSystem, SolveStats};

pub use crate::advect::{advect, advect_faces, advect_into, advect_pair, face_position};
pub use crate::params::{Emitter, FluidInput, FluidParams, AIR_VISCOSITY, GRAVITY};

mod forces;
mod types;
mod vorticity;

pub use types::{FluidScratch, FluidState};

/// A grid of air with smoke and heat in it.
#[derive(Debug, Clone, PartialEq)]
pub struct Fluid {
    params: FluidParams,
    grid: Grid,
    system: PressureSystem,
    viscous: Option<[Stencil; 3]>,
    spread: Option<Stencil>,
    state: FluidState,
    emitters: Vec<Emitter>,
    pending: Vec<FluidInput>,
    rng: Rng,
    clock: FixedClock,
    pub(super) scratch: FluidScratch,
}

impl Fluid {
    /// Builds a still, smoke-free fluid at room temperature.
    pub fn new(params: FluidParams) -> Result<Fluid, FluidError> {
        params.validate()?;
        let grid = Grid::new(
            params.nx,
            params.ny,
            params.nz,
            params.cell_size,
            params.boundaries,
        )?;
        let cells = grid.cell_count();
        let mut u = [
            vec![0.0; grid.face_dims(0).iter().product()],
            vec![0.0; grid.face_dims(1).iter().product()],
            vec![0.0; grid.face_dims(2).iter().product()],
        ];
        for (a, field) in u.iter_mut().enumerate() {
            grid.impose(a, field);
        }
        let mut fluid = Fluid {
            system: PressureSystem::new_with(&grid, params.preconditioner),
            viscous: None,
            spread: None,
            state: FluidState {
                u,
                smoke: vec![0.0; cells],
                temperature: vec![params.ambient_temperature; cells],
                pressure: vec![0.0; cells],
                time: 0.0,
                steps: 0,
                last_solve: SolveStats::default(),
            },
            emitters: Vec::new(),
            pending: Vec::new(),
            rng: Rng::new(params.seed),
            clock: FixedClock::new(Seconds(params.dt)).with_max_steps(u32::MAX),
            scratch: FluidScratch::new(&grid),
            grid,
            params,
        };
        fluid.rebuild();
        Ok(fluid)
    }

    /// The parameters it was built with.
    pub fn params(&self) -> &FluidParams {
        &self.params
    }

    /// The grid: sizes, sides and solid cells.
    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    /// The current fields.
    pub fn fields(&self) -> &FluidState {
        &self.state
    }

    /// The active sources.
    pub fn emitters(&self) -> &[Emitter] {
        &self.emitters
    }

    /// Makes every cell whose centre is in the box `[lo, hi]` (metres)
    /// solid: a table, a kettle, a wall with a window in it. Returns the
    /// number of cells.
    pub fn add_solid_box(&mut self, lo: [f64; 3], hi: [f64; 3]) -> usize {
        let count = self.grid.add_solid_box(lo, hi);
        self.after_solids_changed();
        count
    }

    /// Makes one cell solid or fluid.
    pub fn set_solid(&mut self, ijk: [usize; 3], solid: bool) -> Result<(), FluidError> {
        self.grid.set_solid(ijk, solid)?;
        self.after_solids_changed();
        Ok(())
    }

    fn after_solids_changed(&mut self) {
        for (a, field) in self.state.u.iter_mut().enumerate() {
            self.grid.impose(a, field);
        }
        let ambient = self.params.ambient_temperature;
        for c in 0..self.grid.cell_count() {
            if self.grid.solids()[c] {
                self.state.smoke[c] = 0.0;
                self.state.temperature[c] = ambient;
            }
        }
        self.rebuild();
    }

    /// Re-assembles the systems that depend on the solids.
    fn rebuild(&mut self) {
        let h2 = self.params.cell_size * self.params.cell_size;
        self.system = PressureSystem::new_with(&self.grid, self.params.preconditioner);
        self.viscous = (self.params.viscosity > 0.0).then(|| {
            let c = self.params.viscosity * self.params.dt / h2;
            [
                Stencil::for_velocity(&self.grid, 0, c),
                Stencil::for_velocity(&self.grid, 1, c),
                Stencil::for_velocity(&self.grid, 2, c),
            ]
        });
        self.spread = (self.params.smoke_diffusion > 0.0).then(|| {
            Stencil::for_cells(
                &self.grid,
                self.params.smoke_diffusion * self.params.dt / h2,
            )
        });
    }

    /// The velocity at `p` (metres), interpolated, m/s.
    pub fn velocity_at(&self, p: [f64; 3]) -> [f64; 3] {
        self.grid.velocity_at(&self.state.u, p)
    }

    /// The divergence of cell `c` (1/s): how fast fluid is being created
    /// (positive) or destroyed there. Incompressible flow keeps it at zero.
    pub fn divergence(&self, c: usize) -> f64 {
        cell_divergence(&self.grid, &self.state.u, c)
    }

    /// The largest |divergence| over all cells, 1/s.
    pub fn max_divergence(&self) -> f64 {
        (0..self.grid.cell_count()).fold(0.0, |m, c| m.max(float::abs(self.divergence(c))))
    }

    /// All the smoke in the box: density summed over cells times cell
    /// volume (or area, in 2D).
    pub fn total_smoke(&self) -> f64 {
        let h = self.params.cell_size;
        let vol = if self.grid.is_2d() { h * h } else { h * h * h };
        self.state.smoke.iter().sum::<f64>() * vol
    }

    /// Kinetic energy per unit density, `½Σ|u|²` times the cell volume
    /// (faces of each component summed separately), m⁵/s².
    pub fn kinetic_energy(&self) -> f64 {
        let h = self.params.cell_size;
        let vol = if self.grid.is_2d() { h * h } else { h * h * h };
        0.5 * vol
            * self
                .state
                .u
                .iter()
                .flat_map(|f| f.iter())
                .map(|v| v * v)
                .sum::<f64>()
    }

    /// The smoke as one byte per cell (x fastest, then y, then z),
    /// `density × scale` clamped to 0–255: ready to upload as a 3D texture.
    pub fn smoke_bytes(&self, scale: f64, out: &mut Vec<u8>) {
        out.clear();
        out.extend(self.state.smoke.iter().map(|s| {
            let v = (s * scale * 255.0).clamp(0.0, 255.0);
            float::round(v) as u8
        }));
    }

    /// Advances one fixed step, reporting a pressure solve that did not
    /// reach its tolerance. (The step is still taken: the flow is merely
    /// slightly compressible this step.)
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

    /// Advances one fixed step of `params.dt` seconds.
    pub fn advance(&mut self) -> SolveStats {
        let dt = self.params.dt;
        if !self.pending.is_empty() {
            let mut pending = core::mem::take(&mut self.pending);
            for input in pending.drain(..) {
                self.apply_now(input);
            }
            if self.pending.is_empty() {
                self.pending = pending;
            }
        }

        // 1. Advect everything by the (divergence-free) flow of the last step.
        self.advect_fields(dt);

        // 2. Forces.
        self.feed_emitters(dt);
        self.add_buoyancy_and_body_force(dt);
        if self.params.vorticity > 0.0 {
            self.confine_vorticity(dt);
        }
        for a in 0..3 {
            self.grid.impose(a, &mut self.state.u[a]);
        }

        // 3. Viscosity.
        if let Some(systems) = &self.viscous {
            for (a, system) in systems.iter().enumerate() {
                if self.grid.active(a) {
                    system.solve(&mut self.state.u[a], 1e-12, self.params.max_iterations);
                    self.grid.impose(a, &mut self.state.u[a]);
                }
            }
        }

        // 4. Projection.
        let stats = project(
            &self.grid,
            &self.system,
            &mut self.state.u,
            &mut self.state.pressure,
            self.params.pressure_tolerance,
            self.params.max_iterations,
        );
        self.state.last_solve = stats;

        // 5. Smoke spreads and fades; heat leaks back to the room.
        if let Some(spread) = &self.spread {
            spread.solve(&mut self.state.smoke, 1e-12, self.params.max_iterations);
        }
        self.decay_scalars(dt);

        self.state.time += dt;
        self.state.steps += 1;
        stats
    }

    /// Stage 1: semi-Lagrangian advection of velocity, smoke, and temperature
    /// into preallocated scratch buffers.
    fn advect_fields(&mut self, dt: f64) {
        for a in 0..3 {
            self.scratch.old_u[a].copy_from_slice(&self.state.u[a]);
        }
        for a in 0..3 {
            if self.grid.active(a) {
                crate::advect::advect_faces_into(
                    &self.grid,
                    &self.scratch.old_u,
                    a,
                    dt,
                    &mut self.scratch.moved_u,
                );
                self.grid.impose(a, &mut self.scratch.moved_u);
                let flen = self.state.u[a].len();
                self.state.u[a].copy_from_slice(&self.scratch.moved_u[..flen]);
            }
        }
        crate::advect::advect_pair_into(
            &self.grid,
            &self.scratch.old_u,
            [&self.state.smoke, &self.state.temperature],
            dt,
            &mut self.scratch.smoke,
            &mut self.scratch.temperature,
        );
        let cells = self.grid.cell_count();
        self.state
            .smoke
            .copy_from_slice(&self.scratch.smoke[..cells]);
        self.state
            .temperature
            .copy_from_slice(&self.scratch.temperature[..cells]);
    }

    /// Applies exponential smoke fade and ambient thermal relaxation across
    /// fluid cells while clamping solid cells to room defaults.
    fn decay_scalars(&mut self, dt: f64) {
        let ambient = self.params.ambient_temperature;
        let keep_heat = float::exp(-self.params.cooling_rate * dt);
        let keep_smoke = float::exp(-self.params.smoke_decay * dt);
        for c in 0..self.grid.cell_count() {
            if self.grid.solids()[c] {
                self.state.smoke[c] = 0.0;
                self.state.temperature[c] = ambient;
            } else {
                self.state.smoke[c] *= keep_smoke;
                let t = &mut self.state.temperature[c];
                *t = ambient + (*t - ambient) * keep_heat;
            }
        }
    }

    fn apply_now(&mut self, input: FluidInput) {
        match input {
            FluidInput::Push {
                centre,
                radius,
                velocity,
            } => {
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
            FluidInput::Calm => {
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
    }
}

impl simbiguity_core::Simulation for Fluid {
    type State = FluidState;
    type Input = FluidInput;

    /// Advances by `dt` of simulated time in whole fixed steps.
    fn step(&mut self, dt: Seconds) {
        let count = self.clock.advance(dt);
        for _ in 0..count.steps {
            self.advance();
        }
    }

    fn apply(&mut self, input: FluidInput) {
        self.pending.push(input);
    }

    fn state(&self) -> &FluidState {
        &self.state
    }
}

impl simbiguity_core::Snapshot for Fluid {
    type Snapshot = Fluid;

    fn snapshot(&self) -> Fluid {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Fluid) {
        *self = snapshot.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::Boundary;
    use simbiguity_core::{Simulation, Snapshot};

    /// A 2D box of 24 × 24 five-centimetre cells with a strict pressure
    /// tolerance, set swirling by one push.
    fn stirred() -> Fluid {
        let mut p = FluidParams::air(24, 24, 1, 0.05, 0.02);
        p.pressure_tolerance = 1e-10;
        let mut f = Fluid::new(p).expect("valid params");
        f.apply(FluidInput::Push {
            centre: [0.6, 0.6, 0.025],
            radius: 0.4,
            velocity: [1.0, 0.5, 0.0],
        });
        f
    }

    /// With no forces, no sources and nothing stirring it, air at room
    /// temperature has no reason to move: twenty steps later its kinetic
    /// energy is still exactly zero.
    #[test]
    fn still_fluid_stays_still() {
        let mut f = Fluid::new(FluidParams::air(16, 16, 1, 0.1, 0.05)).expect("valid params");
        for _ in 0..20 {
            f.advance();
        }
        assert!(f.kinetic_energy() <= 1e-12);
    }

    /// The defining property of incompressible flow: after a step, no cell
    /// gains or loses air. A hard push breaks that; the projection repairs
    /// it, leaving every cell's divergence below 10⁻⁸ per second.
    #[test]
    fn projection_leaves_the_velocity_divergence_free() {
        let mut f = stirred();
        let stats = f.advance();
        assert!(stats.converged);
        assert!(f.max_divergence() <= 1e-8, "{}", f.max_divergence());
        assert!(f.kinetic_energy() > 0.0);
    }

    /// Plane Poiseuille flow: water pushed steadily between two plates
    /// settles into a parabola whose top speed is exactly 1.5 times its
    /// average (White, *Viscous Fluid Flow*, §3-3). Periodic in x, walls in
    /// y, ν = 0.01 m²/s, driven by 0.01 m/s², run to steady state.
    #[test]
    fn channel_flow_settles_to_a_parabola() {
        let mut p = FluidParams::air(8, 32, 1, 1.0 / 32.0, 0.05);
        p.boundaries.x = [Boundary::Periodic; 2];
        p.viscosity = 0.01;
        p.body_force = [0.01, 0.0, 0.0];
        p.gravity = 0.0;
        p.pressure_tolerance = 1e-10;
        let mut f = Fluid::new(p).expect("valid params");
        for _ in 0..4000 {
            f.advance();
        }
        let g = f.grid();
        let speeds: Vec<f64> = (0..32)
            .map(|j| f.fields().u[0][g.face(0, 3, j, 0)])
            .collect();
        let mean = speeds.iter().sum::<f64>() / 32.0;
        let max = speeds.iter().fold(0.0_f64, |m, &v| m.max(v));
        let ratio = max / mean;
        assert!((ratio - 1.5).abs() <= 0.03, "u_max / u_mean = {ratio}");
    }

    /// Semi-Lagrangian advection is not exactly conservative: it blurs a
    /// little each step, and that blur leaks against the walls. Still, a
    /// puff of smoke stirred round a closed box for 100 steps keeps at
    /// least 98 % of itself.
    #[test]
    fn smoke_mass_is_nearly_conserved_by_advection() {
        let mut p = FluidParams::air(48, 48, 1, 1.0 / 48.0, 0.01);
        p.gravity = 0.0;
        let mut f = Fluid::new(p).expect("valid params");
        f.apply(FluidInput::Inject {
            centre: [0.5, 0.3, 0.0],
            radius: 0.1,
            smoke: 1.0,
            temperature: None,
        });
        f.apply(FluidInput::Push {
            centre: [0.5, 0.5, 0.0],
            radius: 0.4,
            velocity: [0.5, 0.0, 0.0],
        });
        f.advance();
        let m0 = f.total_smoke();
        for _ in 0..100 {
            f.advance();
        }
        let ratio = f.total_smoke() / m0;
        assert!((ratio - 1.0).abs() <= 0.02, "kept {ratio}");
    }

    /// Walls and solid blocks let nothing through: after stirring a box
    /// with a solid block in it, the velocity on every wall face and every
    /// face touching the block is still exactly zero.
    #[test]
    fn solid_walls_have_no_flow_through_them() {
        let mut f = stirred();
        f.add_solid_box([0.3, 0.3, 0.0], [0.5, 0.5, 0.05]);
        for _ in 0..5 {
            f.advance();
        }
        let g = f.grid();
        let n = g.dims();
        for j in 0..n[1] {
            assert_eq!(f.fields().u[0][g.face(0, 0, j, 0)], 0.0);
            assert_eq!(f.fields().u[0][g.face(0, n[0], j, 0)], 0.0);
        }
        for a in 0..2 {
            for (idx, kind) in g.face_kinds(a).iter().enumerate() {
                if let crate::grid::Face::Fixed(v) = kind {
                    assert!((f.fields().u[a][idx] - v).abs() <= 1e-9);
                }
            }
        }
        assert!(f.kinetic_energy() > 0.0);
    }

    /// Buoyancy's sign: air warmer than the room rises and cooler air
    /// sinks, as a hot-air balloon rises and cold air pools on the floor.
    #[test]
    fn hot_blob_rises() {
        let blob = |t: f64| {
            let mut f = Fluid::new(FluidParams::air(16, 32, 1, 0.05, 0.02)).expect("valid params");
            f.apply(FluidInput::Inject {
                centre: [0.4, 0.4, 0.0],
                radius: 0.1,
                smoke: 0.0,
                temperature: Some(t),
            });
            for _ in 0..10 {
                f.advance();
            }
            f.velocity_at([0.4, 0.45, 0.025])[1]
        };
        assert!(blob(60.0) > 0.01);
        assert!(blob(-20.0) < -0.01);
    }

    /// Determinism: snapshot a candle mid-flicker, run on, restore and run
    /// the same steps again. The seeded wobble repeats, so the two runs end
    /// bit-for-bit identical, which is what undo and replay rely on.
    #[test]
    fn fluid_snapshot_restore_replay_is_bit_identical() {
        let mut p = FluidParams::air(12, 16, 1, 0.02, 0.02);
        p.vorticity = 2.0;
        let mut f = Fluid::new(p).expect("valid params");
        f.apply(FluidInput::AddEmitter(Emitter {
            centre: [0.12, 0.04, 0.01],
            radius: 0.02,
            smoke_rate: 4.0,
            temperature: 300.0,
            velocity: [0.0, 0.3, 0.0],
            jitter: 0.1,
        }));
        f.step(Seconds(0.2));
        let saved = f.snapshot();
        f.step(Seconds(0.2));
        let first = f.state().clone();
        f.restore(&saved);
        f.step(Seconds(0.2));
        assert_eq!(f.state(), &first);
        let bits = |s: &FluidState| -> Vec<u64> {
            s.u.iter()
                .flatten()
                .chain(&s.smoke)
                .map(|v| v.to_bits())
                .collect()
        };
        assert_eq!(bits(f.state()), bits(&first));
    }

    /// `Calm` stops everything at once: still air, no smoke, room
    /// temperature, no sources.
    #[test]
    fn calm_resets_to_still_room_air() {
        let mut f = stirred();
        f.advance();
        f.apply(FluidInput::Calm);
        f.advance();
        assert_eq!(f.kinetic_energy(), 0.0);
        assert_eq!(f.total_smoke(), 0.0);
        assert!(f.emitters().is_empty());
    }

    /// The smoke texture is one byte per cell: density 0.5 at scale 1 is
    /// half of 255, rounded to 128; anything denser than 1 clamps at 255.
    #[test]
    fn smoke_bytes_scale_and_clamp() {
        let mut f = Fluid::new(FluidParams::air(2, 2, 1, 0.1, 0.1)).expect("valid params");
        f.state.smoke = vec![0.0, 0.5, 1.0, 3.0];
        let mut out = Vec::new();
        f.smoke_bytes(1.0, &mut out);
        assert_eq!(out, [0, 128, 255, 255]);
    }

    /// A pressure solve given one iteration cannot finish on a stirred box,
    /// and `try_advance` says so instead of hiding it.
    #[test]
    fn try_advance_reports_an_unfinished_solve() {
        let mut p = FluidParams::air(24, 24, 1, 0.05, 0.02);
        p.pressure_tolerance = 1e-12;
        p.max_iterations = 1;
        let mut f = Fluid::new(p).expect("valid params");
        f.apply(FluidInput::Push {
            centre: [0.6, 0.6, 0.025],
            radius: 0.4,
            velocity: [1.0, 0.5, 0.0],
        });
        assert!(matches!(
            f.try_advance(),
            Err(FluidError::NotConverged { iterations: 1, .. })
        ));
    }
}
