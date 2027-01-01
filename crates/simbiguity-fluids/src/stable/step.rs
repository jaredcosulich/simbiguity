//! Executor configuration and per-step advection, projection, and scalar-decay
//! helpers for [`super::Fluid`].

use alloc::sync::Arc;
use simbiguity_core::parallel::Executor;
#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
use simbiguity_core::parallel::Serial;
use simbiguity_math::float;

use crate::params::Advection;
#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
use crate::poisson::project_on;
use crate::poisson::SolveStats;

use super::Fluid;

impl Fluid {
    /// Attaches a parallel [`Executor`] used by multigrid smoothing, transfers,
    /// pressure matvec, advection, and vorticity confinement. Results stay bit-
    /// identical to [`Serial`] execution.
    pub fn set_executor(&mut self, executor: Arc<dyn Executor>) {
        #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
        {
            self.executor = Some(executor);
        }
        #[cfg(not(any(not(target_arch = "wasm32"), target_os = "wasi")))]
        {
            let _ = executor;
        }
    }

    /// Reverts this fluid back to single-threaded [`Serial`] execution.
    pub fn clear_executor(&mut self) {
        #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
        {
            self.executor = None;
        }
    }

    /// Number of threads configured on this fluid's executor (`1` for serial).
    pub fn threads(&self) -> usize {
        #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
        {
            self.executor.as_ref().map_or(1, |e| e.threads())
        }
        #[cfg(not(any(not(target_arch = "wasm32"), target_os = "wasi")))]
        {
            1
        }
    }

    /// Stage 1: advection of velocity, smoke, and temperature into
    /// preallocated scratch buffers using the configured [`Advection`] scheme.
    pub(super) fn advect_fields(&mut self, dt: f64) {
        for a in 0..3 {
            self.scratch.old_u[a].copy_from_slice(&self.state.u[a]);
        }
        match self.params.advection {
            Advection::SemiLagrangian => self.advect_fields_semi_lagrangian(dt),
            Advection::MacCormack => self.advect_fields_maccormack(dt),
        }
    }

    /// Semi-Lagrangian Stage 1 path (default; bit-identical across serial and
    /// thread-pool executors).
    fn advect_fields_semi_lagrangian(&mut self, dt: f64) {
        #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
        {
            let exec_arc = self.executor.clone();
            let exec: &dyn Executor = exec_arc.as_deref().unwrap_or(&Serial);
            for a in 0..3 {
                if self.grid.active(a) {
                    crate::advect::advect_faces_into_on(
                        exec,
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
            crate::advect::advect_pair_into_on(
                exec,
                &self.grid,
                &self.scratch.old_u,
                [&self.state.smoke, &self.state.temperature],
                dt,
                &mut self.scratch.smoke,
                &mut self.scratch.temperature,
            );
        }
        #[cfg(not(any(not(target_arch = "wasm32"), target_os = "wasi")))]
        {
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
        }
        let cells = self.grid.cell_count();
        self.state
            .smoke
            .copy_from_slice(&self.scratch.smoke[..cells]);
        self.state
            .temperature
            .copy_from_slice(&self.scratch.temperature[..cells]);
    }

    /// MacCormack Stage 1 path (scalar-only, allocation-free).
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn advect_fields_maccormack(&mut self, dt: f64) {
        for a in 0..3 {
            if self.grid.active(a) {
                let flen = self.state.u[a].len();
                crate::advect::advect_faces_maccormack_into(
                    &self.grid,
                    &self.scratch.old_u,
                    a,
                    dt,
                    &mut self.scratch.moved_u[..flen],
                    &mut self.scratch.maccormack_bwd[..flen],
                    &mut self.state.u[a],
                );
                self.grid.impose(a, &mut self.state.u[a]);
            }
        }
        let cells = self.grid.cell_count();
        if !is_uniform(&self.state.smoke) {
            crate::advect::advect_maccormack_into(
                &self.grid,
                &self.scratch.old_u,
                &self.state.smoke,
                dt,
                &mut self.scratch.moved_u[..cells],
                &mut self.scratch.maccormack_bwd[..cells],
                &mut self.scratch.smoke[..cells],
            );
            self.state
                .smoke
                .copy_from_slice(&self.scratch.smoke[..cells]);
        }
        if !is_uniform(&self.state.temperature) {
            crate::advect::advect_maccormack_into(
                &self.grid,
                &self.scratch.old_u,
                &self.state.temperature,
                dt,
                &mut self.scratch.moved_u[..cells],
                &mut self.scratch.maccormack_bwd[..cells],
                &mut self.scratch.temperature[..cells],
            );
            self.state
                .temperature
                .copy_from_slice(&self.scratch.temperature[..cells]);
        }
    }

    /// Stage 4: projects velocity onto the divergence-free subspace using the
    /// active executor (or direct serial solve on non-threads WASM).
    pub(super) fn project_velocity(&mut self) -> SolveStats {
        #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
        {
            let exec_arc = self.executor.clone();
            let exec: &dyn Executor = exec_arc.as_deref().unwrap_or(&Serial);
            project_on(
                exec,
                &self.grid,
                &self.system,
                &mut self.state.u,
                &mut self.state.pressure,
                self.params.pressure_tolerance,
                self.params.max_iterations,
            )
        }
        #[cfg(not(any(not(target_arch = "wasm32"), target_os = "wasi")))]
        {
            crate::poisson::project(
                &self.grid,
                &self.system,
                &mut self.state.u,
                &mut self.state.pressure,
                self.params.pressure_tolerance,
                self.params.max_iterations,
            )
        }
    }

    /// Stage 5: applies exponential smoke fade and ambient thermal relaxation
    /// across fluid cells while clamping solid cells to room defaults.
    pub(super) fn decay_scalars(&mut self, dt: f64) {
        let ambient = self.params.ambient_temperature;
        let keep_heat = float::exp(-self.params.cooling_rate * dt);
        let keep_smoke = float::exp(-self.params.smoke_decay * dt);
        #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
        if let Some(exec_arc) = self.executor.as_ref() {
            let [nx, ny, nz] = self.grid.dims();
            if exec_arc.threads() > 1 && nz > 1 {
                let s2 = nx * ny;
                let solids = self.grid.solids();
                let chunks = simbiguity_core::parallel::Chunks::for_len(nz, 4);
                simbiguity_core::parallel::parallel_for_chunks_pair_mut(
                    exec_arc.as_ref(),
                    &mut self.state.smoke,
                    &mut self.state.temperature,
                    &chunks,
                    s2,
                    self.grid.cell_count(),
                    |_, kr, sm_slab, t_slab| {
                        let base = kr.start * s2;
                        for (idx, (sm, t)) in sm_slab.iter_mut().zip(t_slab.iter_mut()).enumerate()
                        {
                            if solids[base + idx] {
                                *sm = 0.0;
                                *t = ambient;
                            } else {
                                *sm *= keep_smoke;
                                *t = ambient + (*t - ambient) * keep_heat;
                            }
                        }
                    },
                );
                return;
            }
        }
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
}

/// Returns `true` when every entry in `field` is bit-identical to the first
/// entry (so advecting the uniform scalar field is an exact no-op).
#[cfg_attr(target_arch = "wasm32", inline(never))]
fn is_uniform(field: &[f64]) -> bool {
    let Some((&first, rest)) = field.split_first() else {
        return true;
    };
    let bits = first.to_bits();
    rest.iter().all(|v| v.to_bits() == bits)
}
