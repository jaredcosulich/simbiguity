//! Measurable realism for every 3D demo: FLIP perceptual error against the
//! native reference path tracer (Andersson et al. 2020) plus fast plausibility
//! checks computed directly from the scene, encoded draw commands and G-buffer.

pub use crate::realism_demos::{check_cmd, evaluate_for_report, reference_cmd, run_cmd};
use crate::realism_image::RgbImage;

/// Default viewing density in pixels per degree (Andersson et al. 2020:
/// 0.7 m viewing distance, 3840 px across a 0.7 m display ≈ 67 ppd).
pub const DEFAULT_PPD: f64 = 67.0;

/// Default resolution for native realism scoring renders.
pub const DEFAULT_WIDTH: u32 = 128;
/// Default height for native realism scoring renders.
pub const DEFAULT_HEIGHT: u32 = 80;
/// Default samples per pixel for reference path-traced renders.
pub const DEFAULT_SAMPLES: u32 = 16;

// ---------------------------------------------------------------------------
// FLIP (Andersson et al. 2020): perceptual colour + feature difference metric
// ---------------------------------------------------------------------------

const D65_X: f64 = 0.950_47;
const D65_Y: f64 = 1.000_00;
const D65_Z: f64 = 1.088_83;

/// sRGB `0..=1` → linear light `0..=1` (IEC 61966-2-1).
pub fn srgb_to_linear(c: f64) -> f64 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_rgb_to_xyz(rgb: [f64; 3]) -> [f64; 3] {
    [
        0.412_456_4 * rgb[0] + 0.357_576_1 * rgb[1] + 0.180_437_5 * rgb[2],
        0.212_672_9 * rgb[0] + 0.715_152_2 * rgb[1] + 0.072_175_0 * rgb[2],
        0.019_333_9 * rgb[0] + 0.119_192_0 * rgb[1] + 0.950_304_1 * rgb[2],
    ]
}

fn xyz_to_ycxcz(xyz: [f64; 3]) -> [f64; 3] {
    let xn = xyz[0] / D65_X;
    let yn = xyz[1] / D65_Y;
    let zn = xyz[2] / D65_Z;
    [116.0 * yn - 16.0, 500.0 * (xn - yn), 200.0 * (yn - zn)]
}

fn ycxcz_to_xyz(yc: [f64; 3]) -> [f64; 3] {
    let yn = (yc[0] + 16.0) / 116.0;
    let xn = yc[1] / 500.0 + yn;
    let zn = yn - yc[2] / 200.0;
    [xn * D65_X, yn * D65_Y, zn * D65_Z]
}

fn lab_f(t: f64) -> f64 {
    const DELTA: f64 = 6.0 / 29.0;
    const DELTA3: f64 = DELTA * DELTA * DELTA;
    const FACTOR: f64 = 1.0 / (3.0 * DELTA * DELTA);
    let t = t.max(0.0);
    if t > DELTA3 {
        t.cbrt()
    } else {
        FACTOR * t + 4.0 / 29.0
    }
}

/// CIE L*a*b* with Andersson et al. 2020 Hunt adjustment (`a*`, `b*` scaled by
/// `0.01 * L*`).
fn xyz_to_hunt_lab(xyz: [f64; 3]) -> [f64; 3] {
    let fx = lab_f(xyz[0] / D65_X);
    let fy = lab_f(xyz[1] / D65_Y);
    let fz = lab_f(xyz[2] / D65_Z);
    let l = 116.0 * fy - 16.0;
    let a = 500.0 * (fx - fy);
    let b = 200.0 * (fy - fz);
    let hunt = 0.01 * l;
    [l, a * hunt, b * hunt]
}

/// HyAB perceptual distance between two L*a*b* colours:
/// `|L1 - L2| + hypot(a1 - a2, b1 - b2)`.
fn hyab(c1: [f64; 3], c2: [f64; 3]) -> f64 {
    (c1[0] - c2[0]).abs() + (c1[1] - c2[1]).hypot(c1[2] - c2[2])
}

/// Builds a 1D normalized Gaussian kernel (`sum == 1.0`).
fn gaussian_1d(sigma: f64) -> Vec<f64> {
    if sigma < 0.15 {
        return vec![1.0];
    }
    let radius = (3.0 * sigma).ceil() as isize;
    let mut k = Vec::with_capacity((2 * radius + 1) as usize);
    let inv_2s2 = 1.0 / (2.0 * sigma * sigma);
    let mut sum = 0.0;
    for i in -radius..=radius {
        let x = i as f64;
        let v = (-x * x * inv_2s2).exp();
        k.push(v);
        sum += v;
    }
    for v in &mut k {
        *v /= sum;
    }
    k
}

/// Builds a 1D Gaussian plus its normalized first and second derivatives for
/// the FLIP edge and point feature detectors.
fn feature_kernels(sigma: f64) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let s = sigma.max(0.7);
    let radius = (3.0 * s).ceil() as isize;
    let len = (2 * radius + 1) as usize;
    let s2 = s * s;
    let inv_2s2 = 1.0 / (2.0 * s2);

    let mut g = Vec::with_capacity(len);
    let mut g1 = Vec::with_capacity(len);
    let mut g2 = Vec::with_capacity(len);

    for i in -radius..=radius {
        let x = i as f64;
        let e = (-x * x * inv_2s2).exp();
        g.push(e);
        g1.push(-x * e / s2);
        g2.push((x * x / s2 - 1.0) * e / s2);
    }

    let sum_g: f64 = g.iter().sum();
    for v in &mut g {
        *v /= sum_g;
    }

    // Normalize 1st derivative so a unit step [0, 1] gives response 1.0.
    let pos_g1: f64 = g1.iter().filter(|&&v| v > 0.0).sum();
    if pos_g1 > 0.0 {
        for v in &mut g1 {
            *v /= pos_g1;
        }
    }

    // Shift 2nd derivative to zero mean so flat patches always produce 0.0,
    // then normalize positive lobe to 1.0.
    let mean_g2 = g2.iter().sum::<f64>() / len as f64;
    for v in &mut g2 {
        *v -= mean_g2;
    }
    let pos_g2: f64 = g2.iter().filter(|&&v| v > 0.0).sum();
    if pos_g2 > 0.0 {
        for v in &mut g2 {
            *v /= pos_g2;
        }
    }

    (g, g1, g2)
}

fn convolve_separable(src: &[f64], w: usize, h: usize, kx: &[f64], ky: &[f64]) -> Vec<f64> {
    let rx = (kx.len() / 2) as isize;
    let ry = (ky.len() / 2) as isize;
    let mut tmp = vec![0.0; w * h];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let mut acc = 0.0;
            for (ki, &kv) in kx.iter().enumerate() {
                let sx = (x as isize + ki as isize - rx).clamp(0, (w - 1) as isize) as usize;
                acc += src[row + sx] * kv;
            }
            tmp[row + x] = acc;
        }
    }
    let mut dst = vec![0.0; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut acc = 0.0;
            for (ki, &kv) in ky.iter().enumerate() {
                let sy = (y as isize + ki as isize - ry).clamp(0, (h - 1) as isize) as usize;
                acc += tmp[sy * w + x] * kv;
            }
            dst[y * w + x] = acc;
        }
    }
    dst
}

/// Applies a two-Gaussian spatial contrast-sensitivity filter (sum of weights = 1).
fn csf_filter(
    plane: &[f64],
    w: usize,
    h: usize,
    w1: f64,
    sigma1_px: f64,
    w2: f64,
    sigma2_px: f64,
) -> Vec<f64> {
    let k1 = gaussian_1d(sigma1_px);
    let k2 = gaussian_1d(sigma2_px);
    let b1 = convolve_separable(plane, w, h, &k1, &k1);
    let b2 = convolve_separable(plane, w, h, &k2, &k2);
    let inv = 1.0 / (w1 + w2);
    b1.iter()
        .zip(&b2)
        .map(|(&a, &b)| (w1 * a + w2 * b) * inv)
        .collect()
}

/// Converts an sRGB image into separate YCxCz opponent planes.
fn to_ycxcz_planes(img: &RgbImage) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let n = img.pixels.len();
    let mut y_p = Vec::with_capacity(n);
    let mut cx_p = Vec::with_capacity(n);
    let mut cz_p = Vec::with_capacity(n);
    for &px in &img.pixels {
        let lin = [
            srgb_to_linear(px[0]),
            srgb_to_linear(px[1]),
            srgb_to_linear(px[2]),
        ];
        let yc = xyz_to_ycxcz(linear_rgb_to_xyz(lin));
        y_p.push(yc[0]);
        cx_p.push(yc[1]);
        cz_p.push(yc[2]);
    }
    (y_p, cx_p, cz_p)
}

/// Filters YCxCz opponent planes with the Andersson et al. 2020 contrast
/// sensitivity functions (achromatic acuity sharpest, chromatic wider).
fn filter_ycxcz_csf(
    y: &[f64],
    cx: &[f64],
    cz: &[f64],
    w: usize,
    h: usize,
    ppd: f64,
) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let yf = csf_filter(y, w, h, 0.8562, 0.02 * ppd, 0.1438, 0.06 * ppd);
    let cxf = csf_filter(cx, w, h, 0.8056, 0.02 * ppd, 0.1944, 0.12 * ppd);
    let czf = csf_filter(cz, w, h, 0.6512, 0.04 * ppd, 0.3488, 0.25 * ppd);
    (yf, cxf, czf)
}

/// First- and second-derivative luminance feature responses (edges and points).
struct FeatureMaps {
    gx: Vec<f64>,
    gy: Vec<f64>,
    gxx: Vec<f64>,
    gyy: Vec<f64>,
}

/// Computes normalized luminance edge (1st derivative) and point (2nd
/// derivative) feature maps from an achromatic `Y` plane.
fn extract_feature_maps(y_plane: &[f64], w: usize, h: usize, ppd: f64) -> FeatureMaps {
    let yn: Vec<f64> = y_plane
        .iter()
        .map(|&v| ((v + 16.0) / 116.0).clamp(0.0, 1.0))
        .collect();
    let feat_sigma = (0.5 * 0.082 * ppd).min((w.min(h) as f64) * 0.25).max(0.7);
    let (g, g1, g2) = feature_kernels(feat_sigma);
    FeatureMaps {
        gx: convolve_separable(&yn, w, h, &g1, &g),
        gy: convolve_separable(&yn, w, h, &g, &g1),
        gxx: convolve_separable(&yn, w, h, &g2, &g),
        gyy: convolve_separable(&yn, w, h, &g, &g2),
    }
}

/// Combines CSF-filtered opponent colour differences (HyAB in Hunt L*a*b*) and
/// edge/point feature differences into per-pixel FLIP errors and their mean.
fn combine_flip_errors(
    ref_csf: (&[f64], &[f64], &[f64]),
    test_csf: (&[f64], &[f64], &[f64]),
    ref_feat: &FeatureMaps,
    test_feat: &FeatureMaps,
) -> (f64, Vec<f64>) {
    // Andersson et al. 2020 exponents and normalization:
    // HyAB(black, white) = 100.0 so black vs white maps to exact 1.0.
    const C_MAX: f64 = 100.0;
    const Q_C: f64 = 0.7;
    const Q_F: f64 = 0.5;
    let inv_sqrt2 = core::f64::consts::FRAC_1_SQRT_2;

    let n = ref_csf.0.len();
    let mut heatmap = Vec::with_capacity(n);
    let mut sum = 0.0;

    for i in 0..n {
        let r_lab = xyz_to_hunt_lab(ycxcz_to_xyz([ref_csf.0[i], ref_csf.1[i], ref_csf.2[i]]));
        let t_lab = xyz_to_hunt_lab(ycxcz_to_xyz([test_csf.0[i], test_csf.1[i], test_csf.2[i]]));
        let de_hyab = hyab(r_lab, t_lab);
        let de_c = (de_hyab / C_MAX).clamp(0.0, 1.0).powf(Q_C);

        let de_edge =
            (ref_feat.gx[i] - test_feat.gx[i]).hypot(ref_feat.gy[i] - test_feat.gy[i]) * inv_sqrt2;
        let de_point = (ref_feat.gxx[i] - test_feat.gxx[i])
            .hypot(ref_feat.gyy[i] - test_feat.gyy[i])
            * inv_sqrt2;
        let de_f = de_edge.max(de_point).clamp(0.0, 1.0).powf(Q_F);

        let err = if de_c <= 0.0 {
            0.0
        } else {
            de_c.powf(1.0 - de_f).clamp(0.0, 1.0)
        };
        heatmap.push(err);
        sum += err;
    }

    (sum / n as f64, heatmap)
}

/// Computes the **FLIP** perceptual image-difference metric (Andersson et al.
/// 2020) between `reference` and `test` using [`DEFAULT_PPD`].
///
/// Returns `(mean_error, heatmap)` where `mean_error ∈ [0, 1]` and `heatmap`
/// holds one per-pixel FLIP error in `[0, 1]` (`width × height`).
pub fn flip(reference: &RgbImage, test: &RgbImage) -> (f64, Vec<f64>) {
    flip_with_ppd(reference, test, DEFAULT_PPD)
}

/// Computes **FLIP** with an explicit pixels-per-degree (`ppd`) viewing scale.
pub fn flip_with_ppd(reference: &RgbImage, test: &RgbImage, ppd: f64) -> (f64, Vec<f64>) {
    assert_eq!(
        (reference.width, reference.height),
        (test.width, test.height),
        "FLIP requires equal image dimensions"
    );
    let w = reference.width as usize;
    let h = reference.height as usize;
    if w * h == 0 {
        return (0.0, Vec::new());
    }

    let ppd = ppd.max(1.0);
    let (ry, rcx, rcz) = to_ycxcz_planes(reference);
    let (ty, tcx, tcz) = to_ycxcz_planes(test);

    let (r_yf, r_cxf, r_czf) = filter_ycxcz_csf(&ry, &rcx, &rcz, w, h, ppd);
    let (t_yf, t_cxf, t_czf) = filter_ycxcz_csf(&ty, &tcx, &tcz, w, h, ppd);

    let ref_feat = extract_feature_maps(&ry, w, h, ppd);
    let test_feat = extract_feature_maps(&ty, w, h, ppd);

    combine_flip_errors(
        (&r_yf, &r_cxf, &r_czf),
        (&t_yf, &t_cxf, &t_czf),
        &ref_feat,
        &test_feat,
    )
}
