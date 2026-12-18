//! Four-cascade display-precision (`f32`) spectral ocean spanning long 500 m
//! ocean swell down to ~50 cm capillary-gravity ripples.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::{float, FftPlanF32, Vec3};

use crate::cascades::step_f32_cascades;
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
#[derive(Debug, Clone)]
pub struct OceanCascades4F32 {
    cascades: [OceanF32; 4],
    plan: FftPlanF32,
    scratch: Vec<f32>,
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
        };
        ocean.step(0.0);
        Ok(ocean)
    }

    /// Evaluates all four `f32` cascades at absolute time `t` (seconds).
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn step(&mut self, t: f64) {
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
}
