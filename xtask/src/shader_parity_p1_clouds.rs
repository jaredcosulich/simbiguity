//! Exact `f64` Rust reference emitters for `clouds.frag` and `cloud_shadow.frag`
//! (all 4 `CloudType` height gradients, 3D Perlin-Worley sampling, multiple
//! scattering octaves, Earth curvature, and projected ground shadow transmittance).

use std::fmt::Write as _;

use simbiguity_math::{float, Vec3};
use simbiguity_render::clouds::{
    cloud_transmittance, intersect_slab, multiple_scatter_octaves, sun_shadow_at, CloudLayer,
    CloudNoiseVolume, CloudType, MACRO_SCALE_M, MULTIPLE_SCATTER_OCTAVES,
};

use crate::shader_parity_json::{
    write_arr4_f32_slice, write_f64_slice, write_u8_slice, write_vec3,
};
use crate::shader_parity_p1::{ign_noise, smoothstep};
use crate::shader_parity_p1_vol::ray_inv_view_proj;

fn remap_clamped(v: f64, lo: f64, hi: f64) -> f64 {
    ((v - lo) / (hi - lo).max(1e-4)).clamp(0.0, 1.0)
}

/// Evaluates `clouds.frag`'s `cloud_density` using `CloudType::height_gradient`
/// and `CloudNoiseVolume::sample`.
pub(crate) fn eval_gpu_cloud_density(
    layer: &CloudLayer,
    vol: &CloudNoiseVolume,
    p: Vec3,
    eye: Vec3,
    detailed: bool,
    with_curvature: bool,
) -> f64 {
    let cover = layer.cover.clamp(0.0, 1.0);
    if cover <= 0.0 || layer.top_m <= layer.base_m {
        return 0.0;
    }
    let alt = if with_curvature {
        let dx = p.x - eye.x;
        let dz = p.z - eye.z;
        p.y - (dx * dx + dz * dz) / 1.274_2e7
    } else {
        p.y
    };
    let h = (alt - layer.base_m) / (layer.top_m - layer.base_m);
    if h <= 0.0 || h >= 1.0 {
        return 0.0;
    }
    let grad = layer.kind.height_gradient(h);
    if grad <= 0.0 {
        return 0.0;
    }
    let u = (p.x - layer.wind[0] * layer.time_s) / MACRO_SCALE_M;
    let v = h * 0.45;
    let w = (p.z - layer.wind[1] * layer.time_s) / MACRO_SCALE_M;
    let cov_n = vol.sample(u, 0.5, w);
    let thr = 1.0 - cover;
    let coverage = remap_clamped(cov_n, thr - 0.02 * cover, (thr + 0.30).min(1.0));
    if coverage <= 0.0 {
        return 0.0;
    }
    let shape = vol.sample(u * 1.6 + 0.13, v, w * 1.6 + 0.29);
    let billow_s = 0.28 * (1.0 - 0.65 * cover);
    let billowed = remap_clamped(coverage * grad, (1.0 - shape) * billow_s, 1.0);
    if billowed <= 0.0 || !detailed {
        return billowed;
    }
    let detail = vol.sample(u * 3.5 + 0.17, v * 3.5 + 0.31, w * 3.5 + 0.53);
    let erode_s = 0.18 * (1.0 - 0.75 * cover);
    remap_clamped(billowed, detail * erode_s, 1.0)
}

/// Evaluates `clouds.frag`'s 20-step march calling `clouds.rs` formulas directly.
pub(crate) fn eval_clouds_frag_pixel(
    layer: &CloudLayer,
    vol: &CloudNoiseVolume,
    eye: Vec3,
    dir: Vec3,
    exposure: f64,
) -> [f64; 4] {
    let Some((enter, exit)) = intersect_slab(eye, dir, layer.base_m, layer.top_m + 250.0, 42_000.0)
    else {
        return [0.0, 0.0, 0.0, 1.0];
    };
    let sun = layer.sun_direction.normalize().unwrap_or(Vec3::Y);
    let sun_vis = smoothstep(-0.08, 0.04, sun.y);
    let cos_t = sun.dot(dir);
    let jitter = ign_noise(0.5, 0.5);
    let max_span = if enter < 200.0 { 10_000.0 } else { 28_000.0 };
    let t_end = exit.min(enter + max_span);
    let dt = (t_end - enter) / 20.0;
    let thickness = (layer.top_m - layer.base_m).max(100.0);
    let light_step = (thickness * 0.26).max(60.0);
    let sigma_scale = layer.extinction;
    let cover = layer.cover.clamp(0.0, 1.0);

    let mut in_scatter = [0.0; 3];
    let mut trans = 1.0;
    let mut w_dist = 0.0;
    let mut w_sum = 0.0;
    for i in 0..20 {
        if trans < 0.01 {
            break;
        }
        let t = enter + (i as f64 + jitter) * dt;
        let p = eye + dir * t;
        let rho = eval_gpu_cloud_density(layer, vol, p, eye, true, true);
        if rho <= 1e-4 {
            continue;
        }
        let st = sigma_scale * rho;
        let mut tau_sun = 0.0;
        for j in 0..3 {
            let lp = p + sun * ((j as f64 + 0.5) * light_step);
            if lp.y > layer.top_m + 250.0 || lp.y < layer.base_m - 50.0 {
                break;
            }
            tau_sun +=
                sigma_scale * eval_gpu_cloud_density(layer, vol, lp, eye, false, true) * light_step;
        }
        let ms = multiple_scatter_octaves(tau_sun, cos_t, MULTIPLE_SCATTER_OCTAVES);
        let powder = 1.0 - 0.32 * float::exp(-2.0 * tau_sun);
        let light_term = ms * (0.45 + 0.55 * powder);
        let dx = p.x - eye.x;
        let dz = p.z - eye.z;
        let alt = p.y - (dx * dx + dz * dz) / 1.274_2e7;
        let h = ((alt - layer.base_m) / thickness).clamp(0.0, 1.0);
        let mut base_dark = 0.28 + (0.14 - 0.28) * cover;
        if matches!(layer.kind, CloudType::Cumulonimbus) {
            base_dark *= 0.60;
        }
        let h_pow = float::powf(h, 0.72);
        let amb_h = base_dark + (1.15 - base_dark) * h_pow;
        let low_sun = smoothstep(0.28, -0.02, sun.y) * sun_vis;

        let step_t = cloud_transmittance(st, dt);
        let integ = (1.0 - step_t) / st.max(1e-6);
        for (k, acc) in in_scatter.iter_mut().enumerate() {
            let sc = f64::from(layer.sun_color[k]);
            let kc = f64::from(layer.sky_color[k]);
            let direct = sc * (layer.sun_lux * sun_vis * light_term * 3.4);
            let sky_amb = amb_h * (0.70 + 0.30 * kc) * layer.sky_nits;
            let sunset =
                sc * (layer.sun_lux * 0.085 * low_sun * (1.0 - h) * float::exp(-tau_sun * 0.20));
            *acc += trans * st * (direct + sky_amb + sunset) * integ;
        }
        w_dist += t * (trans * (1.0 - step_t));
        w_sum += trans * (1.0 - step_t);
        trans *= step_t;
    }
    if w_sum > 1e-5 {
        let aerial = float::exp(-(w_dist / w_sum) / 32_000.0);
        let haze_base = [0.85, 0.90, 0.97];
        for k in 0..3 {
            let haze = (f64::from(layer.sky_color[k]) * 0.45 + haze_base[k] * 0.55)
                * layer.sky_nits
                * (1.0 - 0.55 * cover);
            in_scatter[k] = haze * (1.0 - trans) * (1.0 - aerial) + in_scatter[k] * aerial;
        }
    }
    [
        in_scatter[0] * exposure,
        in_scatter[1] * exposure,
        in_scatter[2] * exposure,
        trans,
    ]
}

/// Evaluates `cloud_shadow.frag`'s 6-step vertical/slanted ground shadow grid.
pub(crate) fn eval_cloud_shadow_grid(
    layer: &CloudLayer,
    vol: &CloudNoiseVolume,
    grid: usize,
    span: f64,
) -> Vec<f64> {
    let mut sun_clamped = layer.sun_direction.normalize().unwrap_or(Vec3::Y);
    if sun_clamped.y < 0.2 {
        sun_clamped = Vec3::new(sun_clamped.x, 0.2, sun_clamped.z)
            .normalize()
            .unwrap_or(Vec3::Y);
    }
    let t0 = layer.base_m / sun_clamped.y;
    let t1 = layer.top_m / sun_clamped.y;
    let dt = (t1 - t0) / 6.0;
    let mut out = Vec::with_capacity(grid * grid);
    for py in 0..grid {
        for px in 0..grid {
            let u = (px as f64 + 0.5) / grid as f64;
            let v = (py as f64 + 0.5) / grid as f64;
            let origin = Vec3::new((u - 0.5) * span, 0.0, (v - 0.5) * span);
            let mut tau = 0.0;
            for s in 0..6 {
                let p = origin + sun_clamped * (t0 + (s as f64 + 0.5) * dt);
                tau += layer.extinction
                    * eval_gpu_cloud_density(layer, vol, p, Vec3::ZERO, false, false)
                    * dt;
            }
            out.push(0.12 + 0.88 * cloud_transmittance(tau, 1.0));
        }
    }
    out
}

/// Appends `"cloudShadow":{...}` covering cumulus 4x4 shadow grid and uniform overcast check.
pub(crate) fn write_cloud_shadow_section(out: &mut String, vol: &CloudNoiseVolume) {
    let grid = 4usize;
    let span = 4000.0;
    let sh_layer = CloudLayer {
        base_m: 1000.0,
        top_m: 2200.0,
        cover: 0.82,
        kind: CloudType::Cumulus,
        wind: [5.0, 3.0],
        time_s: 40.0,
        extinction: 0.0025,
        sun_direction: Vec3::new(0.4, 0.12, -0.908_625_335)
            .normalize()
            .expect("unit"),
        ..CloudLayer::clear()
    };
    let sh_expected = eval_cloud_shadow_grid(&sh_layer, vol, grid, span);

    let uniform_vol = CloudNoiseVolume {
        size: 4,
        data: vec![255u8; 64],
    };
    let ov_layer = CloudLayer {
        base_m: 1000.0,
        top_m: 2000.0,
        cover: 1.0,
        kind: CloudType::Stratus,
        extinction: 0.0015,
        sun_direction: Vec3::new(0.0, 1.0, 0.0),
        ..CloudLayer::clear()
    };
    let ov_gpu_expected = eval_cloud_shadow_grid(&ov_layer, &uniform_vol, 1, 1.0)[0];
    let ov_cpu_shadow = 0.12 + 0.88 * sun_shadow_at(&ov_layer, &uniform_vol, Vec3::ZERO);
    debug_assert!((ov_gpu_expected - ov_cpu_shadow).abs() < 0.02);

    let _ = write!(
        out,
        ",\"cloudShadow\":{{\"size\":{grid},\"span\":{span},\"cumulusUniforms\":"
    );
    write_arr4_f32_slice(out, &sh_layer.uniforms());
    out.push_str(",\"cumulusExpected\":");
    write_f64_slice(out, &sh_expected);
    out.push_str(",\"overcastUniforms\":");
    write_arr4_f32_slice(out, &ov_layer.uniforms());
    let _ = write!(out, ",\"overcastExpected\":{ov_gpu_expected}}}");
}

/// Appends `"clouds":{...}` and `"cloudShadow":{...}` covering all 4 `CloudType`
/// height gradients, 3D Perlin-Worley sampling, multiple scattering, and ground shadow.
pub(crate) fn write_clouds_section(out: &mut String) {
    let vol = CloudNoiseVolume::generate(42, 16);
    let eye = Vec3::new(150.0, 50.0, -80.0);
    let dir = Vec3::new(0.22, 0.95, -0.221_585_198)
        .normalize()
        .expect("unit");
    let inv_vp = ray_inv_view_proj(eye, dir, 5000.0);
    let exposure = 1e-4;
    let kinds = [
        ("stratus", CloudType::Stratus),
        ("stratocumulus", CloudType::Stratocumulus),
        ("cumulus", CloudType::Cumulus),
        ("cumulonimbus", CloudType::Cumulonimbus),
    ];

    let _ = write!(out, ",\"clouds\":{{\"volSize\":{},\"volData\":", vol.size);
    write_u8_slice(out, &vol.data);
    out.push_str(",\"eye\":");
    write_vec3(out, eye);
    out.push_str(",\"invViewProj\":");
    write_f64_slice(out, &inv_vp.m);
    let _ = write!(out, ",\"exposure\":{exposure},\"cases\":[");
    for (i, (name, kind)) in kinds.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let layer = CloudLayer {
            base_m: 1200.0,
            top_m: 2600.0,
            cover: 0.78,
            kind: *kind,
            wind: [8.0, -4.0],
            time_s: 25.0,
            extinction: 0.004,
            sun_direction: Vec3::new(0.35, 0.55, -0.758_287_544)
                .normalize()
                .expect("unit"),
            sun_color: [1.0, 0.96, 0.88],
            sun_lux: 80_000.0,
            sky_color: [0.32, 0.56, 0.98],
            sky_nits: 3600.0,
            ..CloudLayer::clear()
        };
        let expected = eval_clouds_frag_pixel(&layer, &vol, eye, dir, exposure);
        let _ = write!(out, "{{\"name\":\"{name}\",\"uniforms\":");
        write_arr4_f32_slice(out, &layer.uniforms());
        let _ = write!(
            out,
            ",\"expected\":[{},{},{},{}]}}",
            expected[0], expected[1], expected[2], expected[3]
        );
    }
    out.push_str("]}");

    write_cloud_shadow_section(out, &vol);
}
