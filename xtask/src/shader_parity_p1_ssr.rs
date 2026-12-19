//! Exact `f64` Rust reference emitter for `ssr.frag` (irradiance probe lookup,
//! `SkyIbl::sample_prefiltered`, screen-space contact shadows, Lagarde specular
//! occlusion, and SSR ray-march hit with 5-step binary refinement).

use std::fmt::Write as _;

use simbiguity_math::{float, Mat4, Vec3};
use simbiguity_render::ibl::SkyIbl;

use crate::shader_parity_json::{
    write_arr3, write_arr4_f32, write_arr4_f32_slice, write_f32_slice, write_f64_slice, write_vec3,
};
use crate::shader_parity_p1::{ign_noise, ortho_pair, sample_depth_nearest, smoothstep};
use crate::shader_parity_pbr_env::build_probe_parity_scene;

/// Builds the deterministic synthetic [`SkyIbl`] mip pyramid shared by `ssr.frag` parity cases.
pub(crate) fn build_ssr_sky_ibl() -> SkyIbl {
    SkyIbl::from_radiance_sized(
        16,
        32,
        |d| {
            let up = d.y.clamp(-1.0, 1.0);
            [
                0.8 + 0.6 * d.x.max(0.0) + 0.3 * up.max(0.0),
                0.5 + 0.9 * up.max(0.0) + 0.2 * d.z.abs(),
                0.4 + 1.5 * up.max(0.0) + 0.5 * (-d.z).max(0.0),
            ]
        },
        1,
    )
}

/// Builds the 17x17 orthographic depth buffer with a raised ridge on `x >= 10` (`z = +0.55 m`).
pub(crate) fn build_contact_depth_grid(size: usize, half: f64) -> Vec<f32> {
    let z_to_depth = |z: f64| ((1.0 - z / half) * 0.5) as f32;
    let mut depths = vec![z_to_depth(0.0); size * size];
    for y in 0..size {
        for x in 10..size {
            depths[y * size + x] = z_to_depth(0.55);
        }
    }
    depths
}

/// Evaluates `ssr.frag::contact_shadow_visibility` at the scene centre along `ldir`.
pub(crate) fn eval_contact_shadow_visibility(
    depths: &[f32],
    size: usize,
    vp: &Mat4,
    inv: &Mat4,
    eye: Vec3,
    ldir: Vec3,
    jitter: f64,
) -> f64 {
    let max_dist = 1.5;
    let thickness = 0.25;
    let strength = 0.85;
    let o = Vec3::new(0.0, 0.0, 0.005);
    let mut vis = 1.0_f64;
    for i in 0..8 {
        let frac = (i as f64 + 0.35 + 0.65 * jitter) / 8.0;
        let q = o + ldir * (max_dist * frac);
        let c = vp.transform_point(q);
        let qu = c.x * 0.5 + 0.5;
        let qv = c.y * 0.5 + 0.5;
        if !(0.0..=1.0).contains(&qu) || !(0.0..=1.0).contains(&qv) {
            break;
        }
        let zd = sample_depth_nearest(depths, size, qu, qv);
        if zd >= 1.0 {
            continue;
        }
        if c.z * 0.5 + 0.5 > zd + 1e-5 {
            let w_hit =
                inv.transform_point(Vec3::new(qu * 2.0 - 1.0, qv * 2.0 - 1.0, zd * 2.0 - 1.0));
            let behind = (q - eye).length() - (w_hit - eye).length();
            let t = max_dist * frac;
            if behind > 0.004 && behind < thickness + 0.15 * t {
                let edge = qu.min(1.0 - qu).min(qv.min(1.0 - qv));
                let sf = smoothstep(0.0, 0.04, edge);
                let ef = smoothstep(1.0, 0.65, frac);
                vis = vis.min(1.0 - strength * sf * ef);
                if vis <= 0.05 {
                    break;
                }
            }
        }
    }
    vis
}

/// Evaluates Lagarde's specular occlusion factor at normal incidence (`nv = 1.0`).
pub(crate) fn eval_lagarde_specular_occlusion(ao: f64, rough: f64) -> f64 {
    (float::powf(1.0 + ao, (-16.0 * rough - 1.0_f64).exp2()) - 1.0 + ao).clamp(0.0, 1.0)
}

/// Evaluates `ssr.frag`'s 32-step ray march + 5-step binary refinement against the raised wall.
pub(crate) fn eval_ssr_ray_hit(
    depths: &[f32],
    size: usize,
    vp: &Mat4,
    inv: &Mat4,
    ssr_eye: Vec3,
    wall_col: [f64; 3],
    jitter: f64,
) -> [f64; 3] {
    let far = 4.0;
    let o = Vec3::new(0.0, 0.0, 0.02);
    let v = (ssr_eye - Vec3::ZERO).normalize().expect("unit");
    let n = Vec3::Z;
    let r = n * (2.0 * n.dot(v)) - v;
    let mut before = 0.0;
    let mut hit_t = -1.0;
    for i in 0..32 {
        let s = (i as f64 + jitter) / 32.0;
        let t = far * s * s;
        let q = o + r * t;
        let c = vp.transform_point(q);
        let qu = c.x * 0.5 + 0.5;
        let qv = c.y * 0.5 + 0.5;
        if !(0.0..=1.0).contains(&qu) || !(0.0..=1.0).contains(&qv) {
            break;
        }
        let zd = sample_depth_nearest(depths, size, qu, qv);
        if zd < 1.0 && (c.z * 0.5 + 0.5) > zd {
            let w_hit =
                inv.transform_point(Vec3::new(qu * 2.0 - 1.0, qv * 2.0 - 1.0, zd * 2.0 - 1.0));
            let behind = (q - ssr_eye).length() - (w_hit - ssr_eye).length();
            if behind > 0.0 && behind < 0.15 + 0.08 * t {
                let mut lo = before;
                let mut hi = t;
                for _ in 0..5 {
                    let mid = 0.5 * (lo + hi);
                    let m = o + r * mid;
                    let mc = vp.transform_point(m);
                    let mu = mc.x * 0.5 + 0.5;
                    let mv = mc.y * 0.5 + 0.5;
                    let mzd = sample_depth_nearest(depths, size, mu, mv);
                    let mw = inv.transform_point(Vec3::new(
                        mu * 2.0 - 1.0,
                        mv * 2.0 - 1.0,
                        mzd * 2.0 - 1.0,
                    ));
                    if (m - ssr_eye).length() > (mw - ssr_eye).length() {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                hit_t = hi;
                break;
            }
        }
        before = t;
    }
    let hc = vp.transform_point(o + r * hit_t);
    let huv = (hc.x * 0.5 + 0.5, hc.y * 0.5 + 0.5);
    let rough = 0.05;
    let blur = rough * hit_t * 0.06;
    let sample_lit = |u: f64| -> [f64; 3] {
        let ix = float::floor(u.clamp(0.0, 1.0 - 1e-9) * size as f64) as usize;
        if ix >= 10 {
            wall_col
        } else {
            [0.0; 3]
        }
    };
    let c0 = sample_lit(huv.0);
    let cp_x = sample_lit(huv.0 + blur);
    let cm_x = sample_lit(huv.0 - blur);
    let seen: [f64; 3] =
        core::array::from_fn(|k| c0[k] * 0.4 + (cp_x[k] + cm_x[k] + c0[k] + c0[k]) * 0.15);
    let edge = huv.0.min(1.0 - huv.0).min(huv.1.min(1.0 - huv.1));
    let trust = smoothstep(0.0, 0.08, edge)
        * (1.0 - smoothstep(0.7 * far, far, hit_t))
        * (1.0 - smoothstep(0.35, 0.6, rough));
    seen.map(|c| c * trust)
}

/// Serializes the `"probes":{...}` subsection of `"ssr"`.
fn write_ssr_probes_json(out: &mut String) {
    let probes = build_probe_parity_scene();
    let (p_w, p_h) = probes.atlas_size();
    let mut p_texels = Vec::new();
    probes.write_texels(&mut p_texels);
    let p_unifs = probes.uniforms();
    let probe_queries = [
        (
            "ssr_probe_upper",
            Vec3::new(1.0, 1.0, 1.0),
            Vec3::new(0.25, 0.35, 0.902).normalize().expect("unit"),
            1.0_f64,
        ),
        (
            "ssr_probe_lower_oct",
            Vec3::new(1.2, 0.9, 1.3),
            Vec3::new(0.30, -0.40, -0.866).normalize().expect("unit"),
            -1.0_f64,
        ),
    ];

    let _ = write!(
        out,
        "\"probes\":{{\"atlasWidth\":{p_w},\"atlasHeight\":{p_h},\"uniforms\":"
    );
    write_arr4_f32_slice(out, &p_unifs);
    out.push_str(",\"texels\":");
    write_f32_slice(out, &p_texels);
    out.push_str(",\"cases\":[");
    for (i, (name, pt, refl_dir, nz)) in probe_queries.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let n = Vec3::new(0.0, 0.0, *nz);
        let v = n * (2.0 * n.dot(*refl_dir)) - *refl_dir;
        let eye = *pt + v * 2.0;
        let (vp, inv) = ortho_pair(*pt, 0.25);
        let expected = probes.irradiance_or(0.0, *pt, *refl_dir);
        let _ = write!(out, "{{\"name\":\"{name}\",\"eye\":");
        write_vec3(out, eye);
        out.push_str(",\"viewProj\":");
        write_f64_slice(out, &vp.m);
        out.push_str(",\"invViewProj\":");
        write_f64_slice(out, &inv.m);
        out.push_str(",\"expected\":");
        write_arr3(out, expected);
        out.push('}');
    }
    out.push_str("]}");
}

/// Serializes the `"skyIbl":{...}` subsection of `"ssr"`.
fn write_ssr_sky_ibl_json(out: &mut String, sky: &SkyIbl) {
    let ibl_queries = [
        (
            "ssr_ibl_smooth",
            Vec3::new(0.3, 0.5, 0.812).normalize().expect("unit"),
            0.15_f64,
            1.0_f64,
        ),
        (
            "ssr_ibl_rough_lower",
            Vec3::new(-0.4, 0.2, -0.894).normalize().expect("unit"),
            0.70_f64,
            -1.0_f64,
        ),
    ];

    let _ = write!(
        out,
        ",\"skyIbl\":{{\"atlasWidth\":{},\"atlasHeight\":{},\"params\":",
        sky.atlas_width, sky.atlas_height
    );
    write_arr4_f32(out, sky.params_uniform());
    out.push_str(",\"texels\":");
    write_f32_slice(out, &sky.texels);
    out.push_str(",\"cases\":[");
    for (i, (name, refl_dir, rough, nz)) in ibl_queries.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let n = Vec3::new(0.0, 0.0, *nz);
        let v = n * (2.0 * n.dot(*refl_dir)) - *refl_dir;
        let eye = v * 2.0;
        let (vp, inv) = ortho_pair(Vec3::ZERO, 0.25);
        let expected = sky.sample_prefiltered(*refl_dir, *rough);
        let _ = write!(out, "{{\"name\":\"{name}\",\"roughness\":{rough},\"eye\":");
        write_vec3(out, eye);
        out.push_str(",\"viewProj\":");
        write_f64_slice(out, &vp.m);
        out.push_str(",\"invViewProj\":");
        write_f64_slice(out, &inv.m);
        out.push_str(",\"expected\":");
        write_arr3(out, expected);
        out.push('}');
    }
    out.push_str("]}");
}

/// Serializes the `"contactAndSsr":{...}` subsection of `"ssr"`.
fn write_ssr_contact_and_hit_json(out: &mut String) {
    let size = 17usize;
    let half = 2.0;
    let eye_cs = Vec3::new(0.0, 0.0, 4.0);
    let (vp_cs, inv_cs) = ortho_pair(Vec3::ZERO, half);
    let cs_depths = build_contact_depth_grid(size, half);
    let cs_dir_occ = Vec3::new(0.92, 0.0, 0.391_918_358_8)
        .normalize()
        .expect("unit");
    let cs_dir_clear = Vec3::new(-0.92, 0.0, 0.391_918_358_8)
        .normalize()
        .expect("unit");
    let jitter = ign_noise(8.5, 8.5);
    let cs_occ_expected = eval_contact_shadow_visibility(
        &cs_depths, size, &vp_cs, &inv_cs, eye_cs, cs_dir_occ, jitter,
    );
    let cs_clear_expected = eval_contact_shadow_visibility(
        &cs_depths,
        size,
        &vp_cs,
        &inv_cs,
        eye_cs,
        cs_dir_clear,
        jitter,
    );
    let ao_test = 0.35_f64;
    let rough_test = 0.25_f64;
    let lagarde_so = eval_lagarde_specular_occlusion(ao_test, rough_test);
    let ssr_eye = Vec3::new(-1.5, 0.0, 1.0);
    let wall_col = [0.9_f64, 0.3, 0.1];
    let ssr_hit_expected =
        eval_ssr_ray_hit(&cs_depths, size, &vp_cs, &inv_cs, ssr_eye, wall_col, jitter);

    let _ = write!(
        out,
        ",\"contactAndSsr\":{{\"size\":{size},\"center\":8,\"eye\":"
    );
    write_vec3(out, eye_cs);
    out.push_str(",\"viewProj\":");
    write_f64_slice(out, &vp_cs.m);
    out.push_str(",\"invViewProj\":");
    write_f64_slice(out, &inv_cs.m);
    out.push_str(",\"depths\":");
    write_f32_slice(out, &cs_depths);
    out.push_str(",\"occLightDir\":");
    write_vec3(out, cs_dir_occ);
    out.push_str(",\"clearLightDir\":");
    write_vec3(out, cs_dir_clear);
    let _ = write!(
        out,
        ",\"expectedOcc\":{cs_occ_expected},\"expectedClear\":{cs_clear_expected},\
        \"ao\":{ao_test},\"rough\":{rough_test},\"expectedLagardeSo\":{lagarde_so},\"ssrEye\":"
    );
    write_vec3(out, ssr_eye);
    out.push_str(",\"wallColor\":");
    write_arr3(out, wall_col);
    out.push_str(",\"expectedSsrHit\":");
    write_arr3(out, ssr_hit_expected);
    out.push('}');
}

/// Appends `"ssr":{...}` verifying `ssr.frag`'s probe lookup, `SkyIbl::sample_prefiltered`,
/// `contact_shadow_visibility`, Lagarde specular occlusion, and SSR ray-march hit.
pub(crate) fn write_ssr_section(out: &mut String) {
    let sky = build_ssr_sky_ibl();
    out.push_str(",\"ssr\":{");
    write_ssr_probes_json(out);
    write_ssr_sky_ibl_json(out, &sky);
    write_ssr_contact_and_hit_json(out);
    out.push('}');
}
