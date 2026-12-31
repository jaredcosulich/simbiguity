//! Deterministic dynamic-resolution governor for temporal upscaling.

use simbiguity_math::float;

use super::{DEFAULT_BUDGET_MS, DEFAULT_CALM_FRAMES, DEFAULT_MIN_SCALE, DEFAULT_RECOVER_STEP};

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

    /// Updates the governor's `[min_scale, max_scale]` bounds (e.g. from a
    /// device tier) and clamps the active scale inside the new range.
    pub fn set_bounds(&mut self, min_scale: f64, max_scale: f64) {
        let max_s = if max_scale.is_finite() {
            max_scale.clamp(0.25, 1.0)
        } else {
            self.config.max_scale
        };
        let min_s = if min_scale.is_finite() {
            simbiguity_math::clamp_f64(min_scale, 0.25, max_s)
        } else {
            self.config.min_scale.min(max_s)
        };
        self.config.min_scale = min_s;
        self.config.max_scale = max_s;
        self.scale = simbiguity_math::clamp_f64(self.scale, min_s, max_s);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// `RenderScaleGovernor::set_bounds` clamps the active scale into the new
    /// `[min_scale, max_scale]` window and sanitises out-of-range inputs.
    #[test]
    fn set_bounds_clamps_active_scale_and_sanitizes_limits() {
        let mut gov = RenderScaleGovernor::default();
        assert_eq!(gov.scale(), 1.0);

        gov.set_bounds(0.55, 0.80);
        assert!((gov.config.min_scale - 0.55).abs() < 1e-12);
        assert!((gov.config.max_scale - 0.80).abs() < 1e-12);
        assert!((gov.scale() - 0.80).abs() < 1e-12);

        gov.set_scale(0.55);
        gov.set_bounds(0.65, 0.90);
        assert!((gov.scale() - 0.65).abs() < 1e-12);

        // Inverted or out-of-range bounds clamp cleanly (max first, then min <= max).
        gov.set_bounds(0.10, 2.00);
        assert!((gov.config.min_scale - 0.25).abs() < 1e-12);
        assert!((gov.config.max_scale - 1.0).abs() < 1e-12);
        gov.set_bounds(0.85, 0.60);
        assert!((gov.config.min_scale - 0.60).abs() < 1e-12);
        assert!((gov.config.max_scale - 0.60).abs() < 1e-12);
    }
}
