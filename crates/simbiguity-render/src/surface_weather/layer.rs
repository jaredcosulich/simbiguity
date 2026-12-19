//! Unified surface weather layer evaluation (dust/grime, porosity-dependent
//! wetness, standing puddles, and up-facing snow) plus renderer [`Material`]
//! and [`crate::trace::TraceScene`] adapters.

use simbiguity_math::{Mat4, Vec3};

use crate::brdf::MIN_ROUGHNESS;
use crate::mesh::Mesh;
use crate::scene::Material;

use super::{
    puddle_coverage, puddle_hollow_height, puddle_ripple_normal, smoothstep, snow_slope_retention,
    wet_albedo, MaterialWeather, SurfaceWeather, PUDDLE_FULL_UP, PUDDLE_MIN_UP, PUDDLE_ROUGHNESS,
    WATER_IOR,
};

/// Resulting PBR surface parameters after applying the unified surface weather layer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeatheredSurface {
    /// Final linear RGB albedo.
    pub albedo: [f64; 3],
    /// Final perceptual roughness (`0..=1`).
    pub roughness: f64,
    /// Final metalness (`0..=1`).
    pub metallic: f64,
    /// Final index of refraction.
    pub ior: f64,
    /// Final clearcoat strength (`0..=1`).
    pub clearcoat: f64,
    /// Final clearcoat perceptual roughness (`0..=1`).
    pub clearcoat_roughness: f64,
    /// Final world-space shading normal.
    pub normal: Vec3,
    /// Applied snow coverage (`0..=1`; strictly `0.0` on walls and overhangs).
    pub snow_coverage: f64,
    /// Applied standing-water puddle mask (`0..=1`).
    pub puddle_mask: f64,
    /// Effective wetness including capillary puddle rim (`0..=1`).
    pub wetness: f64,
}

fn apply_dust_and_grime(
    s: &mut WeatheredSurface,
    n_geom: Vec3,
    ao: f64,
    wet: f64,
    exp_f: f64,
    dust_level: f64,
) {
    if dust_level <= 0.0 {
        return;
    }
    let crevice = SurfaceWeather::clamp_unit(1.0 - SurfaceWeather::clamp_unit(ao));
    let wash = 1.0 - 0.85 * wet * exp_f;
    let ledge = SurfaceWeather::clamp_unit(n_geom.y) * 0.55;
    let dust_mask =
        SurfaceWeather::clamp_range(dust_level * (ledge * wash + crevice * 0.75), 0.0, 0.72);
    let grime_mask = SurfaceWeather::clamp_range(dust_level * crevice * 0.85, 0.0, 0.65);
    let dust_col = [0.36, 0.33, 0.28];
    let grime_col = [0.10, 0.095, 0.085];
    for c in 0..3 {
        s.albedo[c] += (dust_col[c] - s.albedo[c]) * dust_mask;
        s.albedo[c] += (grime_col[c] - s.albedo[c]) * grime_mask;
    }
    let cover = dust_mask.max(grime_mask);
    s.roughness += (0.94 - s.roughness) * cover;
    s.metallic *= 1.0 - cover;
}

fn apply_snow_layer(s: &mut WeatheredSurface, n_geom: Vec3, exp_f: f64, weather: &SurfaceWeather) {
    let snow_up = snow_slope_retention(n_geom);
    let snow_cov = SurfaceWeather::clamp_unit(weather.snow_accumulation * exp_f * snow_up);
    s.snow_coverage = snow_cov;
    if snow_cov <= 0.0 {
        return;
    }
    let s_alb = SurfaceWeather::clamp_range(weather.snow_albedo, 0.50, 0.95);
    let snow_col = [s_alb * 0.96, s_alb * 0.99, (s_alb * 1.03).min(0.97)];
    let snow_rough = 0.68 + (0.84 - 0.68) * SurfaceWeather::clamp_unit((s_alb - 0.50) / 0.35);
    for (dst, &src) in s.albedo.iter_mut().zip(&snow_col) {
        *dst += (src - *dst) * snow_cov;
    }
    s.roughness += (snow_rough - s.roughness) * snow_cov;
    s.metallic *= 1.0 - snow_cov;
    s.ior += (1.309 - s.ior) * snow_cov;
    s.clearcoat *= 1.0 - snow_cov;
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn evaluate_surface_weather_core(
    base_albedo: [f64; 3],
    base_roughness: f64,
    base_metallic: f64,
    base_ior: f64,
    base_clearcoat: f64,
    base_clearcoat_roughness: f64,
    geom_normal: Vec3,
    shading_normal: Vec3,
    height: f64,
    ao: f64,
    weather: &SurfaceWeather,
    mat: &MaterialWeather,
) -> WeatheredSurface {
    let mut out = WeatheredSurface {
        albedo: [
            SurfaceWeather::clamp_unit(base_albedo[0]),
            SurfaceWeather::clamp_unit(base_albedo[1]),
            SurfaceWeather::clamp_unit(base_albedo[2]),
        ],
        roughness: SurfaceWeather::clamp_range(base_roughness, MIN_ROUGHNESS, 1.0),
        metallic: SurfaceWeather::clamp_unit(base_metallic),
        ior: base_ior.max(1.0),
        clearcoat: SurfaceWeather::clamp_unit(base_clearcoat),
        clearcoat_roughness: SurfaceWeather::clamp_range(
            base_clearcoat_roughness,
            MIN_ROUGHNESS,
            1.0,
        ),
        normal: shading_normal.normalize().unwrap_or(Vec3::Y),
        snow_coverage: 0.0,
        puddle_mask: 0.0,
        wetness: 0.0,
    };
    if !weather.is_active() || !mat.is_active() {
        return out;
    }

    let n_geom = geom_normal.normalize().unwrap_or(Vec3::ZERO);
    let exp_f = SurfaceWeather::clamp_unit(f64::from(mat.exposure));
    let porosity = SurfaceWeather::clamp_unit(f64::from(mat.porosity));
    let mut wet = weather.effective_wetness(mat);
    let puddle_level =
        SurfaceWeather::clamp_unit(weather.puddle_level * f64::from(mat.puddle_capacity) * exp_f);
    let dust_level = SurfaceWeather::clamp_unit(weather.dust * f64::from(mat.dust_retention));

    // 1. Dust and crevice grime by exposure and ambient occlusion.
    apply_dust_and_grime(&mut out, n_geom, ao, wet, exp_f, dust_level);

    // 2. Standing water puddles in height-map hollows + capillary rim darkening.
    let puddle_mask = puddle_coverage(n_geom, puddle_level, height, mat.full_puddle_sheet);
    if puddle_level > 0.0 && !mat.full_puddle_sheet {
        let up_mask = smoothstep(PUDDLE_MIN_UP, PUDDLE_FULL_UP, n_geom.y);
        let rim = up_mask
            * smoothstep(
                -0.16,
                0.02,
                puddle_level - SurfaceWeather::clamp_unit(height),
            );
        wet = wet.max(rim);
    }
    wet = wet.max(puddle_mask);
    out.puddle_mask = puddle_mask;
    out.wetness = wet;

    // 3. Porosity-dependent wetness darkening + thin glossy water film.
    if wet > 0.0 {
        out.albedo = wet_albedo(out.albedo, wet, porosity, out.metallic);
        let target_r = out.roughness.min(0.10);
        out.roughness += (target_r - out.roughness) * (wet * 0.85);
        let film_coat = 0.55 * wet * (1.0 - out.metallic) * (1.0 - puddle_mask);
        if film_coat > out.clearcoat {
            out.clearcoat = film_coat;
            out.clearcoat_roughness = out.clearcoat_roughness.min(0.08);
        }
    }

    if puddle_mask > 0.0 {
        let absorb = 1.0 - 0.32 * puddle_mask;
        for c in &mut out.albedo {
            *c *= absorb;
        }
        out.roughness += (PUDDLE_ROUGHNESS - out.roughness) * puddle_mask;
        out.metallic *= 1.0 - puddle_mask;
        out.ior += (WATER_IOR - out.ior) * puddle_mask;
        out.clearcoat *= 1.0 - puddle_mask;
    }

    // 4. Snow settling strictly on upward-facing surfaces (never walls/undersides).
    apply_snow_layer(&mut out, n_geom, exp_f, weather);
    out
}

/// Evaluates the unified surface weather layer on one surface point, matching
/// `site/js/shaders/pbr.frag` and `site/js/shaders/wgsl/pbr.wgsl` line for
/// line.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub fn evaluate_surface_weather(
    base_albedo: [f64; 3],
    base_roughness: f64,
    base_metallic: f64,
    base_ior: f64,
    base_clearcoat: f64,
    base_clearcoat_roughness: f64,
    geom_normal: Vec3,
    shading_normal: Vec3,
    world_pos: Vec3,
    height: f64,
    ao: f64,
    weather: &SurfaceWeather,
    mat: &MaterialWeather,
) -> WeatheredSurface {
    let mut out = evaluate_surface_weather_core(
        base_albedo,
        base_roughness,
        base_metallic,
        base_ior,
        base_clearcoat,
        base_clearcoat_roughness,
        geom_normal,
        shading_normal,
        height,
        ao,
        weather,
        mat,
    );
    if out.puddle_mask > 0.0 {
        let exp_f = SurfaceWeather::clamp_unit(f64::from(mat.exposure));
        let ripple_n = puddle_ripple_normal(
            [world_pos.x, world_pos.z],
            weather.time_s,
            weather.active_rain_strength() * exp_f,
        );
        out.normal = (out.normal * (1.0 - out.puddle_mask) + ripple_n * out.puddle_mask)
            .normalize()
            .unwrap_or(Vec3::Y);
    }
    out
}

/// Applies `weather` to a renderer [`Material`] at geometric `normal`,
/// `world_pos`, `height`, and `ao` for CPU tracing parity with the GPU shader.
#[inline(never)]
pub fn apply_surface_weather_to_material(
    mut mat: Material,
    weather: &SurfaceWeather,
    normal: Vec3,
    world_pos: Vec3,
    height: f64,
    ao: f64,
) -> Material {
    let _ = world_pos;
    if !weather.is_active() || !mat.weather.is_active() {
        return mat;
    }
    let w = evaluate_surface_weather_core(
        mat.color.map(f64::from),
        f64::from(mat.roughness),
        f64::from(mat.metallic),
        f64::from(mat.ior),
        f64::from(mat.clearcoat),
        f64::from(mat.clearcoat_roughness),
        normal,
        normal,
        height,
        ao,
        weather,
        &mat.weather,
    );
    mat.color = w.albedo.map(|c| c as f32);
    mat.roughness = w.roughness as f32;
    mat.metallic = w.metallic as f32;
    mat.ior = w.ior as f32;
    mat.clearcoat = w.clearcoat as f32;
    mat.clearcoat_roughness = w.clearcoat_roughness as f32;
    if w.snow_coverage > 0.0 {
        mat.snow = [
            w.snow_coverage as f32,
            SurfaceWeather::clamp_range(weather.snow_albedo, 0.50, 0.95) as f32,
            SurfaceWeather::clamp_unit(weather.snow_glint) as f32,
            0.0,
        ];
    }
    mat
}

/// Applies scene surface weather to a [`crate::trace::TraceScene`] node using
/// its world-space bounding box to distinguish horizontal surfaces from walls.
#[inline(never)]
pub(crate) fn apply_node_surface_weather(
    mat: Material,
    mesh: &Mesh,
    transform: &Mat4,
    weather: &SurfaceWeather,
) -> Material {
    if !weather.is_active() || !mat.weather.is_active() {
        return mat;
    }
    let bounds = mesh.bounds().transformed(transform);
    let center = bounds.centre();
    let up_n = if mat.weather.full_puddle_sheet || mat.weather.puddle_capacity > 0.0 {
        Vec3::Y
    } else {
        let ext = bounds.max - bounds.min;
        if ext.y <= ext.x.min(ext.z) * 0.5 {
            Vec3::Y
        } else {
            Vec3::X
        }
    };
    let h = puddle_hollow_height([center.x, center.z]);
    apply_surface_weather_to_material(mat, weather, up_n, center, h, 1.0)
}
