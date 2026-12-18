//! Deterministic local hemisphere ambient occlusion (`gtao.frag` parity),
//! Lagarde specular occlusion (`ssr.frag`), and thin-surface back-hemisphere
//! irradiance helpers for [`super::indirect`].

use simbiguity_geometry::Ray;
use simbiguity_math::{float, Vec3};
use simbiguity_render::pathtrace::{basis, TraceHit};
use simbiguity_render::probes::EPSILON;
use simbiguity_render::scene::Scene;
use simbiguity_render::TraceScene;

/// Cosine-weighted local hemisphere ambient occlusion matching `gtao.frag`'s
/// `ao_radius` and smooth distance falloff (`fade^2`), evaluated deterministically
/// via 8 Fibonacci-spiral hemisphere rays.
pub(super) fn sample_screen_ao(
    trace_scene: &TraceScene,
    origin: Vec3,
    n: Vec3,
    radius: f64,
) -> f64 {
    if radius <= 1e-4 {
        return 1.0;
    }
    let (tx, ty) = basis(n);
    let h = float::sin(origin.x * 12.9898 + origin.y * 78.233 + origin.z * 37.719) * 43_758.545_3;
    let phase = (h - float::floor(h)) * 2.0 * core::f64::consts::PI;
    const SAMPLES: usize = 8;
    const GOLDEN_ANGLE: f64 = 2.399_963_229_728_653;
    let mut vis = 0.0;
    for i in 0..SAMPLES {
        let u = (i as f64 + 0.5) / SAMPLES as f64;
        let r = float::sqrt(u);
        let phi = phase + (i as f64) * GOLDEN_ANGLE;
        let (sp, cp) = float::sin_cos(phi);
        let z = float::sqrt((1.0 - u).max(0.0));
        let dir = (tx * (r * cp) + ty * (r * sp) + n * z)
            .normalize()
            .unwrap_or(n);
        let ray = Ray::new(origin, dir);
        if let Some(h_hit) = trace_scene.intersect(&ray, radius) {
            let fade = ((h_hit.distance / radius) * 2.0 - 1.0).clamp(0.0, 1.0);
            vis += fade * fade;
        } else {
            vis += 1.0;
        }
    }
    (vis / SAMPLES as f64).clamp(0.0, 1.0)
}

/// Lagarde specular occlusion from `(nv, ao, roughness)`, matching `ssr.frag`.
pub(super) fn specular_occlusion(nv: f64, ao: f64, roughness: f64) -> f64 {
    let exp = float::powf(2.0, -16.0 * roughness - 1.0);
    (float::powf((nv + ao).max(1e-4), exp) - 1.0 + ao).clamp(0.0, 1.0)
}

/// Evaluates back-hemisphere indirect diffuse irradiance scaled by local
/// back-side ambient occlusion for thin-sheet translucent materials (`td > 0`).
pub(super) fn sample_back_irradiance(
    scene: &Scene,
    trace_scene: &TraceScene,
    hit: &TraceHit,
    irrad: [f64; 3],
    ao_enabled: bool,
    front_ao: f64,
) -> ([f64; 3], f64) {
    let n = hit.normal;
    let back_ao = if ao_enabled {
        sample_screen_ao(
            trace_scene,
            hit.point - hit.geo_normal * (EPSILON * 2.0),
            -n,
            scene.screen_gi.ao_radius,
        )
    } else {
        front_ao
    };
    let back_irrad = if let Some(baked) = &scene.baked_light {
        baked.sample_volume(hit.point, -n)
    } else if let Some(ibl) = &scene.sky_ibl {
        if ibl.outdoor || scene.probes.is_none() {
            ibl.sh.irradiance(-n)
        } else {
            scene
                .probes
                .as_ref()
                .map_or(irrad, |p| p.irradiance_or(scene.ambient_lux, hit.point, -n))
        }
    } else if let Some(probes) = &scene.probes {
        probes.irradiance_or(scene.ambient_lux, hit.point, -n)
    } else {
        irrad
    };
    (back_irrad, back_ao)
}
