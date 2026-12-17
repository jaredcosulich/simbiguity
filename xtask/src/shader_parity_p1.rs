//! Exact `f64` Rust reference emitters for P1 screen-space GLSL shaders
//! (`taa.frag` and `gtao.frag`), shared P1 math/sampling helpers, and the
//! top-level `p1_reference_json()` aggregator.

use std::fmt::Write as _;

use simbiguity_math::{float, Mat4, Vec3};
use simbiguity_render::brdf::PI;
use simbiguity_render::screen_gi::gtao_slice;
use simbiguity_render::taa::resolve as taa_resolve;

use crate::shader_parity_json::{write_f32_slice, write_f64_slice, write_rgb_grid, write_vec3};
use crate::shader_parity_p1_clouds::write_clouds_section;
use crate::shader_parity_p1_ssr::write_ssr_section;
use crate::shader_parity_p1_sss::write_sss_section;
use crate::shader_parity_p1_vol::{write_air_apply_section, write_air_section};

/// Computes all P1 GLSL shader Rust reference payloads (`taa.frag`, `gtao.frag`,
/// `ssr.frag`, `air.frag`, `air_apply.frag`, `clouds.frag`, `cloud_shadow.frag`,
/// `sss.frag`) and serializes compact JSON.
pub fn p1_reference_json() -> String {
    let mut out = String::with_capacity(512 * 1024);
    out.push_str(
        "{\"target\":\"p1\",\"sources\":[\
        \"crates/simbiguity-render/src/taa.rs\",\
        \"crates/simbiguity-render/src/screen_gi.rs\",\
        \"crates/simbiguity-render/src/probes/octahedral.rs\",\
        \"crates/simbiguity-render/src/probes/lookup.rs\",\
        \"crates/simbiguity-render/src/ibl.rs\",\
        \"crates/simbiguity-render/src/media.rs\",\
        \"crates/simbiguity-sky/src/atmosphere.rs\",\
        \"crates/simbiguity-render/src/clouds.rs\",\
        \"crates/simbiguity-render/src/subsurface.rs\"]",
    );

    write_taa_section(&mut out);
    write_gtao_section(&mut out);
    write_ssr_section(&mut out);
    write_sss_section(&mut out);
    write_air_section(&mut out);
    write_air_apply_section(&mut out);
    write_clouds_section(&mut out);

    out.push('}');
    out
}

/// Evaluates an isoluminant RGB colour with luminance `0.5` so `taa.frag`'s
/// Karis luma weighting reduces algebraically to `taa::resolve`.
pub(crate) fn isoluminant_rgb(r: f64, b: f64) -> [f64; 3] {
    let g = (0.5 - 0.2126 * r - 0.0722 * b) / 0.7152;
    [r, g, b]
}

/// Evaluates `taa.frag`'s Karis luminance-weighted blend with contrast damping.
pub(crate) fn karis_blend_rgb(current: [f64; 3], history: [f64; 3], blend: f64) -> [f64; 3] {
    let luma =
        |c: [f64; 3]| 0.2126 * c[0].max(0.0) + 0.7152 * c[1].max(0.0) + 0.0722 * c[2].max(0.0);
    let lh = luma(history);
    let lc = luma(current);
    let ldiff = (lc - lh).abs() / lh.max(lc).max(0.02);
    let eff = if blend < 0.99 {
        blend * (1.0 - 0.75 * ldiff * ldiff)
    } else {
        blend
    };
    let wh = (1.0 - eff) / (1.0 + lh);
    let wc = eff / (1.0 + lc);
    let denom = (wh + wc).max(1e-6);
    core::array::from_fn(|k| (history[k] * wh + current[k] * wc) / denom)
}

/// Appends `"taa":{...}` testing `taa::resolve` (3x3 clamp + mix), Karis
/// luminance-weighted velocity reprojection, and off-screen fallback.
pub(crate) fn write_taa_section(out: &mut String) {
    let (w, h) = (4usize, 4usize);
    let blend = 0.25f32;
    let mut current = Vec::with_capacity(w * h);
    let mut history = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let r = 0.15 + 0.15 * x as f64 + 0.05 * y as f64;
            let b = 0.2 + 0.1 * y as f64;
            current.push(isoluminant_rgb(r, b));
            // Push history far outside the 3x3 neighbourhood on odd pixels to test clamping.
            let hr = if (x + y) % 2 == 0 { r + 0.08 } else { 1.4 };
            let hb = if (x + y) % 2 == 0 { b - 0.04 } else { 0.02 };
            history.push(isoluminant_rgb(hr, hb));
        }
    }
    let mut expected_iso = vec![[0.0; 3]; w * h];
    for c in 0..3 {
        let cur_c: Vec<f32> = current.iter().map(|p| p[c] as f32).collect();
        let hist_c: Vec<f32> = history.iter().map(|p| p[c] as f32).collect();
        let res = taa_resolve(&cur_c, &hist_c, w, h, blend);
        for i in 0..(w * h) {
            expected_iso[i][c] = f64::from(res[i]);
        }
    }

    // Velocity + Karis case: high-contrast history with fast velocity > 0.015.
    let cur_k = [1.8_f64, 0.4, 0.2];
    let hist_k = [0.2_f64, 0.9, 0.5];
    let vel_fast = [0.05, 0.0];
    let eff_blend_fast = 0.5_f64.max(0.1);
    let mut cur_vel = vec![cur_k; w * h];
    cur_vel[0] = hist_k;
    let hist_vel = vec![hist_k; w * h];
    let mut expected_vel = vec![[0.0; 3]; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut lo = cur_vel[y * w + x];
            let mut hi = lo;
            for j in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for i in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let p = cur_vel[j * w + i];
                    for k in 0..3 {
                        lo[k] = lo[k].min(p[k]);
                        hi[k] = hi[k].max(p[k]);
                    }
                }
            }
            let hc = core::array::from_fn(|k| hist_k[k].clamp(lo[k], hi[k]));
            expected_vel[y * w + x] = karis_blend_rgb(cur_vel[y * w + x], hc, eff_blend_fast);
        }
    }

    let _ = write!(
        out,
        ",\"taa\":{{\"width\":{w},\"height\":{h},\"blend\":{},\"isoCurrent\":",
        f64::from(blend)
    );
    write_rgb_grid(out, &current);
    out.push_str(",\"isoHistory\":");
    write_rgb_grid(out, &history);
    out.push_str(",\"isoExpected\":");
    write_rgb_grid(out, &expected_iso);
    out.push_str(",\"velCurrent\":");
    write_rgb_grid(out, &cur_vel);
    out.push_str(",\"velHistory\":");
    write_rgb_grid(out, &hist_vel);
    let _ = write!(
        out,
        ",\"velocity\":[{},{}],\"velExpected\":",
        vel_fast[0], vel_fast[1]
    );
    write_rgb_grid(out, &expected_vel);
    out.push_str(",\"offscreenExpected\":");
    write_rgb_grid(out, &current);
    out.push('}');
}

/// Builds an orthographic `viewProj` and exact inverse `invViewProj` centred at
/// `center` covering `[-half, half]^2` in XY and `[-half, half]` in Z (looking `-Z`).
pub(crate) fn ortho_pair(center: Vec3, half: f64) -> (Mat4, Mat4) {
    let s = 1.0 / half;
    let vp = Mat4 {
        m: [
            s,
            0.0,
            0.0,
            0.0,
            0.0,
            s,
            0.0,
            0.0,
            0.0,
            0.0,
            -s,
            0.0,
            -center.x * s,
            -center.y * s,
            center.z * s,
            1.0,
        ],
    };
    let inv = Mat4 {
        m: [
            half, 0.0, 0.0, 0.0, 0.0, half, 0.0, 0.0, 0.0, 0.0, -half, 0.0, center.x, center.y,
            center.z, 1.0,
        ],
    };
    (vp, inv)
}

/// Interleaved gradient noise identical to `gtao.frag`, `ssr.frag`, `air.frag`, and `clouds.frag`.
pub(crate) fn ign_noise(fx: f64, fy: f64) -> f64 {
    let d = fx * 0.067_110_56 + fy * 0.005_837_15;
    let f1 = d - float::floor(d);
    let p = 52.982_918_9 * f1;
    p - float::floor(p)
}

/// Nearest-clamped depth texture sample matching WebGL2 `NEAREST` + `CLAMP_TO_EDGE`.
pub(crate) fn sample_depth_nearest(depths: &[f32], size: usize, u: f64, v: f64) -> f64 {
    let ix = float::floor(u.clamp(0.0, 1.0 - 1e-9) * size as f64) as usize;
    let iy = float::floor(v.clamp(0.0, 1.0 - 1e-9) * size as f64) as usize;
    f64::from(depths[iy.min(size - 1) * size + ix.min(size - 1)])
}

/// Smoothstep matching GLSL `smoothstep(e0, e1, x)`.
pub(crate) fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Evaluates `gtao.frag` at pixel `center` using `simbiguity_render::screen_gi::gtao_slice`.
pub(crate) fn eval_gtao_center(
    depths: &[f32],
    size: usize,
    vp: &Mat4,
    inv: &Mat4,
    eye: Vec3,
    radius: f64,
    center: (usize, usize),
) -> f64 {
    let (cx, cy) = center;
    let inv_s = 1.0 / size as f64;
    let u0 = (cx as f64 + 0.5) * inv_s;
    let v0 = (cy as f64 + 0.5) * inv_s;
    let world_at = |u: f64, v: f64| -> Vec3 {
        let d = sample_depth_nearest(depths, size, u, v);
        inv.transform_point(Vec3::new(u * 2.0 - 1.0, v * 2.0 - 1.0, d * 2.0 - 1.0))
    };
    let p = world_at(u0, v0);
    let r = world_at(u0 + inv_s, v0) - p;
    let l = p - world_at(u0 - inv_s, v0);
    let u = world_at(u0, v0 + inv_s) - p;
    let d = p - world_at(u0, v0 - inv_s);
    let dx = if r.length_squared() < l.length_squared() {
        r
    } else {
        l
    };
    let dy = if u.length_squared() < d.length_squared() {
        u
    } else {
        d
    };
    let mut n = dx.cross(dy).normalize().unwrap_or(Vec3::Z);
    let v = (eye - p).normalize().unwrap_or(Vec3::Z);
    if n.dot(v) < 0.0 {
        n = -n;
    }

    let ndc = vp.transform_point(p);
    let wx = inv.transform_point(Vec3::new(ndc.x + 2.0 * inv_s, ndc.y, ndc.z));
    let wy = inv.transform_point(Vec3::new(ndc.x, ndc.y + 2.0 * inv_s, ndc.z));
    let right = (wx - p).normalize().unwrap_or(Vec3::X);
    let up = (wy - p).normalize().unwrap_or(Vec3::Y);
    let cr = vp.transform_point(p + right * radius);
    let px_dx = (cr.x - ndc.x) * 0.5 * size as f64;
    let px_dy = (cr.y - ndc.y) * 0.5 * size as f64;
    let pixels = float::sqrt(px_dx * px_dx + px_dy * px_dy).min(96.0);

    let noise = ign_noise(cx as f64 + 0.5, cy as f64 + 0.5);
    let mut visible = 0.0;
    for s in 0..3 {
        let phi = (s as f64 + noise) * PI / 3.0;
        let dir_x = float::cos(phi);
        let dir_y = float::sin(phi);
        let across = right * dir_x + up * dir_y;
        let side = (across - v * across.dot(v)).normalize().unwrap_or(Vec3::X);
        let axis = side.cross(v);
        let np = n - axis * n.dot(axis);
        let nlen = np.length();
        let nangle = if nlen > 1e-5 {
            let sgn = if np.dot(side) >= 0.0 { 1.0 } else { -1.0 };
            sgn * float::acos((np * (1.0 / nlen)).dot(v).clamp(-1.0, 1.0))
        } else {
            0.0
        };
        let mut cos1 = -1.0_f64;
        let mut cos2 = -1.0_f64;
        for j in 0..6 {
            let jn = noise + 0.618_034 * j as f64;
            let t = (j as f64 + (jn - float::floor(jn)) + 0.25) / 6.0;
            let ox = dir_x * t * pixels * inv_s;
            let oy = dir_y * t * pixels * inv_s;
            for k in 0..2 {
                let (su, sv) = if k == 0 {
                    (u0 + ox, v0 + oy)
                } else {
                    (u0 - ox, v0 - oy)
                };
                let h = world_at(su, sv) - p;
                let dl = h.length();
                if dl < 1e-5 {
                    continue;
                }
                let fade = (dl / radius * 2.0 - 1.0).clamp(0.0, 1.0);
                let ch = (h * (1.0 / dl)).dot(v) * (1.0 - fade * fade) - fade * fade;
                if k == 0 {
                    cos2 = cos2.max(ch);
                } else {
                    cos1 = cos1.max(ch);
                }
            }
        }
        let h1 = -float::acos(cos1.clamp(-1.0, 1.0));
        let h2 = float::acos(cos2.clamp(-1.0, 1.0));
        visible += nlen * gtao_slice(h1, h2, nangle);
    }
    (visible / 3.0).clamp(0.0, 1.0)
}

/// Appends `"gtao":{...}` covering open-plane, occluded-bowl, and tilted-cavity
/// depth buffers evaluated through `screen_gi::gtao_slice`.
pub(crate) fn write_gtao_section(out: &mut String) {
    let size = 17usize;
    let half = 4.0;
    let eye = Vec3::new(0.0, 0.0, 4.0);
    let radius = 2.5;
    let (vp, inv) = ortho_pair(Vec3::ZERO, half);
    let z_to_depth = |z: f64| ((1.0 - z / half) * 0.5) as f32;

    let open = vec![z_to_depth(0.0); size * size];
    let mut bowl = vec![0.0f32; size * size];
    let mut tilted = vec![0.0f32; size * size];
    for y in 0..size {
        for x in 0..size {
            let dx = x as f64 - 8.0;
            let dy = y as f64 - 8.0;
            let r = float::sqrt(dx * dx + dy * dy);
            let zb = if dx.abs() <= 1.0 && dy.abs() <= 1.0 {
                0.0
            } else {
                1.4 * ((r - 1.0) / 3.5).clamp(0.0, 1.0)
            };
            bowl[y * size + x] = z_to_depth(zb);

            let wx = ((x as f64 + 0.5) / size as f64 * 2.0 - 1.0) * half;
            let base_z = 0.45 * wx;
            let ridge = if dx > 1.5 { 1.1 } else { 0.0 };
            tilted[y * size + x] = z_to_depth(base_z + ridge);
        }
    }

    let cases = [
        ("open_plane", &open),
        ("bowl_occluded", &bowl),
        ("tilted_cavity", &tilted),
    ];
    let _ = write!(
        out,
        ",\"gtao\":{{\"size\":{size},\"center\":8,\"radius\":{radius},\"eye\":"
    );
    write_vec3(out, eye);
    out.push_str(",\"viewProj\":");
    write_f64_slice(out, &vp.m);
    out.push_str(",\"invViewProj\":");
    write_f64_slice(out, &inv.m);
    out.push_str(",\"cases\":[");
    for (i, (name, depths)) in cases.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let expected = eval_gtao_center(depths, size, &vp, &inv, eye, radius, (8, 8));
        let _ = write!(
            out,
            "{{\"name\":\"{name}\",\"expected\":{expected},\"depths\":"
        );
        write_f32_slice(out, depths);
        out.push('}');
    }
    out.push_str("]}");
}
