//! Friction between two materials, finishes and wetness.
//!
//! **Friction pairs.** Friction belongs to a *pair* of surfaces, not to one
//! material: steel slides on steel differently from steel on wood. Where a
//! handbook measured the pair, [`MEASURED_PAIRS`] gives it. Otherwise
//! [`friction_between`] combines the two materials' representative values
//! with the geometric mean `μ = √(μ_a · μ_b)`, the rule the Box2D physics
//! engine uses: if either surface is frictionless the pair is too, and a
//! material against itself gets its own value.
//!
//! **Finishes and wetness** change a surface without making a new material.
//! The factors below are documented modelling choices, picked to match the
//! direction and rough size of real effects; they are not measurements.

use crate::{cite, in_range, Cited, Material, MaterialError, Phase};
use simbiguity_math::float::sqrt;

/// A measured dry friction pair: static coefficient `mu` and kinetic
/// (sliding) coefficient `mu_kinetic`, each with its source.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrictionPair {
    /// One material's id.
    pub a: &'static str,
    /// The other material's id (order does not matter).
    pub b: &'static str,
    /// Static coefficient μs, with its source.
    pub mu: Cited<f64>,
    /// Kinetic (sliding) coefficient μk, with its source.
    pub mu_kinetic: Cited<f64>,
}

/// Fallback ratio μk / μs used when a source gives only static friction.
pub const DEFAULT_KINETIC_RATIO: f64 = 0.75;

/// Measured dry friction pairs (static and kinetic). They override the
/// combining rule.
pub const MEASURED_PAIRS: &[FrictionPair] = &[
    FrictionPair {
        a: "steel",
        b: "steel",
        mu: cite(0.74, "serway"),
        mu_kinetic: cite(0.57, "serway"),
    },
    FrictionPair {
        a: "copper",
        b: "steel",
        mu: cite(0.53, "serway"),
        mu_kinetic: cite(0.36, "serway"),
    },
    FrictionPair {
        a: "glass",
        b: "glass",
        mu: cite(0.94, "serway"),
        mu_kinetic: cite(0.40, "serway"),
    },
    FrictionPair {
        a: "rubber",
        b: "concrete",
        mu: cite(1.0, "serway"),
        mu_kinetic: cite(0.80, "serway"),
    },
    FrictionPair {
        a: "oak",
        b: "oak",
        mu: cite(0.62, "et-friction"),
        mu_kinetic: cite(0.48, "et-friction"),
    },
    FrictionPair {
        a: "leather",
        b: "oak",
        mu: cite(0.61, "et-friction"),
        mu_kinetic: cite(0.52, "et-friction"),
    },
    FrictionPair {
        a: "brass",
        b: "steel",
        mu: cite(0.51, "et-friction"),
        mu_kinetic: cite(0.44, "et-friction"),
    },
    FrictionPair {
        a: "cast-iron",
        b: "cast-iron",
        mu: cite(1.1, "et-friction"),
        mu_kinetic: cite(0.15, "et-friction"),
    },
    FrictionPair {
        a: "cast-iron",
        b: "paper",
        mu: cite(0.30, crate::ESTIMATE),
        mu_kinetic: cite(0.225, crate::ESTIMATE),
    },
];

/// The measured pair for materials `a` and `b`, in either order, if a
/// handbook measured it. A status page can show its source.
pub fn measured_pair(a: &str, b: &str) -> Option<&'static FrictionPair> {
    MEASURED_PAIRS
        .iter()
        .find(|p| (p.a == a && p.b == b) || (p.a == b && p.b == a))
}

/// The measured kinetic friction coefficient for materials `a` and `b`, in
/// either order, if [`MEASURED_PAIRS`] has an entry for the pair.
pub fn measured_pair_kinetic(a: &str, b: &str) -> Option<Cited<f64>> {
    measured_pair(a, b).map(|p| p.mu_kinetic)
}

/// The static friction coefficient between two dry materials: the measured
/// value if [`MEASURED_PAIRS`] has one, else the geometric mean of their
/// representative values. `None` if either is a fluid.
pub fn friction_between(a: &Material, b: &Material) -> Option<f64> {
    if let Some(pair) = measured_pair(a.id, b.id) {
        return Some(pair.mu.value);
    }
    let mu_a = a.mechanics.friction?.value;
    let mu_b = b.mechanics.friction?.value;
    Some(sqrt(mu_a * mu_b))
}

/// The kinetic (sliding) friction coefficient between two dry materials:
/// the measured value if [`MEASURED_PAIRS`] has one, else the geometric
/// mean of their representative kinetic values (falling back to
/// [`DEFAULT_KINETIC_RATIO`] times static if a material omits kinetic).
/// `None` if either is a fluid.
pub fn kinetic_friction_between(a: &Material, b: &Material) -> Option<f64> {
    if let Some(mu_k) = measured_pair_kinetic(a.id, b.id) {
        return Some(mu_k.value);
    }
    let kinetic = |m: &Material| {
        m.mechanics.friction_kinetic.map(|k| k.value).or_else(|| {
            m.mechanics
                .friction
                .map(|s| s.value * DEFAULT_KINETIC_RATIO)
        })
    };
    let mu_a = kinetic(a)?;
    let mu_b = kinetic(b)?;
    Some(sqrt(mu_a * mu_b))
}

/// How a solid surface has been finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finish {
    /// As the catalog describes it.
    Raw,
    /// Sanded and waxed or buffed: much glossier and a little slipperier.
    Polished,
    /// Scuffed by years of use: duller and a little grippier.
    Worn,
    /// Coated with clear varnish or lacquer: adds a glossy dielectric
    /// clearcoat (IOR 1.5, `F₀ = 0.04`) over the base surface while keeping
    /// the underlying base roughness intact.
    Varnished,
}

/// Polishing keeps this fraction of the roughness.
pub const POLISHED_ROUGHNESS: f64 = 0.3;
/// Polishing keeps this fraction of the friction coefficient.
pub const POLISHED_FRICTION: f64 = 0.85;
/// Wear moves roughness this fraction of the way toward fully matte.
pub const WORN_ROUGHNESS: f64 = 0.3;
/// Wear multiplies the friction coefficient by this.
pub const WORN_FRICTION: f64 = 1.1;
/// Clearcoat strength applied by [`Finish::Varnished`].
pub const VARNISHED_CLEARCOAT: f64 = 0.95;
/// Clearcoat perceptual roughness applied by [`Finish::Varnished`].
pub const VARNISHED_CLEARCOAT_ROUGHNESS: f64 = 0.08;
/// Varnishing keeps this fraction of the friction coefficient.
pub const VARNISHED_FRICTION: f64 = 0.85;
/// Fully wet, a non-metal keeps this fraction of its albedo: water fills the
/// pores and traps light by total internal reflection (Lekner & Dorf,
/// "Why some things are darker when wet", Applied Optics 27, 1988).
pub const WET_ALBEDO: f64 = 0.6;
/// Fully wet, a surface keeps this fraction of its roughness: the water
/// film is a smooth mirror over the rough surface.
pub const WET_ROUGHNESS: f64 = 0.4;
/// Fully wet, a surface keeps this fraction of its friction: rubber on
/// concrete drops from about 1.0 dry to about 0.6 wet.
pub const WET_FRICTION: f64 = 0.6;

/// A material's surface as a renderer and a physics engine should use it
/// once finish and weather are applied.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Surface {
    /// Linear base colour `[r, g, b]`.
    pub albedo: [f64; 3],
    /// Roughness `0..=1`.
    pub roughness: f64,
    /// Representative static friction coefficient, if the material has one.
    pub friction: Option<f64>,
    /// Clearcoat top-layer strength `0..=1` (`0` = none).
    pub clearcoat: f64,
    /// Clearcoat perceptual roughness `0..=1`.
    pub clearcoat_roughness: f64,
    /// Linear RGB microfibre sheen tint (`0..=1` per channel).
    pub sheen_color: [f64; 3],
    /// Sheen perceptual roughness `0..=1`.
    pub sheen_roughness: f64,
    /// Specular anisotropy strength `-1..=1` (`0` = isotropic).
    pub anisotropy: f64,
    /// Anisotropy direction from the mesh tangent, radians.
    pub anisotropy_rotation: f64,
}

impl Material {
    /// This material's surface with a `finish` and a `wetness` from 0 (dry)
    /// to 1 (soaked). Wet darkens non-metals, smooths every surface and
    /// lowers friction, so one number can make a garden path glossy and
    /// slippery after rain. Fluids ignore finish and wetness.
    pub fn surface(&self, finish: Finish, wetness: f64) -> Result<Surface, MaterialError> {
        let look = self.look.ok_or(MaterialError::NoData("look"))?;
        let w = in_range(wetness, 0.0, 1.0, "wetness")?;
        let (clearcoat, clearcoat_roughness) = look
            .layers
            .and_then(|l| l.clearcoat)
            .map_or((0.0, 0.0), |c| (c.strength.value, c.roughness.value));
        let (sheen_color, sheen_roughness) = look
            .layers
            .and_then(|l| l.sheen)
            .map_or(([0.0; 3], 0.0), |s| (s.color.value, s.roughness.value));
        let (anisotropy, anisotropy_rotation) = look
            .layers
            .and_then(|l| l.anisotropy)
            .map_or((0.0, 0.0), |a| (a.strength.value, a.direction.value));
        let dry = Surface {
            albedo: look.albedo.value,
            roughness: look.roughness.value,
            friction: self.mechanics.friction.map(|f| f.value),
            clearcoat,
            clearcoat_roughness,
            sheen_color,
            sheen_roughness,
            anisotropy,
            anisotropy_rotation,
        };
        if self.phase != Phase::Solid {
            return Ok(dry);
        }
        Ok(apply_wetness(apply_finish(dry, finish), w, self.metal))
    }
}

/// `s` with `finish` applied: polishing smooths and slickens, wear dulls
/// and roughens the grip, and varnishing lays a glossy dielectric clearcoat
/// over the base surface without erasing its underlying roughness. Colour is
/// unchanged.
pub fn apply_finish(s: Surface, finish: Finish) -> Surface {
    match finish {
        Finish::Raw => s,
        Finish::Polished => Surface {
            roughness: s.roughness * POLISHED_ROUGHNESS,
            friction: s.friction.map(|f| f * POLISHED_FRICTION),
            ..s
        },
        Finish::Worn => Surface {
            roughness: s.roughness + (1.0 - s.roughness) * WORN_ROUGHNESS,
            friction: s.friction.map(|f| f * WORN_FRICTION),
            clearcoat: s.clearcoat * 0.5,
            clearcoat_roughness: if s.clearcoat > 0.0 {
                s.clearcoat_roughness + (1.0 - s.clearcoat_roughness) * WORN_ROUGHNESS
            } else {
                s.clearcoat_roughness
            },
            ..s
        },
        Finish::Varnished => Surface {
            friction: s.friction.map(|f| f * VARNISHED_FRICTION),
            clearcoat: s.clearcoat.max(VARNISHED_CLEARCOAT),
            clearcoat_roughness: VARNISHED_CLEARCOAT_ROUGHNESS,
            ..s
        },
    }
}

/// `s` under a water film of wetness `w` (0 dry, 1 soaked; not checked
/// here). Every surface gets smoother and more slippery; a non-metal also
/// darkens, because water fills its pores and traps light.
pub fn apply_wetness(s: Surface, w: f64, metal: bool) -> Surface {
    let keep = |wet_fraction: f64| 1.0 - w * (1.0 - wet_fraction);
    let darken = if metal { 1.0 } else { keep(WET_ALBEDO) };
    Surface {
        albedo: s.albedo.map(|c| c * darken),
        roughness: s.roughness * keep(WET_ROUGHNESS),
        friction: s.friction.map(|f| f * keep(WET_FRICTION)),
        ..s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{all, find};

    fn get(id: &str) -> &'static Material {
        find(id).unwrap()
    }

    /// Friction belongs to a pair. Steel on steel was measured at 0.74, so
    /// the catalog must use that, not the 0.5 the combining rule would give
    /// from steel's representative value.
    #[test]
    fn measured_pair_overrides_the_combining_rule() {
        let steel = get("steel");
        let combined = sqrt(steel.mechanics.friction.unwrap().value.powi(2));
        assert!((combined - 0.5).abs() < 1e-12);
        assert_eq!(friction_between(steel, steel), Some(0.74));
    }

    /// A measured pair is found whichever way round you ask: leather on oak
    /// and oak on leather are the same contact.
    #[test]
    fn measured_pairs_are_symmetric() {
        let (leather, oak) = (get("leather"), get("oak"));
        assert_eq!(friction_between(leather, oak), Some(0.61));
        assert_eq!(friction_between(oak, leather), Some(0.61));
        assert_eq!(
            measured_pair("oak", "leather").unwrap().mu.source,
            "et-friction"
        );
    }

    /// With no measurement, oak (0.62) on brick (0.60) combines by the
    /// geometric mean √(0.62 × 0.60) ≈ 0.6099.
    #[test]
    fn unmeasured_pair_uses_the_geometric_mean() {
        let mu = friction_between(get("oak"), get("brick")).unwrap();
        assert!((mu - 0.609_918_027_279).abs() < 1e-9, "{mu}");
        assert!(measured_pair("oak", "brick").is_none());
    }

    /// Water and air have no friction coefficient (fluids drag, they do not
    /// grip), so any pair with one has none.
    #[test]
    fn fluids_have_no_friction() {
        assert_eq!(friction_between(get("water"), get("oak")), None);
        assert_eq!(friction_between(get("oak"), get("air")), None);
    }

    /// Every measured pair names two real catalog materials and cites a
    /// real source for both static and kinetic coefficients, so a typo in
    /// an id cannot silently disable a pair.
    #[test]
    fn measured_pairs_name_real_materials_and_sources() {
        for p in MEASURED_PAIRS {
            assert!(find(p.a).is_ok() && find(p.b).is_ok(), "{} / {}", p.a, p.b);
            assert!(crate::source(p.mu.source).is_some(), "{}", p.mu.source);
            assert!(
                crate::source(p.mu_kinetic.source).is_some(),
                "{}",
                p.mu_kinetic.source
            );
        }
    }

    /// Measured kinetic pairs override the combining rule and are symmetric:
    /// steel on steel is 0.57 (Serway Table 5.1), cast iron on paper is
    /// 0.225 either way round, unmeasured oak on brick uses the geometric
    /// mean √(0.48 × 0.45), and fluids have none.
    #[test]
    fn kinetic_friction_between_uses_measured_pairs_and_geometric_mean() {
        let steel = get("steel");
        assert_eq!(
            measured_pair_kinetic("steel", "steel"),
            Some(cite(0.57, "serway"))
        );
        assert_eq!(kinetic_friction_between(steel, steel), Some(0.57));
        assert_eq!(
            kinetic_friction_between(get("cast-iron"), get("paper")),
            Some(0.225)
        );
        assert_eq!(
            kinetic_friction_between(get("paper"), get("cast-iron")),
            Some(0.225)
        );
        let oak_brick = kinetic_friction_between(get("oak"), get("brick")).unwrap();
        assert!((oak_brick - sqrt(0.48 * 0.45)).abs() < 1e-12, "{oak_brick}");
        assert_eq!(measured_pair_kinetic("oak", "brick"), None);
        assert_eq!(kinetic_friction_between(get("water"), get("oak")), None);
    }

    /// Rain makes a garden path glossy and slippery from one number: for
    /// every non-metal solid, soaked means darker albedo and lower
    /// roughness than dry.
    #[test]
    fn wet_surface_is_darker_and_smoother() {
        let mut checked = 0;
        for m in all().iter().filter(|m| m.phase == Phase::Solid && !m.metal) {
            let dry = m.surface(Finish::Raw, 0.0).unwrap();
            let wet = m.surface(Finish::Raw, 1.0).unwrap();
            for c in 0..3 {
                assert!(wet.albedo[c] < dry.albedo[c], "{} channel {c}", m.id);
            }
            assert!(wet.roughness < dry.roughness, "{}", m.id);
            checked += 1;
        }
        assert!(checked >= 15);
    }

    /// Soaked slate keeps 60% of its colour, 40% of its roughness and 60%
    /// of its grip: 0.10 → 0.06, 0.6 → 0.24 and 0.6 → 0.36.
    #[test]
    fn soaked_slate_matches_the_documented_factors() {
        let wet = get("slate").surface(Finish::Raw, 1.0).unwrap();
        assert!((wet.albedo[0] - 0.06).abs() < 1e-12);
        assert!((wet.roughness - 0.24).abs() < 1e-12);
        assert!((wet.friction.unwrap() - 0.36).abs() < 1e-12);
    }

    /// Wet metal is not darker (it has no pores to fill), but it is still
    /// smoother and more slippery.
    #[test]
    fn wet_metal_keeps_its_colour() {
        let brass = get("brass");
        let dry = brass.surface(Finish::Raw, 0.0).unwrap();
        let wet = brass.surface(Finish::Raw, 1.0).unwrap();
        assert_eq!(wet.albedo, dry.albedo);
        assert!(wet.roughness < dry.roughness);
        assert!(wet.friction.unwrap() < dry.friction.unwrap());
    }

    /// Polished oak is glossier and slipperier than raw; worn oak is duller
    /// and grippier. Raw changes nothing.
    #[test]
    fn finishes_change_gloss_and_grip() {
        let oak = get("oak");
        let raw = oak.surface(Finish::Raw, 0.0).unwrap();
        let polished = oak.surface(Finish::Polished, 0.0).unwrap();
        let worn = oak.surface(Finish::Worn, 0.0).unwrap();
        assert_eq!(raw.roughness, oak.look.unwrap().roughness.value);
        assert!((polished.roughness - 0.55 * 0.3).abs() < 1e-12);
        assert!(polished.friction.unwrap() < raw.friction.unwrap());
        assert!(worn.roughness > raw.roughness && worn.roughness <= 1.0);
        assert!(worn.friction.unwrap() > raw.friction.unwrap());
        assert_eq!(polished.albedo, raw.albedo);
    }

    /// Water is not a surface you can polish or wet: finish and wetness
    /// leave it as the catalog describes.
    #[test]
    fn fluids_ignore_finish_and_wetness() {
        let water = get("water");
        assert_eq!(
            water.surface(Finish::Polished, 1.0).unwrap(),
            water.surface(Finish::Raw, 0.0).unwrap()
        );
    }

    /// Wetness is a fraction: −0.1, 1.5 and NaN are refused by name, and
    /// air, which has no look, says so instead of inventing one.
    #[test]
    fn bad_wetness_and_missing_looks_are_refused() {
        let oak = get("oak");
        for w in [-0.1, 1.5, f64::NAN] {
            assert_eq!(
                oak.surface(Finish::Raw, w),
                Err(MaterialError::InvalidParameter("wetness"))
            );
        }
        assert_eq!(
            get("air").surface(Finish::Raw, 0.0),
            Err(MaterialError::NoData("look"))
        );
    }

    /// Applying a finish directly: polishing a 0.5-rough, μ = 1 surface
    /// gives 0.15 and 0.85; wearing it gives 0.65 and 1.1; colour never
    /// changes, and a surface with no friction stays without one.
    #[test]
    fn apply_finish_uses_the_documented_factors() {
        let s = Surface {
            albedo: [0.4; 3],
            roughness: 0.5,
            friction: Some(1.0),
            clearcoat: 0.0,
            clearcoat_roughness: 0.0,
            sheen_color: [0.0; 3],
            sheen_roughness: 0.0,
            anisotropy: 0.0,
            anisotropy_rotation: 0.0,
        };
        let polished = apply_finish(s, Finish::Polished);
        assert!((polished.roughness - 0.15).abs() < 1e-12);
        assert!((polished.friction.unwrap() - 0.85).abs() < 1e-12);
        let worn = apply_finish(s, Finish::Worn);
        assert!((worn.roughness - 0.65).abs() < 1e-12);
        assert!((worn.friction.unwrap() - 1.1).abs() < 1e-12);
        assert_eq!(worn.albedo, s.albedo);
        assert_eq!(apply_finish(s, Finish::Raw), s);
        let frictionless = Surface {
            friction: None,
            ..s
        };
        assert_eq!(apply_finish(frictionless, Finish::Polished).friction, None);
    }

    /// Half wet lands halfway: the darkening is linear in wetness, so a
    /// drying path brightens smoothly.
    #[test]
    fn half_wet_is_halfway() {
        let s = Surface {
            albedo: [0.5; 3],
            roughness: 0.5,
            friction: Some(1.0),
            clearcoat: 0.0,
            clearcoat_roughness: 0.0,
            sheen_color: [0.0; 3],
            sheen_roughness: 0.0,
            anisotropy: 0.0,
            anisotropy_rotation: 0.0,
        };
        let half = apply_wetness(s, 0.5, false);
        assert!((half.albedo[0] - 0.5 * 0.8).abs() < 1e-12);
        assert!((half.roughness - 0.5 * 0.7).abs() < 1e-12);
        assert!((half.friction.unwrap() - 0.8).abs() < 1e-12);
    }

    /// Varnishing adds a glossy clearcoat without crushing base roughness, and
    /// wearing a coated surface dulls and thins the clearcoat.
    #[test]
    fn varnished_finish_sets_clearcoat_and_preserves_base_roughness() {
        let pine = get("pine");
        let raw = pine.surface(Finish::Raw, 0.0).unwrap();
        let varnished = pine.surface(Finish::Varnished, 0.0).unwrap();
        assert_eq!(raw.clearcoat, 0.0);
        assert_eq!(varnished.roughness, raw.roughness);
        assert!((varnished.clearcoat - VARNISHED_CLEARCOAT).abs() < 1e-12);
        assert!((varnished.clearcoat_roughness - VARNISHED_CLEARCOAT_ROUGHNESS).abs() < 1e-12);
        assert!(varnished.friction.unwrap() < raw.friction.unwrap());

        let oak_raw = get("oak").surface(Finish::Raw, 0.0).unwrap();
        let oak_worn = get("oak").surface(Finish::Worn, 0.0).unwrap();
        assert!(oak_worn.clearcoat < oak_raw.clearcoat);
        assert!(oak_worn.clearcoat_roughness > oak_raw.clearcoat_roughness);
    }
}
