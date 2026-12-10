//! Cited fracture-mechanics strength blocks ([`Strength`]) referenced by
//! [`crate::catalog::MATERIALS`].
//!
//! Brittle solids (glass, porcelain, stone, plaster, ice, diamond) fail when
//! tensile stress opens an existing surface flaw according to the
//! Griffith–Irwin criterion `σ_f = K_IC / (Y·√(π·a))`, with object-to-object
//! scatter governed by their Weibull modulus. Ductile metals and fibrous woods
//! carry `brittle: false` so the fracture solver leaves them intact (metals
//! yield plastically instead).

use crate::{cite, Strength};

/// Shorthand for a cited [`Strength`] block.
#[allow(clippy::too_many_arguments)]
const fn strength(
    tensile_pa: f64,
    tensile_src: &'static str,
    k_ic: f64,
    k_ic_src: &'static str,
    flaw_m: f64,
    flaw_src: &'static str,
    weibull_m: f64,
    weibull_src: &'static str,
    brittle: bool,
) -> Strength {
    Strength {
        tensile_strength: cite(tensile_pa, tensile_src),
        fracture_toughness: cite(k_ic, k_ic_src),
        flaw_size: cite(flaw_m, flaw_src),
        weibull_modulus: cite(weibull_m, weibull_src),
        brittle,
    }
}

// ── Brittle glass, ceramics, masonry, stone and ice ──────────────────────────

pub(crate) static GLASS: Strength = strength(
    50.0e6, "ashby", 0.75e6, "lawn", 50.0e-6, "lawn", 7.0, "ashby", true,
);

pub(crate) static FROSTED_GLASS: Strength = strength(
    40.0e6, "ashby", 0.75e6, "lawn", 80.0e-6, "lawn", 7.0, "ashby", true,
);

pub(crate) static BOTTLE_GLASS: Strength = strength(
    55.0e6, "ashby", 0.75e6, "lawn", 45.0e-6, "lawn", 8.0, "ashby", true,
);

pub(crate) static CRYSTAL: Strength = strength(
    45.0e6, "ashby", 0.65e6, "lawn", 45.0e-6, "lawn", 7.0, "ashby", true,
);

pub(crate) static PORCELAIN: Strength = strength(
    75.0e6, "ashby", 1.5e6, "ashby", 100.0e-6, "lawn", 11.0, "ashby", true,
);

pub(crate) static BRICK: Strength = strength(
    10.0e6, "ashby", 0.8e6, "ashby", 800.0e-6, "ashby", 8.0, "ashby", true,
);

pub(crate) static LIME_PLASTER: Strength = strength(
    3.5e6, "ashby", 0.25e6, "ashby", 800.0e-6, "ashby", 6.0, "ashby", true,
);

pub(crate) static CONCRETE: Strength = strength(
    4.0e6, "ashby", 0.7e6, "anderson", 1.5e-3, "anderson", 9.0, "ashby", true,
);

pub(crate) static MARBLE: Strength = strength(
    15.0e6, "ashby", 1.2e6, "anderson", 500.0e-6, "anderson", 10.0, "ashby", true,
);

pub(crate) static GRANITE: Strength = strength(
    20.0e6, "ashby", 1.8e6, "anderson", 600.0e-6, "anderson", 10.0, "ashby", true,
);

pub(crate) static SLATE: Strength = strength(
    25.0e6, "ashby", 1.4e6, "anderson", 400.0e-6, "anderson", 9.0, "ashby", true,
);

pub(crate) static SANDSTONE: Strength = strength(
    7.0e6, "ashby", 0.7e6, "anderson", 900.0e-6, "anderson", 8.0, "ashby", true,
);

pub(crate) static LIMESTONE: Strength = strength(
    10.0e6, "ashby", 1.0e6, "anderson", 700.0e-6, "anderson", 9.0, "ashby", true,
);

pub(crate) static ICE: Strength = strength(
    1.5e6, "anderson", 0.11e6, "anderson", 400.0e-6, "anderson", 6.0, "anderson", true,
);

pub(crate) static DIAMOND: Strength = strength(
    1000.0e6, "ashby", 3.4e6, "ashby", 5.0e-6, "lawn", 12.0, "ashby", true,
);

// ── Non-brittle ductile metals and fibrous woods (do not shatter) ────────────

pub(crate) static OAK: Strength = strength(
    90.0e6,
    "wood-handbook",
    6.0e6,
    "ashby",
    500.0e-6,
    "ashby",
    15.0,
    "ashby",
    false,
);

pub(crate) static PINE: Strength = strength(
    70.0e6,
    "wood-handbook",
    4.5e6,
    "ashby",
    500.0e-6,
    "ashby",
    15.0,
    "ashby",
    false,
);

pub(crate) static WALNUT: Strength = strength(
    85.0e6,
    "wood-handbook",
    5.5e6,
    "ashby",
    500.0e-6,
    "ashby",
    15.0,
    "ashby",
    false,
);

pub(crate) static BRASS: Strength = strength(
    350.0e6,
    "et-youngs-modulus",
    40.0e6,
    "ashby",
    50.0e-6,
    "ashby",
    25.0,
    "ashby",
    false,
);

pub(crate) static COPPER: Strength = strength(
    220.0e6,
    "et-youngs-modulus",
    50.0e6,
    "ashby",
    50.0e-6,
    "ashby",
    25.0,
    "ashby",
    false,
);

pub(crate) static CAST_IRON: Strength = strength(
    200.0e6,
    "et-youngs-modulus",
    15.0e6,
    "anderson",
    200.0e-6,
    "anderson",
    15.0,
    "ashby",
    false,
);

pub(crate) static STEEL: Strength = strength(
    450.0e6,
    "et-youngs-modulus",
    50.0e6,
    "anderson",
    50.0e-6,
    "anderson",
    25.0,
    "ashby",
    false,
);

pub(crate) static SILVER: Strength = strength(
    170.0e6, "ashby", 40.0e6, "ashby", 50.0e-6, "ashby", 25.0, "ashby", false,
);

pub(crate) static ALUMINIUM: Strength = strength(
    180.0e6,
    "et-youngs-modulus",
    30.0e6,
    "anderson",
    50.0e-6,
    "anderson",
    25.0,
    "ashby",
    false,
);

pub(crate) static LEAD: Strength = strength(
    18.0e6, "ashby", 10.0e6, "ashby", 100.0e-6, "ashby", 20.0, "ashby", false,
);

#[cfg(test)]
mod tests {
    use super::*;
    use core::hint::black_box;

    /// Runtime invocation of `strength` populates cited fracture-mechanics
    /// fields for both brittle and ductile solids without compile-time folding.
    #[test]
    fn strength_builder_populates_brittle_and_ductile_blocks_at_runtime() {
        let brittle = black_box(strength(
            black_box(50.0e6),
            black_box("ashby"),
            black_box(0.75e6),
            black_box("lawn"),
            black_box(50.0e-6),
            black_box("lawn"),
            black_box(7.0),
            black_box("ashby"),
            black_box(true),
        ));
        assert_eq!(brittle.tensile_strength, GLASS.tensile_strength);
        assert_eq!(brittle.fracture_toughness, GLASS.fracture_toughness);
        assert_eq!(brittle.flaw_size, GLASS.flaw_size);
        assert_eq!(brittle.weibull_modulus, GLASS.weibull_modulus);
        assert!(brittle.brittle);

        let ductile = black_box(strength(
            black_box(450.0e6),
            black_box("et-youngs-modulus"),
            black_box(50.0e6),
            black_box("anderson"),
            black_box(50.0e-6),
            black_box("anderson"),
            black_box(25.0),
            black_box("ashby"),
            black_box(false),
        ));
        assert_eq!(ductile.tensile_strength, STEEL.tensile_strength);
        assert!(!ductile.brittle);
    }
}
