//! High-frequency detail energy, temporal stability, and periodic texture
//! repetition metrics that complement **FLIP** on full-resolution renders.
//!
//! - [`detail_energy`] / [`detail_energy_report`] — two-band Difference-of-Gaussians
//!   (DoG) luminance band-pass difference between a rendered frame and its
//!   high-sample reference, revealing missing micro-texture and geometric detail
//!   (e.g. low-resolution wall textures or overly soft geometry) that low-res
//!   colour averages hide.
//! - [`temporal_stability`] / [`temporal_stability_report`] — mean per-pixel
//!   frame-to-frame change over `N` still-camera frames, exposing TAA shimmer,
//!   shadow swimming, and horizon flicker.
//! - [`texture_repetition_score`] — normalised off-origin 2D spatial
//!   autocorrelation peak of high-pass luminance, flagging visible tiled-texture
//!   repetition ("looks-like-CG" plausibility check).

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::float::{abs, sqrt};

use crate::flip::{convolve_separable, gaussian_1d};
use crate::image::RgbImage;

/// Target reference image width in pixels for full-resolution flagship scoring.
pub const REFERENCE_WIDTH: u32 = 1280;
/// Target reference image height in pixels for full-resolution flagship scoring.
pub const REFERENCE_HEIGHT: u32 = 720;
/// Minimum samples per pixel for high-sample WebGPU path-traced references.
pub const REFERENCE_SAMPLES: u32 = 1024;

/// Fine high-frequency DoG band `(sigma_fine, sigma_coarse)` in pixels.
const FINE_BAND: (f64, f64) = (0.7, 1.8);
/// Medium detail DoG band `(sigma_fine, sigma_coarse)` in pixels.
const MID_BAND: (f64, f64) = (1.8, 4.5);

/// Detailed breakdown of high-frequency detail energy between a reference and
/// a test frame.
#[derive(Debug, Clone, PartialEq)]
pub struct DetailEnergyReport {
    /// Mean absolute multi-scale band-pass difference in `[0, 1]` (`0.0` for
    /// identical frames; higher when `test` lacks or misplaces detail present
    /// in `reference`).
    pub score: f64,
    /// Root-mean-square high-frequency band-pass energy of `reference`.
    pub ref_rms: f64,
    /// Root-mean-square high-frequency band-pass energy of `test`.
    pub test_rms: f64,
    /// Non-negative missing-detail energy (`(ref_rms - test_rms).max(0.0)`).
    pub deficit: f64,
    /// Ratio `test_rms / ref_rms` (`1.0` when `ref_rms` is zero).
    pub energy_ratio: f64,
    /// Per-pixel absolute band-pass difference (`width × height`).
    pub diff_map: Vec<f64>,
}

/// Detailed breakdown of temporal stability across a sequence of still-camera
/// frames.
#[derive(Debug, Clone, PartialEq)]
pub struct TemporalStabilityReport {
    /// Mean per-pixel RGB L1 change averaged across all consecutive frame pairs
    /// (`0.0` = perfectly rock-steady; higher = more flicker / shimmer).
    pub mean_delta: f64,
    /// Peak per-pixel RGB L1 change observed in any consecutive pair.
    pub max_pixel_delta: f64,
    /// Share of pixel transitions exceeding one 8-bit step (`> 1 / 255`).
    pub flickering_fraction: f64,
    /// Number of consecutive frame pairs evaluated (`frames.len().saturating_sub(1)`).
    pub pairs_evaluated: usize,
}

/// Extracts Rec. 709 perceptual sRGB luminance in `[0, 1]` for every pixel.
pub(crate) fn luminance_plane(img: &RgbImage) -> Vec<f64> {
    img.pixels
        .iter()
        .map(|&[r, g, b]| (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0))
        .collect()
}

/// Applies a separable Difference-of-Gaussians band-pass filter to `plane`.
fn bandpass_plane(
    plane: &[f64],
    w: usize,
    h: usize,
    sigma_fine: f64,
    sigma_coarse: f64,
) -> Vec<f64> {
    let kf = gaussian_1d(sigma_fine);
    let kc = gaussian_1d(sigma_coarse);
    let fine = convolve_separable(plane, w, h, &kf, &kf);
    let coarse = convolve_separable(plane, w, h, &kc, &kc);
    fine.iter().zip(&coarse).map(|(&a, &b)| a - b).collect()
}

/// Computes root-mean-square energy of a scalar plane.
fn rms(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = values.iter().map(|&v| v * v).sum();
    sqrt(sum_sq / values.len() as f64)
}

/// Computes the two-band high-frequency detail-energy comparison between
/// `reference` and `test`.
///
/// Dimensions must match; empty images return an all-zero [`DetailEnergyReport`].
pub fn detail_energy_report(reference: &RgbImage, test: &RgbImage) -> DetailEnergyReport {
    assert_eq!(
        (reference.width, reference.height),
        (test.width, test.height),
        "detail_energy requires equal image dimensions"
    );
    let w = reference.width as usize;
    let h = reference.height as usize;
    let n = w * h;
    if n == 0 {
        return DetailEnergyReport {
            score: 0.0,
            ref_rms: 0.0,
            test_rms: 0.0,
            deficit: 0.0,
            energy_ratio: 1.0,
            diff_map: Vec::new(),
        };
    }

    let ref_y = luminance_plane(reference);
    let test_y = luminance_plane(test);

    let ref_fine = bandpass_plane(&ref_y, w, h, FINE_BAND.0, FINE_BAND.1);
    let test_fine = bandpass_plane(&test_y, w, h, FINE_BAND.0, FINE_BAND.1);
    let ref_mid = bandpass_plane(&ref_y, w, h, MID_BAND.0, MID_BAND.1);
    let test_mid = bandpass_plane(&test_y, w, h, MID_BAND.0, MID_BAND.1);

    let mut diff_map = Vec::with_capacity(n);
    let mut sum_diff = 0.0;
    for i in 0..n {
        let d = 0.5 * (abs(ref_fine[i] - test_fine[i]) + abs(ref_mid[i] - test_mid[i]));
        let clamped = d.clamp(0.0, 1.0);
        diff_map.push(clamped);
        sum_diff += clamped;
    }

    let ref_rms = 0.5 * (rms(&ref_fine) + rms(&ref_mid));
    let test_rms = 0.5 * (rms(&test_fine) + rms(&test_mid));
    let deficit = (ref_rms - test_rms).max(0.0);
    let energy_ratio = if ref_rms > 1e-12 {
        test_rms / ref_rms
    } else {
        1.0
    };

    DetailEnergyReport {
        score: (sum_diff / n as f64).clamp(0.0, 1.0),
        ref_rms,
        test_rms,
        deficit,
        energy_ratio,
        diff_map,
    }
}

/// Scalar high-frequency detail-energy difference in `[0, 1]` between
/// `reference` and `test` (`0.0` for identical frames; higher when `test` loses
/// fine texture or geometric detail present in `reference`).
pub fn detail_energy(reference: &RgbImage, test: &RgbImage) -> f64 {
    detail_energy_report(reference, test).score
}

/// Evaluates frame-to-frame temporal stability across `frames` captured from a
/// still camera.
///
/// Returns an all-zero report when fewer than two frames are supplied or when
/// images are empty.
pub fn temporal_stability_report(frames: &[RgbImage]) -> TemporalStabilityReport {
    if frames.len() < 2 {
        return TemporalStabilityReport {
            mean_delta: 0.0,
            max_pixel_delta: 0.0,
            flickering_fraction: 0.0,
            pairs_evaluated: 0,
        };
    }
    let w = frames[0].width;
    let h = frames[0].height;
    let n = (w as usize) * (h as usize);
    for frame in &frames[1..] {
        assert_eq!(
            (frame.width, frame.height),
            (w, h),
            "temporal_stability requires equal frame dimensions"
        );
    }
    if n == 0 {
        return TemporalStabilityReport {
            mean_delta: 0.0,
            max_pixel_delta: 0.0,
            flickering_fraction: 0.0,
            pairs_evaluated: frames.len() - 1,
        };
    }

    const FLICKER_THRESHOLD: f64 = 1.0 / 255.0;
    let pairs = frames.len() - 1;
    let mut total_delta = 0.0;
    let mut max_pixel_delta = 0.0f64;
    let mut flickering = 0usize;

    for pair in frames.windows(2) {
        let a = &pair[0].pixels;
        let b = &pair[1].pixels;
        for (pa, pb) in a.iter().zip(b.iter()) {
            let d = (abs(pa[0] - pb[0]) + abs(pa[1] - pb[1]) + abs(pa[2] - pb[2])) / 3.0;
            total_delta += d;
            if d > max_pixel_delta {
                max_pixel_delta = d;
            }
            if d > FLICKER_THRESHOLD {
                flickering += 1;
            }
        }
    }

    let total_samples = (pairs * n) as f64;
    TemporalStabilityReport {
        mean_delta: (total_delta / total_samples).clamp(0.0, 1.0),
        max_pixel_delta: max_pixel_delta.clamp(0.0, 1.0),
        flickering_fraction: flickering as f64 / total_samples,
        pairs_evaluated: pairs,
    }
}

/// Scalar mean per-pixel change in `[0, 1]` over a sequence of still-camera
/// `frames` (`0.0` = completely stable; higher = more flicker or shimmer).
pub fn temporal_stability(frames: &[RgbImage]) -> f64 {
    temporal_stability_report(frames).mean_delta
}

/// Evaluates normalised cross-correlation of `residual` against itself shifted
/// by `(dx, dy)`, returning `0.0` when overlap or variance is degenerate.
fn shifted_autocorr(residual: &[f64], w: usize, h: usize, dx: usize, dy: usize) -> f64 {
    if dx >= w || dy >= h {
        return 0.0;
    }
    let cols = w - dx;
    let rows = h - dy;
    if cols * rows < 16 {
        return 0.0;
    }
    let mut dot = 0.0;
    let mut norm_a = 0.0;
    let mut norm_b = 0.0;
    for y in 0..rows {
        let row_a = y * w;
        let row_b = (y + dy) * w + dx;
        for x in 0..cols {
            let a = residual[row_a + x];
            let b = residual[row_b + x];
            dot += a * b;
            norm_a += a * a;
            norm_b += b * b;
        }
    }
    let denom = sqrt(norm_a * norm_b);
    if denom <= 1e-12 {
        0.0
    } else {
        (dot / denom).clamp(-1.0, 1.0)
    }
}

/// Estimates visible tiled-texture repetition in `[0, 1]` by measuring the
/// strongest off-origin normalised 2D spatial autocorrelation peak of the
/// high-pass luminance plane.
///
/// Flat or smooth frames return `0.0`; a periodically repeating tiled pattern
/// scores close to `1.0`.
pub fn texture_repetition_score(image: &RgbImage) -> f64 {
    let w = image.width as usize;
    let h = image.height as usize;
    if w < 16 || h < 16 {
        return 0.0;
    }
    // Downsample very large frames onto a 128-wide analysis grid so the O(w*h*L)
    // autocorrelation stays sub-millisecond even at 1280x720.
    let stride = (w.max(h) / 128).max(1);
    let sw = w / stride;
    let sh = h / stride;
    if sw < 16 || sh < 16 {
        return 0.0;
    }
    let mut luma = vec![0.0; sw * sh];
    for sy in 0..sh {
        for sx in 0..sw {
            let [r, g, b] = image.pixels[(sy * stride) * w + (sx * stride)];
            luma[sy * sw + sx] = (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0);
        }
    }

    let k = gaussian_1d(2.0);
    let smooth = convolve_separable(&luma, sw, sh, &k, &k);
    let mut residual: Vec<f64> = luma.iter().zip(&smooth).map(|(&a, &b)| a - b).collect();
    let mean = residual.iter().sum::<f64>() / residual.len() as f64;
    for v in &mut residual {
        *v -= mean;
    }
    if rms(&residual) < 1e-3 {
        return 0.0;
    }

    let min_lag = 6usize;
    let max_lag_x = (sw / 2).min(48);
    let max_lag_y = (sh / 2).min(48);
    let mut best = 0.0f64;

    for dx in min_lag..=max_lag_x {
        let c = shifted_autocorr(&residual, sw, sh, dx, 0);
        if c > best {
            best = c;
        }
    }
    for dy in min_lag..=max_lag_y {
        let c = shifted_autocorr(&residual, sw, sh, 0, dy);
        if c > best {
            best = c;
        }
    }

    best.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patterned_image(w: u32, h: u32, block: u32) -> RgbImage {
        let mut pixels = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            for x in 0..w {
                let bx = x / block;
                let by = y / block;
                let checker = ((bx + by) & 1) as f64;
                let v = 0.25 + 0.5 * checker;
                pixels.push([v, v * 0.95, v * 0.9]);
            }
        }
        RgbImage {
            width: w,
            height: h,
            pixels,
        }
    }

    fn box_blur(img: &RgbImage, radius: usize) -> RgbImage {
        let w = img.width as usize;
        let h = img.height as usize;
        let mut out = vec![[0.0; 3]; w * h];
        for y in 0..h {
            for x in 0..w {
                let mut sum = [0.0; 3];
                let mut count = 0.0;
                let y0 = y.saturating_sub(radius);
                let y1 = (y + radius).min(h - 1);
                let x0 = x.saturating_sub(radius);
                let x1 = (x + radius).min(w - 1);
                for yy in y0..=y1 {
                    for xx in x0..=x1 {
                        let p = img.pixels[yy * w + xx];
                        sum[0] += p[0];
                        sum[1] += p[1];
                        sum[2] += p[2];
                        count += 1.0;
                    }
                }
                out[y * w + x] = [sum[0] / count, sum[1] / count, sum[2] / count];
            }
        }
        RgbImage {
            width: img.width,
            height: img.height,
            pixels: out,
        }
    }

    /// Reference target constants match full-HD 1280x720 and at least 1024 spp.
    #[test]
    fn reference_constants_meet_full_res_and_high_sample_targets() {
        let (w, h, s) = (REFERENCE_WIDTH, REFERENCE_HEIGHT, REFERENCE_SAMPLES);
        assert!(w >= 1280);
        assert!(h >= 720);
        assert!(s >= 1024);
    }

    /// Detail energy is zero on identical or empty images and increases
    /// monotonically as fine texture detail is blurred or lost.
    #[test]
    fn detail_energy_detects_missing_high_frequency_detail() {
        let empty = RgbImage::solid(0, 0, [0.5; 3]);
        let empty_rep = detail_energy_report(&empty, &empty);
        assert_eq!(empty_rep.score, 0.0);
        assert_eq!(empty_rep.energy_ratio, 1.0);
        assert!(empty_rep.diff_map.is_empty());

        let sharp = patterned_image(48, 48, 2);
        assert!(detail_energy(&sharp, &sharp) <= 1e-12);

        let mild_blur = box_blur(&sharp, 1);
        let heavy_blur = box_blur(&sharp, 3);
        let rep_mild = detail_energy_report(&sharp, &mild_blur);
        let rep_heavy = detail_energy_report(&sharp, &heavy_blur);

        assert!(rep_mild.score > 0.02, "mild blur score={}", rep_mild.score);
        assert!(
            rep_heavy.score > rep_mild.score,
            "heavy blur ({}) must score worse than mild blur ({})",
            rep_heavy.score,
            rep_mild.score
        );
        assert!(rep_heavy.deficit > rep_mild.deficit);
        assert!(rep_heavy.energy_ratio < rep_mild.energy_ratio);
        assert_eq!(rep_heavy.diff_map.len(), 48 * 48);
    }

    /// Temporal stability is zero for identical or single frames and rises
    /// proportionally with per-pixel flicker across still-camera frames.
    #[test]
    fn temporal_stability_measures_still_camera_flicker() {
        let base = patterned_image(16, 16, 4);
        assert_eq!(temporal_stability(&[]), 0.0);
        assert_eq!(temporal_stability(core::slice::from_ref(&base)), 0.0);
        assert_eq!(temporal_stability(&[base.clone(), base.clone()]), 0.0);

        let empty = RgbImage::solid(0, 0, [0.0; 3]);
        assert_eq!(temporal_stability(&[empty.clone(), empty]), 0.0);

        let mut jittered = base.clone();
        for (i, px) in jittered.pixels.iter_mut().enumerate() {
            if i % 4 == 0 {
                px[0] = (px[0] + 0.12).min(1.0);
                px[1] = (px[1] + 0.12).min(1.0);
                px[2] = (px[2] + 0.12).min(1.0);
            }
        }
        let report = temporal_stability_report(&[base.clone(), jittered.clone(), base]);
        assert_eq!(report.pairs_evaluated, 2);
        assert!(
            (report.mean_delta - 0.03).abs() < 1e-6,
            "expected mean_delta ~0.03, got {}",
            report.mean_delta
        );
        assert!((report.max_pixel_delta - 0.12).abs() < 1e-6);
        assert!((report.flickering_fraction - 0.25).abs() < 1e-6);
    }

    /// Texture repetition score returns zero for flat/tiny frames, scores high
    /// for periodic tiled patterns, and stays low for non-repeating noise.
    #[test]
    fn texture_repetition_distinguishes_periodic_tiling_from_non_repeating_detail() {
        assert_eq!(
            texture_repetition_score(&RgbImage::solid(8, 8, [0.5; 3])),
            0.0
        );
        assert_eq!(
            texture_repetition_score(&RgbImage::solid(48, 48, [0.5; 3])),
            0.0
        );

        // Strictly periodic 12-pixel repeating tile.
        let mut tiled_px = Vec::with_capacity(64 * 64);
        for y in 0..64 {
            for x in 0..64 {
                let tx = x % 12;
                let ty = y % 12;
                let v = if (tx < 3 && ty < 3) || (tx == 6 && ty < 8) {
                    0.85
                } else {
                    0.25
                };
                tiled_px.push([v, v, v]);
            }
        }
        let tiled = RgbImage {
            width: 64,
            height: 64,
            pixels: tiled_px,
        };
        let tiled_score = texture_repetition_score(&tiled);

        // Deterministic aperiodic hash noise.
        let mut noise_px = Vec::with_capacity(64 * 64);
        let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
        for _ in 0..(64 * 64) {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let v = ((state >> 40) as f64) / ((1u64 << 24) as f64);
            noise_px.push([v, v, v]);
        }
        let noise = RgbImage {
            width: 64,
            height: 64,
            pixels: noise_px,
        };
        let noise_score = texture_repetition_score(&noise);

        assert!(
            tiled_score > 0.75,
            "periodic tiling must score high, got {tiled_score}"
        );
        assert!(
            noise_score < 0.25,
            "aperiodic noise must score low, got {noise_score}"
        );
        assert!(tiled_score > noise_score + 0.5);
    }
}
