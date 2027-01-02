//! Single-photon stepping, Henyey–Greenstein scattering, and Fresnel boundary
//! crossing kernel for [`crate::monte_carlo`].

use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_core::Rng;
use simbiguity_math::{float, Vec3};

use crate::diffusion::fresnel_reflectance;
use crate::medium::LayeredSlab;
use crate::monte_carlo::{PhotonOutcome, SourceMode};

/// Weight below which Russian roulette is played to terminate low-weight
/// photons without bias (Wang, Jacques & Zheng 1995, §2.7). Kept tight
/// (`1e-10`) so per-run stochastic energy closure `R_sp + Rd + Tt + A = 1`
/// holds well inside `1e-9` without biasing reflectance or transmittance.
const ROULETTE_THRESHOLD: f64 = 1.0e-10;

/// Russian roulette survival probability `1 / m` with `m = 10`.
const ROULETTE_CHANCE: f64 = 0.1;

/// Accounting returned from tracing a single photon packet.
pub(crate) struct PhotonTrace {
    pub(crate) outcome: PhotonOutcome,
    pub(crate) exit_rho: f64,
    pub(crate) exit_weight: f64,
    pub(crate) absorbed: f64,
    pub(crate) truncated: bool,
}

impl PhotonTrace {
    #[inline]
    fn absorbed(absorbed: f64, truncated: bool) -> Self {
        Self {
            outcome: PhotonOutcome::Absorbed,
            exit_rho: 0.0,
            exit_weight: 0.0,
            absorbed,
            truncated,
        }
    }
}

/// Ray distance from `pos_z` along `dir_z` to the nearest layer interface,
/// or `f64::INFINITY` if moving parallel to interfaces or downward into a
/// semi-infinite bottom layer.
fn distance_to_boundary(pos_z: f64, dir_z: f64, z_top: f64, z_bot: f64) -> f64 {
    if dir_z < -1.0e-15 {
        (z_top - pos_z) / dir_z
    } else if dir_z > 1.0e-15 && z_bot.is_finite() {
        (z_bot - pos_z) / dir_z
    } else {
        f64::INFINITY
    }
}

/// Deposits implicit absorption weight (`dw = weight * mu_a / mu_t`) and
/// applies unbiased MCML §2.7 Russian roulette when remaining weight drops
/// below `ROULETTE_THRESHOLD`. Returns `true` if the photon packet survives.
fn apply_absorption_and_roulette(
    weight: &mut f64,
    absorbed: &mut f64,
    mu_a: f64,
    mu_t: f64,
    rng: &mut Rng,
) -> bool {
    let dw = *weight * (mu_a / mu_t);
    *weight -= dw;
    *absorbed += dw;

    if *weight <= 0.0 {
        return false;
    }

    if *weight < ROULETTE_THRESHOLD {
        if rng.next_f64() <= ROULETTE_CHANCE {
            *weight /= ROULETTE_CHANCE;
        } else {
            // Per MCML §2.7, do not add killed roulette weight to `absorbed`:
            // the surviving `ROULETTE_CHANCE` fraction already carries
            // `1 / ROULETTE_CHANCE` times the weight.
            return false;
        }
    }
    true
}

/// Samples a Henyey–Greenstein scattering cosine `cos θ ∈ [-1, 1]` from uniform
/// draw `u ∈ [0, 1)`.
pub fn sample_henyey_greenstein_cos(g: f64, u: f64) -> f64 {
    if float::abs(g) < 1.0e-12 {
        return 2.0 * u - 1.0;
    }
    let sq = (1.0 - g * g) / (1.0 - g + 2.0 * g * u);
    ((1.0 + g * g - sq * sq) / (2.0 * g)).clamp(-1.0, 1.0)
}

/// Rotates unit direction `dir` by deflection cosine `cos_theta` and azimuth
/// `phi` (Wang, Jacques & Zheng 1995, Eqs. 3.16–3.17).
fn scatter_direction(dir: Vec3, cos_theta: f64, phi: f64) -> Vec3 {
    let sin_theta = float::sqrt((1.0 - cos_theta * cos_theta).max(0.0));
    let (sin_phi, cos_phi) = float::sin_cos(phi);

    let next = if float::abs(dir.z) > 0.999_99 {
        let sign = if dir.z >= 0.0 { 1.0 } else { -1.0 };
        Vec3::new(sin_theta * cos_phi, sin_theta * sin_phi, sign * cos_theta)
    } else {
        let denom = float::sqrt((1.0 - dir.z * dir.z).max(1.0e-15));
        let ux =
            sin_theta * (dir.x * dir.z * cos_phi - dir.y * sin_phi) / denom + dir.x * cos_theta;
        let uy =
            sin_theta * (dir.y * dir.z * cos_phi + dir.x * sin_phi) / denom + dir.y * cos_theta;
        let uz = -sin_theta * cos_phi * denom + dir.z * cos_theta;
        Vec3::new(ux, uy, uz)
    };
    next.normalize().unwrap_or(dir)
}

/// Resolves reflection, refraction, or escape when a photon hits a layer
/// interface. Returns `Some((outcome, exit_rho))` if the photon exited the slab.
fn cross_boundary(
    slab: &LayeredSlab,
    pos: Vec3,
    dir: &mut Vec3,
    layer_idx: &mut usize,
    going_up: bool,
    rng: &mut Rng,
) -> Option<(PhotonOutcome, f64)> {
    let n_layers = slab.layers.len();
    let n_cur = slab.layers[*layer_idx].medium.n;
    let n_next = if going_up {
        if *layer_idx == 0 {
            slab.ambient_n_top
        } else {
            slab.layers[*layer_idx - 1].medium.n
        }
    } else if *layer_idx + 1 == n_layers {
        slab.ambient_n_bottom
    } else {
        slab.layers[*layer_idx + 1].medium.n
    };

    let cos_i = float::abs(dir.z);
    let rf = fresnel_reflectance(cos_i, n_cur, n_next);
    if rng.next_f64() < rf {
        dir.z = -dir.z;
        return None;
    }
    if going_up && *layer_idx == 0 {
        let rho = float::sqrt(pos.x * pos.x + pos.y * pos.y);
        return Some((PhotonOutcome::Reflected, rho));
    }
    if !going_up && *layer_idx + 1 == n_layers {
        let rho = float::sqrt(pos.x * pos.x + pos.y * pos.y);
        return Some((PhotonOutcome::Transmitted, rho));
    }

    let ratio = n_cur / n_next;
    let sin_t_sq = (ratio * ratio * (1.0 - cos_i * cos_i)).min(1.0);
    let cos_t = float::sqrt((1.0 - sin_t_sq).max(0.0));
    let sign = if going_up { -1.0 } else { 1.0 };
    *dir = Vec3::new(dir.x * ratio, dir.y * ratio, sign * cos_t)
        .normalize()
        .unwrap_or(*dir);
    *layer_idx = if going_up {
        *layer_idx - 1
    } else {
        *layer_idx + 1
    };
    None
}

/// Samples a downward unit direction from a uniform, isotropic (Lambertian)
/// surface source (`cos θ = √u` with density `p(μ) = 2μ` for `μ ∈ (0, 1]`,
/// uniform azimuth `φ ∈ [0, 2π)`).
pub(crate) fn sample_lambertian_direction(rng: &mut Rng) -> Vec3 {
    let u = (1.0 - rng.next_f64()).max(1.0e-16);
    let cos_theta = float::sqrt(u);
    let sin_theta = float::sqrt((1.0 - u).max(0.0));
    let phi = TAU * rng.next_f64();
    let (sin_phi, cos_phi) = float::sin_cos(phi);
    Vec3::new(sin_theta * cos_phi, sin_theta * sin_phi, cos_theta)
}

/// Traces one photon packet through `slab`, updating per-layer pathlengths and
/// optionally capturing its `(x, z)` trajectory.
#[allow(clippy::too_many_arguments)]
pub(crate) fn trace_single_photon(
    slab: &LayeredSlab,
    bounds: &[(f64, f64)],
    rng: &mut Rng,
    source_mode: SourceMode,
    initial_weight: f64,
    max_steps: usize,
    layer_paths: &mut [f64],
    mut points: Option<&mut Vec<(f64, f64)>>,
) -> PhotonTrace {
    for lp in layer_paths.iter_mut() {
        *lp = 0.0;
    }

    let mut pos = Vec3::new(0.0, 0.0, 0.0);
    let mut dir = match source_mode {
        SourceMode::PencilBeam => Vec3::new(0.0, 0.0, 1.0),
        SourceMode::Lambertian => sample_lambertian_direction(rng),
    };
    let mut layer_idx: usize = 0;
    let mut weight = initial_weight;
    let mut absorbed = 0.0;
    let mut s_rem = 0.0;

    if let Some(ref mut pts) = points {
        pts.clear();
        pts.push((0.0, 0.0));
    }

    for _ in 0..max_steps {
        if s_rem <= 0.0 {
            let u = (1.0 - rng.next_f64()).max(1.0e-16);
            s_rem = -float::ln(u);
        }

        let med = &slab.layers[layer_idx].medium;
        let mu_t = med.mu_t();
        let (z_top, z_bot) = bounds[layer_idx];

        let d_boundary = distance_to_boundary(pos.z, dir.z, z_top, z_bot);
        let d_step = if mu_t > 0.0 {
            s_rem / mu_t
        } else {
            f64::INFINITY
        };

        let hit_boundary = d_step >= d_boundary;
        if hit_boundary && !d_boundary.is_finite() {
            absorbed += weight;
            return PhotonTrace::absorbed(absorbed, false);
        }
        let step = if hit_boundary { d_boundary } else { d_step };
        let going_up = dir.z < 0.0;
        let next_z = if hit_boundary {
            if going_up {
                z_top
            } else {
                z_bot
            }
        } else {
            simbiguity_math::clamp_f64(pos.z + dir.z * step, z_top, z_bot)
        };
        pos = Vec3::new(pos.x + dir.x * step, pos.y + dir.y * step, next_z);
        layer_paths[layer_idx] += step;
        if let Some(ref mut pts) = points {
            if pts.len() < 128 {
                pts.push((pos.x, pos.z));
            }
        }

        if hit_boundary {
            s_rem = (s_rem - step * mu_t).max(0.0);
            if let Some((outcome, rho)) =
                cross_boundary(slab, pos, &mut dir, &mut layer_idx, going_up, rng)
            {
                return PhotonTrace {
                    outcome,
                    exit_rho: rho,
                    exit_weight: weight,
                    absorbed,
                    truncated: false,
                };
            }
        } else {
            s_rem = 0.0;
            if !apply_absorption_and_roulette(&mut weight, &mut absorbed, med.mu_a, mu_t, rng) {
                return PhotonTrace::absorbed(absorbed, false);
            }
            if med.mu_s > 0.0 {
                let cos_theta = sample_henyey_greenstein_cos(med.g, rng.next_f64());
                let phi = TAU * rng.next_f64();
                dir = scatter_direction(dir, cos_theta, phi);
            }
        }
    }

    absorbed += weight;
    PhotonTrace::absorbed(absorbed, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies ray-to-interface distance for upward, downward, parallel, and
    /// semi-infinite bottom layer directions.
    #[test]
    fn distance_to_boundary_covers_all_directions() {
        assert!((distance_to_boundary(0.25, -0.5, 0.0, 1.0) - 0.5).abs() < 1e-15);
        assert!((distance_to_boundary(0.25, 0.5, 0.0, 1.0) - 1.5).abs() < 1e-15);
        assert!(distance_to_boundary(0.25, 0.0, 0.0, 1.0).is_infinite());
        assert!(distance_to_boundary(0.25, 0.5, 0.0, f64::INFINITY).is_infinite());
        assert!((distance_to_boundary(0.25, -0.5, 0.0, f64::INFINITY) - 0.5).abs() < 1e-15);
    }

    /// Verifies that a pure absorber (`mu_a == mu_t`) drops weight to zero and
    /// terminates immediately without consuming roulette randomness.
    #[test]
    fn absorption_and_roulette_terminates_pure_absorber() {
        let mut rng = Rng::new(7);
        let mut w = 0.8;
        let mut a = 0.0;
        assert!(!apply_absorption_and_roulette(
            &mut w, &mut a, 100.0, 100.0, &mut rng
        ));
        assert_eq!(w, 0.0);
        assert!((a - 0.8).abs() < 1e-15);
    }

    /// Verifies MCML §2.7 Russian roulette is unbiased: killed packet weight is
    /// NOT added to `absorbed`, and mean surviving weight equals the pre-roulette
    /// weight.
    #[test]
    fn absorption_and_roulette_is_unbiased_and_does_not_double_count() {
        let mut rng = Rng::new(42);
        let trials = 100_000usize;
        let start_w = 0.5 * ROULETTE_THRESHOLD;
        let mut total_surviving = 0.0;
        let mut total_absorbed = 0.0;
        let mut survivors = 0usize;

        for _ in 0..trials {
            let mut w = start_w;
            let mut a = 0.0;
            // Zero absorption (`mu_a = 0`) isolates the Russian roulette step.
            let alive = apply_absorption_and_roulette(&mut w, &mut a, 0.0, 1.0, &mut rng);
            total_absorbed += a;
            if alive {
                survivors += 1;
                total_surviving += w;
            }
        }

        assert_eq!(
            total_absorbed, 0.0,
            "killed roulette packets must not add weight to absorbed"
        );
        let mean_surviving = total_surviving / trials as f64;
        let rel_err = (mean_surviving - start_w).abs() / start_w;
        assert!(
            rel_err < 0.03,
            "mean surviving weight {mean_surviving:e} should match {start_w:e} (survivors={survivors})"
        );
    }

    /// Verifies `sample_lambertian_direction` returns deterministic unit vectors
    /// in the downward hemisphere with `z >= 1e-8` (avoiding parallel-ray
    /// degeneracy) and Lambertian moments `E[cos θ] = 2/3`, `E[cos² θ] = 1/2`.
    #[test]
    fn sample_lambertian_direction_matches_cosine_hemisphere_moments() {
        let mut rng_a = Rng::new(2027);
        let mut rng_b = Rng::new(2027);
        let samples = 50_000usize;
        let mut sum_x = 0.0;
        let mut sum_y = 0.0;
        let mut sum_z = 0.0;
        let mut sum_z2 = 0.0;

        for _ in 0..samples {
            let d = sample_lambertian_direction(&mut rng_a);
            let d_dup = sample_lambertian_direction(&mut rng_b);
            assert_eq!(d, d_dup);
            let norm = float::sqrt(d.x * d.x + d.y * d.y + d.z * d.z);
            assert!((norm - 1.0).abs() < 1e-12);
            assert!(d.z >= 1.0e-8 && d.z <= 1.0);
            sum_x += d.x;
            sum_y += d.y;
            sum_z += d.z;
            sum_z2 += d.z * d.z;
        }

        let n = samples as f64;
        assert!((sum_x / n).abs() < 0.01);
        assert!((sum_y / n).abs() < 0.01);
        assert!((sum_z / n - 2.0 / 3.0).abs() < 0.005);
        assert!((sum_z2 / n - 0.5).abs() < 0.005);
    }
}
