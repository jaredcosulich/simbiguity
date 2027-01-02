//! Adaptive CFL stepping entry points and substep orchestration for [`crate::Glacier`].

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::stencil::{
    staggered_powerlaw_diffusion_step_avx2, zip2_slice, StaggeredPowerLawParams,
};

use crate::glacier::Glacier;
use crate::params::Boundary;
use crate::sia::{GLEN_N, GRAVITY, H_DRY, ICE_DENSITY, SECONDS_PER_YEAR};

/// Safety factor on the explicit 2D diffusion stability limit (`Δt ≤ cfl·Δx²/D`).
const DIFFUSION_CFL: f64 = 0.18;

/// Maximum adaptive substeps allowed inside a single [`Glacier::step`] call.
const MAX_SUBSTEPS_PER_STEP: usize = 2048;

impl Glacier {
    /// Advances the glacier by `years` simulated Julian years.
    pub fn step_years(&mut self, years: f64) {
        self.step(Seconds(years * SECONDS_PER_YEAR));
    }

    /// Advances the glacier by `years` simulated Julian years without
    /// refreshing velocity, sliding, abrasion, or mass-balance diagnostics at
    /// the end of the call.
    ///
    /// Stepping itself never reads those diagnostic fields, so multi-step
    /// spin-ups can call this repeatedly and invoke [`Self::refresh_diagnostics_now`]
    /// once before reading diagnostics for bit-identical results.
    pub fn step_years_without_diagnostics(&mut self, years: f64) {
        self.step_impl_with_diag::<{ simbiguity_math::stencil::HAS_HW_SIMD }>(
            Seconds(years * SECONDS_PER_YEAR),
            false,
        );
    }

    /// Recomputes diagnostic fields (`surface_vx`, `surface_vz`,
    /// `basal_sliding`, `abrasion_rate`, `mass_balance`) from the current bed
    /// and ice thickness.
    pub fn refresh_diagnostics_now(&mut self) {
        self.refresh_diagnostics();
    }

    /// Legacy pre-optimization SIMD step retained for same-run boot-cost ratio
    /// and bit-exactness verification in tests.
    #[doc(hidden)]
    pub fn step_years_legacy(&mut self, years: f64) {
        let total_dt = years * SECONDS_PER_YEAR;
        if !(total_dt.is_finite() && total_dt > 0.0) {
            return;
        }
        let mut remaining = total_dt;
        let mut substeps = 0usize;
        while remaining > 1e-9 && substeps < MAX_SUBSTEPS_PER_STEP {
            let took = if simbiguity_math::stencil::HAS_HW_SIMD {
                self.run_substep_legacy_simd(remaining)
            } else {
                self.run_substep_impl::<false>(remaining)
            };
            remaining -= took;
            substeps += 1;
            if took <= 0.0 {
                break;
            }
        }
        self.state.time_s += total_dt - remaining.max(0.0);
        self.state.substeps_last_step = substeps;
        if simbiguity_math::stencil::HAS_HW_SIMD {
            self.refresh_diagnostics();
        } else {
            self.refresh_diagnostics_scalar();
        }
    }

    /// Scalar reference twin of [`Simulation::step`], bit-identical to the
    /// SIMD implementation for determinism tests and SIMD-vs-scalar benchmarks.
    pub fn step_scalar(&mut self, dt: Seconds) {
        self.step_impl_with_diag::<false>(dt, true);
    }

    pub(crate) fn step_impl<const USE_SIMD: bool>(&mut self, dt: Seconds) {
        self.step_impl_with_diag::<USE_SIMD>(dt, true);
    }

    fn step_impl_with_diag<const USE_SIMD: bool>(&mut self, dt: Seconds, refresh_diag: bool) {
        let total_dt = dt.get();
        if !(total_dt.is_finite() && total_dt > 0.0) {
            return;
        }
        if USE_SIMD && self.try_step_avx2(total_dt, MAX_SUBSTEPS_PER_STEP) {
            if refresh_diag {
                self.refresh_diagnostics();
            }
            return;
        }
        if USE_SIMD {
            self.prepare_surface_for_simd();
        }
        let mut remaining = total_dt;
        let mut substeps = 0usize;
        while remaining > 1e-9 && substeps < MAX_SUBSTEPS_PER_STEP {
            let took = if USE_SIMD {
                self.run_substep_fast_simd(remaining)
            } else {
                self.run_substep_impl::<false>(remaining)
            };
            remaining -= took;
            substeps += 1;
            if took <= 0.0 {
                break;
            }
        }
        self.state.time_s += total_dt - remaining.max(0.0);
        self.state.substeps_last_step = substeps;
        if refresh_diag {
            if USE_SIMD {
                self.refresh_diagnostics();
            } else {
                self.refresh_diagnostics_scalar();
            }
        }
    }

    #[inline]
    pub(crate) fn is_open_boundary_cell(&self, ix: usize, iz: usize) -> bool {
        let w = self.state.width;
        let h = self.state.height;
        match self.boundary {
            Boundary::Closed => false,
            Boundary::Open => ix == 0 || ix + 1 == w || iz == 0 || iz + 1 == h,
            Boundary::OpenEnds => ix == 0 || ix + 1 == w,
        }
    }

    /// Initializes `surface = bed + thickness` once before a SIMD substep loop.
    pub(crate) fn prepare_surface_for_simd(&mut self) {
        let n = self.state.width * self.state.height;
        zip2_slice(
            &self.state.bed[..n],
            &self.state.thickness[..n],
            &mut self.surface[..n],
            |b, h| b + h,
            |b, h| b + h,
        );
    }

    /// Attempts to execute the entire adaptive CFL step inside the 256-bit AVX2
    /// fused kernel (one cross-boundary call per `step` instead of per substep).
    pub(crate) fn try_step_avx2(&mut self, total_dt: f64, max_substeps: usize) -> bool {
        let sliding = self.params.sliding;
        let fast_slide_m2 =
            sliding.sliding_coeff <= 0.0 || (sliding.weertman_m - 2.0).abs() < 1e-12;
        if !fast_slide_m2 || self.params.balance.uniform_balance_m_per_yr.is_some() {
            return false;
        }
        let a = self.params.effective_rate_factor_a();
        let rg = ICE_DENSITY * GRAVITY;
        let def_coeff = if a > 0.0 {
            (2.0 * a / (GLEN_N + 2.0)) * (rg * rg * rg)
        } else {
            0.0
        };
        let slide_coeff = if sliding.sliding_coeff > 0.0 {
            sliding.sliding_coeff * (rg * rg)
        } else {
            0.0
        };
        let boundary_mode = match self.boundary {
            Boundary::Closed => 0,
            Boundary::Open => 1,
            Boundary::OpenEnds => 2,
        };
        let p = StaggeredPowerLawParams {
            width: self.state.width,
            height: self.state.height,
            cell_size: self.state.cell_size,
            cfl: DIFFUSION_CFL,
            total_dt,
            max_substeps,
            h_dry: H_DRY,
            def_coeff,
            slide_coeff,
            boundary_mode,
            effective_ela: self.params.balance.effective_ela(),
            balance_gradient: self.params.balance.gradient_per_year,
            precip_scale: self.params.balance.precip_scale,
            max_accumulation: self.params.balance.max_accumulation_m_per_yr,
            min_ablation: self.params.balance.min_ablation_m_per_yr,
            seconds_per_year: SECONDS_PER_YEAR,
        };
        if let Some(res) = staggered_powerlaw_diffusion_step_avx2(
            &p,
            &self.state.bed,
            &mut self.state.thickness,
            &mut self.surface,
            &mut self.flux_x,
            &mut self.flux_z,
            &mut self.outflow,
            &mut self.scale,
            &mut self.state.cumulative_mass_balance_m3,
            &mut self.state.calving_outflow_volume_m3,
        ) {
            self.state.time_s += res.elapsed_dt;
            self.state.substeps_last_step = res.substeps;
            return true;
        }
        false
    }

    /// Optimized bit-exact portable 128-bit `F64x2` fused substep (WebAssembly
    /// `simd128`, aarch64 NEON, and non-AVX2 x86_64 fallback).
    pub(crate) fn run_substep_fast_simd(&mut self, max_dt: f64) -> f64 {
        let dx = self.state.cell_size;
        let max_diffusivity = self.compute_face_fluxes_and_outflow_fast();
        let sub_dt = if max_diffusivity > 0.0 {
            (DIFFUSION_CFL * dx * dx / max_diffusivity).min(max_dt)
        } else {
            max_dt
        };
        self.apply_limiter_fluxes_balance_and_surface_fast(sub_dt);
        sub_dt
    }

    /// Legacy pre-optimization SIMD substep retained for `step_years_legacy`.
    pub(crate) fn run_substep_legacy_simd(&mut self, max_dt: f64) -> f64 {
        let dx = self.state.cell_size;
        let n = self.state.width * self.state.height;
        zip2_slice(
            &self.state.bed[..n],
            &self.state.thickness[..n],
            &mut self.surface[..n],
            |b, h| b + h,
            |b, h| b + h,
        );
        let max_diffusivity = self.compute_face_fluxes();
        let sub_dt = if max_diffusivity > 0.0 {
            (DIFFUSION_CFL * dx * dx / max_diffusivity).min(max_dt)
        } else {
            max_dt
        };
        self.apply_flux_limiter_and_update(sub_dt);
        self.apply_mass_balance_and_calving(sub_dt);
        sub_dt
    }

    pub(crate) fn run_substep_impl<const USE_SIMD: bool>(&mut self, max_dt: f64) -> f64 {
        let dx = self.state.cell_size;
        let n = self.state.width * self.state.height;
        if USE_SIMD {
            zip2_slice(
                &self.state.bed[..n],
                &self.state.thickness[..n],
                &mut self.surface[..n],
                |b, h| b + h,
                |b, h| b + h,
            );
        } else {
            for i in 0..n {
                self.surface[i] = self.state.bed[i] + self.state.thickness[i];
            }
        }

        let max_diffusivity = if USE_SIMD {
            self.compute_face_fluxes()
        } else {
            self.compute_face_fluxes_scalar()
        };
        let sub_dt = if max_diffusivity > 0.0 {
            (DIFFUSION_CFL * dx * dx / max_diffusivity).min(max_dt)
        } else {
            max_dt
        };

        if USE_SIMD {
            self.apply_flux_limiter_and_update(sub_dt);
            self.apply_mass_balance_and_calving(sub_dt);
        } else {
            self.apply_flux_limiter_and_update_scalar(sub_dt);
            self.apply_mass_balance_and_calving_scalar(sub_dt);
        }
        sub_dt
    }
}
