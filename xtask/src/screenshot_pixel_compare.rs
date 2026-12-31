//! Pure pixel-comparison and photometric helpers for screenshot regression tests.
//!
//! Operates on [`simbiguity_texture::Image`] (RGBA8, rows bottom to top) using
//! existing workspace primitives (`srgb_to_linear`, `brdf::illuminance`,
//! `brdf::exposure`, `tonemap::tonemap`) with zero extra crate dependencies.

use simbiguity_math::Vec3;
use simbiguity_render::brdf::{exposure, illuminance, PI};
use simbiguity_render::scene::LightSource;
use simbiguity_render::tonemap::tonemap;
use simbiguity_render_wasm::materials_scene::{
    bulb_position, AMBIENT_LUX, BULB_LUMENS, EV100, PLASTER, TUNGSTEN,
};
use simbiguity_texture::image::srgb_to_linear;
use simbiguity_texture::Image;

/// Half-open pixel rectangle `[x0, x1) × [y0, y1)` in [`Image`]'s
/// bottom-to-top coordinate system (`y = 0` is the bottom row).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rect {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

impl Rect {
    pub(crate) fn width(self) -> u32 {
        self.x1.saturating_sub(self.x0)
    }

    pub(crate) fn height(self) -> u32 {
        self.y1.saturating_sub(self.y0)
    }

    /// Splits `self` vertically into left and right halves.
    pub(crate) fn split_horizontal(self) -> (Rect, Rect) {
        let mid = self.x0 + self.width() / 2;
        (
            Rect {
                x0: self.x0,
                y0: self.y0,
                x1: mid,
                y1: self.y1,
            },
            Rect {
                x0: mid,
                y0: self.y0,
                x1: self.x1,
                y1: self.y1,
            },
        )
    }

    /// Returns the proportional sub-rectangle `[x0_pct..x1_pct] × [y0_pct..y1_pct]`
    /// (in `0..=100`) measured from `(x0, y0)` (bottom-left).
    pub(crate) fn sub_rect(self, x0_pct: u32, y0_pct: u32, x1_pct: u32, y1_pct: u32) -> Rect {
        let w = self.width();
        let h = self.height();
        let xl = x0_pct.min(100);
        let xr = x1_pct.clamp(xl, 100);
        let yb = y0_pct.min(100);
        let yt = y1_pct.clamp(yb, 100);
        Rect {
            x0: self.x0 + (w * xl) / 100,
            y0: self.y0 + (h * yb) / 100,
            x1: self.x0 + (w * xr) / 100,
            y1: self.y0 + (h * yt) / 100,
        }
    }
}

/// Photometric summary of a sampled image rectangle in display-linear light.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RegionStats {
    pub samples: usize,
    pub mean_luma: f64,
    pub mean_rgb: [f64; 3],
    pub p05_luma: f64,
    pub p50_luma: f64,
    pub p95_luma: f64,
    pub p99_luma: f64,
    pub max_luma: f64,
    /// Fraction of pixels with saturated non-warm hue (`G` or `B` > `R + 10`).
    pub cool_chromatic_fraction: f64,
}

/// Pairwise pixel comparison between two same-sized images over one [`Rect`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PixelComparison {
    /// Mean per-channel sRGB absolute delta in `[0, 1]`.
    pub mean_abs_srgb_diff: f64,
    /// Share of sampled pixels where any RGB channel differs by at least 4/255.
    pub changed_fraction: f64,
    /// Share of sampled pixels where image `a` is linearly brighter than `b`.
    pub brighter_a_fraction: f64,
    /// Ratio `stats_a.mean_luma / stats_b.mean_luma`.
    pub luma_ratio: f64,
    pub stats_a: RegionStats,
    pub stats_b: RegionStats,
}

/// Returns `true` for the near-white demo page background surrounding the canvas.
pub(crate) fn is_page_background(rgba: [u8; 4]) -> bool {
    rgba[0] >= 248 && rgba[1] >= 248 && rgba[2] >= 248
}

/// Converts an sRGB RGBA8 pixel to display-linear RGB in `[0, 1]`.
pub(crate) fn rgba_to_linear_rgb(rgba: [u8; 4]) -> [f64; 3] {
    [
        srgb_to_linear(f64::from(rgba[0]) / 255.0),
        srgb_to_linear(f64::from(rgba[1]) / 255.0),
        srgb_to_linear(f64::from(rgba[2]) / 255.0),
    ]
}

/// Converts an sRGB RGBA8 pixel to display-linear Rec. 709 luminance.
pub(crate) fn rgba_linear_luminance(rgba: [u8; 4]) -> f64 {
    let [r, g, b] = rgba_to_linear_rgb(rgba);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Returns `true` when `rgba` has a visibly saturated cool/green/blue hue
/// (`G` or `B` exceeds `R` by more than 10 levels).
pub(crate) fn is_cool_chromatic(rgba: [u8; 4]) -> bool {
    let mx = rgba[0].max(rgba[1]).max(rgba[2]);
    let mn = rgba[0].min(rgba[1]).min(rgba[2]);
    mx > 30
        && mx.saturating_sub(mn) > 35
        && (rgba[2] > rgba[0].saturating_add(10) || rgba[1] > rgba[0].saturating_add(10))
}

/// Finds the longest contiguous horizontal span `[x0, x1)` of non-background
/// pixels on row `y` within `0..x_limit`.
pub(crate) fn longest_non_background_run(img: &Image, y: u32, x_limit: u32) -> Option<(u32, u32)> {
    let limit = x_limit.min(img.width);
    let mut best_len = 0u32;
    let mut best_span = (0u32, 0u32);
    let mut run_start: Option<u32> = None;

    for x in 0..limit {
        if !is_page_background(img.get(x, y)) {
            if run_start.is_none() {
                run_start = Some(x);
            }
        } else if let Some(s) = run_start.take() {
            let len = x - s;
            if len > best_len {
                best_len = len;
                best_span = (s, x);
            }
        }
    }
    if let Some(s) = run_start {
        let len = limit - s;
        if len > best_len {
            best_len = len;
            best_span = (s, limit);
        }
    }

    (best_len > 0).then_some(best_span)
}

/// Returns `true` when row `y` still belongs to an active canvas band
/// spanning `[x0, x1)` — i.e., at least a quarter of pixels across the band
/// are non-background. This keeps bright interior highlights (such as a lit
/// plaster floor or sun disc) from splitting a canvas prematurely while still
/// stopping cleanly at the white margin below the canvas.
pub(crate) fn row_continues_band(img: &Image, y: u32, x0: u32, x1: u32) -> bool {
    let end = x1.min(img.width);
    if x0 >= end {
        return false;
    }
    let width = end - x0;
    let non_bg = (x0..end)
        .filter(|&x| !is_page_background(img.get(x, y)))
        .count() as u32;
    non_bg * 4 >= width
}

/// Detects the 3D `<canvas>` viewport inside a desktop demo screenshot.
///
/// Scans top-to-bottom across the left 75% of the page (skipping the top
/// 15% header band) to locate the first tall contiguous block of wide
/// non-white runs, stopping at the white margin below the canvas so lower
/// explanation panels are never included. Returns an inset rectangle that
/// stays inside rounded CSS corners.
pub(crate) fn detect_canvas_rect(img: &Image) -> Option<Rect> {
    if img.width < 16 || img.height < 16 {
        return None;
    }
    let x_limit = (img.width * 3) / 4;
    let min_run_w = (img.width / 3).max(8);
    let min_band_h = (img.height / 5).max(8);
    let top_skip = (img.height * 15) / 100;
    let y_start_top = img.height.saturating_sub(1 + top_skip);

    let mut in_band = false;
    let mut band_top = 0u32;
    let mut band_bottom = 0u32;
    let mut band_x0 = img.width;
    let mut band_x1 = 0u32;

    for y in (0..=y_start_top).rev() {
        let wide_run =
            longest_non_background_run(img, y, x_limit).filter(|&(x0, x1)| x1 - x0 >= min_run_w);

        if let Some((x0, x1)) = wide_run {
            if !in_band {
                in_band = true;
                band_top = y;
                band_bottom = y;
                band_x0 = x0;
                band_x1 = x1;
            } else {
                band_bottom = y;
                band_x0 = band_x0.min(x0);
                band_x1 = band_x1.max(x1);
            }
        } else if in_band && row_continues_band(img, y, band_x0, band_x1) {
            band_bottom = y;
        } else if in_band {
            let band_h = band_top - band_bottom + 1;
            if band_h >= min_band_h {
                break;
            }
            in_band = false;
            band_x0 = img.width;
            band_x1 = 0;
        }
    }

    if !in_band {
        return None;
    }
    let raw = Rect {
        x0: band_x0,
        y0: band_bottom,
        x1: band_x1,
        y1: band_top + 1,
    };
    if raw.height() < min_band_h || raw.width() < min_run_w {
        return None;
    }
    let inset = (raw.width().min(raw.height()) / 40).clamp(1, 16);
    Some(Rect {
        x0: raw.x0 + inset,
        y0: raw.y0 + inset,
        x1: raw.x1.saturating_sub(inset),
        y1: raw.y1.saturating_sub(inset),
    })
}

/// Computes linear luminance, RGB mean, percentile dynamic range, and
/// cool-chromatic pixel share over `rect` sampled every `stride` pixels.
pub(crate) fn analyze_region(img: &Image, rect: Rect, stride: u32) -> RegionStats {
    let step = stride.max(1);
    let est = ((rect.width() / step + 1) * (rect.height() / step + 1)) as usize;
    let mut lumas = Vec::with_capacity(est);
    let mut sum_luma = 0.0;
    let mut sum_rgb = [0.0; 3];
    let mut cool = 0usize;

    let mut y = rect.y0;
    while y < rect.y1 {
        let mut x = rect.x0;
        while x < rect.x1 {
            let rgba = img.get(x, y);
            let [lr, lg, lb] = rgba_to_linear_rgb(rgba);
            let luma = 0.2126 * lr + 0.7152 * lg + 0.0722 * lb;
            sum_luma += luma;
            sum_rgb[0] += lr;
            sum_rgb[1] += lg;
            sum_rgb[2] += lb;
            lumas.push(luma);

            if is_cool_chromatic(rgba) {
                cool += 1;
            }
            x += step;
        }
        y += step;
    }

    let n = lumas.len();
    if n == 0 {
        return RegionStats {
            samples: 0,
            mean_luma: 0.0,
            mean_rgb: [0.0; 3],
            p05_luma: 0.0,
            p50_luma: 0.0,
            p95_luma: 0.0,
            p99_luma: 0.0,
            max_luma: 0.0,
            cool_chromatic_fraction: 0.0,
        };
    }
    lumas.sort_by(f64::total_cmp);
    let q = |p: f64| -> f64 {
        let idx = ((p * (n - 1) as f64).round() as usize).min(n - 1);
        lumas[idx]
    };
    let nf = n as f64;
    RegionStats {
        samples: n,
        mean_luma: sum_luma / nf,
        mean_rgb: [sum_rgb[0] / nf, sum_rgb[1] / nf, sum_rgb[2] / nf],
        p05_luma: q(0.05),
        p50_luma: q(0.50),
        p95_luma: q(0.95),
        p99_luma: q(0.99),
        max_luma: lumas[n - 1],
        cool_chromatic_fraction: cool as f64 / nf,
    }
}

/// Compares two same-sized screenshots pixel-by-pixel over `rect`.
pub(crate) fn compare_region(a: &Image, b: &Image, rect: Rect, stride: u32) -> PixelComparison {
    assert_eq!((a.width, a.height), (b.width, b.height));
    let stats_a = analyze_region(a, rect, stride);
    let stats_b = analyze_region(b, rect, stride);
    let step = stride.max(1);
    let mut samples = 0usize;
    let mut sum_abs = 0.0;
    let mut changed = 0usize;
    let mut brighter_a = 0usize;

    let mut y = rect.y0;
    while y < rect.y1 {
        let mut x = rect.x0;
        while x < rect.x1 {
            let pa = a.get(x, y);
            let pb = b.get(x, y);
            let dr = pa[0].abs_diff(pb[0]);
            let dg = pa[1].abs_diff(pb[1]);
            let db = pa[2].abs_diff(pb[2]);
            sum_abs += f64::from(u16::from(dr) + u16::from(dg) + u16::from(db)) / (3.0 * 255.0);
            if dr.max(dg).max(db) >= 4 {
                changed += 1;
            }
            if rgba_linear_luminance(pa) > rgba_linear_luminance(pb) + 1e-4 {
                brighter_a += 1;
            }
            samples += 1;
            x += step;
        }
        y += step;
    }

    let nf = samples.max(1) as f64;
    let luma_ratio = if stats_b.mean_luma > 1e-9 {
        stats_a.mean_luma / stats_b.mean_luma
    } else {
        f64::INFINITY
    };
    PixelComparison {
        mean_abs_srgb_diff: sum_abs / nf,
        changed_fraction: changed as f64 / nf,
        brighter_a_fraction: brighter_a as f64 / nf,
        luma_ratio,
        stats_a,
        stats_b,
    }
}

/// Computes the display-linear luminance predicted by `brdf.rs` +
/// `tonemap.rs` for the plaster floor directly beneath the single 800 lm
/// bulb in `materials_scene(distance, 1)`.
pub(crate) fn predicted_plaster_floor_luma(distance: f64) -> f64 {
    let bulb = LightSource::Point {
        position: bulb_position(distance),
        lumens: BULB_LUMENS,
        range: f64::INFINITY,
        color: TUNGSTEN,
    };
    let direct_lux = illuminance(&bulb, Vec3::ZERO, Vec3::Y);
    let exp = exposure(EV100);
    let mut exposed = [0.0; 3];
    for k in 0..3 {
        let e_k = direct_lux * f64::from(TUNGSTEN[k]) + AMBIENT_LUX;
        exposed[k] = f64::from(PLASTER[k]) * (e_k / PI) * exp;
    }
    let mapped = tonemap(exposed);
    0.2126 * mapped[0] + 0.7152 * mapped[1] + 0.0722 * mapped[2]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled_image(width: u32, height: u32, rgba: [u8; 4]) -> Image {
        let mut img = Image::new(width, height);
        for y in 0..height {
            for x in 0..width {
                img.set(x, y, rgba);
            }
        }
        img
    }

    /// `Rect::width`, `Rect::height`, and `Rect::split_horizontal` handle
    /// typical, odd-width, and degenerate inverted rectangles without panicking.
    #[test]
    fn rect_dimensions_and_horizontal_split_cover_edge_cases() {
        let r = Rect {
            x0: 10,
            y0: 20,
            x1: 31,
            y1: 50,
        };
        assert_eq!(r.width(), 21);
        assert_eq!(r.height(), 30);
        let (left, right) = r.split_horizontal();
        assert_eq!(left.x0, 10);
        assert_eq!(left.x1, 20);
        assert_eq!(right.x0, 20);
        assert_eq!(right.x1, 31);
        assert_eq!(left.width() + right.width(), r.width());

        let sub = r.sub_rect(20, 20, 80, 80);
        assert_eq!(sub.x0, 14);
        assert_eq!(sub.x1, 26);
        assert_eq!(sub.y0, 26);
        assert_eq!(sub.y1, 44);
        assert_eq!(r.sub_rect(90, 90, 40, 40).width(), 0);
        assert_eq!(r.sub_rect(90, 90, 40, 40).height(), 0);

        let inverted = Rect {
            x0: 50,
            y0: 40,
            x1: 10,
            y1: 20,
        };
        assert_eq!(inverted.width(), 0);
        assert_eq!(inverted.height(), 0);
    }

    /// `rgba_to_linear_rgb` and `rgba_linear_luminance` follow sRGB gamma
    /// decoding and Rec. 709 primary luminance weights for endpoints and midtones.
    #[test]
    fn linear_rgb_and_luminance_preserve_srgb_gamma_and_rec709_weights() {
        assert_eq!(rgba_to_linear_rgb([0, 0, 0, 255]), [0.0, 0.0, 0.0]);
        assert!((rgba_linear_luminance([255, 255, 255, 255]) - 1.0).abs() < 1e-12);
        assert!((rgba_linear_luminance([255, 0, 0, 255]) - 0.2126).abs() < 1e-12);
        assert!((rgba_linear_luminance([0, 255, 0, 255]) - 0.7152).abs() < 1e-12);
        assert!((rgba_linear_luminance([0, 0, 255, 255]) - 0.0722).abs() < 1e-12);
        let mid = rgba_linear_luminance([128, 128, 128, 255]);
        assert!(
            mid > 0.20 && mid < 0.23,
            "sRGB 128 linearises to ~0.216, got {mid}"
        );
    }

    /// `is_page_background` and `is_cool_chromatic` separate white page chrome,
    /// warm tungsten neutrals, dark shadows, and saturated cool hues.
    #[test]
    fn cool_chromatic_and_background_predicates_separate_warm_neutral_and_cool_pixels() {
        assert!(is_page_background([255, 255, 255, 255]));
        assert!(is_page_background([248, 248, 248, 255]));
        assert!(!is_page_background([247, 255, 255, 255]));

        assert!(!is_cool_chromatic([200, 180, 140, 255])); // warm tungsten
        assert!(!is_cool_chromatic([150, 150, 150, 255])); // neutral grey
        assert!(!is_cool_chromatic([10, 25, 30, 255])); // dark shadow
        assert!(is_cool_chromatic([60, 180, 220, 255])); // cyan
        assert!(is_cool_chromatic([60, 190, 80, 255])); // green
    }

    /// `longest_non_background_run` returns `None` for blank rows or zero width,
    /// selects the widest run among multiple segments, and clips to `x_limit`.
    #[test]
    fn longest_non_background_run_finds_widest_segment_and_handles_empty_rows() {
        let mut img = filled_image(40, 4, [255, 255, 255, 255]);
        assert_eq!(longest_non_background_run(&img, 1, 40), None);
        assert_eq!(longest_non_background_run(&img, 1, 0), None);

        // Short segment [2..6) and wider segment [12..28) on row 1.
        for x in 2..6 {
            img.set(x, 1, [40, 40, 40, 255]);
        }
        for x in 12..28 {
            img.set(x, 1, [80, 60, 40, 255]);
        }
        assert_eq!(longest_non_background_run(&img, 1, 40), Some((12, 28)));
        assert_eq!(longest_non_background_run(&img, 1, 20), Some((12, 20)));
    }

    /// `detect_canvas_rect` isolates the 3D canvas block, skips short header bars,
    /// stops above a lower explanation panel, and returns `None` for tiny or blank images.
    #[test]
    fn detect_canvas_rect_finds_canvas_and_ignores_lower_panel() {
        assert_eq!(
            detect_canvas_rect(&filled_image(12, 12, [40, 40, 40, 255])),
            None
        );
        assert_eq!(
            detect_canvas_rect(&filled_image(200, 140, [255, 255, 255, 255])),
            None
        );

        let mut img = filled_image(200, 140, [255, 255, 255, 255]);
        // Short thin bar below the top skip (height 4 < min_band_h 28) should be skipped.
        for y in 112..116 {
            for x in 20..130 {
                img.set(x, y, [120, 120, 120, 255]);
            }
        }
        // Dark 3D canvas in the middle-left (y in 40..105 in bottom-up coords)
        // with a bright near-white floor hotspot across its lower middle that
        // must not truncate the detected viewport.
        for y in 40..105 {
            for x in 20..130 {
                let color = if (46..72).contains(&y) && (45..105).contains(&x) {
                    [252, 250, 249, 255]
                } else {
                    [60, 50, 40, 255]
                };
                img.set(x, y, color);
            }
        }
        // Lower explanation panel below a 10px white margin (y in 5..30).
        for y in 5..30 {
            for x in 20..130 {
                img.set(x, y, [240, 240, 240, 255]);
            }
        }
        assert!(row_continues_band(&img, 55, 20, 130));
        assert!(!row_continues_band(&img, 35, 20, 130));
        assert!(!row_continues_band(&img, 55, 50, 50));

        let rect = detect_canvas_rect(&img).expect("canvas must be detected");
        assert!(
            rect.y0 >= 40 && rect.y1 <= 105 && rect.x0 >= 20 && rect.x1 <= 130,
            "detected rect {rect:?} must stay strictly inside canvas [20..130, 40..105]"
        );
        assert!(rect.width() >= 90 && rect.height() >= 55);
    }

    /// `analyze_region` returns zero stats for empty rectangles, clamps stride 0
    /// to 1, and produces monotonic luminance percentiles on a gradient.
    #[test]
    fn analyze_region_handles_empty_rect_and_computes_percentiles_and_cool_share() {
        let mut img = Image::new(20, 10);
        for y in 0..10 {
            for x in 0..20 {
                let v = (x * 12) as u8;
                img.set(x, y, [v, v, v, 255]);
            }
        }
        let empty = analyze_region(
            &img,
            Rect {
                x0: 5,
                y0: 5,
                x1: 5,
                y1: 5,
            },
            1,
        );
        assert_eq!(empty.samples, 0);
        assert_eq!(empty.mean_luma, 0.0);

        let full = analyze_region(
            &img,
            Rect {
                x0: 0,
                y0: 0,
                x1: 20,
                y1: 10,
            },
            0,
        );
        assert_eq!(full.samples, 200);
        assert!(full.p05_luma < full.p50_luma && full.p50_luma < full.p95_luma);
        assert!(full.p95_luma <= full.p99_luma && full.p99_luma <= full.max_luma);
        assert!(full.max_luma > 0.70);
        assert_eq!(full.cool_chromatic_fraction, 0.0);
    }

    /// `compare_region` reports zero diff on identical frames, measures sRGB
    /// gamma-aware brightness ratios, returns infinity against a black frame,
    /// and flags cool-chromatic pixels absent from warm scenes.
    #[test]
    fn compare_region_distinguishes_identical_dimmer_and_chromatic_frames() {
        let rect = Rect {
            x0: 0,
            y0: 0,
            x1: 16,
            y1: 16,
        };
        let bright = filled_image(16, 16, [200, 180, 140, 255]);
        let same = compare_region(&bright, &bright, rect, 1);
        assert_eq!(same.changed_fraction, 0.0);
        assert_eq!(same.mean_abs_srgb_diff, 0.0);
        assert!((same.luma_ratio - 1.0).abs() < 1e-12);
        assert_eq!(same.stats_a.cool_chromatic_fraction, 0.0);

        let dimmer = filled_image(16, 16, [140, 126, 98, 255]);
        let drop = compare_region(&bright, &dimmer, rect, 1);
        assert_eq!(drop.changed_fraction, 1.0);
        assert_eq!(drop.brighter_a_fraction, 1.0);
        assert!(
            drop.luma_ratio > 2.0,
            "linear ratio should reflect sRGB gamma (> 2.0), got {}",
            drop.luma_ratio
        );

        let black = filled_image(16, 16, [0, 0, 0, 255]);
        let vs_black = compare_region(&bright, &black, rect, 1);
        assert!(vs_black.luma_ratio.is_infinite());

        let cyan = filled_image(16, 16, [70, 210, 230, 255]);
        let chrom = compare_region(&cyan, &bright, rect, 1);
        assert_eq!(chrom.stats_a.cool_chromatic_fraction, 1.0);
        assert_eq!(chrom.stats_b.cool_chromatic_fraction, 0.0);
    }

    /// `predicted_plaster_floor_luma` produces bounded display-linear luminance
    /// that decreases monotonically as the overhead bulb moves farther away.
    #[test]
    fn predicted_plaster_floor_luma_follows_inverse_square_drop() {
        let l1 = predicted_plaster_floor_luma(1.0);
        let l2 = predicted_plaster_floor_luma(2.0);
        let l4 = predicted_plaster_floor_luma(4.0);
        assert!(
            l1 > 0.0 && l1 < 1.0,
            "1 m floor luma must be in (0, 1), got {l1}"
        );
        assert!(
            l1 > l2 && l2 > l4,
            "expected l1 ({l1}) > l2 ({l2}) > l4 ({l4})"
        );
    }
}
