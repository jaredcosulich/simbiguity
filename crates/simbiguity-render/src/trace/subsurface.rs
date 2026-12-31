//! Volumetric random-walk subsurface scattering (Chiang, Kutz & Burley 2016)
//! with unbiased Woodcock / null-scattering delta tracking (Miller et al. 2019).
//!
//! Extracted from [`crate::trace::integrator`] so the volumetric transport loop
//! is self-contained and directly verified against energy conservation and the
//! Christensen–Burley semi-infinite albedo fit.

use simbiguity_core::Rng;
use simbiguity_geometry::Ray;
use simbiguity_math::{float, Vec3};

use crate::brdf::{fresnel_dielectric_exact, PI};
use crate::pathtrace::{basis, cosine_direction, MAX_DISTANCE};
use crate::probes::EPSILON;
use crate::subsurface::hg_sample;
use crate::trace::bsdf::{sample_dielectric, Bsdf};
use crate::trace::hero::HeroContext;
use crate::trace::integrator::{direct_analytic, direct_area, DirectStrategy};
use crate::trace::scene::{TraceHit, TraceMaterial, TraceScene};

/// Maximum free-flight steps inside a single subsurface random walk before
/// terminating a trapped ray.
const MAX_WALK_STEPS: usize = 1024;

/// Phase-asymmetry threshold above which multiple scattering transitions to
/// the similarity-equivalent isotropic medium (`σ_s' = (1 - g) σ_s`, `g' = 0`)
/// after [`SIMILARITY_SWITCH_STEP`] exact anisotropic events. Moderate-`g`
/// media (`g <= 0.85`, e.g. skin, milk, wax) keep exact Henyey–Greenstein
/// tracking, while strongly forward-peaked measured media (e.g. glazed
/// porcelain at `g = 0.967`, `1 / (1 - g) ≈ 30`) avoid 30× step inflation
/// and Russian-roulette collapse.
const SIMILARITY_G_THRESHOLD: f64 = 0.85;

/// Number of exact anisotropic scattering events before transitioning to the
/// similarity-equivalent isotropic medium when `g > SIMILARITY_G_THRESHOLD`.
const SIMILARITY_SWITCH_STEP: usize = 4;

/// Tight interior ray offset (`1e-7 m`) for subsurface walk intersections so
/// dense media (`σ_t ~ 100–5000 m⁻¹`) never skip an exit boundary just because
/// a scattering event landed within `EPSILON` (`1e-4 m`) of the surface.
const WALK_EPS: f64 = 1e-7;

/// Parameters describing a volumetric subsurface scattering medium.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SubsurfaceMedium {
    pub(crate) sigma_s: [f64; 3],
    pub(crate) sigma_a: [f64; 3],
    pub(crate) g: f64,
    pub(crate) ior: f64,
    pub(crate) roughness: f64,
}

/// Result of a single subsurface surface interaction and interior random walk.
pub(crate) enum SubsurfaceWalkOutcome {
    /// Ray was absorbed or terminated inside the medium.
    Absorbed,
    /// Ray reflected at the boundary or exited the medium and continues along `ray`.
    Continue {
        ray: Ray,
        prev_bsdf_pdf: f64,
        prev_specular: bool,
    },
}

/// Handles a ray hitting a [`Bsdf::Subsurface`] surface: dielectric boundary
/// reflection/refraction (or index-matched straight entry when `ior <= 1`),
/// unbiased RGB null-scattering random walk inside the mesh, and exit with
/// next-event estimation + MIS.
#[allow(clippy::too_many_arguments)]
pub(crate) fn trace_subsurface_walk(
    scene: &TraceScene,
    mat: &TraceMaterial,
    medium: SubsurfaceMedium,
    hit: &TraceHit,
    incoming_dir: Vec3,
    origin: Vec3,
    p_select: f64,
    strategy: DirectStrategy,
    hero: Option<&HeroContext>,
    weight: &mut [f64; 3],
    total: &mut [f64; 3],
    rng: &mut Rng,
) -> SubsurfaceWalkOutcome {
    if !hit.front_face {
        // Exiting an SSS mesh from inside without a prior walk: pass straight out.
        return SubsurfaceWalkOutcome::Continue {
            ray: Ray::new(hit.point - hit.geo_normal * EPSILON, incoming_dir),
            prev_bsdf_pdf: 0.0,
            prev_specular: true,
        };
    }

    let n = hit.normal;
    let t = hit.tangent;
    let b = hit.bitangent;
    let v = -incoming_dir;
    let index_matched = medium.ior <= 1.0 + 1e-6;

    let mut d = if index_matched {
        incoming_dir
    } else {
        if medium.roughness > 0.025 {
            #[cfg(not(target_arch = "wasm32"))]
            let sss_measured = mat.measured.as_deref();
            #[cfg(target_arch = "wasm32")]
            let sss_measured = None;
            let analytic = direct_analytic(
                scene,
                &mat.bsdf,
                sss_measured,
                hit.point,
                origin,
                n,
                t,
                b,
                v,
                hero,
            );
            for c in 0..3 {
                total[c] += weight[c] * analytic[c];
            }
        }
        let Some((next_dir, transmitted)) =
            sample_dielectric(n, v, 1.0, medium.ior, medium.roughness, rng)
        else {
            return SubsurfaceWalkOutcome::Absorbed;
        };
        if !transmitted {
            return SubsurfaceWalkOutcome::Continue {
                ray: Ray::new(origin, next_dir),
                prev_bsdf_pdf: 0.0,
                prev_specular: true,
            };
        }
        next_dir
    };

    let mut p = hit.point - hit.geo_normal * WALK_EPS;
    let sigma_s_raw = medium.sigma_s;
    let sigma_a = medium.sigma_a;
    let sigma_t_raw = [
        sigma_s_raw[0] + sigma_a[0],
        sigma_s_raw[1] + sigma_a[1],
        sigma_s_raw[2] + sigma_a[2],
    ];
    let use_similarity = medium.g > SIMILARITY_G_THRESHOLD;
    let one_minus_g = (1.0 - medium.g).max(1e-6);
    let sigma_s_iso = [
        sigma_s_raw[0] * one_minus_g,
        sigma_s_raw[1] * one_minus_g,
        sigma_s_raw[2] * one_minus_g,
    ];
    let sigma_t_iso = [
        sigma_s_iso[0] + sigma_a[0],
        sigma_s_iso[1] + sigma_a[1],
        sigma_s_iso[2] + sigma_a[2],
    ];
    let has_absorption = sigma_a[0] > 0.0 || sigma_a[1] > 0.0 || sigma_a[2] > 0.0;

    // Spectral MIS free-flight sampling (Chiang, Kutz & Burley 2016, §4):
    // choose a hero colour channel proportional to current RGB throughput,
    // sample an exponential free-flight distance from that channel's σ_t, and
    // weight all three channels by the balance-heuristic mixture PDF.
    // Keeps every RGB channel alive together with strictly bounded variance
    // and exact energy conservation when σ_a = 0.
    for step in 0..MAX_WALK_STEPS {
        let (sigma_s, sigma_t, walk_g) = if use_similarity && step >= SIMILARITY_SWITCH_STEP {
            (sigma_s_iso, sigma_t_iso, 0.0)
        } else {
            (sigma_s_raw, sigma_t_raw, medium.g)
        };
        let walk_ray = Ray::new(p, d);
        let Some(exit_hit) = scene.intersect_from(&walk_ray, WALK_EPS, MAX_DISTANCE) else {
            return SubsurfaceWalkOutcome::Absorbed;
        };
        let t_exit = exit_hit.distance;

        let mut p_ch = [0.0; 3];
        let mut w_sum = 0.0;
        for c in 0..3 {
            if sigma_t[c] > 0.0 && weight[c] > 0.0 {
                w_sum += weight[c];
            }
        }
        let t_sample = if w_sum > 1e-30 {
            for c in 0..3 {
                if sigma_t[c] > 0.0 && weight[c] > 0.0 {
                    p_ch[c] = weight[c] / w_sum;
                }
            }
            let u_ch = rng.next_f64();
            let ch = if u_ch < p_ch[0] {
                0
            } else if u_ch < p_ch[0] + p_ch[1] {
                1
            } else if p_ch[2] > 0.0 {
                2
            } else if p_ch[1] > 0.0 {
                1
            } else {
                0
            };
            -float::ln((1.0 - rng.next_f64()).max(1e-15)) / sigma_t[ch]
        } else {
            f64::INFINITY
        };

        if t_sample < t_exit {
            p += d * t_sample;
            let mut tr = [0.0; 3];
            let mut pdf = 0.0;
            for c in 0..3 {
                tr[c] = float::exp(-sigma_t[c] * t_sample);
                pdf += p_ch[c] * sigma_t[c] * tr[c];
            }
            if pdf <= 1e-30 {
                *weight = [0.0; 3];
                return SubsurfaceWalkOutcome::Absorbed;
            }
            for c in 0..3 {
                weight[c] *= sigma_s[c] * tr[c] / pdf;
            }
            d = hg_sample(walk_g, d, rng);
            let max_w = weight[0].max(weight[1]).max(weight[2]);
            if max_w <= 1e-12 {
                *weight = [0.0; 3];
                return SubsurfaceWalkOutcome::Absorbed;
            }
            // Unbiased Russian roulette only when the medium absorbs.
            if has_absorption && step >= 12 && (max_w < 0.95 || step >= 64) {
                let keep = max_w.min(0.95);
                if keep <= 0.0 || rng.next_f64() >= keep {
                    *weight = [0.0; 3];
                    return SubsurfaceWalkOutcome::Absorbed;
                }
                for w in weight.iter_mut() {
                    *w /= keep;
                }
            }
        } else {
            // Ray reaches the mesh boundary: divide channel transmittance by
            // the spectral MIS survival probability.
            if w_sum > 1e-30 {
                let mut tr = [0.0; 3];
                let mut surv_pdf = 0.0;
                for c in 0..3 {
                    tr[c] = float::exp(-sigma_t[c] * t_exit);
                    surv_pdf += p_ch[c] * tr[c];
                }
                if surv_pdf <= 1e-30 {
                    *weight = [0.0; 3];
                    return SubsurfaceWalkOutcome::Absorbed;
                }
                for c in 0..3 {
                    weight[c] *= tr[c] / surv_pdf;
                }
            }
            let exit_origin = exit_hit.point - exit_hit.geo_normal * EPSILON;
            if index_matched {
                return SubsurfaceWalkOutcome::Continue {
                    ray: Ray::new(exit_origin, d),
                    prev_bsdf_pdf: 0.0,
                    prev_specular: true,
                };
            }
            // Dielectric internal reflection vs diffuse exit (Chiang et al. 2016).
            let n_in = exit_hit.normal;
            let cos_i = n_in.dot(-d).clamp(0.0, 1.0);
            let f_int = fresnel_dielectric_exact(cos_i, medium.ior, 1.0);
            if rng.next_f64() < f_int {
                if let Some(refl) = (n_in * (2.0 * cos_i) + d).normalize() {
                    p = exit_hit.point + exit_hit.geo_normal * WALK_EPS;
                    d = refl;
                    continue;
                }
                return SubsurfaceWalkOutcome::Absorbed;
            }
            let n_out = -exit_hit.normal;
            let (t_out, b_out) = basis(n_out);
            let exit_bsdf = Bsdf::Lambert { albedo: [1.0; 3] };
            let analytic = direct_analytic(
                scene,
                &exit_bsdf,
                None,
                exit_hit.point,
                exit_origin,
                n_out,
                t_out,
                b_out,
                n_out,
                hero,
            );
            let area = direct_area(
                scene,
                &exit_bsdf,
                None,
                exit_origin,
                n_out,
                t_out,
                b_out,
                n_out,
                p_select,
                strategy,
                hero,
                rng,
            );
            for c in 0..3 {
                total[c] += weight[c] * (analytic[c] + area[c]);
            }
            let exit_dir = cosine_direction(n_out, rng);
            let cos_out = n_out.dot(exit_dir).max(0.0);
            if cos_out <= 0.0 {
                return SubsurfaceWalkOutcome::Absorbed;
            }
            return SubsurfaceWalkOutcome::Continue {
                ray: Ray::new(exit_origin, exit_dir),
                prev_bsdf_pdf: cos_out / PI,
                prev_specular: false,
            };
        }
    }

    SubsurfaceWalkOutcome::Absorbed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subsurface::albedo_from_single_scatter;
    use crate::trace::integrator::trace_radiance;
    use crate::trace::scene::TraceScene;
    use crate::Mesh;
    use simbiguity_math::Mat4;

    /// Builds a wide horizontal slab centred at `y = 0` with the given `thickness`
    /// and subsurface BSDF, surrounded by `sky`.
    fn slab_scene(
        thickness: f64,
        sigma_s: [f64; 3],
        sigma_a: [f64; 3],
        g: f64,
        ior: f64,
        sky: [f64; 3],
    ) -> TraceScene {
        let mut scene = crate::Scene::new();
        let mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(400.0, thickness, 400.0)));
        scene.add_node(
            mesh,
            Mat4::IDENTITY,
            crate::Material::pbr([0.8, 0.8, 0.8], 0.1, 0.0),
        );
        let mut ts = TraceScene::from_scene(&scene);
        ts.sky = sky;
        ts.materials[0] = TraceMaterial {
            bsdf: Bsdf::Subsurface {
                sigma_s,
                sigma_a,
                g,
                ior,
                roughness: 0.0,
            },
            emission: [0.0; 3],
            measured: None,
        };
        ts
    }

    /// A non-absorbing slab (`σ_a = 0`) illuminated inside a unit furnace must
    /// conserve 100% of incident energy: reflected + transmitted = 1.0 ± 0.01
    /// across all three RGB channels simultaneously (testing Woodcock tracking
    /// with distinct per-channel `σ_s` values as well as dielectric entry/exit).
    #[test]
    fn non_absorbing_slab_conserves_energy() {
        let thickness = 0.10;
        // Distinct per-channel σ_s exercises RGB Woodcock null-scattering.
        let sigma_s = [40.0, 60.0, 25.0];
        let sigma_a = [0.0, 0.0, 0.0];
        let g = 0.65;

        for ior in [1.0, 1.4] {
            let ts = slab_scene(thickness, sigma_s, sigma_a, g, ior, [1.0; 3]);
            let mut rng = Rng::new(0x555_E4E2_6701 + (ior * 100.0) as u64);
            let samples = 4000;
            let mut sum = [0.0; 3];
            let ray = Ray::new(Vec3::new(0.37, 1.0, 0.19), Vec3::new(0.0, -1.0, 0.0));
            for _ in 0..samples {
                let rad = trace_radiance(&ts, ray, 8, &mut rng);
                for c in 0..3 {
                    sum[c] += rad[c];
                }
            }
            for (c, s) in sum.iter().enumerate() {
                let mean = s / samples as f64;
                assert!(
                    (mean - 1.0).abs() <= 0.01,
                    "ior={ior} ch={c}: expected 1.0 ± 0.01, got {mean:.5}"
                );
            }
        }
    }

    /// The semi-infinite diffuse surface albedo measured by the volumetric
    /// random walk at single-scattering albedo `α = 0.9` (isotropic, index-matched)
    /// must agree with the Christensen & Burley (2015) / van de Hulst (1980)
    /// analytical fit within 2% relative error.
    #[test]
    fn semi_infinite_albedo_matches_christensen_burley() {
        let alpha = 0.9;
        let sigma_t = 10.0;
        let sigma_s = [alpha * sigma_t; 3];
        let sigma_a = [(1.0 - alpha) * sigma_t; 3];
        // Thick enough (`τ = 400`) that transmission through the bottom is negligible,
        // while `EPSILON * sigma_t = 1e-3` keeps surface-offset bias < 0.1%.
        let ts = slab_scene(40.0, sigma_s, sigma_a, 0.0, 1.0, [1.0; 3]);
        let mut rng = Rng::new(0xCB_2015_A1BE_D001);
        let samples = 20_000;
        let mut sum = 0.0;
        let top_y = 20.0;
        for _ in 0..samples {
            // Cosine-weighted diffuse incident direction onto the top face (`n = +Y`),
            // aimed off the cuboid's `x + z = 0` triangle diagonal.
            let incident = cosine_direction(Vec3::Y, &mut rng);
            let origin = Vec3::new(0.37, top_y, 0.19) + incident * 0.5;
            let ray = Ray::new(origin, -incident);
            let rad = trace_radiance(&ts, ray, 4, &mut rng);
            sum += rad[0];
        }
        let measured = sum / samples as f64;
        let expected = albedo_from_single_scatter(alpha);
        let rel_err = (measured - expected).abs() / expected;
        assert!(
            rel_err <= 0.02,
            "semi-infinite albedo at α={alpha}: measured={measured:.5}, fit={expected:.5}, rel_err={:.3}%",
            rel_err * 100.0
        );
    }

    /// A highly forward-peaked measured porcelain slab (`g = 0.967`,
    /// Fernández-Oliveras et al. 2013 Table 4) must converge cleanly to the
    /// Christensen–Burley / van de Hulst diffuse albedo without collapsing to
    /// black or exploding under Russian roulette.
    #[test]
    fn high_anisotropy_porcelain_walk_converges_without_rr_collapse() {
        let mfp = [0.00508, 0.00386, 0.00210];
        let alpha_p = [0.97748, 0.96475, 0.93417];
        let g = 0.967;
        let (sigma_s, sigma_a) = crate::subsurface::coefficients_from_mfp_albedo(mfp, alpha_p, g);
        // Thick slab (2 m) under unit furnace sky with index-matched boundary so
        // the exact analytical reflectance is `albedo_from_single_scatter(alpha_p)`.
        let ts = slab_scene(2.0, sigma_s, sigma_a, g, 1.0, [1.0; 3]);
        let mut rng = Rng::new(0xF02C_E1A1_0967);
        let samples = 4000;
        let mut sum = [0.0; 3];
        let mut non_zero = 0usize;
        for _ in 0..samples {
            let incident = cosine_direction(Vec3::Y, &mut rng);
            let origin = Vec3::new(0.37, 1.0, 0.19) + incident * 0.5;
            let ray = Ray::new(origin, -incident);
            let rad = trace_radiance(&ts, ray, 4, &mut rng);
            if rad[0] > 0.0 {
                non_zero += 1;
            }
            for c in 0..3 {
                sum[c] += rad[c];
            }
        }
        // Without the similarity transition and RR guard, >99% of rays die black.
        let survival_frac = non_zero as f64 / samples as f64;
        assert!(
            survival_frac > 0.45,
            "porcelain walk collapsed under RR: survival_frac={survival_frac:.3}"
        );
        for c in 0..3 {
            let measured = sum[c] / samples as f64;
            let expected = albedo_from_single_scatter(alpha_p[c]);
            let rel_err = (measured - expected).abs() / expected;
            assert!(
                rel_err <= 0.05,
                "porcelain ch={c}: measured={measured:.4}, expected={expected:.4}, rel_err={:.2}%",
                rel_err * 100.0
            );
        }
    }
}
