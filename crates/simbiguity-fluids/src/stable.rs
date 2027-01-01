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

#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
use simbiguity_core::parallel::Executor;
use simbiguity_core::{FixedClock, Rng, Seconds};

use crate::diffuse::Stencil;
use crate::error::FluidError;
use crate::grid::Grid;
use crate::poisson::{PressureSystem, SolveStats};

pub use crate::advect::{
    advect, advect_faces, advect_faces_maccormack, advect_faces_maccormack_into, advect_into,
    advect_maccormack, advect_maccormack_into, advect_pair, face_position,
};
pub use crate::params::{Advection, Emitter, FluidInput, FluidParams, AIR_VISCOSITY, GRAVITY};

mod forces;
mod inputs;
mod measure;
mod step;
mod types;
mod vorticity;

pub use types::{FluidScratch, FluidState};

/// A grid of air with smoke and heat in it.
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
    #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
    pub(super) executor: Option<Arc<dyn Executor>>,
}

impl core::fmt::Debug for Fluid {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Fluid")
            .field("params", &self.params)
            .field("grid", &self.grid)
            .field("state", &self.state)
            .field("threads", &self.threads())
            .finish()
    }
}

impl Clone for Fluid {
    fn clone(&self) -> Self {
        Self {
            params: self.params,
            grid: self.grid.clone(),
            system: self.system.clone(),
            viscous: self.viscous.clone(),
            spread: self.spread.clone(),
            state: self.state.clone(),
            emitters: self.emitters.clone(),
            pending: self.pending.clone(),
            rng: self.rng.clone(),
            clock: self.clock.clone(),
            scratch: self.scratch.clone(),
            #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
            executor: self.executor.clone(),
        }
    }
}

impl PartialEq for Fluid {
    fn eq(&self, other: &Self) -> bool {
        self.params == other.params
            && self.grid == other.grid
            && self.system == other.system
            && self.viscous == other.viscous
            && self.spread == other.spread
            && self.state == other.state
            && self.emitters == other.emitters
            && self.pending == other.pending
            && self.rng == other.rng
            && self.clock == other.clock
    }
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
            #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
            executor: None,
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

    /// Makes every cell whose `(x, y)` centre lies within `radius` (metres) of
    /// `centre` solid (a circular cylinder along z) and rebuilds the solver
    /// systems once. Returns the number of cells marked solid.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn add_solid_disc(&mut self, centre: [f64; 2], radius: f64) -> usize {
        let count = self.grid.add_solid_disc(centre, radius);
        self.after_solids_changed();
        count
    }

    /// Updates kinematic viscosity `ν` (`m²/s`) and rebuilds only the implicit
    /// viscous stencils, preserving the current velocity and scalar fields.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn set_viscosity(&mut self, viscosity: f64) -> Result<(), FluidError> {
        if !(viscosity.is_finite() && viscosity >= 0.0) {
            return Err(FluidError::InvalidParameter("viscosity"));
        }
        self.params.viscosity = viscosity;
        self.rebuild_viscous();
        Ok(())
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

    #[cfg(test)]
    pub(crate) fn pressure_mut(&mut self) -> &mut [f64] {
        &mut self.state.pressure
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn rebuild_viscous(&mut self) {
        let h2 = self.params.cell_size * self.params.cell_size;
        self.viscous = (self.params.viscosity > 0.0).then(|| {
            let c = self.params.viscosity * self.params.dt / h2;
            [
                Stencil::for_velocity(&self.grid, 0, c),
                Stencil::for_velocity(&self.grid, 1, c),
                Stencil::for_velocity(&self.grid, 2, c),
            ]
        });
    }

    /// Re-assembles the systems that depend on the solids.
    fn rebuild(&mut self) {
        let h2 = self.params.cell_size * self.params.cell_size;
        self.system = PressureSystem::new_with(&self.grid, self.params.preconditioner);
        self.rebuild_viscous();
        self.spread = (self.params.smoke_diffusion > 0.0).then(|| {
            Stencil::for_cells(
                &self.grid,
                self.params.smoke_diffusion * self.params.dt / h2,
            )
        });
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
        let stats = self.project_velocity();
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

    /// Builds a 2D periodic `[0, 2π]²` Taylor–Green vortex (`k = 1`, `U = 1`)
    /// with viscosity chosen so the exact kinetic energy halves
    /// (`E_exact(T) = 0.5 · E(0)`) at `T = 2.0 s`, and returns `(fluid, e0, steps)`.
    ///
    /// Uses diffusive time-step scaling `steps = n² / 16` (`dt ∝ h²`: 64 steps
    /// at 32², 256 steps at 64²) so the first-order Chorin projection-splitting
    /// error shrinks at the same `O(h²)` rate as the spatial discretization.
    fn taylor_green_vortex(n: usize, advection: Advection) -> (Fluid, f64, usize) {
        let domain = 2.0 * core::f64::consts::PI;
        let k = 1.0;
        let duration = 2.0;
        let nu = 2.0_f64.ln() / (4.0 * k * k * duration);
        let steps = (n * n) / 16;
        let dt = duration / steps as f64;
        let mut p = FluidParams::air(n, n, 1, domain / n as f64, dt);
        p.boundaries.x = [Boundary::Periodic; 2];
        p.boundaries.y = [Boundary::Periodic; 2];
        p.viscosity = nu;
        p.gravity = 0.0;
        p.vorticity = 0.0;
        p.pressure_tolerance = 1e-10;
        p.advection = advection;
        let mut f = Fluid::new(p).expect("valid Taylor-Green params");
        f.set_velocity_field(|[x, y, _]| {
            [
                (k * x).sin() * (k * y).cos(),
                -(k * x).cos() * (k * y).sin(),
                0.0,
            ]
        });
        let e0 = f.kinetic_energy();
        (f, e0, steps)
    }

    /// Taylor–Green vortex (Taylor & Green, 1937): on a periodic box with no
    /// walls, gravity or vorticity forcing, the smooth swirl `u = sin(kx)cos(ky)`,
    /// `v = −cos(kx)sin(ky)` is an exact solution of the incompressible
    /// Navier–Stokes equations whose kinetic energy falls strictly because of
    /// viscosity as `E(t) = E(0)·exp(−4νk²t)`. Choosing `ν` so the exact energy
    /// halves over `T = 2 s`, second-order MacCormack advection on a 64² grid
    /// stays within 5% of `E_exact(T)` while keeping `max_divergence <= 1e-6`
    /// after every step.
    #[test]
    fn taylor_green_decays_at_the_viscous_rate() {
        let (mut f, e0, steps) = taylor_green_vortex(64, Advection::MacCormack);
        let mut worst_div = 0.0_f64;
        for step in 0..steps {
            let stats = f.advance();
            assert!(stats.converged, "pressure solve failed on step {step}");
            let div = f.max_divergence();
            worst_div = worst_div.max(div);
            assert!(div <= 1e-6, "divergence {div} exceeded 1e-6 on step {step}");
        }
        let e_exact = 0.5 * e0;
        let ratio = f.kinetic_energy() / e_exact;
        std::println!(
            "Taylor-Green 64^2 MacCormack: E_sim/E_exact = {ratio:.6}, worst_div = {worst_div:.3e}"
        );
        assert!(
            (ratio - 1.0).abs() <= 0.05,
            "E_sim(T)/E_exact(T) = {ratio:.6} outside 5% of 1.0"
        );
    }

    /// Grid-refinement check for the Taylor–Green vortex under MacCormack
    /// advection: halving the cell width from 32² to 64² (with matching CFL)
    /// must cut the kinetic-energy decay error by at least a factor of 2,
    /// confirming that the numerical error vanishes as the mesh is refined.
    #[test]
    fn taylor_green_error_shrinks_with_grid_refinement() {
        let run = |n: usize| {
            let (mut f, e0, steps) = taylor_green_vortex(n, Advection::MacCormack);
            for _ in 0..steps {
                let stats = f.advance();
                assert!(stats.converged);
            }
            (f.kinetic_energy() / (0.5 * e0) - 1.0).abs()
        };
        let err_32 = run(32);
        let err_64 = run(64);
        let refinement = err_32 / err_64;
        std::println!(
            "Taylor-Green MacCormack refinement: err_32 = {err_32:.6}, err_64 = {err_64:.6}, ratio = {refinement:.3}"
        );
        assert!(
            refinement >= 2.0,
            "refinement ratio {refinement:.3} < 2.0 (err_32={err_32:.6}, err_64={err_64:.6})"
        );
    }

    /// Baseline measurement of first-order semi-Lagrangian advection on the
    /// exact same 64² Taylor–Green vortex: semi-Lagrangian interpolation adds
    /// numerical viscosity on top of the physical viscosity `ν`, so the swirl
    /// loses extra energy. This advisory check records that excess decay so it
    /// can be tracked honestly in the capability card without judging the
    /// legacy default against the MacCormack bound.
    #[test]
    fn semi_lagrangian_taylor_green_numerical_decay_is_reported() {
        let (mut f, e0, steps) = taylor_green_vortex(64, Advection::SemiLagrangian);
        for _ in 0..steps {
            let stats = f.advance();
            assert!(stats.converged);
        }
        let ratio = f.kinetic_energy() / (0.5 * e0);
        let excess_decay = 1.0 - ratio;
        std::println!(
            "Taylor-Green 64^2 SemiLagrangian baseline: E_sim/E_exact = {ratio:.6}, excess_decay = {excess_decay:.6}"
        );
        assert!(excess_decay.is_finite());
        assert!(
            excess_decay >= 0.0,
            "expected non-negative excess numerical decay, got {excess_decay}"
        );
    }

    /// MacCormack advection must satisfy the same 2% smoke-mass conservation
    /// bound as the default semi-Lagrangian scheme over 100 stirred steps in
    /// a closed box.
    #[test]
    fn smoke_mass_is_nearly_conserved_by_maccormack_advection() {
        let mut p = FluidParams::air(48, 48, 1, 1.0 / 48.0, 0.01);
        p.gravity = 0.0;
        p.advection = Advection::MacCormack;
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
        assert!((ratio - 1.0).abs() <= 0.02, "MacCormack kept {ratio}");
    }

    /// `add_solid_disc` marks a circular region solid, zeros interior smoke,
    /// and ignores invalid non-positive radii; `set_viscosity` updates
    /// viscosity in place and rejects negative or non-finite values.
    #[test]
    fn add_solid_disc_and_set_viscosity_validate_and_update_in_place() {
        let mut p = FluidParams::air(24, 24, 1, 0.05, 0.01);
        p.gravity = 0.0;
        p.viscosity = 0.01;
        let mut f = Fluid::new(p).expect("valid params");
        assert_eq!(f.add_solid_disc([0.6, 0.6], 0.0), 0);
        assert_eq!(f.add_solid_disc([0.6, 0.6], -0.2), 0);
        assert_eq!(f.add_solid_disc([0.6, 0.6], f64::NAN), 0);
        let marked = f.add_solid_disc([0.6, 0.6], 0.2);
        assert!(
            marked > 30 && marked < 70,
            "unexpected disc cell count: {marked}"
        );

        assert!(f.set_viscosity(-0.01).is_err());
        assert!(f.set_viscosity(f64::NAN).is_err());
        assert!(f.set_viscosity(f64::INFINITY).is_err());
        f.set_viscosity(0.05).expect("valid viscosity update");
        assert_eq!(f.params().viscosity, 0.05);
        assert!(f.advance().converged);
        f.set_viscosity(0.0).expect("zero viscosity valid");
        assert_eq!(f.params().viscosity, 0.0);
        assert!(f.advance().converged);
    }
}
