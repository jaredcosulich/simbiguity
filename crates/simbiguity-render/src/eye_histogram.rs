//! 256-bin log₂-luminance histogram used by [`crate::eye::AutoExposure`].

use simbiguity_math::float;
use simbiguity_math::Vec3;

use crate::brdf::illuminance;
use crate::scene::{Scene, Shading};

/// Bins in a [`LuminanceHistogram`]: 256 bins across 26 photographic stops
/// gives ~0.10-stop resolution (≤ 3.6 % worst-case quantisation error).
pub const HISTOGRAM_BINS: usize = 256;

/// Lowest log₂ luminance (cd/m²) represented in [`LuminanceHistogram`]
/// (`2⁻¹⁰ ≈ 0.001` cd/m², starlight).
pub const HISTOGRAM_MIN_LOG2: f64 = -10.0;

/// Highest log₂ luminance (cd/m²) represented in [`LuminanceHistogram`]
/// (`2¹⁶ = 65 536` cd/m², sunlit snow).
pub const HISTOGRAM_MAX_LOG2: f64 = 16.0;

/// A 256-bin log₂-luminance histogram built in Rust for [`crate::eye::AutoExposure`].
///
/// Bins span [`HISTOGRAM_MIN_LOG2`] to [`HISTOGRAM_MAX_LOG2`] (26 stops,
/// ~0.10 stop per bin). Trimming the darkest and brightest percentiles lets
/// exposure follow the scene's body instead of a single lamp filament or
/// black border.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LuminanceHistogram {
    bins: [u32; HISTOGRAM_BINS],
    total: u32,
}

impl Default for LuminanceHistogram {
    fn default() -> LuminanceHistogram {
        LuminanceHistogram::new()
    }
}

impl LuminanceHistogram {
    /// An empty histogram with zero samples.
    pub const fn new() -> LuminanceHistogram {
        LuminanceHistogram {
            bins: [0; HISTOGRAM_BINS],
            total: 0,
        }
    }

    /// Resets all bin counts to zero.
    pub fn clear(&mut self) {
        self.bins = [0; HISTOGRAM_BINS];
        self.total = 0;
    }

    /// Maps a positive luminance (cd/m²) to its bin index `0..HISTOGRAM_BINS`.
    pub fn bin_for_luminance(luminance: f64) -> usize {
        let l = if luminance.is_finite() {
            luminance.max(1e-6)
        } else {
            1e-6
        };
        let log2_l = float::ln(l) / core::f64::consts::LN_2;
        let span = HISTOGRAM_MAX_LOG2 - HISTOGRAM_MIN_LOG2;
        let t = ((log2_l - HISTOGRAM_MIN_LOG2) / span).clamp(0.0, 1.0);
        let idx = float::floor(t * (HISTOGRAM_BINS as f64)) as usize;
        idx.min(HISTOGRAM_BINS - 1)
    }

    /// The log₂ luminance (cd/m²) at the centre of bin `bin`.
    pub fn log2_for_bin(bin: usize) -> f64 {
        let clamped = bin.min(HISTOGRAM_BINS - 1);
        let span = HISTOGRAM_MAX_LOG2 - HISTOGRAM_MIN_LOG2;
        HISTOGRAM_MIN_LOG2 + ((clamped as f64) + 0.5) / (HISTOGRAM_BINS as f64) * span
    }

    /// Records one linear luminance sample (cd/m²).
    pub fn add_luminance(&mut self, luminance: f64) {
        let bin = Self::bin_for_luminance(luminance);
        self.bins[bin] = self.bins[bin].saturating_add(1);
        self.total = self.total.saturating_add(1);
    }

    /// Records one linear RGB radiance sample (cd/m² per channel) using
    /// Rec. 709 photopic luminance weights.
    pub fn add_rgb(&mut self, rgb: [f32; 3]) {
        let y = 0.2126 * f64::from(rgb[0].max(0.0))
            + 0.7152 * f64::from(rgb[1].max(0.0))
            + 0.0722 * f64::from(rgb[2].max(0.0));
        self.add_luminance(y);
    }

    /// Builds a histogram from scalar luminance samples (cd/m²).
    pub fn from_luminances(samples: &[f64]) -> LuminanceHistogram {
        let mut h = LuminanceHistogram::new();
        for &s in samples {
            h.add_luminance(s);
        }
        h
    }

    /// Builds a histogram from linear HDR RGB pixel samples (cd/m²).
    pub fn from_rgb(pixels: &[[f32; 3]]) -> LuminanceHistogram {
        let mut h = LuminanceHistogram::new();
        for &p in pixels {
            h.add_rgb(p);
        }
        h
    }

    /// Builds a histogram from pre-tonemap **exposed** linear HDR RGB pixels
    /// produced by the GPU luminance-reduction pass (`LUM_REDUCE_TARGET`),
    /// dividing out [`crate::brdf::exposure`]`(ev100)` to recover physical
    /// scene luminance (cd/m²). Non-finite samples are ignored.
    #[inline(never)]
    pub fn from_exposed_rgb(pixels: &[[f32; 3]], ev100: f64) -> LuminanceHistogram {
        let inv_exp = 1.0 / crate::brdf::exposure(ev100).max(1e-12);
        let mut h = LuminanceHistogram::new();
        for &p in pixels {
            if !(p[0].is_finite() && p[1].is_finite() && p[2].is_finite()) {
                continue;
            }
            let y_exposed = 0.2126 * f64::from(p[0].max(0.0))
                + 0.7152 * f64::from(p[1].max(0.0))
                + 0.0722 * f64::from(p[2].max(0.0));
            h.add_luminance(y_exposed * inv_exp);
        }
        h
    }

    /// Builds a histogram from a flat interleaved `[r0, g0, b0, ...]` slice of
    /// pre-tonemap exposed linear HDR pixels (such as the `16 × 16` GPU
    /// reduction target read back over WASM linear memory).
    #[inline(never)]
    pub fn from_exposed_rgb_flat(rgb: &[f32], ev100: f64) -> LuminanceHistogram {
        let inv_exp = 1.0 / crate::brdf::exposure(ev100).max(1e-12);
        let mut h = LuminanceHistogram::new();
        for px in rgb.chunks_exact(3) {
            if !(px[0].is_finite() && px[1].is_finite() && px[2].is_finite()) {
                continue;
            }
            let y_exposed = 0.2126 * f64::from(px[0].max(0.0))
                + 0.7152 * f64::from(px[1].max(0.0))
                + 0.0722 * f64::from(px[2].max(0.0));
            h.add_luminance(y_exposed * inv_exp);
        }
        h
    }

    /// Deterministically reduces a [`Scene`]'s visible PBR surfaces and lights
    /// around `eye` into a log-luminance histogram without a GPU readback.
    ///
    /// Samples each visible opaque PBR node's surface radiance (diffuse bounce
    /// from probes or ambient + direct light from `scene.lights` + emission)
    /// weighted by proximity to `eye`, so walking from a dark room into a
    /// sunlit one shifts the histogram immediately and deterministically.
    #[inline(never)]
    pub fn from_scene(scene: &Scene, eye: Vec3) -> LuminanceHistogram {
        let mut h = LuminanceHistogram::new();
        let inv_pi = core::f64::consts::FRAC_1_PI;
        for (i, n) in scene.nodes.iter().enumerate() {
            if !n.visible || n.material.shading != Shading::Pbr || n.material.is_blended() {
                continue;
            }
            let bounds = scene.world_bounds(crate::scene::NodeId(i));
            let centre = (bounds.min + bounds.max) * 0.5;
            let to_eye = eye - centre;
            let dist = to_eye.length();
            if dist > 40.0 {
                continue;
            }
            let normal = to_eye.normalize().unwrap_or(Vec3::Y);
            let mut irr = match &scene.probes {
                Some(p) if p.updated_count() > 0 => p.irradiance(centre, normal),
                _ => [scene.ambient_lux.max(0.0); 3],
            };
            for light in &scene.lights {
                let e = illuminance(light, centre, normal);
                if e > 0.0 {
                    let c = match *light {
                        crate::scene::LightSource::Sun { color, .. }
                        | crate::scene::LightSource::Point { color, .. }
                        | crate::scene::LightSource::Spot { color, .. }
                        | crate::scene::LightSource::Projector { color, .. }
                        | crate::scene::LightSource::Area { color, .. } => color,
                    };
                    irr[0] += e * f64::from(c[0]);
                    irr[1] += e * f64::from(c[1]);
                    irr[2] += e * f64::from(c[2]);
                }
            }
            let diffuse = f64::from(1.0 - n.material.metallic.clamp(0.0, 1.0));
            let albedo = n.material.color.map(f64::from);
            let emit = f64::from(n.material.emissive.max(0.0));
            let rad = [
                (albedo[0] * diffuse * irr[0] * inv_pi + albedo[0] * emit) as f32,
                (albedo[1] * diffuse * irr[1] * inv_pi + albedo[1] * emit) as f32,
                (albedo[2] * diffuse * irr[2] * inv_pi + albedo[2] * emit) as f32,
            ];
            let weight = if dist < 4.0 {
                4
            } else if dist < 12.0 {
                2
            } else {
                1
            };
            for _ in 0..weight {
                h.add_rgb(rad);
            }
        }
        if h.total == 0 {
            let fallback = (scene.ambient_lux.max(0.0) * inv_pi).max(1e-3);
            h.add_luminance(fallback);
        }
        h
    }

    /// Total samples recorded across all bins.
    pub fn total(&self) -> u32 {
        self.total
    }

    /// Count in bin `bin` (0 if out of range).
    pub fn bin_count(&self, bin: usize) -> u32 {
        self.bins.get(bin).copied().unwrap_or(0)
    }

    /// Raw bin counts.
    pub fn bins(&self) -> &[u32; HISTOGRAM_BINS] {
        &self.bins
    }

    /// Percentile-trimmed geometric mean luminance (cd/m²), ignoring samples
    /// below `low_percentile` and above `high_percentile` (`0..=1`).
    /// Returns `1.0` when the histogram is empty.
    pub fn mean_luminance(&self, low_percentile: f64, high_percentile: f64) -> f64 {
        if self.total == 0 {
            return 1.0;
        }
        let lo_p = low_percentile.clamp(0.0, 1.0);
        let hi_p = simbiguity_math::clamp_f64(high_percentile, lo_p, 1.0);
        let total = f64::from(self.total);
        let lo_count = lo_p * total;
        let hi_count = (hi_p * total).max(lo_count + 1.0).min(total);

        let mut seen = 0.0;
        let mut weighted_log2 = 0.0;
        let mut weight_sum = 0.0;
        for (bin, &count) in self.bins.iter().enumerate() {
            if count == 0 {
                continue;
            }
            let start = seen;
            let end = seen + f64::from(count);
            seen = end;
            let keep_lo = start.max(lo_count);
            let keep_hi = end.min(hi_count);
            if keep_hi > keep_lo {
                let w = keep_hi - keep_lo;
                weighted_log2 += w * Self::log2_for_bin(bin);
                weight_sum += w;
            }
        }
        if weight_sum <= 0.0 {
            return 1.0;
        }
        float::exp((weighted_log2 / weight_sum) * core::f64::consts::LN_2)
    }
}
