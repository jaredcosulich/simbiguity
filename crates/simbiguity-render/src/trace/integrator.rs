//! Monte Carlo path integrator with multiple importance sampling (Veach 1997).
//!
//! Combines next-event estimation (analytic lights + solid-angle sampled
//! spherical area lights) with BSDF importance sampling via the balance
//! heuristic, and terminates deep paths without bias via Russian roulette.

use simbiguity_core::Rng;
use simbiguity_geometry::Ray;
use simbiguity_math::{float, Vec3};

use crate::brdf::{beer_lambert, dispersed_ior, illuminance, range_window};
use crate::pathtrace::{MAX_DISTANCE, MIN_BOUNCES};
use crate::probes::EPSILON;
use crate::scene::LightSource;
use crate::trace::bsdf::{sample_dielectric, Bsdf};
use crate::trace::scene::{TraceMaterial, TraceScene};
use crate::trace::subsurface::{trace_subsurface_walk, SubsurfaceMedium, SubsurfaceWalkOutcome};

/// Maps a uniform random number `u ∈ [0, 1)` to a visible wavelength in
/// nanometres (`420..=680 nm`) and energy-neutral linear RGB spectral weights
/// whose expectation over `[0, 1)` is exactly `[1.0, 1.0, 1.0]`.
pub fn wavelength_rgb(u: f64) -> (f64, [f64; 3]) {
    let u = u.clamp(0.0, 1.0);
    let lambda = 420.0 + 260.0 * u;
    let tent = |x: f64, lo: f64, mid: f64, hi: f64| -> f64 {
        if x <= lo || x >= hi {
            0.0
        } else if x <= mid {
            (x - lo) / (mid - lo)
        } else {
            (hi - x) / (hi - mid)
        }
    };
    // Each triangle has area 0.5 * (hi - lo); divide by area so E[channel] = 1.
    let b = tent(u, 0.0, 0.15, 0.40) / 0.20;
    let g = tent(u, 0.25, 0.50, 0.75) / 0.25;
    let r = tent(u, 0.55, 0.80, 1.00) / 0.225;
    (lambda, [r, g, b])
}

/// Veach's balance heuristic for combining two estimators with densities
/// `pdf_a` and `pdf_b`: `pdf_a / (pdf_a + pdf_b)`.
pub fn balance_heuristic(pdf_a: f64, pdf_b: f64) -> f64 {
    let sum = pdf_a + pdf_b;
    if sum > 0.0 {
        pdf_a / sum
    } else {
        0.0
    }
}

/// Veach's power heuristic (β = 2): `pdf_a² / (pdf_a² + pdf_b²)`.
pub fn power_heuristic(pdf_a: f64, pdf_b: f64) -> f64 {
    let a2 = pdf_a * pdf_a;
    let b2 = pdf_b * pdf_b;
    let sum = a2 + b2;
    if sum > 0.0 {
        a2 / sum
    } else {
        0.0
    }
}

/// Direct-lighting strategy for spherical area lights.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectStrategy {
    /// Multiple importance sampling (Veach 1997, balance heuristic) combining
    /// light sampling and BSDF sampling.
    Mis,
    /// Light sampling only (no BSDF hit contribution on area lights): kept as
    /// the unbiased reference [`DirectStrategy::Mis`] must agree with.
    LightSamplingOnly,
}

/// Traces one random path through `scene` along `ray` using MIS and returns
/// the estimated incoming radiance in linear RGB nits (`cd/m²`).
pub fn trace_radiance(scene: &TraceScene, ray: Ray, max_bounces: usize, rng: &mut Rng) -> [f64; 3] {
    trace_radiance_with(scene, ray, max_bounces, DirectStrategy::Mis, rng)
}

/// Like [`trace_radiance`], with an explicit stratified wavelength draw
/// `wave_u ∈ [0, 1)` used when the path first encounters a dispersing
/// dielectric so progressive renders sweep the spectrum evenly per pixel.
pub fn trace_radiance_stratified(
    scene: &TraceScene,
    ray: Ray,
    max_bounces: usize,
    wave_u: f64,
    rng: &mut Rng,
) -> [f64; 3] {
    trace_radiance_inner(
        scene,
        ray,
        max_bounces,
        DirectStrategy::Mis,
        Some(wave_u),
        rng,
    )
}

/// Traces one random path through `scene` with an explicit [`DirectStrategy`].
pub fn trace_radiance_with(
    scene: &TraceScene,
    ray: Ray,
    max_bounces: usize,
    strategy: DirectStrategy,
    rng: &mut Rng,
) -> [f64; 3] {
    trace_radiance_inner(scene, ray, max_bounces, strategy, None, rng)
}

fn trace_radiance_inner(
    scene: &TraceScene,
    mut ray: Ray,
    max_bounces: usize,
    strategy: DirectStrategy,
    wave_u: Option<f64>,
    rng: &mut Rng,
) -> [f64; 3] {
    let mut total = [0.0; 3];
    let mut weight = [1.0; 3];
    let mut prev_bsdf_pdf = 0.0;
    let mut prev_specular = false;
    let mut in_medium: Option<[f64; 3]> = None;
    let mut wavelength_nm: Option<f64> = None;
    let area_count = scene.area_lights.len();
    let p_select = if area_count > 0 {
        1.0 / area_count as f64
    } else {
        0.0
    };

    for bounce in 0..max_bounces {
        let tri_hit = scene.intersect(&ray, MAX_DISTANCE);
        let max_t = tri_hit.map_or(MAX_DISTANCE, |h| h.distance);

        if let Some((li, dist)) = scene.intersect_area_light(&ray, max_t) {
            if let Some(sigma_a) = in_medium {
                let t = beer_lambert(sigma_a, dist);
                for c in 0..3 {
                    weight[c] *= t[c];
                }
            }
            let light = &scene.area_lights[li];
            let mis_w = if bounce == 0 || prev_specular {
                1.0
            } else {
                match strategy {
                    DirectStrategy::LightSamplingOnly => 0.0,
                    DirectStrategy::Mis => {
                        let p_light = p_select * light.pdf(ray.origin, ray.dir);
                        balance_heuristic(prev_bsdf_pdf, p_light)
                    }
                }
            };
            if mis_w > 0.0 {
                let rw = range_window(dist, light.range);
                let rad = light.radiance_toward(-ray.dir);
                for c in 0..3 {
                    total[c] += weight[c] * mis_w * rad[c] * rw;
                }
            }
            break;
        }

        let Some(hit) = tri_hit else {
            for c in 0..3 {
                total[c] += weight[c] * scene.sky[c];
            }
            break;
        };

        if let Some(sigma_a) = in_medium {
            let t = beer_lambert(sigma_a, hit.distance);
            for c in 0..3 {
                weight[c] *= t[c];
            }
        }

        let mat = &scene.materials[hit.material];
        let v = -ray.dir;
        let n = hit.normal;
        let t = hit.tangent;
        let b = hit.bitangent;
        let origin = hit.point + hit.geo_normal * EPSILON;
        let lut = scene.ess_lut.as_ref();

        for c in 0..3 {
            total[c] += weight[c] * mat.emission[c];
        }

        if let Bsdf::Dielectric {
            ior,
            roughness,
            sigma_a,
            dispersion,
        } = mat.bsdf
        {
            if bounce == 0 && !hit.front_face && in_medium.is_none() {
                let t = beer_lambert(sigma_a, hit.distance);
                for c in 0..3 {
                    weight[c] *= t[c];
                }
            }
            if dispersion > 0.0 && wavelength_nm.is_none() {
                let u = wave_u.unwrap_or_else(|| rng.next_f64());
                let (lam, rgb) = wavelength_rgb(u);
                wavelength_nm = Some(lam);
                for c in 0..3 {
                    weight[c] *= rgb[c];
                }
            }
            let n_mat = match wavelength_nm {
                Some(lam) if dispersion > 0.0 => dispersed_ior(ior, dispersion, lam),
                _ => ior,
            };
            let (eta_i, eta_t) = if hit.front_face {
                (1.0, n_mat)
            } else {
                (n_mat, 1.0)
            };
            if roughness > 0.025 && hit.front_face {
                let analytic = direct_analytic(scene, mat, hit.point, origin, n, t, b, v);
                for c in 0..3 {
                    total[c] += weight[c] * analytic[c];
                }
            }
            let Some((next_dir, transmitted)) =
                sample_dielectric(n, v, eta_i, eta_t, roughness, rng)
            else {
                break;
            };
            let next_origin = if transmitted {
                in_medium = if hit.front_face { Some(sigma_a) } else { None };
                hit.point - hit.geo_normal * EPSILON
            } else {
                origin
            };
            prev_specular = true;
            prev_bsdf_pdf = 0.0;
            // Russian roulette only outside dielectric interiors so glass slabs
            // and bottles finish exiting cleanly.
            if in_medium.is_none() && bounce + 1 >= MIN_BOUNCES {
                let keep = weight[0].max(weight[1]).max(weight[2]).min(0.95);
                if keep <= 0.0 || rng.next_f64() >= keep {
                    break;
                }
                for w in &mut weight {
                    *w /= keep;
                }
            }
            ray = Ray::new(next_origin, next_dir);
            continue;
        }

        if let Bsdf::Subsurface {
            sigma_s,
            sigma_a,
            g,
            ior,
            roughness,
        } = mat.bsdf
        {
            let medium = SubsurfaceMedium {
                sigma_s,
                sigma_a,
                g,
                ior,
                roughness,
            };
            match trace_subsurface_walk(
                scene,
                mat,
                medium,
                &hit,
                ray.dir,
                origin,
                p_select,
                strategy,
                &mut weight,
                &mut total,
                rng,
            ) {
                SubsurfaceWalkOutcome::Absorbed => break,
                SubsurfaceWalkOutcome::Continue {
                    ray: next_ray,
                    prev_bsdf_pdf: next_pdf,
                    prev_specular: next_spec,
                } => {
                    ray = next_ray;
                    prev_bsdf_pdf = next_pdf;
                    prev_specular = next_spec;
                    continue;
                }
            }
        }

        let analytic = direct_analytic(scene, mat, hit.point, origin, n, t, b, v);
        let area = direct_area(scene, mat, origin, n, t, b, v, p_select, strategy, rng);
        for c in 0..3 {
            total[c] += weight[c] * (analytic[c] + area[c]);
        }

        // Sample the next bounce direction from the BSDF.
        let Some(sample) = mat.bsdf.sample_in_frame(n, t, b, v, lut, rng) else {
            break;
        };
        let n_dot_l = n.dot(sample.dir);
        if n_dot_l <= 0.0 || sample.pdf <= 0.0 {
            break;
        }
        for (w, &f_c) in weight.iter_mut().zip(&sample.f) {
            *w *= f_c * n_dot_l / sample.pdf;
        }
        prev_bsdf_pdf = sample.pdf;
        prev_specular = false;

        // Russian roulette after MIN_BOUNCES.
        if bounce + 1 >= MIN_BOUNCES {
            let keep = weight[0].max(weight[1]).max(weight[2]).min(0.95);
            if keep <= 0.0 || rng.next_f64() >= keep {
                break;
            }
            for w in &mut weight {
                *w /= keep;
            }
        }

        ray = Ray::new(origin, sample.dir);
    }

    total
}

/// Direct radiance from analytic (delta) lights via next-event estimation.
#[allow(clippy::too_many_arguments)]
pub(super) fn direct_analytic(
    scene: &TraceScene,
    mat: &TraceMaterial,
    hit_point: Vec3,
    origin: Vec3,
    n: Vec3,
    t: Vec3,
    b: Vec3,
    v: Vec3,
) -> [f64; 3] {
    let mut out = [0.0; 3];
    let lut = scene.ess_lut.as_ref();
    for light in &scene.lights {
        let Some((l_dir, dist, color)) = light_ray(light, hit_point) else {
            continue;
        };
        let e = illuminance(light, hit_point, n);
        if e <= 0.0 || scene.occluded(origin, l_dir, (dist - EPSILON).max(0.0)) {
            continue;
        }
        let f = mat.bsdf.eval_in_frame(n, t, b, v, l_dir, lut);
        for c in 0..3 {
            out[c] += f[c] * e * f64::from(color[c]);
        }
    }
    out
}

/// Direct radiance from one randomly chosen spherical area light with MIS.
#[allow(clippy::too_many_arguments)]
pub(super) fn direct_area(
    scene: &TraceScene,
    mat: &TraceMaterial,
    origin: Vec3,
    n: Vec3,
    t: Vec3,
    b: Vec3,
    v: Vec3,
    p_select: f64,
    strategy: DirectStrategy,
    rng: &mut Rng,
) -> [f64; 3] {
    let area_count = scene.area_lights.len();
    if area_count == 0 {
        return [0.0; 3];
    }
    let li = (rng.next_u64() as usize) % area_count;
    let light = &scene.area_lights[li];
    let Some((l_dir, dist, pdf_solid)) = light.sample(origin, rng) else {
        return [0.0; 3];
    };
    let n_dot_l = n.dot(l_dir);
    if n_dot_l <= 0.0 || scene.occluded(origin, l_dir, (dist - EPSILON).max(0.0)) {
        return [0.0; 3];
    }
    let p_light = p_select * pdf_solid;
    let f = mat
        .bsdf
        .eval_in_frame(n, t, b, v, l_dir, scene.ess_lut.as_ref());
    let p_bsdf = mat.bsdf.pdf_in_frame(n, t, b, v, l_dir);
    let mis_w = match strategy {
        DirectStrategy::Mis => balance_heuristic(p_light, p_bsdf),
        DirectStrategy::LightSamplingOnly => 1.0,
    };
    let rw = range_window(dist, light.range);
    let rad = light.radiance_toward(-l_dir);
    let mut out = [0.0; 3];
    for c in 0..3 {
        out[c] = mis_w * rad[c] * rw * f[c] * n_dot_l / p_light;
    }
    out
}

/// Direction, distance, and linear colour tint from `point` toward `light`.
fn light_ray(light: &LightSource, point: Vec3) -> Option<(Vec3, f64, [f32; 3])> {
    match *light {
        LightSource::Sun {
            direction, color, ..
        } => Some((direction.normalize()?, MAX_DISTANCE, color)),
        LightSource::Point {
            position, color, ..
        }
        | LightSource::Spot {
            position, color, ..
        }
        | LightSource::Projector {
            position, color, ..
        }
        | LightSource::Area {
            position, color, ..
        } => {
            let to = position - point;
            let d2 = to.length_squared();
            if d2 <= 0.0 {
                return None;
            }
            let d = float::sqrt(d2);
            Some((to * (1.0 / d), d, color))
        }
    }
}
