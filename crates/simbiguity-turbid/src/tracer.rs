//! Single-photon stepping, Henyey–Greenstein scattering, and Fresnel boundary
//! crossing kernel for [`crate::monte_carlo`].

use alloc::vec::Vec;
use core::f64::consts::TAU;

use simbiguity_core::Rng;
use simbiguity_math::{float, Vec3};

use crate::diffusion::fresnel_reflectance;
use crate::medium::LayeredSlab;
use crate::monte_carlo::PhotonOutcome;

/// Weight below which Russian roulette is played to terminate low-weight
/// photons without bias (Wang, Jacques & Zheng 1995, §2.7).
const ROULETTE_THRESHOLD: f64 = 1.0e-4;

/// Russian roulette survival probability `1 / m` with `m = 10`.
const ROULETTE_CHANCE: f64 = 0.1;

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
    if rng.next_f64() <= rf {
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

/// Traces one photon packet through `slab`, updating per-layer pathlengths and
/// optionally capturing its `(x, z)` trajectory.
#[allow(clippy::too_many_arguments)]
pub(crate) fn trace_single_photon(
    slab: &LayeredSlab,
    bounds: &[(f64, f64)],
    rng: &mut Rng,
    initial_weight: f64,
    max_steps: usize,
    layer_paths: &mut [f64],
    mut points: Option<&mut Vec<(f64, f64)>>,
) -> (PhotonOutcome, f64, f64, f64) {
    for lp in layer_paths.iter_mut() {
        *lp = 0.0;
    }

    let mut pos = Vec3::new(0.0, 0.0, 0.0);
    let mut dir = Vec3::new(0.0, 0.0, 1.0);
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

        let d_boundary = if dir.z < -1.0e-15 {
            (z_top - pos.z) / dir.z
        } else if dir.z > 1.0e-15 && z_bot.is_finite() {
            (z_bot - pos.z) / dir.z
        } else {
            f64::INFINITY
        };
        let d_step = if mu_t > 0.0 {
            s_rem / mu_t
        } else {
            f64::INFINITY
        };

        if d_step < d_boundary {
            pos = Vec3::new(
                pos.x + dir.x * d_step,
                pos.y + dir.y * d_step,
                simbiguity_math::clamp_f64(pos.z + dir.z * d_step, z_top, z_bot),
            );
            layer_paths[layer_idx] += d_step;
            s_rem = 0.0;
            if let Some(ref mut pts) = points {
                if pts.len() < 128 {
                    pts.push((pos.x, pos.z));
                }
            }

            let dw = weight * (med.mu_a / mu_t);
            weight -= dw;
            absorbed += dw;

            if weight < ROULETTE_THRESHOLD {
                if rng.next_f64() <= ROULETTE_CHANCE {
                    weight /= ROULETTE_CHANCE;
                } else {
                    absorbed += weight;
                    return (PhotonOutcome::Absorbed, 0.0, 0.0, absorbed);
                }
            }
            if med.mu_s > 0.0 {
                let cos_theta = sample_henyey_greenstein_cos(med.g, rng.next_f64());
                let phi = TAU * rng.next_f64();
                dir = scatter_direction(dir, cos_theta, phi);
            }
        } else {
            if !d_boundary.is_finite() {
                absorbed += weight;
                return (PhotonOutcome::Absorbed, 0.0, 0.0, absorbed);
            }
            let going_up = dir.z < 0.0;
            let z_hit = if going_up { z_top } else { z_bot };
            pos = Vec3::new(
                pos.x + dir.x * d_boundary,
                pos.y + dir.y * d_boundary,
                z_hit,
            );
            layer_paths[layer_idx] += d_boundary;
            s_rem = (s_rem - d_boundary * mu_t).max(0.0);
            if let Some(ref mut pts) = points {
                if pts.len() < 128 {
                    pts.push((pos.x, pos.z));
                }
            }
            if let Some((outcome, rho)) =
                cross_boundary(slab, pos, &mut dir, &mut layer_idx, going_up, rng)
            {
                return (outcome, rho, weight, absorbed);
            }
        }
    }

    absorbed += weight;
    (PhotonOutcome::Absorbed, 0.0, 0.0, absorbed)
}
