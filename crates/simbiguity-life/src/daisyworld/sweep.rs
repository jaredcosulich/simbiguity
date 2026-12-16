//! Luminosity-sweep helpers for [`super::Daisyworld`].

use alloc::vec::Vec;
use core::ops::RangeInclusive;

use super::params::DaisyworldSweepPoint;
use super::Daisyworld;

/// Dormant-seed coverage used when checking whether a species can germinate at
/// a new luminosity during [`Daisyworld::sweep_luminosity`].
const SWEEP_SEED_COVERAGE: f64 = 0.01;

/// Relaxation duration used at each luminosity sample during
/// [`Daisyworld::sweep_luminosity`]. At `γ = 0.3`, `exp(-0.3 × 100) ≈ 9.3e-14`,
/// so non-viable seeds decay well below `1e-9`.
const SWEEP_RELAX_TIME: f64 = 100.0;

impl Daisyworld {
    /// Sweeps relative solar luminosity across `range` in `samples` evenly
    /// spaced points, relaxing the planet to steady state at each luminosity,
    /// and returns `(luminosity, planet_temperature_c)` pairs.
    ///
    /// Does not mutate `self` — the sweep runs on a cloned planet starting from
    /// the low end of `range`.
    pub fn sweep_luminosity(&self, range: RangeInclusive<f64>, samples: usize) -> Vec<(f64, f64)> {
        self.sweep_luminosity_detailed(range, samples)
            .into_iter()
            .map(|pt| (pt.luminosity, pt.planet_temp_c))
            .collect()
    }

    /// Detailed luminosity sweep returning planetary temperature, bare-planet
    /// temperature, daisy coverages, and planetary albedo at each sample across
    /// `range`.
    pub fn sweep_luminosity_detailed(
        &self,
        range: RangeInclusive<f64>,
        samples: usize,
    ) -> Vec<DaisyworldSweepPoint> {
        let start = *range.start();
        let end = *range.end();
        if samples == 0 || !start.is_finite() || !end.is_finite() || start < 0.0 || end < 0.0 {
            return Vec::new();
        }
        let mut world = self.clone();
        for s in &mut world.state.species {
            s.coverage = 0.0;
        }
        let mut out = Vec::with_capacity(samples);
        let denom = if samples > 1 {
            (samples - 1) as f64
        } else {
            1.0
        };
        for i in 0..samples {
            let frac = (i as f64) / denom;
            let lum = start + (end - start) * frac;
            if world.set_luminosity(lum).is_err() {
                continue;
            }
            let _ = world.relax_to_equilibrium(SWEEP_SEED_COVERAGE, SWEEP_RELAX_TIME);
            let (black, white) = world.coverage();
            out.push(DaisyworldSweepPoint {
                luminosity: lum,
                planet_temp_c: world.planet_temperature_c(),
                bare_temp_c: world.bare_temperature_c(),
                black_coverage: black,
                white_coverage: white,
                total_coverage: world.total_coverage(),
                planetary_albedo: world.planetary_albedo(),
            });
        }
        out
    }
}
