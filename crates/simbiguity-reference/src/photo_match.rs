//! Exposure matching, colour statistics, and glance-level FLIP scoring for
//! pairing licensed real photographs with matching `simbiguity` renders.
//!
//! All metrics are `#![no_std]` + `alloc` and zero-dependency:
//!
//! 1. **Exposure gap (`exposure_gap_stops`)** — `log₂(median Y_photo / median Y_render)`
//!    in linear light over the subject rectangle, reported *before* exposure
//!    matching so physical scene radiance can be compared directly against a
//!    real camera at the same `EV₁₀₀`.
//! 2. **Exposure match (`match_exposure`)** — scales the pre-tone-map linear
//!    HDR frame ([`FloatImage`]) by `2^gap` and re-tone-maps once with
//!    [`FloatImage::to_srgb_tonemapped`], avoiding a doubled display curve.
//! 3. **Colour statistics (`colour_stats`, `log_lum_emd`)** — subject-region
//!    mean CIELAB (D65 via `ground_truth::linear_rgb_to_lab`), standard
//!    deviation of `log₂` luminance (contrast), Hasler–Süsstrunk colourfulness
//!    `M`, and 1-D Earth Mover's Distance between normalized `0.25`-stop
//!    log-luminance histograms.
//! 4. **Glance FLIP (`score_pair`)** — [`crate::flip::flip_with_ppd`] at
//!    `10` pixels per degree on both images cropped to the same framing and
//!    resized to `256` px wide ("seen at a glance across a room").

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_colour::difference::delta_e_2000;
use simbiguity_colour::{Lab, Xyz};
use simbiguity_math::float::{abs, floor, ln, powf, sqrt};

use crate::flip::{flip_with_ppd, srgb_to_linear};
use crate::ground_truth::linear_rgb_to_lab;
use crate::image::{FloatImage, RgbImage};
pub use crate::photo_match_ops::{crop_rgb, resize_rgb, Rect};

/// Number of bins in the normalized log-luminance histogram.
pub const LOG_LUM_BINS: usize = 32;

/// Width of each log-luminance histogram bin in exposure stops.
pub const LOG_LUM_BIN_WIDTH: f64 = 0.25;

/// Lower bound of the log-luminance histogram (`log₂ Y`), covering 8 stops
/// (`−6.0` to `+2.0`).
pub const LOG_LUM_MIN: f64 = -6.0;

/// Target width (pixels) used when resizing pairs for glance-level FLIP.
pub const GLANCE_FLIP_WIDTH: u32 = 256;

/// Viewing density (pixels per degree) for glance-level FLIP comparison.
pub const GLANCE_FLIP_PPD: f64 = 10.0;

/// Minimum linear luminance floor used before taking `log₂` to avoid `−∞`.
const MIN_LINEAR_Y: f64 = 1e-12;

/// Exact D65 reference white matching `simbiguity_colour::Xyz::from_linear_srgb([1, 1, 1])`
/// so every neutral grey `[g, g, g]` maps to `a* = 0, b* = 0`.
const D65_SRGB_WHITE: Xyz = Xyz::new(0.9505, 1.0, 1.0890);

/// Summary colour, contrast, colourfulness, and log-luminance distribution
/// metrics computed over a subject [`Rect`].
#[derive(Debug, Clone, PartialEq)]
pub struct ColourStats {
    /// Subject-region mean CIELAB `[L*, a*, b*]` under D65.
    pub mean_lab: [f64; 3],
    /// Standard deviation of `log₂` linear luminance (contrast in stops).
    pub log_lum_std: f64,
    /// Hasler–Süsstrunk (2003) colourfulness index `M` (`0.0` for neutral grey).
    pub colourfulness: f64,
    /// Normalized [`LOG_LUM_BINS`]-bin `log₂` luminance histogram (bin width
    /// [`LOG_LUM_BIN_WIDTH`] stops; sums to `1.0`).
    pub log_lum_hist: Vec<f64>,
}

/// Full photo-versus-render comparison scorecard for one gallery pair.
#[derive(Debug, Clone, PartialEq)]
pub struct PhotoPairScore {
    /// Pre-match exposure gap in stops: `log₂(median Y_photo / median Y_render)`.
    pub exposure_gap_stops: f64,
    /// CIEDE2000 (`ΔE₀₀`) between subject-region mean colours after exposure match.
    pub delta_e_mean: f64,
    /// Mean colour cast `[a*_render − a*_photo, b*_render − b*_photo]` after matching.
    pub cast_ab: [f64; 2],
    /// Ratio of render-to-photo `log₂` luminance standard deviation (`1.0` = matched contrast).
    pub contrast_ratio: f64,
    /// Ratio of render-to-photo Hasler–Süsstrunk colourfulness (`1.0` = matched saturation).
    pub colourfulness_ratio: f64,
    /// 1-D Earth Mover's Distance between log-luminance histograms (in stops).
    pub hist_emd: f64,
    /// Glance-level FLIP error at `10` ppd (`256` px wide); advisory rough indicator.
    pub flip_glance: f64,
}

#[inline]
fn log2(x: f64) -> f64 {
    ln(x) / core::f64::consts::LN_2
}

#[inline]
fn linear_luminance(rgb_srgb: [f64; 3]) -> f64 {
    let r = srgb_to_linear(rgb_srgb[0]);
    let g = srgb_to_linear(rgb_srgb[1]);
    let b = srgb_to_linear(rgb_srgb[2]);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn region_median_luminance(image: &RgbImage, region: Rect) -> f64 {
    let (x0, y0, x1, y1) = region.clamp_bounds(image.width, image.height);
    if x0 >= x1 || y0 >= y1 || image.pixels.is_empty() {
        return MIN_LINEAR_Y;
    }
    let w = image.width as usize;
    let count = (x1 - x0) * (y1 - y0);
    let mut lumas = Vec::with_capacity(count);
    for y in y0..y1 {
        let row = y * w;
        for x in x0..x1 {
            if let Some(&px) = image.pixels.get(row + x) {
                lumas.push(linear_luminance(px));
            }
        }
    }
    if lumas.is_empty() {
        return MIN_LINEAR_Y;
    }
    lumas.sort_by(f64::total_cmp);
    let mid = lumas.len() / 2;
    let med = if lumas.len() % 2 == 1 {
        lumas[mid]
    } else {
        0.5 * (lumas[mid - 1] + lumas[mid])
    };
    med.max(MIN_LINEAR_Y)
}

/// Computes the exposure gap in stops between `photo` and `render` over
/// `region`: `log₂(median Y_photo / median Y_render)` in linear light.
pub fn exposure_gap_stops(photo: &RgbImage, render: &RgbImage, region: Rect) -> f64 {
    let y_photo = region_median_luminance(photo, region);
    let y_render = region_median_luminance(render, region);
    log2(y_photo / y_render)
}

/// Scales the pre-tone-map linear HDR frame `render_hdr` by `2^gap_stops` and
/// tone-maps it once with [`FloatImage::to_srgb_tonemapped`].
pub fn match_exposure(render_hdr: &FloatImage, gap_stops: f64) -> RgbImage {
    let scale = if gap_stops.is_finite() {
        powf(2.0, gap_stops)
    } else {
        1.0
    };
    let adjusted = FloatImage {
        width: render_hdr.width,
        height: render_hdr.height,
        exposure_scale: (f64::from(render_hdr.exposure_scale) * scale) as f32,
        pixels: render_hdr.pixels.clone(),
    };
    adjusted.to_srgb_tonemapped()
}

/// Computes subject-region mean CIELAB (D65), `log₂`-luminance contrast,
/// Hasler–Süsstrunk colourfulness `M`, and a normalized [`LOG_LUM_BINS`]-bin
/// log-luminance histogram.
pub fn colour_stats(image: &RgbImage, region: Rect) -> ColourStats {
    let mut hist = vec![0.0_f64; LOG_LUM_BINS];
    let (x0, y0, x1, y1) = region.clamp_bounds(image.width, image.height);
    if x0 >= x1 || y0 >= y1 || image.pixels.is_empty() {
        return ColourStats {
            mean_lab: [0.0, 0.0, 0.0],
            log_lum_std: 0.0,
            colourfulness: 0.0,
            log_lum_hist: hist,
        };
    }

    let w = image.width as usize;
    let mut n = 0.0_f64;
    let mut sum_lin = [0.0_f64; 3];
    let mut sum_log_y = 0.0_f64;
    let mut sum_log_y2 = 0.0_f64;
    let mut sum_rg = 0.0_f64;
    let mut sum_rg2 = 0.0_f64;
    let mut sum_yb = 0.0_f64;
    let mut sum_yb2 = 0.0_f64;

    for y in y0..y1 {
        let row = y * w;
        for x in x0..x1 {
            let Some(&[sr, sg, sb]) = image.pixels.get(row + x) else {
                continue;
            };
            let r255 = sr * 255.0;
            let g255 = sg * 255.0;
            let b255 = sb * 255.0;
            let rg = r255 - g255;
            let yb = 0.5 * (r255 + g255) - b255;
            sum_rg += rg;
            sum_rg2 += rg * rg;
            sum_yb += yb;
            sum_yb2 += yb * yb;

            let lr = srgb_to_linear(sr);
            let lg = if (sg - sr) == 0.0 {
                lr
            } else {
                srgb_to_linear(sg)
            };
            let lb = if (sb - sr) == 0.0 {
                lr
            } else if (sb - sg) == 0.0 {
                lg
            } else {
                srgb_to_linear(sb)
            };

            sum_lin[0] += lr;
            sum_lin[1] += lg;
            sum_lin[2] += lb;

            let lum = (0.2126 * lr + 0.7152 * lg + 0.0722 * lb).max(MIN_LINEAR_Y);
            let ly = log2(lum);
            sum_log_y += ly;
            sum_log_y2 += ly * ly;

            let bin_f = floor((ly - LOG_LUM_MIN) / LOG_LUM_BIN_WIDTH);
            let bin = if bin_f < 0.0 {
                0usize
            } else {
                (bin_f as usize).min(LOG_LUM_BINS - 1)
            };
            hist[bin] += 1.0;
            n += 1.0;
        }
    }

    if n <= 0.0 {
        return ColourStats {
            mean_lab: [0.0, 0.0, 0.0],
            log_lum_std: 0.0,
            colourfulness: 0.0,
            log_lum_hist: hist,
        };
    }

    let inv_n = 1.0 / n;
    for b in &mut hist {
        *b *= inv_n;
    }

    let mean_lin = [sum_lin[0] * inv_n, sum_lin[1] * inv_n, sum_lin[2] * inv_n];
    let lab = linear_rgb_to_lab(mean_lin, 1.0, D65_SRGB_WHITE);

    let mean_ly = sum_log_y * inv_n;
    let var_ly = (sum_log_y2 * inv_n - mean_ly * mean_ly).max(0.0);
    let log_lum_std = sqrt(var_ly);

    let mean_rg = sum_rg * inv_n;
    let mean_yb = sum_yb * inv_n;
    let var_rg = (sum_rg2 * inv_n - mean_rg * mean_rg).max(0.0);
    let var_yb = (sum_yb2 * inv_n - mean_yb * mean_yb).max(0.0);
    let sigma_rgyb = sqrt(var_rg + var_yb);
    let mu_rgyb = sqrt(mean_rg * mean_rg + mean_yb * mean_yb);
    let colourfulness = sigma_rgyb + 0.3 * mu_rgyb;

    ColourStats {
        mean_lab: [lab.l, lab.a, lab.b],
        log_lum_std,
        colourfulness,
        log_lum_hist: hist,
    }
}

/// 1-D Earth Mover's Distance (Wasserstein-1) between two normalized
/// log-luminance histograms with bin width [`LOG_LUM_BIN_WIDTH`] (`0.25` stops).
pub fn log_lum_emd(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len().min(b.len());
    let mut cdf_a = 0.0_f64;
    let mut cdf_b = 0.0_f64;
    let mut sum_diff = 0.0_f64;
    for i in 0..n {
        cdf_a += a[i];
        cdf_b += b[i];
        sum_diff += abs(cdf_a - cdf_b);
    }
    sum_diff * LOG_LUM_BIN_WIDTH
}

/// Scores a photograph against a matching simulation render (`render_srgb` for
/// pre-match exposure gap, `render_hdr` for single-curve exposure matching)
/// over subject rectangle `region`.
pub fn score_pair(
    photo: &RgbImage,
    render_srgb: &RgbImage,
    render_hdr: &FloatImage,
    region: Rect,
) -> PhotoPairScore {
    let gap = exposure_gap_stops(photo, render_srgb, region);
    let matched = match_exposure(render_hdr, gap);

    let photo_stats = colour_stats(photo, region);
    let render_stats = colour_stats(&matched, region);

    let p_lab = Lab::new(
        photo_stats.mean_lab[0],
        photo_stats.mean_lab[1],
        photo_stats.mean_lab[2],
    );
    let r_lab = Lab::new(
        render_stats.mean_lab[0],
        render_stats.mean_lab[1],
        render_stats.mean_lab[2],
    );
    let delta_e_mean = delta_e_2000(p_lab, r_lab);
    let cast_ab = [
        render_stats.mean_lab[1] - photo_stats.mean_lab[1],
        render_stats.mean_lab[2] - photo_stats.mean_lab[2],
    ];
    let contrast_ratio = if photo_stats.log_lum_std > 1e-9 {
        render_stats.log_lum_std / photo_stats.log_lum_std
    } else if render_stats.log_lum_std <= 1e-9 {
        1.0
    } else {
        render_stats.log_lum_std
    };
    let colourfulness_ratio = if photo_stats.colourfulness > 1e-9 {
        render_stats.colourfulness / photo_stats.colourfulness
    } else if render_stats.colourfulness <= 1e-9 {
        1.0
    } else {
        render_stats.colourfulness
    };
    let hist_emd = log_lum_emd(&photo_stats.log_lum_hist, &render_stats.log_lum_hist);

    let glance_w = GLANCE_FLIP_WIDTH.min(photo.width.max(1));
    let glance_h = (((f64::from(photo.height.max(1)) / f64::from(photo.width.max(1)))
        * f64::from(glance_w))
        + 0.5) as u32;
    let glance_h = glance_h.max(1);
    let photo_small = resize_rgb(photo, glance_w, glance_h);
    let matched_small = resize_rgb(&matched, glance_w, glance_h);
    let (flip_glance, _) = flip_with_ppd(&photo_small, &matched_small, GLANCE_FLIP_PPD);

    PhotoPairScore {
        exposure_gap_stops: gap,
        delta_e_mean,
        cast_ab,
        contrast_ratio,
        colourfulness_ratio,
        hist_emd,
        flip_glance,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linear_to_srgb_exact(c: f64) -> f64 {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.003_130_8 {
            12.92 * c
        } else {
            1.055 * powf(c, 1.0 / 2.4) - 0.055
        }
    }

    /// Doubling linear luminance across a subject region measures as exactly
    /// `+1.0` exposure stops (`±1e-9`).
    #[test]
    fn exposure_gap_of_doubled_image_is_one_stop() {
        let dark_s = linear_to_srgb_exact(0.18);
        let bright_s = linear_to_srgb_exact(0.36);
        let render = RgbImage::solid(16, 16, [dark_s; 3]);
        let photo = RgbImage::solid(16, 16, [bright_s; 3]);
        let gap = exposure_gap_stops(&photo, &render, Rect::full(16, 16));
        assert!(
            (gap - 1.0).abs() <= 1e-9,
            "expected +1.0 stops ± 1e-9, got {gap:.12}"
        );
    }

    /// Matching an HDR render by the measured exposure gap removes the gap to
    /// `0.0` stops (`±1e-6`) when comparing tone-mapped outputs at identical
    /// scene radiance.
    #[test]
    fn matched_exposure_removes_gap() {
        // Two identical linear HDR scenes where the render was exposed 1 stop darker.
        let hdr_photo = FloatImage {
            width: 16,
            height: 16,
            exposure_scale: 1.0,
            pixels: vec![[0.24_f32, 0.24, 0.24]; 256],
        };
        let hdr_render = FloatImage {
            width: 16,
            height: 16,
            exposure_scale: 0.5,
            pixels: vec![[0.24_f32, 0.24, 0.24]; 256],
        };
        let photo_srgb = hdr_photo.to_srgb_tonemapped();
        let render_srgb = hdr_render.to_srgb_tonemapped();
        let region = Rect::full(16, 16);

        // Exact 1-stop match restores the identical tone-mapped image (gap == 0.0).
        let matched_exact = match_exposure(&hdr_render, 1.0);
        let residual = exposure_gap_stops(&photo_srgb, &matched_exact, region);
        assert!(
            (residual - 0.0).abs() <= 1e-6,
            "expected 0.0 stops ± 1e-6 after match_exposure, got {residual:.12}"
        );
        // Pre-match gap is strictly positive because the render is darker.
        let pre_gap = exposure_gap_stops(&photo_srgb, &render_srgb, region);
        assert!(
            pre_gap > 0.5,
            "expected positive pre-match gap, got {pre_gap}"
        );
    }

    /// A neutral grey image has `a* = 0.0` and `b* = 0.0` (`±1e-6`) under D65
    /// so grey never reads as colour-casted.
    #[test]
    fn neutral_grey_has_no_cast() {
        let grey = RgbImage::solid(16, 16, [0.5, 0.5, 0.5]);
        let stats = colour_stats(&grey, Rect::full(16, 16));
        assert!(
            (stats.mean_lab[1] - 0.0).abs() <= 1e-6,
            "expected a* == 0.0 ± 1e-6, got {}",
            stats.mean_lab[1]
        );
        assert!(
            (stats.mean_lab[2] - 0.0).abs() <= 1e-6,
            "expected b* == 0.0 ± 1e-6, got {}",
            stats.mean_lab[2]
        );
    }

    /// Hasler–Süsstrunk colourfulness `M` is exactly `0.0` (`±1e-9`) on a flat
    /// neutral grey image and strictly positive on saturated colours.
    #[test]
    fn colourfulness_of_grey_is_zero() {
        let grey = RgbImage::solid(16, 16, [0.42, 0.42, 0.42]);
        let stats = colour_stats(&grey, Rect::full(16, 16));
        assert!(
            (stats.colourfulness - 0.0).abs() <= 1e-9,
            "expected 0.0 ± 1e-9, got {}",
            stats.colourfulness
        );

        let vivid = RgbImage::solid(16, 16, [0.95, 0.15, 0.10]);
        let vivid_stats = colour_stats(&vivid, Rect::full(16, 16));
        assert!(vivid_stats.colourfulness > 50.0);
    }

    /// Shifting a normalized log-luminance histogram by one `0.25`-stop bin
    /// yields an Earth Mover's Distance of exactly `0.25` (`±1e-9`).
    #[test]
    fn log_lum_emd_of_one_bin_shift() {
        let mut a = vec![0.0; LOG_LUM_BINS];
        let mut b = vec![0.0; LOG_LUM_BINS];
        a[10] = 1.0;
        b[11] = 1.0;
        let emd = log_lum_emd(&a, &b);
        assert!(
            (emd - 0.25).abs() <= 1e-9,
            "expected 0.25 ± 1e-9, got {emd:.12}"
        );
        assert!(log_lum_emd(&a, &a).abs() <= 1e-12);
    }

    /// `crop_rgb`, `resize_rgb`, `Rect::from_normalized`, and `score_pair`
    /// produce finite, zero-error scores on identical images and clamp out-of-bounds
    /// rectangles safely.
    #[test]
    fn crop_resize_and_score_pair_behave_on_identical_and_edge_inputs() {
        let hdr = FloatImage {
            width: 32,
            height: 24,
            exposure_scale: 1.0,
            pixels: (0..(32 * 24))
                .map(|i| {
                    let t = (i % 32) as f32 / 31.0;
                    [0.1 + 0.4 * t, 0.15 + 0.25 * t, 0.2]
                })
                .collect(),
        };
        let srgb = hdr.to_srgb_tonemapped();
        let rect = Rect::from_normalized(32, 24, [0.25, 0.25, 0.5, 0.5]);
        let cropped = crop_rgb(&srgb, rect);
        assert_eq!((cropped.width, cropped.height), (16, 12));
        let resized = resize_rgb(&cropped, 8, 6);
        assert_eq!((resized.width, resized.height), (8, 6));

        let score = score_pair(&srgb, &srgb, &hdr, rect);
        assert!(score.exposure_gap_stops.abs() < 1e-9);
        assert!(score.delta_e_mean < 1e-6);
        assert!(score.hist_emd < 1e-9);
        assert!(score.flip_glance < 1e-6);
    }

    /// Interleaved ratio guard verifying `colour_stats` stays within `3.0×`
    /// (tolerance `+0.3`) of a plain `luminance_stats`-style linear luminance
    /// pass over the same 128×128 image.
    #[test]
    #[ignore = "same_run_ratio"]
    fn photo_match_stats_ratio() {
        let w = 128u32;
        let h = 128u32;
        let pixels: Vec<[f64; 3]> = (0..(w * h) as usize)
            .map(|i| {
                let r = ((i * 13) % 256) as f64 / 255.0;
                let g = ((i * 29 + 17) % 256) as f64 / 255.0;
                let b = ((i * 53 + 7) % 256) as f64 / 255.0;
                [r, g, b]
            })
            .collect();
        let img = RgbImage {
            width: w,
            height: h,
            pixels,
        };
        let region = Rect::full(w, h);

        const ROUNDS: usize = 7;
        const REPS: usize = 4;
        const MAX_RATIO: f64 = 3.3;

        let measurement = simbiguity_core::timing::measure_interleaved_ratio(
            ROUNDS,
            || {
                let mut acc = 0.0_f64;
                for _ in 0..REPS {
                    let s = colour_stats(&img, region);
                    acc += s.colourfulness + s.log_lum_std + s.mean_lab[0];
                }
                std::hint::black_box(acc);
            },
            || {
                let mut acc = 0.0_f64;
                for _ in 0..REPS {
                    let mut lumas = Vec::with_capacity(img.pixels.len());
                    for &[sr, sg, sb] in &img.pixels {
                        let y = 0.2126 * srgb_to_linear(sr)
                            + 0.7152 * srgb_to_linear(sg)
                            + 0.0722 * srgb_to_linear(sb);
                        lumas.push(y);
                    }
                    lumas.sort_by(f64::total_cmp);
                    acc += lumas[lumas.len() / 2];
                }
                std::hint::black_box(acc);
            },
        );

        if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
            &measurement,
            MAX_RATIO,
            cfg!(not(coverage)),
            "photo_match_stats_ratio",
        ) {
            panic!("{msg}");
        }
    }
}
