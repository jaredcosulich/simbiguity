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

use crate::scene::Scene;

pub use crate::eye_histogram::{
    LuminanceHistogram, HISTOGRAM_BINS, HISTOGRAM_MAX_LOG2, HISTOGRAM_MIN_LOG2,
};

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

    /// Reduces a flat interleaved `[r, g, b, ...]` GPU luminance-reduction
    /// frame (exposed at `ev100`) into a [`LuminanceHistogram`], advances
    /// adaptation by `dt` seconds, and returns the new EV₁₀₀. Leaves the
    /// current EV₁₀₀ unchanged when `exposed_rgb` contains no finite pixels.
    #[inline(never)]
    pub fn step_exposed_rgb(&mut self, exposed_rgb: &[f32], ev100: f64, dt: f64) -> f64 {
        let hist = LuminanceHistogram::from_exposed_rgb_flat(exposed_rgb, ev100);
        if hist.total() == 0 {
            return self.ev100();
        }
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

    /// `LuminanceHistogram::from_exposed_rgb` and `from_exposed_rgb_flat`
    /// invert camera exposure `exposure(ev100)` to recover physical luminance,
    /// ignore non-finite pixels, and drive `AutoExposure::step_exposed_rgb`
    /// to middle grey (0.18).
    #[test]
    fn exposed_rgb_histogram_and_auto_exposure_recover_physical_luminance() {
        let ev100 = 8.0;
        let scene_lum = 120.0;
        let exposed = (scene_lum * crate::brdf::exposure(ev100)) as f32;

        let pixels = [
            [exposed, exposed, exposed],
            [f32::NAN, 1.0, 1.0],
            [f32::INFINITY, 0.0, 0.0],
            [exposed, exposed, exposed],
        ];
        let h_arr = LuminanceHistogram::from_exposed_rgb(&pixels, ev100);
        assert_eq!(h_arr.total(), 2);
        let mean_arr = h_arr.mean_luminance(0.0, 1.0);
        assert!(
            (mean_arr - scene_lum).abs() <= scene_lum * 0.06,
            "recovered luminance {mean_arr} != {scene_lum}"
        );

        let flat = [
            exposed,
            exposed,
            exposed,
            f32::NAN,
            0.0,
            0.0,
            exposed,
            exposed,
            exposed,
        ];
        let h_flat = LuminanceHistogram::from_exposed_rgb_flat(&flat, ev100);
        assert_eq!(h_flat, h_arr);

        let mut auto = AutoExposure::from_ev100(2.0);
        let unchanged = auto.step_exposed_rgb(&[f32::NAN, f32::NAN, f32::NAN], 2.0, 0.5);
        assert!(close(unchanged, 2.0, 1e-9));

        for _ in 0..300 {
            let cur_ev = auto.ev100();
            let px = (scene_lum * crate::brdf::exposure(cur_ev)) as f32;
            let frame = [px, px, px, px, px, px, px, px, px];
            auto.step_exposed_rgb(&frame, cur_ev, 1.0 / 60.0);
        }
        let final_exposed = scene_lum * crate::brdf::exposure(auto.ev100());
        assert!(
            (final_exposed - MIDDLE_GREY).abs() <= MIDDLE_GREY * 0.10,
            "final exposed {final_exposed} outside middle grey ± 10%"
        );
    }
}
