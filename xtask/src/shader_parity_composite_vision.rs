//! Exact `f64` Rust reference emitters for the night-vision stages of
//! `site/js/shaders/composite.frag` (`perceive`, CIE 191 mesopic blend,
//! Purkinje shift, and acuity blur with and without bloom).

use std::fmt::Write as _;

use simbiguity_render::bloom::{tent, Image};
use simbiguity_render::vision::{blur_radius_px, perceive, photopic_luminance};

use crate::shader_parity_json::write_rgb_grid;

/// Packs a row-major RGB slice into three per-channel [`Image`] buffers for bilinear sampling.
pub fn rgb_grid_to_images(inputs: &[[f64; 3]], width: usize, height: usize) -> [Image; 3] {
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
    img_ch
}

/// Applies the 4-tap diagonal night-vision acuity blur to `cd` in-place when
/// `blur_radius_px(photopic_luminance(*cd), ppd) > 0.25`.
pub fn apply_acuity_blur(
    img_ch: &[Image; 3],
    uv: [f64; 2],
    size: [usize; 2],
    scene: [f64; 3],
    cd: &mut [f64; 3],
    blur_scale: f64,
    ppd: f64,
) {
    let r = blur_radius_px(photopic_luminance(*cd), ppd);
    if r <= 0.25 {
        return;
    }
    let dx = r / size[0] as f64;
    let dy = r / size[1] as f64;
    for c in 0..3 {
        let around = img_ch[c].sample(uv[0] + dx, uv[1] + dy)
            + img_ch[c].sample(uv[0] - dx, uv[1] + dy)
            + img_ch[c].sample(uv[0] + dx, uv[1] - dy)
            + img_ch[c].sample(uv[0] - dx, uv[1] - dy);
        cd[c] += (around * 0.25 - scene[c]) * blur_scale;
    }
}

/// Appends `"visionPerceive":{...}` covering CIE 191 mesopic photometry,
/// Purkinje shift, negative-scotopic red clamping, out-of-gamut clamping,
/// and exact mesopic regime boundaries (`0.005` and `5.0 cd/m²`).
pub fn write_vision_perceive_section(out: &mut String) {
    let inv_exp = 0.01;
    let at_lum = |rgb: [f64; 3], lp: f64| -> [f64; 3] {
        let k = lp / photopic_luminance(rgb);
        rgb.map(|c| c * k)
    };
    // Colour-chart red & blue patches from `vision.rs::tests`, equal photopic luminance 1e-4 cd/m².
    let purkinje_red = at_lum([0.429, 0.037, 0.045], 1e-4);
    let purkinje_blue = at_lum([0.040, 0.047, 0.305], 1e-4);
    let cd_inputs: Vec<[f64; 3]> = vec![
        [0.0, 0.0, 0.0],            // 0: black (lp == 0 guard)
        [0.002, 0.0, 0.0],          // 1: pure red (dot(SCOTOPIC, rgb) < 0 clamp)
        [-0.005, 0.02, 0.01],       // 2: negative channel with positive lp (max(rgb, 0) clamp)
        [-0.1, -0.2, -0.3],         // 3: all-negative channels (max(lp, 0) clamp)
        purkinje_red,               // 4: Purkinje colour-chart red at 1e-4 cd/m²
        purkinje_blue,              // 5: Purkinje colour-chart blue at 1e-4 cd/m²
        [0.0004, 0.00003, 0.00004], // 6: dim reddish scotopic
        [0.00004, 0.00005, 0.0003], // 7: dim bluish scotopic
        [0.001, 0.001, 0.001],      // 8: scotopic grey (m == 0)
        [0.004, 0.004, 0.004],      // 9: below MESOPIC_LOW (0.005 cd/m²)
        [0.008, 0.005, 0.003],      // 10: just above MESOPIC_LOW (low mesopic)
        [0.08, 0.04, 0.02],         // 11: lower mesopic
        [0.4, 0.2, 0.1],            // 12: mid mesopic
        [1.5, 0.8, 0.3],            // 13: upper mesopic
        [4.5, 4.5, 4.5],            // 14: just below MESOPIC_HIGH (5.0 cd/m²)
        [30.0, 12.0, 4.0],          // 15: photopic daylight (m == 1 pass-through)
    ];
    let width = cd_inputs.len();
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
        ",\"visionPerceive\":{{\"width\":{width},\"height\":1,\"invExposure\":{inv_exp},\"ppd\":2.0,\"indices\":{{\"black\":0,\"pureRed\":1,\"negChannel\":2,\"allNeg\":3,\"purkinjeRed\":4,\"purkinjeBlue\":5,\"belowMesopicLow\":9,\"aboveMesopicLow\":10,\"belowMesopicHigh\":14,\"photopic\":15}},\"inputs\":"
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
    let img_ch = rgb_grid_to_images(inputs, width, height);
    let mut expected = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let uv = [
                (x as f64 + 0.5) / width as f64,
                (y as f64 + 0.5) / height as f64,
            ];
            let scene = inputs[y * width + x];
            let mut cd = scene.map(|c| c * inv_exp);
            apply_acuity_blur(
                &img_ch,
                uv,
                [width, height],
                scene,
                &mut cd,
                inv_exp * 0.8,
                ppd,
            );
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

/// Evaluates bloom composite + night-vision acuity blur + `perceive` across a
/// `scene_size[0] × scene_size[1]` image with bloom `u1` (`u1_size[0] × u1_size[1]`) at `strength`.
pub fn compute_vision_blur_with_bloom_expected(
    scene_inputs: &[[f64; 3]],
    u1_inputs: &[[f64; 3]],
    scene_size: [usize; 2],
    u1_size: [usize; 2],
    strength: f64,
    inv_exp: f64,
    ppd: f64,
) -> Vec<[f64; 3]> {
    let [width, height] = scene_size;
    let [u1w, u1h] = u1_size;
    let img_ch = rgb_grid_to_images(scene_inputs, width, height);
    let u1_imgs = rgb_grid_to_images(u1_inputs, u1w, u1h);
    let blur_scale = (1.0 - strength) * inv_exp * 0.8;
    let mut expected = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let uv = [
                (x as f64 + 0.5) / width as f64,
                (y as f64 + 0.5) / height as f64,
            ];
            let scene = scene_inputs[y * width + x];
            let light: [f64; 3] = core::array::from_fn(|c| {
                scene[c] * (1.0 - strength) + tent(&u1_imgs[c], uv[0], uv[1])
            });
            let mut cd = light.map(|c| c * inv_exp);
            apply_acuity_blur(&img_ch, uv, scene_size, scene, &mut cd, blur_scale, ppd);
            expected.push(perceive(cd).map(|c| c / inv_exp));
        }
    }
    expected
}

/// Appends `"visionBlurMixed":{...}` for a 16×16 mixed photopic-lamp (`r == 0`,
/// unblurred) + scotopic-edge (`r > 0.25`, blurred) image with nonzero bloom
/// fraction (`u_pass.x = 0.25`), exercising both the `r > 0.25` cutoff and
/// `(1.0 - u_pass.x)` blur scaling.
pub fn write_vision_blur_mixed_section(out: &mut String) {
    let width = 16usize;
    let height = 16usize;
    let u1w = 8usize;
    let u1h = 8usize;
    let strength = 0.25;
    let inv_exp = 2.0;
    let ppd = 40.0;
    let mut scene = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let rgb = if y >= height / 2 {
                if x < width / 2 {
                    [6.0, 5.0, 4.0]
                } else {
                    [9.0, 8.0, 7.0]
                }
            } else if x < width / 2 {
                [0.004, 0.003, 0.002]
            } else {
                [0.0005, 0.001, 0.0015]
            };
            scene.push(rgb);
        }
    }
    let mut u1 = Vec::with_capacity(u1w * u1h);
    for y in 0..u1h {
        for _x in 0..u1w {
            let rgb = if y >= u1h / 2 {
                [0.4, 0.35, 0.3]
            } else {
                [0.0004, 0.0003, 0.0002]
            };
            u1.push(rgb);
        }
    }
    let expected = compute_vision_blur_with_bloom_expected(
        &scene,
        &u1,
        [width, height],
        [u1w, u1h],
        strength,
        inv_exp,
        ppd,
    );
    let _ = write!(
        out,
        ",\"visionBlurMixed\":{{\"width\":{width},\"height\":{height},\"u1Width\":{u1w},\"u1Height\":{u1h},\"strength\":{strength},\"invExposure\":{inv_exp},\"ppd\":{ppd},\"scene\":"
    );
    write_rgb_grid(out, &scene);
    out.push_str(",\"u1\":");
    write_rgb_grid(out, &u1);
    out.push_str(",\"expected\":");
    write_rgb_grid(out, &expected);
    out.push('}');
}
