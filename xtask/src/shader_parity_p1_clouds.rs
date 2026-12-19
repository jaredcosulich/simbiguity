//! Exact `f64` Rust reference emitters for `clouds.frag` and `cloud_shadow.frag`
//! (all 4 `CloudType` height gradients, 3D Perlin-Worley + 3D curl detail
//! sampling, Beer-powder relief, Wrenninge multiple scattering, silver-lining
//! rim, Earth curvature, adaptive ray march, and projected ground shadow).

use std::fmt::Write as _;

use simbiguity_math::{float, Vec3};
use simbiguity_render::clouds::{
    beer_powder, cloud_transmittance, height_gradient_continuous, intersect_slab,
    multiple_scatter_octaves, sun_shadow_at, CloudDetailVolume, CloudLayer, CloudNoiseVolume,
    CloudType, CLOUD_DETAIL_SEED, DETAIL_SCALE_M, MACRO_SCALE_M, MULTIPLE_SCATTER_OCTAVES,
    SHAPE_VERTICAL_SCALE_M,
};
use simbiguity_render::media::henyey_greenstein;

use crate::shader_parity_json::{
    write_arr4_f32_slice, write_f64_slice, write_u32_slice, write_u8_slice, write_vec3,
};
use crate::shader_parity_p1::{ign_noise, smoothstep};
use crate::shader_parity_p1_vol::ray_inv_view_proj;

fn remap_clamped(v: f64, lo: f64, hi: f64) -> f64 {
    ((v - lo) / (hi - lo).max(1e-4)).clamp(0.0, 1.0)
}

fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Evaluates `clouds.frag`'s two-level `cloud_density` using `CloudNoiseVolume`,
/// optional `CloudDetailVolume` (Worley erosion + 3D curl noise), updraft-width
/// dome coupling, and `height_gradient_continuous`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn eval_gpu_cloud_density(
    layer: &CloudLayer,
    vol: &CloudNoiseVolume,
    detail: Option<&CloudDetailVolume>,
    p: Vec3,
    eye: Vec3,
    detailed: bool,
    detail_lod: f64,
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
    let eff_thick = (layer.top_m - layer.base_m).max(100.0);
    let h = (alt - layer.base_m) / eff_thick;
    if h <= 0.0 || h >= 1.0 {
        return 0.0;
    }

    let drifted_x = p.x - layer.wind[0] * layer.time_s;
    let drifted_z = p.z - layer.wind[1] * layer.time_s;
    let u = drifted_x / MACRO_SCALE_M;
    let v_shape = (alt - layer.base_m) / SHAPE_VERTICAL_SCALE_M;
    let w = drifted_z / MACRO_SCALE_M;

    let wu = u * 0.31 - w * 0.19;
    let ww = u * 0.19 + w * 0.31;
    let wx = vol.sample(wu + 0.17, 0.18, ww + 0.53) - 0.5;
    let wz = vol.sample(wu + 0.58, 0.72, ww + 0.26) - 0.5;
    let cu = u + wx * 0.36;
    let cw = w + wz * 0.36;
    let cov_n = vol.sample(cu, 0.5, cw);

    let thr = 1.0 - cover;
    let mut coverage = remap_clamped(cov_n, thr - 0.03 * cover, (thr + 0.48).min(1.0));
    let overcast_fill = smoothstep(0.88, 1.0, cover);
    coverage = mix(coverage, 0.50 + 0.50 * cov_n, overcast_fill);
    if coverage <= 0.0 {
        return 0.0;
    }

    let c_avg = (cov_n * 2.0
        + vol.sample(cu + 0.068, 0.5, cw)
        + vol.sample(cu - 0.068, 0.5, cw)
        + vol.sample(cu, 0.5, cw + 0.068)
        + vol.sample(cu, 0.5, cw - 0.068))
        / 6.0;
    let core_broad = remap_clamped(c_avg, thr - 0.02, (thr + 0.44).min(1.0));
    let eff_kind = layer.kind as u32 as f64;
    let dome_coupling = if eff_kind <= 2.0 {
        mix(0.15, 0.96, (eff_kind * 0.5).clamp(0.0, 1.0))
    } else {
        mix(0.96, 0.45, (eff_kind - 2.0).clamp(0.0, 1.0))
    };
    let local_top = mix(
        1.0,
        mix(0.14, 1.0, core_broad),
        dome_coupling * (1.0 - overcast_fill),
    );
    let h_local = h / local_top.max(0.05);
    if h_local >= 1.0 {
        return 0.0;
    }

    let grad = height_gradient_continuous(eff_kind, h_local);
    if grad <= 0.0 {
        return 0.0;
    }

    let shape = vol.sample(
        drifted_x / 2400.0 + 0.13,
        v_shape + 0.07,
        drifted_z / 2400.0 + 0.29,
    );
    let billow_s = mix(0.26, 0.72, smoothstep(0.08, 0.62, h_local)) * (1.0 - 0.55 * cover);
    let billowed = remap_clamped(coverage * grad, (1.0 - shape) * billow_s, 1.0);
    if billowed <= 0.0 || !detailed || detail_lod <= 0.02 {
        return billowed;
    }
    let Some(det) = detail else {
        return billowed;
    };

    let du = drifted_x / DETAIL_SCALE_M;
    let dv = (alt - layer.base_m) / DETAIL_SCALE_M;
    let dw = drifted_z / DETAIL_SCALE_M;
    let curl = det.sample_curl(du * 0.45, dv * 0.45, dw * 0.45);
    let curl_amp = 0.24 * mix(0.30, 1.0, h_local);
    let erode_n = det.sample(
        du + curl.x * curl_amp,
        dv + curl.y * curl_amp,
        dw + curl.z * curl_amp,
    )[0];
    let detail_mod = mix(erode_n, 1.0 - erode_n, (h_local * 1.5).clamp(0.0, 1.0));
    let erode_s = (0.52 + 0.28 * smoothstep(0.10, 0.70, h_local))
        * (1.0 - 0.58 * cover)
        * (1.0 - 0.30 * billowed)
        * detail_lod;
    let eroded = remap_clamped(billowed, detail_mod * erode_s, 1.0);
    eroded * mix(smoothstep(0.0, 0.18, eroded), 1.0, overcast_fill)
}

struct CloudMarchCtx<'a> {
    layer: &'a CloudLayer,
    vol: &'a CloudNoiseVolume,
    detail: &'a CloudDetailVolume,
    eye: Vec3,
    sun: Vec3,
    thickness: f64,
    base_light_step: f64,
}

fn eval_cloud_sun_and_sky_occ(ctx: &CloudMarchCtx<'_>, p: Vec3, detail_lod: f64) -> (f64, f64) {
    let sigma_scale = ctx.layer.extinction;
    let light_mults = [0.5, 1.1, 2.0, 3.3, 5.2, 8.4];
    let (mut tau_sun, mut light_dist) = (0.0, 0.0);
    for (j, &mult) in light_mults.iter().enumerate() {
        let step_m = ctx.base_light_step * mult;
        light_dist += step_m;
        let lp = p + ctx.sun * (light_dist - 0.5 * step_m);
        if lp.y > ctx.layer.top_m + 250.0 || lp.y < ctx.layer.base_m - 50.0 {
            break;
        }
        let use_det = j < 2 && detail_lod > 0.35;
        let lrho = eval_gpu_cloud_density(
            ctx.layer,
            ctx.vol,
            Some(ctx.detail),
            lp,
            ctx.eye,
            use_det,
            detail_lod * 0.5,
            true,
        );
        tau_sun += sigma_scale * lrho * step_m;
    }
    let up_step = ctx.thickness * 0.24;
    let up = Vec3::new(p.x, p.y + up_step, p.z);
    let rho_up = eval_gpu_cloud_density(ctx.layer, ctx.vol, None, up, ctx.eye, false, 0.0, true);
    (tau_sun, float::exp(-sigma_scale * rho_up * up_step * 0.55))
}

fn apply_cloud_aerial_haze(
    layer: &CloudLayer,
    in_scatter: &mut [f64; 3],
    trans: f64,
    w_dist: f64,
    w_sum: f64,
    cover: f64,
    low_sun: f64,
) {
    if w_sum <= 1e-5 {
        return;
    }
    let aerial = float::exp(-(w_dist / w_sum) / 40_000.0);
    let ov_haze = smoothstep(0.76, 1.0, cover) * 0.85;
    let clear_base = [0.60, 0.78, 0.96];
    let sun_mult = [1.20, 0.68, 0.36];
    let ov_col = [0.72, 0.76, 0.82];
    for k in 0..3 {
        let clear_haze = mix(
            clear_base[k],
            f64::from(layer.sun_color[k]) * sun_mult[k],
            low_sun * 0.80,
        );
        let horizon_haze =
            mix(clear_haze, ov_col[k], ov_haze) * (layer.sky_nits * mix(0.90, 0.52, low_sun));
        in_scatter[k] = mix(horizon_haze * (1.0 - trans), in_scatter[k], aerial);
    }
}

/// Evaluates `clouds.frag`'s adaptive ray march calling `clouds.rs` formulas directly.
pub(crate) fn eval_clouds_frag_pixel(
    layer: &CloudLayer,
    vol: &CloudNoiseVolume,
    detail: &CloudDetailVolume,
    eye: Vec3,
    dir: Vec3,
    exposure: f64,
) -> [f64; 4] {
    let cover = layer.cover.clamp(0.0, 1.0);
    let sigma_scale = layer.extinction;
    if cover <= 0.0 || sigma_scale <= 0.0 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let Some((enter, exit)) = intersect_slab(eye, dir, layer.base_m, layer.top_m + 250.0, 46_000.0)
    else {
        return [0.0, 0.0, 0.0, 1.0];
    };
    let max_span = if enter < 250.0 { 11_000.0 } else { 32_000.0 };
    let t_end = exit.min(enter + max_span);

    let sun = layer.sun_direction.normalize().unwrap_or(Vec3::Y);
    let sun_vis = smoothstep(-0.08, 0.04, sun.y);
    let cos_t = sun.dot(dir);
    let jitter = ign_noise(0.5, 0.5);

    let thickness = (layer.top_m - layer.base_m).max(100.0);
    let base_light_step = (thickness * 0.048).clamp(25.0, 88.0);

    let base_dark = mix(0.28, 0.15, cover)
        * if matches!(layer.kind, CloudType::Cumulonimbus) {
            0.55
        } else {
            1.0
        };
    let low_sun = smoothstep(0.32, -0.03, sun.y) * sun_vis;
    let silver_rim_phase = henyey_greenstein(0.89, cos_t) * smoothstep(0.30, 0.96, cos_t);

    let sky_bot_base = [0.70, 0.76, 0.86];
    let sky_top_amb = core::array::from_fn::<_, 3, _>(|k| {
        mix(1.0, f64::from(layer.sky_color[k]), 0.30) * (layer.sky_nits * 1.15)
    });
    let sky_bot_amb = core::array::from_fn::<_, 3, _>(|k| {
        mix(sky_bot_base[k], f64::from(layer.sky_color[k]), 0.22)
            * (layer.sky_nits * 0.26 * mix(1.0, 0.45, low_sun))
    });

    let inside_cloud = enter < 220.0;
    let mut fine_mode = inside_cloud;
    let init_step = if inside_cloud {
        18.0
    } else {
        (44.0 + enter * 0.016).clamp(44.0, 160.0)
    };
    let mut t = enter + jitter * init_step;
    let mut empty_streak = 0i32;

    let (mut in_scatter, mut trans, mut w_dist, mut w_sum) = ([0.0; 3], 1.0, 0.0, 0.0);

    for _ in 0..96 {
        if t >= t_end || trans < 0.015 {
            break;
        }
        if !fine_mode {
            let coarse_dt = (42.0 + t * 0.017).clamp(42.0, 240.0);
            let cp = eye + dir * t;
            if eval_gpu_cloud_density(layer, vol, None, cp, eye, false, 0.0, true) > 1e-4 {
                let enter_fine = (18.0 + t * 0.0062).clamp(18.0, 130.0);
                t = (enter + jitter * enter_fine).max(t - coarse_dt + jitter * enter_fine);
                fine_mode = true;
                empty_streak = 0;
                continue;
            }
            t += coarse_dt.min(t_end - t);
            continue;
        }

        let fine_dt = if inside_cloud {
            (16.0 + t * 0.014).clamp(16.0, 150.0)
        } else {
            (18.0 + t * 0.0062).clamp(18.0, 130.0)
        };
        let step_len = fine_dt.min(t_end - t);
        let p = eye + dir * (t + 0.5 * step_len);
        let detail_lod = 1.0 - smoothstep(10_000.0, 26_000.0, t);
        let rho = eval_gpu_cloud_density(layer, vol, Some(detail), p, eye, true, detail_lod, true);
        if rho <= 1e-4 {
            empty_streak += 1;
            if !inside_cloud && empty_streak >= 4 {
                fine_mode = false;
            }
            t += step_len;
            continue;
        }
        empty_streak = 0;

        let st = sigma_scale * rho;
        let mctx = CloudMarchCtx {
            layer,
            vol,
            detail,
            eye,
            sun,
            thickness,
            base_light_step,
        };
        let (tau_sun, sky_vis) = eval_cloud_sun_and_sky_occ(&mctx, p, detail_lod);
        let (dx, dz) = (p.x - eye.x, p.z - eye.z);
        let h =
            ((p.y - (dx * dx + dz * dz) / 1.274_2e7 - layer.base_m) / thickness).clamp(0.0, 1.0);
        let light_term = multiple_scatter_octaves(tau_sun, cos_t, MULTIPLE_SCATTER_OCTAVES)
            * beer_powder(tau_sun, cos_t);
        let silver_rim = silver_rim_phase * float::exp(-tau_sun * 0.90) * (0.28 + 0.34 * low_sun);
        let top_weight = float::powf(h, 0.68) * mix(0.32, 1.0, sky_vis);
        let sunset_warm = [1.0, 0.42, 0.12];
        let step_t = cloud_transmittance(st, step_len);
        let integ = (1.0 - step_t) / st.max(1e-6);

        for (k, acc) in in_scatter.iter_mut().enumerate() {
            let sc = f64::from(layer.sun_color[k]);
            let direct = sc * (layer.sun_lux * sun_vis * (light_term * 3.6 + silver_rim * 2.8));
            let sky_amb = mix(
                sky_bot_amb[k] * (base_dark / 0.24) * mix(0.45, 1.0, sky_vis),
                sky_top_amb[k],
                top_weight,
            );
            let sunset_tint = mix(sc, sunset_warm[k], 0.55);
            let sunset_under = sunset_tint
                * (layer.sun_lux * 0.14 * low_sun * (1.0 - h * 0.78) * float::exp(-tau_sun * 0.38));
            *acc += trans * st * (direct + sky_amb + sunset_under) * integ;
        }
        w_dist += (t + 0.5 * step_len) * (trans * (1.0 - step_t));
        w_sum += trans * (1.0 - step_t);
        trans *= step_t;
        t += step_len;
    }

    if trans < 0.015 {
        trans = 0.0;
    }
    apply_cloud_aerial_haze(layer, &mut in_scatter, trans, w_dist, w_sum, cover, low_sun);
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
                    * eval_gpu_cloud_density(layer, vol, None, p, Vec3::ZERO, false, 0.0, false)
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
/// height gradients, 3D Perlin-Worley + detail/curl sampling, Beer-powder,
/// multiple scattering, and ground shadow.
pub(crate) fn write_clouds_section(out: &mut String) {
    let vol = CloudNoiseVolume::generate(42, 16);
    let detail = CloudDetailVolume::generate(CLOUD_DETAIL_SEED, 16);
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
    let _ = write!(out, ",\"detailSize\":{},\"detailTexels\":", detail.size);
    write_u32_slice(out, &detail.texels);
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
        let expected = eval_clouds_frag_pixel(&layer, &vol, &detail, eye, dir, exposure);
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
