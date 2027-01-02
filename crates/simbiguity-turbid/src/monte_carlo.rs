//! Seeded Monte Carlo photon transport in multi-layer turbid slabs (MCML).
//!
//! Implements the classic variance-reduced photon-packet algorithm of
//! **Wang, Jacques & Zheng (1995)** (*Comput. Methods Programs Biomed.*
//! 47:131–146) using [`simbiguity_core::Rng`] (PCG32) and the deterministic
//! math kernel in [`simbiguity_math::float`]. Same seed, bit-identical photon
//! paths and statistics on x86, ARM and WebAssembly.
//!
//! ## Coordinate System
//!
//! Photons are launched at the origin `(0, 0, 0)` along `+z` (downward into
//! the slab). `z = 0` is the illuminated top surface; radial distance from the
//! pencil beam is `ρ = √(x² + y²)`.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float;

use crate::diffusion::specular_reflectance;
use crate::error::TurbidError;
use crate::medium::LayeredSlab;
use crate::tally::MonteCarloTally;
pub use crate::tracer::sample_henyey_greenstein_cos;
use crate::tracer::trace_single_photon;

/// Illumination geometry for launching photon packets at `z = 0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SourceMode {
    /// Collimated pencil beam at normal incidence (`dir = (0, 0, +1)`),
    /// with normal-incidence specular reflection `R_sp` at the top surface.
    #[default]
    PencilBeam,
    /// Uniform, isotropic (Lambertian) diffuse illumination over the downward
    /// hemisphere (`cos θ = √u`, uniform azimuth `φ ∈ [0, 2π)`), with no
    /// specular reflection term. Requires an index-matched top boundary
    /// (`slab.ambient_n_top == slab.layers[0].medium.n`).
    Lambertian,
}

/// Configuration for a seeded Monte Carlo photon transport run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonteCarloConfig {
    /// Number of photon packets to launch.
    pub photons: usize,
    /// Explicit seed for the PCG32 generator (same seed → bit-identical output).
    pub seed: u64,
    /// Number of equal-width radial rings on `[0, max_radius_m]` for scoring
    /// spatially resolved reflectance `R(ρ)` and per-layer sensitivity.
    pub radial_bins: usize,
    /// Outer radius (metres) covered by the radial scoring grid.
    pub max_radius_m: f64,
    /// Hard upper bound on scattering/boundary steps per photon so even a
    /// non-absorbing medium always terminates deterministically.
    pub max_steps: usize,
    /// Maximum number of full photon trajectories to record for visualisation.
    pub record_paths: usize,
    /// Optional detector ring `(centre_m, half_width_m)`: when set, recorded
    /// paths prioritise photons exiting inside `|ρ − centre| ≤ half_width`
    /// (so demos can always draw photons forming the source–detector banana).
    pub detector_ring: Option<(f64, f64)>,
    /// Launch illumination geometry (defaults to [`SourceMode::PencilBeam`]).
    pub source_mode: SourceMode,
}

impl MonteCarloConfig {
    /// Sensible default configuration: 10,000 photons, 40 radial bins up to
    /// 40 mm, 2,000 max steps per photon, and 80 recorded sample paths.
    pub fn new(photons: usize, seed: u64) -> Self {
        Self {
            photons,
            seed,
            radial_bins: 40,
            max_radius_m: 0.040,
            max_steps: 2_000,
            record_paths: 80,
            detector_ring: None,
            source_mode: SourceMode::PencilBeam,
        }
    }

    /// Sets the radial scoring grid (`radial_bins` rings covering `[0, max_radius_m]`).
    pub fn with_radial_grid(mut self, radial_bins: usize, max_radius_m: f64) -> Self {
        self.radial_bins = radial_bins;
        self.max_radius_m = max_radius_m;
        self
    }

    /// Sets how many sample photon paths are stored in the output.
    pub fn with_record_paths(mut self, count: usize) -> Self {
        self.record_paths = count;
        self
    }

    /// Sets the step limit per photon packet.
    pub fn with_max_steps(mut self, max_steps: usize) -> Self {
        self.max_steps = max_steps;
        self
    }

    /// Prioritises recording photon paths that exit within `±half_width_m` of
    /// `centre_m` so visualisations highlight the source–detector banana.
    pub fn with_detector_ring(mut self, centre_m: f64, half_width_m: f64) -> Self {
        self.detector_ring = Some((centre_m, half_width_m));
        self
    }

    /// Configures uniform, isotropic (Lambertian) diffuse illumination over the
    /// downward hemisphere (`cos θ = √u`, uniform azimuth) with no top-surface
    /// specular reflection term. Requires an index-matched top boundary.
    pub fn with_lambertian_source(mut self) -> Self {
        self.source_mode = SourceMode::Lambertian;
        self
    }

    fn validate(&self) -> Result<(), TurbidError> {
        if self.photons == 0 {
            return Err(TurbidError::InvalidSimulationConfig {
                reason: "photons must be > 0",
            });
        }
        if self.radial_bins == 0 {
            return Err(TurbidError::InvalidSimulationConfig {
                reason: "radial_bins must be > 0",
            });
        }
        if !self.max_radius_m.is_finite() || self.max_radius_m <= 0.0 {
            return Err(TurbidError::InvalidDistance {
                name: "max_radius_m",
                value: self.max_radius_m,
            });
        }
        if self.max_steps == 0 {
            return Err(TurbidError::InvalidSimulationConfig {
                reason: "max_steps must be > 0",
            });
        }
        Ok(())
    }
}

/// How a photon packet terminated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhotonOutcome {
    /// Escaped out the top surface (`z = 0`) as diffuse reflectance.
    Reflected,
    /// Escaped out the bottom surface as diffuse transmittance.
    Transmitted,
    /// Absorbed (or terminated by Russian roulette / step cap) inside the slab.
    Absorbed,
}

/// One recorded photon trajectory for side-view or banana visualisation.
#[derive(Debug, Clone, PartialEq)]
pub struct PhotonPath {
    /// Sequence of `(x_m, z_m)` positions along the photon's random walk.
    pub points_xz: Vec<(f64, f64)>,
    /// Final fate of this photon packet.
    pub outcome: PhotonOutcome,
    /// Radial exit distance `ρ` (metres) when reflected or transmitted.
    pub exit_radius_m: f64,
    /// Remaining packet weight at exit (or termination).
    pub exit_weight: f64,
    /// True if this photon exited within the configured detector ring.
    pub hit_detector: bool,
}

/// Aggregated statistics and sample trajectories from a Monte Carlo run.
#[derive(Debug, Clone, PartialEq)]
pub struct MonteCarloResult {
    /// Number of photon packets launched.
    pub photons_launched: usize,
    /// Number of photon packets terminated early by reaching
    /// [`MonteCarloConfig::max_steps`]. Their remaining weight is counted in
    /// [`Self::total_absorption`] so photon weight is never silently dropped.
    pub truncated_photons: usize,
    /// Specular reflectance `R_sp` at normal incidence on the top boundary.
    pub specular_reflectance: f64,
    /// Total diffuse reflectance fraction (sum of escaped top weights / N).
    pub total_diffuse_reflectance: f64,
    /// Total transmittance fraction (sum of escaped bottom weights / N).
    pub total_transmittance: f64,
    /// Total absorbed weight fraction inside the slab.
    pub total_absorption: f64,
    /// Weight-averaged total path length (metres) of every photon that exited
    /// the slab (reflected or transmitted), or `0.0` if no weight escaped.
    pub mean_path_length_m: f64,
    /// Radial width `Δρ` (metres) of each concentric scoring bin.
    pub bin_width_m: f64,
    /// Spatially resolved diffuse reflectance `R(ρ_i)` (`m⁻²`) at the centre
    /// of each radial ring, normalised per transmitted photon (`1 − R_sp`) so
    /// it compares directly with [`crate::diffusion::diffuse_reflectance`].
    pub reflectance_bins: Vec<f64>,
    /// Weighted mean total pathlength (metres) of reflected photons in each bin.
    pub mean_path_bins: Vec<f64>,
    /// Weighted mean partial pathlength (metres) spent in each layer for
    /// reflected photons exiting in each radial bin (`layer_mean_path_bins[bin][layer]`).
    pub layer_mean_path_bins: Vec<Vec<f64>>,
    /// For each radial bin, fraction of detected photon pathlength spent in
    /// each layer (`layer_sensitivity_bins[bin][layer]`, summing to `1.0` when
    /// the bin received photons).
    pub layer_sensitivity_bins: Vec<Vec<f64>>,
    /// Recorded sample photon trajectories (including detector hits).
    pub sample_paths: Vec<PhotonPath>,
}

impl MonteCarloResult {
    /// Radial centre (metres) of scoring bin `idx`.
    #[inline]
    pub fn bin_centre_m(&self, idx: usize) -> f64 {
        (idx as f64 + 0.5) * self.bin_width_m
    }

    /// Spatially resolved diffuse reflectance `R(ρ)` (`m⁻²`) from the radial
    /// bin containing `rho_m`, or `0.0` if out of range.
    pub fn reflectance_at(&self, rho_m: f64) -> f64 {
        let Some(idx) = self.bin_index(rho_m) else {
            return 0.0;
        };
        self.reflectance_bins[idx]
    }

    /// Per-layer pathlength sensitivity fraction at radial distance `rho_m`
    /// averaged across bins inside `[rho_m − half_width_m, rho_m + half_width_m]`.
    pub fn layer_sensitivity_near(&self, rho_m: f64, half_width_m: f64) -> Vec<f64> {
        let n_layers = self.layer_sensitivity_bins.first().map_or(0, |v| v.len());
        let mut accum = vec![0.0; n_layers];
        let mut count = 0usize;
        for (i, sens) in self.layer_sensitivity_bins.iter().enumerate() {
            let r = self.bin_centre_m(i);
            if float::abs(r - rho_m) <= half_width_m && sens.iter().sum::<f64>() > 0.0 {
                for (a, s) in accum.iter_mut().zip(sens.iter()) {
                    *a += *s;
                }
                count += 1;
            }
        }
        if count > 0 {
            let inv = 1.0 / count as f64;
            for a in &mut accum {
                *a *= inv;
            }
        }
        accum
    }

    fn bin_index(&self, rho_m: f64) -> Option<usize> {
        if rho_m < 0.0 || !rho_m.is_finite() {
            return None;
        }
        let idx = float::floor(rho_m / self.bin_width_m) as usize;
        (idx < self.reflectance_bins.len()).then_some(idx)
    }
}

/// Validates top-boundary compatibility with `source_mode` and returns the
/// top-surface specular reflectance `R_sp`.
fn resolve_launch_specular(
    slab: &LayeredSlab,
    source_mode: SourceMode,
) -> Result<f64, TurbidError> {
    match source_mode {
        SourceMode::PencilBeam => Ok(specular_reflectance(
            slab.layers[0].medium.n,
            slab.ambient_n_top,
        )),
        SourceMode::Lambertian => {
            if float::abs(slab.ambient_n_top - slab.layers[0].medium.n) > 1.0e-12 {
                return Err(TurbidError::InvalidSimulationConfig {
                    reason: "lambertian requires matched top n",
                });
            }
            Ok(0.0)
        }
    }
}

/// Runs a deterministic, seeded Monte Carlo photon transport simulation
/// through `slab`.
pub fn run_monte_carlo(
    slab: &LayeredSlab,
    config: MonteCarloConfig,
) -> Result<MonteCarloResult, TurbidError> {
    config.validate()?;
    if slab.layers.is_empty() {
        return Err(TurbidError::EmptyLayers);
    }

    let r_sp = resolve_launch_specular(slab, config.source_mode)?;
    let bounds = slab.layer_bounds();
    let n_layers = slab.layers.len();
    let initial_weight = 1.0 - r_sp;

    let mut tally = MonteCarloTally::new(config, n_layers, r_sp);
    let mut rng = Rng::new(config.seed);
    let mut layer_paths = vec![0.0; n_layers];
    let mut scratch_pts: Vec<(f64, f64)> = Vec::with_capacity(128);

    for _ in 0..config.photons {
        let need_path = tally.need_sample_path();
        let trace = trace_single_photon(
            slab,
            &bounds,
            &mut rng,
            config.source_mode,
            initial_weight,
            config.max_steps,
            &mut layer_paths,
            if need_path {
                Some(&mut scratch_pts)
            } else {
                None
            },
        );
        tally.record_trace(
            &trace,
            &layer_paths,
            if need_path { Some(&scratch_pts) } else { None },
        );
    }

    Ok(tally.into_result())
}

#[cfg(test)]
#[path = "monte_carlo_tests.rs"]
mod tests;
