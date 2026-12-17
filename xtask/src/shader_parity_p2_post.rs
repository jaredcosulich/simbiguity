//! Exact `f64` Rust reference emitters for P2 post-processing & shadow-depth
//! GLSL shaders: `dof.frag`, `motion_blur.frag`, and `depth.frag`.

use std::fmt::Write as _;

use simbiguity_math::{float, Mat4, Vec3};
use simbiguity_render::physical_camera::PhysicalCamera;

use crate::shader_parity_json::{
    write_arr3, write_f32_slice, write_f64_slice, write_rgb_grid, write_vec3,
};
use crate::shader_parity_p1::smoothstep;

/// Appends `"dof":{...}` verifying `dof.frag` Modes 0 and 2 against `PhysicalCamera`.
pub(crate) fn write_dof_section(out: &mut String) {
    let cam = PhysicalCamera {
        focal_length_mm: 50.0,
        sensor_mm: 36.0,
        f_number: 2.0,
        focus_m: 2.0,
        ..PhysicalCamera::default()
    };
    let vw = 1000.0;
    let coc_scale_px = cam.coc_scale_px(vw);
    let (near, far) = (0.1_f64, 100.0_f64);
    let nf = 1.0 / (near - far);
    let proj_a = (far + near) * nf;
    let proj_b = 2.0 * far * near * nf;
    let depth_for_z = |z: f64| -> f32 { (((proj_b / z) - proj_a) * 0.5 + 0.5) as f32 };

    let z_quads = [1.0, 2.0, 4.0, 80.0];
    let mut depths = vec![0.0f32; 16];
    let mut colors = vec![[0.0; 3]; 16];
    for y in 0..4 {
        for x in 0..4 {
            let q = (y / 2) * 2 + (x / 2);
            depths[y * 4 + x] = depth_for_z(z_quads[q]);
            colors[y * 4 + x] = [
                0.2 + 0.2 * q as f64,
                0.8 - 0.15 * q as f64,
                0.3 + 0.1 * q as f64,
            ];
        }
    }
    let expected_cocs: Vec<f64> = z_quads
        .iter()
        .map(|&z| cam.coc_pixels(z, vw).clamp(-28.0, 28.0))
        .collect();
    let far_coc = expected_cocs[2].abs();
    let far_alpha = smoothstep(0.75, 3.0, far_coc);
    let sharp = [0.2, 0.8, 0.4];
    let bokeh = [0.9, 0.1, 0.3];
    let expected_comp_far =
        core::array::from_fn(|k| sharp[k] * (1.0 - far_alpha) + bokeh[k] * far_alpha);

    let _ = write!(
        out,
        ",\"dof\":{{\"cameraDof\":[{coc_scale_px},{},{proj_a},{proj_b}],\"depths\":",
        cam.focus_m
    );
    write_f32_slice(out, &depths);
    out.push_str(",\"colors\":");
    write_rgb_grid(out, &colors);
    out.push_str(",\"expectedMode0Cocs\":");
    write_f64_slice(out, &expected_cocs);
    out.push_str(",\"sharp\":");
    write_arr3(out, sharp);
    out.push_str(",\"bokeh\":");
    write_arr3(out, bokeh);
    out.push_str(",\"expectedCompFar\":");
    write_arr3(out, expected_comp_far);
    out.push_str(",\"expectedCompFocus\":");
    write_arr3(out, sharp);
    out.push('}');
}

/// PCG 32-bit hash matching `motion_blur.frag::pcg`.
pub(crate) fn pcg_u32(v: u32) -> u32 {
    let state = v.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let word = ((state >> ((state >> 28).wrapping_add(4))) ^ state).wrapping_mul(277_803_737);
    (word >> 22) ^ word
}

/// Evaluates `motion_blur.frag` Mode 3 McGuire gather at pixel `(px, py)` over a sharp step scene.
pub(crate) fn eval_motion_blur_gather(
    w: usize,
    px: usize,
    py: usize,
    vel_u: f64,
    shutter_scale: f64,
    max_px: f64,
    frame: u32,
) -> [f64; 3] {
    let u0 = (px as f64 + 0.5) / w as f64;
    let vn_px = (vel_u * shutter_scale * w as f64).min(max_px);
    let vx_len = vn_px.max(0.5);
    let h_val = pcg_u32(px as u32 ^ pcg_u32(py as u32 ^ pcg_u32(frame + 17)));
    let jitter = ((h_val & 0xFFFF) as f64 / 65535.0 - 0.5) * 0.35;

    let step_col = |ix: usize| -> [f64; 3] {
        if ix >= 5 {
            [1.0, 0.15, 0.1]
        } else {
            [0.08, 0.85, 0.3]
        }
    };
    let sample_scene = |u: f64| -> [f64; 3] {
        let fx = (u.clamp(0.0, 1.0) * w as f64 - 0.5).clamp(0.0, (w - 1) as f64);
        let x0 = float::floor(fx) as usize;
        let x1 = (x0 + 1).min(w - 1);
        let tx = fx - x0 as f64;
        let a = step_col(x0);
        let b = step_col(x1);
        core::array::from_fn(|k| a[k] * (1.0 - tx) + b[k] * tx)
    };
    let mut weight = 1.0 / vx_len;
    let mut sum = sample_scene(u0).map(|c| c * weight);
    let step_u = vn_px / w as f64;
    for i in 0..11 {
        if i == 5 {
            continue;
        }
        let t = (i as f64 + 0.5 + jitter) / 11.0 - 0.5;
        let su = (u0 + step_u * t).clamp(0.0, 1.0);
        let dist = t.abs() * vn_px;
        let cone = (1.0 - dist / vx_len.max(1e-4)).clamp(0.0, 1.0);
        let cyl = 1.0 - smoothstep(0.95 * vx_len, 1.05 * vx_len, dist);
        let alpha = 2.0 * cone + cyl * cyl * 2.0;
        let sc = sample_scene(su);
        for k in 0..3 {
            sum[k] += sc[k] * alpha;
        }
        weight += alpha;
    }
    sum.map(|c| c / weight.max(1e-5))
}

/// Appends `"motionBlur":{...}` verifying `motion_blur.frag` Modes 0 and 3 and
/// `PhysicalCamera::motion_blur_scale`.
pub(crate) fn write_motion_blur_section(out: &mut String) {
    let cam = PhysicalCamera {
        shutter_s: 1.0 / 30.0,
        ..PhysicalCamera::default()
    };
    let shutter_scale = cam.motion_blur_scale(1.0 / 60.0);
    let (near, far) = (0.1_f64, 100.0_f64);
    let nf = 1.0 / (near - far);
    let proj_a = (far + near) * nf;
    let proj_b = 2.0 * far * near * nf;
    let z_target = 5.0;
    let d_target = (((proj_b / z_target) - proj_a) * 0.5 + 0.5) as f32;

    let reproject = Mat4 {
        m: [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.2, -0.1, 0.0, 1.0,
        ],
    };
    let (w, h) = (8usize, 8usize);
    let vel_uv = (0.25_f64, 0.0_f64);
    let max_px = 28.0;
    let frame = 3u32;
    let expected_gather = eval_motion_blur_gather(w, 4, 4, vel_uv.0, shutter_scale, max_px, frame);
    let mut scene_8 = Vec::with_capacity(w * h);
    for _y in 0..h {
        for x in 0..w {
            scene_8.push(if x >= 5 {
                [1.0, 0.15, 0.1]
            } else {
                [0.08, 0.85, 0.3]
            });
        }
    }

    let _ = write!(
        out,
        ",\"motionBlur\":{{\"cameraDof\":[0,0,{proj_a},{proj_b}],\"depth\":{},\"expectedZ\":{z_target},\
        \"reproject\":",
        f64::from(d_target)
    );
    write_f64_slice(out, &reproject.m);
    let _ = write!(
        out,
        ",\"expectedVel\":[-0.1,0.05],\"width\":{w},\"height\":{h},\"shutterScale\":{shutter_scale},\
        \"maxPx\":{max_px},\"frame\":{frame},\"velUv\":[{},{}],\"scene\":",
        vel_uv.0, vel_uv.1
    );
    write_rgb_grid(out, &scene_8);
    out.push_str(",\"expectedGather\":");
    write_arr3(out, expected_gather);
    out.push('}');
}

/// Appends `"depth":{...}` verifying `depth.frag` sun (`-dot`) and point (`length`) encoding.
pub(crate) fn write_depth_section(out: &mut String) {
    let sun_dir = Vec3::new(0.3, 0.8, -0.519_615_242)
        .normalize()
        .expect("unit");
    let point_pos = Vec3::new(1.5, 3.0, -2.0);
    let points = [
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(2.0, -1.0, 3.5),
        Vec3::new(-4.0, 2.5, -1.0),
    ];
    out.push_str(",\"depth\":{\"cases\":[");
    let mut first = true;
    for (i, &p) in points.iter().enumerate() {
        if !first {
            out.push(',');
        }
        first = false;
        let d_sun = -p.dot(sun_dir);
        let _ = write!(out, "{{\"name\":\"sun_{i}\",\"world\":");
        write_vec3(out, p);
        let _ = write!(
            out,
            ",\"shadowLight\":[{},{},{},0.0],\"expected\":{d_sun}}}",
            sun_dir.x, sun_dir.y, sun_dir.z
        );
        let d_pt = (p - point_pos).length();
        let _ = write!(out, ",{{\"name\":\"point_{i}\",\"world\":");
        write_vec3(out, p);
        let _ = write!(
            out,
            ",\"shadowLight\":[{},{},{},1.0],\"expected\":{d_pt}}}",
            point_pos.x, point_pos.y, point_pos.z
        );
    }
    out.push_str("]}");
}
