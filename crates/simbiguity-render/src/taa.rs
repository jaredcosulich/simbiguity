//! Temporal anti-aliasing (TAA): many samples per pixel, spread over time.
//!
//! A pixel shows one sample of the world: whatever is under its centre.
//! A baluster thinner than a pixel is either hit or missed, and as the
//! camera creeps it flickers between the two. That flicker is **aliasing**,
//! and on thin edges it reads as shimmer.
//!
//! The cure is more samples per pixel. TAA takes them over time instead
//! of all at once:
//!
//! 1. **Jitter.** Each frame the projection is nudged by a different
//!    sub-pixel offset ([`jitter`], from the low-discrepancy
//!    [Halton sequence](halton)), so over 16 frames each pixel is sampled at
//!    16 well-spread points inside itself.
//! 2. **Reproject.** The camera may have moved, so last frame's result is
//!    looked up where each point *was* on screen: depth plus one matrix
//!    ([`TaaFrame::reproject`], the camera's motion vectors) give that place.
//! 3. **Clamp.** Anything that moved on its own (a swinging pendulum) leaves
//!    a stale colour in the history. The history is clamped to the range of
//!    colours in this frame's 3 × 3 neighbourhood, so a ghost that is not
//!    near anything on screen now cannot survive.
//! 4. **Blend.** The result is `mix(history, current, blend)`. On a still
//!    view the blend is `1/(n + 1)` for the `n`-th frame, an exact running
//!    mean, until it reaches [`MIN_BLEND`]; a moving camera blends at
//!    least [`MOVING_BLEND`] so the image keeps up.
//!
//! [`resolve`] is the CPU reference of the shader `site/js/shaders/taa.frag`
//! and is what the tests check; [`TaaHistory`] is the per-view state that
//! picks this frame's jitter, blend and ping-pong targets.

use simbiguity_math::{float, Mat4};

/// Default frame time budget for [`RenderScaleGovernor`], milliseconds (60 fps).
pub const DEFAULT_BUDGET_MS: f64 = 1000.0 / 60.0;

/// Default minimum render scale per axis (`0.5` = quarter the pixels).
pub const DEFAULT_MIN_SCALE: f64 = 0.5;

/// Default consecutive calm frames before [`RenderScaleGovernor`] grows the scale back.
pub const DEFAULT_CALM_FRAMES: u32 = 30;

/// Default per-frame scale recovery step once calm.
pub const DEFAULT_RECOVER_STEP: f64 = 0.02;

/// Frames in one jitter cycle: each pixel gets this many distinct samples.
pub const JITTER_PERIOD: u64 = 16;

/// The smallest share of the new frame in the blend on a still view:
/// `1/16`, so 16 frames make a full exact mean of the jitter cycle.
pub const MIN_BLEND: f32 = 1.0 / 16.0;

/// The smallest blend while the camera moves: history is trusted less,
/// so detail that reprojection cannot recover does not smear.
pub const MOVING_BLEND: f32 = 0.1;

/// The two history targets TAA ping-pongs between (after the bloom chain's).
pub const HISTORY_TARGETS: [u32; 2] = [10, 11];

/// Element `index` of the Halton sequence in `base`: the digits of `index`
/// in `base`, mirrored about the point. In base 2: 1 → 0.5, 2 → 0.25,
/// 3 → 0.75, 4 → 0.125 … Each new point lands in the largest gap left by
/// the ones before, so any run of them covers the interval evenly.
pub fn halton(mut index: u64, base: u64) -> f64 {
    let b = base.max(2);
    let mut f = 1.0;
    let mut r = 0.0;
    while index > 0 {
        f /= b as f64;
        r += f * (index % b) as f64;
        index /= b;
    }
    r
}

/// The sub-pixel offset for frame `frame`, in pixels, each axis in
/// `(-0.5, 0.5)`: Halton base 2 across and base 3 up, cycling every
/// [`JITTER_PERIOD`] frames (index 0 is skipped: it is the corner, 0).
pub fn jitter(frame: u64) -> (f64, f64) {
    let i = frame % JITTER_PERIOD + 1;
    (halton(i, 2) - 0.5, halton(i, 3) - 0.5)
}

/// The clip-space nudge that moves a `width × height` image by
/// `(dx, dy)` pixels. Applied after the projection, so `clip.x` gains
/// `2·dx/width · clip.w`: exactly `dx` pixels once divided by `w`.
pub fn jitter_matrix(dx: f64, dy: f64, width: u32, height: u32) -> Mat4 {
    // Column-major: elements 12 and 13 are rows x and y of the w column,
    // so clip.x' = clip.x + (2·dx/width)·clip.w.
    let mut m = Mat4::IDENTITY;
    m.m[12] = 2.0 * dx / f64::from(width.max(1));
    m.m[13] = 2.0 * dy / f64::from(height.max(1));
    m
}

/// What one TAA frame needs: the jittered view-projection to draw with,
/// where last frame's image is, and how to blend.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TaaFrame {
    /// World → clip with this frame's jitter: draw the scene with this.
    pub view_proj: Mat4,
    /// This frame's unjittered clip position → last frame's unjittered clip
    /// position (identity when the camera is still so TAA history never drifts
    /// by the per-frame Halton jitter offset).
    pub reproject: Mat4,
    /// The new frame's share of the result, `(0, 1]`; `1` = no history.
    pub blend: f32,
    /// The history target to read (last frame's result).
    pub read: u32,
    /// The history target to write (this frame's result).
    pub write: u32,
}

/// The state TAA keeps between frames of one view.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TaaHistory {
    frame: u64,
    accumulated: u32,
    previous: Option<(Mat4, u32, u32)>,
}

impl TaaHistory {
    /// A view with no history yet.
    pub fn new() -> TaaHistory {
        TaaHistory::default()
    }

    /// Forgets the history: the next frame is drawn as if it were the first.
    pub fn reset(&mut self) {
        *self = TaaHistory::default();
    }

    /// Frames drawn so far.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Previous frame's unjittered world → clip matrix, if one has been recorded.
    pub fn previous_view_proj(&self) -> Option<Mat4> {
        self.previous.map(|(m, _, _)| m)
    }

    /// Starts frame `self.frame()` for a camera whose unjittered
    /// world → clip matrix is `view_proj`, at `width × height` pixels.
    /// A resized view starts its history over.
    pub fn begin(&mut self, view_proj: &Mat4, width: u32, height: u32) -> TaaFrame {
        self.begin_scaled(view_proj, width, height, width, height)
    }

    /// Like [`Self::begin`], separating the internal render resolution
    /// (`render_width × render_height`) from the display / history resolution
    /// (`display_width × display_height`) for dynamic-resolution TAA
    /// upsampling.
    ///
    /// Jitter is computed in internal render pixels so samples cover each
    /// shaded pixel evenly, while history continuity is keyed on the display
    /// size so changing dynamic render scale never wipes temporal history.
    pub fn begin_scaled(
        &mut self,
        view_proj: &Mat4,
        render_width: u32,
        render_height: u32,
        display_width: u32,
        display_height: u32,
    ) -> TaaFrame {
        let (dx, dy) = jitter(self.frame);
        let jitter = jitter_matrix(dx, dy, render_width, render_height);
        let history = self
            .previous
            .filter(|&(_, w, h)| (w, h) == (display_width, display_height))
            .map(|(m, _, _)| m);
        let (reproject, moving) = match (history, view_proj.inverse()) {
            (Some(prev), Some(inv)) => {
                let r = prev * inv;
                (r, !nearly_identity(&r))
            }
            _ => (Mat4::IDENTITY, false),
        };
        if history.is_none() {
            self.accumulated = 0;
        }
        let mut blend = 1.0 / (self.accumulated as f32 + 1.0);
        blend = blend.max(MIN_BLEND);
        if moving {
            blend = blend.max(MOVING_BLEND);
        }
        let parity = (self.frame % 2) as usize;
        let out = TaaFrame {
            view_proj: jitter * *view_proj,
            reproject,
            blend,
            read: HISTORY_TARGETS[1 - parity],
            write: HISTORY_TARGETS[parity],
        };
        self.previous = Some((*view_proj, display_width, display_height));
        self.accumulated = self.accumulated.saturating_add(1);
        self.frame += 1;
        out
    }
}

/// Configuration for [`RenderScaleGovernor`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderScaleConfig {
    /// Target frame time budget in milliseconds (default `16.667` ms for 60 fps).
    pub budget_ms: f64,
    /// Minimum allowed render scale per axis (`0.25..=1.0`, default `0.5`).
    pub min_scale: f64,
    /// Maximum allowed render scale per axis (default `1.0`).
    pub max_scale: f64,
    /// Consecutive calm frames required before growing the scale back.
    pub calm_frames: u32,
    /// Scale increment per calm frame during recovery.
    pub recover_step: f64,
}

impl Default for RenderScaleConfig {
    fn default() -> RenderScaleConfig {
        RenderScaleConfig {
            budget_ms: DEFAULT_BUDGET_MS,
            min_scale: DEFAULT_MIN_SCALE,
            max_scale: 1.0,
            calm_frames: DEFAULT_CALM_FRAMES,
            recover_step: DEFAULT_RECOVER_STEP,
        }
    }
}

/// Deterministic dynamic-resolution governor driven by measured frame timings.
///
/// The browser side (`site/js/frame-pacer.js`) only measures timings (GPU
/// timer queries via `EXT_disjoint_timer_query_webgl2` when available, else
/// frame cost and frame interval) and feeds them here; this struct decides
/// the render scale deterministically. TAA upsamples the lower-resolution
/// frame back to display size so realism never costs smoothness.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderScaleGovernor {
    /// Governor tuning parameters.
    pub config: RenderScaleConfig,
    scale: f64,
    calm: u32,
    last_gpu_ms: Option<f64>,
}

impl Default for RenderScaleGovernor {
    fn default() -> RenderScaleGovernor {
        RenderScaleGovernor::new(RenderScaleConfig::default())
    }
}

impl RenderScaleGovernor {
    /// Creates a governor starting at `config.max_scale`.
    pub fn new(config: RenderScaleConfig) -> RenderScaleGovernor {
        let max_scale = config.max_scale.clamp(0.25, 1.0);
        let min_scale = simbiguity_math::clamp_f64(config.min_scale, 0.25, max_scale);
        RenderScaleGovernor {
            config: RenderScaleConfig {
                budget_ms: config.budget_ms.max(1.0),
                min_scale,
                max_scale,
                calm_frames: config.calm_frames,
                recover_step: config.recover_step.max(0.0),
            },
            scale: max_scale,
            calm: 0,
            last_gpu_ms: None,
        }
    }

    /// Current render scale (`min_scale..=max_scale`).
    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// Most recent GPU frame time reported via timer query, if any.
    pub fn last_gpu_ms(&self) -> Option<f64> {
        self.last_gpu_ms
    }

    /// Overrides the current scale, clamped to `[min_scale, max_scale]`.
    pub fn set_scale(&mut self, scale: f64) {
        if scale.is_finite() {
            self.scale =
                simbiguity_math::clamp_f64(scale, self.config.min_scale, self.config.max_scale);
        }
    }

    /// Resets the governor to full scale with zero calm streak.
    pub fn reset(&mut self) {
        self.scale = self.config.max_scale;
        self.calm = 0;
        self.last_gpu_ms = None;
    }

    /// Advances the governor by one frame's measured timings and returns the
    /// render scale for the next frame.
    ///
    /// - `cost_ms`: CPU frame work time (milliseconds).
    /// - `interval_ms`: wall-clock interval since the previous frame, if known.
    /// - `gpu_ms`: GPU frame duration from `EXT_disjoint_timer_query`, if available.
    ///
    /// Identical timing sequences produce bit-identical render scales.
    pub fn step(&mut self, cost_ms: f64, interval_ms: Option<f64>, gpu_ms: Option<f64>) -> f64 {
        let budget = self.config.budget_ms;
        let cost = if cost_ms.is_finite() {
            cost_ms.max(0.0)
        } else {
            0.0
        };
        let gpu = gpu_ms.filter(|g| g.is_finite() && *g >= 0.0);
        if let Some(g) = gpu {
            self.last_gpu_ms = Some(g);
        }
        let late = interval_ms
            .filter(|i| i.is_finite() && *i >= 0.0)
            .is_some_and(|i| i > 1.5 * budget);
        let paced = if late {
            interval_ms.unwrap_or(cost).max(cost)
        } else {
            cost
        };
        let load = gpu.map_or(paced, |g| g.max(cost));

        if load > 0.85 * budget {
            let shrink = float::sqrt((0.70 * budget) / load);
            self.scale = simbiguity_math::clamp_f64(
                self.scale * shrink,
                self.config.min_scale,
                self.config.max_scale,
            );
            self.calm = 0;
        } else if load < 0.50 * budget {
            self.calm = self.calm.saturating_add(1);
            if self.calm >= self.config.calm_frames {
                self.scale = simbiguity_math::clamp_f64(
                    self.scale + self.config.recover_step,
                    self.config.min_scale,
                    self.config.max_scale,
                );
            }
        } else {
            self.calm = 0;
        }
        self.scale
    }

    /// Internal render dimensions for a `display_width × display_height` canvas.
    pub fn scaled_dimensions(&self, display_width: u32, display_height: u32) -> (u32, u32) {
        let w = float::round(f64::from(display_width.max(1)) * self.scale) as u32;
        let h = float::round(f64::from(display_height.max(1)) * self.scale) as u32;
        (w.max(1), h.max(1))
    }
}

fn nearly_identity(m: &Mat4) -> bool {
    m.m.iter()
        .zip(Mat4::IDENTITY.m.iter())
        .all(|(a, b)| (a - b).abs() < 1e-9)
}

/// One TAA resolve on the CPU: the reference the shader ports.
///
/// `current` is this frame's image and `history` last frame's result
/// already reprojected (same size, one value per pixel, row-major). Each
/// history value is clamped to the min..max of `current`'s 3 × 3
/// neighbourhood, then `mix(history, current, blend)`.
///
/// If either image is not `width × height` values there is no history to
/// trust, and the result is `current` as it is.
pub fn resolve(
    current: &[f32],
    history: &[f32],
    width: usize,
    height: usize,
    blend: f32,
) -> alloc::vec::Vec<f32> {
    let size = width.saturating_mul(height);
    if current.len() != size || history.len() != size {
        return current.to_vec();
    }
    let mut out = alloc::vec::Vec::with_capacity(size);
    for y in 0..height {
        for x in 0..width {
            let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
            for j in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                for i in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                    let v = current[j * width + i];
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
            let c = current[y * width + x];
            let h = simbiguity_math::clamp_f32(history[y * width + x], lo, hi);
            out.push(h + (c - h) * blend);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;
    use simbiguity_math::Vec3;

    /// The Halton sequence mirrors a number's digits about the point: in
    /// base 2, 1 = 1₂ → 0.1₂ = 0.5, 2 = 10₂ → 0.01₂ = 0.25, 3 = 11₂ → 0.75,
    /// 4 = 100₂ → 0.125; in base 3, 1 → 1/3, 2 → 2/3, 3 = 10₃ → 1/9.
    #[test]
    fn halton_mirrors_the_digits() {
        assert_eq!(halton(0, 2), 0.0);
        assert_eq!(halton(1, 2), 0.5);
        assert_eq!(halton(2, 2), 0.25);
        assert_eq!(halton(3, 2), 0.75);
        assert_eq!(halton(4, 2), 0.125);
        assert!((halton(1, 3) - 1.0 / 3.0).abs() < 1e-15);
        assert!((halton(2, 3) - 2.0 / 3.0).abs() < 1e-15);
        assert!((halton(3, 3) - 1.0 / 9.0).abs() < 1e-15);
    }

    /// The first 16 base-2 Halton points fill the 16 sixteenths of the
    /// interval exactly once each: no gaps, no clumps. That is why 16
    /// jittered frames make a fair 16-sample average of every pixel.
    #[test]
    fn sixteen_halton_points_fill_every_sixteenth() {
        let mut seen = [false; 16];
        for i in 1..=16 {
            let slot = (halton(i, 2) * 16.0) as usize;
            assert!(!seen[slot], "two points in sixteenth {slot}");
            seen[slot] = true;
        }
        assert!(seen.iter().all(|&s| s));
    }

    /// Jitter stays inside the pixel (each axis in −½..½), gives 16
    /// different offsets in a cycle and then repeats, so a still view keeps
    /// averaging the same 16 samples.
    #[test]
    fn jitter_cycles_through_sixteen_offsets_inside_the_pixel() {
        let cycle: Vec<(f64, f64)> = (0..JITTER_PERIOD).map(jitter).collect();
        for (i, &(dx, dy)) in cycle.iter().enumerate() {
            assert!(dx > -0.5 && dx < 0.5 && dy > -0.5 && dy < 0.5);
            assert!(cycle[..i].iter().all(|&o| o != (dx, dy)));
        }
        assert_eq!(jitter(JITTER_PERIOD), cycle[0]);
        assert_eq!(jitter(JITTER_PERIOD + 5), cycle[5]);
    }

    /// The jitter matrix moves the image by whole pixels' fractions: on a
    /// 200 × 100 image a quarter pixel across is 2·0.25/200 = 0.0025 in
    /// clip space and half a pixel up is 2·0.5/100 = 0.01.
    #[test]
    fn jitter_matrix_shifts_clip_space_by_the_pixel_fraction() {
        let m = jitter_matrix(0.25, 0.5, 200, 100);
        let p = m.transform_point(Vec3::new(0.1, -0.2, 0.3));
        assert!((p.x - 0.1025).abs() < 1e-12);
        assert!((p.y - (-0.19)).abs() < 1e-12);
        assert!((p.z - 0.3).abs() < 1e-12);
    }

    /// On a still camera the blend is an exact running mean, 1, ½, ⅓ …,
    /// down to the floor of 1/16; the history targets swap every frame so
    /// a pass never reads the target it writes.
    #[test]
    fn still_view_blends_a_running_mean_with_ping_pong_targets() {
        let mut taa = TaaHistory::new();
        for n in 0..40u32 {
            let f = taa.begin(&Mat4::IDENTITY, 64, 32);
            let expected = (1.0 / (n as f32 + 1.0)).max(MIN_BLEND);
            assert!((f.blend - expected).abs() < 1e-7, "frame {n}: {}", f.blend);
            assert_ne!(f.read, f.write);
            assert!(HISTORY_TARGETS.contains(&f.read) && HISTORY_TARGETS.contains(&f.write));
            assert_eq!(f.reproject.m.len(), 16);
        }
        assert_eq!(taa.frame(), 40);
    }

    /// When the camera moves, history is trusted less: the blend never
    /// drops below 0.1, so the image keeps up with the motion.
    #[test]
    fn moving_camera_blends_at_least_the_moving_floor() {
        let mut taa = TaaHistory::new();
        for n in 0..40 {
            let vp = Mat4::translation(Vec3::new(0.01 * n as f64, 0.0, 0.0));
            let f = taa.begin(&vp, 64, 32);
            assert!(f.blend >= MOVING_BLEND - 1e-7);
        }
    }

    /// Resizing the view or calling reset throws the history away: the
    /// next frame has blend 1, nothing borrowed from an image of another
    /// size.
    #[test]
    fn resize_and_reset_start_the_history_over() {
        let mut taa = TaaHistory::new();
        for _ in 0..5 {
            taa.begin(&Mat4::IDENTITY, 64, 32);
        }
        assert_eq!(taa.begin(&Mat4::IDENTITY, 80, 32).blend, 1.0);
        taa.begin(&Mat4::IDENTITY, 80, 32);
        taa.reset();
        assert_eq!(taa.frame(), 0);
        assert_eq!(taa.begin(&Mat4::IDENTITY, 80, 32).blend, 1.0);
    }

    /// Neighbourhood clamping removes ghosts: a pendulum that was at a
    /// pixel last frame (history 1) but is nowhere near it now (the 3 × 3
    /// neighbourhood is all 0) leaves nothing behind, even when history is
    /// weighted 15 to 1.
    #[test]
    fn resolve_clamps_away_a_ghost() {
        let current = [0.0f32; 9];
        let mut history = [0.0f32; 9];
        history[4] = 1.0;
        let out = resolve(&current, &history, 3, 3, MIN_BLEND);
        assert!(out.iter().all(|&v| v == 0.0));
    }

    /// History that agrees with the neighbourhood is kept: halfway between
    /// a history of 0.4 and a current value of 0.8 is 0.6, when a
    /// neighbour is as dark as 0.2.
    #[test]
    fn resolve_blends_history_inside_the_neighbourhood() {
        let current = [0.2f32, 0.8, 0.8, 0.8];
        let history = [0.4f32; 4];
        let out = resolve(&current, &history, 2, 2, 0.5);
        assert!((out[1] - 0.6).abs() < 1e-6);
        assert!((out[0] - 0.3).abs() < 1e-6);
    }

    /// Images of the wrong size have no usable history: the result is the
    /// current image unchanged rather than an out-of-bounds read.
    #[test]
    fn resolve_with_mismatched_sizes_returns_current() {
        let current = [0.1f32, 0.2, 0.3, 0.4];
        assert_eq!(resolve(&current, &[0.9; 3], 2, 2, 0.5), current.to_vec());
        assert_eq!(resolve(&current, &[0.9; 4], 3, 2, 0.5), current.to_vec());
    }

    /// One frame of a baluster-like bar from x = 7.4 to 8.7 px (1.3 px
    /// wide) at sub-pixel offset `dx`: each pixel is lit if its jittered
    /// centre falls on the bar.
    fn bar_frame(dx: f64, width: usize, height: usize) -> Vec<f32> {
        let mut img = Vec::with_capacity(width * height);
        for _ in 0..height {
            for x in 0..width {
                let s = x as f64 + 0.5 + dx;
                img.push(if (7.4..8.7).contains(&s) { 1.0 } else { 0.0 });
            }
        }
        img
    }

    /// TAA converges on a still scene. A bar 1.3 px wide covers 60% of
    /// pixel 7, but a single sample per pixel sees pixel 7 as fully lit or
    /// fully dark depending on the jitter: shimmer. With TAA, after 16
    /// jittered frames pixel 7 holds the mean of 16 well-spread samples,
    /// within 1/16 of the true 0.6, and one more frame changes the 32 × 16
    /// image by at most 0.5% on average (target ≤ 0.5%). The bar is wider
    /// than a pixel on purpose: then some neighbour always sees it, so the
    /// ghost clamp keeps the history instead of discarding it.
    #[test]
    fn taa_converges_on_static_scene() {
        let (w, h) = (32, 16);
        let mut taa = TaaHistory::new();
        let mut history = alloc::vec![0.0f32; w * h];
        let mut previous = history.clone();
        for _ in 0..=JITTER_PERIOD {
            let f = taa.begin(&Mat4::IDENTITY, w as u32, h as u32);
            let (dx, _) = jitter(taa.frame() - 1);
            previous = history.clone();
            history = resolve(&bar_frame(dx, w, h), &history, w, h, f.blend);
        }
        let mean_change: f32 = history
            .iter()
            .zip(&previous)
            .map(|(a, b)| (a - b).abs())
            .sum::<f32>()
            / (w * h) as f32;
        assert!(mean_change <= 0.005, "mean change {mean_change}");
        assert!(
            (previous[7] - 0.6).abs() <= 1.0 / 16.0,
            "coverage {}",
            previous[7]
        );
    }

    /// Identical timing sequences drive the render-scale governor to
    /// bit-identical scales and stay clamped inside `[min_scale, max_scale]`.
    #[test]
    fn render_scale_governor_is_deterministic_and_bounded() {
        let seq = [
            (4.0, Some(16.0), None),
            (28.0, Some(28.0), Some(30.0)),
            (18.0, Some(18.0), Some(20.0)),
            (3.0, Some(16.0), Some(4.0)),
            (500.0, Some(500.0), Some(500.0)),
        ];
        let mut a = RenderScaleGovernor::default();
        let mut b = RenderScaleGovernor::default();
        for &(cost, interval, gpu) in &seq {
            let sa = a.step(cost, interval, gpu);
            let sb = b.step(cost, interval, gpu);
            assert_eq!(sa.to_bits(), sb.to_bits());
            assert!((a.config.min_scale..=a.config.max_scale).contains(&sa));
        }
        assert_eq!(a.scale(), a.config.min_scale);
        assert_eq!(a.last_gpu_ms(), Some(500.0));
        a.reset();
        assert_eq!(a.scale(), a.config.max_scale);
        assert_eq!(a.last_gpu_ms(), None);
    }

    /// Overload via CPU cost, late interval, or GPU timer shrinks the scale
    /// immediately; calm frames grow it back only after `calm_frames`.
    #[test]
    fn render_scale_governor_shrinks_on_overload_and_recovers() {
        let mut gov = RenderScaleGovernor::new(RenderScaleConfig {
            budget_ms: 16.0,
            min_scale: 0.5,
            max_scale: 1.0,
            calm_frames: 3,
            recover_step: 0.25,
        });
        let after_gpu = gov.step(2.0, Some(16.0), Some(32.0));
        assert!(
            (after_gpu - float::sqrt(0.35)).abs() < 1e-12,
            "after_gpu={after_gpu}"
        );
        gov.step(500.0, Some(16.0), None);
        assert_eq!(gov.scale(), 0.5);
        assert_eq!(gov.scaled_dimensions(800, 600), (400, 300));
        gov.step(1.0, Some(16.0), Some(2.0));
        gov.step(1.0, Some(16.0), Some(2.0));
        assert_eq!(gov.scale(), 0.5);
        assert_eq!(gov.step(1.0, Some(16.0), Some(2.0)), 0.75);
        assert_eq!(gov.step(1.0, Some(16.0), Some(2.0)), 1.0);
        assert_eq!(gov.step(1.0, Some(16.0), Some(2.0)), 1.0);
    }

    /// Changing dynamic internal render size while keeping display size fixed
    /// preserves TAA temporal history; changing display size resets history.
    #[test]
    fn taa_begin_scaled_preserves_history_across_scale_changes() {
        let mut taa = TaaHistory::new();
        assert_eq!(taa.previous_view_proj(), None);
        let vp = Mat4::perspective(1.0, 16.0 / 9.0, 0.1, 100.0);
        let f0 = taa.begin_scaled(&vp, 1280, 720, 1280, 720);
        assert_eq!(f0.blend, 1.0);
        assert_eq!(taa.previous_view_proj(), Some(vp));
        let f1 = taa.begin_scaled(&vp, 960, 540, 1280, 720);
        assert!((f1.blend - 0.5).abs() < 1e-6, "blend={}", f1.blend);
        let f2 = taa.begin_scaled(&vp, 640, 360, 1280, 720);
        assert!((f2.blend - 1.0 / 3.0).abs() < 1e-6, "blend={}", f2.blend);
        let f3 = taa.begin_scaled(&vp, 800, 450, 800, 450);
        assert_eq!(f3.blend, 1.0, "display resize must reset history");
    }

    /// `RenderScaleGovernor::set_scale` clamps manual overrides to `[min_scale, max_scale]`.
    #[test]
    fn governor_set_scale_clamps_within_bounds() {
        let mut gov = RenderScaleGovernor::default();
        gov.set_scale(0.1);
        assert_eq!(gov.scale(), gov.config.min_scale);
        gov.set_scale(2.5);
        assert_eq!(gov.scale(), gov.config.max_scale);
        gov.set_scale(0.75);
        assert_eq!(gov.scale(), 0.75);
    }

    /// On a stationary camera, `TaaHistory::begin_scaled` keeps `reproject`
    /// equal to the identity matrix across jittered frames so history lookups
    /// never drift by the per-frame Halton sub-pixel jitter offset.
    #[test]
    fn still_camera_reproject_is_identity_across_jittered_frames() {
        let mut taa = TaaHistory::new();
        let vp = Mat4::perspective(1.0, 16.0 / 9.0, 0.1, 100.0)
            * Mat4::translation(Vec3::new(0.25, -1.4, -2.5));
        for frame_idx in 0..16 {
            let f = taa.begin_scaled(&vp, 256, 160, 256, 160);
            let max_err = f
                .reproject
                .m
                .iter()
                .zip(Mat4::IDENTITY.m.iter())
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f64, f64::max);
            assert!(
                max_err <= 1e-12,
                "frame {frame_idx}: still-camera reproject drifted by {max_err:.3e}"
            );
            // Subsequent frames still carry non-zero Halton sub-pixel jitter in view_proj.
            if frame_idx > 0 {
                assert_ne!(f.view_proj, vp);
            }
        }
    }
}
