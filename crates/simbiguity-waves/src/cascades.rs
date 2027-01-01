//! Three-cascade spectral ocean combining swell, wind-sea and fine chop
//! across non-repeating patch lengths with disjoint wavenumber bands.

use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::parallel::Executor;
use simbiguity_math::{float, FftPlan, FftPlanF32, Vec3};

#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
use crate::cascades_parallel::{step_parallel_cascades, SCRATCH_PAIR_PAD};
use crate::error::WaveError;
use crate::ocean::Ocean;
use crate::ocean_f32::OceanF32;
use crate::ocean_params::OceanParams;
use crate::ocean_spectrum::{
    cascade_band_params, dominant_phase_speed_for, dominant_wavelength_for,
};

pub use crate::cascades4::{OceanCascades4F32, DEFAULT_CASCADE_SIZES_4};

/// Default non-integer-ratio cascade patch sizes (metres): long swell, mid
/// wind-sea, and fine choppy capillary-gravity ripples.
pub const DEFAULT_CASCADE_SIZES: [f64; 3] = [250.0, 67.0, 17.0];

/// Three-cascade spectral ocean combining swell, mid wind-waves and fine chop
/// across non-repeating patch lengths so the sea never tiles visibly.
pub struct OceanCascades {
    cascades: [Ocean; 3],
    /// Shared radix-4 SIMD FFT plan reused across all cascades in a single batch.
    plan: FftPlan,
    /// Shared L1-resident scratch buffers (`8 * N`) reused across all cascades.
    scratch_re: Vec<f64>,
    scratch_im: Vec<f64>,
    /// Lazily sized per-FFT disjoint scratch buffers (`[re | im]`, 6 slots for
    /// up to 2 transforms per cascade) used when an [`Executor`] is attached.
    #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
    parallel_scratch: [Vec<f64>; 6],
    #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
    executor: Option<Arc<dyn Executor>>,
}

impl core::fmt::Debug for OceanCascades {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("OceanCascades")
            .field("cascades", &self.cascades)
            .field("plan", &self.plan)
            .field("threads", &self.threads())
            .finish()
    }
}

impl Clone for OceanCascades {
    fn clone(&self) -> Self {
        Self {
            cascades: self.cascades.clone(),
            plan: self.plan.clone(),
            scratch_re: self.scratch_re.clone(),
            scratch_im: self.scratch_im.clone(),
            #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
            parallel_scratch: self.parallel_scratch.clone(),
            #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
            executor: self.executor.clone(),
        }
    }
}

impl OceanCascades {
    /// Builds a three-cascade ocean from base `params` (ignoring `params.patch_size`,
    /// `params.k_min` and `params.k_max`) with patch lengths `patch_sizes`
    /// ordered from largest swell to finest ripples.
    pub fn new(params: OceanParams, patch_sizes: [f64; 3]) -> Result<OceanCascades, WaveError> {
        let params = params.validate()?;
        let plan = FftPlan::new(params.resolution)
            .map_err(|_| WaveError::InvalidParameter("resolution"))?;
        let scratch_len = plan.scratch_len_2d();

        let [p0, p1, p2] = cascade_band_params(params, patch_sizes);
        let c0 = Ocean::new(p0)?;
        let c1 = Ocean::new(p1)?;
        let c2 = Ocean::new(p2)?;
        Ok(OceanCascades {
            cascades: [c0, c1, c2],
            plan,
            scratch_re: vec![0.0_f64; scratch_len],
            scratch_im: vec![0.0_f64; scratch_len],
            #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
            parallel_scratch: [
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
            ],
            #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
            executor: None,
        })
    }

    /// Attaches a parallel [`Executor`] so the three cascades, their inverse
    /// 2D FFTs, and their surface normal/foam bands step concurrently across
    /// worker threads, bit-identical to single-threaded execution.
    pub fn set_executor(&mut self, executor: Arc<dyn Executor>) {
        #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
        {
            let need = self.scratch_re.len() * 2 + SCRATCH_PAIR_PAD;
            for buf in &mut self.parallel_scratch {
                if buf.len() != need {
                    buf.resize(need, 0.0_f64);
                }
            }
            self.executor = Some(executor);
        }
        #[cfg(not(any(not(target_arch = "wasm32"), target_os = "wasi")))]
        {
            let _ = executor;
        }
    }

    /// Reverts this ocean back to single-threaded serial stepping.
    pub fn clear_executor(&mut self) {
        #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
        {
            self.executor = None;
        }
    }

    /// Returns a clone of the attached [`Executor`], if any.
    pub fn executor(&self) -> Option<Arc<dyn Executor>> {
        #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
        {
            self.executor.clone()
        }
        #[cfg(not(any(not(target_arch = "wasm32"), target_os = "wasi")))]
        {
            None
        }
    }

    /// Number of threads configured on this ocean's executor (`1` when serial).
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

    /// Evaluates all three cascades at absolute time `t` (seconds), stepping
    /// each cascade through the shared radix-4 SIMD plan and L1 scratch (or
    /// concurrently across worker threads when an [`Executor`] is attached).
    pub fn step(&mut self, t: f64) {
        #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
        if let Some(exec) = self.executor.as_deref() {
            if exec.threads() > 1 {
                step_parallel_cascades(
                    exec,
                    &mut self.cascades,
                    &self.plan,
                    &mut self.parallel_scratch,
                    t,
                );
                return;
            }
        }
        self.step_serial(t);
    }

    fn step_serial(&mut self, t: f64) {
        for c in &mut self.cascades {
            if !c.prepare_spectrum(t) {
                continue;
            }
            c.run_banded_ffts(&self.plan, &mut self.scratch_re, &mut self.scratch_im);
            c.finalize_surface();
        }
    }

    /// Returns the three cascades `[swell, mid, detail]`.
    pub fn cascades(&self) -> &[Ocean; 3] {
        &self.cascades
    }

    /// Combined surface height (m) summed over all three cascades at `(x, z)`.
    pub fn height_at(&self, x: f64, z: f64) -> f64 {
        self.cascades[0].height_at(x, z)
            + self.cascades[1].height_at(x, z)
            + self.cascades[2].height_at(x, z)
    }

    /// Combined surface orbital velocity (m/s) summed over all three cascades.
    pub fn velocity_at(&self, x: f64, z: f64) -> Vec3 {
        let v0 = self.cascades[0].velocity_at(x, z);
        let v1 = self.cascades[1].velocity_at(x, z);
        let v2 = self.cascades[2].velocity_at(x, z);
        Vec3::new(v0.x + v1.x + v2.x, v0.y + v1.y + v2.y, v0.z + v1.z + v2.z)
    }

    /// Combined significant wave height `√(H_s0² + H_s1² + H_s2²)` (metres).
    pub fn significant_wave_height(&self) -> f64 {
        let h0 = self.cascades[0].significant_wave_height();
        let h1 = self.cascades[1].significant_wave_height();
        let h2 = self.cascades[2].significant_wave_height();
        float::sqrt(h0 * h0 + h1 * h1 + h2 * h2)
    }

    /// Dominant spectral peak wavelength (metres) for the current wind, fetch and depth.
    pub fn dominant_wavelength(&self) -> f64 {
        dominant_wavelength_for(self.cascades[0].params())
    }

    /// Phase speed (m/s) of the dominant spectral peak wave.
    pub fn dominant_phase_speed(&self) -> f64 {
        dominant_phase_speed_for(self.cascades[0].params())
    }

    /// Combined whitecap foam coverage fraction across the three cascades.
    pub fn foam_coverage(&self) -> f64 {
        (self.cascades[0].foam_coverage()
            + self.cascades[1].foam_coverage()
            + self.cascades[2].foam_coverage())
        .clamp(0.0, 1.0)
    }
}

#[inline]
pub(crate) fn step_one_f32_cascade(
    c: &mut OceanF32,
    plan: &FftPlanF32,
    scratch: &mut [f32],
    t: f64,
) {
    if !c.prepare_spectrum(t) {
        return;
    }
    let half = scratch.len() / 2;
    let (scratch_re, scratch_im) = scratch.split_at_mut(half);
    let no_chop = c.params().choppiness == 0.0;
    let (a_re, a_im, b_re, b_im) = c.fft_buffers_mut();
    if no_chop {
        let mut batch = [(a_re, b_im)];
        let _ = plan.ifft2d_batch_soa_unnormalized(&mut batch, scratch_re, scratch_im);
    } else {
        let mut batch = [(a_re, a_im), (b_re, b_im)];
        let _ = plan.ifft2d_batch_soa_unnormalized(&mut batch, scratch_re, scratch_im);
    }
    c.finalize_surface();
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn step_f32_cascades(
    cascades: &mut [OceanF32],
    plan: &FftPlanF32,
    scratch: &mut [f32],
    t: f64,
) {
    for c in cascades.iter_mut() {
        step_one_f32_cascade(c, plan, scratch, t);
    }
}

/// Three-cascade display-precision (`f32`) spectral ocean combining swell,
/// mid wind-waves and fine chop using batched four-wide [`F32x4`](simbiguity_math::F32x4)
/// SIMD radix-4 inverse FFTs and phasor recurrence.
#[derive(Debug, Clone)]
pub struct OceanCascadesF32 {
    cascades: [OceanF32; 3],
    plan: FftPlanF32,
    scratch: Vec<f32>,
}

impl OceanCascadesF32 {
    /// Builds a three-cascade `f32` display ocean from base `params` and
    /// `patch_sizes` ordered from largest swell to finest ripples.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn new(params: OceanParams, patch_sizes: [f64; 3]) -> Result<OceanCascadesF32, WaveError> {
        let params = params.validate()?;
        let plan = FftPlanF32::new(params.resolution)
            .map_err(|_| WaveError::InvalidParameter("resolution"))?;
        let scratch_len = plan.scratch_len_2d();

        let [p0, p1, p2] = cascade_band_params(params, patch_sizes);
        let c0 = OceanF32::new_unstepped(p0)?;
        let c1 = OceanF32::new_unstepped(p1)?;
        let c2 = OceanF32::new_unstepped(p2)?;
        let mut cascades = OceanCascadesF32 {
            cascades: [c0, c1, c2],
            plan,
            scratch: vec![0.0_f32; 2 * scratch_len],
        };
        cascades.step(0.0);
        Ok(cascades)
    }

    /// Evaluates all three `f32` display cascades at absolute time `t` (seconds),
    /// stepping each cascade through the shared `FftPlanF32` and L1 scratch so
    /// its grids stay hot in cache from spectrum fill through normals.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn step(&mut self, t: f64) {
        step_f32_cascades(&mut self.cascades, &self.plan, &mut self.scratch, t);
    }

    /// Returns the three `f32` display cascades `[swell, mid, detail]`.
    pub fn cascades(&self) -> &[OceanF32; 3] {
        &self.cascades
    }

    /// Combined surface height (m) summed over all three cascades at `(x, z)`.
    pub fn height_at(&self, x: f64, z: f64) -> f64 {
        self.cascades[0].height_at(x, z)
            + self.cascades[1].height_at(x, z)
            + self.cascades[2].height_at(x, z)
    }

    /// Combined surface orbital velocity (m/s) summed over all three cascades.
    pub fn velocity_at(&self, x: f64, z: f64) -> Vec3 {
        let v0 = self.cascades[0].velocity_at(x, z);
        let v1 = self.cascades[1].velocity_at(x, z);
        let v2 = self.cascades[2].velocity_at(x, z);
        Vec3::new(v0.x + v1.x + v2.x, v0.y + v1.y + v2.y, v0.z + v1.z + v2.z)
    }

    /// Combined significant wave height `√(H_s0² + H_s1² + H_s2²)` (metres).
    pub fn significant_wave_height(&self) -> f64 {
        let h0 = self.cascades[0].significant_wave_height();
        let h1 = self.cascades[1].significant_wave_height();
        let h2 = self.cascades[2].significant_wave_height();
        float::sqrt(h0 * h0 + h1 * h1 + h2 * h2)
    }

    /// Dominant spectral peak wavelength (metres) for the current wind, fetch and depth.
    pub fn dominant_wavelength(&self) -> f64 {
        dominant_wavelength_for(self.cascades[0].params())
    }

    /// Phase speed (m/s) of the dominant spectral peak wave.
    pub fn dominant_phase_speed(&self) -> f64 {
        dominant_phase_speed_for(self.cascades[0].params())
    }

    /// Combined whitecap foam coverage fraction across the three cascades.
    pub fn foam_coverage(&self) -> f64 {
        (self.cascades[0].foam_coverage()
            + self.cascades[1].foam_coverage()
            + self.cascades[2].foam_coverage())
        .clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spectrum::SpectrumKind;

    /// Three-cascade ocean partitions wavenumbers disjointly and recovers the
    /// expected wave height, peak wavelength, phase speed and gale whitecaps.
    #[test]
    fn cascades_partition_spectrum_and_grow_waves_with_wind() {
        let calm = OceanCascades::new(
            OceanParams::open_sea(3.2, 100.0, 250.0, 64, 42),
            DEFAULT_CASCADE_SIZES,
        )
        .expect("calm cascades");
        let mut gale_params = OceanParams::open_sea(16.0, 100.0, 250.0, 64, 42);
        gale_params.choppiness = 1.45;
        gale_params.foam_threshold = 0.80;
        let mut gale =
            OceanCascades::new(gale_params, DEFAULT_CASCADE_SIZES).expect("gale cascades");
        gale.step(2.5);

        assert!(gale.significant_wave_height() > calm.significant_wave_height() * 4.0);
        assert!(gale.dominant_wavelength() > calm.dominant_wavelength() * 4.0);
        assert!(gale.dominant_phase_speed() > calm.dominant_phase_speed() * 2.0);
        assert!(gale.foam_coverage() > 0.0);
        assert!(gale.height_at(3.0, -4.0).is_finite());
        assert!(gale.velocity_at(3.0, -4.0).y.is_finite());

        // Display-precision OceanCascadesF32 agrees closely with f64 OceanCascades.
        let mut gale32 =
            OceanCascadesF32::new(gale_params, DEFAULT_CASCADE_SIZES).expect("gale f32 cascades");
        gale32.step(2.5);
        assert!((gale32.significant_wave_height() - gale.significant_wave_height()).abs() <= 1e-2);
        assert!((gale32.dominant_wavelength() - gale.dominant_wavelength()).abs() <= 1e-9);
        assert!((gale32.dominant_phase_speed() - gale.dominant_phase_speed()).abs() <= 1e-9);
        assert!((gale32.height_at(3.0, -4.0) - gale.height_at(3.0, -4.0)).abs() <= 1e-2);
        assert!((gale32.velocity_at(3.0, -4.0).y - gale.velocity_at(3.0, -4.0).y).abs() <= 5e-2);
        assert!((gale32.foam_coverage() - gale.foam_coverage()).abs() <= 0.02);

        // Zero-choppiness batched path across both f64 and f32 cascades.
        let mut nc_params = OceanParams::open_sea(10.0, 100.0, 250.0, 32, 19);
        nc_params.choppiness = 0.0;
        let mut nc64 = OceanCascades::new(nc_params, DEFAULT_CASCADE_SIZES).expect("nc64");
        let mut nc32 = OceanCascadesF32::new(nc_params, DEFAULT_CASCADE_SIZES).expect("nc32");
        nc64.step(1.0);
        nc32.step(1.0);
        assert!((nc64.height_at(2.0, 5.0) - nc32.height_at(2.0, 5.0)).abs() <= 1e-2);
    }

    use simbiguity_core::parallel::ThreadPool;
    use simbiguity_core::timing::{
        check_ratio_budget, measure_interleaved_ratio, throughput_reference_work_loop,
        FramePacingStats, RatioMeasurement,
    };

    /// Verifies `OceanCascades` produces bit-identical displacement, normals,
    /// and foam across serial execution and 1-, 2-, and 4-thread `ThreadPool`
    /// executors, covering choppy waves, zero-chop waves, redundant same-time
    /// steps, `Clone`, `Debug`, `executor`, and `clear_executor`.
    #[test]
    fn ocean_cascades_parallel_matches_serial_bit_identically() {
        for choppiness in [1.1, 0.0] {
            let mut params = OceanParams::open_sea(10.0, 100.0, 250.0, 32, 42);
            params.choppiness = choppiness;
            let mut serial =
                OceanCascades::new(params, DEFAULT_CASCADE_SIZES).expect("serial cascades");
            assert_eq!(serial.threads(), 1);
            assert!(serial.executor().is_none());

            let steps = [0.0, 0.1, 0.2, 0.2, 0.3];
            for &t in &steps {
                serial.step(t);
            }

            for threads in [1usize, 2, 4] {
                let pool = Arc::new(ThreadPool::new(threads));
                let mut par =
                    OceanCascades::new(params, DEFAULT_CASCADE_SIZES).expect("parallel cascades");
                par.set_executor(pool);
                assert_eq!(par.threads(), threads);
                assert!(par.executor().is_some());
                assert!(alloc::format!("{par:?}").contains("OceanCascades"));

                let mut cloned = par.clone();
                assert_eq!(cloned.threads(), threads);

                for &t in &steps {
                    par.step(t);
                    cloned.step(t);
                }

                for idx in 0..3 {
                    assert_eq!(
                        par.cascades()[idx].displacement(),
                        serial.cascades()[idx].displacement(),
                        "disp mismatch (chop={choppiness}, threads={threads}, cascade={idx})"
                    );
                    assert_eq!(
                        par.cascades()[idx].normals(),
                        serial.cascades()[idx].normals(),
                        "normals mismatch (chop={choppiness}, threads={threads}, cascade={idx})"
                    );
                    assert_eq!(
                        par.cascades()[idx].foam(),
                        serial.cascades()[idx].foam(),
                        "foam mismatch (chop={choppiness}, threads={threads}, cascade={idx})"
                    );
                    assert_eq!(
                        cloned.cascades()[idx].displacement(),
                        serial.cascades()[idx].displacement(),
                    );
                }

                par.clear_executor();
                assert_eq!(par.threads(), 1);
                assert!(par.executor().is_none());
                par.step(0.4);
                let mut serial_next = serial.clone();
                serial_next.step(0.4);
                assert_eq!(
                    par.cascades()[2].displacement(),
                    serial_next.cascades()[2].displacement()
                );
            }
        }
    }

    /// Maximum allowed median ratio of one `3 × 256²` `OceanCascades::step`
    /// over `throughput_reference_work_loop(500_000)`.
    ///
    /// On the reference 2.25 GHz x86_64 host one steady-state `f64` cascade
    /// step takes ~4.95 ms in `native` (~1.18×) and ~6.33 ms in optimised `dev`
    /// test builds (~1.51×) versus ~4.18 ms for the reference loop (down from
    /// ~24.5 ms / ~5.8× before SIMD radix-4 + phasor recurrence). On Apple
    /// Silicon (`macos-26-arm64`) the pure-ALU reference loop speeds up faster
    /// (~1.72–1.83 ms) than the L2/L3-bound 3×256² FFTs (~4.02–5.47 ms,
    /// ~2.34–2.79×), still well under the 6 ms target. A 3.5× limit catches
    /// regressions cleanly across x86_64 and ARM runners without tripping on
    /// Apple Silicon cloud variance.
    const OCEAN_256_STEP_MAX_RATIO: f64 = 3.5;

    /// Returns whether the step-cost budget should be enforced for the active build:
    /// required whenever `simbiguity-waves` is compiled with optimisations enabled
    /// (including default `cargo test` via `[profile.dev.package.simbiguity-waves]`),
    /// and skipped only under unoptimised builds or `cargo llvm-cov` (`cfg(coverage)`).
    fn should_enforce_step_cost_budget(optimized: bool, coverage: bool) -> bool {
        optimized && !coverage
    }

    /// Times `rounds` interleaved pairs of `OceanCascades::step` (starting from
    /// steady-state time `start_t` with uniform step `0.1 s`) against `ref_work`
    /// and returns the ratio summary.
    fn measure_step_cost_ratio<R: FnMut()>(
        cascades: &mut OceanCascades,
        start_t: f64,
        rounds: usize,
        mut ref_work: R,
    ) -> RatioMeasurement {
        // Warm up the reference workload once.
        ref_work();

        let mut step_idx = 0u32;
        measure_interleaved_ratio(
            rounds,
            || {
                step_idx += 1;
                cascades.step(start_t + f64::from(step_idx) * 0.1);
            },
            ref_work,
        )
    }

    /// Validates measured ocean-vs-reference ratios and enforces
    /// `median_ratio <= max_ratio` when `enforce` is `true`.
    fn check_step_cost_ratio(
        measurement: &RatioMeasurement,
        max_ratio: f64,
        enforce: bool,
    ) -> Result<(), std::string::String> {
        check_ratio_budget(measurement, max_ratio, enforce, "ocean_256_step_cost")
    }

    /// Budget enforcement is active iff optimisations are enabled and coverage
    /// instrumentation is off.
    #[test]
    fn step_cost_budget_enforcement_gate() {
        assert!(should_enforce_step_cost_budget(true, false));
        assert!(!should_enforce_step_cost_budget(true, true));
        assert!(!should_enforce_step_cost_budget(false, false));
        assert!(!should_enforce_step_cost_budget(false, true));
    }

    /// Ratio budget check rejects measurements above `max_ratio` only when
    /// enforcement is active, and always rejects non-finite or non-positive
    /// ratios.
    #[test]
    fn step_cost_budget_check_enforces_limit_when_enabled() {
        let mk = |median_ratio: f64| RatioMeasurement {
            ratios: alloc::vec![median_ratio],
            median_ratio,
            min_ratio: median_ratio,
            max_ratio: median_ratio,
            median_subject_ms: 5.5,
            median_reference_ms: 4.2,
        };
        assert!(check_step_cost_ratio(&mk(1.3), OCEAN_256_STEP_MAX_RATIO, true).is_ok());
        assert!(check_step_cost_ratio(
            &mk(OCEAN_256_STEP_MAX_RATIO),
            OCEAN_256_STEP_MAX_RATIO,
            true
        )
        .is_ok());

        let over = OCEAN_256_STEP_MAX_RATIO + 0.5;
        let err = check_step_cost_ratio(&mk(over), OCEAN_256_STEP_MAX_RATIO, true)
            .expect_err("over-budget ratio should fail when enforced");
        assert!(
            err.contains("ocean_256_step_cost"),
            "unexpected error: {err}"
        );
        assert!(err.contains("4.000x"), "unexpected error: {err}");

        assert!(check_step_cost_ratio(&mk(10.0), OCEAN_256_STEP_MAX_RATIO, false).is_ok());
        assert!(check_step_cost_ratio(&mk(0.0), OCEAN_256_STEP_MAX_RATIO, false).is_err());
        assert!(check_step_cost_ratio(&mk(-0.1), OCEAN_256_STEP_MAX_RATIO, false).is_err());
        assert!(check_step_cost_ratio(&mk(f64::NAN), OCEAN_256_STEP_MAX_RATIO, false).is_err());
        assert!(
            check_step_cost_ratio(&mk(f64::INFINITY), OCEAN_256_STEP_MAX_RATIO, false).is_err()
        );
    }

    /// Default workspace test runs compile `simbiguity-waves` with optimisations
    /// enabled (`cfg(optimized_waves)`), so the 256×256 step ratio budget is
    /// enforced rather than silently skipped by `debug_assertions`.
    #[test]
    fn default_test_build_enables_optimized_waves() {
        assert!(
            should_enforce_step_cost_budget(cfg!(optimized_waves), false),
            "expected simbiguity-waves to compile with opt-level >= 2 in default test runs"
        );
        assert_eq!(
            should_enforce_step_cost_budget(cfg!(optimized_waves), cfg!(coverage)),
            !cfg!(coverage)
        );
    }

    /// Ratio timing helper records finite positive ratios with `min <= median <= max`.
    #[test]
    fn measure_step_cost_records_ordered_positive_ratios() {
        let mut cascades = OceanCascades::new(
            OceanParams::open_sea(10.0, 100.0, 250.0, 64, 7),
            DEFAULT_CASCADE_SIZES,
        )
        .expect("3x64 cascades");
        cascades.step(0.0);
        cascades.step(0.1);
        let m1 = measure_step_cost_ratio(&mut cascades, 0.1, 1, || {
            core::hint::black_box(throughput_reference_work_loop(20_000));
        });
        assert_eq!(m1.ratios.len(), 1);
        assert!(m1.median_ratio.is_finite() && m1.median_ratio > 0.0);

        let m3 = measure_step_cost_ratio(&mut cascades, 0.2, 3, || {
            core::hint::black_box(throughput_reference_work_loop(20_000));
        });
        assert_eq!(m3.ratios.len(), 3);
        assert!(m3.min_ratio <= m3.median_ratio);
        assert!(m3.median_ratio <= m3.max_ratio);
    }

    /// Plan acceptance value (advisory): stepping three `256 × 256` cascades
    /// natively with a 4-thread [`ThreadPool`] holds `<= 2.0 ms` per step
    /// (raw per-step p99 and max via `FramePacingStats::record`, no averaging).
    #[test]
    #[ignore = "realtime_budget"]
    fn ocean_256_step_cost() {
        const FRAMES: usize = 120;
        const BUDGET_MS: f64 = 2.0;

        let mut params = OceanParams::open_sea(10.0, 100.0, 250.0, 256, 7);
        params.spectrum = SpectrumKind::PiersonMoskowitz;
        let mut cascades =
            OceanCascades::new(params, DEFAULT_CASCADE_SIZES).expect("3x256 cascades");
        let threads = std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .clamp(1, 8);
        cascades.set_executor(Arc::new(ThreadPool::new(threads)));
        // One warm-up step seeds the uniform-dt phasor rotor and wakes pool workers.
        cascades.step(0.1);

        let enforce_budget = should_enforce_step_cost_budget(cfg!(optimized_waves), cfg!(coverage));
        let frames = if enforce_budget { FRAMES } else { 4 };
        let stats = FramePacingStats::record(frames, |frame| {
            let t = 0.1 + ((frame + 1) as f64) * 0.1;
            cascades.step(t);
            core::hint::black_box(cascades.cascades()[0].displacement()[0].y);
        });
        assert!(cascades.significant_wave_height() > 1.5);
        std::eprintln!("{}", stats.summary("ocean_256_step_cost"));
        stats
            .check_budget(BUDGET_MS, enforce_budget, "ocean_256_step_cost")
            .unwrap_or_else(|e| panic!("{e}"));
    }

    /// Stepping three `256 × 256` cascades serially stays within the same-run
    /// SIMD throughput ratio budget (`OCEAN_256_STEP_MAX_RATIO` ×
    /// `throughput_reference_work_loop(500_000)`) across x86_64 and ARM runners.
    #[test]
    #[ignore = "same_run_ratio"]
    fn ocean_256_step_ratio() {
        const REF_ITERS: u32 = 500_000;
        let mut params = OceanParams::open_sea(10.0, 100.0, 250.0, 256, 7);
        params.spectrum = SpectrumKind::PiersonMoskowitz;
        let mut cascades =
            OceanCascades::new(params, DEFAULT_CASCADE_SIZES).expect("3x256 cascades");
        // Warm up buffers and seed the uniform-dt phasor rotor.
        cascades.step(0.0);
        cascades.step(0.1);
        let enforce_budget = should_enforce_step_cost_budget(cfg!(optimized_waves), cfg!(coverage));
        let rounds = if enforce_budget { 5usize } else { 1usize };
        let measurement = measure_step_cost_ratio(&mut cascades, 0.1, rounds, || {
            core::hint::black_box(throughput_reference_work_loop(REF_ITERS));
        });
        if let Err(msg) =
            check_step_cost_ratio(&measurement, OCEAN_256_STEP_MAX_RATIO, enforce_budget)
        {
            panic!("{msg}");
        }
        assert!(cascades.significant_wave_height() > 1.5);
        std::eprintln!(
            "ocean_256_step_ratio: median {:.3}x of throughput_ref({}) (range {:.3}x..{:.3}x; step {:.2} ms vs ref {:.2} ms)",
            measurement.median_ratio,
            REF_ITERS,
            measurement.min_ratio,
            measurement.max_ratio,
            measurement.median_subject_ms,
            measurement.median_reference_ms,
        );
    }
}
