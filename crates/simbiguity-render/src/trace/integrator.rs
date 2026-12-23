//! Monte Carlo path integrator with multiple importance sampling (Veach 1997).
//!
//! Combines next-event estimation (analytic lights + solid-angle sampled
//! spherical area lights) with BSDF importance sampling via the balance
//! heuristic, and terminates deep paths without bias via Russian roulette.

use simbiguity_core::Rng;
use simbiguity_geometry::Ray;
use simbiguity_math::{float, Vec3};

use crate::brdf::{
    beer_lambert, dispersed_ior, exposure, illuminance_with_ies_cached, range_window, PI,
};
use crate::pathtrace::{cosine_direction, MAX_DISTANCE, MIN_BOUNCES};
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
/// `wave_u ∈ [0, 1)` and optional low-discrepancy bounce-1 hemisphere draw
/// `bounce1_uv` so progressive renders sweep the spectrum and indirect
/// hemisphere evenly per pixel.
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
        None,
        false,
        rng,
    )
}

/// Low-discrepancy QMC draws for the first two indirect bounces:
/// `(uv, lobe_u)` per bounce, each component in `[0, 1)`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BounceQmc {
    pub bounce0: ((f64, f64), f64),
    pub bounce1: ((f64, f64), f64),
}

/// Like [`trace_radiance_stratified`], additionally stratifying the first two
/// indirect bounce directions and BSDF lobe choices with low-discrepancy draws.
pub(crate) fn trace_radiance_qmc(
    scene: &TraceScene,
    ray: Ray,
    max_bounces: usize,
    wave_u: f64,
    qmc: BounceQmc,
    rng: &mut Rng,
) -> [f64; 3] {
    trace_radiance_inner(
        scene,
        ray,
        max_bounces,
        DirectStrategy::Mis,
        Some(wave_u),
        Some(qmc),
        false,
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
    trace_radiance_inner(scene, ray, max_bounces, strategy, None, None, false, rng)
}

/// Traces one indirect bounce path through `scene` along `ray`, skipping direct
/// hits on spherical area lights at `bounce == 0` so baked lightmaps and probes
/// capture bounce light only (never double-counting live direct illumination).
pub(crate) fn trace_indirect_radiance(
    scene: &TraceScene,
    ray: Ray,
    max_bounces: usize,
    rng: &mut Rng,
) -> [f64; 3] {
    trace_radiance_inner(
        scene,
        ray,
        max_bounces,
        DirectStrategy::Mis,
        None,
        None,
        true,
        rng,
    )
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn trace_radiance_inner(
    scene: &TraceScene,
    mut ray: Ray,
    max_bounces: usize,
    strategy: DirectStrategy,
    wave_u: Option<f64>,
    qmc: Option<BounceQmc>,
    skip_bounce0_area: bool,
    rng: &mut Rng,
) -> [f64; 3] {
    let mut total = [0.0; 3];
    let mut weight = [1.0; 3];
    let mut prev_bsdf_pdf = 0.0;
    let mut prev_specular = false;
    // Indirect bake rays already left a diffuse surface, so apply path-space
    // roughness regularization from bounce 0 (strictly linear in light intensity).
    let mut path_min_roughness = if skip_bounce0_area { 0.65 } else { 0.0 };
    let mut in_medium: Option<[f64; 3]> = None;
    let mut wavelength_nm: Option<f64> = None;
    // Soft firefly guard for indirect bounces (`bounce >= 1`) in progressive
    // photo renders: 6× display white never triggers on normal diffuse/glossy
    // bounces or white-furnace tests, only on near-singularity 1/d² spikes.
    let indirect_cap = if qmc.is_some() {
        6.0 / exposure(scene.ev100).max(1e-12)
    } else {
        f64::INFINITY
    };
    let area_count = scene.area_lights.len();
    let p_select = if area_count > 0 {
        1.0 / area_count as f64
    } else {
        0.0
    };

    for bounce in 0..max_bounces {
        let tri_hit = scene.intersect(&ray, MAX_DISTANCE);
        let max_t = tri_hit.map_or(MAX_DISTANCE, |h| h.distance);

        if !(skip_bounce0_area && bounce == 0) {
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
        }

        let Some(hit) = tri_hit else {
            let sky = scene.sky_radiance(ray.dir);
            for c in 0..3 {
                total[c] += weight[c] * sky[c];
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

        let emit_on_bounce = bounce == 0
            || prev_specular
            || scene.lights.is_empty()
            || scene
                .casts_shadow()
                .get(hit.material)
                .copied()
                .unwrap_or(true);
        if emit_on_bounce {
            add_capped(
                &mut total,
                weight,
                mat.emission,
                if bounce > 0 {
                    indirect_cap
                } else {
                    f64::INFINITY
                },
            );
        }
        // Purely absorbing / unlit emitters (e.g. bulb and drum-shade shells)
        // scatter zero light, so terminating immediately avoids redundant
        // shadow rays and zero-weight bounces.
        if matches!(
            mat.bsdf,
            Bsdf::Lambert { albedo } if albedo[0] <= 0.0 && albedo[1] <= 0.0 && albedo[2] <= 0.0
        ) {
            break;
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
            // Single-wavelength spectral splitting is only perceptible on
            // optically smooth primary/specular glass paths; rough frosted
            // glass and diffuse-bounce rays wash out dispersion while
            // single-channel splitting injects severe RGB firefly noise.
            if dispersion > 0.0
                && wavelength_nm.is_none()
                && roughness <= 0.025
                && (bounce == 0 || prev_specular)
            {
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
            let eff_roughness = if bounce > 0 && path_min_roughness > 0.0 {
                roughness.max(path_min_roughness)
            } else {
                roughness
            };
            if eff_roughness > 0.025 && hit.front_face {
                let analytic = direct_analytic(scene, mat, hit.point, origin, n, t, b, v);
                add_capped(
                    &mut total,
                    weight,
                    analytic,
                    if bounce > 0 {
                        indirect_cap
                    } else {
                        f64::INFINITY
                    },
                );
            }
            let Some((next_dir, transmitted)) =
                sample_dielectric(n, v, eta_i, eta_t, eff_roughness, rng)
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

        // Path-space roughness regularization (Jendersie & Grosch 2019):
        // after a rough bounce, widen subsequent specular lobes so glossy-
        // after-diffuse (DGS) peaks converge without fireflies while leaving
        // direct camera rays and pure specular paths completely untouched.
        let eff_mat = if (bounce > 0 || skip_bounce0_area) && path_min_roughness > 0.0 {
            TraceMaterial {
                bsdf: mat.bsdf.regularized(path_min_roughness),
                emission: mat.emission,
            }
        } else {
            *mat
        };

        let raw_td = f64::from(
            scene
                .transmission_diffuse()
                .get(hit.material)
                .copied()
                .unwrap_or(0.0),
        )
        .clamp(0.0, 1.0);
        let (diff_alb, td) = if raw_td > 0.0 {
            match eff_mat.bsdf {
                Bsdf::Dielectric { .. } | Bsdf::Subsurface { .. } => ([0.0; 3], 0.0),
                Bsdf::Lambert { albedo } => (albedo, raw_td),
                Bsdf::Ggx {
                    color, metallic, ..
                }
                | Bsdf::Clearcoat {
                    color, metallic, ..
                }
                | Bsdf::Sheen {
                    color, metallic, ..
                }
                | Bsdf::AnisoGgx {
                    color, metallic, ..
                }
                | Bsdf::Layered {
                    color, metallic, ..
                }
                | Bsdf::Spectral {
                    color, metallic, ..
                } => {
                    let nm = 1.0 - metallic.clamp(0.0, 1.0);
                    ([color[0] * nm, color[1] * nm, color[2] * nm], raw_td)
                }
            }
        } else {
            ([0.0; 3], 0.0)
        };
        let back_origin = hit.point - hit.geo_normal * EPSILON;
        let analytic = direct_analytic_inner(
            scene,
            &eff_mat,
            hit.point,
            origin,
            back_origin,
            n,
            t,
            b,
            v,
            diff_alb,
            td,
        );
        let area = direct_area(scene, &eff_mat, origin, n, t, b, v, p_select, strategy, rng);
        add_capped(
            &mut total,
            weight,
            [
                analytic[0] + area[0],
                analytic[1] + area[1],
                analytic[2] + area[2],
            ],
            if bounce > 0 {
                indirect_cap
            } else {
                f64::INFINITY
            },
        );

        // Sample the next bounce direction from the BSDF (QMC-stratified on bounces 0–1).
        let Some((next_origin, next_dir, next_pdf)) = sample_surface_bounce(
            &eff_mat.bsdf,
            n,
            t,
            b,
            v,
            origin,
            back_origin,
            lut,
            bounce,
            qmc,
            diff_alb,
            td,
            &mut weight,
            rng,
        ) else {
            break;
        };
        prev_bsdf_pdf = next_pdf;
        prev_specular = false;
        if weight[0].max(weight[1]).max(weight[2]) <= 0.0 {
            break;
        }
        let hit_r = eff_mat.bsdf.primary_roughness();
        if hit_r > 0.25 {
            path_min_roughness = path_min_roughness.max(hit_r.min(0.65));
        }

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

        ray = Ray::new(next_origin, next_dir);
    }

    total
}

/// Samples the next bounce `(origin, dir, pdf)` for an opaque or thin-sheet
/// translucent (`td > 0`) surface and updates path `weight`.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn sample_surface_bounce(
    bsdf: &Bsdf,
    n: Vec3,
    t: Vec3,
    b: Vec3,
    v: Vec3,
    origin: Vec3,
    back_origin: Vec3,
    lut: Option<&crate::scene::Texture>,
    bounce: usize,
    qmc: Option<BounceQmc>,
    diff_alb: [f64; 3],
    td: f64,
    weight: &mut [f64; 3],
    rng: &mut Rng,
) -> Option<(Vec3, Vec3, f64)> {
    let (uv, lobe_u) = match (bounce, qmc) {
        (0, Some(q)) => (Some(q.bounce0.0), Some(q.bounce0.1)),
        (1, Some(q)) => (Some(q.bounce1.0), Some(q.bounce1.1)),
        _ => (None, None),
    };
    let p_trans = if td > 0.0 { td.min(0.85) } else { 0.0 };
    if p_trans > 0.0 && rng.next_f64() < p_trans {
        let dir = cosine_direction(-n, rng);
        let nl_back = (-n).dot(dir);
        if nl_back <= 0.0 {
            return None;
        }
        for c in 0..3 {
            weight[c] *= diff_alb[c] * td / p_trans;
        }
        return Some((back_origin, dir, p_trans * nl_back / PI));
    }
    let sample = bsdf.sample_in_frame_stratified(n, t, b, v, lut, uv, lobe_u, rng)?;
    let n_dot_l = n.dot(sample.dir);
    if n_dot_l <= 0.0 || sample.pdf <= 0.0 {
        return None;
    }
    let pdf = sample.pdf * (1.0 - p_trans);
    for c in 0..3 {
        let f_c = if td > 0.0 {
            (sample.f[c] - td * 0.96 * diff_alb[c] / PI).max(0.0)
        } else {
            sample.f[c]
        };
        weight[c] *= f_c * n_dot_l / pdf;
    }
    Some((origin, sample.dir, pdf))
}

fn add_capped(total: &mut [f64; 3], weight: [f64; 3], rad: [f64; 3], cap: f64) {
    let contrib = [weight[0] * rad[0], weight[1] * rad[1], weight[2] * rad[2]];
    let peak = contrib[0].max(contrib[1]).max(contrib[2]);
    let scale = if peak > cap { cap / peak } else { 1.0 };
    for c in 0..3 {
        total[c] += contrib[c] * scale;
    }
}

/// Shared analytic direct-light evaluator supporting both opaque and thin-sheet
/// translucent (`td > 0`) surfaces.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn direct_analytic_inner(
    scene: &TraceScene,
    mat: &TraceMaterial,
    hit_point: Vec3,
    origin: Vec3,
    back_origin: Vec3,
    n: Vec3,
    t: Vec3,
    b: Vec3,
    v: Vec3,
    diff_alb: [f64; 3],
    td: f64,
) -> [f64; 3] {
    let mut out = [0.0; 3];
    let lut = scene.ess_lut.as_ref();
    for light in &scene.lights {
        let Some((l_dir, dist, color, range)) = light_ray(light, hit_point) else {
            continue;
        };
        if range.is_finite() && range > 0.0 && dist >= range {
            continue;
        }
        let nl = n.dot(l_dir);
        let is_back = nl < 0.0;
        if nl == 0.0 || (is_back && td <= 0.0) {
            continue;
        }
        let (eff_n, eff_origin) = if is_back {
            (-n, back_origin)
        } else {
            (n, origin)
        };
        let e = illuminance_with_ies_cached(
            light,
            hit_point,
            eff_n,
            &scene.ies_profiles,
            &scene.ies_avg_cd,
        );
        if e <= 0.0 || scene.occluded(eff_origin, l_dir, (dist - EPSILON).max(0.0)) {
            continue;
        }
        if is_back {
            for c in 0..3 {
                out[c] += diff_alb[c] * (td / PI) * e * f64::from(color[c]);
            }
        } else {
            let f = mat.bsdf.eval_in_frame(n, t, b, v, l_dir, lut);
            for c in 0..3 {
                let fc = if td > 0.0 {
                    (f[c] - td * 0.96 * diff_alb[c] / PI).max(0.0)
                } else {
                    f[c]
                };
                out[c] += fc * e * f64::from(color[c]);
            }
        }
    }
    out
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
    direct_analytic_inner(
        scene, mat, hit_point, origin, origin, n, t, b, v, [0.0; 3], 0.0,
    )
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

/// Direction, distance, linear colour tint, and cutoff range from `point` toward `light`.
fn light_ray(light: &LightSource, point: Vec3) -> Option<(Vec3, f64, [f32; 3], f64)> {
    match *light {
        LightSource::Sun {
            direction, color, ..
        } => Some((direction.normalize()?, MAX_DISTANCE, color, f64::INFINITY)),
        LightSource::Point {
            position,
            color,
            range,
            ..
        }
        | LightSource::Spot {
            position,
            color,
            range,
            ..
        }
        | LightSource::Projector {
            position,
            color,
            range,
            ..
        }
        | LightSource::Area {
            position,
            color,
            range,
            ..
        } => {
            let to = position - point;
            let d2 = to.length_squared();
            if d2 <= 0.0 {
                return None;
            }
            let d = float::sqrt(d2);
            Some((to * (1.0 / d), d, color, range))
        }
    }
}
