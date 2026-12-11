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
use core::f64::consts::PI;

use simbiguity_core::Rng;
use simbiguity_math::float;

use crate::diffusion::specular_reflectance;
use crate::error::TurbidError;
use crate::medium::LayeredSlab;
pub use crate::tracer::sample_henyey_greenstein_cos;
use crate::tracer::trace_single_photon;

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
    /// Specular reflectance `R_sp` at normal incidence on the top boundary.
    pub specular_reflectance: f64,
    /// Total diffuse reflectance fraction (sum of escaped top weights / N).
    pub total_diffuse_reflectance: f64,
    /// Total transmittance fraction (sum of escaped bottom weights / N).
    pub total_transmittance: f64,
    /// Total absorbed weight fraction inside the slab.
    pub total_absorption: f64,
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

    let bounds = slab.layer_bounds();
    let n_layers = slab.layers.len();
    let r_sp = specular_reflectance(slab.layers[0].medium.n, slab.ambient_n_top);
    let initial_weight = 1.0 - r_sp;
    let dr = config.max_radius_m / config.radial_bins as f64;

    let mut bin_weight = vec![0.0; config.radial_bins];
    let mut bin_total_path = vec![0.0; config.radial_bins];
    let mut bin_layer_path = vec![vec![0.0; n_layers]; config.radial_bins];

    let mut total_rd = 0.0;
    let mut total_t = 0.0;
    let mut total_a = 0.0;

    let mut sample_paths: Vec<PhotonPath> = Vec::with_capacity(config.record_paths);
    let mut general_budget = if config.detector_ring.is_some() {
        config.record_paths / 2
    } else {
        config.record_paths
    };
    let mut general_saved = 0usize;
    let mut detector_saved = 0usize;
    let detector_budget = config.record_paths.saturating_sub(general_budget);

    let mut rng = Rng::new(config.seed);
    let mut layer_paths = vec![0.0; n_layers];
    let mut scratch_pts: Vec<(f64, f64)> = Vec::with_capacity(128);

    for _ in 0..config.photons {
        let need_path = general_saved < general_budget
            || (config.detector_ring.is_some() && detector_saved < detector_budget);

        let (outcome, rho, w_exit, abs_w) = trace_single_photon(
            slab,
            &bounds,
            &mut rng,
            initial_weight,
            config.max_steps,
            &mut layer_paths,
            if need_path {
                Some(&mut scratch_pts)
            } else {
                None
            },
        );

        total_a += abs_w;
        match outcome {
            PhotonOutcome::Reflected => {
                total_rd += w_exit;
                let idx = float::floor(rho / dr) as usize;
                if idx < config.radial_bins {
                    bin_weight[idx] += w_exit;
                    let total_l: f64 = layer_paths.iter().sum();
                    bin_total_path[idx] += w_exit * total_l;
                    for (slot, &lp) in bin_layer_path[idx].iter_mut().zip(layer_paths.iter()) {
                        *slot += w_exit * lp;
                    }
                }
            }
            PhotonOutcome::Transmitted => {
                total_t += w_exit;
            }
            PhotonOutcome::Absorbed => {}
        }

        if need_path {
            let hit_detector = match (outcome, config.detector_ring) {
                (PhotonOutcome::Reflected, Some((centre, half_w))) => {
                    float::abs(rho - centre) <= half_w
                }
                _ => false,
            };
            if hit_detector && detector_saved < detector_budget {
                detector_saved += 1;
                sample_paths.push(PhotonPath {
                    points_xz: scratch_pts.clone(),
                    outcome,
                    exit_radius_m: rho,
                    exit_weight: w_exit,
                    hit_detector: true,
                });
            } else if !hit_detector && general_saved < general_budget {
                general_saved += 1;
                sample_paths.push(PhotonPath {
                    points_xz: scratch_pts.clone(),
                    outcome,
                    exit_radius_m: rho,
                    exit_weight: w_exit,
                    hit_detector: false,
                });
            }
            if detector_saved >= detector_budget {
                general_budget = config.record_paths.saturating_sub(detector_saved);
            }
        }
    }

    let inv_n = 1.0 / config.photons as f64;
    let norm_transmitted = if initial_weight > 0.0 {
        config.photons as f64 * initial_weight
    } else {
        config.photons as f64
    };

    let mut reflectance_bins = vec![0.0; config.radial_bins];
    let mut mean_path_bins = vec![0.0; config.radial_bins];
    let mut layer_mean_path_bins = vec![vec![0.0; n_layers]; config.radial_bins];
    let mut layer_sensitivity_bins = vec![vec![0.0; n_layers]; config.radial_bins];

    for i in 0..config.radial_bins {
        let r_inner = i as f64 * dr;
        let r_outer = (i + 1) as f64 * dr;
        let area = PI * (r_outer * r_outer - r_inner * r_inner);
        reflectance_bins[i] = bin_weight[i] / (norm_transmitted * area);
        if bin_weight[i] > 0.0 {
            mean_path_bins[i] = bin_total_path[i] / bin_weight[i];
            for l in 0..n_layers {
                layer_mean_path_bins[i][l] = bin_layer_path[i][l] / bin_weight[i];
            }
        }
        if bin_total_path[i] > 0.0 {
            for l in 0..n_layers {
                layer_sensitivity_bins[i][l] = bin_layer_path[i][l] / bin_total_path[i];
            }
        }
    }

    Ok(MonteCarloResult {
        photons_launched: config.photons,
        specular_reflectance: r_sp,
        total_diffuse_reflectance: total_rd * inv_n,
        total_transmittance: total_t * inv_n,
        total_absorption: total_a * inv_n,
        bin_width_m: dr,
        reflectance_bins,
        mean_path_bins,
        layer_mean_path_bins,
        layer_sensitivity_bins,
        sample_paths,
    })
}

#[cfg(test)]
#[path = "monte_carlo_tests.rs"]
mod tests;
