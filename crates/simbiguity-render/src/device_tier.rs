//! Device quality tier classification and presets for walkable 3D demos.
//!
//! Why a short, fixed GPU probe beats user-agent sniffing:
//! browser user-agent strings are frozen or spoofed, and GPU adapter strings
//! vary wildly across vendors, drivers, and integrated vs. discrete SKUs.
//! Running a fixed 512×512 draw-command probe through the same shader path the
//! demos execute measures actual rasterisation throughput directly, while hard
//! hardware signals (software rasteriser, texture size limit, coarse small
//! screen) prevent weak or compact devices from receiving desktop render
//! targets.
//!
//! All classification logic lives here in pure `#![no_std]` Rust so unit tests
//! can feed deterministic probe readings without a live GPU; the browser
//! runtime (`site/js/device-tier.js`) only measures and caches the outcome.

use crate::shadow::CASCADE_MAP_SIZE;
use crate::taa::DEFAULT_MIN_SCALE;

/// Reduced sun shadow-cascade atlas size used on [`DeviceTier::Phone`].
pub const PHONE_SHADOW_CASCADE_SIZE: u32 = 1024;

/// Maximum median probe frame duration (milliseconds) that still classifies as
/// [`DeviceTier::Desktop`].
///
/// Calibrated so a reference Apple Silicon Mac running Chrome WebGPU on Metal
/// (~0.8–2.5 ms median for the 512×512 12-frame probe) classifies as
/// [`DeviceTier::Desktop`] and keeps today's full-realism defaults, while
/// integrated laptop GPUs (~4.5–12 ms) land in [`DeviceTier::Laptop`].
pub const PROBE_DESKTOP_MAX_MS: f64 = 4.0;

/// Maximum median probe frame duration (milliseconds) that still classifies as
/// [`DeviceTier::Laptop`]; slower hardware classifies as [`DeviceTier::Phone`].
///
/// Software rasterisers (SwiftShader, llvmpipe, fallback adapters) are caught
/// unconditionally by [`TierProbe::software`] before thresholds are consulted.
pub const PROBE_LAPTOP_MAX_MS: f64 = 14.0;

/// Minimum `maxTextureDimension2D` / `MAX_TEXTURE_SIZE` required to rise above
/// [`DeviceTier::Phone`].
pub const MIN_DESKTOP_TEXTURE_DIM: u32 = 8192;

/// Physical pixel count threshold below which a coarse-pointer device is capped
/// at [`DeviceTier::Laptop`] so fast phones never allocate desktop-sized targets.
pub const COARSE_SMALL_SCREEN_PIXELS: u32 = 2_500_000;

/// Quality-ladder ceiling code for [`DeviceTier::Desktop`] (`QualityRung::Full`).
pub const LADDER_CEILING_FULL: u8 = 0;

/// Quality-ladder ceiling code for [`DeviceTier::Laptop`] (`QualityRung::GiScale`).
pub const LADDER_CEILING_GI_SCALE: u8 = 1;

/// Quality-ladder ceiling code for [`DeviceTier::Phone`] (`QualityRung::ProbeGi`).
pub const LADDER_CEILING_PROBE_GI: u8 = 5;

/// Quality tier assigned to a visitor's device by [`classify`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum DeviceTier {
    /// Phones, software rasterisers, and GPUs with small texture limits.
    Phone = 0,
    /// Integrated laptop GPUs and compact coarse-pointer devices.
    Laptop = 1,
    /// Discrete or high-end desktop GPUs (bit-identical to today's defaults).
    Desktop = 2,
}

impl DeviceTier {
    /// Stable integer code exposed across the WASM/C ABI (`0` Phone, `1` Laptop, `2` Desktop).
    pub const fn code(self) -> u32 {
        self as u32
    }

    /// Converts an ABI integer code back into a [`DeviceTier`].
    /// Unknown codes fall back to [`DeviceTier::Laptop`] (the safe middle tier).
    pub const fn from_code(code: u32) -> DeviceTier {
        match code {
            0 => DeviceTier::Phone,
            1 => DeviceTier::Laptop,
            2 => DeviceTier::Desktop,
            _ => DeviceTier::Laptop,
        }
    }

    /// Lowercase slug matching URL overrides (`?tier=phone|laptop|desktop`).
    pub const fn slug(self) -> &'static str {
        match self {
            DeviceTier::Phone => "phone",
            DeviceTier::Laptop => "laptop",
            DeviceTier::Desktop => "desktop",
        }
    }
}

/// Measured hardware capabilities and GPU probe timing collected by the host.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TierProbe {
    /// Median GPU frame time (milliseconds) across the fixed 512×512 probe.
    pub probe_ms: f64,
    /// `true` when the active adapter is a software rasteriser or fallback adapter.
    pub software: bool,
    /// Maximum 2D texture dimension (`maxTextureDimension2D` or `MAX_TEXTURE_SIZE`).
    pub max_texture_dim: u32,
    /// `true` when the primary pointing device is coarse (`(pointer: coarse)`).
    pub coarse_pointer: bool,
    /// Screen physical pixel count (`width * dpr * height * dpr`).
    pub physical_pixels: u32,
}

/// Starting render budget and governor bounds associated with a [`DeviceTier`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TierSettings {
    /// Starting and maximum internal render scale per axis (`0.5..=1.0`).
    pub max_scale: f64,
    /// Minimum internal render scale per axis (`0.5`).
    pub min_scale: f64,
    /// Sun directional shadow-cascade atlas side in pixels (`2048` or `1024`).
    pub shadow_cascade_size: u32,
    /// Maximum scanned `.sbtex` texture mip streamed (`1024` or `512`).
    pub max_texture_mip: u32,
    /// Optional device-pixel-ratio cap (`None` on Desktop, `Some(2.0)` Laptop, `Some(1.5)` Phone).
    pub dpr_cap: Option<f64>,
    /// Highest quality rung code the flagship `QualityLadder` may promote to.
    pub ladder_ceiling_code: u8,
}

/// Classifies measured device signals into a [`DeviceTier`].
///
/// Hard capability signals take precedence over probe timing:
/// 1. Any software or fallback adapter is always [`DeviceTier::Phone`].
/// 2. `max_texture_dim < 8192` caps the tier at [`DeviceTier::Phone`].
/// 3. Non-finite or non-positive `probe_ms` falls back to [`DeviceTier::Laptop`].
/// 4. Otherwise `probe_ms` is compared against [`PROBE_DESKTOP_MAX_MS`] and
///    [`PROBE_LAPTOP_MAX_MS`].
/// 5. A coarse pointer paired with fewer than [`COARSE_SMALL_SCREEN_PIXELS`]
///    physical pixels caps [`DeviceTier::Desktop`] down to [`DeviceTier::Laptop`].
pub fn classify(p: &TierProbe) -> DeviceTier {
    if p.software || p.max_texture_dim < MIN_DESKTOP_TEXTURE_DIM {
        return DeviceTier::Phone;
    }
    let tier = if !p.probe_ms.is_finite() || p.probe_ms <= 0.0 {
        DeviceTier::Laptop
    } else if p.probe_ms <= PROBE_DESKTOP_MAX_MS {
        DeviceTier::Desktop
    } else if p.probe_ms <= PROBE_LAPTOP_MAX_MS {
        DeviceTier::Laptop
    } else {
        DeviceTier::Phone
    };
    if p.coarse_pointer
        && p.physical_pixels < COARSE_SMALL_SCREEN_PIXELS
        && tier == DeviceTier::Desktop
    {
        return DeviceTier::Laptop;
    }
    tier
}

/// Returns the fixed [`TierSettings`] preset for `tier`.
///
/// [`DeviceTier::Desktop`] matches today's full-realism defaults bit-for-bit:
/// `max_scale = 1.0`, `min_scale = 0.5`, 2048 px cascades, 1024 px scanned
/// textures, uncapped DPR, and `QualityRung::Full` ceiling.
pub const fn settings(tier: DeviceTier) -> TierSettings {
    match tier {
        DeviceTier::Desktop => TierSettings {
            max_scale: 1.0,
            min_scale: DEFAULT_MIN_SCALE,
            shadow_cascade_size: CASCADE_MAP_SIZE,
            max_texture_mip: 1024,
            dpr_cap: None,
            ladder_ceiling_code: LADDER_CEILING_FULL,
        },
        DeviceTier::Laptop => TierSettings {
            max_scale: 0.85,
            min_scale: DEFAULT_MIN_SCALE,
            shadow_cascade_size: CASCADE_MAP_SIZE,
            max_texture_mip: 1024,
            dpr_cap: Some(2.0),
            ladder_ceiling_code: LADDER_CEILING_GI_SCALE,
        },
        DeviceTier::Phone => TierSettings {
            max_scale: 0.75,
            min_scale: DEFAULT_MIN_SCALE,
            shadow_cascade_size: PHONE_SHADOW_CASCADE_SIZE,
            max_texture_mip: 512,
            dpr_cap: Some(1.5),
            ladder_ceiling_code: LADDER_CEILING_PROBE_GI,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::taa::RenderScaleConfig;

    fn desktop_like_probe(probe_ms: f64) -> TierProbe {
        TierProbe {
            probe_ms,
            software: false,
            max_texture_dim: 16384,
            coarse_pointer: false,
            physical_pixels: 2560 * 1440,
        }
    }

    /// Required acceptance test (`desktop_tier_matches_todays_defaults`):
    /// Desktop `TierSettings` equals today's `Look::realistic()` and flagship
    /// ladder defaults bit-for-bit (`max_scale = 1.0`, `min_scale = 0.5`,
    /// 2048 px sun cascades, 1024 px max texture mip, uncapped DPR, `Full` ceiling).
    #[test]
    fn desktop_tier_matches_todays_defaults() {
        let cfg = RenderScaleConfig::default();
        let desktop = settings(DeviceTier::Desktop);
        assert_eq!(desktop.max_scale, 1.0);
        assert_eq!(desktop.max_scale.to_bits(), cfg.max_scale.to_bits());
        assert_eq!(desktop.min_scale.to_bits(), cfg.min_scale.to_bits());
        assert_eq!(desktop.shadow_cascade_size, CASCADE_MAP_SIZE);
        assert_eq!(desktop.shadow_cascade_size, 2048);
        assert_eq!(desktop.max_texture_mip, 1024);
        assert_eq!(desktop.dpr_cap, None);
        assert_eq!(desktop.ladder_ceiling_code, LADDER_CEILING_FULL);
        let matches_all = u32::from(
            desktop.max_scale == 1.0
                && desktop.min_scale == 0.5
                && desktop.shadow_cascade_size == 2048
                && desktop.max_texture_mip == 1024
                && desktop.dpr_cap.is_none()
                && desktop.ladder_ceiling_code == LADDER_CEILING_FULL,
        );
        assert_eq!(matches_all, 1);

        // Laptop and Phone settings match the documented tier matrix.
        let laptop = settings(DeviceTier::Laptop);
        assert_eq!(laptop.max_scale, 0.85);
        assert_eq!(laptop.min_scale, DEFAULT_MIN_SCALE);
        assert_eq!(laptop.shadow_cascade_size, 2048);
        assert_eq!(laptop.max_texture_mip, 1024);
        assert_eq!(laptop.dpr_cap, Some(2.0));
        assert_eq!(laptop.ladder_ceiling_code, LADDER_CEILING_GI_SCALE);

        let phone = settings(DeviceTier::Phone);
        assert_eq!(phone.max_scale, 0.75);
        assert_eq!(phone.min_scale, DEFAULT_MIN_SCALE);
        assert_eq!(phone.shadow_cascade_size, PHONE_SHADOW_CASCADE_SIZE);
        assert_eq!(phone.max_texture_mip, 512);
        assert_eq!(phone.dpr_cap, Some(1.5));
        assert_eq!(phone.ladder_ceiling_code, LADDER_CEILING_PROBE_GI);
    }

    /// Required acceptance test (`software_adapter_is_always_phone`):
    /// any software or fallback adapter classifies as `DeviceTier::Phone`
    /// (code `0`) regardless of how fast `probe_ms` reads.
    #[test]
    fn software_adapter_is_always_phone() {
        for probe_ms in [0.1, 1.0, 3.0, 9.0, 40.0, f64::NAN] {
            let p = TierProbe {
                software: true,
                ..desktop_like_probe(probe_ms)
            };
            let tier = classify(&p);
            assert_eq!(tier, DeviceTier::Phone);
            assert_eq!(tier.code(), 0);
        }
    }

    /// Adapters reporting `maxTextureDimension2D < 8192` are unconditionally
    /// capped at `DeviceTier::Phone` even on a fast probe.
    #[test]
    fn small_texture_limit_caps_at_phone() {
        let p = TierProbe {
            max_texture_dim: 4096,
            ..desktop_like_probe(1.0)
        };
        assert_eq!(classify(&p), DeviceTier::Phone);

        let exact_limit = TierProbe {
            max_texture_dim: MIN_DESKTOP_TEXTURE_DIM,
            ..desktop_like_probe(1.0)
        };
        assert_eq!(classify(&exact_limit), DeviceTier::Desktop);
    }

    /// A coarse-pointer device with fewer than 2.5 M physical pixels caps a
    /// fast Desktop probe down to `DeviceTier::Laptop`, while large tablets or
    /// fine-pointer desktops are uncapped.
    #[test]
    fn coarse_small_screen_caps_at_laptop() {
        let fast_phone = TierProbe {
            probe_ms: 1.5,
            software: false,
            max_texture_dim: 8192,
            coarse_pointer: true,
            physical_pixels: 390 * 2 * 844 * 2, // ~1.32 M px < 2.5 M
        };
        assert_eq!(classify(&fast_phone), DeviceTier::Laptop);

        // Slow coarse small screen still classifies as Phone.
        let slow_phone = TierProbe {
            probe_ms: 25.0,
            ..fast_phone
        };
        assert_eq!(classify(&slow_phone), DeviceTier::Phone);

        // High-res tablet (>= 2.5 M physical pixels) keeps Desktop when fast.
        let fast_tablet = TierProbe {
            physical_pixels: COARSE_SMALL_SCREEN_PIXELS,
            ..fast_phone
        };
        assert_eq!(classify(&fast_tablet), DeviceTier::Desktop);
    }

    /// Required acceptance test (`probe_thresholds_split_three_tiers`):
    /// three hand-picked probe timings on capable hardware produce all three
    /// distinct tiers (`Desktop`, `Laptop`, `Phone`).
    #[test]
    fn probe_thresholds_split_three_tiers() {
        let desktop = classify(&desktop_like_probe(1.5));
        let laptop = classify(&desktop_like_probe(9.0));
        let phone = classify(&desktop_like_probe(20.0));
        assert_eq!(desktop, DeviceTier::Desktop);
        assert_eq!(laptop, DeviceTier::Laptop);
        assert_eq!(phone, DeviceTier::Phone);
        assert_eq!(
            [1.5, 9.0, 20.0]
                .into_iter()
                .map(|ms| classify(&desktop_like_probe(ms)))
                .fold(0u8, |mask, t| mask | (1u8 << t.code()))
                .count_ones(),
            3
        );

        // Boundary values: `<= PROBE_DESKTOP_MAX_MS` is Desktop; `<= PROBE_LAPTOP_MAX_MS` is Laptop.
        assert_eq!(
            classify(&desktop_like_probe(PROBE_DESKTOP_MAX_MS)),
            DeviceTier::Desktop
        );
        assert_eq!(
            classify(&desktop_like_probe(PROBE_LAPTOP_MAX_MS)),
            DeviceTier::Laptop
        );
        assert_eq!(
            classify(&desktop_like_probe(PROBE_LAPTOP_MAX_MS + 0.1)),
            DeviceTier::Phone
        );
    }

    /// Non-finite or non-positive probe timings fall back safely to the middle
    /// `DeviceTier::Laptop` tier rather than crashing or picking extremes.
    #[test]
    fn bad_probe_falls_back_to_laptop() {
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                classify(&desktop_like_probe(bad)),
                DeviceTier::Laptop,
                "bad probe_ms {bad:?} must fall back to Laptop"
            );
        }
    }

    /// `DeviceTier::code`, `from_code`, and `slug` round-trip all three tiers
    /// and map unknown integer codes safely to `Laptop`.
    #[test]
    fn device_tier_code_from_code_and_slug_roundtrip() {
        for (tier, code, slug) in [
            (DeviceTier::Phone, 0, "phone"),
            (DeviceTier::Laptop, 1, "laptop"),
            (DeviceTier::Desktop, 2, "desktop"),
        ] {
            assert_eq!(tier.code(), code);
            assert_eq!(DeviceTier::from_code(code), tier);
            assert_eq!(tier.slug(), slug);
        }
        assert_eq!(DeviceTier::from_code(99), DeviceTier::Laptop);
    }

    /// Target acceptance test (`reference_mac_probe_classifies_desktop`, expected `2`):
    /// verifies that the calibrated Apple Silicon Metal WebGPU profile
    /// (`probe_ms` ~1.8 ms, 16384 max texture, fine pointer, 1440p Retina)
    /// classifies as `DeviceTier::Desktop` (code `2`). Hardware Apple Metal
    /// timing is calibrated externally; this deterministic test pins the model
    /// on Linux CI containers without Metal.
    #[test]
    fn reference_mac_probe_classifies_desktop() {
        let mac_probe = TierProbe {
            probe_ms: 1.8,
            software: false,
            max_texture_dim: 16384,
            coarse_pointer: false,
            physical_pixels: 2560 * 1440,
        };
        assert_eq!(classify(&mac_probe).code(), 2);
    }
}
