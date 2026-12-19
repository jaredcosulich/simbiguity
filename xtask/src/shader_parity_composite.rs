//! Exact `f64` Rust reference emitter for all P0 `site/js/shaders/composite.frag`
//! shader-vs-Rust parity checks.
//!
//! Emits structured JSON directly from `simbiguity_render::tonemap`,
//! `simbiguity_render::vision`, `simbiguity_render::bloom`, and
//! `simbiguity_render::physical_camera` so zero post-processing math is
//! duplicated in JavaScript.

use std::fmt::Write as _;

use simbiguity_render::bloom::{tent, Image};
use simbiguity_render::physical_camera::PhysicalCamera;
use simbiguity_render::taa::rcas_sharpen;
use simbiguity_render::tonemap::{
    apply_grain, generate_grading_lut, grain_strength, optical_vignette_k, sample_grading_lut,
    srgb_encode, tonemap, vignette_factor, GradingPreset, GRADING_LUT_SIZE,
};
use simbiguity_render::vision::{blur_radius_px, perceive, photopic_luminance};

use crate::shader_parity_json::{write_rgb_grid, write_u32_slice};

/// Computes all P0 `composite.frag` Rust reference payloads and serializes compact JSON.
pub fn composite_reference_json() -> String {
    let mut out = String::with_capacity(512 * 1024);
    out.push_str("{\"target\":\"composite\",\"sources\":[\"crates/simbiguity-render/src/tonemap.rs\",\"crates/simbiguity-render/src/vision.rs\",\"crates/simbiguity-render/src/bloom.rs\",\"crates/simbiguity-render/src/physical_camera.rs\"]");

    write_tonemap_section(&mut out);
    write_vision_perceive_section(&mut out);
    write_vision_blur_section(&mut out);
    write_bloom_composite_section(&mut out);
    write_vignette_section(&mut out);
    write_grading_section(&mut out);
    write_grain_section(&mut out);
    write_rcas_section(&mut out);

    out.push('}');
    out
}

/// Appends `"tonemap":{...}` covering AgX filmic curve + sRGB encoding across 8 HDR inputs.
pub fn write_tonemap_section(out: &mut String) {
    let inputs: Vec<[f64; 3]> = vec![
        [0.0, 0.0, 0.0],
        [0.001, 0.002, 0.003],
        [0.18, 0.18, 0.18],
        [0.5, 0.5, 0.5],
        [1.0, 0.45, 0.05],
        [0.05, 0.25, 2.0],
        [10.0, 4.0, 1.0],
        [100.0, 50.0, 10.0],
    ];
    let expected: Vec<[f64; 3]> = inputs
        .iter()
        .map(|&rgb| tonemap(rgb).map(srgb_encode))
        .collect();
    out.push_str(",\"tonemap\":{\"width\":8,\"height\":1,\"inputs\":");
    write_rgb_grid(out, &inputs);
    out.push_str(",\"expected\":");
    write_rgb_grid(out, &expected);
    out.push('}');
}

/// Appends `"visionPerceive":{...}` covering CIE 191 mesopic photometry + Purkinje shift.
pub fn write_vision_perceive_section(out: &mut String) {
    let inv_exp = 0.01;
    let cd_inputs: Vec<[f64; 3]> = vec![
        [0.0, 0.0, 0.0],
        [0.0004, 0.00003, 0.00004],
        [0.00004, 0.00005, 0.0003],
        [0.001, 0.001, 0.001],
        [0.08, 0.04, 0.02],
        [0.4, 0.2, 0.1],
        [1.5, 0.8, 0.3],
        [30.0, 12.0, 4.0],
    ];
    let scene_inputs: Vec<[f64; 3]> = cd_inputs
        .iter()
        .map(|rgb| rgb.map(|c| c / inv_exp))
        .collect();
    let expected: Vec<[f64; 3]> = cd_inputs
        .iter()
        .map(|&cd| perceive(cd).map(|c| c / inv_exp))
        .collect();
    let _ = write!(
        out,
        ",\"visionPerceive\":{{\"width\":8,\"height\":1,\"invExposure\":{inv_exp},\"ppd\":2.0,\"inputs\":"
    );
    write_rgb_grid(out, &scene_inputs);
    out.push_str(",\"expected\":");
    write_rgb_grid(out, &expected);
    out.push('}');
}

/// Evaluates night-vision acuity blur + `perceive` across a `width × height` scene image.
pub fn compute_vision_blur_expected(
    inputs: &[[f64; 3]],
    width: usize,
    height: usize,
    inv_exp: f64,
    ppd: f64,
) -> Vec<[f64; 3]> {
    let mut img_ch = [
        Image::new(width, height),
        Image::new(width, height),
        Image::new(width, height),
    ];
    for y in 0..height {
        for x in 0..width {
            let rgb = inputs[y * width + x];
            for c in 0..3 {
                img_ch[c].set(x, y, rgb[c]);
            }
        }
    }
    let mut expected = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let u = (x as f64 + 0.5) / width as f64;
            let v = (y as f64 + 0.5) / height as f64;
            let scene = inputs[y * width + x];
            let mut cd = scene.map(|c| c * inv_exp);
            let r = blur_radius_px(photopic_luminance(cd), ppd);
            if r > 0.25 {
                let dx = r / width as f64;
                let dy = r / height as f64;
                for c in 0..3 {
                    let around = img_ch[c].sample(u + dx, v + dy)
                        + img_ch[c].sample(u - dx, v + dy)
                        + img_ch[c].sample(u + dx, v - dy)
                        + img_ch[c].sample(u - dx, v - dy);
                    cd[c] += (around * 0.25 - scene[c]) * inv_exp * 0.8;
                }
            }
            expected.push(perceive(cd).map(|c| c / inv_exp));
        }
    }
    expected
}

/// Appends `"visionBlur":{...}` for a 16×16 scotopic step edge under `blur_radius_px`.
pub fn write_vision_blur_section(out: &mut String) {
    let width = 16usize;
    let height = 16usize;
    let inv_exp = 0.001;
    let ppd = 40.0;
    let mut inputs = Vec::with_capacity(width * height);
    for _y in 0..height {
        for x in 0..width {
            let rgb = if x < width / 2 {
                [10.0, 8.0, 6.0]
            } else {
                [1.0, 2.0, 3.0]
            };
            inputs.push(rgb);
        }
    }
    let expected = compute_vision_blur_expected(&inputs, width, height, inv_exp, ppd);
    let _ = write!(
        out,
        ",\"visionBlur\":{{\"width\":{width},\"height\":{height},\"invExposure\":{inv_exp},\"ppd\":{ppd},\"inputs\":"
    );
    write_rgb_grid(out, &inputs);
    out.push_str(",\"expected\":");
    write_rgb_grid(out, &expected);
    out.push('}');
}

/// Evaluates `scene * (1 - strength) + tent(u1)` across a `bw × bh` image.
pub fn compute_bloom_composite_expected(
    scene: &[[f64; 3]],
    u1: &[[f64; 3]],
    bw: usize,
    bh: usize,
    u1w: usize,
    u1h: usize,
    strength: f64,
) -> Vec<[f64; 3]> {
    let mut u1_imgs = [
        Image::new(u1w, u1h),
        Image::new(u1w, u1h),
        Image::new(u1w, u1h),
    ];
    for y in 0..u1h {
        for x in 0..u1w {
            let px = u1[y * u1w + x];
            for c in 0..3 {
                u1_imgs[c].set(x, y, px[c]);
            }
        }
    }
    let mut expected = Vec::with_capacity(bw * bh);
    for y in 0..bh {
        for x in 0..bw {
            let u = (x as f64 + 0.5) / bw as f64;
            let v = (y as f64 + 0.5) / bh as f64;
            let s = scene[y * bw + x];
            expected.push(core::array::from_fn(|c| {
                s[c] * (1.0 - strength) + tent(&u1_imgs[c], u, v)
            }));
        }
    }
    expected
}

/// Appends `"bloomComposite":{...}` testing 9-tap tent upsample + bloom blend.
pub fn write_bloom_composite_section(out: &mut String) {
    let bw = 16usize;
    let bh = 16usize;
    let u1w = 8usize;
    let u1h = 8usize;
    let strength = 0.25;
    let mut scene_rgb = Vec::with_capacity(bw * bh);
    for y in 0..bh {
        for x in 0..bw {
            let fx = (x as f64 + 0.5) / bw as f64;
            let fy = (y as f64 + 0.5) / bh as f64;
            scene_rgb.push([0.2 + 0.8 * fx, 0.1 + 0.6 * fy, 0.3 + 0.4 * fx * fy]);
        }
    }
    let mut u1_rgb = Vec::with_capacity(u1w * u1h);
    for y in 0..u1h {
        for x in 0..u1w {
            let bright = if (3..=4).contains(&x) && (3..=4).contains(&y) {
                4.0
            } else {
                0.15
            };
            u1_rgb.push([bright, bright * 0.7, bright * 0.4]);
        }
    }
    let expected =
        compute_bloom_composite_expected(&scene_rgb, &u1_rgb, bw, bh, u1w, u1h, strength);
    let _ = write!(
        out,
        ",\"bloomComposite\":{{\"width\":{bw},\"height\":{bh},\"u1Width\":{u1w},\"u1Height\":{u1h},\"strength\":{strength},\"scene\":"
    );
    write_rgb_grid(out, &scene_rgb);
    out.push_str(",\"u1\":");
    write_rgb_grid(out, &u1_rgb);
    out.push_str(",\"expected\":");
    write_rgb_grid(out, &expected);
    out.push('}');
}

/// Evaluates `cos^4` natural + aperture-scaled optical vignetting followed by
/// AgX tonemap and sRGB encoding across a `width × height` grid.
pub fn compute_vignette_expected(
    cam: &PhysicalCamera,
    width: usize,
    height: usize,
    flat_input: [f64; 3],
) -> Vec<[f64; 3]> {
    let aspect = width as f64 / height as f64;
    let mut expected = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let u = (x as f64 + 0.5) / width as f64;
            let v = (y as f64 + 0.5) / height as f64;
            let ndc_x = (u - 0.5) * 2.0;
            let ndc_y = (v - 0.5) * 2.0;
            let vig = vignette_factor(
                ndc_x,
                ndc_y,
                aspect,
                cam.focal_length_mm,
                cam.sensor_mm,
                cam.f_number,
            );
            let lit = flat_input.map(|c| c * vig);
            expected.push(tonemap(lit).map(srgb_encode));
        }
    }
    expected
}

/// Appends `"vignetteCases":[...]` for wide-open f/1.8 and stopped-down f/16 lenses.
pub fn write_vignette_section(out: &mut String) {
    let vw = 16usize;
    let vh = 16usize;
    let aspect = vw as f64 / vh as f64;
    let flat_input = [0.5, 0.35, 0.25];
    let cam_wide = PhysicalCamera {
        focal_length_mm: 35.0,
        sensor_mm: 36.0,
        f_number: 1.8,
        ..PhysicalCamera::default()
    };
    let cam_narrow = PhysicalCamera {
        focal_length_mm: 35.0,
        sensor_mm: 36.0,
        f_number: 16.0,
        ..PhysicalCamera::default()
    };
    out.push_str(",\"vignetteCases\":[");
    for (ci, (name, cam)) in [("wide_f18", cam_wide), ("stopped_f16", cam_narrow)]
        .iter()
        .enumerate()
    {
        if ci > 0 {
            out.push(',');
        }
        let sensor_w_over_f = cam.sensor_mm / cam.focal_length_mm;
        let sensor_h_over_f = (cam.sensor_mm / aspect) / cam.focal_length_mm;
        let optical_k = optical_vignette_k(cam.f_number);
        let expected = compute_vignette_expected(cam, vw, vh, flat_input);
        let _ = write!(
            out,
            "{{\"name\":\"vignette_{name}\",\"width\":{vw},\"height\":{vh},\"input\":[{},{},{}],\"cameraLens\":[{sensor_w_over_f},{sensor_h_over_f},{optical_k},0.0],\"expected\":",
            flat_input[0], flat_input[1], flat_input[2]
        );
        write_rgb_grid(out, &expected);
        out.push('}');
    }
    out.push(']');
}

/// Evaluates tonemap + sRGB + 3D grading LUT blend at `strength` for each input RGB.
pub fn evaluate_grading_case(inputs: &[[f64; 3]], lut: &[u32], strength: f64) -> Vec<[f64; 3]> {
    inputs
        .iter()
        .map(|&rgb| {
            let base = tonemap(rgb).map(srgb_encode);
            let graded = sample_grading_lut(lut, GRADING_LUT_SIZE, base);
            core::array::from_fn(|c| base[c] * (1.0 - strength) + graded[c] * strength)
        })
        .collect()
}

/// Appends `"grading":{...}` with DaylightFilm (full) and Overcast (0.6) 32³ 3D LUTs.
pub fn write_grading_section(out: &mut String) {
    let daylight_lut = generate_grading_lut(GradingPreset::DaylightFilm);
    let overcast_lut = generate_grading_lut(GradingPreset::Overcast);
    let inputs: Vec<[f64; 3]> = vec![
        [0.02, 0.04, 0.06],
        [0.18, 0.18, 0.18],
        [0.65, 0.35, 0.12],
        [0.15, 0.45, 0.85],
        [1.2, 0.9, 0.5],
        [3.5, 2.0, 1.5],
        [0.08, 0.55, 0.25],
        [0.9, 0.9, 0.9],
    ];
    let _ = write!(
        out,
        ",\"grading\":{{\"lutSize\":{GRADING_LUT_SIZE},\"width\":8,\"height\":1,\"inputs\":"
    );
    write_rgb_grid(out, &inputs);
    out.push_str(",\"luts\":{\"daylight\":");
    write_u32_slice(out, &daylight_lut);
    out.push_str(",\"overcast\":");
    write_u32_slice(out, &overcast_lut);
    out.push_str("},\"cases\":[{\"name\":\"daylight_full\",\"lut\":\"daylight\",\"strength\":1.0,\"expected\":");
    write_rgb_grid(out, &evaluate_grading_case(&inputs, &daylight_lut, 1.0));
    out.push_str(
        "},{\"name\":\"overcast_half\",\"lut\":\"overcast\",\"strength\":0.6,\"expected\":",
    );
    write_rgb_grid(out, &evaluate_grading_case(&inputs, &overcast_lut, 0.6));
    out.push_str("}]}");
}

/// Evaluates deterministic PCG ISO film grain across a `width × height` tile for one frame.
pub fn compute_grain_frame_expected(
    base_srgb: [f64; 3],
    width: usize,
    height: usize,
    frame: u32,
    iso: f64,
) -> Vec<[f64; 3]> {
    let mut expected = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            expected.push(apply_grain(base_srgb, x as u32, y as u32, frame, iso));
        }
    }
    expected
}

/// Appends `"grain":{...}` evaluating ISO 3200 grain across 8×8 pixels for frames 7 and 42.
pub fn write_grain_section(out: &mut String) {
    let gw = 8usize;
    let gh = 8usize;
    let grain_iso = 3200.0;
    let grain_amp = grain_strength(grain_iso);
    let grain_input = [0.28, 0.22, 0.16];
    let base_srgb = tonemap(grain_input).map(srgb_encode);
    out.push_str(",\"grain\":{\"width\":8,\"height\":8,\"input\":");
    let _ = write!(
        out,
        "[{},{},{}],\"iso\":{grain_iso},\"grainAmp\":{grain_amp},\"frames\":[",
        grain_input[0], grain_input[1], grain_input[2]
    );
    for (fi, &frame) in [7u32, 42u32].iter().enumerate() {
        if fi > 0 {
            out.push(',');
        }
        let expected = compute_grain_frame_expected(base_srgb, gw, gh, frame, grain_iso);
        let _ = write!(out, "{{\"frame\":{frame},\"expected\":");
        write_rgb_grid(out, &expected);
        out.push('}');
    }
    out.push_str("]}");
}

/// Appends `"rcas":{...}` covering post-TAA HDR-safe RCAS sharpening (`taa::rcas_sharpen`).
pub fn write_rcas_section(out: &mut String) {
    let (w, h) = (5usize, 5usize);
    let strength = 0.45f32;
    let mut inputs32 = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let bump = if x == 2 && y == 2 { 0.35f32 } else { 0.0 };
            let ridge = if x == 3 { 0.45f32 } else { 0.0 };
            inputs32.push([
                0.20 + 0.08 * x as f32 + bump + ridge,
                0.18 + 0.06 * y as f32 + 0.7 * bump,
                0.22 + 0.05 * ((x + y) % 3) as f32 + 0.5 * ridge,
            ]);
        }
    }
    let expected32 = rcas_sharpen(&inputs32, w, h, strength);
    let inputs64: Vec<[f64; 3]> = inputs32
        .iter()
        .map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
        .collect();
    let expected64: Vec<[f64; 3]> = expected32
        .iter()
        .map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
        .collect();
    let _ = write!(
        out,
        ",\"rcas\":{{\"width\":{w},\"height\":{h},\"strength\":{},\"inputs\":",
        f64::from(strength)
    );
    write_rgb_grid(out, &inputs64);
    out.push_str(",\"expected\":");
    write_rgb_grid(out, &expected64);
    out.push('}');
}
