//! Deterministic ordered quality-ladder governor for the flagship period room.
//!
//! Extends [`RenderScaleGovernor`] into an ordered ladder that backs off
//! cheaper realism knobs before falling back to probe GI while walking, and
//! spends spare frame time (and still frames) climbing back to full realism:
//!
//! 0. [`QualityRung::Full`] — full render scale, full RT GI, 2048px cascades
//! 1. [`QualityRung::RenderScale`] — dynamic internal render scale (`0.5..=1.0`)
//! 2. [`QualityRung::GiScale`] — half-axis (`0.5×`) RT GI dispatch grid
//! 3. [`QualityRung::GiSamples`] — reduced GI spatial reuse & amortised probes
//! 4. [`QualityRung::ShadowResolution`] — 1024px directional shadow cascades
//! 5. [`QualityRung::ProbeGi`] — probe-GI safety net while moving; restores
//!    ray-traced GI when the camera stops.

use simbiguity_render::{shadow::CASCADE_MAP_SIZE, RenderScaleGovernor};

/// Reduced shadow-cascade atlas size selected on [`QualityRung::ShadowResolution`] and below.
pub const REDUCED_SHADOW_CASCADE_SIZE: u32 = 1024;
/// Reduced RT GI per-axis dispatch scale selected on [`QualityRung::GiScale`] and below.
pub const REDUCED_GI_SCALE: f64 = 0.5;
/// Reduced RT GI sample / amortisation factor on [`QualityRung::GiSamples`] and below.
pub const REDUCED_GI_SAMPLES: f64 = 0.5;
/// Consecutive over-budget frames at a rung floor before demoting to the next rung.
pub const DEMOTE_OVERLOAD_FRAMES: u32 = 2;
/// Consecutive under-budget walking frames before climbing one rung (rungs 1..4).
pub const WALK_PROMOTE_CALM_FRAMES: u32 = 12;
/// Consecutive still frames before climbing one discrete rung toward [`QualityRung::Full`].
pub const STILL_PROMOTE_FRAMES: u32 = 3;
/// Render-scale recovery increment per still frame once discrete rungs are restored.
pub const STILL_SCALE_STEP: f64 = 0.125;
/// Maximum render scale used while holding [`QualityRung::ProbeGi`] during a walk.
const PROBE_WALK_MAX_SCALE: f64 = 0.85;

/// Ordered quality rungs from full realism (`0`) to probe-GI safety net (`5`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum QualityRung {
    /// Full native render scale, full RT GI, full shadow cascades.
    Full = 0,
    /// Dynamic internal render scale (`0.5..=1.0`) with TAA upsampling.
    RenderScale = 1,
    /// Half-axis (`0.5×`) RT GI dispatch scale.
    GiScale = 2,
    /// Reduced GI spatial samples and amortised probe/denoiser passes.
    GiSamples = 3,
    /// Reduced directional shadow-cascade atlas resolution (`1024px`).
    ShadowResolution = 4,
    /// Probe GI fallback while walking; still frames restore ray-traced GI.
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
            QualityRung::Full => QualityRung::RenderScale,
            QualityRung::RenderScale => QualityRung::GiScale,
            QualityRung::GiScale => QualityRung::GiSamples,
            QualityRung::GiSamples => QualityRung::ShadowResolution,
            QualityRung::ShadowResolution | QualityRung::ProbeGi => QualityRung::ProbeGi,
        }
    }

    /// One rung higher in quality (saturating at [`QualityRung::Full`]).
    pub const fn promote(self) -> QualityRung {
        match self {
            QualityRung::Full | QualityRung::RenderScale => QualityRung::Full,
            QualityRung::GiScale => QualityRung::RenderScale,
            QualityRung::GiSamples => QualityRung::GiScale,
            QualityRung::ShadowResolution => QualityRung::GiSamples,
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
    /// Dynamic internal render scale (`0.5..=1.0`).
    pub render_scale: f64,
    /// RT GI dispatch scale (`1.0` or `0.5`).
    pub gi_scale: f64,
    /// RT GI sample/amortisation factor (`1.0` or `0.5`).
    pub gi_samples: f64,
    /// Directional shadow-cascade atlas side in pixels (`2048` or `1024`).
    pub shadow_resolution: u32,
    /// When `true`, switch to probe GI (`?gi=probes` path) until camera stops.
    pub use_probe_gi: bool,
}

/// Deterministic adaptive quality ladder backed by [`RenderScaleGovernor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QualityLadder {
    rung: QualityRung,
    overload_streak: u32,
    calm_streak: u32,
    still_streak: u32,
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
        }
    }

    /// Current rung on the quality ladder.
    pub const fn rung(&self) -> QualityRung {
        self.rung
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
        self.still_streak = self.still_streak.saturating_add(1);
        let max_scale = governor.config.max_scale;
        if (self.rung as u8) > (QualityRung::RenderScale as u8) {
            if self.still_streak >= STILL_PROMOTE_FRAMES {
                self.rung = self.rung.promote();
                self.still_streak = 0;
            }
            return;
        }
        let next_scale = (governor.scale() + STILL_SCALE_STEP).min(max_scale);
        governor.set_scale(next_scale);
        if governor.scale() >= max_scale - 1e-6 {
            governor.set_scale(max_scale);
            self.rung = QualityRung::Full;
            self.still_streak = 0;
        }
    }

    fn step_moving(&mut self, governor: &mut RenderScaleGovernor, frame_ms: f64) {
        self.still_streak = 0;
        let budget = governor.config.budget_ms;
        let high_ms = 0.85 * budget;
        let low_ms = 0.60 * budget;

        if frame_ms > high_ms {
            self.step_moving_overload(governor, frame_ms);
            return;
        }
        self.overload_streak = 0;
        if frame_ms < low_ms {
            self.step_moving_calm(governor);
            return;
        }
        // Deadband [low_ms, high_ms]: hold current rung and scale steady.
        self.calm_streak = 0;
    }

    fn step_moving_overload(&mut self, governor: &mut RenderScaleGovernor, frame_ms: f64) {
        let min_scale = governor.config.min_scale;
        self.calm_streak = 0;
        match self.rung {
            QualityRung::Full => {
                governor.step(frame_ms, Some(frame_ms), None);
                self.rung = QualityRung::RenderScale;
                self.overload_streak = if governor.scale() <= min_scale + 1e-6 {
                    1
                } else {
                    0
                };
            }
            QualityRung::RenderScale => {
                let was_at_floor = governor.scale() <= min_scale + 1e-6;
                governor.step(frame_ms, Some(frame_ms), None);
                if governor.scale() <= min_scale + 1e-6 {
                    self.overload_streak = if was_at_floor {
                        self.overload_streak.saturating_add(1)
                    } else {
                        1
                    };
                    if self.overload_streak >= DEMOTE_OVERLOAD_FRAMES {
                        self.rung = QualityRung::GiScale;
                        self.overload_streak = 0;
                    }
                } else {
                    self.overload_streak = 0;
                }
            }
            QualityRung::GiScale | QualityRung::GiSamples | QualityRung::ShadowResolution => {
                governor.set_scale(min_scale);
                self.overload_streak = self.overload_streak.saturating_add(1);
                if self.overload_streak >= DEMOTE_OVERLOAD_FRAMES {
                    self.rung = self.rung.demote();
                    self.overload_streak = 0;
                }
            }
            QualityRung::ProbeGi => {
                governor.step(frame_ms, Some(frame_ms), None);
            }
        }
    }

    fn step_moving_calm(&mut self, governor: &mut RenderScaleGovernor) {
        let max_scale = governor.config.max_scale;
        self.calm_streak = self.calm_streak.saturating_add(1);
        match self.rung {
            QualityRung::Full => {
                if self.calm_streak >= WALK_PROMOTE_CALM_FRAMES && governor.scale() < max_scale {
                    let next = (governor.scale() + governor.config.recover_step).min(max_scale);
                    governor.set_scale(next);
                }
            }
            QualityRung::RenderScale => {
                if self.calm_streak >= WALK_PROMOTE_CALM_FRAMES {
                    let next = (governor.scale() + governor.config.recover_step).min(max_scale);
                    governor.set_scale(next);
                    if governor.scale() >= max_scale - 1e-6 {
                        governor.set_scale(max_scale);
                        self.rung = QualityRung::Full;
                        self.calm_streak = 0;
                    }
                }
            }
            QualityRung::GiScale | QualityRung::GiSamples | QualityRung::ShadowResolution => {
                if self.calm_streak >= WALK_PROMOTE_CALM_FRAMES {
                    self.rung = self.rung.promote();
                    self.calm_streak = 0;
                }
            }
            QualityRung::ProbeGi => {
                // Hold Probe GI while moving so walking never oscillates back into slow RT GI;
                // spend spare frame time raising internal render scale up to PROBE_WALK_MAX_SCALE.
                if self.calm_streak >= WALK_PROMOTE_CALM_FRAMES {
                    let cap = PROBE_WALK_MAX_SCALE.min(max_scale);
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
    /// over-budget moving frames lower render scale first, then GI scale, then
    /// GI samples, then shadow resolution, and finally probe GI in exact order.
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
            match s.rung {
                QualityRung::Full => {
                    assert_eq!(s.gi_scale, 1.0);
                    assert_eq!(s.gi_samples, 1.0);
                    assert_eq!(s.shadow_resolution, CASCADE_MAP_SIZE);
                    assert!(!s.use_probe_gi);
                }
                QualityRung::RenderScale => {
                    assert!(s.render_scale < gov.config.max_scale);
                    assert_eq!(s.gi_scale, 1.0);
                    assert_eq!(s.gi_samples, 1.0);
                    assert_eq!(s.shadow_resolution, CASCADE_MAP_SIZE);
                    assert!(!s.use_probe_gi);
                }
                QualityRung::GiScale => {
                    assert_eq!(s.gi_scale, REDUCED_GI_SCALE);
                    assert_eq!(s.gi_samples, 1.0);
                    assert_eq!(s.shadow_resolution, CASCADE_MAP_SIZE);
                    assert!(!s.use_probe_gi);
                }
                QualityRung::GiSamples => {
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
                QualityRung::RenderScale,
                QualityRung::GiScale,
                QualityRung::GiSamples,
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
    /// over-budget walking frames exhaust every cheaper rung and select Probe GI,
    /// hold Probe GI cleanly while walking continues (no oscillation back into
    /// slow RT GI), and climb all the way back to Full RT GI once the camera stops.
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

        // Once on Probe GI, fast walking frames hold Probe GI (no oscillation)
        // while spending spare frame time raising internal render scale up to cap.
        let scale_before = gov.scale();
        for _ in 0..30 {
            let s = ladder.step(&mut gov, 8.0, true);
            assert_eq!(s.rung, QualityRung::ProbeGi);
            assert!(s.use_probe_gi);
        }
        assert!(gov.scale() > scale_before);
        assert!(gov.scale() <= PROBE_WALK_MAX_SCALE + 1e-6);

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

    /// Verifies rung helpers, invalid frame-time rejection, deadband hold,
    /// walking calm promotion for intermediate rungs, manual scale sync, and reset.
    #[test]
    fn quality_ladder_edge_cases_deadband_sync_and_calm_promotion() {
        assert_eq!(QualityRung::Full.code(), 0);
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

        // Drop to GiScale, verify deadband holds steady, then calm walking promotes back to Full.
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

        // Reset restores initial Full state.
        ladder.step(&mut gov, 40.0, true);
        assert_ne!(ladder.rung(), QualityRung::Full);
        ladder.reset();
        assert_eq!(ladder.rung(), QualityRung::Full);
    }
}
