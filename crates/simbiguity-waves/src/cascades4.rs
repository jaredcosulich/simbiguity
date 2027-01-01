//! Four-cascade display-precision (`f32`) spectral ocean spanning long 500 m
//! ocean swell down to ~50 cm capillary-gravity ripples.

use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::parallel::Executor;
#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
use simbiguity_core::parallel::{parallel_for_chunks_pair_mut, Chunks};
use simbiguity_math::{float, FftPlanF32, Vec3};

use crate::cascades::step_f32_cascades;
#[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
use crate::cascades::step_one_f32_cascade;
use crate::error::WaveError;
use crate::ocean_f32::OceanF32;
use crate::ocean_params::OceanParams;
use crate::ocean_spectrum::{
    cascade_band_params_4, dominant_phase_speed_for, dominant_wavelength_for,
};

/// Four-cascade non-integer-ratio patch sizes (metres) spanning long 500 m
/// ocean swell down to ~50 cm fine capillary-gravity ripples at 128²+.
pub const DEFAULT_CASCADE_SIZES_4: [f64; 4] = [500.0, 131.0, 37.0, 9.3];

/// Four-cascade display-precision (`f32`) spectral ocean spanning long 500 m
/// ocean swell, wind sea, medium chop, and fine ~50 cm capillary-gravity
/// ripples with disjoint wavenumber bands and shared SIMD radix-4 FFT scratch.
pub struct OceanCascades4F32 {
    cascades: [OceanF32; 4],
    plan: FftPlanF32,
    scratch: Vec<f32>,
    #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
    parallel_scratch: [Vec<f32>; 4],
    #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
    executor: Option<Arc<dyn Executor>>,
}

impl core::fmt::Debug for OceanCascades4F32 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("OceanCascades4F32")
            .field("cascades", &self.cascades)
            .field("plan", &self.plan)
            .field("threads", &self.threads())
            .finish()
    }
}

impl Clone for OceanCascades4F32 {
    fn clone(&self) -> Self {
        Self {
            cascades: self.cascades.clone(),
            plan: self.plan.clone(),
            scratch: self.scratch.clone(),
            #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
            parallel_scratch: self.parallel_scratch.clone(),
            #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
            executor: self.executor.clone(),
        }
    }
}

impl OceanCascades4F32 {
    /// Builds a four-cascade `f32` display ocean from base `params` and
    /// `patch_sizes` ordered from largest swell to finest ripples.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn new(params: OceanParams, patch_sizes: [f64; 4]) -> Result<OceanCascades4F32, WaveError> {
        let params = params.validate()?;
        let plan = FftPlanF32::new(params.resolution)
            .map_err(|_| WaveError::InvalidParameter("resolution"))?;
        let scratch_len = plan.scratch_len_2d();

        let band_params = cascade_band_params_4(params, patch_sizes);
        let mut built = Vec::with_capacity(4);
        for p in band_params {
            built.push(OceanF32::new_unstepped(p)?);
        }
        let Ok(cascades) = <[OceanF32; 4]>::try_from(built) else {
            return Err(WaveError::InvalidParameter("resolution"));
        };
        let mut ocean = OceanCascades4F32 {
            cascades,
            plan,
            scratch: vec![0.0_f32; 2 * scratch_len],
            #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
            parallel_scratch: [Vec::new(), Vec::new(), Vec::new(), Vec::new()],
            #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
            executor: None,
        };
        ocean.step(0.0);
        Ok(ocean)
    }

    /// Attaches a parallel [`Executor`] so the four independent cascades step
    /// concurrently across worker threads, bit-identical to single-threaded
    /// execution.
    pub fn set_executor(&mut self, executor: Arc<dyn Executor>) {
        #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
        {
            let need = self.scratch.len();
            for buf in &mut self.parallel_scratch {
                if buf.len() != need {
                    buf.resize(need, 0.0_f32);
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

    /// Evaluates all four `f32` cascades at absolute time `t` (seconds).
    ///
    /// When an [`Executor`] with more than one thread is attached, the four
    /// cascades dispatch concurrently using disjoint per-cascade FFT scratch
    /// buffers, keeping every float operation in the exact same order as serial
    /// execution.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn step(&mut self, t: f64) {
        #[cfg(any(not(target_arch = "wasm32"), target_os = "wasi"))]
        if let Some(exec) = self.executor.as_deref() {
            if exec.threads() > 1 {
                let n = self.cascades[0].params().resolution;
                let work_units = 4 * n * n * 4;
                let chunks = Chunks::new(4, 4);
                let plan = &self.plan;
                parallel_for_chunks_pair_mut(
                    exec,
                    &mut self.cascades,
                    &mut self.parallel_scratch,
                    &chunks,
                    1,
                    work_units,
                    |_, _, cas_slice, scr_slice| {
                        for (c, scr) in cas_slice.iter_mut().zip(scr_slice.iter_mut()) {
                            step_one_f32_cascade(c, plan, scr, t);
                        }
                    },
                );
                return;
            }
        }
        step_f32_cascades(&mut self.cascades, &self.plan, &mut self.scratch, t);
    }

    /// Returns the four `f32` cascades `[swell, wind_sea, chop, ripples]`.
    pub fn cascades(&self) -> &[OceanF32; 4] {
        &self.cascades
    }

    /// Combined surface height (m) summed over all four cascades at `(x, z)`.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn height_at(&self, x: f64, z: f64) -> f64 {
        let mut h = 0.0;
        for c in self.cascades.as_slice() {
            h += c.height_at(x, z);
        }
        h
    }

    /// Combined surface orbital velocity (m/s) summed over all four cascades.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn velocity_at(&self, x: f64, z: f64) -> Vec3 {
        let mut v = Vec3::ZERO;
        for c in self.cascades.as_slice() {
            v += c.velocity_at(x, z);
        }
        v
    }

    /// Combined significant wave height `√(Σ H_si²)` across all four cascades (metres).
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn significant_wave_height(&self) -> f64 {
        let mut sum_sq = 0.0;
        for c in self.cascades.as_slice() {
            let hi = c.significant_wave_height();
            sum_sq += hi * hi;
        }
        float::sqrt(sum_sq)
    }

    /// Dominant spectral peak wavelength (metres) for the current wind, fetch and depth.
    pub fn dominant_wavelength(&self) -> f64 {
        dominant_wavelength_for(self.cascades[0].params())
    }

    /// Phase speed (m/s) of the dominant spectral peak wave.
    pub fn dominant_phase_speed(&self) -> f64 {
        dominant_phase_speed_for(self.cascades[0].params())
    }

    /// Combined whitecap foam coverage fraction across all four cascades.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn foam_coverage(&self) -> f64 {
        let mut f = 0.0;
        for c in self.cascades.as_slice() {
            f += c.foam_coverage();
        }
        f.clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_core::parallel::ThreadPool;
    use simbiguity_core::timing::{
        check_ratio_budget, measure_interleaved_ratio, throughput_reference_work_loop,
    };
    use simbiguity_core::Fingerprint;

    fn fingerprint_ocean4(ocean: &OceanCascades4F32) -> u64 {
        let mut fp = Fingerprint::new();
        for c in ocean.cascades().as_slice() {
            fp.f32s(c.dx())
                .f32s(c.height())
                .f32s(c.dz())
                .f32s(c.norm_x())
                .f32s(c.norm_y())
                .f32s(c.norm_z())
                .f32s(c.foam());
        }
        fp.finish()
    }

    fn count_differing_bits(a: &OceanCascades4F32, b: &OceanCascades4F32) -> usize {
        let mut diff = 0usize;
        for (ca, cb) in a.cascades().iter().zip(b.cascades().iter()) {
            let pairs: [(&[f32], &[f32]); 7] = [
                (ca.dx(), cb.dx()),
                (ca.height(), cb.height()),
                (ca.dz(), cb.dz()),
                (ca.norm_x(), cb.norm_x()),
                (ca.norm_y(), cb.norm_y()),
                (ca.norm_z(), cb.norm_z()),
                (ca.foam(), cb.foam()),
            ];
            for (sa, sb) in pairs {
                for (&va, &vb) in sa.iter().zip(sb.iter()) {
                    diff += (va.to_bits() ^ vb.to_bits()).count_ones() as usize;
                }
            }
        }
        diff
    }

    fn default_demo_params(res: usize) -> OceanParams {
        let mut params = OceanParams::open_sea(9.0, 80.0, 250_000.0, res, 42);
        params.choppiness = 1.212;
        params.foam_threshold = 0.66;
        params.swell = 0.14;
        params
    }

    /// Verifies `OceanCascades4F32` partitions 4 disjoint wavenumber bands from
    /// 500 m swell down to 9.3 m ripples, grows wave height with wind, and
    /// supports zero-choppiness and invalid-parameter validation.
    #[test]
    fn four_cascade_ocean_partitions_spectrum_and_grows_with_wind() {
        let mut bad = OceanParams::open_sea(9.0, 80.0, 250.0, 12, 42);
        bad.resolution = 12;
        assert!(OceanCascades4F32::new(bad, DEFAULT_CASCADE_SIZES_4).is_err());

        let calm = OceanCascades4F32::new(
            OceanParams::open_sea(3.0, 100.0, 250.0, 32, 42),
            DEFAULT_CASCADE_SIZES_4,
        )
        .expect("calm 4-cascade ocean");
        let mut gale_params = OceanParams::open_sea(16.0, 100.0, 300.0, 32, 42);
        gale_params.choppiness = 1.45;
        gale_params.foam_threshold = 0.80;
        let mut gale =
            OceanCascades4F32::new(gale_params, DEFAULT_CASCADE_SIZES_4).expect("gale 4-cascade");
        gale.step(2.5);

        let cs = gale.cascades();
        assert_eq!(cs[0].params().k_min, 0.0);
        assert_eq!(cs[0].params().k_max, cs[1].params().k_min);
        assert_eq!(cs[1].params().k_max, cs[2].params().k_min);
        assert_eq!(cs[2].params().k_max, cs[3].params().k_min);
        assert!(cs[3].params().k_max.is_infinite());

        assert!(gale.significant_wave_height() > calm.significant_wave_height() * 4.0);
        assert!(gale.dominant_wavelength() > calm.dominant_wavelength() * 4.0);
        assert!(gale.dominant_phase_speed() > calm.dominant_phase_speed() * 2.0);
        assert!(gale.foam_coverage() > 0.0);
        assert!(gale.height_at(4.0, -7.0).is_finite());
        assert!(gale.velocity_at(4.0, -7.0).y.is_finite());

        let mut nc_params = OceanParams::open_sea(10.0, 80.0, 200.0, 32, 7);
        nc_params.choppiness = 0.0;
        let mut nc =
            OceanCascades4F32::new(nc_params, DEFAULT_CASCADE_SIZES_4).expect("no-chop 4-cascade");
        nc.step(1.0);
        assert!(nc.significant_wave_height() > 0.5);
    }

    /// Plan required acceptance test (`ocean4_hash_identical_serial_vs_pool`):
    /// stepping `OceanCascades4F32` for 30 frames on 1-, 2-, and 4-thread
    /// `ThreadPool`s produces 0 differing bits across displacement, normals,
    /// and foam compared with single-threaded serial execution, and preserves
    /// `Clone`/`Debug`/`clear_executor` invariants.
    #[test]
    fn ocean4_hash_identical_serial_vs_pool() {
        #[cfg(not(coverage))]
        let (res, steps) = (128usize, 30usize);
        #[cfg(coverage)]
        let (res, steps) = (32usize, 6usize);

        let params = default_demo_params(res);
        let dt = 1.0 / 60.0;

        let mut serial =
            OceanCascades4F32::new(params, DEFAULT_CASCADE_SIZES_4).expect("serial ocean4");
        assert_eq!(serial.threads(), 1);
        assert!(serial.executor().is_none());
        for i in 1..=steps {
            serial.step(i as f64 * dt);
        }
        let baseline = fingerprint_ocean4(&serial);

        for &threads in &[1usize, 2, 4] {
            let mut pooled =
                OceanCascades4F32::new(params, DEFAULT_CASCADE_SIZES_4).expect("pooled ocean4");
            let pool = Arc::new(ThreadPool::with_min_work(threads, 0));
            pooled.set_executor(pool as Arc<dyn Executor>);
            assert_eq!(pooled.threads(), threads);
            assert!(pooled.executor().is_some());
            let debug_str = alloc::format!("{pooled:?}");
            assert!(debug_str.contains("OceanCascades4F32"));

            for i in 1..=steps {
                pooled.step(i as f64 * dt);
            }
            assert_eq!(
                count_differing_bits(&serial, &pooled),
                0,
                "threads={threads}: expected 0 differing bits vs serial"
            );
            assert_eq!(
                fingerprint_ocean4(&pooled),
                baseline,
                "threads={threads}: fingerprint mismatch vs serial"
            );

            // Cloned ocean preserves executor and bit-identical stepping; clearing
            // reverts cleanly back to single-threaded serial execution.
            let mut cloned = pooled.clone();
            assert_eq!(cloned.threads(), threads);
            cloned.step((steps + 1) as f64 * dt);
            let mut serial_next = serial.clone();
            serial_next.step((steps + 1) as f64 * dt);
            assert_eq!(count_differing_bits(&serial_next, &cloned), 0);

            pooled.clear_executor();
            assert_eq!(pooled.threads(), 1);
            assert!(pooled.executor().is_none());
            pooled.step((steps + 1) as f64 * dt);
            assert_eq!(count_differing_bits(&serial_next, &pooled), 0);
        }
    }

    /// Returns the count of distinct physical CPU cores visible to this process.
    ///
    /// Four equal SIMD wave cascades run in `ceil(4 / physical_cores)` waves:
    /// on 2 physical cores (e.g. 4-vCPU SMT CI runners) or 3 physical cores
    /// (e.g. 3-core ARM64 VMs), 4 cascades require 2 full waves so ideal
    /// speedup is physically capped near `2.0x`. The `>= 2.5x` 4-core target
    /// requires at least 4 distinct physical cores.
    fn physical_core_count() -> usize {
        #[cfg(target_os = "linux")]
        {
            let mut pairs = alloc::vec::Vec::new();
            if let Ok(entries) = std::fs::read_dir("/sys/devices/system/cpu") {
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    let Some(s) = name.to_str() else { continue };
                    let Some(rest) = s.strip_prefix("cpu") else {
                        continue;
                    };
                    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
                        continue;
                    }
                    let topo = entry.path().join("topology");
                    let Ok(pkg) = std::fs::read_to_string(topo.join("physical_package_id")) else {
                        continue;
                    };
                    let Ok(core) = std::fs::read_to_string(topo.join("core_id")) else {
                        continue;
                    };
                    let pair = (
                        alloc::string::String::from(pkg.trim()),
                        alloc::string::String::from(core.trim()),
                    );
                    if !pairs.contains(&pair) {
                        pairs.push(pair);
                    }
                }
            }
            if !pairs.is_empty() {
                return pairs.len();
            }
        }
        std::thread::available_parallelism().map_or(1, usize::from)
    }

    /// Plan target acceptance test (`ocean4_128_pool_speedup >= 2.5x`):
    /// measures same-run interleaved serial ÷ 4-thread `ThreadPool` step time
    /// on 128² four-cascade `OceanCascades4F32` and asserts bit-identical state.
    #[test]
    #[ignore = "same_run_ratio"]
    fn ocean4_128_pool_speedup() {
        let params = default_demo_params(128);
        let dt = 1.0 / 60.0;
        let mut serial =
            OceanCascades4F32::new(params, DEFAULT_CASCADE_SIZES_4).expect("serial ocean4");
        let mut pool4 =
            OceanCascades4F32::new(params, DEFAULT_CASCADE_SIZES_4).expect("pool4 ocean4");
        let avail = std::thread::available_parallelism().map_or(4, usize::from);
        let phys_cores = physical_core_count().min(avail);
        let pool_threads = avail.clamp(1, 4);
        pool4.set_executor(Arc::new(ThreadPool::with_min_work(pool_threads, 0)) as Arc<dyn Executor>);

        // Warm up caches, phasor rotors, and worker threads.
        for i in 1..=3 {
            let t = i as f64 * dt;
            serial.step(t);
            pool4.step(t);
        }

        const STEPS_PER_ROUND: u32 = 8;
        let mut serial_idx = 3u32;
        let mut pool_idx = 3u32;
        let m = measure_interleaved_ratio(
            9,
            || {
                for _ in 0..STEPS_PER_ROUND {
                    serial_idx += 1;
                    serial.step(f64::from(serial_idx) * dt);
                }
            },
            || {
                for _ in 0..STEPS_PER_ROUND {
                    pool_idx += 1;
                    pool4.step(f64::from(pool_idx) * dt);
                }
            },
        );

        assert_eq!(count_differing_bits(&serial, &pool4), 0);
        assert_eq!(fingerprint_ocean4(&serial), fingerprint_ocean4(&pool4));

        let speedup = m.median_ratio;
        std::eprintln!(
            "ocean4_128_pool_speedup: median {:.2}x (range {:.2}x..{:.2}x; serial {:.2} ms vs {pool_threads}t {:.2} ms; physical_cores={phys_cores})",
            speedup,
            m.min_ratio,
            m.max_ratio,
            m.median_subject_ms,
            m.median_reference_ms,
        );
        let enforce = cfg!(optimized_waves) && !cfg!(coverage);
        if enforce && phys_cores >= 4 {
            assert!(
                speedup >= 2.5,
                "ocean4_128_pool_speedup {speedup:.2}x < 2.50x (serial {:.2} ms vs {pool_threads}t {:.2} ms; physical_cores={phys_cores})",
                m.median_subject_ms,
                m.median_reference_ms,
            );
        } else if enforce && phys_cores >= 2 {
            assert!(
                speedup >= 1.5,
                "ocean4_128_pool_speedup {speedup:.2}x < 1.50x on {phys_cores} physical cores (serial {:.2} ms vs {pool_threads}t {:.2} ms)",
                m.median_subject_ms,
                m.median_reference_ms,
            );
        }
    }

    /// Plan advisory acceptance test (`ocean4_128_step_cost <= 1.0x`):
    /// serial step-cost ratio guard for 128² four-cascade `OceanCascades4F32`
    /// against `throughput_reference_work_loop(500_000)`.
    #[test]
    #[ignore = "same_run_ratio"]
    fn ocean4_128_step_cost() {
        const REF_ITERS: u32 = 500_000;
        const MAX_RATIO: f64 = 1.0;

        let params = default_demo_params(128);
        let dt = 1.0 / 60.0;
        let mut ocean =
            OceanCascades4F32::new(params, DEFAULT_CASCADE_SIZES_4).expect("128^2 ocean4");
        ocean.step(dt);
        ocean.step(2.0 * dt);
        core::hint::black_box(throughput_reference_work_loop(REF_ITERS));

        let enforce = cfg!(optimized_waves) && !cfg!(coverage);
        let rounds = if enforce { 7usize } else { 1usize };
        let mut step_idx = 2u32;
        let m = measure_interleaved_ratio(
            rounds,
            || {
                step_idx += 1;
                ocean.step(f64::from(step_idx) * dt);
            },
            || {
                core::hint::black_box(throughput_reference_work_loop(REF_ITERS));
            },
        );
        check_ratio_budget(&m, MAX_RATIO, enforce, "ocean4_128_step_cost")
            .unwrap_or_else(|e| panic!("{e}"));
        std::eprintln!(
            "ocean4_128_step_cost: median {:.3}x of throughput_ref({}) (range {:.3}x..{:.3}x; step {:.2} ms vs ref {:.2} ms)",
            m.median_ratio,
            REF_ITERS,
            m.min_ratio,
            m.max_ratio,
            m.median_subject_ms,
            m.median_reference_ms,
        );
    }
}
