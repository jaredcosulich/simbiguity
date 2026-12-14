//! Deterministic material statistics for calibrating procedural textures
//! against photographed CC0 scans.
//!
//! Computes four multi-scale descriptors from a tile's albedo, roughness and
//! normal maps:
//!
//! 1. **Radially averaged spatial frequency spectrum** via a deterministic
//!    radix-2 2D FFT of the linear luminance field (RMS amplitude per radial
//!    ring, L1-normalised).
//! 2. **Per-channel histograms**: mean-normalised linear RGB albedo histograms
//!    (capturing contrast, pores and tonal spread independently of photo
//!    exposure so absolute albedo stays anchored to `simbiguity-materials`)
//!    plus a mean-centred roughness variation histogram.
//! 3. **Orientation coherence field**: structure-tensor coherence scalar,
//!    dominant gradient angle and an 8-bin gradient-weighted orientation
//!    histogram.
//! 4. **Normal-map slope distribution**: tangent-space surface slope
//!    magnitude `√(nx² + ny²) / nz` histogram, mean and RMS slope.
//!
//! All arithmetic is `f64` through `simbiguity_math::float`, `#![no_std]` with
//! `alloc` and zero external dependencies.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float;

use crate::image::{srgb_to_linear, Image};
use crate::maps::MaterialMaps;
use crate::normal::decode_component;

/// Square power-of-two analysis grid used to compare photographs and
/// procedural tiles on an identical spatial-frequency basis.
pub const ANALYSIS_SIZE: u32 = 64;

/// Number of radial spatial-frequency rings in [`MaterialStats::spectrum`].
pub const SPECTRUM_BINS: usize = 16;

/// Number of bins in each per-channel albedo and roughness histogram.
pub const HIST_BINS: usize = 16;

/// Number of directional bins spanning `[0, π)` in
/// [`MaterialStats::orientation_hist`].
pub const ORIENT_BINS: usize = 8;

/// Number of slope-magnitude bins spanning `[0, 1]` in
/// [`MaterialStats::slope_hist`].
pub const SLOPE_BINS: usize = 16;

/// Multi-scale statistical fingerprint of a surface material.
#[derive(Debug, Clone, PartialEq)]
pub struct MaterialStats {
    /// Normalised radial amplitude spectrum across [`SPECTRUM_BINS`] rings
    /// from low to high spatial frequency (sums to `1.0`, or all zeros for a
    /// completely flat tile).
    pub spectrum: [f64; SPECTRUM_BINS],
    /// Mean-normalised linear RGB histograms (`value / channel_mean` over
    /// `[0, 2]` in [`HIST_BINS`] equal bins, each channel summing to `1.0`).
    pub albedo_hist: [[f64; HIST_BINS]; 3],
    /// Mean-centred roughness variation histogram (`(r − mean_r) + 0.5` over
    /// `[0, 1]` in [`HIST_BINS`] equal bins, summing to `1.0`).
    pub roughness_hist: [f64; HIST_BINS],
    /// Gradient-magnitude-weighted orientation histogram across `[0, π)`
    /// (sums to `1.0`, or uniform `1 / ORIENT_BINS` when flat).
    pub orientation_hist: [f64; ORIENT_BINS],
    /// Structure-tensor anisotropy coherence in `[0, 1]` (`0` isotropic,
    /// `1` purely unidirectional).
    pub orientation_coherence: f64,
    /// Dominant gradient orientation in `[0, π)` radians.
    pub dominant_angle: f64,
    /// Normal-map slope magnitude distribution over `[0, 1]` (sums to `1.0`).
    pub slope_hist: [f64; SLOPE_BINS],
    /// Mean tangent-space slope magnitude across the tile.
    pub mean_slope: f64,
    /// Root-mean-square tangent-space slope magnitude across the tile.
    pub rms_slope: f64,
    /// Mean linear RGB albedo of the tile.
    pub mean_albedo: [f64; 3],
    /// Mean linear roughness of the tile.
    pub mean_roughness: f64,
}

/// Per-component and combined distances between two [`MaterialStats`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MaterialDistance {
    /// Normalised total-variation distance between radial power spectra in
    /// `[0, 1]`.
    pub spectrum: f64,
    /// Per-channel 1D Wasserstein (EMD) distance between albedo histograms
    /// in `[0, 1]`.
    pub albedo_hist: [f64; 3],
    /// 1D Wasserstein (EMD) distance between roughness histograms in `[0, 1]`.
    pub roughness_hist: f64,
    /// Orientation coherence and directional-distribution distance in `[0, 1]`.
    pub orientation: f64,
    /// 1D Wasserstein (EMD) distance between normal-slope histograms in `[0, 1]`.
    pub normal_slope: f64,
    /// Weighted scalar objective minimised during parameter fitting.
    pub total: f64,
}

impl MaterialDistance {
    /// Worst (maximum) histogram distance across the three linear RGB channels.
    pub fn max_albedo_hist(&self) -> f64 {
        self.albedo_hist[0]
            .max(self.albedo_hist[1])
            .max(self.albedo_hist[2])
    }

    /// Worst (maximum) histogram distance across RGB albedo and roughness.
    pub fn max_channel_hist(&self) -> f64 {
        self.max_albedo_hist().max(self.roughness_hist)
    }
}

impl MaterialStats {
    /// Computes deterministic material statistics from a baked [`MaterialMaps`].
    pub fn from_maps(maps: &MaterialMaps) -> MaterialStats {
        Self::from_images(&maps.albedo, &maps.metal_rough, &maps.normal)
    }

    /// Computes deterministic material statistics from an sRGB `albedo` image,
    /// a linear glTF-ORM `metal_rough` image (roughness in channel G), and a
    /// tangent-space `normal` image.
    ///
    /// Inputs of any positive size are area-averaged onto the canonical
    /// `ANALYSIS_SIZE × ANALYSIS_SIZE` grid so photographs and procedural tiles
    /// share the exact same spatial-frequency bins.
    pub fn from_images(albedo: &Image, metal_rough: &Image, normal: &Image) -> MaterialStats {
        let n = ANALYSIS_SIZE as usize;
        let albedo_lin = downsample_albedo_linear(albedo, n);
        let rough = downsample_roughness(metal_rough, n);
        let normals = downsample_normals(normal, n);
        Self::from_grid(&albedo_lin, &rough, &normals, n)
    }

    /// Computes material statistics directly from pre-decoded `n × n` linear
    /// grids (`n` must be a power of two, typically [`ANALYSIS_SIZE`]).
    pub fn from_grid(
        albedo_lin: &[[f64; 3]],
        roughness: &[f64],
        normals: &[[f64; 3]],
        n: usize,
    ) -> MaterialStats {
        let count = (n * n).max(1) as f64;
        let mut mean_albedo = [0.0; 3];
        let mut lum = Vec::with_capacity(n * n);
        for px in albedo_lin {
            mean_albedo[0] += px[0];
            mean_albedo[1] += px[1];
            mean_albedo[2] += px[2];
            lum.push(0.2126 * px[0] + 0.7152 * px[1] + 0.0722 * px[2]);
        }
        for c in &mut mean_albedo {
            *c /= count;
        }
        let mean_roughness = roughness.iter().copied().sum::<f64>() / count;

        let spectrum = radial_spectrum(&lum, n);
        let albedo_hist = compute_albedo_histograms(albedo_lin, mean_albedo);
        let roughness_hist = compute_roughness_histogram(roughness, mean_roughness);
        let (orientation_hist, orientation_coherence, dominant_angle) =
            compute_orientation_field(&lum, n);
        let (slope_hist, mean_slope, rms_slope) = compute_slope_distribution(normals);

        MaterialStats {
            spectrum,
            albedo_hist,
            roughness_hist,
            orientation_hist,
            orientation_coherence,
            dominant_angle,
            slope_hist,
            mean_slope,
            rms_slope,
            mean_albedo,
            mean_roughness,
        }
    }

    /// Computes component-wise and combined statistical distances to `other`.
    pub fn distance(&self, other: &MaterialStats) -> MaterialDistance {
        let spectrum = tv_distance(&self.spectrum, &other.spectrum);
        let albedo_hist = [
            emd_1d(&self.albedo_hist[0], &other.albedo_hist[0]),
            emd_1d(&self.albedo_hist[1], &other.albedo_hist[1]),
            emd_1d(&self.albedo_hist[2], &other.albedo_hist[2]),
        ];
        let roughness_hist = emd_1d(&self.roughness_hist, &other.roughness_hist);
        let orientation = orientation_distance(self, other);
        let normal_slope = emd_1d(&self.slope_hist, &other.slope_hist);

        let max_ah = albedo_hist[0].max(albedo_hist[1]).max(albedo_hist[2]);
        let mean_ah = (albedo_hist[0] + albedo_hist[1] + albedo_hist[2]) / 3.0;
        let total = 0.34 * spectrum
            + 0.24 * max_ah
            + 0.10 * mean_ah
            + 0.14 * roughness_hist
            + 0.10 * orientation
            + 0.08 * normal_slope;

        MaterialDistance {
            spectrum,
            albedo_hist,
            roughness_hist,
            orientation,
            normal_slope,
            total,
        }
    }
}

/// Area-averages an image of size `w × h` onto an `n × n` grid by invoking
/// `sample_cell(x0..x1, y0..y1)` for each output cell.
fn downsample_grid<T, F>(w: usize, h: usize, n: usize, default: T, mut sample_cell: F) -> Vec<T>
where
    T: Clone,
    F: FnMut(usize, usize, usize, usize) -> T,
{
    if w == 0 || h == 0 {
        return vec![default; n * n];
    }
    let mut out = Vec::with_capacity(n * n);
    for oy in 0..n {
        let y0 = oy * h / n;
        let y1 = ((oy + 1) * h / n).max(y0 + 1).min(h);
        for ox in 0..n {
            let x0 = ox * w / n;
            let x1 = ((ox + 1) * w / n).max(x0 + 1).min(w);
            out.push(sample_cell(x0, x1, y0, y1));
        }
    }
    out
}

/// Area-averages an sRGB RGBA8 image into an `n × n` linear RGB grid.
fn downsample_albedo_linear(img: &Image, n: usize) -> Vec<[f64; 3]> {
    let w = img.width as usize;
    let h = img.height as usize;
    let mut lut = [0.0f64; 256];
    for (i, slot) in lut.iter_mut().enumerate() {
        *slot = srgb_to_linear(i as f64 / 255.0);
    }
    downsample_grid(w, h, n, [0.0; 3], |x0, x1, y0, y1| {
        let mut sum = [0.0; 3];
        let mut cnt = 0.0;
        for y in y0..y1 {
            let row = y * w * 4;
            for x in x0..x1 {
                let o = row + x * 4;
                sum[0] += lut[usize::from(img.pixels[o])];
                sum[1] += lut[usize::from(img.pixels[o + 1])];
                sum[2] += lut[usize::from(img.pixels[o + 2])];
                cnt += 1.0;
            }
        }
        let inv = if cnt > 0.0 { 1.0 / cnt } else { 0.0 };
        [sum[0] * inv, sum[1] * inv, sum[2] * inv]
    })
}

/// Area-averages the green (roughness) channel of an ORM image onto `n × n`.
fn downsample_roughness(img: &Image, n: usize) -> Vec<f64> {
    let w = img.width as usize;
    let h = img.height as usize;
    downsample_grid(w, h, n, 0.5, |x0, x1, y0, y1| {
        let mut sum = 0.0;
        let mut cnt = 0.0;
        for y in y0..y1 {
            let row = y * w * 4;
            for x in x0..x1 {
                sum += f64::from(img.pixels[row + x * 4 + 1]) / 255.0;
                cnt += 1.0;
            }
        }
        if cnt > 0.0 {
            sum / cnt
        } else {
            0.5
        }
    })
}

/// Area-averages tangent-space unit normals onto `n × n` and re-normalises.
fn downsample_normals(img: &Image, n: usize) -> Vec<[f64; 3]> {
    let w = img.width as usize;
    let h = img.height as usize;
    downsample_grid(w, h, n, [0.0, 0.0, 1.0], |x0, x1, y0, y1| {
        let mut sum = [0.0; 3];
        for y in y0..y1 {
            let row = y * w * 4;
            for x in x0..x1 {
                let o = row + x * 4;
                sum[0] += decode_component(img.pixels[o]);
                sum[1] += decode_component(img.pixels[o + 1]);
                sum[2] += decode_component(img.pixels[o + 2]);
            }
        }
        let len = float::sqrt(sum[0] * sum[0] + sum[1] * sum[1] + sum[2] * sum[2]);
        if len > 1e-12 {
            [sum[0] / len, sum[1] / len, sum[2] / len]
        } else {
            [0.0, 0.0, 1.0]
        }
    })
}

/// Maps a normalised scalar `t` in `[0, 1]` into a clamped bin index in `0..bins`.
fn histogram_bin(t: f64, bins: usize) -> usize {
    float::floor(t.clamp(0.0, 1.0) * (bins as f64)).clamp(0.0, (bins - 1) as f64) as usize
}

/// Radix-2 Cooley-Tukey 1D FFT in place (`len` must be a power of two).
fn fft_1d(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    if n <= 1 {
        return;
    }
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2usize;
    while len <= n {
        let half = len >> 1;
        let ang = -2.0 * core::f64::consts::PI / (len as f64);
        let (w_step_im, w_step_re) = float::sin_cos(ang);
        let mut start = 0usize;
        while start < n {
            let mut wr = 1.0;
            let mut wi = 0.0;
            for k in 0..half {
                let u_re = re[start + k];
                let u_im = im[start + k];
                let v_re = re[start + k + half] * wr - im[start + k + half] * wi;
                let v_im = re[start + k + half] * wi + im[start + k + half] * wr;
                re[start + k] = u_re + v_re;
                im[start + k] = u_im + v_im;
                re[start + k + half] = u_re - v_re;
                im[start + k + half] = u_im - v_im;
                let next_wr = wr * w_step_re - wi * w_step_im;
                let next_wi = wr * w_step_im + wi * w_step_re;
                wr = next_wr;
                wi = next_wi;
            }
            start += len;
        }
        len <<= 1;
    }
}

/// Computes the zero-mean 2D radix-2 FFT of an `n × n` real luminance grid.
fn fft_2d_real(lum: &[f64], n: usize) -> (Vec<f64>, Vec<f64>) {
    let mean = lum.iter().copied().sum::<f64>() / (n * n) as f64;
    let mut re: Vec<f64> = lum.iter().map(|&v| v - mean).collect();
    let mut im = vec![0.0; n * n];

    for y in 0..n {
        let off = y * n;
        fft_1d(&mut re[off..off + n], &mut im[off..off + n]);
    }
    let mut col_re = vec![0.0; n];
    let mut col_im = vec![0.0; n];
    for x in 0..n {
        for y in 0..n {
            col_re[y] = re[y * n + x];
            col_im[y] = im[y * n + x];
        }
        fft_1d(&mut col_re, &mut col_im);
        for y in 0..n {
            re[y * n + x] = col_re[y];
            im[y * n + x] = col_im[y];
        }
    }
    (re, im)
}

/// Accumulates radially averaged RMS amplitudes from a 2D FFT into
/// [`SPECTRUM_BINS`] rings and L1-normalises the resulting spectrum.
fn bin_radial_amplitudes(re: &[f64], im: &[f64], n: usize) -> [f64; SPECTRUM_BINS] {
    let half = (n / 2) as f64;
    let span = (half - 1.0).max(1.0);
    let mut power_sum = [0.0; SPECTRUM_BINS];
    let mut ring_cnt = [0.0; SPECTRUM_BINS];

    for ky in 0..n {
        let sy = if ky <= n / 2 {
            ky as f64
        } else {
            ky as f64 - n as f64
        };
        for kx in 0..n {
            if kx == 0 && ky == 0 {
                continue;
            }
            let sx = if kx <= n / 2 {
                kx as f64
            } else {
                kx as f64 - n as f64
            };
            let r = float::sqrt(sx * sx + sy * sy);
            if r < 1.0 || r > half {
                continue;
            }
            let bin = histogram_bin((r - 1.0) / span, SPECTRUM_BINS);
            let idx = ky * n + kx;
            power_sum[bin] += re[idx] * re[idx] + im[idx] * im[idx];
            ring_cnt[bin] += 1.0;
        }
    }

    let mut amp = [0.0; SPECTRUM_BINS];
    let mut total = 0.0;
    for b in 0..SPECTRUM_BINS {
        if ring_cnt[b] > 0.0 {
            let a = float::sqrt(power_sum[b] / ring_cnt[b]);
            amp[b] = a;
            total += a;
        }
    }
    if total > 1e-18 {
        for a in &mut amp {
            *a /= total;
        }
    }
    amp
}

/// Computes the L1-normalised radially averaged amplitude spectrum over
/// [`SPECTRUM_BINS`] rings for an `n × n` luminance tile (`n` power of two).
fn radial_spectrum(lum: &[f64], n: usize) -> [f64; SPECTRUM_BINS] {
    if n < 2 || !n.is_power_of_two() || lum.len() != n * n {
        return [0.0; SPECTRUM_BINS];
    }
    let (re, im) = fft_2d_real(lum, n);
    bin_radial_amplitudes(&re, &im, n)
}

/// Mean-normalised per-channel linear albedo histograms over `[0, 2]`.
fn compute_albedo_histograms(albedo: &[[f64; 3]], mean: [f64; 3]) -> [[f64; HIST_BINS]; 3] {
    let mut hists = [[0.0; HIST_BINS]; 3];
    if albedo.is_empty() {
        return hists;
    }
    let inv_n = 1.0 / albedo.len() as f64;
    for c in 0..3 {
        let m = mean[c];
        for px in albedo {
            let rel = if m > 1e-9 { px[c] / m } else { 1.0 };
            let bin = histogram_bin(rel * 0.5, HIST_BINS);
            hists[c][bin] += inv_n;
        }
    }
    hists
}

/// Mean-centred roughness variation histogram over `(r − mean) + 0.5 ∈ [0, 1]`.
fn compute_roughness_histogram(roughness: &[f64], mean: f64) -> [f64; HIST_BINS] {
    let mut hist = [0.0; HIST_BINS];
    if roughness.is_empty() {
        return hist;
    }
    let inv_n = 1.0 / roughness.len() as f64;
    for &r in roughness {
        let bin = histogram_bin((r - mean) + 0.5, HIST_BINS);
        hist[bin] += inv_n;
    }
    hist
}

/// Periodic 3×3 Sobel gradient `(gx, gy)` at `(x, y)` on an `n × n` luminance grid.
fn sobel_gradient(lum: &[f64], n: usize, x: usize, y: usize) -> (f64, f64) {
    let at = |ix: usize, iy: usize| lum[iy * n + ix];
    let (xl, xr) = ((x + n - 1) % n, (x + 1) % n);
    let (yd, yu) = ((y + n - 1) % n, (y + 1) % n);
    let gx =
        (at(xr, yd) + 2.0 * at(xr, y) + at(xr, yu)) - (at(xl, yd) + 2.0 * at(xl, y) + at(xl, yu));
    let gy =
        (at(xl, yu) + 2.0 * at(x, yu) + at(xr, yu)) - (at(xl, yd) + 2.0 * at(x, yd) + at(xr, yd));
    (gx, gy)
}

/// Structure-tensor orientation coherence, dominant angle and 8-bin histogram.
fn compute_orientation_field(lum: &[f64], n: usize) -> ([f64; ORIENT_BINS], f64, f64) {
    let mut hist = [0.0; ORIENT_BINS];
    if n < 2 || lum.len() != n * n {
        hist.fill(1.0 / ORIENT_BINS as f64);
        return (hist, 0.0, 0.0);
    }
    let mut jxx = 0.0;
    let mut jyy = 0.0;
    let mut jxy = 0.0;
    let mut weight_sum = 0.0;
    let pi = core::f64::consts::PI;

    for y in 0..n {
        for x in 0..n {
            let (gx, gy) = sobel_gradient(lum, n, x, y);
            jxx += gx * gx;
            jyy += gy * gy;
            jxy += gx * gy;
            let mag = float::sqrt(gx * gx + gy * gy);
            if mag > 1e-12 {
                let mut angle = float::atan2(gy, gx);
                if angle < 0.0 {
                    angle += pi;
                }
                if angle >= pi {
                    angle -= pi;
                }
                let bin = histogram_bin(angle / pi, ORIENT_BINS);
                hist[bin] += mag;
                weight_sum += mag;
            }
        }
    }

    if weight_sum > 1e-12 {
        for h in &mut hist {
            *h /= weight_sum;
        }
    } else {
        hist.fill(1.0 / ORIENT_BINS as f64);
    }

    let trace = jxx + jyy;
    let coherence = if trace > 1e-18 {
        let diff = jxx - jyy;
        (float::sqrt(diff * diff + 4.0 * jxy * jxy) / trace).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut dominant = 0.5 * float::atan2(2.0 * jxy, jxx - jyy);
    if dominant < 0.0 {
        dominant += pi;
    }
    (hist, coherence, dominant)
}

/// Normal-map tangent-space slope distribution over `[0, 0.25]`.
fn compute_slope_distribution(normals: &[[f64; 3]]) -> ([f64; SLOPE_BINS], f64, f64) {
    let mut hist = [0.0; SLOPE_BINS];
    if normals.is_empty() {
        return (hist, 0.0, 0.0);
    }
    let inv_n = 1.0 / normals.len() as f64;
    let mut sum = 0.0;
    let mut sum_sq = 0.0;
    for n in normals {
        let nz = n[2].max(0.05);
        let slope = float::sqrt(n[0] * n[0] + n[1] * n[1]) / nz;
        sum += slope;
        sum_sq += slope * slope;
        let bin = histogram_bin(slope * 4.0, SLOPE_BINS);
        hist[bin] += inv_n;
    }
    let mean = sum * inv_n;
    let rms = float::sqrt(sum_sq * inv_n);
    (hist, mean, rms)
}

/// Total-variation distance `½ Σ |a_i − b_i|` in `[0, 1]` between two
/// normalised distributions.
pub fn tv_distance(a: &[f64], b: &[f64]) -> f64 {
    let mut s = 0.0;
    for (&x, &y) in a.iter().zip(b) {
        s += (x - y).abs();
    }
    (0.5 * s).clamp(0.0, 1.0)
}

/// Normalised 1D Wasserstein-1 (Earth Mover's) distance between two
/// same-length histograms on a uniform bin grid, in `[0, 1]`.
pub fn emd_1d(a: &[f64], b: &[f64]) -> f64 {
    if a.is_empty() || a.len() != b.len() {
        return 1.0;
    }
    let mut cdf_a = 0.0;
    let mut cdf_b = 0.0;
    let mut sum = 0.0;
    for (&x, &y) in a.iter().zip(b) {
        cdf_a += x;
        cdf_b += y;
        sum += (cdf_a - cdf_b).abs();
    }
    (sum / a.len() as f64).clamp(0.0, 1.0)
}

/// Orientation distance combining coherence mismatch and circular-aligned
/// orientation-histogram total variation (allowing a 90° photo rotation so
/// vertical wood/fabric scans match horizontal procedural axes).
fn orientation_distance(a: &MaterialStats, b: &MaterialStats) -> f64 {
    let coh = (a.orientation_coherence - b.orientation_coherence).abs();
    let tv_same = tv_distance(&a.orientation_hist, &b.orientation_hist);
    let mut rot90 = [0.0; ORIENT_BINS];
    let shift = ORIENT_BINS / 2;
    for (i, slot) in rot90.iter_mut().enumerate() {
        *slot = b.orientation_hist[(i + shift) % ORIENT_BINS];
    }
    let tv_rot = tv_distance(&a.orientation_hist, &rot90);
    (0.5 * coh + 0.5 * tv_same.min(tv_rot)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::srgb8;
    use crate::normal::encode_component;

    fn flat_grid(albedo: [f64; 3], rough: f64, normal: [f64; 3], n: usize) -> MaterialStats {
        let a = vec![albedo; n * n];
        let r = vec![rough; n * n];
        let norm = vec![normal; n * n];
        MaterialStats::from_grid(&a, &r, &norm, n)
    }

    /// A completely uniform flat surface has an all-zero AC spectrum, zero
    /// orientation coherence with a uniform directional histogram, zero slope,
    /// and all histogram mass in the centre bin.
    #[test]
    fn flat_tile_has_zero_spectrum_uniform_orientation_and_zero_slope() {
        let s = flat_grid([0.4, 0.3, 0.2], 0.65, [0.0, 0.0, 1.0], 32);
        assert!(s.spectrum.iter().all(|&v| v == 0.0));
        assert_eq!(s.orientation_coherence, 0.0);
        for &h in &s.orientation_hist {
            assert!((h - 1.0 / ORIENT_BINS as f64).abs() < 1e-12);
        }
        assert_eq!(s.mean_slope, 0.0);
        assert_eq!(s.rms_slope, 0.0);
        assert!((s.slope_hist[0] - 1.0).abs() < 1e-12);
        for c in 0..3 {
            let mid = s.albedo_hist[c][HIST_BINS / 2 - 1] + s.albedo_hist[c][HIST_BINS / 2];
            assert!((mid - 1.0).abs() < 1e-12);
        }
        let r_mid = s.roughness_hist[HIST_BINS / 2 - 1] + s.roughness_hist[HIST_BINS / 2];
        assert!((r_mid - 1.0).abs() < 1e-12);
        assert_eq!(s.distance(&s).total, 0.0);
    }

    /// A pure sinusoidal stripe pattern at spatial frequency `k` concentrates
    /// almost all spectral energy into the radial ring matching `k`.
    #[test]
    fn pure_sine_wave_peaks_in_expected_radial_spectrum_bin() {
        let n = 64usize;
        let k = 8.0;
        let mut lum = Vec::with_capacity(n * n);
        for _y in 0..n {
            for x in 0..n {
                let phase = 2.0 * core::f64::consts::PI * k * (x as f64) / (n as f64);
                lum.push(0.5 + 0.25 * float::cos(phase));
            }
        }
        let spec = radial_spectrum(&lum, n);
        let expected_bin = histogram_bin((k - 1.0) / ((n / 2) as f64 - 1.0), SPECTRUM_BINS);
        assert!(
            spec[expected_bin] > 0.99,
            "expected peak at bin {expected_bin}, got {spec:?}"
        );
        let sum: f64 = spec.iter().sum();
        assert!((sum - 1.0).abs() < 1e-9);
    }

    /// Vertical and horizontal stripes both produce coherence close to `1.0`,
    /// orthogonal dominant angles (`0` vs `π/2`), and near-zero orientation
    /// distance because 90-degree scan rotations are matched.
    #[test]
    fn horizontal_vs_vertical_stripes_have_high_coherence_and_rot90_invariance() {
        let n = 64usize;
        let mut vert = Vec::with_capacity(n * n);
        let mut horiz = Vec::with_capacity(n * n);
        let pi2 = 2.0 * core::f64::consts::PI;
        for y in 0..n {
            for x in 0..n {
                let vx = 0.5 + 0.3 * float::cos(pi2 * 4.0 * x as f64 / n as f64);
                let hy = 0.5 + 0.3 * float::cos(pi2 * 4.0 * y as f64 / n as f64);
                vert.push([vx, vx, vx]);
                horiz.push([hy, hy, hy]);
            }
        }
        let r = vec![0.5; n * n];
        let norm = vec![[0.0, 0.0, 1.0]; n * n];
        let sv = MaterialStats::from_grid(&vert, &r, &norm, n);
        let sh = MaterialStats::from_grid(&horiz, &r, &norm, n);
        assert!(sv.orientation_coherence > 0.99);
        assert!(sh.orientation_coherence > 0.99);
        assert!(
            sv.dominant_angle < 0.05 || (sv.dominant_angle - core::f64::consts::PI).abs() < 0.05
        );
        assert!((sh.dominant_angle - core::f64::consts::FRAC_PI_2).abs() < 0.05);
        assert!(sv.distance(&sh).orientation < 0.02);
    }

    /// Tilted tangent-space normals with known slope `nx / nz` recover the exact
    /// analytical mean slope, RMS slope and slope histogram bin.
    #[test]
    fn known_normal_tilt_recovers_exact_slope_statistics() {
        let slope = 0.125;
        let nz = 1.0 / float::sqrt(1.0 + slope * slope);
        let nx = slope * nz;
        let s = flat_grid([0.5; 3], 0.5, [nx, 0.0, nz], 16);
        assert!((s.mean_slope - slope).abs() < 1e-9);
        assert!((s.rms_slope - slope).abs() < 1e-9);
        let bin = histogram_bin(slope * 4.0, SLOPE_BINS);
        assert!((s.slope_hist[bin] - 1.0).abs() < 1e-12);
    }

    /// Scaling a tile's exposure leaves its mean-normalised albedo histograms
    /// identical, while changing contrast shifts the histogram EMD measurably.
    #[test]
    fn albedo_histogram_is_exposure_invariant_and_sensitive_to_contrast() {
        let n = 16usize;
        let low_exp: Vec<[f64; 3]> = (0..n * n)
            .map(|i| if i % 2 == 0 { [0.10; 3] } else { [0.20; 3] })
            .collect();
        let high_exp: Vec<[f64; 3]> = low_exp.iter().map(|p| [p[0] * 3.0; 3]).collect();
        let flat = vec![[0.15; 3]; n * n];
        let r = vec![0.5; n * n];
        let norm = vec![[0.0, 0.0, 1.0]; n * n];

        let s_low = MaterialStats::from_grid(&low_exp, &r, &norm, n);
        let s_high = MaterialStats::from_grid(&high_exp, &r, &norm, n);
        let s_flat = MaterialStats::from_grid(&flat, &r, &norm, n);

        assert!(s_low.distance(&s_high).max_albedo_hist() < 1e-12);
        assert!(s_low.distance(&s_flat).max_albedo_hist() > 0.10);
    }

    /// Roughness histogram captures spread around the mean independently of
    /// absolute mean roughness, and distinguishes smooth vs varied roughness.
    #[test]
    fn roughness_histogram_tracks_spread_around_mean() {
        let n = 16usize;
        let a = vec![[0.5; 3]; n * n];
        let norm = vec![[0.0, 0.0, 1.0]; n * n];
        let varied: Vec<f64> = (0..n * n)
            .map(|i| if i % 2 == 0 { 0.3 } else { 0.7 })
            .collect();
        let flat = vec![0.5; n * n];
        let s_var = MaterialStats::from_grid(&a, &varied, &norm, n);
        let s_flat = MaterialStats::from_grid(&a, &flat, &norm, n);
        assert!(s_var.distance(&s_flat).roughness_hist > 0.15);
        assert!(
            s_var.distance(&s_flat).max_channel_hist() >= s_var.distance(&s_flat).roughness_hist
        );
    }

    /// `tv_distance` and `emd_1d` are zero on identical inputs, symmetric,
    /// bounded in `[0, 1]`, and return `1.0` on mismatched/empty EMD inputs.
    #[test]
    fn tv_and_emd_distances_obey_metric_bounds_and_symmetry() {
        let a = [1.0, 0.0, 0.0, 0.0];
        let b = [0.0, 0.0, 0.0, 1.0];
        assert_eq!(tv_distance(&a, &a), 0.0);
        assert_eq!(emd_1d(&a, &a), 0.0);
        assert!((tv_distance(&a, &b) - 1.0).abs() < 1e-12);
        assert!((tv_distance(&b, &a) - 1.0).abs() < 1e-12);
        assert!((emd_1d(&a, &b) - 0.75).abs() < 1e-12);
        assert!((emd_1d(&b, &a) - 0.75).abs() < 1e-12);
        assert_eq!(emd_1d(&[], &[]), 1.0);
        assert_eq!(emd_1d(&a, &[1.0]), 1.0);
    }

    /// `MaterialStats::from_images` area-averages arbitrary-resolution RGBA8
    /// maps down to `ANALYSIS_SIZE` and matches `from_grid` on uniform inputs.
    #[test]
    fn from_images_downsamples_uniform_maps_accurately() {
        let mut albedo = Image::new(128, 128);
        let mut orm = Image::new(128, 128);
        let mut normal = Image::new(128, 128);
        let srgb = [srgb8(0.4), srgb8(0.3), srgb8(0.2), 255];
        let n_px = [
            encode_component(0.0),
            encode_component(0.0),
            encode_component(1.0),
            255,
        ];
        for y in 0..128 {
            for x in 0..128 {
                albedo.set(x, y, srgb);
                orm.set(x, y, [255, 178, 0, 255]);
                normal.set(x, y, n_px);
            }
        }
        let s = MaterialStats::from_images(&albedo, &orm, &normal);
        assert!((s.mean_albedo[0] - 0.4).abs() < 0.01);
        assert!((s.mean_roughness - 178.0 / 255.0).abs() < 0.005);
        assert!(s.mean_slope < 0.02);
    }
}
