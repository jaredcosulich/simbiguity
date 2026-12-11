//! Three-cascade spectral ocean combining swell, wind-sea and fine chop
//! across non-repeating patch lengths with disjoint wavenumber bands.

use core::f64::consts::TAU;

use simbiguity_math::float;
use simbiguity_math::Vec3;

use crate::error::WaveError;
use crate::ocean::Ocean;
use crate::ocean_params::OceanParams;
use crate::spectrum::{jonswap_parameters, phase_speed, wavelength};

/// Default non-integer-ratio cascade patch sizes (metres): long swell, mid
/// wind-sea, and fine choppy capillary-gravity ripples.
pub const DEFAULT_CASCADE_SIZES: [f64; 3] = [250.0, 67.0, 17.0];

/// Three-cascade spectral ocean combining swell, mid wind-waves and fine chop
/// across non-repeating patch lengths so the sea never tiles visibly.
#[derive(Debug, Clone)]
pub struct OceanCascades {
    cascades: [Ocean; 3],
}

impl OceanCascades {
    /// Builds a three-cascade ocean from base `params` (ignoring `params.patch_size`,
    /// `params.k_min` and `params.k_max`) with patch lengths `patch_sizes`
    /// ordered from largest swell to finest ripples.
    pub fn new(params: OceanParams, patch_sizes: [f64; 3]) -> Result<OceanCascades, WaveError> {
        // Partition wavenumbers across the three cascades so total spectral
        // energy is preserved with zero overlap between bands.
        let k_cut_01 = TAU / (patch_sizes[1] * 0.55);
        let k_cut_12 = TAU / (patch_sizes[2] * 0.55);
        let bands = [
            (0.0, k_cut_01),
            (k_cut_01, k_cut_12),
            (k_cut_12, f64::INFINITY),
        ];
        let seeds = [
            params.seed,
            params.seed.wrapping_add(0x9e37_79b9_7f4a_7c15),
            params.seed.wrapping_add(0xbf58_476d_1ce4_e5b9),
        ];
        let c0 = Ocean::new(OceanParams {
            patch_size: patch_sizes[0],
            seed: seeds[0],
            k_min: bands[0].0,
            k_max: bands[0].1,
            ..params
        })?;
        let c1 = Ocean::new(OceanParams {
            patch_size: patch_sizes[1],
            seed: seeds[1],
            k_min: bands[1].0,
            k_max: bands[1].1,
            ..params
        })?;
        let c2 = Ocean::new(OceanParams {
            patch_size: patch_sizes[2],
            seed: seeds[2],
            k_min: bands[2].0,
            k_max: bands[2].1,
            ..params
        })?;
        Ok(OceanCascades {
            cascades: [c0, c1, c2],
        })
    }

    /// Evaluates all three cascades at absolute time `t` (seconds).
    pub fn step(&mut self, t: f64) {
        self.cascades[0].step(t);
        self.cascades[1].step(t);
        self.cascades[2].step(t);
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
        let p = self.cascades[0].params();
        let (_, omega_p, _) = jonswap_parameters(p.wind_speed, p.fetch);
        wavelength(TAU / omega_p.max(1e-3), p.depth)
    }

    /// Phase speed (m/s) of the dominant spectral peak wave.
    pub fn dominant_phase_speed(&self) -> f64 {
        let lam = self.dominant_wavelength();
        if lam <= 1e-6 {
            return 0.0;
        }
        phase_speed(TAU / lam, self.cascades[0].params().depth)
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
    }

    use simbiguity_core::timing::{
        check_ratio_budget, measure_interleaved_ratio, RatioMeasurement,
    };
    use simbiguity_math::{Complex, FftPlan};

    /// Maximum allowed median ratio of one 3×256² `OceanCascades::step` over a
    /// same-run reference batch of 6 × 256² 2D inverse FFTs (matching the 6
    /// 2D IFFTs inside one three-cascade step).
    ///
    /// Replaces the fixed single-host `OCEAN_256_STEP_BUDGET_MS = 60.0 ms`
    /// wall-clock limit (calibrated on one 2.25 GHz core where a step measured
    /// ~24.5 ms = ~1.9× its 6 × 2D IFFT work) so the regression guard holds on
    /// any machine. Separately note: the original 2.0 ms advisory target is
    /// ~12× below the ~24.5 ms measured; pursuing that gap is left as an
    /// explicit future decision.
    const OCEAN_256_STEP_MAX_RATIO: f64 = 4.0;

    /// Returns whether the step-cost budget should be enforced for the active build:
    /// required whenever `simbiguity-waves` is compiled with optimisations enabled
    /// (including default `cargo test` via `[profile.dev.package.simbiguity-waves]`),
    /// and skipped only under unoptimised builds or `cargo llvm-cov` (`cfg(coverage)`).
    fn should_enforce_step_cost_budget(optimized: bool, coverage: bool) -> bool {
        optimized && !coverage
    }

    /// Runs `count` deterministic `n × n` 2D inverse FFTs from `template` into
    /// `buf` using `plan`, providing the same-run FFT reference loop for
    /// [`ocean_256_step_cost`].
    fn reference_fft2d_batch(
        plan: &FftPlan,
        template: &[Complex],
        buf: &mut [Complex],
        scratch: &mut [Complex],
        count: usize,
    ) {
        for _ in 0..count {
            buf.copy_from_slice(template);
            let _ = plan.ifft2d_square_unnormalized(buf, scratch);
            core::hint::black_box(buf[0]);
        }
    }

    /// Times `rounds` interleaved pairs of `OceanCascades::step` against 6
    /// same-resolution 2D inverse FFTs and returns the ratio summary.
    fn measure_step_cost_ratio(cascades: &mut OceanCascades, rounds: usize) -> RatioMeasurement {
        let n = cascades.cascades()[0].params().resolution;
        let total = n * n;
        let plan = FftPlan::new(n).expect("valid cascade FFT resolution");
        let template: alloc::vec::Vec<Complex> = (0..total)
            .map(|i| {
                let x = (i as f64) * 1e-4;
                Complex::new(float::sin(x) * 1e-3, float::cos(x) * 1e-3)
            })
            .collect();
        let mut buf = alloc::vec![Complex::ZERO; total];
        let mut scratch = alloc::vec![Complex::ZERO; total];
        // Warm up the reference plan buffers once.
        reference_fft2d_batch(&plan, &template, &mut buf, &mut scratch, 1);

        let mut step_idx = 0u32;
        measure_interleaved_ratio(
            rounds,
            || {
                step_idx += 1;
                cascades.step(f64::from(step_idx) * 0.1);
            },
            || {
                reference_fft2d_batch(&plan, &template, &mut buf, &mut scratch, 6);
            },
        )
    }

    /// Validates measured ocean-vs-FFT ratios and enforces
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
            median_subject_ms: 24.0,
            median_reference_ms: 13.0,
        };
        assert!(check_step_cost_ratio(&mk(1.9), OCEAN_256_STEP_MAX_RATIO, true).is_ok());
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
        assert!(err.contains("4.500x"), "unexpected error: {err}");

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
        let m1 = measure_step_cost_ratio(&mut cascades, 1);
        assert_eq!(m1.ratios.len(), 1);
        assert!(m1.median_ratio.is_finite() && m1.median_ratio > 0.0);

        let m3 = measure_step_cost_ratio(&mut cascades, 3);
        assert_eq!(m3.ratios.len(), 3);
        assert!(m3.min_ratio <= m3.median_ratio);
        assert!(m3.median_ratio <= m3.max_ratio);
    }

    /// Stepping three `256 × 256` cascades natively stays within the same-run
    /// FFT ratio budget (`OCEAN_256_STEP_MAX_RATIO` × 6 same-resolution 2D
    /// inverse FFTs) whenever `simbiguity-waves` is compiled with optimisations
    /// enabled.
    #[test]
    fn ocean_256_step_cost() {
        let mut params = OceanParams::open_sea(10.0, 100.0, 250.0, 256, 7);
        params.spectrum = SpectrumKind::PiersonMoskowitz;
        let mut cascades =
            OceanCascades::new(params, DEFAULT_CASCADE_SIZES).expect("3x256 cascades");
        // Warm up buffers.
        cascades.step(0.0);
        let enforce_budget = should_enforce_step_cost_budget(cfg!(optimized_waves), cfg!(coverage));
        let rounds = if enforce_budget { 5usize } else { 1usize };
        let measurement = measure_step_cost_ratio(&mut cascades, rounds);
        if let Err(msg) =
            check_step_cost_ratio(&measurement, OCEAN_256_STEP_MAX_RATIO, enforce_budget)
        {
            panic!("{msg}");
        }
        assert!(cascades.significant_wave_height() > 1.5);
        std::eprintln!(
            "ocean_256_step_cost: median {:.3}x of 6x256^2 IFFT (range {:.3}x..{:.3}x; step {:.2} ms vs fft {:.2} ms)",
            measurement.median_ratio,
            measurement.min_ratio,
            measurement.max_ratio,
            measurement.median_subject_ms,
            measurement.median_reference_ms,
        );
    }
}
