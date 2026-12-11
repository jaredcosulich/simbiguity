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

    /// Maximum allowed per-step wall time (ms) for three optimised `256 × 256` cascades
    /// (`spec ~1.2 ms + 6×2D FFT ~12.9 ms + unpack ~1.5 ms + normals/foam ~8.9 ms ≈ 24.5 ms`
    /// measured at `opt-level = 3` on a single 2.25 GHz x86_64 core; calibrated from the
    /// previously unexecuted 2.0 ms advisory figure with ~2.5× headroom for busy CI hosts).
    const OCEAN_256_STEP_BUDGET_MS: f64 = 60.0;

    /// Returns whether the step-cost budget should be enforced for the active build:
    /// required whenever `simbiguity-waves` is compiled with optimisations enabled
    /// (including default `cargo test` via `[profile.dev.package.simbiguity-waves]`),
    /// and skipped only under unoptimised builds or `cargo llvm-cov` (`cfg(coverage)`).
    fn should_enforce_step_cost_budget(optimized: bool, coverage: bool) -> bool {
        optimized && !coverage
    }

    /// Times `iters` consecutive cascade steps and returns `(best_ms, avg_ms)`.
    fn measure_step_cost_ms(cascades: &mut OceanCascades, iters: u32) -> (f64, f64) {
        let mut best_ms = f64::INFINITY;
        let mut total_ms = 0.0;
        for i in 1..=iters {
            let start = std::time::Instant::now();
            cascades.step(f64::from(i) * 0.1);
            let step_ms = start.elapsed().as_secs_f64() * 1000.0;
            best_ms = best_ms.min(step_ms);
            total_ms += step_ms;
        }
        (best_ms, total_ms / f64::from(iters))
    }

    /// Validates measured step timings and enforces `best_ms <= budget_ms` when
    /// `enforce` is `true`.
    fn check_step_cost_budget(
        best_ms: f64,
        avg_ms: f64,
        budget_ms: f64,
        enforce: bool,
    ) -> Result<(), std::string::String> {
        if !(best_ms.is_finite() && best_ms > 0.0) {
            return Err(std::format!(
                "expected finite positive best_ms, got {best_ms}"
            ));
        }
        if !(avg_ms.is_finite() && avg_ms > 0.0) {
            return Err(std::format!(
                "expected finite positive avg_ms, got {avg_ms}"
            ));
        }
        if enforce && best_ms > budget_ms {
            return Err(std::format!(
                "expected 3x256^2 optimised step cost <= {budget_ms:.1} ms, got best {best_ms:.2} ms (avg {avg_ms:.2} ms)"
            ));
        }
        Ok(())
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

    /// Budget check rejects timings over budget only when enforcement is active,
    /// and always rejects non-finite or non-positive timings.
    #[test]
    fn step_cost_budget_check_enforces_limit_when_enabled() {
        assert!(check_step_cost_budget(24.0, 26.0, OCEAN_256_STEP_BUDGET_MS, true).is_ok());
        assert!(check_step_cost_budget(
            OCEAN_256_STEP_BUDGET_MS,
            65.0,
            OCEAN_256_STEP_BUDGET_MS,
            true
        )
        .is_ok());

        let over = OCEAN_256_STEP_BUDGET_MS + 5.5;
        let err = check_step_cost_budget(over, over + 1.0, OCEAN_256_STEP_BUDGET_MS, true)
            .expect_err("over-budget step should fail when enforced");
        assert!(err.contains("60.0 ms"), "unexpected error: {err}");
        assert!(err.contains("65.50 ms"), "unexpected error: {err}");

        assert!(check_step_cost_budget(120.0, 150.0, OCEAN_256_STEP_BUDGET_MS, false).is_ok());
        assert!(check_step_cost_budget(0.0, 1.0, OCEAN_256_STEP_BUDGET_MS, false).is_err());
        assert!(check_step_cost_budget(-0.1, 1.0, OCEAN_256_STEP_BUDGET_MS, false).is_err());
        assert!(check_step_cost_budget(f64::NAN, 1.0, OCEAN_256_STEP_BUDGET_MS, false).is_err());
        assert!(
            check_step_cost_budget(1.0, f64::INFINITY, OCEAN_256_STEP_BUDGET_MS, false).is_err()
        );
    }

    /// Default workspace test runs compile `simbiguity-waves` with optimisations
    /// enabled (`cfg(optimized_waves)`), so the 256×256 step budget is enforced
    /// rather than silently skipped by `debug_assertions`.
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

    /// Timing helper records positive finite step durations with `best_ms <= avg_ms`.
    #[test]
    fn measure_step_cost_records_best_no_greater_than_average() {
        let mut cascades = OceanCascades::new(
            OceanParams::open_sea(10.0, 100.0, 250.0, 64, 7),
            DEFAULT_CASCADE_SIZES,
        )
        .expect("3x64 cascades");
        let (best_1, avg_1) = measure_step_cost_ms(&mut cascades, 1);
        assert!(best_1.is_finite() && best_1 > 0.0);
        assert!((best_1 - avg_1).abs() <= 1e-12);

        let (best_3, avg_3) = measure_step_cost_ms(&mut cascades, 3);
        assert!(best_3.is_finite() && best_3 > 0.0);
        assert!(avg_3.is_finite() && avg_3 >= best_3);
    }

    /// Stepping three `256 × 256` cascades natively stays within the step-cost
    /// regression budget (`OCEAN_256_STEP_BUDGET_MS`) whenever `simbiguity-waves`
    /// is compiled with optimisations enabled (including default `cargo test` runs).
    #[test]
    fn ocean_256_step_cost() {
        let mut params = OceanParams::open_sea(10.0, 100.0, 250.0, 256, 7);
        params.spectrum = SpectrumKind::PiersonMoskowitz;
        let mut cascades =
            OceanCascades::new(params, DEFAULT_CASCADE_SIZES).expect("3x256 cascades");
        // Warm up buffers.
        cascades.step(0.0);
        let enforce_budget = should_enforce_step_cost_budget(cfg!(optimized_waves), cfg!(coverage));
        let iters = if enforce_budget { 5u32 } else { 1u32 };
        let (best_ms, avg_ms) = measure_step_cost_ms(&mut cascades, iters);
        if let Err(msg) =
            check_step_cost_budget(best_ms, avg_ms, OCEAN_256_STEP_BUDGET_MS, enforce_budget)
        {
            panic!("{msg}");
        }
        assert!(cascades.significant_wave_height() > 1.5);
        std::eprintln!(
            "ocean_256_step_cost: best {best_ms:.2} ms/step, avg {avg_ms:.2} ms/step (3 x 256^2 cascades)"
        );
    }
}
