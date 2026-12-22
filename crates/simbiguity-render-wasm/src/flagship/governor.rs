//! Deterministic ordered quality-ladder governor for the flagship period room.
//!
//! Extends [`RenderScaleGovernor`] into an ordered ladder that spends GI cost
//! knobs before touching internal render scale (which is floored at `0.75`
//! while walking so TAA upscaling stays sharp), ignores still→moving
//! transition frames, demotes at most one rung per overload window, and spends
//! spare frame time climbing back up on every rung including `ProbeGi`:
//!
//! 0. [`QualityRung::Full`] — full render scale, full RT GI, 2048px cascades
//! 1. [`QualityRung::GiScale`] — half-axis (`0.5×`) RT GI dispatch grid
//! 2. [`QualityRung::GiSamples`] — reduced GI spatial reuse & amortised probes
//! 3. [`QualityRung::RenderScale`] — dynamic internal render scale (`0.75..=1.0` while walking)
//! 4. [`QualityRung::ShadowResolution`] — 1024px directional shadow cascades
//! 5. [`QualityRung::ProbeGi`] — probe-GI safety net while moving; climbs back
//!    out into ray-traced GI when walking has headroom (with widening hold on
//!    re-demotion) or when the camera stops.

use simbiguity_render::{shadow::CASCADE_MAP_SIZE, RenderScaleGovernor};

/// Reduced shadow-cascade atlas size selected on [`QualityRung::ShadowResolution`] and below.
pub const REDUCED_SHADOW_CASCADE_SIZE: u32 = 1024;
/// Reduced RT GI per-axis dispatch scale selected on [`QualityRung::GiScale`] and below.
pub const REDUCED_GI_SCALE: f64 = 0.5;
/// Reduced RT GI sample / amortisation factor on [`QualityRung::GiSamples`] and below.
pub const REDUCED_GI_SAMPLES: f64 = 0.5;
/// Minimum internal render scale permitted while walking so temporal upscaling stays sharp.
pub const WALK_MIN_RENDER_SCALE: f64 = 0.75;
/// Moving frames ignored immediately after a still→moving transition so the last
/// slow converging still frame is never scored as a walking overload.
pub const MOTION_TRANSITION_GRACE_FRAMES: u32 = 2;
/// Consecutive over-budget moving frames before demoting one rung.
pub const DEMOTE_OVERLOAD_FRAMES: u32 = 2;
/// Consecutive under-budget walking frames before climbing one rung.
pub const WALK_PROMOTE_CALM_FRAMES: u32 = 12;
/// Maximum widening multiplier applied to [`WALK_PROMOTE_CALM_FRAMES`] after
/// repeated re-demotions (caps the hold at `WALK_PROMOTE_CALM_FRAMES * 8`).
pub const MAX_PROMOTE_HOLD_MULTIPLIER: u32 = 8;
/// Consecutive still frames before climbing one discrete rung toward [`QualityRung::Full`].
pub const STILL_PROMOTE_FRAMES: u32 = 3;
/// Render-scale recovery increment per still frame once discrete rungs are restored.
pub const STILL_SCALE_STEP: f64 = 0.125;
/// Maximum render scale used while holding [`QualityRung::ProbeGi`] during a walk.
pub const PROBE_WALK_MAX_SCALE: f64 = 1.0;

/// Ordered quality rungs from full realism (`0`) to probe-GI safety net (`5`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum QualityRung {
    /// Full native render scale, full RT GI, full shadow cascades.
    Full = 0,
    /// Half-axis (`0.5×`) RT GI dispatch scale (render scale stays sharp).
    GiScale = 1,
    /// Reduced GI spatial samples and amortised probe/denoiser passes.
    GiSamples = 2,
    /// Dynamic internal render scale (`0.75..=1.0` while walking) with TAA upsampling.
    RenderScale = 3,
    /// Reduced directional shadow-cascade atlas resolution (`1024px`).
    ShadowResolution = 4,
    /// Probe GI fallback while walking; calm walking or still frames restore ray-traced GI.
    ProbeGi = 5,
}

impl QualityRung {
    /// Stable integer code exposed in flagship WASM readouts (`0..=5`).
    pub const fn code(self) -> u8 {
        self as u8
    }

    /// One rung lower in quality (saturating at [`QualityRung::ProbeGi`]).
    pub const fn demote(self) -> QualityRung {
        match self {
            QualityRung::Full => QualityRung::GiScale,
            QualityRung::GiScale => QualityRung::GiSamples,
            QualityRung::GiSamples => QualityRung::RenderScale,
            QualityRung::RenderScale => QualityRung::ShadowResolution,
            QualityRung::ShadowResolution | QualityRung::ProbeGi => QualityRung::ProbeGi,
        }
    }

    /// One rung higher in quality (saturating at [`QualityRung::Full`]).
    pub const fn promote(self) -> QualityRung {
        match self {
            QualityRung::Full | QualityRung::GiScale => QualityRung::Full,
            QualityRung::GiSamples => QualityRung::GiScale,
            QualityRung::RenderScale => QualityRung::GiSamples,
            QualityRung::ShadowResolution => QualityRung::RenderScale,
            QualityRung::ProbeGi => QualityRung::ShadowResolution,
        }
    }

    /// GI per-axis dispatch scale implied by this rung (`1.0` or `0.5`).
    pub const fn gi_scale(self) -> f64 {
        if (self as u8) >= (QualityRung::GiScale as u8) {
            REDUCED_GI_SCALE
        } else {
            1.0
        }
    }

    /// GI sample/amortisation multiplier implied by this rung (`1.0` or `0.5`).
    pub const fn gi_samples(self) -> f64 {
        if (self as u8) >= (QualityRung::GiSamples as u8) {
            REDUCED_GI_SAMPLES
        } else {
            1.0
        }
    }

    /// Sun shadow-cascade atlas resolution implied by this rung (`2048` or `1024`).
    pub const fn shadow_resolution(self) -> u32 {
        if (self as u8) >= (QualityRung::ShadowResolution as u8) {
            REDUCED_SHADOW_CASCADE_SIZE
        } else {
            CASCADE_MAP_SIZE
        }
    }

    /// Whether this rung selects probe GI instead of ray-traced GI.
    pub const fn use_probe_gi(self) -> bool {
        matches!(self, QualityRung::ProbeGi)
    }
}

/// Snapshot of every rendering parameter controlled by [`QualityLadder`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QualityState {
    /// Active rung on the ordered quality ladder.
    pub rung: QualityRung,
    /// Dynamic internal render scale (`0.75..=1.0` while walking; manual overrides may go to `0.5`).
    pub render_scale: f64,
    /// RT GI dispatch scale (`1.0` or `0.5`).
    pub gi_scale: f64,
    /// RT GI sample/amortisation factor (`1.0` or `0.5`).
    pub gi_samples: f64,
    /// Directional shadow-cascade atlas side in pixels (`2048` or `1024`).
    pub shadow_resolution: u32,
    /// When `true`, switch to probe GI (`?gi=probes` path) until headroom or still frames return.
    pub use_probe_gi: bool,
}

fn walk_min_scale(governor: &RenderScaleGovernor) -> f64 {
    governor
        .config
        .min_scale
        .max(WALK_MIN_RENDER_SCALE)
        .min(governor.config.max_scale)
}

fn clamp_governor_to_walk_floor(governor: &mut RenderScaleGovernor, walk_floor: f64) {
    if governor.scale() < walk_floor {
        governor.set_scale(walk_floor);
    }
}

/// Deterministic adaptive quality ladder backed by [`RenderScaleGovernor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QualityLadder {
    rung: QualityRung,
    overload_streak: u32,
    calm_streak: u32,
    still_streak: u32,
    was_moving: bool,
    frames_since_motion_change: u32,
    promote_hold_mult: u32,
    promoted_this_walk: bool,
}

impl Default for QualityLadder {
    fn default() -> QualityLadder {
        QualityLadder::new()
    }
}

impl QualityLadder {
    /// Creates a quality ladder starting at [`QualityRung::Full`].
    pub const fn new() -> QualityLadder {
        QualityLadder {
            rung: QualityRung::Full,
            overload_streak: 0,
            calm_streak: 0,
            still_streak: 0,
            was_moving: false,
            frames_since_motion_change: 0,
            promote_hold_mult: 1,
            promoted_this_walk: false,
        }
    }

    /// Current rung on the quality ladder.
    pub const fn rung(&self) -> QualityRung {
        self.rung
    }

    /// Frames elapsed since the last still↔moving transition.
    pub const fn frames_since_motion_change(&self) -> u32 {
        self.frames_since_motion_change
    }

    /// Current calm-frame hold required before promoting one rung while walking.
    pub const fn promote_hold_frames(&self) -> u32 {
        WALK_PROMOTE_CALM_FRAMES.saturating_mul(self.promote_hold_mult)
    }

    /// Resets the ladder back to [`QualityRung::Full`] with zero streak counters.
    pub fn reset(&mut self) {
        *self = QualityLadder::new();
    }

    /// Aligns the rung with a manual render-scale override (`#scale=...`).
    pub fn sync_render_scale(&mut self, scale: f64, max_scale: f64) {
        self.overload_streak = 0;
        self.calm_streak = 0;
        self.still_streak = 0;
        if scale < max_scale - 1e-6 && self.rung == QualityRung::Full {
            self.rung = QualityRung::RenderScale;
        } else if scale >= max_scale - 1e-6 && self.rung == QualityRung::RenderScale {
            self.rung = QualityRung::Full;
        }
    }

    /// Reads the full quality parameter snapshot for the current rung and `governor`.
    pub fn state(&self, governor: &RenderScaleGovernor) -> QualityState {
        QualityState {
            rung: self.rung,
            render_scale: governor.scale(),
            gi_scale: self.rung.gi_scale(),
            gi_samples: self.rung.gi_samples(),
            shadow_resolution: self.rung.shadow_resolution(),
            use_probe_gi: self.rung.use_probe_gi(),
        }
    }

    /// Advances the quality ladder by one measured frame (`frame_ms`, `camera_moving`).
    ///
    /// Identical `(frame_ms, camera_moving)` sequences always produce identical
    /// [`QualityState`] sequences.
    pub fn step(
        &mut self,
        governor: &mut RenderScaleGovernor,
        frame_ms: f64,
        camera_moving: bool,
    ) -> QualityState {
        if !frame_ms.is_finite() || frame_ms <= 0.0 {
            return self.state(governor);
        }
        if camera_moving != self.was_moving {
            self.was_moving = camera_moving;
            self.frames_since_motion_change = 1;
            self.overload_streak = 0;
            self.calm_streak = 0;
            if camera_moving {
                self.still_streak = 0;
            }
        } else {
            self.frames_since_motion_change = self.frames_since_motion_change.saturating_add(1);
        }
        if !camera_moving {
            self.step_still(governor);
            return self.state(governor);
        }
        self.step_moving(governor, frame_ms);
        self.state(governor)
    }

    fn step_still(&mut self, governor: &mut RenderScaleGovernor) {
        self.overload_streak = 0;
        self.calm_streak = 0;
        self.promoted_this_walk = false;
        self.still_streak = self.still_streak.saturating_add(1);
        let max_scale = governor.config.max_scale;
        match self.rung {
            QualityRung::Full => {
                if governor.scale() < max_scale - 1e-6 {
                    let next_scale = (governor.scale() + STILL_SCALE_STEP).min(max_scale);
                    governor.set_scale(next_scale);
                }
                if governor.scale() >= max_scale - 1e-6 {
                    governor.set_scale(max_scale);
                    self.promote_hold_mult = 1;
                    self.still_streak = 0;
                }
            }
            QualityRung::RenderScale => {
                let next_scale = (governor.scale() + STILL_SCALE_STEP).min(max_scale);
                governor.set_scale(next_scale);
                if governor.scale() >= max_scale - 1e-6 {
                    governor.set_scale(max_scale);
                    self.rung = self.rung.promote();
                    self.still_streak = 0;
                }
            }
            QualityRung::GiScale
            | QualityRung::GiSamples
            | QualityRung::ShadowResolution
            | QualityRung::ProbeGi => {
                if self.still_streak >= STILL_PROMOTE_FRAMES {
                    self.rung = self.rung.promote();
                    self.still_streak = 0;
                    if self.rung == QualityRung::Full && governor.scale() >= max_scale - 1e-6 {
                        self.promote_hold_mult = 1;
                    }
                }
            }
        }
    }

    fn step_moving(&mut self, governor: &mut RenderScaleGovernor, frame_ms: f64) {
        self.still_streak = 0;
        let walk_floor = walk_min_scale(governor);
        clamp_governor_to_walk_floor(governor, walk_floor);

        // Ignore the still→moving transition window so the last slow converging
        // still frame is never scored as a walking overload.
        if self.frames_since_motion_change <= MOTION_TRANSITION_GRACE_FRAMES {
            self.overload_streak = 0;
            self.calm_streak = 0;
            return;
        }

        let budget = governor.config.budget_ms;
        let high_ms = 0.85 * budget;
        let low_ms = 0.60 * budget;

        if frame_ms > high_ms {
            self.step_moving_overload(governor, frame_ms, walk_floor);
            return;
        }
        self.overload_streak = 0;
        if frame_ms < low_ms {
            self.step_moving_calm(governor, walk_floor);
            return;
        }
        // Deadband [low_ms, high_ms]: hold current rung and scale steady.
        self.calm_streak = 0;
    }

    fn demote_one(&mut self, governor: &mut RenderScaleGovernor, frame_ms: f64, walk_floor: f64) {
        let next = self.rung.demote();
        if next == self.rung {
            return;
        }
        if self.promoted_this_walk {
            self.promote_hold_mult = self
                .promote_hold_mult
                .saturating_mul(2)
                .min(MAX_PROMOTE_HOLD_MULTIPLIER);
            self.promoted_this_walk = false;
        }
        self.rung = next;
        self.overload_streak = 0;
        self.calm_streak = 0;
        if self.rung == QualityRung::RenderScale {
            governor.step(frame_ms, Some(frame_ms), None);
            clamp_governor_to_walk_floor(governor, walk_floor);
        }
    }

    fn step_moving_overload(
        &mut self,
        governor: &mut RenderScaleGovernor,
        frame_ms: f64,
        walk_floor: f64,
    ) {
        self.calm_streak = 0;
        if self.frames_since_motion_change <= MOTION_TRANSITION_GRACE_FRAMES {
            self.overload_streak = 0;
            return;
        }
        match self.rung {
            QualityRung::Full | QualityRung::GiScale | QualityRung::GiSamples => {
                self.overload_streak = self.overload_streak.saturating_add(1);
                if self.overload_streak >= DEMOTE_OVERLOAD_FRAMES {
                    self.demote_one(governor, frame_ms, walk_floor);
                }
            }
            QualityRung::RenderScale => {
                governor.step(frame_ms, Some(frame_ms), None);
                clamp_governor_to_walk_floor(governor, walk_floor);
                if governor.scale() <= walk_floor + 1e-6 {
                    self.overload_streak = self.overload_streak.saturating_add(1);
                    if self.overload_streak >= DEMOTE_OVERLOAD_FRAMES {
                        self.demote_one(governor, frame_ms, walk_floor);
                    }
                } else {
                    self.overload_streak = 0;
                }
            }
            QualityRung::ShadowResolution => {
                governor.step(frame_ms, Some(frame_ms), None);
                clamp_governor_to_walk_floor(governor, walk_floor);
                self.overload_streak = self.overload_streak.saturating_add(1);
                if self.overload_streak >= DEMOTE_OVERLOAD_FRAMES {
                    self.demote_one(governor, frame_ms, walk_floor);
                }
            }
            QualityRung::ProbeGi => {
                governor.step(frame_ms, Some(frame_ms), None);
                clamp_governor_to_walk_floor(governor, walk_floor);
            }
        }
    }

    fn step_moving_calm(&mut self, governor: &mut RenderScaleGovernor, walk_floor: f64) {
        let max_scale = governor.config.max_scale;
        let hold = self.promote_hold_frames();
        self.calm_streak = self.calm_streak.saturating_add(1);
        match self.rung {
            QualityRung::Full => {
                if self.calm_streak >= WALK_PROMOTE_CALM_FRAMES && governor.scale() < max_scale {
                    let next = (governor.scale() + governor.config.recover_step).min(max_scale);
                    governor.set_scale(next);
                }
                if governor.scale() >= max_scale - 1e-6 && self.calm_streak >= hold {
                    self.promote_hold_mult = 1;
                    self.promoted_this_walk = false;
                }
            }
            QualityRung::GiScale | QualityRung::GiSamples | QualityRung::ShadowResolution => {
                if self.calm_streak >= hold {
                    self.rung = self.rung.promote();
                    self.calm_streak = 0;
                    self.promoted_this_walk = true;
                }
            }
            QualityRung::RenderScale => {
                if self.calm_streak >= hold {
                    let next = (governor.scale() + governor.config.recover_step).min(max_scale);
                    governor.set_scale(next);
                    if governor.scale() >= max_scale - 1e-6 {
                        governor.set_scale(max_scale);
                        self.rung = self.rung.promote();
                        self.calm_streak = 0;
                        self.promoted_this_walk = true;
                    }
                }
            }
            QualityRung::ProbeGi => {
                if self.calm_streak >= hold {
                    self.rung = self.rung.promote();
                    self.calm_streak = 0;
                    self.promoted_this_walk = true;
                } else if self.calm_streak >= WALK_PROMOTE_CALM_FRAMES {
                    // While waiting out a widened re-demotion hold on Probe GI,
                    // spend spare frame time raising internal render scale up to PROBE_WALK_MAX_SCALE.
                    let cap = PROBE_WALK_MAX_SCALE.min(max_scale).max(walk_floor);
                    let next = (governor.scale() + governor.config.recover_step).min(cap);
                    governor.set_scale(next);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    fn fresh_governor() -> RenderScaleGovernor {
        let mut gov = RenderScaleGovernor::default();
        gov.set_scale(gov.config.max_scale);
        gov
    }

    /// Required acceptance test (`quality_ladder_backs_off_in_order`): synthetic
    /// over-budget moving frames lower GI scale first, then GI samples, then
    /// render scale (floored at `0.75`), then shadow resolution, and finally
    /// probe GI in exact order.
    #[test]
    fn quality_ladder_backs_off_in_order() {
        let mut ladder = QualityLadder::new();
        let mut gov = fresh_governor();
        assert_eq!(ladder.rung(), QualityRung::Full);

        let mut seen = Vec::new();
        seen.push(ladder.rung());

        for _ in 0..32 {
            let s = ladder.step(&mut gov, 40.0, true);
            if *seen.last().unwrap() != s.rung {
                seen.push(s.rung);
            }
            assert!(
                s.render_scale >= WALK_MIN_RENDER_SCALE - 1e-6,
                "walking render scale {} dropped below floor {}",
                s.render_scale,
                WALK_MIN_RENDER_SCALE
            );
            match s.rung {
                QualityRung::Full => {
                    assert!((s.render_scale - gov.config.max_scale).abs() < 1e-6);
                    assert_eq!(s.gi_scale, 1.0);
                    assert_eq!(s.gi_samples, 1.0);
                    assert_eq!(s.shadow_resolution, CASCADE_MAP_SIZE);
                    assert!(!s.use_probe_gi);
                }
                QualityRung::GiScale => {
                    assert!((s.render_scale - gov.config.max_scale).abs() < 1e-6);
                    assert_eq!(s.gi_scale, REDUCED_GI_SCALE);
                    assert_eq!(s.gi_samples, 1.0);
                    assert_eq!(s.shadow_resolution, CASCADE_MAP_SIZE);
                    assert!(!s.use_probe_gi);
                }
                QualityRung::GiSamples => {
                    assert!((s.render_scale - gov.config.max_scale).abs() < 1e-6);
                    assert_eq!(s.gi_scale, REDUCED_GI_SCALE);
                    assert_eq!(s.gi_samples, REDUCED_GI_SAMPLES);
                    assert_eq!(s.shadow_resolution, CASCADE_MAP_SIZE);
                    assert!(!s.use_probe_gi);
                }
                QualityRung::RenderScale => {
                    assert!(s.render_scale < gov.config.max_scale);
                    assert_eq!(s.gi_scale, REDUCED_GI_SCALE);
                    assert_eq!(s.gi_samples, REDUCED_GI_SAMPLES);
                    assert_eq!(s.shadow_resolution, CASCADE_MAP_SIZE);
                    assert!(!s.use_probe_gi);
                }
                QualityRung::ShadowResolution => {
                    assert_eq!(s.gi_scale, REDUCED_GI_SCALE);
                    assert_eq!(s.gi_samples, REDUCED_GI_SAMPLES);
                    assert_eq!(s.shadow_resolution, REDUCED_SHADOW_CASCADE_SIZE);
                    assert!(!s.use_probe_gi);
                }
                QualityRung::ProbeGi => {
                    assert_eq!(s.gi_scale, REDUCED_GI_SCALE);
                    assert_eq!(s.gi_samples, REDUCED_GI_SAMPLES);
                    assert_eq!(s.shadow_resolution, REDUCED_SHADOW_CASCADE_SIZE);
                    assert!(s.use_probe_gi);
                }
            }
        }

        assert_eq!(
            seen,
            std::vec![
                QualityRung::Full,
                QualityRung::GiScale,
                QualityRung::GiSamples,
                QualityRung::RenderScale,
                QualityRung::ShadowResolution,
                QualityRung::ProbeGi,
            ]
        );
    }

    /// Required acceptance test (`quality_ladder_is_deterministic`): feeding the
    /// same synthetic `(frame_ms, camera_moving)` sequence to independent ladders
    /// produces bit-identical rung and parameter sequences every time.
    #[test]
    fn quality_ladder_is_deterministic() {
        let trace: &[(f64, bool)] = &[
            (12.0, true),
            (28.0, true),
            (32.0, true),
            (35.0, true),
            (35.0, true),
            (35.0, true),
            (13.0, true),
            (8.0, true),
            (8.0, true),
            (40.0, true),
            (40.0, true),
            (40.0, true),
            (40.0, true),
            (40.0, true),
            (40.0, true),
            (14.0, false),
            (14.0, false),
            (14.0, false),
            (14.0, false),
            (14.0, false),
            (14.0, false),
            (14.0, false),
            (14.0, false),
            (14.0, false),
            (14.0, false),
            (14.0, false),
            (14.0, false),
            (14.0, false),
            (14.0, false),
            (14.0, false),
            (14.0, false),
        ];

        let run = || {
            let mut ladder = QualityLadder::new();
            let mut gov = fresh_governor();
            trace
                .iter()
                .map(|&(ms, moving)| ladder.step(&mut gov, ms, moving))
                .collect::<Vec<_>>()
        };

        let first = run();
        let second = run();
        let divergences = first.iter().zip(&second).filter(|(a, b)| a != b).count();
        assert_eq!(divergences, 0);
        assert_eq!(first, second);
        assert!(first.iter().any(|s| s.rung != QualityRung::Full));
        assert_eq!(first.last().unwrap().rung, QualityRung::Full);
    }

    /// Target acceptance test (`quality_ladder_falls_back_to_probe_gi`): sustained
    /// over-budget walking frames exhaust every cheaper rung and select Probe GI
    /// without dropping render scale below `WALK_MIN_RENDER_SCALE`, calm walking
    /// climbs back out into RT GI, and standing still restores Full RT GI.
    #[test]
    fn quality_ladder_falls_back_to_probe_gi() {
        let mut ladder = QualityLadder::new();
        let mut gov = fresh_governor();

        for _ in 0..20 {
            ladder.step(&mut gov, 65.0, true);
        }
        let peak = ladder.state(&gov);
        assert_eq!(peak.rung, QualityRung::ProbeGi);
        assert!(peak.use_probe_gi);
        assert_eq!(peak.shadow_resolution, REDUCED_SHADOW_CASCADE_SIZE);
        assert!(peak.render_scale >= WALK_MIN_RENDER_SCALE - 1e-6);

        // Standing still restores RT GI, shadow cascades, GI scale, and native render scale.
        for _ in 0..25 {
            ladder.step(&mut gov, 30.0, false);
        }
        let recovered = ladder.state(&gov);
        assert_eq!(recovered.rung, QualityRung::Full);
        assert!(!recovered.use_probe_gi);
        assert_eq!(recovered.gi_scale, 1.0);
        assert_eq!(recovered.gi_samples, 1.0);
        assert_eq!(recovered.shadow_resolution, CASCADE_MAP_SIZE);
        assert!((recovered.render_scale - gov.config.max_scale).abs() < 1e-6);
    }

    /// Required acceptance test (`ladder_ignores_still_frame_at_walk_start`,
    /// expected 0 demotions, tolerance 0): starting a walk from a converged still
    /// view where the first moving frame reports a 165 ms still frame followed by
    /// 3 ms walking frames causes zero demotions and keeps Full RT GI at 100% scale.
    #[test]
    fn ladder_ignores_still_frame_at_walk_start() {
        let mut ladder = QualityLadder::new();
        let mut gov = fresh_governor();

        for _ in 0..6 {
            ladder.step(&mut gov, 165.0, false);
        }
        assert_eq!(ladder.rung(), QualityRung::Full);

        let mut demotions = 0u32;
        let first = ladder.step(&mut gov, 165.0, true);
        if first.rung != QualityRung::Full {
            demotions += 1;
        }
        assert_eq!(ladder.frames_since_motion_change(), 1);
        for _ in 0..24 {
            let s = ladder.step(&mut gov, 3.0, true);
            if s.rung != QualityRung::Full {
                demotions += 1;
            }
            assert!(!s.use_probe_gi);
            assert!((s.render_scale - gov.config.max_scale).abs() < 1e-6);
        }
        assert_eq!(demotions, 0);
        assert_eq!(ladder.frames_since_motion_change(), 25);

        // A second still->moving transition with two slow grace frames also causes 0 demotions.
        for _ in 0..4 {
            ladder.step(&mut gov, 165.0, false);
        }
        for _ in 0..MOTION_TRANSITION_GRACE_FRAMES {
            let s = ladder.step(&mut gov, 165.0, true);
            assert_eq!(s.rung, QualityRung::Full);
        }
        for _ in 0..12 {
            let s = ladder.step(&mut gov, 3.0, true);
            assert_eq!(s.rung, QualityRung::Full);
        }
    }

    /// Required acceptance test (`ladder_demotes_one_rung_per_window`, expected 1
    /// rung per overload window, tolerance 0): even under severe 165 ms spikes,
    /// the ladder drops at most one rung per `DEMOTE_OVERLOAD_FRAMES` window and
    /// never skips rungs.
    #[test]
    fn ladder_demotes_one_rung_per_window() {
        let mut ladder = QualityLadder::new();
        let mut gov = fresh_governor();

        for _ in 0..4 {
            ladder.step(&mut gov, 20.0, false);
        }

        let mut prev_rung = QualityRung::Full;
        let mut last_demote_frame: Option<u32> = None;
        let mut max_rungs_per_step = 0u8;
        let mut transitions = Vec::new();

        for frame in 1..=30u32 {
            let s = ladder.step(&mut gov, 165.0, true);
            if frame <= MOTION_TRANSITION_GRACE_FRAMES {
                assert_eq!(
                    s.rung,
                    QualityRung::Full,
                    "grace frame {frame} must not demote"
                );
            }
            if s.rung != prev_rung {
                let delta = s.rung.code() - prev_rung.code();
                max_rungs_per_step = max_rungs_per_step.max(delta);
                assert_eq!(
                    delta, 1,
                    "expected single-rung demotion, jumped from {prev_rung:?} to {:?}",
                    s.rung
                );
                if let Some(prev_frame) = last_demote_frame {
                    assert!(
                        frame - prev_frame >= DEMOTE_OVERLOAD_FRAMES,
                        "demoted too quickly: frame {prev_frame} -> {frame}"
                    );
                }
                last_demote_frame = Some(frame);
                transitions.push(s.rung);
                prev_rung = s.rung;
            }
        }

        assert_eq!(max_rungs_per_step, 1);
        assert_eq!(
            transitions,
            std::vec![
                QualityRung::GiScale,
                QualityRung::GiSamples,
                QualityRung::RenderScale,
                QualityRung::ShadowResolution,
                QualityRung::ProbeGi,
            ]
        );
    }

    /// Required acceptance test (`ladder_promotes_out_of_probe_gi_while_walking`,
    /// expected 0 probes remaining after calm frames, tolerance 0): calm walking
    /// frames promote out of `ProbeGi` back into RT GI, re-demotion widens the
    /// hold timer (capped at `MAX_PROMOTE_HOLD_MULTIPLIER`) to prevent thrashing,
    /// and sustained calm walking climbs all the way back to `Full`.
    #[test]
    fn ladder_promotes_out_of_probe_gi_while_walking() {
        let mut ladder = QualityLadder::new();
        let mut gov = fresh_governor();

        for _ in 0..20 {
            ladder.step(&mut gov, 65.0, true);
        }
        assert_eq!(ladder.rung(), QualityRung::ProbeGi);
        assert_eq!(ladder.promote_hold_frames(), WALK_PROMOTE_CALM_FRAMES);

        // First calm window promotes ProbeGi -> ShadowResolution (RT GI restored).
        for _ in 0..WALK_PROMOTE_CALM_FRAMES {
            ladder.step(&mut gov, 3.0, true);
        }
        let after_first = ladder.state(&gov);
        assert_eq!(after_first.rung, QualityRung::ShadowResolution);
        assert!(!after_first.use_probe_gi);

        // Immediate overload re-demotes to ProbeGi and doubles the promote hold.
        for _ in 0..DEMOTE_OVERLOAD_FRAMES {
            ladder.step(&mut gov, 65.0, true);
        }
        assert_eq!(ladder.rung(), QualityRung::ProbeGi);
        assert_eq!(ladder.promote_hold_frames(), WALK_PROMOTE_CALM_FRAMES * 2);

        // Half the widened hold raises render scale while holding ProbeGi; full hold promotes.
        let scale_before = gov.scale();
        for _ in 0..(WALK_PROMOTE_CALM_FRAMES * 2 - 1) {
            let s = ladder.step(&mut gov, 3.0, true);
            assert_eq!(s.rung, QualityRung::ProbeGi);
        }
        assert!(gov.scale() > scale_before);
        assert!(gov.scale() <= PROBE_WALK_MAX_SCALE + 1e-6);

        let promoted_again = ladder.step(&mut gov, 3.0, true);
        assert_eq!(promoted_again.rung, QualityRung::ShadowResolution);
        assert!(!promoted_again.use_probe_gi);

        // Repeated re-demotions cap the hold multiplier at MAX_PROMOTE_HOLD_MULTIPLIER.
        for _ in 0..5 {
            for _ in 0..DEMOTE_OVERLOAD_FRAMES {
                ladder.step(&mut gov, 65.0, true);
            }
            let hold = ladder.promote_hold_frames();
            for _ in 0..hold {
                ladder.step(&mut gov, 3.0, true);
            }
        }
        assert_eq!(
            ladder.promote_hold_frames(),
            WALK_PROMOTE_CALM_FRAMES * MAX_PROMOTE_HOLD_MULTIPLIER
        );

        // Sustained calm walking climbs all the way back to Full and resets hold multiplier.
        for _ in 0..(WALK_PROMOTE_CALM_FRAMES * MAX_PROMOTE_HOLD_MULTIPLIER * 8) {
            ladder.step(&mut gov, 3.0, true);
        }
        let full = ladder.state(&gov);
        assert_eq!(full.rung, QualityRung::Full);
        assert!(!full.use_probe_gi);
        assert!((full.render_scale - gov.config.max_scale).abs() < 1e-6);
        assert_eq!(ladder.promote_hold_frames(), WALK_PROMOTE_CALM_FRAMES);
    }

    /// Target acceptance test (`walking_render_scale_floor`, expected >= 0.75):
    /// sustained heavy walking overload never lowers render scale below `0.75`,
    /// and starting a walk from a lower manual scale immediately enforces `0.75`.
    #[test]
    fn walking_render_scale_floor() {
        assert!((WALK_MIN_RENDER_SCALE - 0.75).abs() < 1e-9);
        let mut ladder = QualityLadder::new();
        let mut gov = fresh_governor();
        let mut min_scale = f64::INFINITY;

        for ms in [65.0, 165.0] {
            for _ in 0..30 {
                let s = ladder.step(&mut gov, ms, true);
                min_scale = min_scale.min(s.render_scale);
                assert!(
                    s.render_scale >= 0.75 - 1e-9,
                    "render scale {} dropped below 0.75 walking floor",
                    s.render_scale
                );
            }
        }
        assert!(min_scale >= 0.75 - 1e-9);
        assert!((min_scale - 0.75).abs() < 1e-6);

        // Manual scale below the floor is clamped up to 0.75 once walking starts.
        let mut clamped_ladder = QualityLadder::new();
        let mut clamped_gov = fresh_governor();
        let manual_below_floor = clamped_gov.config.min_scale;
        clamped_gov.set_scale(manual_below_floor);
        clamped_ladder.sync_render_scale(manual_below_floor, clamped_gov.config.max_scale);
        let first_walk = clamped_ladder.step(&mut clamped_gov, 40.0, true);
        assert!(first_walk.render_scale >= 0.75 - 1e-9);
    }

    /// Verifies rung helpers, invalid frame-time rejection, deadband hold,
    /// walking calm promotion for intermediate rungs, manual scale sync, and reset.
    #[test]
    fn quality_ladder_edge_cases_deadband_sync_and_calm_promotion() {
        assert_eq!(QualityRung::Full.code(), 0);
        assert_eq!(QualityRung::GiScale.code(), 1);
        assert_eq!(QualityRung::GiSamples.code(), 2);
        assert_eq!(QualityRung::RenderScale.code(), 3);
        assert_eq!(QualityRung::ShadowResolution.code(), 4);
        assert_eq!(QualityRung::ProbeGi.code(), 5);
        assert_eq!(QualityRung::Full.promote(), QualityRung::Full);
        assert_eq!(QualityRung::ProbeGi.demote(), QualityRung::ProbeGi);

        let mut ladder = QualityLadder::default();
        let mut gov = fresh_governor();

        // Non-finite or non-positive frame times are ignored.
        assert_eq!(ladder.step(&mut gov, 0.0, true).rung, QualityRung::Full);
        assert_eq!(ladder.step(&mut gov, -5.0, true).rung, QualityRung::Full);
        assert_eq!(
            ladder.step(&mut gov, f64::NAN, true).rung,
            QualityRung::Full
        );

        // Manual render-scale sync switches between Full and RenderScale cleanly.
        ladder.sync_render_scale(0.7, gov.config.max_scale);
        assert_eq!(ladder.rung(), QualityRung::RenderScale);
        ladder.sync_render_scale(gov.config.max_scale, gov.config.max_scale);
        assert_eq!(ladder.rung(), QualityRung::Full);

        // Drop to intermediate rung, verify deadband holds steady, then calm walking promotes back to Full.
        for _ in 0..8 {
            ladder.step(&mut gov, 35.0, true);
        }
        let dropped = ladder.rung();
        assert!(dropped >= QualityRung::GiScale && dropped < QualityRung::ProbeGi);
        for _ in 0..20 {
            let s = ladder.step(&mut gov, 12.0, true);
            assert_eq!(s.rung, dropped, "deadband must not thrash rungs");
        }
        for _ in 0..80 {
            ladder.step(&mut gov, 7.0, true);
        }
        assert_eq!(ladder.rung(), QualityRung::Full);

        // Reset restores initial Full state and zeroes motion transition counter.
        for _ in 0..(MOTION_TRANSITION_GRACE_FRAMES + DEMOTE_OVERLOAD_FRAMES) {
            ladder.step(&mut gov, 40.0, true);
        }
        assert_ne!(ladder.rung(), QualityRung::Full);
        ladder.reset();
        assert_eq!(ladder.rung(), QualityRung::Full);
        assert_eq!(ladder.frames_since_motion_change(), 0);
    }
}
