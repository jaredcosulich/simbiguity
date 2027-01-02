//! Radial scoring bin accumulation, detector-ring sample-path recording, and
//! bin normalization for [`crate::monte_carlo`].

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_math::float;

use crate::monte_carlo::{MonteCarloConfig, MonteCarloResult, PhotonOutcome, PhotonPath};
use crate::tracer::PhotonTrace;

/// Per-bin normalized outputs produced from accumulated radial tallies.
struct NormalizedBins {
    reflectance_bins: Vec<f64>,
    mean_path_bins: Vec<f64>,
    layer_mean_path_bins: Vec<Vec<f64>>,
    layer_sensitivity_bins: Vec<Vec<f64>>,
}

/// Mutable accumulator for photon outcomes, radial reflectance rings,
/// per-layer pathlengths, and prioritised sample trajectories.
pub(crate) struct MonteCarloTally {
    photons: usize,
    radial_bins: usize,
    n_layers: usize,
    r_sp: f64,
    initial_weight: f64,
    dr: f64,
    detector_ring: Option<(f64, f64)>,
    record_paths: usize,
    bin_weight: Vec<f64>,
    bin_total_path: Vec<f64>,
    bin_layer_path: Vec<Vec<f64>>,
    total_rd: f64,
    total_t: f64,
    total_a: f64,
    total_exit_path: f64,
    truncated_photons: usize,
    sample_paths: Vec<PhotonPath>,
    general_budget: usize,
    general_saved: usize,
    detector_budget: usize,
    detector_saved: usize,
}

impl MonteCarloTally {
    /// Creates an empty tally for `config` over `n_layers` planar layers and
    /// top-surface specular reflectance `r_sp`.
    pub(crate) fn new(config: MonteCarloConfig, n_layers: usize, r_sp: f64) -> Self {
        let general_budget = if config.detector_ring.is_some() {
            config.record_paths / 2
        } else {
            config.record_paths
        };
        let detector_budget = config.record_paths.saturating_sub(general_budget);
        Self {
            photons: config.photons,
            radial_bins: config.radial_bins,
            n_layers,
            r_sp,
            initial_weight: 1.0 - r_sp,
            dr: config.max_radius_m / config.radial_bins as f64,
            detector_ring: config.detector_ring,
            record_paths: config.record_paths,
            bin_weight: vec![0.0; config.radial_bins],
            bin_total_path: vec![0.0; config.radial_bins],
            bin_layer_path: vec![vec![0.0; n_layers]; config.radial_bins],
            total_rd: 0.0,
            total_t: 0.0,
            total_a: 0.0,
            total_exit_path: 0.0,
            truncated_photons: 0,
            sample_paths: Vec::with_capacity(config.record_paths),
            general_budget,
            general_saved: 0,
            detector_budget,
            detector_saved: 0,
        }
    }

    /// Returns `true` if more general or detector-ring sample trajectories are
    /// still needed.
    #[inline]
    pub(crate) fn need_sample_path(&self) -> bool {
        self.general_saved < self.general_budget
            || (self.detector_ring.is_some() && self.detector_saved < self.detector_budget)
    }

    /// Accumulates one completed [`PhotonTrace`] along with its per-layer
    /// pathlengths and optional recorded trajectory points.
    pub(crate) fn record_trace(
        &mut self,
        trace: &PhotonTrace,
        layer_paths: &[f64],
        scratch_pts: Option<&[(f64, f64)]>,
    ) {
        self.total_a += trace.absorbed;
        if trace.truncated {
            self.truncated_photons += 1;
        }
        if trace.outcome != PhotonOutcome::Absorbed {
            let total_l: f64 = layer_paths.iter().sum();
            self.total_exit_path += trace.exit_weight * total_l;
            if trace.outcome == PhotonOutcome::Reflected {
                self.total_rd += trace.exit_weight;
                self.accumulate_radial_bin(trace.exit_rho, trace.exit_weight, total_l, layer_paths);
            } else {
                self.total_t += trace.exit_weight;
            }
        }

        if let Some(pts) = scratch_pts {
            self.maybe_record_sample_path(trace, pts);
        }
    }

    fn accumulate_radial_bin(&mut self, rho: f64, w_exit: f64, total_l: f64, layer_paths: &[f64]) {
        let idx = float::floor(rho / self.dr) as usize;
        if idx < self.radial_bins {
            self.bin_weight[idx] += w_exit;
            self.bin_total_path[idx] += w_exit * total_l;
            for (slot, &lp) in self.bin_layer_path[idx].iter_mut().zip(layer_paths.iter()) {
                *slot += w_exit * lp;
            }
        }
    }

    fn maybe_record_sample_path(&mut self, trace: &PhotonTrace, pts: &[(f64, f64)]) {
        let hit_detector = match (trace.outcome, self.detector_ring) {
            (PhotonOutcome::Reflected, Some((centre, half_w))) => {
                float::abs(trace.exit_rho - centre) <= half_w
            }
            _ => false,
        };
        let save = if hit_detector && self.detector_saved < self.detector_budget {
            self.detector_saved += 1;
            true
        } else if !hit_detector && self.general_saved < self.general_budget {
            self.general_saved += 1;
            true
        } else {
            false
        };
        if save {
            self.sample_paths.push(PhotonPath {
                points_xz: pts.to_vec(),
                outcome: trace.outcome,
                exit_radius_m: trace.exit_rho,
                exit_weight: trace.exit_weight,
                hit_detector,
            });
        }
        if self.detector_saved >= self.detector_budget {
            self.general_budget = self.record_paths.saturating_sub(self.detector_saved);
        }
    }

    /// Normalizes accumulated sums and produces the final [`MonteCarloResult`].
    pub(crate) fn into_result(self) -> MonteCarloResult {
        let inv_n = 1.0 / self.photons as f64;
        let norm_transmitted = if self.initial_weight > 0.0 {
            self.photons as f64 * self.initial_weight
        } else {
            self.photons as f64
        };

        let bins = normalize_radial_bins(
            self.radial_bins,
            self.n_layers,
            self.dr,
            norm_transmitted,
            &self.bin_weight,
            &self.bin_total_path,
            &self.bin_layer_path,
        );

        let total_exit_weight = self.total_rd + self.total_t;
        let mean_path_length_m = if total_exit_weight > 0.0 {
            self.total_exit_path / total_exit_weight
        } else {
            0.0
        };

        MonteCarloResult {
            photons_launched: self.photons,
            truncated_photons: self.truncated_photons,
            specular_reflectance: self.r_sp,
            total_diffuse_reflectance: self.total_rd * inv_n,
            total_transmittance: self.total_t * inv_n,
            total_absorption: self.total_a * inv_n,
            mean_path_length_m,
            bin_width_m: self.dr,
            reflectance_bins: bins.reflectance_bins,
            mean_path_bins: bins.mean_path_bins,
            layer_mean_path_bins: bins.layer_mean_path_bins,
            layer_sensitivity_bins: bins.layer_sensitivity_bins,
            sample_paths: self.sample_paths,
        }
    }
}

/// Normalizes per-ring accumulated weights and pathlengths into reflectance
/// density (`m⁻²`), mean pathlengths, and per-layer sensitivity fractions.
fn normalize_radial_bins(
    radial_bins: usize,
    n_layers: usize,
    dr: f64,
    norm_transmitted: f64,
    bin_weight: &[f64],
    bin_total_path: &[f64],
    bin_layer_path: &[Vec<f64>],
) -> NormalizedBins {
    let mut reflectance_bins = vec![0.0; radial_bins];
    let mut mean_path_bins = vec![0.0; radial_bins];
    let mut layer_mean_path_bins = vec![vec![0.0; n_layers]; radial_bins];
    let mut layer_sensitivity_bins = vec![vec![0.0; n_layers]; radial_bins];

    for i in 0..radial_bins {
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

    NormalizedBins {
        reflectance_bins,
        mean_path_bins,
        layer_mean_path_bins,
        layer_sensitivity_bins,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that `MonteCarloTally` sums reflected, transmitted, absorbed,
    /// and truncated photon totals and normalizes them by launched photon count.
    #[test]
    fn tally_tracks_outcomes_and_truncated_count() {
        let cfg = MonteCarloConfig::new(4, 1)
            .with_radial_grid(4, 0.04)
            .with_record_paths(0);
        let mut tally = MonteCarloTally::new(cfg, 1, 0.04);

        tally.record_trace(
            &PhotonTrace {
                outcome: PhotonOutcome::Reflected,
                exit_rho: 0.005,
                exit_weight: 0.70,
                absorbed: 0.26,
                truncated: false,
            },
            &[0.012],
            None,
        );
        tally.record_trace(
            &PhotonTrace {
                outcome: PhotonOutcome::Transmitted,
                exit_rho: 0.002,
                exit_weight: 0.50,
                absorbed: 0.46,
                truncated: false,
            },
            &[0.020],
            None,
        );
        tally.record_trace(
            &PhotonTrace {
                outcome: PhotonOutcome::Absorbed,
                exit_rho: 0.0,
                exit_weight: 0.0,
                absorbed: 0.96,
                truncated: false,
            },
            &[0.030],
            None,
        );
        tally.record_trace(
            &PhotonTrace {
                outcome: PhotonOutcome::Absorbed,
                exit_rho: 0.0,
                exit_weight: 0.0,
                absorbed: 0.96,
                truncated: true,
            },
            &[0.040],
            None,
        );

        let res = tally.into_result();
        assert_eq!(res.photons_launched, 4);
        assert_eq!(res.truncated_photons, 1);
        assert!((res.specular_reflectance - 0.04).abs() < 1e-15);
        assert!((res.total_diffuse_reflectance - 0.70 / 4.0).abs() < 1e-15);
        assert!((res.total_transmittance - 0.50 / 4.0).abs() < 1e-15);
        assert!((res.total_absorption - (0.26 + 0.46 + 0.96 + 0.96) / 4.0).abs() < 1e-15);
        let energy = res.specular_reflectance
            + res.total_diffuse_reflectance
            + res.total_transmittance
            + res.total_absorption;
        assert!((energy - 1.0).abs() < 1e-15);
    }

    /// Verifies that radial reflectance density, weighted mean pathlength, and
    /// per-layer sensitivity fractions are normalized per concentric ring area.
    #[test]
    fn tally_normalizes_radial_bins_and_layer_sensitivity() {
        let cfg = MonteCarloConfig::new(2, 1)
            .with_radial_grid(2, 0.02)
            .with_record_paths(0);
        let mut tally = MonteCarloTally::new(cfg, 2, 0.0);

        tally.record_trace(
            &PhotonTrace {
                outcome: PhotonOutcome::Reflected,
                exit_rho: 0.005,
                exit_weight: 0.8,
                absorbed: 0.2,
                truncated: false,
            },
            &[0.003, 0.007],
            None,
        );
        tally.record_trace(
            &PhotonTrace {
                outcome: PhotonOutcome::Reflected,
                exit_rho: 0.050, // outside max_radius_m: counted in total Rd, skipped by bins
                exit_weight: 0.5,
                absorbed: 0.5,
                truncated: false,
            },
            &[0.010, 0.010],
            None,
        );

        let res = tally.into_result();
        let expected_area = PI * 0.01_f64 * 0.01_f64;
        assert!((res.reflectance_bins[0] - 0.8 / (2.0 * expected_area)).abs() < 1e-12);
        assert_eq!(res.reflectance_bins[1], 0.0);
        assert!((res.mean_path_bins[0] - 0.010).abs() < 1e-15);
        assert!((res.layer_sensitivity_bins[0][0] - 0.3).abs() < 1e-15);
        assert!((res.layer_sensitivity_bins[0][1] - 0.7).abs() < 1e-15);
        assert!((res.total_diffuse_reflectance - 0.65).abs() < 1e-15);
    }

    /// Verifies that sample-path recording reserves half its budget for
    /// detector-ring hits and marks `hit_detector` accurately.
    #[test]
    fn tally_prioritizes_detector_ring_sample_paths() {
        let cfg = MonteCarloConfig::new(5, 1)
            .with_radial_grid(4, 0.04)
            .with_record_paths(4)
            .with_detector_ring(0.015, 0.002);
        let mut tally = MonteCarloTally::new(cfg, 1, 0.0);

        // First 3 photons miss the detector ring; only 2 general slots should fill.
        for _ in 0..3 {
            assert!(tally.need_sample_path());
            tally.record_trace(
                &PhotonTrace {
                    outcome: PhotonOutcome::Reflected,
                    exit_rho: 0.002,
                    exit_weight: 0.5,
                    absorbed: 0.5,
                    truncated: false,
                },
                &[0.005],
                Some(&[(0.0, 0.0), (0.002, 0.0)]),
            );
        }
        // Next 2 photons hit the detector ring and fill the detector slots.
        for _ in 0..2 {
            assert!(tally.need_sample_path());
            tally.record_trace(
                &PhotonTrace {
                    outcome: PhotonOutcome::Reflected,
                    exit_rho: 0.015,
                    exit_weight: 0.4,
                    absorbed: 0.6,
                    truncated: false,
                },
                &[0.020],
                Some(&[(0.0, 0.0), (0.015, 0.0)]),
            );
        }
        assert!(!tally.need_sample_path());

        let res = tally.into_result();
        assert_eq!(res.sample_paths.len(), 4);
        assert_eq!(
            res.sample_paths.iter().filter(|p| p.hit_detector).count(),
            2
        );
        assert_eq!(
            res.sample_paths.iter().filter(|p| !p.hit_detector).count(),
            2
        );
    }

    /// Verifies `MonteCarloResult::mean_path_length_m` averages total path length
    /// weighted by exit weight across all reflected (including exits beyond
    /// `max_radius_m`) and transmitted packets, excludes absorbed packets, and
    /// returns `0.0` when no weight escapes the slab.
    #[test]
    fn tally_computes_weighted_mean_path_length_across_exits() {
        let cfg = MonteCarloConfig::new(4, 1)
            .with_radial_grid(2, 0.02)
            .with_record_paths(0);
        let mut tally = MonteCarloTally::new(cfg, 2, 0.0);

        // Reflected inside radial grid: weight 0.6, total path 0.010 m.
        tally.record_trace(
            &PhotonTrace {
                outcome: PhotonOutcome::Reflected,
                exit_rho: 0.005,
                exit_weight: 0.6,
                absorbed: 0.4,
                truncated: false,
            },
            &[0.004, 0.006],
            None,
        );
        // Reflected outside max_radius_m: weight 0.4, total path 0.030 m (still counted).
        tally.record_trace(
            &PhotonTrace {
                outcome: PhotonOutcome::Reflected,
                exit_rho: 0.080,
                exit_weight: 0.4,
                absorbed: 0.6,
                truncated: false,
            },
            &[0.010, 0.020],
            None,
        );
        // Transmitted: weight 1.0, total path 0.020 m.
        tally.record_trace(
            &PhotonTrace {
                outcome: PhotonOutcome::Transmitted,
                exit_rho: 0.012,
                exit_weight: 1.0,
                absorbed: 0.0,
                truncated: false,
            },
            &[0.005, 0.015],
            None,
        );
        // Absorbed: must be excluded from exit mean path length.
        tally.record_trace(
            &PhotonTrace {
                outcome: PhotonOutcome::Absorbed,
                exit_rho: 0.0,
                exit_weight: 0.0,
                absorbed: 1.0,
                truncated: false,
            },
            &[0.500, 0.500],
            None,
        );

        let res = tally.into_result();
        let expected_mean = (0.6 * 0.010 + 0.4 * 0.030 + 1.0 * 0.020) / (0.6 + 0.4 + 1.0);
        assert!(
            (res.mean_path_length_m - expected_mean).abs() < 1e-15,
            "got {}, expected {}",
            res.mean_path_length_m,
            expected_mean
        );

        // Zero escaping weight yields 0.0 rather than NaN.
        let mut all_abs =
            MonteCarloTally::new(MonteCarloConfig::new(1, 1).with_record_paths(0), 1, 0.0);
        all_abs.record_trace(
            &PhotonTrace {
                outcome: PhotonOutcome::Absorbed,
                exit_rho: 0.0,
                exit_weight: 0.0,
                absorbed: 1.0,
                truncated: false,
            },
            &[0.050],
            None,
        );
        assert_eq!(all_abs.into_result().mean_path_length_m, 0.0);
    }
}
