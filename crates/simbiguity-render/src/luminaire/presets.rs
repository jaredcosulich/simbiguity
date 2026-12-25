//! Canonical luminaire presets and CC0 sample profile catalogue.

use crate::luminaire::{Bulb, BulbSpectrum, Fabric, Luminaire, Shade};
use crate::photometry::IesProfile;

impl Luminaire {
    /// House straight linen drum pendant: `r = 0.21 m`, `h = 0.22 m`,
    /// 800 lm 2700 K incandescent bulb (`θ_c = 62.35°`, `L = 122.1 cd/m²`).
    pub const fn house_linen_drum() -> Luminaire {
        Luminaire {
            bulb: Bulb {
                lumens: 800.0,
                spectrum: BulbSpectrum::Incandescent(2700.0),
            },
            shade: Shade::Drum {
                r_top: 0.21,
                r_bottom: 0.21,
                height: 0.22,
                bulb_y: 0.0,
                fabric: Fabric::linen(),
            },
        }
    }

    /// Flagship tapered linen pendant (`r_top = 0.17 m`, `r_bottom = 0.21 m`,
    /// `h = 0.22 m`, bulb 1 cm below centre matching `simbiguity-props`),
    /// 1100 lm 2700 K incandescent bulb.
    pub const fn tapered_linen_pendant() -> Luminaire {
        Luminaire {
            bulb: Bulb {
                lumens: 1_100.0,
                spectrum: BulbSpectrum::Incandescent(2700.0),
            },
            shade: Shade::Drum {
                r_top: 0.17,
                r_bottom: 0.21,
                height: 0.22,
                bulb_y: -0.01,
                fabric: Fabric::linen(),
            },
        }
    }

    /// Classic green cased-glass banker's desk lamp: 520 lm 2700 K bulb inside
    /// a white-lined emerald cased-glass hood (`lip_angle_deg = 68°`).
    pub const fn bankers_lamp() -> Luminaire {
        Luminaire {
            bulb: Bulb {
                lumens: 520.0,
                spectrum: BulbSpectrum::Incandescent(2700.0),
            },
            shade: Shade::CasedGlassHood {
                half_width: 0.135,
                depth: 0.165,
                lip_angle_deg: 68.0,
                fabric: Fabric::green_cased_glass(),
            },
        }
    }

    /// Bare 800 lm 2700 K A19 incandescent bulb with E26 base occlusion near
    /// zenith.
    pub const fn bare_a19() -> Luminaire {
        Luminaire {
            bulb: Bulb {
                lumens: 800.0,
                spectrum: BulbSpectrum::Incandescent(2700.0),
            },
            shade: Shade::Bare,
        }
    }
}

/// The four canonical CC0 derived photometry profiles checked into
/// `crates/simbiguity-render/photometry/` alongside `manifest.json`.
pub fn cc0_sample_profiles() -> [(&'static str, IesProfile); 4] {
    [
        (
            "linen-drum-800lm.ies",
            Luminaire::house_linen_drum().profile_named("Linen Drum Pendant 800 lm (CC0)"),
        ),
        (
            "tapered-linen-pendant-1100lm.ies",
            Luminaire::tapered_linen_pendant().profile_named("Tapered Linen Pendant 1100 lm (CC0)"),
        ),
        (
            "cased-glass-bankers-520lm.ies",
            Luminaire::bankers_lamp().profile_named("Cased-Glass Bankers Desk Lamp 520 lm (CC0)"),
        ),
        (
            "bare-a19-800lm.ies",
            Luminaire::bare_a19().profile_named("Bare A19 Incandescent Bulb 800 lm (CC0)"),
        ),
    ]
}
