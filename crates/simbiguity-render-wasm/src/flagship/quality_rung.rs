//! Ordered quality rungs, constants, and parameter snapshots for the flagship
//! period room's adaptive [`super::governor::QualityLadder`].

use simbiguity_render::shadow::CASCADE_MAP_SIZE;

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

    /// Converts a readout or tier-ceiling code back into a [`QualityRung`].
    pub const fn from_code(code: u8) -> QualityRung {
        match code {
            0 => QualityRung::Full,
            1 => QualityRung::GiScale,
            2 => QualityRung::GiSamples,
            3 => QualityRung::RenderScale,
            4 => QualityRung::ShadowResolution,
            _ => QualityRung::ProbeGi,
        }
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

/// Snapshot of every rendering parameter controlled by [`super::governor::QualityLadder`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QualityState {
    /// Active rung on the ordered quality ladder.
    pub rung: QualityRung,
    /// Highest quality rung this ladder is permitted to promote to (set by device tier).
    pub ceiling: QualityRung,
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
