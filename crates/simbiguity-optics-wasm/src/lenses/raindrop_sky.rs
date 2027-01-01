//! Sky strip and RGB caustic histogram renderer for the Raindrop bench.
//!
//! Traces primary (`k = 1`) and secondary (`k = 2`) histograms across
//! [`WATER_DISPERSION_RGB`] and paints a `VIEW_W × VIEW_H` RGBA frame showing
//! the sky brightness band (top) and the RGB angular density profile (bottom)
//! over `θ ∈ [34°, 58°]`.

use alloc::vec::Vec;
use simbiguity_math::float;
use simbiguity_optics::droplet::rainbow_histogram;
use simbiguity_optics::{OpticsError, WATER_DISPERSION_RGB};

use super::render::{write_px, VIEW_H, VIEW_W};

pub(super) const SKY_MIN_DEG: f64 = 34.0;
pub(super) const SKY_MAX_DEG: f64 = 58.0;
pub(super) const HIST_RAYS: usize = 12_000;
pub(super) const HIST_BIN_DEG: f64 = 0.25;

/// Traces RGB antisolar-angle histograms for `internal_reflections` bounces.
pub(super) fn build_rgb_histograms(k: u32) -> Result<[Vec<u32>; 3], OpticsError> {
    let [n_r, n_g, n_b] = WATER_DISPERSION_RGB;
    Ok([
        rainbow_histogram(n_r, k, HIST_RAYS, HIST_BIN_DEG)?,
        rainbow_histogram(n_g, k, HIST_RAYS, HIST_BIN_DEG)?,
        rainbow_histogram(n_b, k, HIST_RAYS, HIST_BIN_DEG)?,
    ])
}

/// Returns the maximum bin count across all 3 RGB histograms within `[lo_bin, hi_bin]`,
/// floored at `1.0` so normalisation never divides by zero.
fn histogram_peak_in_range(hists: &[Vec<u32>; 3], lo_bin: usize, hi_bin: usize) -> f64 {
    let mut peak = 1.0_f64;
    for hist in hists {
        for bin in lo_bin..=hi_bin {
            if let Some(&v) = hist.get(bin) {
                let vf = v as f64;
                if vf > peak {
                    peak = vf;
                }
            }
        }
    }
    peak
}

/// Samples a histogram linearly at `theta_deg`, normalised by `scale`.
fn sample_hist(hist: &[u32], theta_deg: f64, bin_deg: f64, scale: f64) -> f64 {
    if hist.is_empty() || scale <= 0.0 {
        return 0.0;
    }
    let pos = theta_deg / bin_deg - 0.5;
    let max_idx = hist.len() - 1;
    let i0 = float::clamp_f64(float::floor(pos), 0.0, max_idx as f64) as usize;
    let i1 = (i0 + 1).min(max_idx);
    let frac = float::clamp_f64(pos - i0 as f64, 0.0, 1.0);
    let v0 = hist.get(i0).copied().unwrap_or(0) as f64;
    let v1 = hist.get(i1).copied().unwrap_or(0) as f64;
    (v0 + (v1 - v0) * frac) / scale
}

/// Maps normalised RGB caustic density `combined` in `[0, 1]` to a sky-strip RGB triplet.
fn sky_strip_column_rgb(combined: [f64; 3]) -> [u8; 3] {
    let base = [24.0_f64, 32.0, 48.0];
    let gain = [230.0_f64, 218.0, 232.0];
    let mut rgb = [0u8; 3];
    for c in 0..3 {
        let glow = float::powf(float::clamp_f64(combined[c], 0.0, 1.0), 0.62);
        rgb[c] = float::clamp_f64(base[c] + gain[c] * glow, 0.0, 255.0) as u8;
    }
    rgb
}

/// Computes one histogram plot pixel at vertical fraction `norm_y ∈ [0, 1]`.
fn plot_pixel_rgb(norm_y: f64, combined: [f64; 3], is_tick_mark: bool) -> [u8; 3] {
    let mut col: [u8; 3] = if is_tick_mark {
        [110, 124, 148]
    } else {
        [18, 22, 32]
    };
    if norm_y <= combined[0] {
        col[0] = col[0].saturating_add(195);
    }
    if norm_y <= combined[1] {
        col[1] = col[1].saturating_add(195);
    }
    if norm_y <= combined[2] {
        col[2] = col[2].saturating_add(215);
    }
    col
}

/// Renders the rainbow sky strip (top) and RGB histogram profile (bottom) over
/// `θ ∈ [34°, 58°]` from the traced primary and secondary histograms.
#[inline(never)]
pub(super) fn render_sky_strip(hist1: &[Vec<u32>; 3], hist2: &[Vec<u32>; 3], out: &mut Vec<u8>) {
    let (w, h) = (VIEW_W, VIEW_H);
    out.clear();
    out.resize(w * h * 4, 255);

    let lo_bin = float::floor(SKY_MIN_DEG / HIST_BIN_DEG) as usize;
    let hi_bin = float::floor(SKY_MAX_DEG / HIST_BIN_DEG) as usize;
    let peak1 = histogram_peak_in_range(hist1, lo_bin, hi_bin);
    let peak2 = histogram_peak_in_range(hist2, lo_bin, hi_bin);

    let split_y = 136usize;
    let plot_top = split_y + 4;
    let plot_h = (h - plot_top - 4) as f64;

    for x in 0..w {
        let theta = SKY_MIN_DEG + ((x as f64 + 0.5) / w as f64) * (SKY_MAX_DEG - SKY_MIN_DEG);
        let mut combined = [0.0_f64; 3];
        for c in 0..3 {
            let p1 = sample_hist(&hist1[c], theta, HIST_BIN_DEG, peak1);
            let p2 = sample_hist(&hist2[c], theta, HIST_BIN_DEG, peak2);
            combined[c] = (p1 + 0.42 * p2).min(1.0);
        }
        let sky_rgb = sky_strip_column_rgb(combined);
        let is_tick = float::abs(theta - 40.0) < 0.08
            || float::abs(theta - 42.0) < 0.08
            || float::abs(theta - 50.0) < 0.08
            || float::abs(theta - 52.0) < 0.08;

        for y in 0..h {
            let off = (y * w + x) * 4;
            let Some(px) = out.get_mut(off..off + 4) else {
                continue;
            };
            if y < split_y {
                let t = y as f64 / split_y as f64;
                let shade = 0.88 + 0.14 * t;
                let col = [
                    float::clamp_f64(sky_rgb[0] as f64 * shade, 0.0, 255.0) as u8,
                    float::clamp_f64(sky_rgb[1] as f64 * shade, 0.0, 255.0) as u8,
                    float::clamp_f64(sky_rgb[2] as f64 * shade, 0.0, 255.0) as u8,
                ];
                write_px(px, col);
            } else if y < plot_top {
                write_px(px, [70, 82, 102]);
            } else {
                let norm_y = ((h - 3).saturating_sub(y)) as f64 / plot_h;
                write_px(px, plot_pixel_rgb(norm_y, combined, is_tick && y >= h - 7));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// `sample_hist` linearly interpolates between adjacent bins and safely
    /// returns zero on empty histograms or non-positive scales.
    #[test]
    fn sample_hist_interpolates_and_handles_empty_or_zero_scale() {
        assert_eq!(sample_hist(&[], 42.0, 1.0, 10.0), 0.0);
        assert_eq!(sample_hist(&[10, 20], 1.0, 1.0, 0.0), 0.0);
        let mid = sample_hist(&[10, 30], 1.0, 1.0, 20.0);
        assert!((mid - 1.0).abs() <= 1e-12, "mid={mid}");
    }

    /// `histogram_peak_in_range` finds the largest count across RGB channels in
    /// the requested window and floors at 1.0 when all bins are empty.
    #[test]
    fn histogram_peak_in_range_finds_window_max_with_floor_one() {
        let empty = [vec![0, 0, 0], vec![0, 0, 0], vec![0, 0, 0]];
        assert_eq!(histogram_peak_in_range(&empty, 0, 2), 1.0);
        let hists = [vec![1, 50, 2], vec![3, 12, 99], vec![4, 8, 7]];
        assert_eq!(histogram_peak_in_range(&hists, 0, 1), 50.0);
        assert_eq!(histogram_peak_in_range(&hists, 0, 2), 99.0);
    }

    /// `sky_strip_column_rgb` lifts brightness monotonically with caustic density
    /// and `plot_pixel_rgb` highlights RGB bars and degree tick marks.
    #[test]
    fn sky_and_plot_pixel_helpers_respond_to_caustic_density() {
        let dark = sky_strip_column_rgb([0.0, 0.0, 0.0]);
        let bright = sky_strip_column_rgb([1.0, 1.0, 1.0]);
        assert!(bright[0] > dark[0] && bright[1] > dark[1] && bright[2] > dark[2]);
        let bar = plot_pixel_rgb(0.2, [0.8, 0.1, 0.5], false);
        assert!(bar[0] > 180 && bar[1] < 40 && bar[2] > 180);
        let tick = plot_pixel_rgb(0.9, [0.0, 0.0, 0.0], true);
        assert_eq!(tick, [110, 124, 148]);
    }

    /// Rendering traced RGB histograms produces a bright primary bow (~42°),
    /// a visibly darker Alexander's band (~46°), and a secondary bow (~51.5°).
    #[test]
    fn render_sky_strip_shows_primary_bow_alexanders_dark_band_and_secondary_bow() {
        let hist1 = build_rgb_histograms(1).unwrap();
        let hist2 = build_rgb_histograms(2).unwrap();
        let mut rgba = Vec::new();
        render_sky_strip(&hist1, &hist2, &mut rgba);
        assert_eq!(rgba.len(), VIEW_W * VIEW_H * 4);

        let luma_at = |theta: f64| -> f64 {
            let x = (((theta - SKY_MIN_DEG) / (SKY_MAX_DEG - SKY_MIN_DEG)) * VIEW_W as f64)
                .clamp(0.0, (VIEW_W - 1) as f64) as usize;
            let off = (68 * VIEW_W + x) * 4;
            rgba[off] as f64 + rgba[off + 1] as f64 + rgba[off + 2] as f64
        };
        let primary = luma_at(41.8);
        let alexander = luma_at(46.0);
        let secondary = luma_at(51.5);
        assert!(
            primary > alexander + 80.0,
            "primary {primary} should brighten sky over Alexander's band {alexander}"
        );
        assert!(
            secondary > alexander + 25.0,
            "secondary {secondary} should brighten sky over Alexander's band {alexander}"
        );
    }
}
