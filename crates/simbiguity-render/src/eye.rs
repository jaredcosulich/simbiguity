//! Getting used to the dark: how the eye's adaptation follows the light.
//!
//! Step from a lamplit hall into a dark room and it is black at first.
//! After a minute shapes appear, and the rods keep gaining sensitivity for
//! half an hour. Step back into the light and you are dazzled for only a
//! second. [`Eye`] models both directions as an exponential approach of
//! `log₁₀` of the adaptation luminance toward the scene's, with the time
//! constants of the textbook dark-adaptation curve (Hecht, Haig & Chase,
//! 1937) and a documented speed-up so a player need not wait half an hour.
//!
//! The eye's state then sets the exposure, through Krawczyk et al.'s
//! adaptation key (SCCG 2005), so the per-pixel [`crate::vision`] stage sees
//! the scene's absolute luminance and the screen shows what an eye in that
//! state would make of it.

use simbiguity_math::float::{self, log10, pow10};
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

/// Photographic middle grey (18 % linear reflectance) that [`AutoExposure`]
/// targets for the adapted scene luminance.
pub const MIDDLE_GREY: f64 = 0.18;

/// Time constant of light adaptation (getting used to *more* light),
/// seconds. Cones and the pupil recover from darkness in about a second.
pub const LIGHT_TAU_S: f64 = 0.4;

/// Time constant of the cone phase of dark adaptation, seconds: cones
/// reach their best in about 7 minutes, five time constants.
pub const CONE_DARK_TAU_S: f64 = 84.0;

/// Time constant of the rod phase of dark adaptation, seconds: rods keep
/// improving for 20 to 30 minutes, five time constants of 5 minutes.
pub const ROD_DARK_TAU_S: f64 = 300.0;

/// The *rod–cone break*, cd/m²: above it, dark adaptation runs at the
/// cones' pace, below it at the rods'. Taken as the middle of the mesopic
/// range on a log scale, `√(0.005 · 5) ≈ 0.16`.
pub const ROD_CONE_BREAK: f64 = 0.158;

/// Seconds of darkness simulated at the true pace before [`DARK_SPEEDUP`]
/// starts. The first minute (the room going from black to dim shapes) is
/// what a player feels; the rest would mean sitting still for half an hour.
pub const FAITHFUL_DARK_S: f64 = 60.0;

/// How much faster than life dark adaptation runs after the first
/// [`FAITHFUL_DARK_S`]: 20×, so the 30-minute rod curve takes about
/// two and a half minutes. Stated on the model card.
pub const DARK_SPEEDUP: f64 = 20.0;

/// The adaptation state of one eye: what luminance it is used to.
///
/// Advance it with [`Eye::step`] on the fixed simulation clock, never the
/// display's frame time, so the same walk through the same rooms adapts
/// identically on every machine (bit-identical states).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Eye {
    /// `log₁₀` of the adaptation luminance (cd/m²).
    log_la: f64,
    /// Seconds spent adapting to the dark without a break.
    dark_s: f64,
}

impl Eye {
    /// An eye fully adapted to luminance `l` (cd/m²).
    pub fn adapted_to(l: f64) -> Eye {
        Eye {
            log_la: log10(l.max(1e-6)),
            dark_s: 0.0,
        }
    }

    /// The luminance the eye is adapted to, cd/m².
    pub fn adaptation_luminance(&self) -> f64 {
        pow10(self.log_la)
    }

    /// Seconds spent adapting to the dark so far (0 while adapting to
    /// light).
    pub fn dark_seconds(&self) -> f64 {
        self.dark_s
    }

    /// Advances the eye by `dt` seconds looking at a scene whose average
    /// luminance is `scene` (cd/m²).
    ///
    /// Adaptation moves `log₁₀ La` toward `log₁₀ scene` exponentially: fast
    /// ([`LIGHT_TAU_S`]) when it gets brighter, slow when it gets darker —
    /// [`CONE_DARK_TAU_S`] above the rod–cone break, [`ROD_DARK_TAU_S`]
    /// below it, with time sped up by [`DARK_SPEEDUP`] after the first
    /// [`FAITHFUL_DARK_S`] seconds.
    pub fn step(&mut self, scene: f64, dt: f64) {
        let target = log10(scene.max(1e-6));
        let dt = dt.max(0.0);
        let (tau, run) = if target >= self.log_la {
            self.dark_s = 0.0;
            (LIGHT_TAU_S, dt)
        } else {
            let faithful = simbiguity_math::clamp_f64(FAITHFUL_DARK_S - self.dark_s, 0.0, dt);
            let run = faithful + (dt - faithful) * DARK_SPEEDUP;
            self.dark_s += dt;
            let tau = if self.log_la > log10(ROD_CONE_BREAK) {
                CONE_DARK_TAU_S
            } else {
                ROD_DARK_TAU_S
            };
            (tau, run)
        };
        let keep = float::exp(-run / tau);
        self.log_la = target + (self.log_la - target) * keep;
    }

    /// The *key*: the screen brightness (0..1, linear) that the luminance
    /// the eye is adapted to should be shown at, from Krawczyk et al.
    /// (2005): `key = 1.03 − 2 / (2 + log₁₀(La + 1))`.
    ///
    /// A daylit room's average shows near mid-grey; a moonlit room's,
    /// fully adapted, only a few percent: the eye adapts, but night still
    /// looks like night.
    pub fn key(&self) -> f64 {
        let la = self.adaptation_luminance();
        (1.03 - 2.0 / (2.0 + log10(la + 1.0))).max(0.01)
    }

    /// The exposure multiplier from cd/m² to a pixel value the eye's state
    /// implies: `key / La`. Bright surroundings mean a low exposure, so a
    /// dark room right after them shows black.
    pub fn exposure(&self) -> f64 {
        self.key() / self.adaptation_luminance()
    }

    /// The eye's exposure as a camera's EV₁₀₀, so a scene can set
    /// [`crate::Scene::ev100`] from it: the inverse of
    /// [`crate::brdf::exposure`], `EV₁₀₀ = log₂(1 / (1.2 · exposure))`.
    pub fn ev100(&self) -> f64 {
        float::ln(1.0 / (1.2 * self.exposure())) / core::f64::consts::LN_2
    }
}

/// A 256-bin log₂-luminance histogram built in Rust for [`AutoExposure`].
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

/// Camera auto-exposure driven by [`Eye`] adaptation and a
/// [`LuminanceHistogram`].
///
/// Generalises the night-vision adaptation model to every scene: the eye's
/// adaptation luminance follows the histogram's trimmed log-mean with the
/// textbook time constants ([`LIGHT_TAU_S`] when brightening, dark adaptation
/// when dimming), and sets EV₁₀₀ so the adapted luminance lands on
/// [`Self::target_grey`] (default [`MIDDLE_GREY`] = 0.18).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutoExposure {
    eye: Eye,
    /// Target exposed linear luminance for the adapted scene mean (default `0.18`).
    pub target_grey: f64,
    /// Dark outlier percentile discarded by the histogram reduction (`0..1`).
    pub low_percentile: f64,
    /// Bright outlier percentile discarded by the histogram reduction (`0..1`).
    pub high_percentile: f64,
    /// Minimum EV₁₀₀ clamp (dark scenes).
    pub min_ev100: f64,
    /// Maximum EV₁₀₀ clamp (bright sunlit scenes).
    pub max_ev100: f64,
}

impl Default for AutoExposure {
    fn default() -> AutoExposure {
        AutoExposure::from_ev100(4.0)
    }
}

impl AutoExposure {
    /// Auto-exposure already adapted to scene luminance `luminance` (cd/m²).
    pub fn adapted_to(luminance: f64) -> AutoExposure {
        AutoExposure {
            eye: Eye::adapted_to(luminance),
            target_grey: MIDDLE_GREY,
            low_percentile: 0.10,
            high_percentile: 0.95,
            min_ev100: -4.0,
            max_ev100: 16.0,
        }
    }

    /// Auto-exposure initialised to match starting exposure `ev100` (so turning
    /// auto-exposure on does not snap on frame 0).
    pub fn from_ev100(ev100: f64) -> AutoExposure {
        let la = 1.2 * MIDDLE_GREY * float::exp(ev100 * core::f64::consts::LN_2);
        AutoExposure::adapted_to(la)
    }

    /// The underlying adaptation [`Eye`].
    pub fn eye(&self) -> &Eye {
        &self.eye
    }

    /// The luminance the auto-exposure is currently adapted to, cd/m².
    pub fn adaptation_luminance(&self) -> f64 {
        self.eye.adaptation_luminance()
    }

    /// Linear exposure multiplier mapping adapted luminance to
    /// [`Self::target_grey`].
    pub fn exposure(&self) -> f64 {
        self.target_grey.max(1e-4) / self.adaptation_luminance().max(1e-6)
    }

    /// Camera EV₁₀₀ corresponding to [`Self::exposure`], clamped to
    /// `[min_ev100, max_ev100]`.
    pub fn ev100(&self) -> f64 {
        let raw = float::ln(1.0 / (1.2 * self.exposure())) / core::f64::consts::LN_2;
        simbiguity_math::clamp_f64(raw, self.min_ev100, self.max_ev100)
    }

    /// Advances adaptation by `dt` seconds toward `scene_luminance` (cd/m²)
    /// and returns the new EV₁₀₀.
    pub fn step_luminance(&mut self, scene_luminance: f64, dt: f64) -> f64 {
        self.eye.step(scene_luminance, dt);
        self.ev100()
    }

    /// Reduces `histogram` with the configured percentile trim, advances
    /// adaptation by `dt` seconds, and returns the new EV₁₀₀.
    #[inline(never)]
    pub fn step_histogram(&mut self, histogram: &LuminanceHistogram, dt: f64) -> f64 {
        let mean = histogram.mean_luminance(self.low_percentile, self.high_percentile);
        self.step_luminance(mean, dt)
    }

    /// Builds a [`LuminanceHistogram`] from `scene` around `eye_pos`, steps
    /// adaptation by `dt` seconds, and returns the new EV₁₀₀.
    #[inline(never)]
    pub fn step_scene(&mut self, scene: &Scene, eye_pos: Vec3, dt: f64) -> f64 {
        let hist = LuminanceHistogram::from_scene(scene, eye_pos);
        self.step_histogram(&hist, dt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        float::abs(a - b) <= tol
    }

    /// Runs `eye` for `seconds` at 60 steps a second looking at `scene`.
    fn run(eye: &mut Eye, scene: f64, seconds: f64) {
        let steps = (seconds * 60.0) as usize;
        for _ in 0..steps {
            eye.step(scene, 1.0 / 60.0);
        }
    }

    /// An eye adapted to a luminance reports that luminance back, and has
    /// spent no time in the dark yet.
    #[test]
    fn adapted_eye_reports_its_luminance() {
        let eye = Eye::adapted_to(50.0);
        assert!(close(eye.adaptation_luminance(), 50.0, 1e-9));
        assert_eq!(eye.dark_seconds(), 0.0);
    }

    /// Determinism: two eyes walked through the same rooms with the same
    /// steps end in bit-identical states, so replays and tests agree.
    #[test]
    fn same_steps_give_bit_identical_eyes() {
        let (mut a, mut b) = (Eye::adapted_to(50.0), Eye::adapted_to(50.0));
        for eye in [&mut a, &mut b] {
            run(eye, 0.01, 90.0);
            run(eye, 200.0, 2.0);
        }
        assert_eq!(a, b);
        assert_eq!(
            a.adaptation_luminance().to_bits(),
            b.adaptation_luminance().to_bits()
        );
    }

    /// Getting used to light takes about a second; getting used to the dark
    /// takes minutes. After one second, an eye stepping into a bright room
    /// has covered over 90 % of the way (in log luminance), one stepping
    /// into a dark room under 2 %.
    #[test]
    fn dark_adaptation_is_slower_than_light_adaptation() {
        let (mut to_light, mut to_dark) = (Eye::adapted_to(0.01), Eye::adapted_to(50.0));
        run(&mut to_light, 50.0, 1.0);
        run(&mut to_dark, 0.01, 1.0);
        let span = log10(50.0) - log10(0.01);
        let lit = (log10(to_light.adaptation_luminance()) - log10(0.01)) / span;
        let dark = (log10(50.0) - log10(to_dark.adaptation_luminance())) / span;
        assert!(lit > 0.9, "light: {lit}");
        assert!(dark < 0.02, "dark: {dark}");
    }

    /// The eye moves toward the scene and never overshoots it: a long wait
    /// in the dark ends adapted to the dark, not darker.
    #[test]
    fn adaptation_settles_on_the_scene() {
        let mut eye = Eye::adapted_to(50.0);
        run(&mut eye, 0.01, 600.0);
        let la = eye.adaptation_luminance();
        assert!(la >= 0.01 && close(la, 0.01, 1e-4), "{la}");
    }

    /// The first minute in the dark runs at life's pace; after that the
    /// 20× speed-up kicks in. One step of 61 s therefore counts as
    /// 60 + 1 × 20 = 80 "eye seconds", shown by matching a cone-phase
    /// exponential with τ = 84 s.
    #[test]
    fn speed_up_starts_after_the_first_minute() {
        let mut eye = Eye::adapted_to(50.0);
        eye.step(1.0, 61.0);
        let expected = float::exp(-80.0 / CONE_DARK_TAU_S) * log10(50.0);
        assert!(close(log10(eye.adaptation_luminance()), expected, 1e-9));
        assert_eq!(eye.dark_seconds(), 61.0);
    }

    /// Below the rod–cone break the slower rod time constant takes over:
    /// one faithful second moves an eye at 0.1 cd/m² by e^(−1/300), not
    /// e^(−1/84).
    #[test]
    fn rods_take_over_below_the_break() {
        let mut eye = Eye::adapted_to(0.1);
        eye.step(0.001, 1.0);
        let expected = -3.0 + (log10(0.1) + 3.0) * float::exp(-1.0 / ROD_DARK_TAU_S);
        assert!(close(log10(eye.adaptation_luminance()), expected, 1e-12));
    }

    /// Light interrupts dark adaptation: the dark clock starts over.
    #[test]
    fn light_resets_the_dark_clock() {
        let mut eye = Eye::adapted_to(50.0);
        run(&mut eye, 0.01, 10.0);
        assert!(eye.dark_seconds() > 9.9);
        eye.step(100.0, 1.0 / 60.0);
        assert_eq!(eye.dark_seconds(), 0.0);
    }

    /// Krawczyk's key: a daylit room's average shows bright, a moonlit
    /// room's dim — the eye adapts, but night still looks like night.
    #[test]
    fn key_is_lower_at_night() {
        let day = Eye::adapted_to(100.0).key();
        let night = Eye::adapted_to(0.01).key();
        assert!(day > 0.4 && day < 1.0, "{day}");
        assert!((0.01..0.05).contains(&night), "{night}");
    }

    /// The EV₁₀₀ the eye reports turns back into the same exposure through
    /// the camera formula, so a scene can be lit by the eye's state.
    #[test]
    fn ev100_round_trips_through_camera_exposure() {
        let eye = Eye::adapted_to(3.0);
        assert!(close(
            crate::brdf::exposure(eye.ev100()),
            eye.exposure(),
            1e-12
        ));
    }

    /// Bright surroundings mean a low exposure: right after the hall, the
    /// eye's exposure is far lower than once it has adapted to the dark.
    #[test]
    fn exposure_rises_as_the_eye_adapts_to_the_dark() {
        let mut eye = Eye::adapted_to(50.0);
        let before = eye.exposure();
        run(&mut eye, 0.01, 150.0);
        assert!(eye.exposure() > 100.0 * before);
    }

    /// On a uniform scene, auto-exposure adapts so the mean exposed linear
    /// luminance lands on middle grey (0.18 ± 10 %).
    #[test]
    fn auto_exposure_converges_to_middle_grey() {
        let scene_lum = 250.0;
        let hist = LuminanceHistogram::from_luminances(&[scene_lum; 64]);
        let mut auto = AutoExposure::adapted_to(2.0);
        for _ in 0..300 {
            auto.step_histogram(&hist, 1.0 / 60.0);
        }
        let exposed = scene_lum * crate::brdf::exposure(auto.ev100());
        assert!(
            (exposed - 0.18).abs() <= 0.18 * 0.10,
            "exposed luminance {exposed} outside 0.18 ± 10%"
        );
    }

    /// Stepping into brighter light follows the eye model's cited light
    /// adaptation time constant (0.4 s ± 5 %): after τ seconds, log₁₀ La has
    /// covered 1 − 1/e of the span.
    #[test]
    fn light_adaptation_time_constant() {
        let lo = 0.01;
        let hi = 100.0;
        let mut auto = AutoExposure::adapted_to(lo);
        let target_frac = 1.0 - float::exp(-1.0);
        let span = log10(hi) - log10(lo);
        let dt = 1.0 / 240.0;
        let mut elapsed = 0.0;
        for _ in 0..2400 {
            auto.step_luminance(hi, dt);
            elapsed += dt;
            let frac = (log10(auto.adaptation_luminance()) - log10(lo)) / span;
            if frac >= target_frac {
                break;
            }
        }
        assert!(
            (elapsed - 0.4).abs() <= 0.4 * 0.05,
            "measured τ = {elapsed} s, expected 0.4 s ± 5%"
        );
    }

    /// Percentile trimming ignores extreme dark borders and single bright
    /// lamp filaments so the histogram mean tracks the body of the scene.
    #[test]
    fn luminance_histogram_trims_bright_and_dark_outliers() {
        let mut hist = LuminanceHistogram::new();
        for _ in 0..90 {
            hist.add_luminance(20.0);
        }
        for _ in 0..5 {
            hist.add_luminance(0.001);
        }
        for _ in 0..4 {
            hist.add_luminance(50_000.0);
        }
        let mean = hist.mean_luminance(0.10, 0.95);
        assert!(
            (mean - 20.0).abs() <= 2.0,
            "trimmed mean {mean} should stay near 20 cd/m²"
        );
        assert_eq!(hist.total(), 99);
        hist.clear();
        assert_eq!(hist.total(), 0);
        assert_eq!(hist.mean_luminance(0.10, 0.95), 1.0);
    }

    /// Building a histogram directly from a PBR scene reflects its lighting
    /// level without GPU readback, and falls back cleanly on empty scenes.
    #[test]
    fn luminance_histogram_from_scene_tracks_light_level() {
        let build = |lux: f64| {
            let mut s = Scene::new();
            s.ambient_lux = lux;
            let m = s.add_mesh(crate::mesh::Mesh::cuboid(Vec3::new(2.0, 2.0, 2.0)));
            s.add_node(
                m,
                simbiguity_math::Mat4::IDENTITY,
                crate::scene::Material::pbr([0.5; 3], 0.6, 0.0),
            );
            LuminanceHistogram::from_scene(&s, Vec3::new(0.0, 1.0, 3.0))
        };
        let dim = build(5.0).mean_luminance(0.10, 0.95);
        let bright = build(500.0).mean_luminance(0.10, 0.95);
        assert!(bright > dim * 50.0, "dim={dim}, bright={bright}");

        let empty = Scene::new();
        let fallback = LuminanceHistogram::from_scene(&empty, Vec3::ZERO);
        assert_eq!(fallback.total(), 1);
    }

    /// Initialising AutoExposure from an EV₁₀₀ matches that EV without
    /// snapping on frame 0 and respects min/max EV clamps.
    #[test]
    fn auto_exposure_from_ev100_round_trips_and_clamps() {
        let mut auto = AutoExposure::from_ev100(6.5);
        assert!(close(auto.ev100(), 6.5, 1e-9));
        auto.min_ev100 = 0.0;
        auto.max_ev100 = 12.0;
        let dark = auto.step_luminance(1e-5, 1000.0);
        assert_eq!(dark, 0.0);
        let sun = auto.step_luminance(1e7, 100.0);
        assert_eq!(sun, 12.0);
    }

    /// Direct checks on histogram binning, RGB insertion, and `AutoExposure::step_scene`.
    #[test]
    fn histogram_helpers_and_step_scene_exercise_binning_and_rgb() {
        let bin = LuminanceHistogram::bin_for_luminance(1.0);
        let log2_mid = LuminanceHistogram::log2_for_bin(bin);
        assert!(log2_mid.abs() < 0.5, "1 cd/m² bin log2 midpoint {log2_mid}");

        let mut h = LuminanceHistogram::new();
        h.add_rgb([10.0, 10.0, 10.0]);
        assert_eq!(h.bin_count(LuminanceHistogram::bin_for_luminance(10.0)), 1);

        let from_rgb = LuminanceHistogram::from_rgb(&[[4.0, 4.0, 4.0], [4.0, 4.0, 4.0]]);
        assert_eq!(from_rgb.total(), 2);
        assert!(close(from_rgb.mean_luminance(0.0, 1.0), 4.0, 1.0));

        let mut s = Scene::new();
        s.ambient_lux = 200.0;
        let m = s.add_mesh(crate::mesh::Mesh::cuboid(Vec3::new(2.0, 2.0, 2.0)));
        s.add_node(
            m,
            simbiguity_math::Mat4::IDENTITY,
            crate::scene::Material::pbr([0.5; 3], 0.6, 0.0),
        );
        let mut auto = AutoExposure::from_ev100(2.0);
        let ev = auto.step_scene(&s, Vec3::new(0.0, 1.6, 3.0), 1.0);
        assert!(ev > 2.0, "bright scene should raise EV100 above 2.0: {ev}");
    }
}
